"""Read back District II PEL selectors independently; optionally replay two GU units."""
import argparse
from collections import defaultdict
from hashlib import sha256
from pathlib import Path
from struct import pack, unpack_from
import sys

PLUGIN = Path(__file__).resolve().parents[1]
ROOT = PLUGIN.parents[1]
sys.path.insert(0, str(ROOT / "tools"))
from frontier_quest import members

PEL = 0x5A525C16
EFL = 0x6D5AE854
PREFIX = "effect\\frontier_em115_00\\"


def read_lists(data):
    assert data[:8] == b"PEL\0\x0f\0\0\0"
    pos = 8
    result = []
    for section in range(3):
        n, = unpack_from("<I", data, pos)
        pos += 4
        for _ in range(n):
            count = data[pos]
            start = pos + 1
            name = data[start:start + count].decode("ascii")
            pos = start + count
            end = pos + 1 + data[pos]
            extra = data[pos:end]
            record = data[end:end + 160]
            assert len(record) == 160
            selector, = unpack_from("<H", record, 48)
            result.append((section, selector, name, extra, record))
            pos = end + 160
    assert pos == len(data)
    return result


def stock(romfs):
    # GU already uses identical definitions with separate particle IDs.
    for monster, left, right in ((57, 211, 221), (76, 361, 362)):
        tag = f"em{monster:03}_00"
        archive = romfs / f"nativeNX/arc/enemy/{tag}.arc"
        raw = archive.read_bytes()
        lists = {(n, k): read for n, k, _, _, read in members(raw)}
        data = lists[rf"effect\pel\em\{tag}u", PEL]()
        rows = {i: (name, alternate, body[:48], body[50:])
                for section, i, name, alternate, body in read_lists(data) if section == 1}
        assert rows[left] == rows[right]
        assert (rows[left][0], EFL) in lists
        print(f"GU {tag}: {left} and {right} share {rows[left][0]}.")


def index(raw):
    rows = None
    assets = {}
    for name, kind, flags, _blob, read in members(raw):
        if kind == PEL:
            assert rows is None and name == PREFIX + "particles"
            rows = read_lists(read())
        elif kind == EFL:
            assert name.startswith(PREFIX) and name not in assets
            data = read()
            assert data.startswith(b"EFL\0\x06\x03\x12\x20")
            assets[name] = (flags, data)
    assert rows and len(rows) == 4640
    assert {name for _, _, name, _, _ in rows} == set(assets)
    for n, (section, number, _, alt, _) in enumerate(rows):
        assert (section, number, alt) == (1, n, b"\0")
    return rows, assets


def equivalent(original, packed):
    rows, files = index(packed)
    source_rows, source_files = index(original)
    assert len(source_files) == len(source_rows)
    assert len(files) == len(set(source_files.values())) < len(rows)
    aliases = defaultdict(list)
    for before, after in zip(source_rows, rows, strict=True):
        section, slot, name, extra, props = before
        assert name == PREFIX + f"e{slot}"
        assert (section, slot, extra, props) == (after[0], after[1], after[3], after[4]), slot
        assert source_files[name] == files[after[2]], slot
        aliases[after[2]].append(slot)
    most = max(aliases.values(), key=len)
    assert len(most) >= 2 and most[0] != most[1]
    print(f"PEL: {len(rows)} separate IDs and property blocks, {len(files)} EFL files, "
          f"{len(source_files) - len(files)} duplicate resources omitted.")
    return rows, most[0], most[1]


