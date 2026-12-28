"""Read back the em145 HD body, every material state, and the physical em115 MOT tables."""
import argparse
import ast
from collections import Counter
from hashlib import sha256
import math
from pathlib import Path
import re
from struct import unpack_from as read
import sys

PLUGIN = Path(__file__).resolve().parents[1]
ROOT = PLUGIN.parents[1]
sys.path.insert(0, str(ROOT / "tools"))
from frontier_quest import members

STEM = r"enemy\em115\em115_00"
SLOTS = (7, 7, 5, 6, 5, 2, 1, 7, 6, 4, 4, 2, 1)
# Independently read from the three FMOD image references on each of the
# native palette entries. The material number isn't the image number.
ATLAS_DIGEST = "7ea037c3b40a76517caec5bd75fc743fecc04c2b39819583947ce8bfc574556d"


def u32(b, p):
    return read("<I", b, p)[0]


def read_tables(elf):
    # GU and FZ file offsets are distinct. Only PT_LOAD file-backed bytes
    # can hold the table. Ignore the fourth padding byte of each native row.
    assert elf[:6] == b"\x7fELF\x01\x01"
    ph = u32(elf, 28)
    size, count = read("<HH", elf, 42)
    segments = [read("<8I", elf, ph + i * size) for i in range(count)]

    def locate(address, n):
        p, = [off + address - va for kind, off, va, _, length, *_ in segments
              if kind == 1 and va <= address and address + n <= va + length]
        assert p + n <= len(elf)
        return p

    directory = locate(0x82C56FCC, 44)
    tables = []
    for i, n in enumerate((38, 11, 15, 57, 2, 2, 2, 2, 4, 4, 4)):
        base = locate(u32(elf, directory + 4 * i), 4 * (n + 1))
        assert elf[base + 4 * n + 1] == 255
        out = {}
        for row in range(n):
            obj, slot, on = read("3B", elf, base + 4 * row)
            assert obj < 13 and slot < SLOTS[obj] and on in (0, 1)
            mat = sum(SLOTS[:obj]) + slot
            assert mat not in out
            out[mat] = on
        tables.append(out)
    return tables


def compare_groups(groups, bindings, tables):
    text = bindings.split("pub const BODY_GROUPS:", 1)[1].split("= &", 1)[1].split(";", 1)[0]
    raw = ast.literal_eval(text)
    rules = {g: (required, forbidden) for g, phases, required, forbidden in raw if phases}
    assert len(raw) == len(rules) and set(groups.values()) <= rules.keys()
    for phase in range(3):
        for credit in range(0, 16, 2):
            # PC 10DD2BE0 -> 10E5FA50. Operate on *all* slots including
            # unchanged ones to detect an accidentally always-visible body.
            display = (credit & 2) | ((credit & 4) << 1) | ((credit & 8) >> 1)
            visible = dict.fromkeys(range(57), 1)
            visible.update(tables[0])
            visible.update(tables[(2, 1, 3)[phase]])
            if display & 2:
                visible.update(tables[5 if phase == 2 else 4])
            if display & 8:
                visible.update(tables[7 if phase == 2 else 6])
            if display & 4:
                visible.update(tables[(9, 8, 10)[phase]])
            expected = {i for i in visible if visible[i]}
            if not credit:
                assert len(expected) == (20, 26, 24)[phase]
            assert expected and all((mat >= 33) == (phase == 2) for mat in expected)
            mask = credit | (0, 0x100, 0x200)[phase]
            active = {g for g, (yes, no) in rules.items() if mask & yes == yes and not mask & no}
            got = {i for i, g in groups.items() if g in active}
            assert got == expected, (phase, credit, sorted(got ^ expected))
    assert len(set(groups.values())) >= 16
    print(f"Visibility: 24 states x 57 verified slots, {len(rules)} GU groups.")


