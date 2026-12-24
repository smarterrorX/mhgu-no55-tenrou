"""Portable installer and launch-time update check for MHGURecomp on Windows."""
import argparse
import ctypes
import os
from pathlib import Path
import queue
import sys
import threading
import tkinter as tk
from tkinter import filedialog, messagebox, ttk

import equipment_setup as setup
from equipment_store import STATE, VAULT, data, digest, exclusive, require
import startup_install

EXE = Path(sys.executable).resolve()
TITLE = "雷番装备助手"
PAYLOAD = Path(getattr(sys, "_MEIPASS", EXE.parent)) / "payload"


def operate(folder, action, progress):
    root = setup.get_root(folder)
    setup.closed()
    if action == "disable":
        with exclusive(root):
            setup.closed()
            startup_install.disable(root, PAYLOAD)
        return dict(changed=True, warnings=[], disabled=True)
    if action in ("check", "install"):
        require(digest(root / setup.PROGRAM) == setup.GAME_HASH,
                "此安装包只验证了 MHGURecomp 0.23.5 Windows x64 的配套程序。版本不同，未安装")
        startup_install.verify(root, PAYLOAD)
    result = setup.run(root, action, progress)
    if action == "install":
        progress("登记 MHGURecomp 启动自检")
        try:
            with exclusive(root):
                setup.closed()
                startup_install.enable(root, PAYLOAD)
        except Exception as exc:
            raise ValueError("装备已适配，但启动自检登记未完成。请关闭游戏重试。\n" + str(exc)) from exc
    elif action == "undo" and not (root / STATE).exists():
        with exclusive(root):
            setup.closed()
            startup_install.disable(root, PAYLOAD)
        result["disabled"] = True
    return result


def nearby():
    for base in (EXE.parent, Path.cwd()):
        for path in (base, base/"MHGURecomp", base/"MHGURecomp/MHGURecomp"):
            if (path/setup.PROGRAM).is_file() and (path/"mods").is_dir():
                return str(path)
    return ""


