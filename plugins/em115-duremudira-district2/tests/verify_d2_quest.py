"""Build District II from GU templates and check loose, ARC and optional combined outputs."""
import argparse
import json
import math
from pathlib import Path
import struct
import sys
from tempfile import TemporaryDirectory

PLUGIN = Path(__file__).resolve().parents[1]
ROOT = PLUGIN.parents[1]
sys.path[:0] = [str(PLUGIN), str(ROOT / "tools")]
from frontier_monster import material_ids, quest_data, source_species
from frontier_quest import build_arena_quests, emit, members, quest_messages
from monster_port import actors
from quest import CARDS, SPAWN, prepare_quests, require_host, titles

NUMBER, MONSTER, MAP = 11010018, 115, 87
NAME = "duremudira_district2.json"
QUESTS = "table/quest/" + NAME
ITEMS = "table/item/" + NAME
LANGUAGES = {"chS", "chT", "eng", "fre", "ger", "ita", "spa"}
ORIGINAL_BODY = (
    (30728, 20), (30729, 30), (31465, 2), (31466, 1), (31467, 10),
    (31468, 20), (31469, 7), (31661, 5), (31662, 5),
)
BODY = (
    (30728, 23), (30729, 27), (34893, 20), (31465, 3), (31466, 1), (31467, 6),
    (31468, 8), (31469, 4), (31661, 4), (31662, 4),
)
REWARDS = ((417, 5, 2), (416, 2, 35), (415, 2, 25), (419, 1, 23), (444, 1, 15))
DISTRICT = ((34893, 15, 2), (30728, 1, 46), (31466, 1, 1), (30729, 1, 51))
ENTRY = {
    "quest_id": NUMBER, "category": "hub", "star": 14, "prowler": False,
    "group": [0, 0, 1], "unlock": {"kind": "mirror", "quest_id": 11408},
    "required_species": [MONSTER, 114], "required_map": MAP, "player_start_area": 0,
    "icons": [10145],
}


def u32(data, offset):
    return struct.unpack_from("<I", data, offset)[0]


def read_once(path, key, kind=None):
    [data] = [load() for name, typ, _, _, load in members(path.read_bytes())
              if name == key and (kind is None or typ == kind)]
    return data


def verify_source(expanded):
    # Read the PC table's selected entry. Never infer a family member's
    # loot from adjacent em132/em167 records or just the shared picture.
    data = expanded.read_bytes()
    icon = u32(data, 0x51C)
    assert [struct.unpack_from("<H", data, icon + 2 * n)[0] for n in (132, 145, 167)] == [114, 142, 142]
    row = u32(data, u32(data, 0x138) + 12 * 145)
    assert struct.unpack_from("<H", data, row)[0] == 0x42B
    assert struct.unpack_from("<HH2xHB", data, row + 24) == (4, 450, 1, 0)
    assert struct.unpack_from("<H", data, row + 40 + 30)[0] & 0x8000
    at = u32(data, u32(data, 0x120) + 4 * 0x42B)
    rolls = [struct.unpack_from("<HH", data, at + 4 * i) for i in range(len(ORIGINAL_BODY))]
    assert tuple((item + 20000, weight) for weight, item in rolls) == ORIGINAL_BODY
    assert u32(data, at + 4 * len(ORIGINAL_BODY)) == 0xffff
    print("PC em145: body index 1067, 9 drops, 4 carves, radius 450. Family icon source em132.")


def check_glyphs(nx, lang, fields):
    font = (nx / f"{lang}/GUI/02_common/font/font_festa.gfd").read_bytes()
    assert font[:4] == b"GFD\0"
    first = 0x49 + u32(font, 0x44)
    advance = {chr(u32(font, i)): font[i + 12] for i in range(first, first + 20 * u32(font, 0x1C), 20)}
    for index, (field, max_width) in enumerate(zip(fields[:6], (320, 240, 376, 240, 376, 376), strict=True)):
        lines = field.split("\r\n")
        assert all(lines) and len(lines) <= (7 if index == 2 else 2 if index == 5 else 1)
        for line in lines:
            assert not (set(line) - advance.keys()), (lang, index, line)
            assert sum(advance[c] for c in line) <= max_width, (lang, index, line)


