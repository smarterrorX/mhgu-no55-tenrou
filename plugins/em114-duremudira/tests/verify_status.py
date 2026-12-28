"""Compare em114's packaged HDE with retail GU poison grades and thunderblight in ARM."""

import csv
from struct import unpack_from
from types import SimpleNamespace

from tenrou import attack_rate, difficulty_table, read_member, strikes, tag, u16, u32
from tenrou_replay import TenrouGame, contact_parser
from verify_senses import receiver
from verify_toxin import VENOM_HOOKS, load
from monster_network import MonsterLink, advance_ailment
from verify_identity import initialize_ailments, observe_monster_audio
from verify_monster_emc import directories


def recovery_setup(native, elf, sdk, plugin=None, motion_headers=None):
    """Use the real reaction dispatcher, with a spy for clip installation."""
    g = TenrouGame(elf.read_bytes())
    write, stub = g.write, g.replace
    plugin = plugin or native / "plugins/em114_duremudira.nro"
    a = g.spawn(native, 11010017, sdk, plugin, {0x50B64, 0xADB3C, 0x76154})
    s = g.get(a + 5160)
    write(g.get(0x2126764) + 104, 'f', 1.)
    clips = []

    def play(_, clip, *_args):
        clips.append(clip)
        write(a + 1280, 'f', 0.)
        write(a + 1206, 'B', 0)
        if motion_headers is not None:
            # The renderer isn't running. Present the actual header's final
            # sample and loop start to GU's native playback clock (951A80).
            assert clip in motion_headers
            g.put(a + 1188, 1)
            g.put(a + 1204, clip)
            g.put(a + 1208, 0)
            g.put(a + 1212, 0)
            write(a + 1276, '5f', 0., 0., 0., 0., 1.)

    for address in (0xC46C8, 0xBCAA0, 0x194E8, 0x31B16C, 0x887648, 0x887660,
                    0x53A0F8, 0x53A154, 0x16ABAC, g.trampolines[0xADB3C],
                    0x32A400, 0x19384, 0x4DF890, 0x27C8F8, 0x274CE4):
        if motion_headers is not None and address == 0x53A0F8:
            if address in g.traps:
                g.cpu.hook_del(g.traps.pop(address))
            continue
        stub(address)
    stub(0xAFF40, play)
    observe_monster_audio(g, a)
    write(s + 416, '2B', 1, 0)
    g.put(s + 424, 1)
    write(s + 564, 'B', 255)
    write(a + 29728, 'B', 1)
    write(s + 880, '2I', 30000, 30000)
    write(a + 28, 'f', 1.)
    write(a + 5164, 'f', 1.)
    emc = (native / 'enemy/em114_00/main.emc').read_bytes()
    length, offset = next(directories(emc))[0]
    tables, main, entry = g.alloc(84), g.alloc(8), g.alloc(length)
    g.cpu.mem_write(entry, emc[offset:offset + length])
    g.put(main, entry)
    g.put(tables, main)
    g.put(a + 29428, tables)
    initialize_ailments(g, a)
    return g, a, s, clips


