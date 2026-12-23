"""Replay GU's attack countdown for each No.55 HDE row at 30–240 Hz."""

import argparse
import csv
from math import ceil
from pathlib import Path
from struct import pack, unpack_from

from verify_senses import ROOT, members, receiver


# Independent copy of the registration order. No custom lifetime overrides.
SDT = [(167, k) for k in [
    *range(51, 69), 2, 7, 8, 46, 4, 13, 14, 15, 16, 17, 21, 24, 25, 26, 28,
    29, 30, 31, 32, 33, 34, 35, 40, 41, 44, 45, 48, 49, 50,
]] + [(154, 5), (154, 7), (167, 34), (154, 5), (154, 7)]


def source_rows(data):
    result = {}
    for offset in range(0, len(data) - 27, 28):
        _, species, count, _, table = unpack_from("<4HI", data, offset)
        if species >= 0x8000:
            break
        if species in (154, 167):
            for i in range(count):
                result[species, i] = unpack_from("<HH", data, table + i * 40)
    return result


def attack_step(delay, duration, step):
    """Model MHGURecomp 0.23.1 and 0.23.2 runtime/hle/atkstep.c once at contact creation.

    Only the monster scene-clock branch is used here. The ARM guest code
    below performs the complete countdown, including delay overshoot.
    """
    if not 0. < step < 2. or duration <= 0.:
        return delay, duration
    end = delay + duration
    first = 2 * max(1, ceil(delay / 2 - .001)) - .5 * step
    if delay + .001 < first < end:
        delay, duration = first, end - first
    last = 2 * ceil(end / 2 - .001)
    return delay, duration + (last - end if last > end + .001 else 0)