def verify_quest(native, nx):
    assert json.loads((native / QUESTS).read_bytes()) == [ENTRY]
    packed = {}
    for key, _, _, _, unpack in members((native / f"loc/arc/quest/q{NUMBER}.arc").read_bytes()):
        assert key not in packed, key
        packed[key] = unpack()

    def loose(key, ext):
        data = packed[key]
        assert data == (native / (key.replace("\\", "/") + ext)).read_bytes(), key
        return data

    ext = loose(rf"loc\quest\questData\questData_{NUMBER}", ".ext")
    assert len(ext) == 369 and u32(ext, 12) == NUMBER
    assert (ext[16], ext[18], ext[20], ext[22], ext[23], ext[31], ext[48]) == (1, 14, 87, 50, 5, 1, 4)
    assert struct.unpack_from("<HH", ext, 32) == (MONSTER, 1)
    assert ext[40:46] == bytes(6) and ext[214:219] == bytes(5)
    assert u32(ext, 49) == 2900 and ext[53:85] == bytes(32)
    assert struct.unpack_from("<H", ext, 100)[0] == MONSTER and not any(ext[113:165])
    assert ext[105:109] == bytes((30, 139, 126, 0))
    assert struct.unpack_from("<HB", ext, 109) == (100, 0)
    nan = read_once(nx / "loc/arc/resident.arc", r"enemy\resident\em_nando_tbl")
    assert nan[:4] == b"NAN\0" and len(nan) == 16 + 32 * u32(nan, 8)
    for col, expected in enumerate((1., 20.50, .40)):
        value, = struct.unpack_from("<f", nan, 16 + 32 * ext[105 + col] + 4 * col)
        assert math.isclose(value, expected, abs_tol=1e-6)

    qdl = loose(rf"loc\quest\questLink\questLink_{NUMBER}", ".qdl")
    assert len(qdl) == 308
    labels = [qdl[at:at + 16].split(b"\0")[0].decode() for at in range(12, len(qdl), 20)]
    assert labels[:5] == ["b_m87em115_00"] + ["b_m00em000_00"] * 4
    assert labels[8:14] == ["rem_710018", "rem_810018", "rem_910018",
                            "rem_000000", "rem_000000", f"supp_{NUMBER}"]
    assert set(labels[:14]) <= {k.split("\\")[-1] for k in packed}
    boss = packed[r"quest\boss\setEmMain\b_m87em115_00"]
    assert struct.unpack_from("<I4x3f", boss, 12) == (1, -114., 10000., -257.)
    assert packed[rf"quest\supp\supp_{NUMBER}"] == struct.pack("<fI", 1., 1) + bytes(160)
    rem = {k.rsplit("\\", 1)[1]: data for k, data in packed.items() if k.startswith("quest\\rem\\")}
    assert set(rem) == set(labels[8:13])
    assert all(rem[k] == struct.pack("<fI", 1., 1) + bytes(176) for k in labels[10:13])
    for key, expected in zip(labels[8:10], (REWARDS, DISTRICT), strict=True):
        lane = rem[key]
        assert lane[8:10] == bytes((1, len(expected))) and len(lane) == 184
        assert tuple(struct.unpack_from("<HBB", lane, 24 + 4 * n) for n in range(lane[9])) == expected
        assert u32(lane, 24 + 4 * lane[9]) == 0xff000000 and sum(x[2] for x in expected) == 100

    assert CARDS.keys() == LANGUAGES
    for lang in sorted(LANGUAGES):
        label = f"{NUMBER}_{lang}"
        assert (label + "\0").encode() in ext
        card = loose(rf"{lang}\quest\questData\questData_{label}", ".gmd")
        start, fields = quest_messages(card)
        assert card[40:start] == f"questData_{NUMBER}\0".encode()
        title, goal, story, monster, client, fail = CARDS[lang]
        assert fields[:6] == [title, client, story, monster, goal, fail]
        assert monster == {"chS": "冰皇龙（第二区）", "chT": "冰皇龍（第二區）"}.get(lang, "Duremudira")
        assert ("五" if lang.startswith("ch") else "5") in fail
        check_glyphs(nx, lang, fields)
    return packed