def verify_recovery(native, elf, sdk, plugin=None):
    """Exercise 10:32 and takeover around the sole recovery end pulse."""
    g, a, s, clips = recovery_setup(native, elf, sdk, plugin)
    write = g.write

    def tick(end=False):
        write(a + 1206, 'B', 4 if end else 0)
        g.run(0xADB3C, a)

    def action():
        return tuple(g.cpu.mem_read(a + 29664, 2))

    def recover():
        start = len(clips)
        assert action() == (10, 32) and advance_ailment(g, a, 0) == 300
        tick()
        assert clips[start:] == [102]
        # The time and native end flag are independent. The motion hook is
        # a spy; these samples drive the logic on either side of GU's wrap.
        assert advance_ailment(g, a, 210) == 90
        write(a + 1280, 'f', 215.)
        tick()
        assert clips[start:] == [102]
        for marker, end in [(216., False), (217., False), (58., True),
                            (58., False), (59., False), (121., False)]:
            write(a + 1280, 'f', marker)
            tick(end)
            assert clips[start:] == [102]
        assert advance_ailment(g, a, 89) == 1
        tick()
        assert clips[start:] == [102] and g.half(s + 24072) & 16
        assert advance_ailment(g, a, 1) == 0
        tick()
        assert clips[start:] == [102, 103] and not g.half(s + 24072) & 16
        write(a + 1280, 'f', 105.)
        tick()
        assert action() == (10, 32) and clips[start:] == [102, 103]

    g.run(0x76AFC, a, 10, 32)
    recover()
    tick(True)
    assert action() == (0, 0) and g.half(s + 23928) == 650
    with MonsterLink(g, a) as link, link.snapshots():
        assert link.action(link.pack(32, group=10))
        link.receive_reaction(32)
        recover()
        tick(True)
        assert action() == (10, 32)
        g.run(0xB161C, a, link.controller)
        tick()
        assert action() == (0, 0) and clips.count(103) == 2, action()
    g.run(0x76AFC, a, 10, 32)
    recover()
    write(s + 880, 'I', 0)
    write(a + 29664, '2B', 11, 0)
    tick()
    assert clips[-1] == 68 and action() == (11, 0)
    print("Verified GU KO duration, one collapse and source 58 loop, MOT 103 recovery, late takeover and death priority.")



def verify_ko_clock(native, elf, sdk, plugin=None, *, repeated=True, delta=1):
    """Simulate the complete GU timer against the built LMT, not a forced clip end."""
    lmt = read_member(native / 'arc/enemy/em114_00.arc', r'enemy\em114\em114_00\mot\fz_pose')
    headers = {k: unpack_from("<II", lmt, u32(lmt, 8 + 4*k) + 8) for k in (102, 103)}
    assert headers == {102: (219, 58), 103: (107, 0xFFFFFFFF)}, headers
    g, actor, status, clips = recovery_setup(native, elf, sdk, plugin, headers)
    assert delta in (1, 2, 3, 4)
    g.write(status + 908, 'f', 1.)
    g.write(status + 916, 'f', 1.)
    g.write(actor + 28, 'f', float(delta))
    g.write(g.get(0x2126764) + 104, 'f', float(delta))
    g.run(0x76AFC, actor, 10, 32)
    g.run(0xADB3C, actor)
    assert clips == [102]
    def clock():
        return unpack_from('<5f', g.cpu.mem_read(actor + 1276, 20))
    def load_header(clip):
        # Only relocate the clock part of this actual LMT. No bones,
        # particles or retail animation heap are required for this trace.
        offset = u32(lmt, 8 + 4 * clip)
        header = g.alloc(64)
        g.cpu.mem_write(header + 8, lmt[offset + 8:offset + 52])
        g.put(header + 52, g.alloc(288))
        g.run(0x952C7C, actor, 0, header)
        assert clock()[2:4] == ((218., 58.) if clip == 102 else (106., 0.)), clock()
        assert bool(g.get(actor + 1212) & 4) == (clip == 103)
    load_header(102)
    assert abs(clock()[4] - 1.02) < 1.e-5, (clock(),unpack_from('<f',g.cpu.mem_read(status+920,4)))
    previous = 0.
    laps = []
    duplicates = 0
    for elapsed in range(delta, 301, delta):
        g.run(0x951A80, actor)
        left = advance_ailment(g, actor, delta)
        assert left == 300 - elapsed, (left, elapsed)
        current = clock()[1]
        if current < previous:
            laps.append((elapsed, previous, current))
            assert previous >= 218 - delta * 1.02 - .01 and 58 <= current < 58 + delta * 1.02 + .01, laps
        else:
            assert current <= 218 and current - previous <= delta * 1.02 + .01, clock()
        previous = current
        g.run(0xADB3C, actor)
        if repeated and elapsed in (12, 120, 216, 228, 276):
            # Repeat requests during a single valid stun must not restart
            # its fall or increase the resistance tier a second time.
            before = bytes(g.cpu.mem_read(status + 23928, 12))
            g.run(0x76154, actor, 10, 32, 4, 0)
            assert advance_ailment(g, actor, 0) == left
            assert bytes(g.cpu.mem_read(status + 23928, 12)) == before
            assert abs(clock()[1] - current) < 0.01
            duplicates += 1
        assert clips == ([102] if left else [102, 103]), (elapsed, clips)
    assert len(laps) == 1 and not g.half(status + 24072) & 16
    assert g.half(status + 23928) == 650
    assert not repeated or duplicates > 1
    load_header(103)
    for _ in range(150):
        g.run(0x951A80, actor)
        g.run(0xADB3C, actor)
        if tuple(g.cpu.mem_read(actor + 29664, 2)) == (0, 0):
            break
    else:
        raise AssertionError(('failed to transition from 103', clock()))
    assert clips == [102, 103]
    print(f"KO ARM: step={delta} wrap={laps[0]}, {duplicates} duplicate requests, one collapse and one recovery.")
    return laps[0]


