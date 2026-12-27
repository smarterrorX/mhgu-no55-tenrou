"""Build the Duremudira overlay from local Frontier data, Vita tables and GU resources."""

import os
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent
sys.path.insert(0, str(ROOT.parents[1] / "tools"))
from frontier_monster import package_monster

from quest import TENROU_MAP, titles, prepare_quests
from surface import build_hd


def equipment(native, nx, dat):
    # The body-only recipe never imports NumPy or reads an XR archive.
    subprocess.run([os.getenv("NO55_PYTHON", sys.executable), ROOT / "gear/assemble.py",
                    nx, dat, native], check=True)


def build(finish_body):
    # No dedicated picker texture for em167. Borrow only the family illustration.
    package_monster(
        ROOT, titles, map_id=TENROU_MAP, spawn=(-114.0, 10000.0, -257.0),
        prepare_quests=prepare_quests, icon_species={114: 132}, finish_enemy=finish_body,
        finish_overlay=equipment if os.getenv("DUREMUDIRA_GEAR") == "1" else None,
    )


if __name__ == "__main__":
    build_hd(build)
