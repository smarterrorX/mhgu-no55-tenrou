"""Single-use offline equipment check called synchronously by the opted-in port module."""
import argparse
import ctypes as ct
from ctypes import wintypes as wt
from datetime import datetime
import os
from pathlib import Path
import sys

import equipment_setup as setup
from equipment_store import VAULT, data, digest, require, safe, write
from save_guard import save_location


class Entry(ct.Structure):
    _fields_ = [
        ("size", wt.DWORD), ("use", wt.DWORD), ("pid", wt.DWORD),
        ("heap", ct.c_size_t), ("id", wt.DWORD), ("threads", wt.DWORD),
        ("parent", wt.DWORD), ("priority", wt.LONG), ("flags", wt.DWORD),
        ("name", wt.WCHAR * 260),
    ]


def processes():
    """Read process names/parents only. No access to game memory."""
    win = ct.WinDLL("kernel32", use_last_error=True)
    win.CreateToolhelp32Snapshot.restype = wt.HANDLE
    handle = win.CreateToolhelp32Snapshot(2, 0)
    if handle == wt.HANDLE(-1).value:
        raise ct.WinError(ct.get_last_error())
    result = {}
    try:
        row = Entry(size=ct.sizeof(Entry))
        ok = win.Process32FirstW(wt.HANDLE(handle), ct.byref(row))
        while ok:
            result[row.pid] = (row.parent, row.name.lower())
            ok = win.Process32NextW(wt.HANDLE(handle), ct.byref(row))
        require(ct.get_last_error() == 18, "无法确认游戏进程状态")
    finally:
        win.CloseHandle(wt.HANDLE(handle))
    return result


def verify_session(table, caller, pid):
    # PyInstaller onefile has a temporary bootloader parent of the same name.
    if table.get(caller, (None, ""))[1] == "equipmentcheck.exe":
        caller = table[caller][0]
    games = [key for key, (_, name) in table.items() if name == setup.PROGRAM]
    require(caller == pid and games == [pid], "请关闭其他 MHGURecomp 实例，再从游戏正常启动")


def validate_binary(root, pid):
    win = ct.WinDLL("kernel32", use_last_error=True)
    win.OpenProcess.restype = wt.HANDLE
    proc = win.OpenProcess(0x1000, False, pid)  # QUERY_LIMITED_INFORMATION
    require(proc, "无法确认启动来源")
    try:
        text = ct.create_unicode_buffer(32768)
        n = wt.DWORD(len(text))
        require(win.QueryFullProcessImageNameW(wt.HANDLE(proc), 0, text, ct.byref(n))
                and Path(text.value) == root / setup.PROGRAM, "游戏进程路径与安装位置不符")
    finally:
        win.CloseHandle(wt.HANDLE(proc))
    require(digest(root / setup.PROGRAM) == setup.GAME_HASH, "游戏已更换版本，请重新核对装备助手支持情况")


def run(root, pid, actual):
    def guard():
        verify_session(processes(), os.getppid(), pid)
        require(actual.is_absolute() and save_location(root) == actual,
                "游戏实际存档路径与安装器解析结果不符，已停止。请核对 SaveLocation 和启动参数")

    guard()
    validate_binary(root, pid)
    result = setup.run(root, startup=guard)
    # No game is started here. The host resumes its normal boot on success.
    return dict(changed=result["changed"], known=result["known"], weapons=result["weapons"],
                warnings=result["warnings"], backup=Path(result["backup"]).name)


def record(root, result):
    stamp = datetime.now().isoformat(timespec="seconds")
    write(safe(root / VAULT / "last-start.json"), data(dict(result, time=stamp, version=setup.VERSION)))


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--parent", type=int, required=True)
    parser.add_argument("--save", type=Path, required=True)
    args = parser.parse_args()
    root = Path(sys.executable).parent.parent.parent
    try:
        require(Path.cwd() == root and getattr(sys, "frozen", False), "无法识别游戏安装位置")
        result = run(root, args.parent, args.save)
        record(root, dict(result, passed=True))
        return 0
    except Exception as exc:
        reason = str(exc) or type(exc).__name__
        try:
            if (root / VAULT).is_dir():
                record(root, dict(passed=False, reason=reason))
        except Exception:
            pass
        ct.windll.user32.MessageBoxW(None, reason + "\n\n本次启动已停止。请保留备份，"
                                     "关闭游戏后用装备助手「只检查」核对。请勿带着缺失的武器覆盖保存。",
                                     "雷番装备自检", 0x10 | 0x10000)
        return 20


if __name__ == "__main__":
    raise SystemExit(main())