def verify(romfs, native, elf, plugin, output, sdk=None):
    lmt = read_member(native / 'arc/enemy/em114_00.arc', r'enemy\em114\em114_00\mot\fz_pose')
    for clip, count in ((62, 107), (102, 219), (103, 107)):
        offset = u32(lmt, 8 + 4 * clip)
        assert offset and u32(lmt, offset + 8) == count, clip
        assert u32(lmt, offset + 12) == (58 if clip == 102 else 0xffffffff), clip
    if sdk:
        verify_recovery(native, elf, sdk, plugin)
        for step in (1, 2, 3, 4):
            verify_ko_clock(native, elf, sdk, plugin, delta=step)

    nx = romfs / "nativeNX"
    levels = difficulty_table(nx)
    game = elf.read_bytes()
    results = []

    def replay(folder, species, scale, callback=None):
        rows = strikes(folder, species)
        if callback:
            args = SimpleNamespace(elf=elf, native=native, sdk=callback[0], plugin=callback[1])
            receive, g, hunter, _ = load(args, 2, number=11010015, extra_hooks=VENOM_HOOKS)
        else:
            receive = receiver(game, species=species)
            g, hunter = receive.game, receive.actor

        def check(i, *, skill=None, thunder=0, defence=1000):
            row = rows[i]
            hp, _ = receive(row, skill, defence=defence, thunder=thunder, hp=150, rate=scale)
            # Read the three poison input channels and the live hunter state
            # after the native damage and ailment handlers have returned.
            plain, strong, severe = (g.half(hunter + d) for d in (12830, 12832, 12834))
            flags = g.get(hunter + 0x2770) & 0x10010000
            dose = g.half(hunter + 10380)
            element = g.get(hunter + 10320) & 0x30
            timer, = unpack_from("<f", g.cpu.mem_read(hunter + 10488, 4))
            interval, = unpack_from("<f", g.cpu.mem_read(hunter + 10384, 4))
            attr, mask, amount = unpack_from("<IQB", row, 12)
            after_tick = None
            if dose:
                # Force one *due* damage tick. The fixture has no character
                # parameter bank, so don't infer the real interval from it.
                g.put(hunter + 28, 0x3F800000)
                g.put(hunter + 10388, 0x3F800000)
                # A fresh No.55 dose starts at 0.6 HP rounded to one, even
                # when poison resistance downgraded this same contact.
                loss = 1 if callback else (2 if flags else 1)
                expected = max(0, hp - loss)
                g.run(0x2A49C0, hunter, until=0x2A4B48 if expected else 0x2A5974)
                after_tick = g.half(hunter + 5078)
                assert after_tick == expected, (species, i, hp, after_tick)
                if after_tick:
                    # Native poison clear leaves thunderblight active.
                    g.run(0x2F51D8, hunter)
                    assert g.half(hunter + 10380) == 0
                    assert g.get(hunter + 0x2770) & 0x10010000 == 0
                    assert g.get(hunter + 10320) & 0x30 == element
            results.append(dict(enemy=tag(species), hde=i, power=u16(row, 4), rate=scale,
                                attribute=hex(attr), mask=hex(mask), amount=amount, skill=skill,
                                defence=defence, thunder=thunder, hp=hp, plain=plain, strong=strong,
                                severe=severe, poison_flags=hex(flags), dose=dose, interval=interval,
                                thunder_flags=hex(element), thunder_timer=timer,
                                hp_after_one_due_tick=after_tick))
            assert timer == (3600.0 if element else 0.0), results[-1]
            assert interval == (60.0 if dose else 0.0), results[-1]
            return (plain, strong, severe), flags, dose, element, hp

        return rows, check

    _, base = replay(nx, 1, 1.0)
    assert base(7)[:4] == ((50, 0, 0), 0, 50, 0)
    assert base(7, skill=1)[:4] == ((50, 0, 0), 0, 0, 0)
    queen, poison = replay(nx, 0x401, attack_rate(levels, nx, 40416, 0x401))
    deadly = queen[2][16:25]
    assert unpack_from("<QB", deadly) == (1 << 35, 16)
    assert unpack_from("<QB", queen[3], 16) == (1 << 16, 16)
    assert poison(2)[:4] == ((0, 0, 16), 0x10000000, 16, 0)
    assert poison(3)[:4] == ((0, 16, 0), 0x10000, 16, 0)
    assert poison(2, skill=1)[:4] == ((0, 0, 16), 0x10000, 16, 0)
    assert poison(3, skill=1)[:4] == ((0, 16, 0), 0, 0, 0)
    wolf, lightning = replay(nx, 0x439, attack_rate(levels, nx, 41016, 0x439))
    assert unpack_from("<IQB", wolf[11], 12) == (0x41, 0, 0)
    conditions = [(None, t) for t in (-20, 0, 14, 15, 24, 25)] + [(1, 0), (60, 0)]
    grades = {}
    for skill, thunder in conditions:
        result = lightning(11, skill=skill, thunder=thunder)
        grade = 0 if thunder >= 25 or skill == 60 else 0x10 if thunder >= 15 else 0x20
        assert result[:4] == ((0, 0, 0), 0, 0, grade), results[-1]
        grades[skill, thunder] = grade

    scale = attack_rate(levels, native, 11010015, 114)
    assert abs(scale - 6.1) < 1e-6
    rows, encounter = replay(native, 114, scale, (sdk, plugin or native / "plugins/em114_duremudira.nro"))
    assert len(rows) == 63
    for i, row in enumerate(rows):
        damaging = i not in (47, 48, 50, 51)
        assert (u16(row, 4) > 0) == (damaging or i in (50, 51))
        assert row[16:25] == (deadly if damaging else bytes(9))
        assert u32(row, 12) == (0x40 if damaging else 1)
        for skill, thunder in conditions:
            result = encounter(i, skill=skill, thunder=thunder, defence=1600)
            if damaging:
                wanted = 0x10000 if skill == 1 else 0x10000000
                assert result[:4] == ((0, 0, 16), wanted, 16, grades[skill, thunder]), results[-1]
                assert 0 < result[4] < 150, results[-1]
            else:
                assert result[:4] == ((0, 0, 0), 0, 0, 0), results[-1]
                assert (result[4] < 150) == (i in (50, 51)), results[-1]
    # A capped hit still inflicts venom. Fatal beams skip the poison handler.
    assert encounter(3, defence=200, thunder=-20) == ((0, 0, 16), 0x10000000, 16, 0x20, 1)
    for i in (38, 39, 41):
        result = encounter(i, defence=441, thunder=3)
        assert result[1:3] == (0, 0) and result[4] == 0, results[-1]
    if output:
        with output.open("w", encoding="utf-8-sig", newline="") as stream:
            writer = csv.DictWriter(stream, fieldnames=results[0])
            writer.writeheader()
            writer.writerows(results)
    ticks = sum(r["hp_after_one_due_tick"] is not None for r in results)
    print(f"Passed {len(results)} ARM contacts including {len(rows)} packaged records x {len(conditions)} "
          f"resistance/skill cases, retail controls, capped hit and fatal beams. "
          f"Verified {ticks} due poison ticks.")


if __name__ == "__main__":
    parser = contact_parser(__doc__)
    verify(**vars(parser.parse_args()))
