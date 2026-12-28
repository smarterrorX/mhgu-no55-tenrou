"""Replay GU's native grounded receiver with em114's common Frontier strikes."""

from collections import Counter
from pathlib import Path
from struct import pack, unpack_from
from tenrou import ROOT, members, strikes
from tenrou_replay import TenrouGame, boot, replay_parser
from gu_replay import StrictGame


def check_frontier(sdt):
    # mhfsdt.bin expanded, little endian. Distinguish a species ID of 167
    # from reaction 167 in the shared family.
    rows = {}
    for pos in range(0, len(sdt) - 27, 28):
        _, species, n, _, base, _, geometry = unpack_from("<4H3I", sdt, pos)
        if species >= 0x8000:
            break
        if species in (154, 167):
            rows[species] = [unpack_from("<9H", sdt, base + i * 40) for i in range(n)]
            if species == 154:
                shapes = geometry
    assert len(rows[167]) == 69 and len(rows[154]) == 106
    kinds = Counter(row[3] for row in rows[167])
    assert set(kinds) == {0, 1, 2, 202, 217} and kinds[217] == 3 and kinds[202] == 1
    for i, delay, reaction, radius in [(5, 4, 165, 1000), (7, 6, 166, 2200), (8, 14, 167, 1000)]:
        r = rows[154][i]
        assert r[:4] == (delay, 10, 10, reaction)
        ptr, = unpack_from("<I", sdt, shapes + r[8] * 32)
        assert unpack_from("<H10xf", sdt, ptr) == (127, radius)
    print("Verified all 69 em167 reactions and the three common SDT 154 rows.")


def receiver(elf, modules=None, *, species=114, extra_hooks=()):
    # Run 168BE8 (HDE to hit), 178B00 (contact) and 2EE508 (grounded
    # hunter). Supply an unbuffed hunter and intercept the action request.
    if modules:
        sdk, plugin = modules
        g = TenrouGame(elf)
        hooks = {0x178B00, 0x2F38F8, 0x27B9C8, 0x2FAFC4, 0x2F9238, 0x39F8B8, 0x3ABC00, 0x2BC420, 0x2BCBAC,
                 0x2BB164, 0x169878, 0x2A680C, 0x11E28B4}
        g.session_service = b"mhgu::SessionEventsV1" in sdk.read_bytes()
        # Both SDK families install the guard detour. Register its retail
        # trampoline before the SDK so the second hook cannot recurse.
        hooks.add(0x2F0670)
        hooks.update(extra_hooks)
        g.prepare(hooks)
        boot(g, sdk, 0x9000000)
        # Supply and attack clock are owned by the species plugin.
        hooks |= {0x11DDD34, 0x3AF5B4, 0x16919C, 0x6A1674}
        # The medicine save guard is installed on entry, after SDK initialization.
        g.grid_hooks.add(0x19E180)
        g.inline_hooks.add(0x19E180)
        g.grid_hooks |= hooks
        g.inline_hooks |= hooks
        boot(g, plugin, 0x5000000)
        assert hooks <= g.trampolines.keys(), g.logs
    else:
        g = StrictGame(elf)
    vtable, actor, armor, noop = (g.alloc(n) for n in (2600, 16000, 2000, 4))
    hit, enemy, record, point, manager, shapes = (g.alloc(n) for n in (184, 52000, 32, 16, 11000, 100))
    g.put(0x18581C8, g.alloc(88))
    g.put(actor, vtable)
    g.put(actor + 5060, armor)
    g.put(actor + 5068, 1)
    g.put(enemy, vtable)
    g.put(enemy + 46576, species)
    g.put(enemy + 5160, g.alloc(24576))
    g.put(g.get(enemy + 5160) + 900, 0x3F800000)
    dti, get_dti = g.alloc(64), g.alloc(4)
    g.put(vtable + 20, get_dti)
    g.stub(get_dti, lambda obj, *_: 0x1886BB8 if modules and obj == actor else dti)
    g.stub(noop, lambda *_: 0)
    for offset in (152, 360, 432, 436, 440, 520, 528, 536, 548, 624, 1340, 1404, 1436, 1704):
        g.put(vtable + offset, noop)
    # Use GU's real hunter flag query, set and clear methods for poison grades.
    for offset in (604, 608, 612, 1264, 1440):
        g.put(vtable + offset, g.get(0x174A354 + offset))
    # No item earplugs, Prowler, weapon stance, other buffs, sounds or effects.
    for pc in (0x27B918, 0xDF814, 0xDD4C4, 0x19C21C, 0x2864E0, 0x2A9820, 0x2F0B08,
               0x2F2BA0, 0x2F0998, 0x2864D4, 0x27C8F8, 0x5CF90, 0x887648, 0x887660,
               0x1798CC, 0x16DA88, 0x17FC78):
        g.stub(pc, lambda *_: 0)
    # 2F0E80 stores zero HP before the cart request at 2F0EF8.
    # Only replace the subsequent transition, never the HP calculation.
    def cart(hunter, *_):
        assert hunter == actor and g.half(actor + 5078) == 0
        return 0
    g.stub(0x2C17F8, cart)
    g.stub(0x27BCD0, lambda *_: 1)
    g.stub(0x13EFD7C, lambda dst, n, *_: g.cpu.mem_write(dst, bytes(n)) or dst)
    serials = iter(range(1, 65536))
    g.stub(0x16B920, lambda *_: next(serials))
    active, calls = None, []
    if modules:
        g.put(0x1885B58, g.alloc(400))
        g.replace(0x276278, lambda *_: actor)
        g.write(actor + 4180, "B", 1)
        g.replace(g.trampolines[0x39F8B8])
        g.replace(g.trampolines[0x27B9C8])
        g.replace(g.trampolines[0x3ABC00])
    g.stub(0x2864C4, lambda _, skill, *rest: int(skill == active))
    g.stub(0x2F22E8, lambda _, yaw, front, back: calls.append((front, back)) or 0)

    fresh_actor = bytes(g.cpu.mem_read(actor, 16000))

    def receive(row, skill, *, defence=0, thunder=0, rate=1., hp=200, damage_only=False, fresh=True, pair=False):
        nonlocal active
        active = skill
        calls.clear()
        if fresh:
            g.cpu.mem_write(actor, fresh_actor)
            g.cpu.mem_write(actor + 5078, pack("<HHH", hp, hp, hp))
            g.cpu.mem_write(armor + 842, pack("<h", defence))
            g.cpu.mem_write(armor + 848, pack("<h", thunder))
        g.cpu.mem_write(g.get(enemy + 5160) + 900, pack("<f", rate))
        g.cpu.mem_write(record, row)
        g.run(0x168BE8, hit, 1, enemy, record, shapes, row[25], 0, 2)
        assert g.cpu.mem_read(hit + 85, 1)[0] == row[28]
        if pair:
            assert g.run(0x169878, hit, actor) == 1
        g.run(0x178B00, manager, hit, actor, point, point, point)
        assert g.cpu.mem_read(actor + 12768, 1)[0] and g.cpu.mem_read(actor + 12822, 1)[0] == row[6]
        if damage_only:
            return g.half(actor + 12828)
        g.run(0x2EE508, actor)
        return g.half(actor + 5078), calls.copy()

    receive.game, receive.actor, receive.enemy = g, actor, enemy
    receive.hit = hit
    return receive