def guest(elf, rows, first, second):
    # Exercise GU's registration, selector lookup, unit binding and release.
    # The loader, unit type dispatch and render queue are fixture boundaries.
    sys.path.insert(0, str(ROOT / "plugins/mhgu-sdk-runtime/tests"))
    from gu_replay import StrictGame
    from verify_equipment_registry import install_libc_stubs

    assert rows[first][2] == rows[second][2] and first != second
    game = StrictGame(elf.read_bytes())
    install_libc_stubs(game)

    def stub(fn):
        code = game.alloc(4)
        game.stub(code, fn)
        return code

    owner, methods, pel, directory = [game.alloc(n) for n in (128, 64, 240, 4 * len(rows))]
    game.put(0x2126A64, owner)
    game.put(owner, methods)
    game.put(methods + 60, 0xBC8414)
    game.put(pel + 72, 1)
    game.put(pel + 80, 1)
    game.put(pel + 124, len(rows))
    game.put(pel + 136, directory)
    for slot, record in enumerate(rows):
        row = game.alloc(192)
        game.cpu.mem_write(row + 32, record[4])
        game.put(directory + 4 * slot, row)
        assert game.half(row + 80) == slot

    # Two independently parsed PEL rows resolve the same immutable file.
    # Only lookup by path is stubbed. GU 324300 owns the per-row cache,
    # GU 3241BC drops that row's reference through the real BC8414.
    generator = game.alloc(192)
    game.put(generator + 72, 1)
    game.put(generator + 80, 1)
    requests = []

    def load(_owner, kind, name, flags):
        assert kind == 0x21257B8 and flags == 2
        assert game.string(name) == rows[first][2]
        requests.append(name)
        game.put(generator + 72, game.get(generator + 72) + 1)
        return generator

    game.put(methods + 48, stub(load))
    manager, pointers, handles, counts, invalid = [game.alloc(n) for n in (192, 16, 32, 16, 8)]
    game.put(0x188A0D4, manager)
    game.put(0x2126F48, game.alloc(256))
    for i, value in enumerate((1, pointers, handles, counts, invalid)):
        game.put(manager + 92 + 4 * i, value)
    game.put(invalid + 4, 0xFFFFFFFF)
    game.put(handles + 4, 0xFFFFFFFF)
    vtable, submitted = game.alloc(80), []
    for offset in (72, 76):
        game.put(vtable + offset, stub(lambda *_: 1))
    game.stub(0xC067EC, lambda _m, _a, unit, _b: submitted.append(unit))
    for order in ((first, second), (second, first)):
        submitted.clear()
        requests.clear()
        for selector in order:
            row = game.get(directory + 4 * selector)
            name = rows[selector][2].encode("ascii")
            text = game.alloc(9 + len(name))
            # Keep a fixture-owned string reference until the guest closes.
            game.cpu.mem_write(text, pack("<II", 2, len(name)) + name + b"\0")
            game.put(row + 8, 1)
            game.put(row + 20, text)
            for _ in range(2):
                assert game.run(0x324300, row, 0) == generator
                assert game.get(row + 12) == generator
        assert len(set(requests)) == len(requests) == 2 and game.get(generator + 72) == 3
        handle = game.run(0x3268D8, manager, pel, 0)
        slot = game.get(handle + 4)
        assert slot == 0 and game.get(counts) == 1 and game.get(pel + 72) == 2
        for selector in order:
            unit = game.alloc(416)
            game.put(unit, vtable)
            game.cpu.mem_write(unit + 304, pack("<3f", float(selector), 90., -5.))
            assert game.run(0x3267D0, manager, unit, slot, 1, selector, 0) == 1
            assert game.get(unit + 52) == pel and game.get(unit + 64) == 1
            assert game.get(unit + 68) == selector
        a, b = submitted
        assert a != b and game.get(pel + 72) == 4
        assert not game.run(0x3267D0, manager, game.alloc(416), slot, 1, len(rows), 0)
        assert submitted == [a, b] and game.get(pel + 72) == 4
        game.run(0x326C78, manager, handle, 0)
        assert game.get(pointers) == game.get(counts) == 0 and game.get(pel + 72) == 3
        live_b = bytes(game.cpu.mem_read(b, 416))
        game.run(0x32A104, a)
        assert game.get(a + 52) == 0 and game.get(pel + 72) == 2
        assert bytes(game.cpu.mem_read(b, 416)) == live_b
        assert live_b[304:316] == pack("<3f", float(order[1]), 90., -5.)
        game.run(0x32A104, b)
        assert game.get(b + 52) == 0 and game.get(pel + 72) == 1
        for i, selector in enumerate(order):
            row = game.get(directory + 4 * selector)
            assert game.get(row + 12) == generator
            game.run(0x3241BC, row)
            assert not game.get(row + 12) and game.get(generator + 72) == 2 - i
            if not i:
                other = game.get(directory + 4 * order[-1])
                assert game.get(other + 12) == generator
    print(f"Two GU units, selectors {first}/{second}, both orders, invalid selector and per-unit release OK.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--before", type=Path, required=True)
    parser.add_argument("--arc", type=Path, help="final, compacted ARC")
    parser.add_argument("--romfs", type=Path, help="also check two original GU precedents")
    parser.add_argument("--elf", type=Path, help="also run the optional local ARM unit test")
    args = parser.parse_args()
    if not __debug__:
        parser.error("keep Python assertions enabled")
    if args.romfs:
        stock(args.romfs)
    source = args.before.read_bytes()
    if args.arc:
        compact = args.arc.read_bytes()
    else:
        sys.path.insert(0, str(PLUGIN))
        import atlas
        compact, _, _, _ = atlas._rewrite(args.before, source)
        print("In-memory projection only; no installed files.")
    listing, a, b = equivalent(source, compact)
    if args.elf:
        guest(args.elf, listing, a, b)
    print("ARC", sha256(source).hexdigest(), "compact", sha256(compact).hexdigest())
