"""Optional offline UI. Only writes new files next to the user's chosen output."""
from pathlib import Path
import json
import sys
import tkinter as tk
from tkinter import filedialog, messagebox

from legacy_levels import ADDON, stage
from preflight import audit


def main():
    root = tk.Tk()
    root.withdraw()
    title = 'No.55 · 装备兼容分包'
    if sys.version_info < (3, 12) or not __debug__:
        messagebox.showerror(title, '请使用 Python 3.12 或更高版本，保留标准校验。')
        return
    source = filedialog.askdirectory(title='选择 mods 目录，已安装兼容层时只检查')
    if not source:
        return
    if (Path(source)/ADDON).is_dir():
        try:
            contracts = json.loads(Path(__file__).with_name('contracts.json').read_bytes())
            result = audit(Path(source), contracts, require_no55=True)
            if ADDON not in result['order']['active']:
                result['blockers'].append('No55-Equipment-Compat disabled')
        except (OSError, ValueError, KeyError, TypeError, AttributeError) as error:
            messagebox.showerror(title, f'检查未完成。\n{error}')
            return
        if result['blockers']:
            messagebox.showerror(title, '请先解决下列冲突，未改动任何文件。\n'+'\n'.join(result['blockers']))
        else:
            items = result['review']
            messagebox.showinfo(title, f'静态检查未发现已知阻断项。仍有 {len(items)} 项需要核对。\n'
                                '请对照说明核对已知差异。静态检查不能保证所有玩法可用。\n'+'\n'.join(items))
        return
    target = filedialog.askdirectory(title='选择游戏目录之外的输出位置')
    if not target:
        return
    destination = Path(target)/'No55-JW3-stage'
    try:
        folder = stage(Path(source), destination)
    except (ValueError, AssertionError, OSError, KeyError, TypeError) as error:
        messagebox.showerror(title, '生成失败，请勿使用未完成的文件。请检查版本和输出位置。\n'+str(error))
        return
    messagebox.showinfo(title, f'两份装备表与六个归档已生成。游戏和存档未改动。\n{folder}\n'
                        '安装前请按说明备份并移出新增武器合集中的原始大包。')


if __name__ == '__main__':
    main()
