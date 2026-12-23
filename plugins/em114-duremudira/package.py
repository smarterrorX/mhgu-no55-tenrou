"""Build the Duremudira overlay from local Frontier data, Vita tables and GU resources."""

import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent
sys.path.insert(0, str(ROOT.parents[1] / "tools"))
from frontier_monster import package_monster

from quest import titles, prepare_quests
from surface import build_hd


def build(finish_body):
    # No dedicated picker texture for em167. Borrow only the family illustration.
    package_monster(
        ROOT, titles, map_id=71, spawn=(0.0, 0.0, 0.0),
        prepare_quests=prepare_quests, icon_species={114: 132}, finish_enemy=finish_body,
    )


if __name__ == "__main__":
    build_hd(build)