def geometry(model):
    assert model[:6] == b"MOD\0\xd4\0"
    bones, draws, count, vertices, indices = read("<3H2I", model, 6)
    assert (bones, draws, count) == (51, 57, 57) and vertices >= 30241
    draw, vb, ib, end = read("<4I", model, 48)
    assert end == len(model) and end - ib == 2 * indices
    assert ib - vb == 28 * vertices == u32(model, 24)
    by_object, groups, total = {}, {}, 0
    objects = [i for i, n in enumerate(SLOTS) for _ in range(n)]
    for i in range(draws):
        p = draw + 48 * i
        n, flags = read("<HI", model, p + 2)
        stream, layout, first, size = read("<4I", model, p + 16)
        mat = flags >> 12 & 4095
        assert layout == 0x14D40022 and mat == i and model[p + 10] == 28
        assert stream % 28 == 0 and 0 < n < 65535 and stream // 28 + n <= vertices
        assert by_object.setdefault(objects[i], (stream, n)) == (stream, n)
        groups[mat] = flags & 4095
        strip = read(f"<{size + 1}H", model, ib + 2 * first)
        used = set(strip) - {65535}
        assert strip[-1] == 65535 and max(used) < n
        assert (min(used), max(used)) == read("<HH", model, p + 40)
        for x, y, z in zip(strip, strip[1:], strip[2:]):
            total += len({x, y, z, 65535}) == 4
    assert len(by_object) == len(set(by_object.values())) == 13 and total >= 21618
    assert sum(n for _, n in by_object.values()) == vertices
    for p in range(vb, ib, 28):
        n, t = read("<3b", model, p + 8), read("<3b", model, p + 12)
        assert max(abs(math.hypot(*axis) - 127) for axis in (n, t)) < 1
        assert abs(sum(a * b for a, b in zip(n, t))) < 230 and model[p + 15] in (127, 129)
        u, v, w1, w2 = read("<4e", model, p + 20)
        w0 = read("<H", model, p + 6)[0] / 32767
        assert all(math.isfinite(x) for x in (u, v, w1, w2)) and w1 >= 0 and w2 >= 0
        assert 0 < w0 + w1 + w2 <= 1.000001 and max(model[p + 16:p + 20]) < 51
    print(f"Body: {vertices} vertices, {total} triangles, {draws} draws, 13 shared streams.")
    return groups


def bind_pose(model):
    start = u32(model, 36)
    lo, hi = (read("<3f", model, p) for p in (80, 96))
    extent = max(b - a for a, b in zip(lo, hi))
    assert 0 < extent < 100000
    expected = [extent, 0, 0, 0, 0, extent, 0, 0, 0, 0, extent, 0, *lo, 1]
    remap = start + 51 * 152
    assert model[remap:remap + 256] == bytes(range(51)) + bytes([255]) * 205
    world, error = [], 0.

    def product(a, b):
        return [sum(a[r + 4*k] * b[4*c + k] for k in range(4)) for c in range(4) for r in range(4)]

    for i in range(51):
        index, parent, slot = read("3B", model, start + 24 * i)
        assert index == slot == i and (parent < i if i else parent == 255)
        local = read("<16f", model, start + 24 * 51 + 64 * i)
        inverse = read("<16f", model, start + 88 * 51 + 64 * i)
        assert all(math.isfinite(x) for x in (*local, *inverse))
        world.append(product(world[parent], local) if i else local)
        error = max(error, max(abs(a - b) for a, b in zip(product(world[-1], inverse), expected)))
    assert error < 0.002
    print(f"Skeleton: 51 bind transforms and inverse matrices, max residual {error:.7f}.")


