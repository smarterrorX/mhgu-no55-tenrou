"""Explicit registration only. The caller holds the equipment lock with the game closed."""
from codecs import BOM_UTF8
import os
from pathlib import Path
import re

from equipment_store import VAULT, digest, require, safe, write

ID = "No55Equipment"
FILES = ("EquipmentCheck.exe", ID + ".dll")
ENTRY = ID.encode("ascii")
BACKUP = VAULT / "enabled.before-No55Equipment.txt"
ABSENT = VAULT / "enabled.before-No55Equipment.absent"


def _read(path):
    return None if digest(path) is None else path.read_bytes()


def _append(src):
    nl = b"\r\n" if b"\r\n" in src or b"\n" not in src else b"\n"
    separator = nl if src not in (b"", BOM_UTF8) and not src.endswith(b"\n") else b""
    return src + separator + ENTRY + nl


def _edit(raw, removing):
    # engine_module.c reads narrow strings. Never re-encode somebody else's lines.
    src = raw or b""
    require(b"\0" not in src and b"\x1a" not in src and b"\r" not in src.replace(b"\r\n", b""),
            "引擎模块列表含异常控制字符")
    bom = BOM_UTF8 if src.startswith(BOM_UTF8) else b""
    kept, names = [bom], set()
    for i, row in enumerate(src[len(bom):].splitlines(keepends=True)):
        require(len(row.rstrip(b"\r\n")) + (0 if i else len(bom)) <= 254, "引擎模块列表行过长")
        name = row.strip()
        if re.fullmatch(rb"[A-Za-z0-9_-][A-Za-z0-9._-]{0,62}", name):
            require(name.lower() != ENTRY.lower() or name == ENTRY, "引擎模块存在大小写冲突")
            names.add(name)
        if name != ENTRY:
            kept.append(row)
    if removing:
        return b"".join(kept) if ENTRY in names else raw
    require(len(names | {ENTRY}) <= 32, "已达 32 个引擎模块上限")
    return src if ENTRY in names else _append(src)


def _apply(root, payload, action):
    root = safe(Path(root).absolute())
    base = safe(root / "engine_modules")
    require(root.is_dir() and (not base.exists() or base.is_dir()), "游戏或引擎模块目录无效")
    require(root / (os.getenv("MHGU_ENGINE_MODULES_DIR") or "engine_modules") == base,
            "引擎模块目录被重定向，无法确认自动启动配置")
    folder = safe(base / ID)
    if folder.exists():
        require(folder.is_dir() and all(f.name in FILES for f in folder.iterdir()),
                "同名模块目录中有未知文件，已保留")
    missing = []
    for name in FILES:
        src, dst = Path(payload).absolute() / name, folder / name
        key = digest(src)
        require(key and src.stat().st_size, "安装包缺少 " + name)
        existing = digest(dst)
        require(existing in (None, key), "同名模块文件版本不同，已保留 " + name)
        if existing is None:
            missing.append((src, dst, key))
    path = base / "enabled.txt"
    old = _read(path)
    new = _edit(old, action == "disable")
    backup, absent = _read(root / BACKUP), _read(root / ABSENT)
    require(absent is None or (not absent and backup is None), "引擎模块列表备份冲突")
    if action == "verify" or (old == new and action == "disable"):
        return
    if backup is None and absent is None:
        write(root / (ABSENT if old is None else BACKUP), old or b"")
    if action == "disable":
        # Restore a missing final newline only if no other entry has changed.
        if backup is not None and old == _append(backup) and _edit(backup, True) == backup:
            new = backup
        require(_read(path) == old, "引擎模块列表正在变化")
        if absent is not None and not new:
            path.unlink()
        else:
            write(path, new)
        return

    # The list is the last atomic switch. A retry can reuse a complete, matching
    # file left by a power loss. Never roll back files we did not create.
    added = []
    try:
        for src, dst, key in missing:
            require(digest(dst) is None, "引擎模块目录正在变化")
            write(dst, src)
            added.append((dst, key))
            require(digest(dst) == key, "引擎模块文件校验失败")
        require(_read(path) == old, "引擎模块列表正在变化")
        if new != old:
            write(path, new)
    except Exception:
        for dst, key in reversed(added):
            if digest(dst) == key:
                dst.unlink()
        raise


def _run(root, payload, action):
    try:
        _apply(root, payload, action)
    except OSError as exc:
        raise ValueError("无法读取或登记引擎模块，请检查文件占用和权限") from exc


def verify(root, payload):
    _run(root, payload, "verify")


def enable(root, payload):
    _run(root, payload, "enable")


def disable(root, payload):
    _run(root, payload, "disable")
