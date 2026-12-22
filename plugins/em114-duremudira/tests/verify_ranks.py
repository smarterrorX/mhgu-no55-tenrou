"""Replay GU's rank selection for all three Tenrou quests and a randomized in-memory control."""

from collections import Counter

from tenrou import TIERS, packaged_quest
from tenrou_replay import TenrouGame, replay_parser
from gu_replay import QUEST


def replay(elf, native, ext, number, ranks):
    game = TenrouGame(elf)
    mode = ext[108]
    assert game.decode(native, number, ext) == 114
    # Register the decoded first spawn under a synthetic monster network ID.
    net_id = 7
    game.run(0x3AA104, QUEST, QUEST + 4900, 0, net_id)
    record = game.run(0x3A8EF4, QUEST, net_id)
    assert record == QUEST + 5344
    assert bytes(game.cpu.mem_read(record, 8)) == bytes((100, 0, 0, *ranks, 3 if number == 11010017 else 1, mode))

    # 0x493CC dispatches to the original sEnemy vtable's rank selector.
    roster = game.alloc(12000)
    game.put(roster, 0x173331C)
    game.put(0x1851FE0, roster)
    assert game.get(game.get(roster) + 56) == 0x68310
    game.stub(0x3AB2B4, lambda *_: condition)
    for condition in (0, 1):
        # Control mode 2 uses table 2 or 4. Defense never gets a random offset.
        offsets = {-2: 20, -1: 35, 0: 45} if condition else {-2: 10, -1: 25, 0: 25, 1: 20, 2: 20}
        for column, rank in enumerate(ranks):
            counts = Counter(game.run(0x493CC, column, net_id, roll) for roll in range(100))
            expected = {rank: 100}
            if mode == 2 and column != 2:
                # 68310 clamps the G4 +2 control roll to the last NAN row.
                expected = Counter()
                for offset, weight in offsets.items():
                    expected[min(140, rank + offset)] += weight
            assert counts == expected, (mode, condition, column, counts, expected)


def main():
    args = replay_parser(__doc__, "native").parse_args()
    elf = args.elf.read_bytes()
    for tier in TIERS:
        number, ranks = tier.number, tier.ranks
        ext = packaged_quest(args.native, number)
        assert ext[105:109] == bytes((*ranks, 0)), "unexpected ranks or randomization table"
        replay(elf, args.native, ext, number, ranks)
        print(f"GU quest {number}: 600 rank checks passed. HP/attack/defense indices fixed at {ranks}.")
        replay(elf, args.native, ext[:108] + b"\x02" + ext[109:], number, ranks)
        print("Control: 600 rank checks reproduced the two random distributions and fixed defense.")


if __name__ == "__main__":
    main()