class Window:
    def __init__(self, root):
        self.window = root
        self.inbox = queue.Queue()
        self.busy = False
        self.game = tk.StringVar(value=nearby())
        self.status = tk.StringVar(value="准备检查")
        root.title(f"{TITLE}   ·   v{setup.VERSION}")
        root.configure(bg="#f3f5f7")
        root.resizable(False, False)
        root.protocol("WM_DELETE_WINDOW", self.close)
        root.option_add("*Font", ("Microsoft YaHei UI", 10))
        header = tk.Frame(root, bg="#12293b", padx=25, pady=17)
        header.pack(fill="x")
        tk.Label(header, text="MHGU   /   No.55    •    EQUIPMENT", bg="#12293b",
                 fg="#70e3c7", font=("Segoe UI", 9, "bold")).pack(anchor="w")
        tk.Label(header, text="雷番装备助手  ·  启动自检", bg="#12293b",
                 fg="white", font=("Microsoft YaHei UI", 18, "bold")).pack(anchor="w")
        main = tk.Frame(root, bg="#f3f5f7", padx=25, pady=19)
        main.pack(fill="both")
        tk.Label(main, bg="#f3f5f7", fg="#253946", text="MHGURecomp 游戏目录").pack(anchor="w")
        row = tk.Frame(main, bg="#f3f5f7")
        row.pack(fill="x", pady=(6, 12))
        self.entry = ttk.Entry(row, textvariable=self.game, width=53, font=("Segoe UI", 10))
        self.entry.pack(side="left", fill="x", expand=True, ipady=4)
        self.buttons = []
        self.button(row, "选择目录", self.choose)
        tk.Label(main, bg="#f3f5f7", textvariable=self.status, fg="#046b5b",
                 font=("Microsoft YaHei UI", 11, "bold")).pack(anchor="w", pady=4)
        self.bar = ttk.Progressbar(main, mode="indeterminate", length=460)
        self.bar.pack(fill="x", pady=(0, 9))
        self.log = tk.Text(main, width=65, height=8, wrap="char", fg="#203448",
                           background="white", highlightthickness=1, highlightbackground="#d5dee5",
                           relief="flat", padx=12, pady=10, spacing3=4)
        self.log.pack(fill="x")
        self.show("请先退出游戏。适用于 MHGURecomp 0.23.5 和已核验的剑王、Adam 武器组件。\n"
                  "安装时备份存档和受影响文件，启用 No55Equipment 引擎模块。\n"
                  "以后正常启动游戏即检查并适配本机 Adam 更新。检查失败会停止本次启动。\n"
                  "保留原版程序和旧配装，不改写存档。")
        bottom = tk.Frame(main, bg="#f3f5f7")
        bottom.pack(fill="x", pady=(14, 0))
        self.button(bottom, "备份并安装自检", lambda: self.begin("install"), True)
        self.button(bottom, "只检查", lambda: self.begin("check"))
        self.button(bottom, "查看备份", self.backups)
        self.button(bottom, "关闭自检", lambda: self.begin("disable"))
        self.button(bottom, "撤销适配", lambda: self.begin("undo"))
        root.after(120, self.poll)

    def button(self, row, text, command, primary=False):
        button = tk.Button(row, text=text, command=command, relief="flat", borderwidth=0,
                           bg="#087264" if primary else "#e0e7ed",
                           fg="white" if primary else "#203448", cursor="hand2", padx=13, pady=7)
        button.pack(side="right" if primary or text=="选择目录" else "left", padx=(0, 6))
        self.buttons.append(button)

    def choose(self):
        folder = filedialog.askdirectory(parent=self.window, title="选择含 mhgurecomp.exe 的游戏目录")
        if folder:
            self.game.set(str(Path(folder)))

    def backups(self):
        folder = Path(self.game.get()) / VAULT
        if folder.is_dir():
            os.startfile(folder)
        else:
            self.show("此目录暂时没有助手创建的备份。")

    def show(self, message):
        self.log.configure(state="normal")
        self.log.delete("1.0", "end")
        self.log.insert("end", message)
        self.log.configure(state="disabled")

    def close(self):
        if not self.busy:
            self.window.destroy()

    def running(self, value):
        self.busy = value
        for button in self.buttons:
            button.configure(state="disabled" if value else "normal")
        self.entry.configure(state="disabled" if value else "normal")
        if value:
            self.bar.start(15)
        else:
            self.bar.stop()

    def begin(self, action):
        if self.busy:
            return
        if not self.game.get():
            self.choose()
            if not self.game.get():
                return
        if action == "disable" and not messagebox.askyesno(
                TITLE, "关闭自检会保留已适配的装备。下次更新 Adam 后请先重新运行安装器。确认关闭？"):
            return
        if action == "undo" and not messagebox.askyesno(
                TITLE, "撤销最近一次适配，保留后续存档。退回首次安装前会关闭自检。原始大归档可能导致四人读图崩溃。确认撤销？"):
            return
        self.running(True)
        self.show("正在核对本地文件，请勿同时启动游戏、解压模组或修改存档。")
        folder = self.game.get()

        def work():
            try:
                result = operate(folder, action, lambda text:self.inbox.put(("note", text)))
                self.inbox.put((action, result))
            except Exception as error:
                text = str(error) or type(error).__name__
                self.inbox.put(("error", text))

        threading.Thread(target=work, daemon=False).start()

    def poll(self):
        while not self.inbox.empty():
            action, result = self.inbox.get_nowait()
            if action == "note":
                self.status.set(result)
                continue
            self.running(False)
            if action == "error":
                self.status.set("操作已停止，请检查版本和备份")
                self.show(result + "\n\n未启动游戏。请勿删除备份或在武器缺失时覆盖旧档。")
                continue
            title = ("已恢复中断前的配置" if result.get("recovered") else "已撤销上次适配")
            detail = ["存档未改写。"]
            if result.get("disabled"):
                title = "已关闭启动自检" if action == "disable" else "已撤销适配并关闭自检"
                detail.append("今后更新 Adam 前请重新安装自检。")
            elif action != "undo":
                title = "已通过核对"
                if action == "check":
                    title = "可进行适配，尚未安装" if result["changed"] else "装备数据有效，点击安装可启用或修复自检"
                elif action == "install":
                    title = "启动自检已启用"
                detail = [f"核对 {result['weapons']} 个武器编号，{result['files']} 个兼容文件。存档未改写。"]
                if action == "install":
                    detail.append("以后直接启动 MHGURecomp 即可。请勿移除已启用的 No55Equipment 模块。")
                if not result["known"]:
                    detail.append("检测到同结构新版。已通过静态校验，尚需在游戏中验证。")
            detail.extend(result["warnings"])
            if result.get("backup"):
                detail.append("备份位置\n" + result["backup"])
            self.status.set(title)
            self.show("\n".join(detail))
        self.window.after(120, self.poll)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--mode", choices=["check", "install", "undo", "disable"])
    parser.add_argument("--game", type=Path)
    parser.add_argument("--report", type=Path)
    args = parser.parse_args()
    if args.mode:
        # For regression fixtures. This path never starts the game or creates shortcuts.
        require(args.game and args.report and args.report.suffix == ".json", "缺少输出位置")
        path = args.report.resolve()
        require(not path.is_relative_to(args.game.resolve()) and not path.exists(), "报告路径冲突")
        with path.open("xb") as stream:
            try:
                result = operate(args.game, args.mode, lambda _:None)
            except Exception as error:
                stream.write(data(dict(error=str(error) or type(error).__name__)))
                return 1
            stream.write(data(result))
        return 0
    ctypes.windll.user32.SetProcessDPIAware()
    window = tk.Tk()
    Window(window)
    window.mainloop()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
