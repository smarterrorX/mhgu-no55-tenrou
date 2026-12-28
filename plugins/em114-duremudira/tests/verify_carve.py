"""Execute the retail GU corpse, material selection and quest reward paths."""
import itertools
from pathlib import Path
import struct

from tenrou import TIERS
from tenrou_replay import TenrouGame, replay_parser, boot
from gu_replay import QUEST, SDK_NRO
from monster_replay import member


def attach(g, sdk, native):
    hooks = {0x31B37C, 0x3ABC00, 0x38211C}
    g.prepare(hooks)
    boot(g, sdk, 0x9000000)
    boot(g, native / "plugins/em114_duremudira.nro", 0x5000000)
    assert hooks <= g.trampolines.keys(), g.logs
    g.replace(g.trampolines[0x3ABC00])
    panel, pad = g.alloc(4096), g.alloc(0x7000)
    g.put(0x188C670, pad)
    g.put(pad + 0x6BFC, 0x2000)
    g.put(panel, 0x1772C88)
    for addr in (0x54ECC0, 0x54F260, 0x5E635C, 0x65E5BC):
        g.replace(addr)

    def depart(policy):
        for off, value in ((24, 1), (89, 3), (92, 3), (116, 2), (124, policy)):
            g.write(panel + off, "B", value)
        g.run(g.get(0x1772C88 + 76), panel)
        assert g.get(panel + 116) == 1
        g.run(0x3ABC00, QUEST)
    return depart


