"""Observe native District II REM and PSB draws with both guardian NROs loaded."""
from hashlib import sha256
from pathlib import Path
import struct
import sys

from verify_d2_quest import BODY, DISTRICT, REWARDS, NUMBER
from verify_d2_access import MODULES
from tenrou import packaged_quest
from tenrou_replay import TenrouGame, boot, decode_boss, replay_parser
from verify_carve import attach
from gu_replay import QUEST, SDK_NRO
from monster_replay import member


def resource(game, data, loader, size, vtable=0):
    """Supply a memory stream. GU parses the REM, PSB or DTP itself."""
    cpu = game.cpu

    def stream(buf, src, *_):
        cpu.mem_write(buf, struct.pack("<5I", 0x1787AD8, 0, src, 0, len(data)))
        return buf

    def read(buf, dest, count, *_):
        pos = game.get(buf + 12)
        assert pos + count <= len(data)
        cpu.mem_write(dest, data[pos:pos + count])
        game.put(buf + 12, pos + count)
        return count

    game.replace(0x8260D4, stream)
    game.replace(0x82710C, read)
    res, src = game.alloc(size), game.alloc(len(data))
    game.put(res, vtable)
    cpu.mem_write(src, data)
    assert game.run(loader, res, src) == 1
    return res


def main_rewards(game, quest, depart, rolls):
    cpu = game.cpu
    table, owner, out, entries = (game.alloc(n) for n in (64, 32, 8, 36))
    game.put(out, entries)
    game.put(out + 4, 8)
    game.put(entries + 32, 0xB00BFACE)
    game.put(QUEST + 172, table)
    game.put(QUEST + 236, 0x129)
    game.put(QUEST + 240, 115)
    qdl = member(quest, rf"loc\quest\questLink\questLink_{NUMBER}")
    for lane in range(2):
        start = 12 + 20 * (lane + 8)
        label = qdl[start:start + 16].split(b"\0")[0].decode()
        raw = member(quest, rf"quest\rem\{label}", 0x5B3C302D)
        game.put(table + 36 + 4 * lane, resource(game, raw, 0x39C8F4, 112))

    game.replace(0x381FEC, lambda *_: 2)
    # Exercise the real GU selection over an entire uniform cycle, while
    # varying the host's policy. Neither frozen No.55 lane may run here.
    expected = [[(item, qty) for item, qty, chance in table for _ in range(chance)]
                for table in (REWARDS, DISTRICT)]
    assert all(len(rows) == 100 for rows in expected)
    for mode in (0, 1, 2):
        game.put(QUEST + 80, 2)
        depart(mode)
        game.put(QUEST + 80, 4)
        assert game.run(0x3A5ED0, QUEST, 2, 1) == 1
        for lane, draws in enumerate(expected):
            for ticket, pair in enumerate(draws):
                rolls[0] = ticket
                cpu.mem_write(entries, bytes(32))
                game.run(0x381D30, owner, lane, out, 2)
                assert struct.unpack("<4H", cpu.mem_read(entries, 8)) == (*draws[0], *pair)
                assert not any(cpu.mem_read(entries + 8, 24)) and game.get(entries + 32) == 0xB00BFACE
    assert not any("[em114-rewards]" in line for _, line in game.logs)
    print("GU 381D30: 3 x 2 x 100 draw tickets. No.55 reward hook not applied.", flush=True)

    # Verify the actual first and second reward screens, not just the sampler.
    screen, rows = game.alloc(512), game.alloc(68)
    game.put(screen + 92, rows)
    game.put(rows + 64, 0xCAFEFEED)
    heap, methods, allocate, release = (game.alloc(n) for n in (4, 56, 4, 4))
    game.put(heap, methods)
    game.put(methods + 28, allocate)
    game.put(methods + 52, release)
    game.replace(0x7AA47C, lambda *_: heap)
    game.replace(allocate, lambda _heap, size, *_: game.alloc(size))
    game.replace(release)
    # Last ticket must be a skull, not a mirrored No.55 or subquest draw.
    rolls[0] = 99
    game.run(0x3874E0, screen, until=0x387BE4)
    shown = list(struct.iter_unpack("<HH", cpu.mem_read(rows, 64)))
    assert shown == [entry for lane in expected for entry in [lane[0], lane[-1]] + [(0, 0)] * 6], shown
    assert game.get(rows + 64) == 0xCAFEFEED
    assert not any("[em114-rewards]" in line for _, line in game.logs)
    return screen, rows


def item_info(game):
    numbers = {n for n, _ in BODY} | {n for n, _, _ in REWARDS}
    info, table, data = (game.alloc(n) for n in (128, 128, (max(numbers) + 1) * 56))
    game.put(0x18583A8, info)
    game.put(info + 28, table)
    game.put(table + 100, max(numbers) + 1)
    game.put(table + 108, data)
    for number in numbers:
        game.put(data + 56 * number + 8, number)
        game.write(data + 56 * number + 13, "BB", 5, 99)