ACTIONS = {4: 2, 5: 16, 6: 17, 7: 18, 18: 21, 19: 22,
           37: 80, 38: 12, 39: 13, 40: 14, 41: 15, 42: 80, 43: 12, 44: 13, 45: 14, 46: 15, 47: 15}
BLOCKS = {None: (), 10: range(37, 48), 11: range(37, 42), 12: (4, 5, 6), 13: (4, 5), 14: (18, 19)}


def check_row(receive, row):
    kind = row[6]
    for skill, blocked in BLOCKS.items():
        # The large wind resistance reduces grade 7 to 6, so it still flinches.
        action = ACTIONS[6 if kind == 7 and skill == 12 else kind]
        expected = [] if kind in blocked else [(action, 3 if kind == 4 else action)]
        hp, calls = receive(row, skill)
        assert (hp, calls) == (200, expected), (kind, skill, hp, calls, expected)


def check_grades(receive):
    for kind in ACTIONS:
        r = bytearray(32)
        r[2], r[6], r[8], r[11], r[12], r[28] = 10, kind, 16, 100, 1, (10 if kind <= 7 else 9)
        check_row(receive, bytes(r))
        if kind in (46, 19, 6):
            # Copying Frontier's power 10 would drain HP even on an immune hunter.
            r[4] = 10
            assert receive(bytes(r), {46: 10, 19: 14, 6: 12}[kind]) == (190, [])
    print("GU grounded receiver passed 17 reactions x 6 skill sets and 3 power controls.")


def check_arc(receive, native):
    found = Counter()
    # Standard controls. Enhanced damage and immunity use the monster
    # callback in verify_zenith, not this unmodified GU receiver.
    for i, row in enumerate(strikes(native)[:49]):
        kind = row[6]
        if kind in ACTIONS:
            assert row[4:6] == bytes(2) and row[28] == (10 if kind == 6 else 9), (i, kind)
            check_row(receive, row)
            found[kind] += 1
    assert set(found) == {46, 19}, found
    print(f"Verified packaged HDE contacts by reaction {dict(found)}.")


def main():
    parser = replay_parser(__doc__)
    parser.add_argument("sdt", type=Path, help="Expanded mhfsdt.bin")
    parser.add_argument("--native", type=Path, help="Packaged plugin's romfs/nativeNX")
    args = parser.parse_args()
    check_frontier(args.sdt.read_bytes())
    receive = receiver(args.elf.read_bytes())
    check_grades(receive)
    if args.native:
        check_arc(receive, args.native)
    else:
        print("No --native supplied. Skipped packaged ARC comparison.")


if __name__ == "__main__":
    main()
