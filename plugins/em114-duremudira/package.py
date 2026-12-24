"""Build the Duremudira overlay from local Frontier data, Vita tables and GU resources."""

import argparse
import os
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent
sys.path.insert(0, str(ROOT.parents[1] / "tools"))
from frontier_monster import package_monster

from quest import titles, prepare_quests
from surface import build_hd


def build(finish_body):
    # The upstream build owns the staging directory. Finish both optional
    # mesh refinement and gear inside its callback, before publication.
    inputs = argparse.ArgumentParser(add_help=False, allow_abbrev=False)
    # Flags accepted by frontier_monster can precede the positional ROMFS.
    # Consume their values here and leave all validation to the upstream parser.
    inputs.add_argument("--output", "--python", "--vita", dest="unused")
    inputs.add_argument("romfs", type=Path, nargs="?")
    inputs.add_argument("--dat", type=Path, default=os.getenv("MHFZ_DAT"))
    opt, _ = inputs.parse_known_args()

    def finish(enemy):
        finish_body(enemy)
        subprocess.run([os.getenv("NO55_PYTHON", sys.executable), ROOT / "gear/assemble.py",
                        opt.romfs.resolve() / "nativeNX", opt.dat.resolve(), enemy.parents[2]],
                       check=True)

    # No dedicated picker texture for em167. Borrow only the family illustration.
    package_monster(
        ROOT, titles, map_id=71, spawn=(0.0, 0.0, 0.0),
        prepare_quests=prepare_quests, icon_species={114: 132}, finish_enemy=finish,
    )


if __name__ == "__main__":
    build_hd(build)