def body(game, enemy, depart, rolls):
    cpu = game.cpu
    actor, status = game.alloc(52000), game.alloc(30000)
    game.put(actor + 5160, status)
    game.put(0x188CA48, game.alloc(256))
    game.put(0x18570D0, game.alloc(64))
    game.replace(0x887648)
    dtp = member(enemy, r"enemy\dt_base\em115_00_dtbparts", 0x1BBC291E)
    assert dtp[10] == 1 and dtp[13] == 0
    parts = resource(game, dtp, 0x5575C, 216, 0x1733020)
    game.run(0x70A4C, actor, parts)
    banks = game.alloc(20)
    for i in range(5):
        data = member(enemy, rf"enemy\hagi\hagi_s{i}_em115_00", 0x33A84E14)
        game.put(banks + i * 4, resource(game, data, 0x39AD9C, 456))
    game.run(0x70D20, actor, banks)
    game.write(status + 428, "ff", 1., 1.)
    game.write(status + 64, "3f", 20., 10., 50.)
    point, manager = game.alloc(160), game.alloc(192)
    game.put(0x1889EC0, manager)
    game.put(point + 76, 1)
    game.replace(0x31B6E0, lambda *_: point)
    game.replace(0x69BFC)  # base count without carving skills
    game.run(0xAC6C4, actor)
    assert game.get(manager + 92) == point and game.half(point + 78) == 4
    assert game.get(point + 56) == game.get(banks + 4 * 4) + 104 + 26
    assert struct.unpack("<3f", cpu.mem_read(point + 4, 12)) == (20., 10., 50.)
    assert struct.unpack("<f", cpu.mem_read(point + 68, 4)) == (450.,)
    item, quantity = game.alloc(2), game.alloc(1)
    original = game.get(point + 56)
    expected = [number for number, weight in BODY for _ in range(weight)]
    game.put(QUEST + 80, 2)
    for mode in (0, 1, 2):
        depart(mode)
        before = rolls[1]
        for ticket, number in enumerate(expected):
            rolls[0] = ticket
            assert game.run(0x319318, point, item, quantity) == 1
            assert game.half(item) == number and cpu.mem_read(quantity, 1)[0] == (3 if number == 34893 else 1), (mode, ticket)
        assert rolls[1] == before + 100 and game.get(point + 56) == original
    print("GU 319318: all three policies keep 100 PSB tickets and 1% blue.", flush=True)

    hunter, methods = game.alloc(13100), game.alloc(944)
    award, message = game.alloc(4), game.alloc(4)
    game.put(hunter, methods)
    game.put(methods + 868, award)
    game.put(methods + 940, message)
    game.write(hunter + 12974, "H", game.half(point + 76))
    received = []
    game.replace(award, lambda _, what, bag, qty: received.append((what, bag, qty)))
    game.replace(0x276278, lambda *_: hunter)
    for pc in (message, 0x31B9CC, 0x4EF090):
        game.replace(pc)
    before = rolls[1]
    rolls[0] = 0
    for left in (3, 2, 1, 0, 0):
        game.run(0x2E07C4, hunter, 1, 0)
        assert game.half(point + 78) == left and len(received) == 4 - left, (left, received)
    assert rolls[1] == before + 5 and received == [(30728, 3, 1)] * 4
    print("GU 2E07C4: four body-carve awards, fifth request rejected.", flush=True)


def claim(game, screen, rows):
    # The virtual pouch starts empty. Let GU consume each actual emitted slot
    # once; a repeated confirmation must not create the item twice.
    cpu = game.cpu
    pouch = game.alloc(600)
    game.put(0x18584B8, pouch)
    game.put(screen + 68, 3)
    game.put(screen + 96, 16)
    game.write(screen + 218, "BBH", 8, 2, 0)
    for addr in (0x3F8634, 0x3F8678, 0x1943D4):
        game.replace(addr)
    for i, pair in ((0, (417, 5)), (1, (444, 1)), (8, (34893, 15)), (9, (30729, 1))):
        game.write(screen + 216, "BB", i % 8, i // 8)
        game.run(0x388EE8, screen, 0, until=0x389BD0)
        assert not game.get(rows + 4 * i)
        after = bytes(cpu.mem_read(pouch + 26, 200))
        assert list(struct.iter_unpack("<HH", after)).count(pair) == 1
        game.run(0x388EE8, screen, 0, until=0x389E10)
        assert bytes(cpu.mem_read(pouch + 26, 200)) == after
    assert not any(cpu.mem_read(rows, 64)) and game.get(rows + 64) == 0xCAFEFEED
    print("GU 3874E0 + 388EE8: both lanes claimed once, no duplicate payout.")


def main():
    cli = replay_parser(__doc__, "native")
    cli.add_argument("--sdk", type=Path, default=SDK_NRO)
    args = cli.parse_args()
    g = TenrouGame(args.elf.read_bytes())
    district, base = MODULES["district"]
    companion = args.native / "plugins" / district
    for path in (args.sdk, companion, args.native / "plugins/em114_duremudira.nro"):
        print(path.name, sha256(path.read_bytes()).hexdigest(), flush=True)
    depart = attach(g, args.sdk, args.native)
    boot(g, companion, base)
    assert any("em115_00 registered" in line for _, line in g.logs)
    decode_boss(g, packaged_quest(args.native, NUMBER), NUMBER, map_id=87, species=115,
                native=args.native, position=(-114., 10000., -257.))
    assert g.run(0x499A0, 1) == 4
    g.put(QUEST + 224, NUMBER)
    g.put(0x188CA48, g.alloc(256))
    g.replace(0x7AF3A0, g.alloc)
    g.replace(0x37C384, g.alloc)
    g.replace(0x13EFE30, lambda dest, src, n, *_: g.cpu.mem_write(dest, bytes(g.cpu.mem_read(src, n))))
    rolls = [0, 0]

    def ticket(*_):
        rolls[1] += 1
        return rolls[0]

    g.replace(0x3F8344, ticket)
    quest = args.native / f"loc/arc/quest/q{NUMBER}.arc"
    screen, slots = main_rewards(g, quest, depart, rolls)
    item_info(g)
    body(g, args.native / "arc/enemy/em115_00.arc", depart, rolls)
    g.put(QUEST + 80, 4)
    claim(g, screen, slots)


if __name__ == "__main__":
    main()