def claim(g, screen, rows, previous, data):
    c, stub = g.cpu, g.replace
    # GU's local result picker. Use the screen rows produced by 3874E0
    # directly, with empty synthetic pouch slots; no player data is loaded.
    pouch = g.alloc(600)
    g.put(0x18584B8, pouch)
    g.put(screen + 68, 3)
    g.put(screen + 96, 16)
    g.write(screen + 218, "BBH", 8, 2, 0)
    for addr in (0x3F8634, 0x3F8678, 0x1943D4):
        stub(addr, lambda *_: 0)
    # Leave room for one piece of iron. GU consumes only that part, then
    # refuses the next confirm until there is space.
    g.write(screen + 216, "BB", 0, 0)
    g.write(pouch + 26, "HH", 34893, 98)
    g.run(0x388EE8, screen, 0, until=0x389BD0)
    assert g.half(pouch + 28) == 99 and g.half(rows + 2) == previous[0][1] - 1
    pending = bytes(c.mem_read(rows, 64))
    g.run(0x388EE8, screen, 0, until=0x389BD0)
    assert bytes(c.mem_read(rows, 64)) == pending and g.half(pouch + 28) == 99
    g.put(pouch + 26, 0)
    for i, (what, qty) in enumerate(struct.iter_unpack("<HH", pending)):
        if not what:
            continue
        g.put(data + 56 * what + 8, what)
        c.mem_write(data + 56 * what + 13, bytes((5, 99)))
        g.write(screen + 216, "BB", i % 8, i // 8)
        old = bytes(c.mem_read(pouch + 26, 200))
        assert (what, qty) not in struct.iter_unpack("<HH", old)
        g.run(0x388EE8, screen, 0, until=0x389BD0)
        assert not g.get(rows + 4 * i)
        after = bytes(c.mem_read(pouch + 26, 200))
        assert (what, qty) in struct.iter_unpack("<HH", after)
        g.run(0x388EE8, screen, 0, until=0x389E10)
        assert bytes(c.mem_read(pouch + 26, 200)) == after
    assert g.get(rows + 64) == 0xCAFEFEED
    assert sum(v != (0, 0) for v in struct.iter_unpack("<HH", after)) == 9


def replay(elf, native, arc, number, bank_id, sdk):
    g = TenrouGame(elf)
    c, stub = g.cpu, g.replace
    depart = attach(g, sdk, native)
    quest = native / f"loc/arc/quest/q{number}.arc"
    g.decode(native, number)
    assert g.run(0x499A0, 1) == bank_id

    def resource(data, reader, size, vt=0):
        def stream(buf, src, *_):
            c.mem_write(buf, struct.pack("<5I", 0x1787AD8, 0, src, 0, len(data)))
            return buf

        def read(buf, dest, count, *_):
            at = g.get(buf + 12)
            assert at + count <= len(data)
            c.mem_write(dest, data[at:at + count])
            g.put(buf + 12, at + count)
            return count

        stub(0x8260D4, stream)
        stub(0x82710C, read)
        res, src = g.alloc(size), g.alloc(len(data))
        g.put(res, vt)
        c.mem_write(src, data)
        assert g.run(reader, res, src) == 1
        return res

    stub(0x7AF3A0, g.alloc)
    stub(0x37C384, g.alloc)
    stub(0x13EFE30, lambda dest, src, n, *_: c.mem_write(dest, bytes(c.mem_read(src, n))))
    # Drive both GU entry points. First verify the unmodified type 1
    # behavior outside a successful quest, including duplicate rolls of row 0.
    slots = 2
    stub(0x381FEC, lambda *_: slots)
    values = []
    draws = []

    def random(*_):
        draws.append(1)
        return values.pop(0) if values else roll

    stub(0x3F8344, random)
    table, owner, out, entries = (g.alloc(n) for n in (64, 32, 8, 36))
    g.put(out, entries)
    g.put(out + 4, 8)
    g.put(entries + 32, 0xB00BFACE)
    g.put(QUEST + 172, table)
    g.put(QUEST + 224, number)
    g.put(QUEST + 80, 2)
    g.put(QUEST + 236, 0x129)
    g.put(QUEST + 240, 114)
    g.put(0x188CA48, g.alloc(256))
    qdl = member(quest, rf"loc\quest\questLink\questLink_{number}")
    rank = number - 11010015
    first = [(34893, 15), ((409, 415, 417)[rank], 5)]
    for lane in range(2):
        field = 12 + 20 * (lane + 8)
        key = qdl[field:field + 16].split(b"\0")[0].decode()
        rem = member(quest, rf"quest\rem\{key}", 0x5B3C302D)
        res = resource(rem, 0x39C8F4, 112)
        g.put(table + 36 + 4 * lane, res)
        expected = [(item, n) for i in range(rem[9])
                    for item, n, weight in [struct.unpack_from("<HBB", rem, 24 + 4*i)]
                    for _ in range(weight)]
        assert len(expected) == 100 and expected[0] == first[lane]
        for roll, pair in enumerate(expected):
            g.run(0x381D30, owner, lane, out, 2)
            assert struct.unpack("<4H", c.mem_read(entries, 8)) == (*expected[0], *pair)

    def rewards(lane):
        g.run(0x381D30, owner, lane, out, 8)
        assert g.get(entries + 32) == 0xB00BFACE
        rows = list(struct.iter_unpack("<HH", c.mem_read(entries, 32)))
        return [pair for pair in rows if pair != (0, 0)]

    def success(state=4):
        g.put(QUEST + 80, 2)
        depart(0)
        g.put(QUEST + 80, state)

    roll = 0
    # Cross-check the real GU result predicate instead of assigning an
    # artificial win for each invocation of the reward selector.
    for state in range(11):
        success(state)
        cleared = state in (3, 4, 8, 9)
        assert g.run(0x3A5ED0, QUEST, 2, 1) == int(cleared)
        assert rewards(0) == [first[0]] * (1 if cleared else 2)
        g.write(QUEST + 90, "B", 1)
        assert g.run(0x3A5ED0, QUEST, 2, 1) == 0
        assert rewards(0) == [first[0]] * 2
        g.write(QUEST + 90, "B", 0)

    # Both actual resources and a non-failed main objective are necessary.
    success()
    for addr, bad in [(QUEST + 224, 10701), (QUEST + 236, 0x109), (QUEST + 236, 0x149),
                      (QUEST + 236, 0x169), (QUEST + 240, 113),
                      (QUEST + 80, 5), (out + 4, 2), (table + 40, 0)]:
        old = g.get(addr)
        g.put(addr, bad)
        assert rewards(0) == [first[0], first[0]]
        g.put(addr, old)
    rem = g.get(g.get(table + 40) + 108)
    old = g.get(rem + 24)
    g.put(rem + 24, old ^ 0x10000)
    assert rewards(0) == [first[0], first[0]]
    g.put(rem + 24, old)

    # A copied table with identical bytes, an off-thread call and a nonzero
    # guest offset must not be mistaken for one of this hunt's result lanes.
    primary = g.get(g.get(table + 36) + 108) + 20
    clone = g.alloc(40)
    c.mem_write(clone, bytes(c.mem_read(primary, 40)))
    for ptr, offset in ((clone, 0), (primary, 1)):
        c.mem_write(entries, bytes(32))
        g.run(0x38211C, out, offset, ptr, 2, 1)
        assert list(struct.iter_unpack("<HH", c.mem_read(entries + 4 * offset, 8))) == [first[0]] * 2
    thread = g.thread
    g.thread += 4
    assert rewards(0) == [first[0]] * 2
    g.thread = thread
    desc = g.get(QUEST + 164)
    for address, invalid in ((desc + 16, 70), (QUEST + 90, 1)):
        value = c.mem_read(address, 1)[0]
        g.write(address, "B", invalid)
        assert rewards(0) == [first[0]] * 2
        g.write(address, "B", value)

    # Repeated result views and both lane orders must consume no fresh rolls.
    # The native luck count must never suppress, repeat or expand a selection.
    for slots in (1, 8):
        for fz, gu, bonus, empty in ((0, 0, 0, True), (99, 99, 0, False), (99, 99, 99, False)):
            success()
            values[:] = [fz, gu] + ([] if empty else [bonus])
            order = [0, 1] if slots == 1 else [1, 0]
            selected = {lane: rewards(lane) for lane in order}
            assert not values
            start = len(draws)
            for lane in (0, 1):
                rows = selected[lane]
                assert len({item for item, _ in rows}) == len(rows) == (1 if empty else 4 + lane), rows
                assert rewards(lane) == rows
            assert len(draws) == start
            assert selected[1][0] == first[1]
            assert selected[0][0] == (34893, 15 if empty or bonus else 18 + rank)
            if not empty:
                assert selected[0][1:] == [(31468, 1), (31467, 1), (31469, 1)]
    for boundary, item in zip((0, 27, 48, 64, 76, 86, 96),
                              (31468, 31467, 31469, 31662, 31661, 31465, 31466)):
        success()
        values[:] = [50, 0, 99, boundary]
        assert rewards(0) == [first[0], (item, 1)]
        assert not values

    # Independently reconstruct all 100 count tickets, all metal bonus
    # boundaries and the individual item quantities with real native writes.
    fzs = ((40, 52, 6, 2), (25, 55, 15, 5), (10, 50, 30, 10))[rank]
    gus = ((20, 35, 30, 12, 3), (10, 24, 36, 22, 8), (5, 15, 30, 32, 18))[rank]
    native_items = (
        [(408, 2), (413, 2), (418, 1), (442, 1)],
        [(414, 3), (418, 2), (442, 2), (443, 2)],
        [(415, 4), (416, 4), (419, 2), (444, 2)],
    )[rank]
    extra = [slot for slot, weight in enumerate(fzs) for _ in range(weight)]
    total = [slot + 1 for slot, weight in enumerate(gus) for _ in range(weight)]
    for ticket in range(100):
        success()
        chance = (25, 40, 50)[rank]
        adds = ticket & 1
        values[:] = [ticket, ticket] + ([chance - adds] if extra[ticket] else [])
        fz, gu = rewards(0), rewards(1)
        assert not values
        assert len(fz) == extra[ticket] + 1 and len(set(fz)) == len(fz)
        assert fz[0] == (34893, 18 + rank if extra[ticket] and adds else 15)
        assert gu == [first[1], *native_items[:total[ticket] - 1]]
    # Third pick may follow any two distinct rows. Reach the first ticket of
    # each possible remaining interval instead of inferring it from weights.
    items = {31468: 27, 31467: 21, 31469: 16, 31662: 12, 31661: 10, 31465: 10, 31466: 4}
    for chosen in itertools.permutations(items, 3):
        success()
        values[:] = [99, 0, 99]
        available = dict(items)
        for key in chosen:
            values.append(sum(list(available.values())[:list(available).index(key)]))
            del available[key]
        assert rewards(0) == [first[0]] + [(key, 1) for key in chosen]
        assert not values

    # 3F8344 supplies 16-bit tickets. When a provider repeatedly returns
    # an incomplete tail, the fourth attempt must terminate and log fallback.
    for tail in (False, True):
        success()
        before = len(g.logs)
        values[:] = [65535] * 3 + [65535 if tail else 0, 0]
        result = rewards(0)
        assert not values and len(result) == 1 + extra[35 if tail else 0]
        used = len(draws)
        assert rewards(0) == result and len(draws) == used
        messages = [v for _, v in g.logs[before:] if "[em114-rewards]" in v]
        assert len(messages) == 1 and f"tail_fallback={str(tail).lower()}" in messages[0]
    # GU 3874E0 builds the actual screen. B *inlines* its second call to
    # 38211C at 387AFC. Replay both through the final 16-slot copy and stop
    # before the unrelated side-objective roll. Only stub the temporary heap.
    screen, rows = g.alloc(512), g.alloc(68)
    g.put(screen + 92, rows)
    g.put(rows + 64, 0xCAFEFEED)
    heap, methods, allocate, release = g.alloc(4), g.alloc(56), g.alloc(4), g.alloc(4)
    g.put(heap, methods)
    g.put(methods + 28, allocate)
    g.put(methods + 52, release)
    stub(0x7AA47C, lambda *_: heap)
    stub(allocate, lambda _heap, size, *_: g.alloc(size))
    stub(release, lambda *_: 0)
    success()
    values[:] = [99, 99, 0]
    for repeat, state in enumerate((3, 4, 8, 9, 4)):
        g.put(QUEST + 80, state)
        before = len(draws)
        g.run(0x3874E0, screen, until=0x387BE4)
        assert g.get(rows + 64) == 0xCAFEFEED
        shown = list(struct.iter_unpack("<HH", c.mem_read(rows, 64)))
        assert shown[:4] == [(34893, 18 + rank), (31468, 1), (31467, 1), (31469, 1)], shown
        assert shown[8] == first[1] and len(set(shown[8:13])) == 5
        assert shown[4:8] + shown[13:] == [(0, 0)] * 7
        if repeat:
            assert shown == previous and before == len(draws)
        previous = shown

    # A real luck roll can vary the native request count but not the two
    # bounded sets. Keep the skill lookups and the player's own RNG separate.
    c.hook_del(g.traps.pop(0x381FEC))
    g.put(0x1885B58, g.alloc(160))
    stub(0x275A30, lambda *_: owner)
    stub(0x26FE10, lambda *_: 0)
    stub(0xE0DA0, lambda _, skill, *_rest: int(skill == luck))
    requested = []
    for luck, roll in ((251, 0), (255, 31)):
        requested.append([g.run(0x381FEC, owner, lane) for lane in range(2)])
        # Open the frozen result twice through 3874E0 -> 381FEC.
        g.run(0x3874E0, screen, until=0x387BE4)
        assert list(struct.iter_unpack("<HH", c.mem_read(rows, 64))) == previous
        assert g.get(rows + 64) == 0xCAFEFEED
    assert requested[0] == [8, 8] and max(requested[1]) < 8, requested
    stub(0x381FEC, lambda *_: slots)
    roll = 0

    actor, status = g.alloc(52000), g.alloc(30000)
    g.put(actor + 5160, status)
    g.put(0x188CA48, g.alloc(256))
    g.put(0x18570D0, g.alloc(64))
    stub(0x887648, lambda *_: 0)
    dtp = member(arc, r"enemy\dt_base\em114_00_dtbparts", 0x1BBC291E)
    assert dtp[10] == 1 and dtp[13] == 0
    parts = resource(dtp, 0x5575C, 216, 0x1733020)
    g.run(0x70A4C, actor, parts)
    banks = g.alloc(20)
    for i in range(5):
        data = member(arc, rf"enemy\hagi\hagi_s{i}_em114_00", 0x33A84E14)
        assert len(data) == 346 and data[4:6] == b"\x0a\x00" and data[8] == 255
        assert data[62:] == b"\xff\xff\0\0" * 71
        g.put(banks + i * 4, resource(data, 0x39AD9C, 456))
    g.run(0x70D20, actor, banks)
    c.mem_write(status + 428, struct.pack("<ff", 1., 1.))
    c.mem_write(status + 64, struct.pack("<3f", 20., 10., 50.))
    point, manager = g.alloc(160), g.alloc(192)
    g.put(0x1889EC0, manager)
    g.put(point + 76, 1)
    stub(0x31B6E0, lambda *_: point)
    stub(0x69BFC, lambda *_: 0)  # base count, no carving skill
    g.run(0xAC6C4, actor)
    assert g.get(manager + 92) == point and g.half(point + 78) == 4
    assert g.get(point + 56) == g.get(banks + bank_id * 4) + 104 + 26
    assert struct.unpack("<3f", c.mem_read(point + 4, 12)) == (20., 10., 50.)
    assert struct.unpack("<f", c.mem_read(point + 68, 4)) == (450.,)
    item, quantity = g.alloc(2), g.alloc(1)
    original = g.get(point + 56)
    body = [34893, 31468, 31467, 31469, 31662, 31661, 31465, 31466, (409, 414, 416)[rank]]
    ordinary = ((15, 10, 8, 7, 5, 4, 4, 2, 45), (19, 14, 10, 9, 7, 6, 5, 4, 26),
                (24, 18, 13, 11, 8, 8, 7, 6, 5))[rank]
    g.put(QUEST + 224, number)
    g.put(QUEST + 80, 2)
    for policy in (1, 0, 2, 1):
        depart(policy)
        weights = list(ordinary)
        if policy == 1:
            weights = [v * 5 for v in ordinary]
            weights[1] -= rank + 1
            weights[7] += rank + 1
        expected = [item_id for item_id, weight in zip(body, weights) for _ in range(weight)]
        before = len(draws)
        for roll, ident in enumerate(expected):
            assert g.run(0x319318, point, item, quantity) == 1
            assert g.half(item) == ident, (number, policy, roll, ident, g.half(item))
            assert c.mem_read(quantity, 1)[0] == (2 + rank if ident == 34893 else 1)
        assert len(draws) - before == len(expected)
        assert g.get(point + 56) == original
    roll = 30
    g.put(QUEST + 224, 11408)
    assert g.run(0x319318, point, item, quantity) == 1
    assert g.half(item) == [x for x, weight in zip(body, ordinary) for _ in range(weight)][roll]
    g.put(QUEST + 224, number)
    hunter, methods = g.alloc(13100), g.alloc(944)
    award, message = g.alloc(4), g.alloc(4)
    g.put(hunter, methods)
    g.put(methods + 868, award)
    g.put(methods + 940, message)
    c.mem_write(hunter + 12974, struct.pack("<H", g.half(point + 76)))
    # The nameplate queries the item's rarity and icon. Give it a real row.
    info, res, data = (g.alloc(n) for n in (128, 128, (max(body) + 1) * 56))
    g.put(0x18583A8, info)
    g.put(info + 28, res)
    g.put(res + 100, max(body) + 1)
    g.put(res + 108, data)
    for ident in set(expected):
        g.put(data + 56 * ident + 8, ident)
        c.mem_write(data + 56 * ident + 13, bytes((5, 99)))
    received, rng = [], []
    stub(award, lambda _, what, bag, qty: received.append((what, bag, qty)))
    stub(0x276278, lambda *_: hunter)
    for pc in (message, 0x31B9CC, 0x4EF090):
        stub(pc, lambda *_: 0)
    stub(0x3F8344, lambda *_: rng.append(1) or 0)
    for left in (3, 2, 1, 0, 0):
        g.run(0x2E07C4, hunter, 1, 0)
        assert g.half(point + 78) == left and len(received) == 4 - left, (left, received)
    # Four selections plus GU 31B290 checking the final carve quota once.
    assert len(rng) == 5 and received == [(34893, 3, 2 + rank)] * 4, (len(rng), received)
    # Negative control. An absent body index would have returned item 1716.
    g.put(point + 56, 0x159FB20)
    assert g.run(0x319318, point, item, quantity) == 1
    assert g.half(item) == 1716 and c.mem_read(quantity, 1)[0] == 1
    claim(g, screen, rows, previous, data)
    assert not any(c.mem_read(rows, 64))
    print(f"{number}: 22 result checks, 200 REM controls, 100 CDF tickets, 210 permutations, PSB {bank_id}, body radius 450, "
          "1200 body rolls, 4 uses, 4 drops, 3874E0 luck/repeat, 388EE8 claims, tail and 1716 controls.")


if __name__ == "__main__":
    parser = replay_parser(__doc__, "native")
    parser.add_argument("--sdk", type=Path, default=SDK_NRO)
    parser.add_argument("--arc", type=Path, help="Override the packaged em114_00.arc")
    args = parser.parse_args()
    elf = args.elf.read_bytes()
    arc = args.arc or args.native / "arc/enemy/em114_00.arc"
    for tier in TIERS:
        replay(elf, args.native, arc, tier.number, tier.bank, args.sdk)