def materials(mrl, files):
    assert mrl[:5] == b"MRL\0\x22" and read("<2I", mrl, 8) == (57, 58)
    path = u32(mrl, 20)
    merged = 0
    normals = set()
    for i in range(58):
        name = mrl[path + 12:path + 76].split(b"\0")[0].decode("ascii")
        path += 76
        suffix = "black" if i == 57 else f"em115_00_{i:02}"
        requested = STEM + "\\tex\\" + suffix
        if name != requested:
            assert 40 <= i <= 56 and i % 3 != 0 and (requested, 0x241F5DEB) not in files
            assert name == STEM + f"\\tex\\em115_00_{i-33:02}"
            merged += 1
        tex = files[name, 0x241F5DEB]()
        wh, levels = (4, 3) if i == 57 else (512, 10)
        assert tex[:4] == b"TEX\0" and tex[13] == 7
        assert u32(tex, 8) == wh << 19 | wh << 6 | levels
        assert len(tex) == 20 + levels * 4 + u32(tex, 16)
        offsets = [*read(f"<{levels}I", tex, 20), u32(tex, 16)]
        assert offsets[0] == 0 and all(x < y and x % 512 == 0 for x, y in zip(offsets, offsets[1:]))
        if i % 3 == 1 and name not in normals:
            # Tiny mips have unused, zeroed Tegra block-linear storage.
            normals.add(name)
            data = memoryview(tex)[20 + 4 * levels:]
            for level, (start, end) in enumerate(zip(offsets, offsets[1:])):
                mip = data[start:end]
                count = 0
                for red, green, blue, alpha in zip(mip[::4], mip[1::4], mip[2::4], mip[3::4]):
                    if not (red or green or blue or alpha):
                        continue
                    length = (2*red - 255)**2 + (2*green - 255)**2 + (2*blue - 255)**2
                    assert blue > 127 and alpha == 255 and 253**2 < length < 257**2, (i, level)
                    count += 1
                assert count == (wh >> level)**2
    assignments = bytearray()
    for i in range(57):
        row = read("<15I", mrl, u32(mrl, 24) + 60 * i)
        cmds = (read("<3I", mrl, row[13] + 12 * j) for j in range(row[6] & 4095))
        refs = {key: v - 1 for op, v, key in cmds if op & 15 == 3}
        atlas, remainder = divmod(refs[0xCD06F371], 3)
        assert not remainder and 0 <= atlas < 57
        assignments.append(atlas)
        if i in (32, 56):
            assert 0x22660374 not in refs and refs[0x0ED1B385] == 57
        else:
            assert refs[0x22660374] == 3 * atlas + 1 and refs[0x0ED1B385] == 3 * atlas + 2
    assert sha256(assignments).hexdigest() == ATLAS_DIGEST
    print(f"HD: 55 lit slots, two overlay slots, {57-merged} distinct maps and {merged} aliases plus black.")


def motion(lmt):
    assert lmt[:6] == b"LMT\0C\0" and read("<H", lmt, 6)[0] == 200
    offsets = {i: u32(lmt, 8 + 4 * i) for i in range(200) if u32(lmt, 8 + 4 * i)}
    assert len(offsets) == len(set(offsets.values())) == 77
    assert not (set(offsets) & {143, 144, 145, 146, 147, 177, 178, 179, 180})
    frames, loops = {}, {}
    for clip, p in offsets.items():
        assert 808 <= p <= len(lmt) - 64 and p % 16 == 0
        table, tracks, frames[clip], loop = read("<4I", lmt, p)
        assert tracks and frames[clip] and table == p + 64 and table + 36 * tracks <= len(lmt)
        if loop != 0xFFFFFFFF:
            loops[clip] = loop
        seen = set()
        for t in range(table, table + 36 * tracks, 36):
            kind, use, _, bone = lmt[t:t + 4]
            assert (use, bone) not in seen and (bone < 51 or (bone == 255 and use == 4))
            seen.add((use, bone))
            size, start = read("<2I", lmt, t + 8)
            if kind in (4, 6):
                assert start > 0 and size == 8 * frames[clip] and start + size <= len(lmt)
            else:
                assert kind in (1, 2) and size == start == 0
    assert loops == {102: 58}
    for clip, n in {11: 65, 68: 489, 90: 465, 91: 473, 100: 335, 102: 219, 103: 107, 120: 79,
                    131: 173, 133: 173, 135: 429, 137: 359, 140: 353, 141: 89, 142: 527}.items():
        assert frames[clip] == n, (clip, n, frames[clip])
    print(f"MOT: {len(frames)} clips including District II timings and KO loop {loops[102]}.")
    return frames


def sound(bindings, frames):
    assert "SOUND_BASE:" in bindings and "SOUND_PLUS:" in bindings
    sections = bindings.split("pub fn motion_sounds(", 1)[1].split("_ =>", 1)[0]
    events = re.findall(r"(\d+) => &(\[.*?\]),", sections)
    used = Counter()
    for clip, row in events:
        values = ast.literal_eval(row.replace("true", "True").replace("false", "False"))
        for frame, plus, _, joint in values:
            assert 0 <= frame < frames[int(clip)] and 0 <= joint < 51
            used[plus] += 1
    assert used == {False: 984, True: 6}, used
    print("Sound bindings: 984 base and six plus requests within their clips.")



