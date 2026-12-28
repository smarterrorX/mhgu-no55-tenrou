"""Independently compare the ordinary and optional District II archives."""
import argparse
from collections import Counter, defaultdict
from hashlib import sha256
from pathlib import Path
import re
from struct import iter_unpack, unpack_from
import sys

PLUGIN = Path(__file__).resolve().parents[1]
sys.path[:0] = [str(PLUGIN), str(PLUGIN / "tests")]
import compact
from appearance_efl import EFL, PEL, guest, index
from frontier_quest import members
from verify_d2_effects import check_routes


def ranges(names, extra):
    names_by_id = {int(i): key for key, i in re.findall(r"pub const (FX_\d+_\d+):usize=(\d+);", names)}
    names_by_id[354] = "GROUND_SHADOW"
    src = "\n".join(p.read_text("utf-8") for p in (PLUGIN / "src").rglob("*.rs"))
    roots = set(re.findall(r"FX_\d+_\d+", src)) | set(re.findall(r"route:(FX_\d+_\d+)", names))
    roots.add("GROUND_SHADOW")
    children = {f"FX_{parent}": re.findall(r"route: (FX_\d+_\d+)", text)
                for parent, text in re.findall(r"CHILDREN_(\d+_\d+): &\[ChildEmitter\] = &\[\n(.*?)\];", names, re.S)}
    live = roots.copy()
    while True:
        more = {item for caller in live for item in children.get(caller, ())} - live
        if not more:
            break
        live.update(more)
    held = live | children.keys() | {k for items in children.values() for k in items} | set(extra)
    held.update(f"FX_{b}_{i}" for b, indices in compact.PROTECTED.items() for i in indices)
    data = re.search(r'pub const EFFECTS: .+BankSource::new\(c".+?", &\[(.*?)\]\);', names)[1]
    table = list(iter_unpack("<HH", bytes(map(int, data.split(",")))))
    assert len(table) == len(names_by_id) == 355 and held <= set(names_by_id.values())

    def expand(keys):
        return {j for i, (first, count) in enumerate(table) if names_by_id[i] in keys
                for j in range(first, first + count)}
    return expand(live), expand(held), table, names_by_id


def reject(fn, *args):
    try:
        fn(*args)
    except ValueError:
        return
    raise AssertionError(f"unsafe input accepted by {fn.__name__}")


def negative(source, names, image, protected, ranges, keys):
    files = compact.read_sources()
    args = files, names, image
    unused = next(i for i, (first, _) in enumerate(ranges) if first not in protected)
    slot = ranges[unused][0]
    assert slot in compact.coverage(*args, [keys[unused]])
    named = f"\n    flash(ctx, port::{keys[unused]}, pos, 0);\n"
    changed = {**files, "effects.rs": files["effects.rs"] + named}
    assert slot in compact.coverage(changed, names, image)
    for expr in ("123", "source + 3", "port::FX_9999_9"):
        reject(compact.coverage, {**files, "effects.rs": changed["effects.rs"].replace(
            "port::" + keys[unused], expr)}, names, image)
    reject(compact.coverage, {**files, "other.rs": "let _ = EFFECTS.open();"}, names, image)
    reject(compact.coverage, files, names.replace("route:FX_1162_37", "route:12", 1), image)
    reject(compact.coverage, files, names.replace("route: FX_1160_8", "route: FX_1160_7", 1), image)
    reject(compact.coverage, files, names.replace("FX_1160_0:usize=0", "FX_1160_0:usize=3"), image)
    reject(compact.coverage, files, names, image.replace(b"frontier_em115", b"frontier_em939"))
    reject(compact.coverage, *args, ["FX_9999_0"])
    objects = compact.catalogue(source)
    raw = objects.copy()
    key = next(k for k in objects if k[1] not in (EFL, PEL))
    raw[key] = (*objects[key][:2], lambda: b"effect\\frontier_em115_00\\e99\0")
    reject(compact.validate, raw)
    reject(compact.catalogue, source + b"\0")
    reject(compact.catalogue, source[:88] + bytes(4) + source[92:])
    print("New named calls and reservations retain their selectors. Twelve unsafe changes rejected.")


def compare(source, candidate, protected):
    old, objects = index(source)
    new, actual = index(candidate)
    assert len(old) == len(new) == 4640 and len(objects) == 3766
    expected = {old[i][2] for i in protected}
    assert expected == actual.keys()
    counts = Counter(r[2] for r in new)
    for i, ((a, j, before, alt, props), (b, k, after, other, data)) in enumerate(zip(old, new, strict=True)):
        assert (a, j, alt, props) == (b, k, other, data) and len(before) == len(after)
        if i in protected or before in expected:
            assert before == after and actual[after] == objects[before]
        else:
            assert counts[after] <= 3 and after != old[-1][2]
    # Check packed data and dependency order, including every sound, motion,
    # material and model. No interpretation of the live actor is needed here.
    full = [(n, kind, flags, packed) for n, kind, flags, packed, _ in members(source)
            if kind != EFL or n in expected]
    changed = []
    for old_item, row in zip(full, members(candidate), strict=True):
        n, kind, flags, packed = old_item
        assert (n, kind, flags) == row[:3]
        if packed != row[3]:
            changed.append(kind)
    assert changed == [PEL]
    assert len(full) == 622 + len(expected)
    print(f"{len(protected)} protected selectors. {len(actual)} generators. "
          f"{sum(n.startswith('sound') for n, *_ in full)} unchanged sound resources.")
    return old, new


def pairs(before, after, live):
    aliases = defaultdict(list)
    for i, row in enumerate(after):
        aliases[row[2]].append(i)
    same = next(pair[:2] for rows in aliases.values() if len(pair := [i for i in rows if i in live]) >= 2)
    reused = next((i, j) for rows in aliases.values() for i in rows if i in live
                  for j in rows if before[j][2] != after[j][2])
    return same, reused


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--native", required=True, type=Path, help="full nativeNX root")
    parser.add_argument("--arc", required=True, type=Path, help="isolated compact candidate")
    parser.add_argument("--reserve", action="append", default=[])
    parser.add_argument("--elf", type=Path, help="also replay two shared particle units in both orders")
    args = parser.parse_args()
    if not __debug__:
        parser.error("keep Python assertions enabled")
    source = (args.native / "arc/enemy" / compact.ARC).read_bytes()
    candidate = args.arc.read_bytes()
    compact.catalogue(candidate)
    files, names, binary = compact.inputs(args.native)
    live, hold, intervals, keys = ranges(names, args.reserve)
    assert live <= hold == compact.coverage(files, names, binary, args.reserve)
    [pel] = [load() for _, kind, _, _, load in members(candidate) if kind == PEL]
    check_routes(names, pel, binary)
    before, after = compare(source, candidate, hold)
    negative(source, names, binary, hold, intervals, keys)
    for ids in pairs(before, after, live):
        print("Paired selectors", *ids)
        if args.elf:
            guest(args.elf, after, *ids)
    print("Full", sha256(source).hexdigest(), "candidate", sha256(candidate).hexdigest())


if __name__ == "__main__":
    main()
