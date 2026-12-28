"""Build the District II overlay with the Frontier converter and GU quest templates."""
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parent
sys.path.insert(0, str(ROOT.parents[1] / "tools"))
import atlas
from frontier_monster import package_monster
from quest import MAP, SPAWN, SPECIES, prepare_quests, require_host, titles


if __name__ == "__main__":
    # mhfdat +0x51c maps em145 to 142 (no picker image). The family
    # illustration comes from em132, while GU registers icon 10145.
    package_monster(ROOT, titles, map_id=MAP, spawn=SPAWN, prepare_quests=prepare_quests,
                    icon_species={SPECIES: 132}, finish_enemy=atlas.finish_enemy, finish_overlay=require_host)
