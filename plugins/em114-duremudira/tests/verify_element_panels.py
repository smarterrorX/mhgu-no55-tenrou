"""Check GU equipment pages on the original record, not the JSON or a mock panel."""
from tenrou_replay import TenrouGame, boot, replay_parser
from verify_forge import SAVE, character_save, prepare, select_character
from verify_weapon_views import presentation, special_tables, stub
from verify_venom import expected
from verify_erosion import HOOKS

PAGES = HOOKS | {0x586398, 0x57F468, 0x57EDAC}


def verify(args):
    g, _, roster = prepare(args.elf.read_bytes(), args.sdk, args.native, PAGES)
    TenrouGame.prepare(g, PAGES)
    boot(g, args.plugin, 0x5000000)
    panel, cursor, catalog, labels, numbers, shown = presentation(g)
    special_tables(g, catalog)
    if g.get(0x1899458) == 0:
        g.put(0x1899458, g.alloc(64))
    stub(g, 0x13C208, lambda *_: 0)
    record = g.get(0x1885B58) + 124 + 24
    g.put(record + 4, 11 | 1 << 16)
    g.put(record + 16, 4)
    old = bytes(g.cpu.mem_read(record, 44))
    cases = 0
    for ident, (kind, item) in sorted(roster.items()):
        ranged = kind in (4, 6, 10)
        group = 4 if ranged else 2
        for rank, level in enumerate(item["levels"]):
            g.files[SAVE] = character_save({}, equipment=ident, upgrade=rank)
            select_character(g, 0)
            g.cpu.mem_write(cursor + 13, b"\0")
            labels.clear()
            numbers.clear()
            shown.clear()
            assert g.run(0x57EDAC, record, 0, 0x8048)
            g.run(0x57F468, panel, record, 0, 0, 0, 0x10048, 0, 0)
            case = (ident, kind, rank, labels, numbers)
            assert g.get(panel + 248) == (2 if ranged else 1), case
            assert bytes(g.cpu.mem_read(record, 44)) == old, case
            assert numbers[group, 2] == level["attack"], case
            assert numbers[17, 7] == rank + 1, case
            cases += 1
            if 16720 <= ident <= 16738:
                assert not any(v in ("毒积蓄", "冰弹+毒", "雷弹+毒") for v in labels.values()), case
                continue
            ice = ident < 16720
            dose = expected(kind, rank)
            if kind not in (4, 6):
                assert g.run(0xDB984, record, 0) == (5 if ice else 3), case
                assert g.run(0xDBA5C, record, 0) == level["element_value"], case
            if kind in (11, 16, 17, 18):
                assert g.run(0xDB984, record, 1) == 6 and g.run(0xDBA5C, record, 1) == dose, case
                assert labels[2, 5] == "M9/272" and numbers[2, 6] == dose, case
                assert labels[2, 43] != labels[2, 5] and numbers[2, 44] == level["element_value"], case
            else:
                title = ("冰弹+毒" if ice else "雷弹+毒") if kind in (4, 6) else "毒积蓄"
                name, value = (12, 14) if ranged else (30, 32)
                assert shown[group, name] and shown[group, value], case
                assert labels[group, name] == title and numbers[group, value] == dose, case
    assert cases == 153
    print("GU 57F468: 102 mixed and 51 legacy pages, projected records read only.")


if __name__ == "__main__":
    verify(replay_parser(__doc__, "native", "sdk", "plugin").parse_args())
