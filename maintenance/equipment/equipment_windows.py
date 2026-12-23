"""Windows desktop integration. No elevation, startup task or replacement of the game."""
import ctypes as ct
from ctypes import wintypes
from pathlib import Path
import sys
import uuid

from equipment_setup import LAUNCHER, get_root
from equipment_store import digest, require, safe, write


def desktop():
    result = ct.create_unicode_buffer(260)
    # CSIDL_DESKTOPDIRECTORY. Respect Windows desktop folder redirection.
    ct.oledll.shell32.SHGetFolderPathW(None, 0x10, None, 0, result)
    return Path(result.value)


def link(target, path):
    """Create a Windows shell link using IShellLinkW and IPersistFile."""
    require(not path.exists(), "同名快捷方式已存在，未覆盖")
    ptr, string = ct.c_void_p, ct.c_wchar_p
    shell, persist = ptr(), ptr()

    def guid(value):
        return (ct.c_ubyte * 16).from_buffer_copy(uuid.UUID(value).bytes_le)

    def invoke(obj, slot, types, *args):
        table = ct.cast(obj, ct.POINTER(ct.POINTER(ptr))).contents
        fn = ct.WINFUNCTYPE(ct.c_long, ptr, *types)(table[slot])
        code = fn(obj, *args)
        if code < 0:
            raise OSError(f"Windows 快捷方式错误 {code:#x}")

    ole = ct.oledll.ole32
    ole.CoInitializeEx(None, 2)
    try:
        ole.CoCreateInstance(guid("00021401-0000-0000-c000-000000000046"), None, 1,
                             guid("000214f9-0000-0000-c000-000000000046"), ct.byref(shell))
        invoke(shell, 20, [string], str(target))
        invoke(shell, 9, [string], str(target.parent))
        invoke(shell, 7, [string], "检查 Adam 武器适配后启动 MHGURecomp")
        invoke(shell, 0, [ptr, ptr], guid("0000010b-0000-0000-c000-000000000046"), ct.byref(persist))
        invoke(persist, 6, [string, wintypes.BOOL], str(path), True)
    finally:
        for obj in (persist, shell):
            if obj:
                invoke(obj, 2, [])
        ct.windll.ole32.CoUninitialize()


def launcher_path(folder):
    target = safe(get_root(folder) / LAUNCHER)
    require(getattr(sys, "frozen", False), "请使用打包后的发行程序安装启动入口")
    if target.exists():
        require(digest(target) == digest(Path(sys.executable)), f"{LAUNCHER} 已存在且版本不同，未覆盖")
    return target


def install_launcher(folder, shortcut):
    target = launcher_path(folder)
    if not target.exists():
        write(target, Path(sys.executable))
    require(digest(target) == digest(Path(sys.executable)), "启动入口校验失败")
    if shortcut:
        name = desktop() / "MHGU 雷番装备自检.lnk"
        if not name.exists():
            link(target, name)
        else:
            return "桌面已有同名图标，已保留。请从游戏目录的 No55-Play.exe 启动。"
    return ""
