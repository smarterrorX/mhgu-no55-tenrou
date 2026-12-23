"""Portable installer and launch-time update check for MHGURecomp on Windows."""
import argparse
import ctypes
import os
from pathlib import Path
import queue
import subprocess
import sys
import threading
import tkinter as tk
from tkinter import filedialog, messagebox, ttk

import equipment_setup as setup
from equipment_store import STATE, VAULT, data, require
from equipment_windows import install_launcher, launcher_path

EXE = Path(sys.executable).resolve()
TITLE = "雷番装备助手"
PLAY = EXE.name.lower() == setup.LAUNCHER.lower()


def operate(folder, action, progress, shortcut=False):
    root = setup.get_root(folder)
    if action == "install":
        launcher_path(root)
    result = setup.run(root, "install" if action == "play" else action, progress)
    if action == "install":
        try:
            message = install_launcher(root, shortcut)
            if message:
                result["warnings"].append(message)
        except Exception as error:
            result["warnings"].append("已完成装备适配，创建启动入口失败，请重新运行安装。\n" + str(error))
    return result


def start_game(root):
    setup.closed()
    # PyInstaller temporarily adds its extraction folder to the DLL search path.
    # Restore normal resolution for the user's game.
    ctypes.windll.kernel32.SetDllDirectoryW(None)
    env = {k:v for k,v in os.environ.items() if not k.startswith("_PYI_")
           and k not in ("TCL_LIBRARY", "TK_LIBRARY", "_MEIPASS2")}
    subprocess.Popen([str(root / setup.PROGRAM)], cwd=root, env=env)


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
        self.game = tk.StringVar(value=str(EXE.parent) if PLAY else nearby())
        self.status = tk.StringVar(value="准备检查")
        self.shortcut = tk.BooleanVar(value=True)
        root.title(f"{TITLE}   ·   v{setup.VERSION}")
        root.configure(bg="#f3f5f7")
        root.resizable(False, False)
        root.protocol("WM_DELETE_WINDOW", self.close)
        root.option_add("*Font", ("Microsoft YaHei UI", 10))
        header = tk.Frame(root, bg="#12293b", padx=25, pady=17)
        header.pack(fill="x")
        tk.Label(header, text="MHGU   /   No.55    •    EQUIPMENT", bg="#12293b",
                 fg="#70e3c7", font=("Segoe UI", 9, "bold")).pack(anchor="w")
        tk.Label(header, text="启动前装备检查" if PLAY else "雷番装备助手", bg="#12293b",
                 fg="white", font=("Microsoft YaHei UI", 18, "bold")).pack(anchor="w")
        main = tk.Frame(root, bg="#f3f5f7", padx=25, pady=19)
        main.pack(fill="both")
        tk.Label(main, bg="#f3f5f7", fg="#253946", text="MHGURecomp 游戏目录").pack(anchor="w")
        row = tk.Frame(main, bg="#f3f5f7")
        row.pack(fill="x", pady=(6, 12))
        self.entry = ttk.Entry(row, textvariable=self.game, width=53, font=("Segoe UI", 10))
        self.entry.pack(side="left", fill="x", expand=True, ipady=4)
        self.buttons = []
        if not PLAY:
            self.button(row, "选择目录", self.choose)
        else:
            self.entry.configure(state="readonly")
        tk.Label(main, bg="#f3f5f7", textvariable=self.status, fg="#046b5b",
                 font=("Microsoft YaHei UI", 11, "bold")).pack(anchor="w", pady=4)
        self.bar = ttk.Progressbar(main, mode="indeterminate", length=460)
        self.bar.pack(fill="x", pady=(0, 9))
        self.log = tk.Text(main, width=65, height=8, wrap="char", fg="#203448",
                           background="white", highlightthickness=1, highlightbackground="#d5dee5",
                           relief="flat", padx=12, pady=10, spacing3=4)
        self.log.pack(fill="x")
        self.show("请先退出游戏。需要已启用剑王、Adam 武器配套和新增武器合集。\n"
                  "助手会备份原文件和存档，检查旧配装，再生成适配文件。不会修改存档。\n"
                  "以后通过 No55-Play.exe 或桌面图标启动，自动检查已装更新。")
        if not PLAY:
            tk.Checkbutton(main, text="在桌面创建「MHGU 雷番装备自检」快捷方式",
                           bg="#f3f5f7", activebackground="#f3f5f7", variable=self.shortcut,
                           padx=0).pack(anchor="w", pady=(8, 0))
        bottom = tk.Frame(main, bg="#f3f5f7")
        bottom.pack(fill="x", pady=(14, 0))
        self.button(bottom, "检查并启动" if PLAY else "备份并一键安装",
                    lambda: self.begin("play" if PLAY else "install"), True)
        if not PLAY:
            self.button(bottom, "只检查", lambda: self.begin("check"))
            self.button(bottom, "撤销上次适配", lambda: self.begin("undo"))
        self.button(bottom, "查看备份", self.backups)
        root.after(120, self.poll)
        if PLAY:
            root.after(180, lambda: self.begin("play"))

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
        if not PLAY:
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
        if action == "undo" and not messagebox.askyesno(
                TITLE, "仅撤销最近一次适配，保留后续存档和启动入口。原始大归档可能导致四人读图崩溃。确认撤销？"):
            return
        self.running(True)
        self.show("正在核对本地文件，请勿同时启动游戏、解压模组或修改存档。")
        folder, shortcut = self.game.get(), self.shortcut.get()

        def work():
            try:
                result = operate(folder, action, lambda text:self.inbox.put(("note", text)), shortcut)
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
            if action != "undo":
                title = "已通过核对"
                if action == "check":
                    title = "可进行适配，尚未安装" if result["changed"] else "安装有效，无需更新"
                elif action == "install":
                    title = "安装完成" if result["changed"] else "已经是当前适配版本"
                detail = [f"核对 {result['weapons']} 个武器编号，{result['files']} 个兼容文件。存档未改写。"]
                if action == "install":
                    detail.append("以后请用 No55-Play.exe 或新建的桌面图标启动。")
                if not result["known"]:
                    detail.append("检测到同结构新版。已通过静态校验，尚需在游戏中验证。")
            detail.extend(result["warnings"])
            if result.get("backup"):
                detail.append("备份位置\n" + result["backup"])
            self.status.set(title)
            self.show("\n".join(detail))
            if action == "play":
                if result["changed"] and (result["warnings"] or not result["known"]):
                    if not messagebox.askyesno(TITLE, "\n".join(detail) + "\n\n确认继续启动？"):
                        continue
                try:
                    start_game(setup.get_root(self.game.get()))
                except Exception as error:
                    self.status.set("游戏未能启动")
                    self.show(str(error))
                else:
                    self.window.destroy()
                    return
        self.window.after(120, self.poll)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--mode", choices=["check", "install", "undo"])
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