def native_counter(elf, modules=None):
    receive = receiver(elf, modules)
    g = receive.game
    if modules:
        # Leave the event provider's signature intact. The inner call still
        # sees the expanded shapes before GU dispatches hunter contacts.
        assert 0x17260C not in g.hooks and 0x175FE0 in g.hooks
        assert g.get(0x172674) == 0xEB000000 | ((0x175FE0 - 0x17267C) // 4)
    actor = receive.enemy
    foreign = g.alloc(52000)
    g.put(foreign, g.get(actor))
    g.put(foreign + 46576, 111)
    g.put(foreign + 5160, g.get(actor + 5160))
    hit, shapes, record, clock = [g.alloc(n) for n in [184, 100, 32, 160]]
    g.put(0x2126764, clock)

    def count(row, step, grid, *, other=False):
        owner = foreign if other else actor
        profile = step if isinstance(step, tuple) else (step,)
        g.cpu.mem_write(record, row)
        g.cpu.mem_write(clock + 104, pack("<f", profile[0]))
        g.run(0x168BE8, hit, 1, owner, record, shapes, 0, 0, 2)
        delay, duration = unpack_from("<ff", g.cpu.mem_read(hit + 92, 8))
        assert (delay, duration) == unpack_from("<HH", row)
        assert g.cpu.mem_read(hit + 109, 1)[0] == 2
        assert not g.cpu.mem_read(hit + 49, 1)[0] & 2
        if grid:
            delay, duration = attack_step(delay, duration, profile[0])
            g.cpu.mem_write(hit + 92, pack("<ff", delay, duration))
        eligible = []
        elapsed = 0
        for i in range(2048):
            delta = profile[i % len(profile)]
            elapsed += delta
            g.cpu.mem_write(clock + 104, pack("<f", delta))
            before = bytes(g.cpu.mem_read(hit + 92, 8))
            g.run(0x16919C, hit)
            active = g.run(0x169328, hit)
            if not g.cpu.mem_read(hit + 5, 1)[0]:
                assert not active
                assert unpack_from("<f", before, 4)[0] <= 0.
                break
            after = bytes(g.cpu.mem_read(hit + 92, 8))
            if not delta:
                assert before == after
                continue
            assert bool(active) == (unpack_from("<f", after)[0] <= 0.)
            if active:
                eligible.append(elapsed)
            else:
                assert not eligible
        else:
            raise AssertionError("contact did not expire")
        assert eligible
        return eligible

    count.register = lambda row: receive(row, None, damage_only=True)
    return count


# Executable family 132. HD 112213B0/112224B0 initialise these timers.
# 11322980 decrements before the first hit. The same shape can have two lifetimes.
COMMON = [(32, 8), (10, 13), (12, 17), (18, 14), (13, 14), (10, 30)]
COMMON += COMMON[1:]  # same timers for the enraged direction variants


def verify(native, sdt, elf, cadences=None, sdk=None):
    arc = (native / "arc/enemy/em114_00.arc").read_bytes()
    [hde] = [load() for name, kind, _, _, load in members(arc)
             if kind == 0x70BB64BA and name == r"enemy\hit_data\em114_00_attackdata"]
    count_rows = len(SDT) + len(COMMON)
    assert len(hde) == 16 + 32 * count_rows
    assert unpack_from("<I", hde, 8)[0] == count_rows
    # arm 17260C operates on expanded HTS groups, independently of HDE
    # row order. Verify aliases for ordinary and enhanced control first.
    for row, group in ((24, 24), (46, 45), (47, 46), (49, 48), (50, 46)):
        assert hde[16 + 32 * row + 25] == group, (row, group)
    source = source_rows(sdt)
    modules = (sdk, native / "plugins/em114_duremudira.nro") if sdk else None
    count = native_counter(elf, modules)
    if modules:
        # Register em114 through the real hunter callback. The second
        # actor shares a row and clock but must retain GU float behavior.
        first = hde[16:48]
        count.register(first)
        base = native_counter(elf)
        for hz in (90, 144, 165, 180):
            assert count(first, 60 / hz, True, other=True) == base(first, 60 / hz, True)
    report = []
    expected = [(k, source[k]) for k in SDT] + [((132, i), (0, (n - 1) * 2)) for i, n in COMMON]
    for index, (key, raw) in enumerate(expected):
        row = hde[16 + 32 * index:48 + 32 * index]
        delay, duration = unpack_from("<HH", row)
        assert (delay, duration) == tuple(2 * (x // 2) for x in raw), (index, key, raw)
        at30 = count(row, 2, False)
        vanilla60 = count(row, 1, False)
        at60 = count(row, 1, True)
        assert at30 == list(range(max(2, delay), delay + duration + 1, 2))
        assert at60 == list(range(at30[0], at30[-1] + 1)), (key, at30, at60)
        assert vanilla60 == list(range(max(1, delay), delay + duration + 1))
        # Check the launcher's activation grid separately from motion
        # markers and from the plugin's live MWH2 cancellation. GU keeps
        # the contact through the update that exhausts its remaining time.
        profiles = [(str(rate), 60 / rate) for rate in (90, 120, 144, 165, 180, 240)]
        profiles += [("paused", (1., 0., 1., 0.)), ("skipped", (1., 3., .5, .5, 4., .5))]
        for name, profile in profiles:
            ticks = count(row, profile, True)
            longest = max(profile) if isinstance(profile, tuple) else profile
            start = attack_step(delay, duration, profile[0] if isinstance(profile, tuple) else profile)[0]
            end = delay + duration
            assert start - .001 <= ticks[0] <= start + longest + .001, (name, key, ticks[0], start)
            assert end - .001 <= ticks[-1] <= end + longest + .001, (name, key, ticks[-1], end)
            if sdk and not isinstance(profile, tuple):
                first_tick = ceil(start / profile - .001)
                last_tick = ceil(end / profile - .001)
                assert abs(ticks[0] - first_tick * profile) < .001, (name, key, ticks[0], start)
                assert abs(ticks[-1] - last_tick * profile) < .001, (name, key, ticks[-1], end)
                assert len(ticks) == last_tick - first_tick + 1
            if cadences is not None:
                cadences.append((index, name, len(ticks), round(ticks[0], 5), round(ticks[-1], 5),
                                 round(ticks[-1] - end, 5)))
        report.append([index, *key, *raw, delay, duration, at30[0], at30[-1],
                       vanilla60[0], vanilla60[-1], at60[0], at60[-1]])
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("sdt", type=Path, help="Expanded mhfsdt.bin")
    parser.add_argument("--native", type=Path, required=True, help="Packaged romfs/nativeNX")
    parser.add_argument("--elf", type=Path, default=ROOT / "research/mhgu/main.elf")
    parser.add_argument("--csv", type=Path, help="Optional row-by-row timing report")
    parser.add_argument("--cadences", type=Path, help="Per-rate engine countdowns in GU time")
    parser.add_argument("--sdk", type=Path, help="Run with this SDK and the packaged em114 plugin")
    args = parser.parse_args()
    cadences = []
    rows = verify(args.native, args.sdt.read_bytes(), args.elf.read_bytes(), cadences, args.sdk)
    if args.cadences:
        with args.cadences.open("w", encoding="utf-8", newline="") as stream:
            writer = csv.writer(stream)
            writer.writerow("hde rate samples first last overshoot".split())
            writer.writerows(cadences)
    if args.csv:
        with args.csv.open("w", encoding="utf-8", newline="") as stream:
            writer = csv.writer(stream)
            writer.writerow("hde family row raw_delay raw_duration delay60 duration60 "
                            "first30 last30 first60_raw last60_raw first60_grid last60_grid".split())
            writer.writerows(rows)
    print(f"Verified {len(rows)} SDT/HDE windows and {3 * len(rows) + len(cadences)} GU ARM countdowns. "
          f"Plugin active: {bool(args.sdk)}. 0.23.1/0.23.2 grid modeled. Live ray overrides are separate.")


if __name__ == "__main__":
    if not __debug__:
        raise RuntimeError("run without -O to enable verification")
    main()
