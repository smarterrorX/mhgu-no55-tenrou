"""Build and inspect the No.55 quest using only GU RomFS and this plugin's source."""

import json
from pathlib import Path
import struct
from tempfile import TemporaryDirectory

from tenrou import PLUGIN, TIERS, check_rates, difficulty_table, members, parser, read_member, u32
from frontier_monster import material_ids, quest_data, source_species
from frontier_quest import build_arena_quests, emit, quest_messages
from monster_port import actors
from quest import LOCALES, titles, prepare_quests

MANIFEST = "table/quest/duremudira.json"


def validate(native, config, base_hp, nan):
    entries = json.loads((native / MANIFEST).read_bytes())
    assert len(config["main_rewards"]) == 12 and config["quests"] == entries
    return [inspect(native, base_hp, nan, entry, tier)
            for entry, tier in zip(entries, TIERS, strict=True)]


def inspect(native, base_hp, nan, entry, tier):
    number, star = tier.number, tier.star
    assert entry == {
        "quest_id": number, "category": "hub", "star": star, "prowler": False,
        "group": [0, 0, int(star == 14)], "unlock": {"kind": "mirror", "quest_id": tier.source},
        "required_species": 114, "required_map": 74, "player_start_area": 0,
        "icons": [10167],
    }
    resources = {}
    for name, _, _, _, unpack in members((native / f"loc/arc/quest/q{number}.arc").read_bytes()):
        assert name not in resources
        resources[name] = unpack()

    def loose(name, suffix):
        data = resources[name]
        assert (native / Path(*name.split("\\")).with_suffix(suffix)).read_bytes() == data
        return data

    ext = loose(rf"loc\quest\questData\questData_{number}", ".ext")
    assert len(ext) == 369
    assert ext[16] == ext[31] == 1
    assert struct.unpack_from("<HH", ext, 32) == (114, 1)
    assert ext[40:46] == bytes(6) and ext[214:219] == bytes(5)
    assert (ext[18], ext[48]) == (star, tier.bank) and ext[53:85] == bytes(32)
    assert ext[23] == 5 and u32(ext, 49) == {3: 1200, 7: 1600, 14: 2900}[star]
    assert struct.unpack_from("<HB", ext, 109) == (100, 0)
    assert (u32(ext, 12) % 1_000_000) // 10_000 == 1
    check_rates(ext, tier, nan, base_hp)

    qdl = loose(rf"loc\quest\questLink\questLink_{number}", ".qdl")
    names = [qdl[p:p+16].split(b"\0")[0].decode("ascii") for p in range(12, len(qdl), 20)]
    assert names[:5] == ["b_m74em114_00"] + ["b_m00em000_00"] * 4
    lanes = [f"rem_{i}{number % 100000:05d}" for i in (7, 8, 9)]
    assert names[8:14] == [*lanes, "rem_000000", lanes[0], f"supp_{number}"]
    assert resources[rf"quest\supp\supp_{number}"] == struct.pack("<fI", 1., 1) + bytes(160)
    assert set(names[:14]) <= {n.split("\\")[-1] for n in resources}
    spawn = resources[r"quest\boss\setEmMain\b_m74em114_00"]
    assert struct.unpack_from("<I4x3f", spawn, 12) == (1, -114., 10000., -257.)
    rem = {n.split("\\")[-1]: data for n, data in resources.items() if n.startswith("quest\\rem\\")}
    assert set(rem) == set(names[8:13])
    rewards = set()
    for lane, first in zip(lanes[:2], [(34893, 15), ((21426, 21411, 21402)[number - 11010015], 5)], strict=True):
        data = rem[lane]
        assert data[8:10] == bytes((1, 12 if lane == lanes[0] else 9))
        rows = [struct.unpack_from("<HBB", data, 24 + 4 * i) for i in range(data[9])]
        assert rows[0][:2] == first and sum(w for _, _, w in rows) == 100
        rewards.update(x for x, _, _ in rows)
    assert len(rewards) == 21 and rewards.isdisjoint({30674, 21321, 31466})
    assert rewards & {21426, 21411, 21402} == {first[0]}
    assert all(rem[k] == struct.pack("<fI", 1., 1) + bytes(176) for k in (lanes[2], "rem_000000"))
    for lang in ("eng", "fre", "ger", "ita", "spa", "chS", "chT"):
        label = f"{number}_{lang}"
        assert (label.encode("ascii") + b"\0") in ext
        data = loose(rf"{lang}\quest\questData\questData_{label}", ".gmd")
        start, fields = quest_messages(data)
        assert data[40:start] == f"questData_{number}\0".encode()
        title, goal, story, _, client, failure = titles(number)[lang]
        assert fields[:4] == [title, client, story, LOCALES[lang][0]]
        if lang in ("chS", "chT"):
            assert fields[3] == ("极傲皇冰龙" if lang == "chS" else "極傲皇冰龍")
        assert fields[4:6] == [goal, failure]
        assert client and client != "MHF-Z" and story != goal
        assert ("五" if lang in ("chS", "chT") else "5") in fields[5].splitlines()[0]
    return resources


def main():
    cli = parser(__doc__, "romfs")
    cli.add_argument("--native", type=Path, help="Also check a packaged monster overlay's nativeNX")
    args = cli.parse_args()
    original = args.romfs / "nativeNX"
    [actor] = actors(PLUGIN / "port.toml")
    icon = 10000 + source_species(actor.profile["source"])
    assert (actor.species, actor.tag, icon) == (114, "em114_00", 10167)
    config = json.loads((PLUGIN / "quest.json").read_bytes())
    base_hp = actor.profile["combat"]["base_hp"]
    ids = material_ids((PLUGIN / "materials.json").read_bytes())
    materials = ids - {30674}  # the supply-only medicine is never a reward
    assert len(materials) == 30 and 30674 in ids
    assert {31466, 34893} <= materials and 21321 not in ids
    quests, manifest = quest_data(config, actor.species, icon, 74, ids)
    nan = difficulty_table(original)
    with TemporaryDirectory() as directory:
        native = Path(directory)
        build_arena_quests(original, native, quests, actor.species, actor.tag, 74, (-114., 10000., -257.), titles)
        prepare_quests(native, quests)
        emit(native, MANIFEST, manifest)
        expected = validate(native, config, base_hp, nan)
        print("Built three Tenrou quests. Checked unlocks, time, five faints, map, NAN, "
              f"empty initial supplies, {len(materials)} registered materials, zero zenny, all REMs and 7 locales.")
    if args.native:
        assert validate(args.native, config, base_hp, nan) == expected
        tex = args.native / "GUI/frontier/species/em114_00.tex"
        assert tex.read_bytes()[:4] == b"TEX\0"
        tune = read_member(args.native / "arc/enemy/em114_00.arc", r"enemy\data\em114_00_dttune", 0x48E8AC29)
        assert tune[:4] == b"DTT\0" and struct.unpack_from("<i", tune, 56)[0] == base_hp
        print("Packaged quests match source. Checked em114_00 icon and DTT base HP.")


if __name__ == "__main__":
    main()
