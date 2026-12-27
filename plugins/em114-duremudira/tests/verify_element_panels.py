"""Replay both GU stat panels, optional controllers and final widget state."""
from pathlib import Path

from tenrou_replay import TenrouGame, boot, replay_parser
from verify_forge import SAVE, character_save, prepare, select_character
from verify_weapon_views import presentation, special_tables, stub
from verify_venom import expected
from verify_erosion import HOOKS

DISPATCH = 0x57F5AC
PAGES = HOOKS | {DISPATCH, 0x57F468, 0x57EDAC}
DUAL = (11, 16, 17, 18)
COMPACT = (8, 9, 12, 14)


def spaced(ice, amount):
    digits = str(amount)
    assert 1 <= len(digits) <= 3
    return ("冰" if ice else "雷") + "  " * (4 - len(digits)) + digits


def verify(args):
    controller = getattr(args, "shell_levels", None)
    paired = getattr(args, "paired", None)
    adam = getattr(args, "adam", None)
    after = getattr(args, "after", False)
    pages = PAGES | ({0x47631C} if controller else set())
    g, _, roster = prepare(args.elf.read_bytes(), args.sdk, args.native, pages)
    TenrouGame.prepare(g, pages)
    if adam:
        boot(g, adam, 0x6300000)

    def extensions():
        if paired:
            boot(g, paired, 0x6400000)
        if controller:
            boot(g, controller, 0x6500000)

    if not after:
        extensions()
    previous = g.hooks.get(DISPATCH)
    boot(g, args.plugin, 0x5000000)
    start = g.hooks[DISPATCH]
    resume = previous or g.trampolines[DISPATCH]
    assert start != previous and start != resume
    if after:
        extensions()

    shell = any("[em114-shelling] enabled=true" in msg for _, msg in g.logs)
    assert shell == bool(controller), (controller, g.logs[-8:])
    print("Native bowguns, shell levels", shell, "extensions last", after, flush=True)
    panel, cursor, catalog, labels, numbers, shown = presentation(g)
    special_tables(g, catalog)
    for address in (0x1899458, 0x1899220):
        if not g.get(address):
            g.put(address, g.alloc(64))
    stub(g, 0x13C208, lambda *_: 0)
    # The base fixture records only text for 56EA08. GU shows that part too.
    colors = {}

    def reveal(_, group, part, value):
        labels[group, part] = g.string(value)
        shown[group, part] = 1

    stub(g, 0x56EA08, reveal)
    stub(g, 0x560E90, lambda _palette, color, *_: color)
    stub(g, 0x56E6FC, lambda _, k, i, v: colors.update({(k, i): v}))

    record = g.get(0x1885B58) + 124 + 24
    g.put(record + 4, 11 | 1 << 16)
    g.put(record + 16, 4)
    old = bytes(g.cpu.mem_read(record, 44))

    def equip(ident, rank):
        g.files[SAVE] = character_save({}, equipment=ident, upgrade=rank)
        select_character(g, 0)
        g.cpu.mem_write(cursor + 13, b"\0")
        assert g.run(0x57EDAC, record, 0, 0x8048)

    def draw(first=record, second=0, clear=True):
        if clear:
            for store in (labels, numbers, shown, colors):
                store.clear()
        other = second - 24 if second else 0
        g.run(0x57F468, panel, first, second, 0, other, 0x14048 if second else 0x10048, 0, 0)
        assert bytes(g.cpu.mem_read(record, 44)) == old

    def native_page(first=record, second=0):
        # Bypass only No.55 for the reference draw. Keep all SDK and optional
        # controller hooks in their original order, including late callbacks.
        from unicorn import UC_HOOK_CODE
        from unicorn.arm_const import UC_ARM_REG_PC

        # Return temporary control ownership before the clean reference
        # measurement. The separate scrolling test deliberately skips this.
        g.run(DISPATCH, panel, first, 0, 0, 0, 0)

        def dispatch(cpu, *_):
            cpu.reg_write(UC_ARM_REG_PC, resume)

        h = g.cpu.hook_add(UC_HOOK_CODE, dispatch, begin=start, end=start)
        try:
            draw(first, second)
            return tuple(v.copy() for v in (labels, numbers, shown, colors))
        finally:
            g.cpu.hook_del(h)

    checked = dual = legacy = controls = guns = 0
    for ident, (kind, item) in sorted(roster.items()):
        ranged = kind in (4, 6, 10)
        group = 4 if ranged else 2
        for rank, level in enumerate(item["levels"]):
            equip(ident, rank)
            stock = native_page()
            draw()
            case = (ident, kind, rank, labels, numbers)
            assert g.get(panel + 248) == (2 if ranged else 1), case
            assert numbers[group, 2] == level["attack"], case
            assert numbers[17, 7] == rank + 1, case
            if 16720 <= ident <= 16738:
                assert stock == (labels, numbers, shown, colors), case
                legacy += 1
                continue

            if kind in (4, 6):
                assert stock == (labels, numbers, shown, colors), case
                assert not shown[4, 20] and shown[4, 28], case
                assert all(g.run(0xDB984, record, hand) == 0 for hand in (0, 1)), case
                guns += 1
                continue
            ice = ident < 16720
            dose = expected(kind, rank)
            assert g.run(0xDB984, record, 0) == (5 if ice else 3), case
            assert g.run(0xDBA5C, record, 0) == level["element_value"], case
            if kind in DUAL:
                assert g.run(0xDB984, record, 1) == 6 and g.run(0xDBA5C, record, 1) == dose, case
                assert labels[2, 5] == "M9/272" and numbers[2, 6] == dose, case
                assert labels[2, 43] != labels[2, 5] and numbers[2, 44] == level["element_value"], case
                assert stock == (labels, numbers, shown, colors), case
                dual += 1
                continue

            if ranged:
                allowed = {(4, i) for i in (20, 21, 25, 26)}
                label, number = 25, 26
                assert labels[4, 21] == spaced(ice, level["element_value"]), case
                assert not shown[4, 28], case
                assert shown[4, 20] and shown[4, 21], case
            else:
                allowed = {(2, i) for i in (5, 6, 38, 41, 42, 43, 44)}
                label, number = 5, 6
                if kind in COMPACT:
                    # These pixels belong to the phial, shell type or notes.
                    # A dual layout may pass every text assertion and still
                    # print the primary value over the other control.
                    assert not any(shown[2, i] for i in (41, 42, 43, 44)), case
                    assert shown[2, 38] and labels[2, 38] == spaced(ice, level["element_value"]), case
                else:
                    assert not shown[2, 38] and all(shown[2, i] for i in (41, 42, 43, 44)), case
                    assert labels[2, 42] == stock[0][2, 38] and labels[2, 43] == stock[0][2, 5], case
                    assert numbers[2, 44] == stock[1][2, 6] == level["element_value"], case
                    assert colors[2, 44] == stock[3][2, 6], case
                if kind == 9:
                    # DC80C reads GU's raw class bits. Only the SDK's
                    # transient projected record is a gunlance here.
                    assert stock[1][2, 52] == level["shoot_level"] + 1, case
                    assert numbers[2, 52] == (7 + rank if shell else (2, 3, 5)[rank]), case
                    if shell:
                        allowed.add((2, 52))
            assert labels[group, label] == "毒" and numbers[group, number] == dose, case
            assert shown[group, label] and shown[group, number], case
            for before, current in zip(stock, (labels, numbers, shown, colors)):
                for cell in (before.keys() | current.keys()) - allowed:
                    assert before.get(cell) == current.get(cell), (cell, before, current, case)
            checked += 1

    # Do not reset the presentation maps between switches. A user can enter
    # the equipment box and scroll each panel before the UI object is destroyed.
    sequence = (16703, 16743, 16711, 16751, 16723, 16704, 16746, 16710,
                16744, 16724, 16750, 16730, 16710, 16706, 16726, 16709,
                16729, 16749, 16716, 16708, 16712, 16714, 16723)
    for ident in sequence:
        equip(ident, 0)
        draw(clear=False)
        # 4:24 sits next to the glyph for poison. Writing there leaves
        # overlapping captions both on the bow and on the restored old bow.
        assert labels.get((4, 24)) not in ("M1/55", spaced(True, 23), spaced(False, 23))
        if ident == 16723:
            assert not shown[2, 43] and not shown[2, 44]
            assert labels[2, 5] == "M9/272" and numbers[2, 6] == 23
        elif ident in (16704, 16706, 16744, 16746, 16724, 16726):
            assert not shown[4, 20] and shown[4, 28]
            assert not shown.get((4, 25)) and not shown.get((4, 26))
            assert labels.get((4, 21), "M1/55") == "M1/55"
        elif ident in (16710, 16750):
            assert not shown[4, 28] and labels[4, 21] == spaced(ident == 16710, 23)
            assert labels[4, 25] == "毒" and numbers[4, 26] == 7
        elif ident == 16730:
            assert labels[4, 21] == "M1/55" and labels[4, 25] == "M9/272"
            assert numbers[4, 26] == roster[ident][1]["levels"][0]["element_value"]
        elif ident in (16709, 16729, 16749):
            assert numbers[2, 52] == (7 if shell and ident != 16729 else 2)
        elif ident in (16708, 16712, 16714):
            assert shown[2, 38] and not any(shown[2, i] for i in (41, 42, 43, 44))
            assert labels[2, 38] == spaced(True, roster[ident][1]["levels"][0]["element_value"])
        else:
            assert numbers[2, 44] == roster[ident][1]["levels"][0]["element_value"]
            assert numbers[2, 6] == expected(roster[ident][0], 0)

    # Two GU panels can repaint at different rates. The right one must
    # not evict the left one's borrowed caption on every single frame.
    first_panel = panel
    second_panel = g.alloc(600)
    other_layout = g.alloc(900)
    equip(16710, 0)
    draw()
    assert labels[4, 21] == spaced(True, 23)
    g.cpu.mem_write(second_panel, bytes(g.cpu.mem_read(panel, 600)))
    g.put(second_panel + 36, other_layout)
    panel = second_panel
    equip(16708, 0)
    for _ in range(9):
        draw(clear=False)
    panel = first_panel
    equip(16730, 0)
    draw(clear=False)
    assert labels[4, 21] == "M1/55" and labels[4, 25] == "M9/272"
    assert numbers[4, 26] == roster[16730][1]["levels"][0]["element_value"]
    print("Asymmetric panel repaint: bow -> 9 phial redraws on peer -> retired bow OK.")

    # Compare independently copied cEquip records (not the active record).
    # DC80C still returns the original row, even if the panel reads Lv.9.
    snapshots = {}

    def snapshot(ident, rank):
        key = ident, rank
        if key not in snapshots:
            equip(ident, rank)
            copy = g.alloc(1376) + 24
            g.run(0xDADF0, copy, record)
            snapshots[key] = copy
        return snapshots[key]

    def expect_level(ident, rank):
        return 7 + rank if shell and ident != 16729 else (2, 3, 5)[rank]

    def compare(l, r):
        return 3 if l < r else 10 if l > r else 0

    pairs = 0
    for ident in (16703, 16709, 16711, 16749, 16710, 16704, 16746):
        kind = roster[ident][0]
        for x, y in ((0, 2), (2, 0), (1, 1)):
            left, right = snapshot(ident, x), snapshot(ident, y)
            saved = [bytes(g.cpu.mem_read(record, 44)) for record in (left, right)]
            g.cpu.mem_write(cursor + 13, b"\0")
            assert g.run(0x57EDAC, left, right, 0x8048)
            stock = native_page(left, right)
            draw(left, right)
            assert g.get(panel + 80) & 0x4000
            assert saved == [bytes(g.cpu.mem_read(record, 44)) for record in (left, right)]
            if kind in (4, 6, 11):
                assert stock == (labels, numbers, shown, colors)
            else:
                dose = (4, 26) if kind == 10 else (2, 6)
                assert numbers[dose] == expected(kind, x)
                assert colors[dose] == compare(expected(kind, x), expected(kind, y))
                if kind == 3:
                    assert colors[2, 44] == stock[3][2, 6]
                    assert numbers[2, 44] == stock[1][2, 6]
                if kind in (9, 10):
                    assert colors[(2, 38) if kind == 9 else (4, 21)] == compare(x, y)
                if kind == 9:
                    assert numbers[2, 52] == expect_level(ident, x)
                    assert colors[2, 52] == compare(x, y)
            pairs += 1

    for first, second in ((16709, 16729), (16729, 16749)):
        left, right = snapshot(first, 0), snapshot(second, 2)
        assert g.run(0x57EDAC, left, right, 0x8048)
        draw(left, right)
        assert numbers[2, 52] == expect_level(first, 0)
        assert colors[2, 52] == compare(expect_level(first, 0), expect_level(second, 2))
        pairs += 1
    assert pairs == 23
    print(f"GU comparisons: {pairs} pairs and {len(sequence)} consecutive draws without reset")

    # Exercise a real positive defense line independently of the contents
    # of today's tables. The element caption must not compete with it.
    # Full-width IDs resolve inside the SDK; the retail trampoline is not called.
    stub(g, g.hooks.get(0xDBE74, 0xDBE74), lambda *_: 17)
    for ident in (16700, 16749, 16710, 16744, 16706):
        g.files[SAVE] = character_save({}, equipment=ident, upgrade=0)
        select_character(g, 0)
        assert g.run(0x57EDAC, record, 0, 0x8048)
        g.cpu.mem_write(cursor + 13, b"\0")
        draw()
        ranged = roster[ident][0] in (4, 6, 10)
        group, name, value, poison = (4, 12, 14, 25) if ranged else (2, 30, 32, 5)
        if roster[ident][0] in (4, 6):
            assert not shown[4, 20] and shown[4, 28] and (group, poison) not in labels
        else:
            assert labels[group, poison] == "毒"
        assert shown[group, name] and shown[group, value] and numbers[group, value] == 17, (ident, labels, numbers, shown)
        controls += 1
    assert (checked, guns, dual, legacy, controls) == (66, 12, 24, 51, 5)
    print("GU pages: 66 adjacent poison, 12 native bowgun, 24 native dual, 51 unchanged legacy, 5 defense controls")


if __name__ == "__main__":
    parser = replay_parser(__doc__, "native", "sdk", "plugin")
    parser.add_argument("--shell-levels", type=Path, help="Load a gunlance controller with FGL1; require all six virtual levels")
    parser.add_argument("--adam", type=Path, help="Optional Adam common service")
    parser.add_argument("--paired", type=Path, help="Optional paired weapon plugin; inspect the resulting widgets")
    parser.add_argument("--after", action="store_true", help="Load the optional controllers after No.55")
    verify(parser.parse_args())