def compare_mot(raw, frames):
    """Read the two sets of 100-slot directories directly from a decoded MOT."""
    def children(start, header):
        _, count, total = read("<3I", raw, start)
        p = start + header
        end = start + total
        assert p <= end <= len(raw)
        for _ in range(count):
            kind, n, size = read("<III", raw, p)
            assert size >= 12 and p + size <= end
            yield p, kind, n, size
            p += size

    encodings = {
        0x11: (4, 2, "<h"), 0x12: (8, 2, "<h"), 0x13: (12, 6, "<h"),
        0x21: (8, 4, "<f"), 0x22: (16, 4, "<f"), 0x23: (20, 8, "<f"),
    }
    seen = {}
    assert u32(raw, 4) & ~3 == 40
    for bank in range(5):
        n, p = read("<2I", raw, bank * 8)
        assert n == (100 if bank < 4 else 0)
        for i in range(n):
            start = u32(raw, (p & ~3) + 4 * i)
            if start == 0xFFFFFFFF:
                continue
            channel, clip = divmod(bank * 100 + i, 200)
            assert u32(raw, start + 4) == (21, 30)[channel]
            if clip == 102:
                assert read("<If", raw, start + 12) == (1, 58.)
            end = -1
            for track, *_ in children(start, 20):
                for curve, kind, records, size in children(track, 12):
                    stride, extra, fmt = encodings[(kind >> 16) & 255]
                    keys = records & 0xFFFF
                    assert kind >> 31 and keys > 0 and 12 + keys * stride <= size
                    time = read(fmt, raw, curve + 12 + stride * (keys - 1) + extra)[0]
                    assert 0 <= time <= 65535
                    end = max(end, time)
            assert end >= 0 and end == int(end)
            assert clip in frames and frames[clip] == int(end) + 1 + (2 if clip == 102 else 0)
            seen[clip] = seen.get(clip, 0) | (1 << channel)
    assert seen == dict.fromkeys(frames, 3)
    print("Original MOT: 154 channel durations match all 77 LMT clips.")


def compare_atlas(original, files):
    """A name may change only when its complete TEX, including every mip, stays identical."""
    previous = {(name, kind): load for name, kind, _, _, load in members(original)}
    key = (STEM + r"\mod\em115_00", 0x2749C8A8)
    old, new = previous[key](), files[key]()
    assert old[:28] == new[:28] and old[28 + 58 * 76:] == new[28 + 58 * 76:]
    omitted = set()
    saved = 0
    for i in range(58):
        ptr = 28 + 76 * i
        assert old[ptr:ptr + 12] == new[ptr:ptr + 12]
        before, after = [table[ptr + 12:ptr + 76].split(b"\0")[0].decode("ascii") for table in (old, new)]
        if before != after:
            prior = (before, 0x241F5DEB)
            mapped = (after, 0x241F5DEB)
            data = previous[prior]()
            assert data == previous[mapped]() == files[mapped]()
            saved += len(data)
            omitted.add(prior)
    # Generator sharing is independently checked by appearance_efl.py.
    assert {key for key in files if key[1] != 0x6D5AE854} == {
        key for key in previous if key[1] != 0x6D5AE854
    } - omitted
    print(f"Atlas: {len(omitted)} complete aliases, {saved} decoded bytes saved.")


def main():
    if not __debug__:
        raise SystemExit("Assertions must be enabled")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--arc", type=Path, required=True)
    parser.add_argument("--bindings", type=Path, default=PLUGIN / "target/assets/bindings.rs")
    parser.add_argument("--vita", type=Path, default=ROOT / "research/mhfz/eboot.bin.elf")
    parser.add_argument("--mot", type=Path, help="decoded PC em145 member 2")
    parser.add_argument("--before", type=Path, help="raw, uncompacted em115 ARC from the same build")
    args = parser.parse_args()
    raw = args.arc.read_bytes()
    index = list(members(raw))
    files = {(name, kind): load for name, kind, _, _, load in index}
    assert len(files) == len(index)
    binding = args.bindings.read_text("utf-8")
    assert "MonsterKind::large(115, 0)" in binding
    model = files[STEM + r"\mod\em115_00", 0x58A15856]()
    compare_groups(geometry(model), binding, read_tables(args.vita.read_bytes()))
    bind_pose(model)
    materials(files[STEM + r"\mod\em115_00", 0x2749C8A8](), files)
    frames = motion(files[STEM + r"\mot\fz_pose", 0x76820D81]())
    sound(binding, frames)
    if args.mot:
        compare_mot(args.mot.read_bytes(), frames)
    if args.before:
        compare_atlas(args.before.read_bytes(), files)
    print("Checked", sha256(raw).hexdigest(), "bindings", sha256(args.bindings.read_bytes()).hexdigest())


if __name__ == "__main__":
    main()
