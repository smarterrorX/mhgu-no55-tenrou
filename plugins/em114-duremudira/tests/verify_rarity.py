"""Exercise the description → stat transition for every current and saved weapon ID."""
from unicorn.arm_const import UC_ARM_REG_SP

from tenrou_replay import TenrouGame, boot, replay_parser
from verify_element_panels import PAGES
from verify_forge import SAVE, character_save, prepare, select_character
from verify_weapon_views import presentation, special_tables, stub


def verify(args):
    g, _, roster = prepare(args.elf.read_bytes(), args.sdk, args.native, PAGES)
    TenrouGame.prepare(g, PAGES)
    boot(g, args.plugin, 0x5000000)
    panel, cursor, catalog, labels, numbers, shown = presentation(g)
    special_tables(g, catalog)
    for ptr in (0x1899458, 0x1899220):
        if not g.get(ptr):
            g.put(ptr, g.alloc(64))
    # The font and message resources are not loaded by the ARM fixture.
    # Record the final text, formatting integer and palette separately.
    colors = {}

    def formatted(_, group, part, fmt):
        if (group, part) == (17, 4):
            assert g.string(fmt) == "M9/508"
            arg = g.get(g.cpu.reg_read(UC_ARM_REG_SP))
            labels[group, part] = f"RARE {arg}"

    def native_badge(_, group, part, index):
        labels[group, part] = "RARE X" if index == 10 else f"RARE {index + 1}"
        colors[group, part] = index

    stub(g, 0x56E7B8, formatted)
    stub(g, 0x56E704, native_badge)
    stub(g, 0x560EF0, lambda _p, index, *_: index)
    stub(g, 0x56E6FC, lambda _p, group, part, tint: colors.update({(group, part): tint}))
    stub(g, 0x13C208, lambda *_: 0)
    record = g.get(0x1885B58) + 124 + 24
    g.put(record + 4, 11 | 1 << 16)
    g.put(record + 16, 4)
    original = bytes(g.cpu.mem_read(record, 44))

    def draw(index):
        g.cpu.mem_write(cursor + 13, bytes([index]))
        g.run(0x57F468, panel, record, 0, 0, 0, 0x10048, 0, 0)
        assert bytes(g.cpu.mem_read(record, 44)) == original
        return g.get(panel + 248)

    confirmed = []
    external = []
    for ident, (kind, item) in sorted(roster.items()):
        assert item["rarity"] == 11
        for rank in range(3):
            g.files[SAVE] = character_save({}, equipment=ident, upgrade=rank)
            select_character(g, 0)
            assert g.run(0x57EDAC, record, 0, 0x8048)
            labels.clear()
            colors.clear()
            numbers.clear()
            shown.clear()
            assert draw(1) == 5
            badge = labels.get((17, 4))
            if kind >= 16 and args.stock_extension and badge == "M1/30":
                assert numbers[17, 7] == rank + 1
                external.append((ident, rank + 1))
            else:
                assert (badge, colors.get((17, 4))) == ("RARE 11", 10), (ident, rank, badge, colors)
                assert not shown.get((17, 7)), (ident, rank, shown)
                confirmed.append((ident, rank + 1))
            assert draw(0) == (2 if kind in (4, 6, 10) else 1)
            assert numbers[17, 7] == rank + 1
            assert labels.get((17, 4)) != "RARE 11"
    assert len(confirmed) + len(external) == 153
    assert len(external) in (0, 27)
    print(f"R11 rendered: {len(confirmed)}. External controller shows level only: {len(external)}.")
    print("Retained 153 level transitions and untouched equipment records.")


if __name__ == "__main__":
    cli = replay_parser(__doc__, "native", "sdk", "plugin")
    cli.add_argument("--stock-extension", action="store_true",
                     help="Also record providers showing the level on extension description pages.")
    verify(cli.parse_args())