def verify_banks(native):
    arc = native / "arc/enemy/em115_00.arc"
    needed = {rf"enemy\hagi\hagi_s{n}_em115_00" for n in range(5)}
    parts = {}
    for name, kind, _, _, load in members(arc.read_bytes()):
        if name in needed or name in (r"enemy\data\em115_00_dttune", r"enemy\dt_base\em115_00_dtbparts"):
            assert name not in parts and (name not in needed or kind == 0x33A84E14)
            parts[name] = load()
    dtt = parts[r"enemy\data\em115_00_dttune"]
    assert dtt[:4] == b"DTT\0" and u32(dtt, 56) == 30000
    dtp = parts[r"enemy\dt_base\em115_00_dtbparts"]
    assert dtp[:4] == b"DTP\0" and dtp[10] == 1 and dtp[13] == 0
    offset = 77 + 4 * dtp[8] + 13 * dtp[9]
    assert len(dtp) == offset + 12
    assert struct.unpack_from("<BB2xf1xB", dtp, offset) == (0, 4, 450., 255)
    for key in needed:
        psb = parts[key]
        assert len(psb) == 346 and psb[:4] == b"\x03\x01\x12\x14"
        assert (psb[4], psb[5], psb[8], psb[14]) == (len(BODY) + 1, 0, 255, 255)
        for n, (item, chance) in enumerate(BODY):
            assert struct.unpack_from("<BBH", psb, 26 + 4 * n) == (chance, 3 if item == 34893 else 1, item)
        assert psb[26 + 4 * len(BODY):] == b"\xff\xff\0\0" * (80 - len(BODY))


def main():
    if not __debug__:
        raise SystemExit("Run without -O")
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("romfs", type=Path)
    cli.add_argument("--mhfdat", type=Path, help="Expanded local PC mhfdat, not the compressed .bin")
    cli.add_argument("--native", type=Path, help="The packaged nativeNX overlay")
    cli.add_argument("--combined", action="store_true", help="Also require the retained em114 items and icon")
    args = cli.parse_args()
    if args.combined and args.native is None:
        cli.error("--combined requires --native")
    if args.mhfdat:
        verify_source(args.mhfdat)
    nx = args.romfs / "nativeNX"
    [actor] = actors(PLUGIN / "port.toml")
    source = source_species(actor.profile["source"])
    assert (source, actor.species, actor.tag, actor.profile["combat"]["base_hp"]) == (145, 115, "em115_00", 30000)
    local = (PLUGIN / "materials.json").read_bytes()
    fossils = material_ids(local)
    assert len(json.loads(local)["items"]) == 2 and fossils == {30728, 30729}
    provider = PLUGIN.parent / "em114-duremudira/materials.json"
    assert not (material_ids(provider.read_bytes()) & fossils)
    shared = {v["id"] for v in json.loads(provider.read_bytes())["items"] if not v.get("supply")}
    assert {k for k, _ in BODY} - fossils == shared
    gathering = json.loads((PLUGIN / "gathering.json").read_bytes())
    assert gathering == {"materials_from": ["em114-duremudira"], "body": {"count": 4, "items": [
        {"item": item, "weight": w, "quantity": 3 if item == 34893 else 1} for item, w in BODY
    ]}}
    assert sum(w for _, w in BODY) == 100
    config = json.loads((PLUGIN / "quest.json").read_bytes())
    quests, manifest = quest_data(config, actor.species, 10000 + source, MAP, fossils)
    with TemporaryDirectory() as tmp:
        native = Path(tmp)
        build_arena_quests(nx, native, quests, actor.species, actor.tag, MAP, SPAWN, titles)
        prepare_quests(native, quests)
        emit(native, QUESTS, manifest)
        assert json.loads(manifest)[0]["required_species"] == MONSTER
        require_host(native, nx, None)
        expected = verify_quest(native, nx)
        print("District II: 11010018, m87, 11408 mirror, 50 minutes, five faints, spawn, 7 cards and 10 tower drops.")
    if args.native:
        assert verify_quest(args.native, nx) == expected
        assert (args.native / ITEMS).read_bytes() == local
        ico = args.native / "GUI/frontier/species/em115_00.tex"
        assert ico.read_bytes()[:4] == b"TEX\0"
        verify_banks(args.native)
        if args.combined:
            assert (args.native / "table/item/duremudira.json").read_bytes() == provider.read_bytes()
            assert (ico.parent / "em114_00.tex").read_bytes() == ico.read_bytes()
            installed = [item["id"] for file in (args.native / "table/item").rglob("*.json")
                         for item in json.loads(file.read_bytes())["items"]]
            assert all(installed.count(item) == 1 for item, _ in BODY)
            old = (args.native / "loc/quest/questData/questData_11010017.ext").read_bytes()
            new = (args.native / f"loc/quest/questData/questData_{NUMBER}.ext").read_bytes()
            assert old[105:109] == new[105:109] == bytes((30, 139, 126, 0))
            prior = json.loads((args.native / "table/quest/duremudira.json").read_bytes())
            assert [r["quest_id"] for r in prior] == [11010015, 11010016, 11010017]
        print("Packaged data match, including DTT, DTP, all five PSB banks and fossil IDs.")
    print("G4 NAN attack 20.50 and defense 0.40. Runtime HP debits and payouts require ARM or game checks.")


if __name__ == "__main__":
    main()
