"""Recheck the four emitted beam rows in all three quest policies."""
from tenrou import strikes
from tenrou_replay import contact_parser
from verify_toxin import START, load
from gu_replay import QUEST

# HDE -> HTS. The moving substitute uses the same data on a separate capsule.
BEAMS = {38: 37, 39: 38, 41: 40, 49: 48}
GUARD_UP = {171, 317}
# Native cPlayer subclasses. The heavy bowgun uses its own shield-piece check.
TABLES = {0: 0x1749A88, 1: 0x174A354, 3: 0x174B4F0, 4: 0x174BDC4,
          7: 0x174CF64, 9: 0x174E110, 14: 0x1750D20}
SKILLS = ((), (169,), (168,), (279,), (297,), (171,), (317,), (169, 171), (168, 317))


def check(args, rows, mode):
    receive, g, h, armor = load(args, mode)
    g.cpu.hook_del(g.traps.pop(0x2F2BA0))
    for pc in (0x2F2EDC, 0x2F2FA0, 0x2AD288, 0x2A309C, 0x2831E0):
        g.replace(pc)
    methods = g.get(h)
    g.put(methods + 984, g.get(methods + 520))
    active = set()
    g.replace(0x2864C4, lambda actor, skill, *_: int(actor == h and skill in active))
    special = g.alloc(4)
    g.stub(special, lambda *_: 1)

    def block(i, skills, *, weapon=3, gp=False, stamina=9000., yaw=0, stance=True, override=False,
              fresh=True, settle=False):
        active.clear()
        active.update(skills)
        # Use real lance and charge blade guard methods. Keep an explicit
        # positive fast-path control separate from all native block counts.
        if fresh:
            g.run(START, QUEST)
        table = TABLES[weapon]
        for off in (736, 1412, 1416, 1420, 1424, 1428, 1432, 1140, 2140, 2164, 2168):
            g.put(methods + off, g.get(table + off))
        g.write(armor + 1236, "B", weapon)
        receive(rows[i], None, defence=925, hp=150, rate=.5, damage_only=True, fresh=fresh)
        g.write(h + 5088, "ff", stamina, 9000.)
        g.put(h + 5280, 0)
        g.put(h + 9488, 0x10 if stance else 0)
        g.write(h + 12824, "H", yaw)
        g.put(h + 13120, 32 if gp else 0)
        g.put(h + 13124, 0)
        if override:
            g.put(methods + 1412, special)
        flags = g.half(h + 12820)
        allowed = g.run(0x2F2BA0, h, yaw)
        if settle:
            g.run(0x2EE508, h)
        return flags, allowed, g.half(h + 5078), g.half(armor + 842), g.half(h + 10380)

    n = ok = blocked = 0
    for i, group in BEAMS.items():
        row = rows[i]
        assert int.from_bytes(row[4:6], 'little') == 300 and row[25] == group
        assert int.from_bytes(row[8:10], 'little') == 0x20
        for skills in SKILLS:
            up = bool(GUARD_UP.intersection(skills))
            for weapon, gp in ((3, False), (14, False), (14, True)):
                key = (mode, i, skills, weapon, gp)
                opts = dict(weapon=weapon, gp=gp)
                for control in ({}, dict(yaw=32768), dict(stamina=149.), dict(stance=False)):
                    got = block(i, skills, settle=not control, **opts, **control)
                    assert got[:2] == (0x20 if up else 0x120, int(up and not control)), (key, control, got)
                    if not control:
                        expected = (150, 925, 0) if up else (139, 1, 1) if mode == 1 else (139, 925, 16)
                        assert got[2:] == expected, (key, got)
                    n += 1
                    ok += got[1]
                # An external fast path that would have accepted without
                # checking Guard Up must still be refused by GU at settlement.
                if not up:
                    got = block(i, skills, override=True, settle=True, **opts)
                    assert got[:3] == (0x120, 0, 139), (key, got)
                    blocked += 1
        # An older exclusion must not follow this hunter to a later contact.
        assert block(i, (168,))[1] == 0
        assert block(21, (), fresh=False)[0:2] == (rows[21][8], 1)
        assert block(i, (171,), fresh=False)[0:2] == (0x20, 1)

    # A currently disabled skill cannot survive from the previous block.
    assert block(49, (171,), settle=True)[2] == 150
    assert block(49, (168,), fresh=False, settle=True)[2] == 139
    # Probe the remaining native guard families. 286538 still reads the
    # shield piece from the GU equipment record. Do not fake its outcome.
    piece = g.alloc(64)
    g.replace(0xDF814, lambda *_: piece)
    extra = 0
    for i in BEAMS:
        for skills in SKILLS:
            for weapon in (0, 1, 4, 7, 9):
                g.write(piece + 16, 'B', 0x10)
                up = int(weapon != 7 and bool(GUARD_UP.intersection(skills)))
                for control in ({}, dict(yaw=32768), dict(stamina=149.)):
                    got = block(i, skills, weapon=weapon, **control)
                    assert got[1] == int(up and not control), (i, skills, weapon, control, got)
                    extra += 1
                if weapon == 4:
                    g.write(piece + 16, 'B', 0)
                    assert block(i, skills, weapon=weapon)[1] == 0
                    extra += 1
    print(f"mode {mode}: {extra} more native checks across GS, SnS, HBG, LS and GL")
    print(f"mode {mode}, {n} GU probes, {n // 4} full, {ok} accepted, {blocked} extra fast-path denials")
    return n, ok, blocked



