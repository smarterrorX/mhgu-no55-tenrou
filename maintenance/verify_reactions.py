"""Replay GU 1.4 contact queues and part breaks in an exported player build.

The actor and the native SDK are real ARM code. There is no renderer, mixer or
network in this fixture. Never write a save or request the reaction under test.
"""
import argparse
from pathlib import Path
import sys

# Each row is GU action -> (first MOT, first protected sample, pose density).
# Keep the expected windows independent from the production flinch selector.
WINDUPS = {
    129: (95, 70, 4), 130: (91, 82, 4), 131: (137, 50, 4), 137: (143, 30, 4),
    140: (90, 66, 1), 141: (96, 86, 4), 142: (100, 50, 8), 148: (140, 32, 1),
}
PROTECTED = {
    132: 146, 133: 147, 134: 106, 135: 93, 136: 136, 138: 144, 139: 145, 143: 101,
    144: 89, 145: 131, 146: 133, 147: 138, 149: 11, 150: 109, 151: 109, 152: 109,
    153: 25, 154: 77, 155: 110, 156: 7, 157: 7, 158: 7, 159: 7,
}


class Arena:
    def __init__(self, native, sdk, elf, quest, slot):
        # As in verify_status, supply the minimal GU scene for the actor update.
        from verify_status import TenrouGame, directories, initialize_ailments, observe_monster_audio

        self.game = g = TenrouGame(elf)
        hooks = {0x50B64, 0xADB3C, 0x76154, 0x99DB8, 0x9D8B4, 0xBAAAC, 0x755B4}
        plugin = native / "plugins/em114_duremudira.nro"
        self.actor = a = g.spawn(native, quest, sdk, plugin, hooks)
        assert {0x99DB8, 0x9D8B4, 0x76154} <= g.trampolines.keys()
        self.status = s = g.get(a + 5160)
        self.clips = []

        def play(_, clip, *_args):
            self.clips.append(clip)
            g.write(a + 1280, "f", 0.)
            g.write(a + 1206, "B", 0)

        for address in (0xC46C8, 0xBCAA0, 0x194E8, 0x31B16C, 0x887648, 0x887660,
                        0x53A0F8, 0x53A154, 0x16ABAC, g.trampolines[0xADB3C],
                        0x32A400, 0x19384, 0x4DF890, 0x27C8F8, 0x274CE4):
            g.replace(address)
        g.replace(0xAFF40, play)
        g.replace(0x13EFDAC, lambda dst, n, *_: g.cpu.mem_write(dst, bytes(n)))  # memclr
        g.put(0x18977A0, g.alloc(8192))
        g.write(g.get(0x2126764) + 104, "f", 1.)
        observe_monster_audio(g, a)
        g.write(s + 416, "2B", 1, 0)
        g.put(s + 424, 1)
        g.write(s + 564, "B", 255)
        g.write(a + 29728, "B", 1)
        g.write(s + 880, "2I", 30000, 30000)
        g.write(a + 28, "f", 1.)
        g.write(a + 5164, "f", 1.)
        emc = (native / "enemy/em114_00/main.emc").read_bytes()
        length, offset = next(directories(emc))[0]
        tables, main, entry = g.alloc(84), g.alloc(8), g.alloc(length)
        g.cpu.mem_write(entry, emc[offset:offset + length])
        g.put(main, entry)
        g.put(tables, main)
        g.put(a + 29428, tables)
        initialize_ailments(g, a)
        self.enter(slot)

    def enter(self, slot):
        self.game.run(0x76AFC, self.actor, 3, slot)
        self.tick()
        assert self.action() == (3, slot)

    def action(self):
        return tuple(self.game.cpu.mem_read(self.actor + 29664, 2))

    def tick(self, end=False):
        self.game.write(self.actor + 1206, "B", 4 if end else 0)
        self.game.run(0xADB3C, self.actor)

    def settle(self):
        self.game.run(0x97DDC, self.actor)
        self.game.run(0x9D67C, self.actor)


