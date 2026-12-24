"""Execute the retail GU corpse, material selection and quest reward paths."""
from pathlib import Path
import struct

from tenrou import TIERS
from tenrou_replay import TenrouGame, replay_parser, boot
from gu_replay import QUEST, SDK_NRO
from monster_replay import member


def attach(g, sdk, native):
    hooks = {0x31B37C, 0x3ABC00}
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
    # Drive *both* retail entry points, including the guaranteed first item.
    stub(0x381FEC, lambda *_: 2)
    stub(0x3F8344, lambda *_: roll)
    table, owner, out, entries = (g.alloc(n) for n in (64, 32, 4, 8))
    g.put(out, entries)
    g.put(QUEST + 172, table)
    qdl = member(quest, rf"loc\quest\questLink\questLink_{number}")
    found = set()
    for lane in range(2):
        field = 12 + 20 * (lane + 8)
        key = qdl[field:field + 16].split(b"\0")[0].decode()
        rem = member(quest, rf"quest\rem\{key}", 0x5B3C302D)
        res = resource(rem, 0x39C8F4, 112)
        g.put(table + 36 + 4 * lane, res)
        expected = [(item, n) for i in range(rem[9])
                    for item, n, weight in [struct.unpack_from("<HBB", rem, 24 + 4*i)]
                    for _ in range(weight)]
        assert len(expected) == 100 and expected[0] == ((34893, 15), ((21426, 21411, 21402)[number - 11010015], 5))[lane]
        for roll, pair in enumerate(expected):
            g.run(0x381D30, owner, lane, out, 2)
            assert struct.unpack("<4H", c.mem_read(entries, 8)) == (*expected[0], *pair)
            found.add(pair[0])
    assert len(found) == 21 and found.isdisjoint({30674, 21321, 31466})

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
        assert len(data) == 346 and data[4:6] == b"\x08\x00" and data[8] == 255
        assert data[54:] == b"\xff\xff\0\0" * 73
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
    fz = (0x2cc9, 0x2cca, 0x2ccb, 0x2ccc, 0x2ccd, 0x2d8d, 0x2d8e)
    expected = [20000 + ident for ident, w in zip(fz, (8, 4, 22, 30, 16, 10, 10)) for _ in range(w)]
    for roll, ident in enumerate(expected):
        assert g.run(0x319318, point, item, quantity) == 1
        assert g.half(item) == ident and c.mem_read(quantity, 1)[0] == 1
    original = g.get(point + 56)
    g.put(QUEST + 224, number)
    g.put(QUEST + 80, 2)
    for policy in [1, 0, 2, 1]:
        depart(policy)
        samples = []
        weights = (20, 11, 55, 74, 40, 25, 25) if policy == 1 else (8, 4, 22, 30, 16, 10, 10)
        for roll, expected_item in enumerate([20000 + x for x, w in zip(fz, weights)
                                              for _ in range(w)]):
            assert g.run(0x319318, point, item, quantity) == 1
            assert g.half(item) == expected_item, (number, policy, roll, expected_item, g.half(item))
            samples.append(g.half(item))
        assert g.get(point + 56) == original
        assert samples.count(31466) == (11 if policy == 1 else 4)
    roll = 30
    g.put(QUEST + 224, 11408)
    assert g.run(0x319318, point, item, quantity) == 1 and g.half(item) == expected[roll]
    g.put(QUEST + 224, number)
    hunter, methods = g.alloc(13100), g.alloc(944)
    award, message = g.alloc(4), g.alloc(4)
    g.put(hunter, methods)
    g.put(methods + 868, award)
    g.put(methods + 940, message)
    c.mem_write(hunter + 12974, struct.pack("<H", g.half(point + 76)))
    # The nameplate queries the item's rarity and icon. Give it a real row.
    info, res, data = (g.alloc(n) for n in (128, 128, 32000 * 56))
    g.put(0x18583A8, info)
    g.put(info + 28, res)
    g.put(res + 100, 32000)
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
    assert all(expected[0] in x for x in received), received
    # Negative control. An absent body index would have returned item 1716.
    g.put(point + 56, 0x159FB20)
    assert g.run(0x319318, point, item, quantity) == 1
    assert g.half(item) == 1716 and c.mem_read(quantity, 1)[0] == 1
    print(f"{number}: 200 reward rolls, PSB {bank_id}, body radius 450, "
          "800 body rolls (4/100 and 11/250), 4 uses, 4 drops, fallback control 1716.")


if __name__ == "__main__":
    parser = replay_parser(__doc__, "native")
    parser.add_argument("--sdk", type=Path, default=SDK_NRO)
    parser.add_argument("--arc", type=Path, help="Override the packaged em114_00.arc")
    args = parser.parse_args()
    elf = args.elf.read_bytes()
    arc = args.arc or args.native / "arc/enemy/em114_00.arc"
    for tier in TIERS:
        replay(elf, args.native, arc, tier.number, tier.bank, args.sdk)
