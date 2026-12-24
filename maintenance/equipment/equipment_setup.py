"""Install locally generated W16/W17 data. No mod binary is executed by this module."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

import adapt
import installer_order
import save_guard
from equipment_store import (LAYER, MEMBERS, ORDER, RAW, STATE, Store, data,
                             digest, exclusive, require, safe, snapshot_save, tree, save_tree)
from legacy_levels import ADAM, ADDON, SRC, PAIR, REL, TABLES
from weapon_archives import DLC_HASH
from preflight import roots, walk

VERSION = "1.1.0"
STATE_VERSION = "1.0.0"  # Keep the original archive, hashes and rollback chain from v1.
GAME_HASH = "451d116f7a52b1ce6263eb243473b86b4eeaddec4690b311f5a424ed129b79df"
PROGRAM = "mhgurecomp.exe"
# Version changes to executable contracts need separate verification.
CHECKED = {
    ("0-mhgu-sdk", "mhgu-sdk"): "1e3e57ea573fecddd482937009b2454be383ae7f0e0d94ab20aa68612c872ccf",
    ("Adam-0-SDK", "adam-sdk"): "df07acf8e103035d106a37fcfca4ec5ab17015a0d7e48c2b72aeecd724bb1f1e",
    ("Adam-1-武器公共组件", "paired-weapons"): "ff6759b4cb870d42741d05c1aa64ace1cb30087c5da950b0c969dca504fe1b8a",
    (PAIR, "magnet_spike"): "0b25c115cd1298d021e2881c59f52f601b925b54a57a33398ebddd144f1f16c3",
    (PAIR, "tonfa"): "1b5edec3dc8a8227329aa1d721124d7703558bbfa333c555a7ee09864e1c4d25",
}


def closed():
    cmd = Path(os.environ["SystemRoot"]) / "System32/tasklist.exe"
    result = subprocess.run([cmd, "/FI", "IMAGENAME eq " + PROGRAM, "/FO", "CSV", "/NH"],
                            capture_output=True, timeout=15, creationflags=subprocess.CREATE_NO_WINDOW)
    require(result.returncode == 0, "无法确认游戏是否关闭，请退出游戏后重试")
    require(PROGRAM.encode() not in result.stdout.lower(), "请先完全退出 MHGURecomp，再运行装备助手")


def inputs(mods, original):
    result = {}
    for (folder, token), expected in CHECKED.items():
        file = mods / folder / "romfs/nativeNX/plugins" / (token + ".nro")
        require(digest(file) == expected, f"{folder} 的 {token} 接口版本未经验证，保留原文件并停止")
    for common, separate, *_ in TABLES:
        for mod, part in [(SRC, common), (ADAM, common), (ADAM, separate)]:
            path = mods / mod / REL / part
            result[mod + "/" + part] = digest(path)
    result["archive"] = digest(original)
    require(all(result.values()), "缺少原始资源或表格，请重新安装完整的 Adam 新增武器合集")
    return result


def check_saves(root, files):
    report = save_guard.check(save_guard.save_location(root), files, game=root)
    require(not report["blockers"], "\n".join(report["blockers"][:8]))
    # This legacy installer pins a pre-WID2 runtime. Reading a V3 save for
    # diagnostics does not make that runtime safe to launch with the save.
    require(not any(r["version"] == 3 for r in report["characters"]),
            "角色使用 V3 附档。旧版装备助手不能用于这个 SDK，请保留原有存档和配装")
    require(not any("未知，未核验" in x or "无法识别的 SDK" in x for x in report["warnings"]),
            "检测到未支持的存档版本，请保留原档并先人工复核")
    return report


def verify_equipment(root, active, candidate):
    files = installer_order.manifests(root / "mods", active, candidate)
    return check_saves(root, files)


def check_install(root, active, order, files):
    require(tree(root / LAYER) == files and not (root / RAW).exists(), "分卷校验失败")
    require(installer_order.plan(root / "mods") == (order, active), "游戏实际加载顺序与预期不符")
    return verify_equipment(root, active, root / LAYER)


def load_state(root):
    path = safe(root / STATE)
    if not path.exists():
        return {}
    state = json.loads(path.read_bytes())
    require(isinstance(state, dict) and state.get("version") == STATE_VERSION,
            "本机由另一版助手管理，请核对版本，勿删除备份")
    return state


def original_file(root, store, state):
    # A fresh copy from an Adam update always wins over a saved original.
    live = safe(root / RAW)
    if live.exists():
        return live
    if state:
        saved = store.object(state["original_arc"])
        require(digest(saved) == state["original_arc"], "原始大包备份丢失或不匹配，请恢复完整 Adam 合集")
        return saved
    legacy = root / "No55-backups/before-JW3-20261224/original-Adam" / RAW.relative_to("mods")
    require(digest(legacy) == DLC_HASH, "没有找到 Adam 原始大包或旧版备份。请先解压完整的新增武器合集")
    return legacy


def get_root(folder):
    root = Path(folder).absolute()
    if root.name.lower() == "mods" and (root.parent / PROGRAM).is_file():
        root = root.parent
    safe(root)
    require(safe(root / PROGRAM).is_file() and safe(root / "mods").is_dir(),
            "请选择同时含 mhgurecomp.exe 和 mods 的游戏目录")
    return root


def run(folder, action="install", note=lambda text: None, fault=None, *, startup=None):
    require(action in ("check", "install", "undo"), "不支持的操作")
    require(__debug__, "请用标准模式运行")
    root = get_root(folder)
    guard = startup or closed
    require(not startup or action == "install", "启动检查只允许更新已授权的适配")
    guard()
    store = Store(root)
    if action == "check":
        require(not store.pending.exists(), "上次安装被中断，请用安装功能恢复")
        with tempfile.TemporaryDirectory() as temp:
            return prepare(root, store, Path(temp), action, note, fault)
    with exclusive(root):
        guard()
        if store.recover():
            note("已恢复上次中断前的模组文件")
            if action == "undo":
                return dict(changed=True, recovered=True, warnings=[], characters=[])
        if action == "undo":
            return undo(root, store)
        with tempfile.TemporaryDirectory(prefix="stage-", dir=store.vault) as temp:
            return prepare(root, store, Path(temp), action, note, fault, startup)


def prepare(root, store, temp, action, note, fault, startup=None):
    guard = startup or closed
    mods = root / "mods"
    note("核对剑王、Adam 控制器和加载顺序")
    state = load_state(root)
    order, active = installer_order.plan(mods)
    installer_order.check_native(mods, order, active)
    if startup:
        require(state, "首次适配必须在游戏关闭时运行安装器")
        actual = (root / ORDER).read_bytes() if (root / ORDER).is_file() else None
        require(order == actual, "加载顺序变化。请退出游戏并重新运行安装器，不会在启动中调整顺序")
    original = original_file(root, store, state)
    before = store.current()
    fingerprint = inputs(mods, original)
    current = tree(root / LAYER)
    allowed = {p.as_posix() for p in MEMBERS}
    require(set(current) <= allowed, "兼容目录里有非助手文件，已停止以避免覆盖")
    if state:
        require(all(state["files"].get(k) == h for k,h in current.items()),
                "有人修改过兼容文件，已保留修改，请先核对")
        adapt.check_update(state, adapt.summary(mods))
    reusable = state and current == state["files"] and fingerprint == state["inputs"]
    existing_order = (root / ORDER).read_bytes() if (root / ORDER).is_file() else None
    changed = (not reusable or (root / RAW).exists() or order != existing_order)
    if reusable:
        candidate = root / LAYER
        built = dict(state)
    else:
        note("重新核对派生与八级强化，按材质依赖生成分卷")
        candidate = temp / ADDON
        built = adapt.build(mods, original, candidate)
        require(set(built["files"]) == allowed and tree(candidate) == built["files"],
                "分卷生成不完整，未安装")
        if current and not state:
            require(current == built["files"], "旧兼容层来源未知或已被修改，未覆盖")
    require(built["original_arc"] == fingerprint["archive"], "原始大包在处理期间改变")
    note("核对原存档中的武器、强化、装饰珠和配装")
    report = verify_equipment(root, active, candidate)
    result = dict(report, changed=bool(changed), known=built["known"], version=VERSION,
                  backup="", weapons=len(built["levels"]), files=len(built["files"]))
    if action == "check" or not changed:
        require(store.current() == before and inputs(mods, original) == fingerprint,
                "模组正在更新，请等写入完成后重试")
        if startup:
            startup()
            require(installer_order.plan(mods) == (order, active), "检查期间加载顺序已改变")
        return result
    guard()
    note("备份并逐项复核存档与原始文件")
    save = save_guard.save_location(root)
    size = sum((save / key).stat().st_size for key in save_tree(save))
    require(shutil.disk_usage(root).free > size + 360*1024**2,
            "游戏盘空间不足，请预留存档大小外至少 360 MiB")
    token = store.new()
    job = store.folder(token)
    saves = snapshot_save(save, job)
    require(save_guard.save_location(root) == save, "存档位置发生变化")
    require(verify_equipment(root, active, candidate) == report, "存档正在变化，请稍后重试")
    require(store.keep(original) == built["original_arc"], "原始资源正在更新")
    built.update(version=STATE_VERSION, inputs=fingerprint, snapshot=token)
    after = dict(before)
    after[RAW.as_posix()] = None
    after[STATE.as_posix()] = store.keep(data(built))
    after[ORDER.as_posix()] = store.keep(order) if order is not None else None
    for part in MEMBERS:
        key = store.keep(candidate / part)
        require(key == built["files"][part.as_posix()], "候选文件不一致")
        after[(LAYER / part).as_posix()] = key
    require(installer_order.plan(mods) == (order, active)
            and inputs(mods, original) == fingerprint, "其他程序正在更新此目录，请稍后再试")
    guard()
    note("切换兼容文件并复核游戏实际读取的版本")

    def verify():
        guard()
        require(check_install(root, active, order, built["files"]) == report, "切换后装备校验失败")
        require(save_guard.save_location(root) == save and save_tree(save) == saves, "存档发生外部更改，已停止启动")
        require(inputs(mods, store.object(built["original_arc"])) == fingerprint, "模组正在更改")

    store.commit(token, before, after, verify, progress=fault)
    return dict(result, backup=str(job), saves=len(saves))


def undo(root, store):
    state = load_state(root)
    require(state, "还没有可撤销的安装")
    token = state["snapshot"]
    old = store.record(token)["before"]
    # Reconstruct the previous effective load order and read archived tables
    # directly. Never restore a stale layer over a newer Adam release.
    prior = old[STATE.as_posix()]
    original = old[RAW.as_posix()]
    has_layer = any(old[(LAYER / path).as_posix()] for path in MEMBERS)
    require(not (has_layer and original), "旧配置曾同时加载大包与分卷，可能崩溃，不自动回退")
    if prior:
        require(digest(store.object(prior)) == prior, "旧记录损坏")
        previous = json.loads(store.object(prior).read_bytes())
        require(inputs(root / "mods", store.object(previous["original_arc"])) == previous["inputs"],
                "原始模组版本已变化，旧适配数据不能安全复用")
    order_key = old[ORDER.as_posix()]
    text, encoding = (installer_order._read(store.object(order_key).read_bytes())
                      if order_key else (None, installer_order.locale.getencoding()))
    names = [p.name for p in (root / "mods").iterdir() if p.is_dir()
             and not p.name.startswith(".") and (has_layer or p.name != ADDON)]
    active, _ = installer_order._active(sorted(names, key=lambda n:n.encode(encoding).lower()), text)
    paths = {}
    for name in active:
        if name == ADDON:
            for part in MEMBERS:
                if part.suffix == ".json":
                    key = old[(LAYER / part).as_posix()]
                    require(key, "旧版分卷不完整，拒绝回退")
                    paths[part.relative_to("romfs").as_posix().lower()] = store.object(key)
        else:
            base = roots(safe(root / "mods" / name))
            if base:
                for entry in walk(base):
                    key = entry.relative_to(base).as_posix().lower()
                    if key.startswith("nativenx/table/equipment/weapon/") and key.endswith(".json"):
                        paths[key] = entry
    report = check_saves(root, list(paths.values()))
    save = save_guard.save_location(root)
    saves = save_tree(save)
    closed()
    job = store.undo(token, lambda: require(save_guard.save_location(root) == save
                                            and save_tree(save) == saves, "存档正在变化"))
    return dict(report, backup=str(store.folder(job)), changed=True)