def check_ko(arena):
    from monster_network import advance_ailment
    g, a, s = arena.game, arena.actor, arena.status

    def state():
        return (g.get(s + 880), arena.action(), g.half(s + 23928), g.half(s + 23926),
                g.half(s + 24072), advance_ailment(g, a, 0))

    # Sleep, poison, paralysis, tranq and blast cannot replace or suppress KO.
    base = (30000, (3, 137), 350, 0, 0, 0.)
    for channel in range(11, 16):
        g.run(0x9D8B4, a, 0, channel, 0, 2000, 0)
        arena.settle()
        assert state() == base, channel
    for zone in range(7):
        g.run(0xBAB88, a, zone)
        rate = g.cpu.mem_read(g.run(0xBAB60, a, zone) + 8, 1)[0]
        assert rate == (100 if zone == 0 else 0)
        if zone:
            g.run(0x9DB54, a, zone, zone, 2000)
            arena.settle()
            assert state() == base, zone

    for threshold in (350, 650, 950, 1250, 1550, 1550):
        if arena.action() == (0, 0):
            arena.enter(137)
        assert state() == (30000, (3, 137), threshold, 0, 0, 0.)
        g.run(0x9DB54, a, 0, 0, threshold - 1)
        arena.settle()
        assert state() == (30000, (3, 137), threshold, threshold - 1, 0, 0.)
        g.run(0x9DB54, a, 0, 0, 1)
        arena.settle()
        assert state() == (30000, (10, 32), threshold, 0, 16, 300.)
        n = len(arena.clips)
        arena.tick()
        assert arena.clips[n:] == [102]
        assert advance_ailment(g, a, 299) == 1
        # Only the animation clock loops. An end pulse at the exported
        # loop start must neither play another collapse nor clear KO.
        g.write(a + 1280, "f", 58.)
        arena.tick(True)
        arena.tick()
        assert arena.clips[n:] == [102] and g.half(s + 24072) & 16
        assert advance_ailment(g, a, 1) == 0
        arena.tick()
        assert arena.clips[n:] == [102, 103]
        assert not g.half(s + 24072) & 16
        arena.tick(True)
        assert arena.action() == (0, 0)


def cases():
    for slot, (clip, start, density) in WINDUPS.items():
        for part in range(3):
            for edge in (-1, 0, 1):
                yield slot, clip, part, start * density + edge, edge < 0
    for slot, clip in PROTECTED.items():
        for part in range(3):
            yield slot, clip, part, 1, False
    for part in range(3, 7):
        yield 137, 143, part, 119, False


def check_break(arena, slot, clip, part, cursor, interrupt):
    from monster_network import cross_part_threshold
    g, a, s = arena.game, arena.actor, arena.status
    assert arena.clips == [clip]
    assert g.cpu.mem_read(s + 417, 1)[0] != 0  # Entry has already been consumed.
    cross_part_threshold(g, a, part)
    arena.tick()
    assert arena.action() == (3, slot) and g.half(s + 948) == 0
    g.write(a + 1280, "f", float(cursor))
    cross_part_threshold(g, a, part)
    arena.tick()
    assert g.run(0x9D428, a, part) == 2
    assert g.half(s + 948) == (2 << part if part < 3 else 0)
    assert (arena.clips[-1] == 62) == interrupt
    if interrupt:
        for _ in range(8):
            assert arena.action() == (10, 7)
            arena.tick()
        assert arena.action() == (0, 0)
    else:
        assert arena.action() == (3, slot)


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("tree", type=Path)
    cli.add_argument("sdk", type=Path)
    args = cli.parse_args()
    if not __debug__:
        cli.error("assertions required")
    tree = args.tree.resolve(strict=True)
    root = tree / "plugins/em114-duremudira"
    native = root / "dist/em114-duremudira/romfs/nativeNX"
    sys.path.insert(0, str(root / "tests"))
    sdk = args.sdk.resolve(strict=True)
    elf = (tree / "research/mhgu/main.elf").read_bytes()
    for quest in (11010015, 11010016, 11010017):
        check_ko(Arena(native, sdk, elf, quest, 137))
    total = accepted = 0
    for case in cases():
        slot, _, part, _, interrupt = case
        quest = 11010015 + (slot + part) % 3
        try:
            check_break(Arena(native, sdk, elf, quest, slot), *case)
        except AssertionError as error:
            raise AssertionError((quest, case)) from error
        accepted += interrupt
        total += 1
    print(f"GU head KO: 3 quests x 6 thresholds. Part breaks: {accepted}/{total} interrupt.")


if __name__ == "__main__":
    main()
