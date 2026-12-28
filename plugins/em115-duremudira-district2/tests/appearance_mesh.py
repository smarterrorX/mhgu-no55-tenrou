"""Check every surviving HD FMOD vertex against the packaged GU model."""
import argparse
import math
from pathlib import Path
from struct import unpack_from as read
import sys

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / "tools"))
from frontier_quest import members


def blocks(raw, parent=0):
    _, n, length = read("<3I", raw, parent)
    cursor = parent + 12
    assert cursor <= parent + length <= len(raw)
    for _ in range(n):
        kind, count, size = read("<3I", raw, cursor)
        assert size >= 12 and cursor + size <= parent + length
        yield kind, (count, cursor + 12, size - 12)
        cursor += size


def index_map(raw, block):
    count, start, n = block
    assert count * 4 <= n
    return read(f"<{count}I", raw, start)


def compare(mod, fmod, skeleton):
    nodes = [pos for _, (count, pos, size) in blocks(skeleton) if size == 256 and count == 1]
    assert len(nodes) == 51
    by_id = {read("<I", skeleton, pos)[0]: i for i, pos in enumerate(nodes)}
    assert len(by_id) == len(nodes)
    assert mod[:6] == b"MOD\0\xd4\0" and read("<3H", mod, 6) == (51, 57, 57)
    materials = {}
    draw, base = read("<II", mod, 48)
    for i in range(57):
        row = draw + 48 * i
        material = (read("<I", mod, row + 4)[0] >> 12) & 4095
        assert material not in materials and mod[row + 10] == 28
        materials[material] = (base + read("<I", mod, row + 16)[0], read("<H", mod, row + 2)[0])

    low, high = [read("<3f", mod, i) for i in (80, 96)]
    step = max(hi - lo for lo, hi in zip(low, high)) / 32767
    assert 0 < step < 0.075
    primary = dict(blocks(fmod))[2][1] - 12
    objects = list(blocks(fmod, primary))
    assert len(objects) == 13
    differences, invalid = [], set()
    for obj, (kind, (_, offset, _)) in enumerate(objects):
        assert kind == 4
        streams = dict(blocks(fmod, offset - 12))
        palette = index_map(fmod, streams[0x50000])
        remap = index_map(fmod, streams[0x100000])
        (output, count), = {materials[i] for i in palette}
        source, pos, _ = streams[0x70000]
        assert source == streams[0x80000][0] == streams[0xA0000][0] == streams[0xC0000][0] <= count
        weights = streams[0xC0000][1]
        for i in range(source):
            p = output + 28 * i
            before = read("<3f", fmod, pos + 12 * i)
            after = [x * step + lo for x, lo in zip(read("<3h", mod, p), low)]
            n, = read("<I", fmod, weights)
            assert 1 <= n <= 4
            pairs = [read("<If", fmod, weights + 4 + 8 * j) for j in range(n)]
            weights += 4 + n * 8
            joints = [by_id[remap[j]] for j, _ in pairs]
            assert list(mod[p + 16:p + 16 + n]) == joints, (obj, i, joints)
            joint_weights = [read("<H", mod, p + 6)[0] / 32767, *read("<2e", mod, p + 24)]
            joint_weights.append(1 - sum(joint_weights))
            expected = [w / 100 for _, w in pairs] + [0.] * (4 - n)
            uv = read("<2f", fmod, streams[0xA0000][1] + 8 * i)
            normal = read("<3f", fmod, streams[0x80000][1] + 12 * i)
            packed = read("<3b", mod, p + 8)
            assert 126 < math.hypot(*packed) < 128
            if all(map(math.isfinite, normal)):
                dot = sum(x * y for x, y in zip(normal, packed))
                cosine = dot / (math.hypot(*normal) * math.hypot(*packed))
                degrees = math.degrees(math.acos(max(-1., min(1., cosine))))
            else:
                invalid.add((obj, i))
                degrees = None
            differences.append((
                math.dist(before, after),
                max(abs(x - y) for x, y in zip(joint_weights, expected)),
                max(abs(x - y) for x, y in zip(uv, read("<2e", mod, p + 20))),
                degrees,
            ))
    assert len(differences) == 30241
    assert invalid == {(j, at + k) for j, at in ((6, 796), (12, 808)) for k in range(6)}
    metrics = ("position", "weight", "UV", "normal_deg")
    limits = (math.sqrt(3) * step / 2 + 0.0005, 0.0005, 0.00025, 0.4)
    for label, limit, values in zip(metrics, limits, zip(*differences)):
        measured = [v for v in values if v is not None]
        assert all(math.isfinite(x) and 0 <= x <= limit for x in measured)
        rms = math.sqrt(sum(x * x for x in measured) / len(measured))
        print(f"{label} n={len(measured)} max={max(measured):.8f} RMS={rms:.8f}")
    print("All 30241 original skin assignments match. 12 repaired normals excluded from angular error.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--arc", type=Path, required=True)
    parser.add_argument("--mesh", type=Path, required=True, help="decoded PC HD FMOD")
    parser.add_argument("--skeleton", type=Path, required=True, help="decoded PC HD FSKL")
    args = parser.parse_args()
    if not __debug__:
        parser.error("keep assertions enabled")
    mod, = [load for name, kind, _, _, load in members(args.arc.read_bytes())
            if (name, kind) == (r"enemy\em115\em115_00\mod\em115_00", 0x58A15856)]
    compare(mod(), args.mesh.read_bytes(), args.skeleton.read_bytes())