def early(args, rows, mode):
    # 178B00 asks 2F2BA0 before the SDK hands a pending hit to the
    # species. Exercise the real Prowler 16:38 shortcut, CB GP and lance.
    receive, g, h, armor = load(args, mode)
    for pc in (0x2F2BA0, 0x27B918):
        g.cpu.hook_del(g.traps.pop(pc))
    for pc in (0x2F2EDC, 0x2F2FA0, 0x2AD288, 0x2A309C, 0x2831E0):
        g.replace(pc)
    methods = g.get(h)
    g.put(methods + 984, g.get(methods + 520))
    g.put(methods + 2128, g.get(methods + 520))
    active = set()
    g.replace(0x2864C4, lambda a, k, *_: int(a == h and k in active))
    g.replace(0x2864E0, lambda a, k, *_: int(a == h and k in active))
    g.replace(0x16DA88, lambda *_: 32768)
    g.run(START, QUEST)
    n = 0
    for weapon, table in ((15, 0x17515EC), (14, TABLES[14]), (3, TABLES[3])):
        cat = weapon == 15
        for off in (736, 1412, 1416, 1420, 1424, 1428, 1432, 1140, 2140, 2164, 2168, 2176):
            g.put(methods + off, g.get(table + off))
        g.write(armor + 1236, "B", weapon)
        receive(rows[38], None, defence=925, hp=150, rate=.5, damage_only=True)
        g.write(h + 5068, "B", 9 if cat else 1)
        g.write(h + 9478, "H", 16 if cat else 32)
        g.write(h + 9482, "H", 38 if cat else 1)
        g.write(h + 5088, "ff", 9000., 9000.)
        g.put(h + 9488, 0x10)
        g.put(h + 13120, 32 if weapon == 14 else 0)
        for row in BEAMS:
            for skill in (None, 18, 169, 168, 171, 317, None, 18):
                active.clear()
                active.add(skill)
                up = skill == 18 if cat else skill in GUARD_UP
                receive(rows[row], None, defence=925, hp=150, rate=.5,
                        damage_only=True, fresh=False, pair=True)
                flags = g.half(h + 12820)
                initial = bool(g.cpu.mem_read(receive.hit + 181, 1)[0] & 4)
                final = g.run(0x2F2BA0, h, 0)
                assert (initial, final, flags) == (up, int(up), 32 if up else 288), (
                    mode, row, weapon, skill, initial, final, flags)
                n += 1
        # Same action, but a different shape or a different species. The
        # Prowler's native shortcut should still succeed without support 18.
        if cat:
            active.clear()
            for species, row in ((114, 21), (113, 38), (114, 49)):
                g.put(receive.enemy + 46576, species)
                receive(rows[row], None, defence=925, hp=150, rate=.5,
                        damage_only=True, fresh=False, pair=True)
                assert bool(g.cpu.mem_read(receive.hit + 181, 1)[0] & 4) == (row != 49)
    print(f"mode {mode}, {n} matched initial/final checks and 3 Prowler scope checks")


if __name__ == '__main__':
    args = contact_parser(__doc__).parse_args()
    rows = strikes(args.native)
    assert set(BEAMS) == {i for i, row in enumerate(rows) if int.from_bytes(row[4:6], 'little') == 300}
    for policy in (0, 1, 2):
        check(args, rows, policy)
        early(args, rows, policy)
