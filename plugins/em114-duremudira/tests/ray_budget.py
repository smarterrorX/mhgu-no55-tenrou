"""Read the generated ray selector ranges. Model a complete wave, not GPU time."""
from argparse import ArgumentParser
from collections import defaultdict
from pathlib import Path
import re
import struct

PLUGIN = Path(__file__).resolve().parents[1]


def read_bank(path):
    text = path.read_text(encoding="utf8")
    binary = re.search(r"pub const EFFECTS: [^\n]+?, &\[([^\]]+)\]", text)
    assert binary, "Need the generated monster bindings"
    rows = tuple(struct.iter_unpack("<HH", bytes(map(int, binary[1].split(",")))))
    routes = {int(k): rows[int(i)] for k, i in re.findall(r"pub const FX_1400_(\d+):usize=(\d+);", text)}
    events = {}
    for group in (4, 5, 7):
        start = f"pub const CHILDREN_1400_{group}: &[ChildEmitter] = &["
        source = text.split(start, 1)[1].split("];", 1)[0]
        matches = re.findall(r"route: FX_1400_(\d+), delay: (\d+), interval: (\d+), life: (\d+)", source)
        assert len(matches) == source.count("ChildEmitter {") > 0
        events[group] = [tuple(map(int, row)) for row in matches]
    return routes, events


def paths(routes, events, group):
    # The root and zero-age children are synchronous, delayed emissions are
    # scoped to their own update. Counting one registration per delayed age
    # is conservative when several ages or points arrive in the same update.
    at = defaultdict(list)
    at[0].append(group)
    for route, delay, interval, life in events[group]:
        assert delay % 2 == interval % 2 == 0 and interval and life
        for age in range(delay, delay + life, interval):
            at[age].append(route)
    order = []
    for t, channels in sorted(at.items()):
        for channel in channels:
            start, count = routes[channel]
            order.extend((t, v) for v in range(start, start + count))
    return at, order


def full_waves(sdt, start, end, phase):
    # BeamClock consumes source samples at speed 1 for 107/132/134/144.
    # Include birth and the final tick; the independent origin is separate.
    ticks = [(phase + i) % 30 for i in range((end - start) // 2 + 1)]
    return int(sdt in (35, 41)) + sum(sdt == 41 and t % 5 == 0 for t in ticks)


def verify(path):
    rows, events = read_bank(path)
    summary = {}
    for kind, root, layers, registrations, shared in ((35, 7, 140, 32, 24), (41, 4, 60, 16, 8)):
        at, seq = paths(rows, events, root)
        assert 4 * len(seq) == layers
        assert 4 * sum(map(len, at.values())) == registrations
        assert 4 * len(at) == shared
        # Check every subset of the three terrain probes, leaving the origin
        # in place. Selector order matters even for coincident waves.
        for mask in range(8):
            start = [p for p in range(4) if p == 0 or mask & (1 << (p-1))]
            for copies in (1, 2):
                # One emission event may deliver a parent and several children.
                def queued(scope):
                    result = []
                    for x in start:
                        for c in range(copies):
                            for age, routes in sorted(at.items()):
                                batch = []
                                for k in routes:
                                    first, size = rows[k]
                                    dst = batch if scope else result
                                    dst.extend((age + 2*x, x, c, sel) for sel in range(first, first + size))
                                result.extend(batch)
                    return sorted(result, key=lambda r: r[0])
                before = queued(False)
                after = queued(True)
                assert before == after and len(after) == len(seq)*copies*len(start)
        summary[kind] = dict(layers=layers, individual=registrations, grouped_upper=shared)
    for start, end, expected in ((62, 168, {11, 12}), (250, 328, {9})):
        assert {full_waves(41, start, end, p) for p in range(30)} == expected
    assert {full_waves(35, 32, 104, p) for p in range(30)} == {1}
    assert {full_waves(34, 222, 254, p) for p in range(30)} == {0}
    main, _ = paths(rows, events, 5)
    assert main[0] == [5, 6]
    return summary


if __name__ == "__main__":
    cli = ArgumentParser(description=__doc__)
    cli.add_argument("bindings", nargs="?", type=Path, default=PLUGIN/"target/assets/bindings.rs")
    args = cli.parse_args()
    if not __debug__:
        cli.error("run without -O")
    print("Static full-wave bounds, not measurements of frame time", verify(args.bindings))
