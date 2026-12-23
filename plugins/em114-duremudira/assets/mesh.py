"""Refine the packed GU body on the build host, with NumPy bundled in Blender."""

from collections import defaultdict
from pathlib import Path
from struct import pack_into, unpack_from
import sys

import numpy as np

VERTEX = np.dtype(
    [
        ("p", "<u2", 3),
        ("w0", "<u2"),
        ("n", "i1", 4),
        ("t", "i1", 4),
        ("b", "u1", 4),
        ("uv", "<f2", 2),
        ("w12", "<f2", 2),
    ]
)


def unit(v):
    return v / np.maximum(np.linalg.norm(v, axis=-1, keepdims=True), 1e-12)


def weights(v):
    w = np.column_stack([v["w0"] / 32767.0, v["w12"].astype("f8")])
    return np.column_stack([w, 1 - w.sum(1)])


def triangles(strip):
    tris = []
    run = 0
    for i, z in enumerate(strip):
        if z == 65535:
            run = 0
            continue
        run += 1
        if run < 3:
            continue
        a, b = strip[i - 2 : i]
        if a != b and a != z and b != z:
            tris.append((a, b, z) if run % 2 else (b, a, z))
    return np.asarray(tris, dtype=np.int32)


class Body:
    def __init__(self, path):
        data = self.data = Path(path).read_bytes()
        assert data[:6] == b"MOD\0\xd4\0" and unpack_from("<3H", data, 6) == (51, 33, 33)
        self.draw, self.vb, self.ib, end = unpack_from("<4I", data, 48)
        assert end == len(data)
        self.lo, self.hi = np.frombuffer(data, "<f4", 8, 80).reshape(2, 4)[:, :3].astype("f8")
        self.scale = max(self.hi - self.lo) / 32767
        self.v = np.frombuffer(data, VERTEX, (self.ib - self.vb) // 28, self.vb).copy()
        self.idx = np.frombuffer(data, "<u2", (end - self.ib) // 2, self.ib)
        assert (len(self.v), len(self.idx)) == unpack_from("<2I", data, 12)
        self.xyz = self.v["p"] * self.scale + self.lo
        self.n = unit(self.v["n"][:, :3].astype("f8"))
        self.t = unit(self.v["t"][:, :3].astype("f8"))
        self.starts, self.counts, self.groups, self.strips, self.tris = [], [], [], [], []
        for i in range(33):
            a = self.draw + 48 * i
            count, flags = unpack_from("<HI", data, a + 2)
            stream, layout, first, size = unpack_from("<4I", data, a + 16)
            group, material = flags & 4095, (flags >> 12) & 4095
            assert material == i and data[a + 10] == 28 and layout == 0x14D40022 and stream % 28 == 0
            strip = self.idx[first : first + size + 1]
            used = strip[strip != 65535]
            assert (
                strip[-1] == 65535
                and np.max(used) < count
                and (min(used), max(used)) == unpack_from("<HH", data, a + 40)
            )
            self.starts.append(stream // 28)
            self.counts.append(count)
            self.groups.append(group)
            self.strips.append(strip)
            self.tris.append(triangles(strip) + stream // 28)
        start = unpack_from("<I", data, 36)[0]
        self.parent = list(data[start + 1 : start + 24 * 51 : 24])
        self.bind = []
        for i, parent in enumerate(self.parent):
            local = np.frombuffer(data, "<f4", 16, start + 24 * 51 + 64 * i).reshape(4, 4).T.astype("f8")
            self.bind.append(self.bind[parent] @ local if i else local)
        self.bind = np.array(self.bind)


def dot(a, b):
    return (a * b).sum(axis=-1)


def length(x):
    return np.linalg.norm(x, axis=-1)


def degrees(a, b):
    return np.degrees(np.arccos(np.clip(dot(a, b), -1, 1)))


def snorm(x):
    return np.rint(x * 127).astype("i1")


def seams(m):
    # Detail layer 22 shares skin and position with authored facets of the
    # head, neck and front leg. Keep real corners and all UV splits.
    lookup = defaultdict(set)
    skin = m.v.copy()
    for k in ("n", "t", "uv"):
        skin[k] = 0
    for i in [0, 2, 4, 5]:
        for k in np.unique(m.tris[i]):
            lookup[skin[k].tobytes()].add(int(k))
    corrected = m.v.copy()
    angles = []
    positions = set()
    for k in np.unique(m.tris[22]):
        candidates = sorted(lookup.get(skin[k].tobytes(), ()))
        if not candidates:
            continue
        normals = m.n[candidates]
        delta = degrees(normals, m.n[k])
        j = delta.argmin()
        if not 0.3 < delta[j] < 5:
            continue
        # Never average a hard ridge. Require one unique nearby normal.
        if len(np.unique(normals[delta < 10], axis=0)) != 1:
            continue
        goal = normals[j]
        t = m.t[k]
        corrected["n"][k, :3] = m.v["n"][candidates[j], :3]
        corrected["t"][k, :3] = snorm(unit(t - goal * dot(goal, t)))
        angles.append(float(delta[j]))
        positions.add(tuple(m.v["p"][k]))
    return corrected, {
        "seam_vertices": len(angles),
        "seam_positions": len(positions),
        "seam_max_deg_before": max(angles, default=0),
        "seam_max_deg_after": 0.0,
    }


def shortlist(m, draw):
    # Oriented twin edges, two independent faces. Reject common nonmanifold,
    # material, UV and skin boundaries; never split one side of a seam.
    tri = m.tris[draw]
    edges = np.vstack([np.roll(tri, -i, axis=1) for i in range(3)])
    keys = np.sort(edges[:, :2], axis=1)
    _, ind, cnt = np.unique(keys, axis=0, return_inverse=True, return_counts=True)
    order = np.argsort(ind.ravel(), kind="stable")
    start = np.cumsum(cnt) - cnt
    e0, e1 = order[start[cnt == 2]], order[start[cnt == 2] + 1]
    a, b, c = edges[e0].T
    d = edges[e1, 2]
    p, q, r, s = m.xyz[a], m.xyz[b], m.xyz[c], m.xyz[d]
    v, n, t = m.v, m.n, m.t
    delta = q - p
    size = length(delta)
    f = np.cross(delta, r - p)
    g = np.cross(s - p, delta)
    normal = unit(f)
    other = unit(g)
    height = np.minimum(length(f), length(g)) / np.maximum(size, 1.0e-12)
    ok = (a == edges[e1, 1]) & (b == edges[e1, 0]) & (c != d) & (size > 5) & (height > 2.5)
    # All four corners must follow the same unscaled blend. Identical
    # edge weights alone cannot stop a flexing opposite corner crossing
    # the new midpoint. Bones 32 and 42 carry independent scale tracks.
    ok &= ~np.isin(v["b"][a], [32, 42]).any(1)
    for k in (b, c, d):
        ok &= (
            (v["b"][a] == v["b"][k]).all(1)
            & (v["w0"][a] == v["w0"][k])
            & (v["w12"][a] == v["w12"][k]).all(1)
        )
    ok &= (v["t"][a, 3] == v["t"][b, 3]) & (dot(n[a], n[b]) > 0.70) & (dot(t[a], t[b]) > 0.28)
    ok &= (dot(normal, other) > 0.80) & (dot(normal, n[c]) > 0.56) & (dot(other, n[d]) > 0.56)
    for k in (a, b):
        ok &= (dot(normal, n[k]) > 0.68) & (dot(other, n[k]) > 0.68)
    # Cubic point-normal midpoint. Limit bulge on both sides of the edge.
    bend = (n[b] * dot(n[b], delta)[:, None] - n[a] * dot(n[a], delta)[:, None]) / 8
    cap = np.minimum(0.82, np.minimum(0.065 * height, 0.045 * size))
    bend *= np.minimum(1.0, cap / np.maximum(length(bend), 1.0e-9))[:, None]
    avg = (p + q) * 0.5
    xyz = np.rint((avg + bend - m.lo) / m.scale)
    real = xyz * m.scale + m.lo
    offset = real - avg
    peak = length(offset)
    ok &= (length(bend) > 0.105) & (peak > 0.10) & (peak < 0.88)
    # Guarantee that the original per-draw bounds and all influenced
    # bone envelopes still contain every new point, including break poses.
    pqlo, pqhi = np.minimum(p, q), np.maximum(p, q)
    for x in (r, s):
        ok &= (real >= np.minimum(pqlo, x)).all(1) & (real <= np.maximum(pqhi, x)).all(1)
    # All checks use the encoded/decoded midpoint, not a high-precision proxy.
    worst = np.zeros(len(a))
    for x, reference in ((r, normal), (s, -other)):
        for start, end in ((p, real), (real, q)):
            half = unit(np.cross(end - start, x - start))
            worst = np.maximum(worst, degrees(half, reference))
    ok &= worst < 7.0
    uv = (v["uv"][a].astype("f8") + v["uv"][b].astype("f8")) * 0.5
    px = np.abs(uv.astype("f2").astype("f8") - uv).max(1) * 1024
    ok &= px <= 0.25
    # Normalize interpolated tangent frames. Limit the normal's rotation to
    # 0.04 radians so the hand-painted normal field remains stable.
    nmid = unit(n[a] + n[b])
    deriv = unit(delta + (n[a] * dot(n[a], delta)[:, None] + n[b] * dot(n[b], delta)[:, None]) * 0.25)
    nd = unit(nmid - deriv * np.clip(dot(nmid, deriv), -0.04, 0.04)[:, None])
    tangent = t[a] + t[b]
    td = unit(tangent - nd * dot(nd, tangent)[:, None])
    rows = v[a].copy()
    rows["p"] = xyz.astype("u2")
    rows["n"][:, :3] = snorm(nd)
    rows["t"][:, :3] = snorm(td)
    rows["uv"] = uv
    nerr = degrees(unit(rows["n"][:, :3].astype("f8")), nmid)
    ok &= nerr <= 2.8
    # Ignore edges whose two parent faces could intersect a projected glow.
    # Keep asymmetric overlay footprints intact as a conservative AABB test.
    glow = m.xyz[np.vstack(m.tris[23:])]
    low, high = glow.min(1) - 1, glow.max(1) + 1
    lo = np.minimum(pqlo, np.minimum(r, s))
    hi = np.maximum(pqhi, np.maximum(r, s))
    for i in np.flatnonzero(ok):
        intersects = np.all((high >= lo[i]) & (low <= hi[i]), axis=1)
        if np.any(intersects):
            ok[i] = False
    # Dynamic skin of the child midpoint must stay within original spheres.
    skel = unpack_from("<I", m.data, 36)[0]
    radii = np.array([unpack_from("<f", m.data, skel + 24 * j + 4)[0] for j in range(51)])
    ws = weights(rows)
    for j in range(4):
        bid = rows["b"][:, j]
        ok &= (ws[:, j] < 1e-4) | (length(real - m.bind[bid, :3, 3]) <= radii[bid] + 1e-4)
    rank = peak * (1 + np.minimum(1, size / 35.0))
    for i in np.flatnonzero(ok):
        yield float(rank[i]), draw, int(e0[i] % len(tri)), int(e1[i] % len(tri)), int(a[i]), int(
            b[i]
        ), rows[i], (float(peak[i]), float(worst[i]), float(nerr[i]), float(px[i]))


def compact(tri):
    out = []
    run = 0
    for a, b, c in tri:
        if run and out[-2 + run % 2] == a and out[-1 - run % 2] == b:
            out.append(c)
            run += 1
        else:
            if out:
                out.append(65535)
            out.extend([a, b, c])
            run = 3
    out.append(65535)
    result = np.asarray(out, "<u2")
    assert np.array_equal(triangles(result), tri)
    return result


def split(src, changes, base):
    tri = []
    for k, row in enumerate(src):
        if k not in changes:
            tri.append(tuple(row))
            continue
        a, b, p = changes[k]
        for shift in range(3):
            x, y, z = np.roll(row, -shift)
            if (x == a and y == b) or (x == b and y == a):
                tri.extend([(x, p, z), (p, y, z)])
                break
        else:
            raise ValueError("edge not found")
    return compact(np.array(tri, dtype="i4") - base)


def refine(m, limit):
    rows, stats = seams(m)
    # 0..16 use the three main lit streams. 17..20 are break variants,
    # 21 is the foot ice and 22 a shared cut-out; retain authored variants.
    candidates = []
    for i in range(17):
        candidates.extend(shortlist(m, i))
    stats["eligible"] = len(candidates)
    edits = defaultdict(dict)
    extras = defaultdict(list)
    measures = []
    for _, i, f, g, a, b, mid, metrics in sorted(candidates, key=lambda c: -c[0]):
        if len(measures) >= limit:
            break
        if f in edits[i] or g in edits[i]:
            continue
        start = m.starts[i]
        p = start + m.counts[i] + len(extras[start])
        edits[i][f] = edits[i][g] = (a, b, p)
        extras[start].append(mid)
        measures.append(metrics)
    stats["added_vertices"] = len(measures)
    stats["added_triangles_by_draw"] = {str(i): len(v) for i, v in edits.items() if v}
    for k, vals in zip(("curve_world", "child_face_deg", "new_normal_deg", "uv_px"), zip(*measures)):
        stats[k] = {"max": max(vals), "mean": float(np.mean(vals))}
    header = bytearray(m.data[: m.vb])
    vb, ib = bytearray(), bytearray()
    streams = {}
    for i in range(33):
        start, count = m.starts[i], m.counts[i]
        a = m.draw + 48 * i
        if start not in streams:
            streams[start] = len(vb)
            vb.extend(rows[start : start + count].tobytes())
            vb.extend(np.array(extras[start], dtype=VERTEX).tobytes())
        strip = split(m.tris[i], edits[i], start) if edits[i] else m.strips[i]
        used = strip[strip != 65535]
        count += len(extras[start])
        assert count < 65535 and max(used) < count
        pack_into("<H", header, a + 2, count)
        pack_into("<I", header, a + 16, streams[start])
        pack_into("<2I", header, a + 24, len(ib) // 2, len(strip) - 1)
        pack_into("<2H", header, a + 40, min(used), max(used))
        ib.extend(strip.tobytes())
    pack_into("<2I", header, 12, len(vb) // 28, len(ib) // 2)
    pack_into("<I", header, 24, len(vb))
    pack_into("<2I", header, 56, len(header) + len(vb), len(header) + len(vb) + len(ib))
    return bytes(header + vb + ib), stats


def verify(before, m, stats):
    assert before.groups == m.groups and before.vb == m.vb
    assert before.data[64 : before.draw] == m.data[64 : m.draw]
    assert before.data[before.draw + 48 * 33 : before.vb] == m.data[m.draw + 48 * 33 : m.vb]
    stats["triangles"] = sum(map(len, m.tris))
    assert stats["triangles"] == sum(map(len, before.tris)) + 2 * stats["added_vertices"]
    for i in range(33):
        v = m.v[m.starts[i] : m.starts[i] + before.counts[i]]
        ref = before.v[before.starts[i] : before.starts[i] + before.counts[i]]
        for key in ("p", "w0", "b", "uv", "w12"):
            assert np.array_equal(v[key], ref[key]), (i, key)
        assert np.array_equal(v["t"][:, 3], ref["t"][:, 3])
        if i >= 17:
            assert np.array_equal(before.strips[i], m.strips[i])
    n = m.v["n"][:, :3].astype("f8")
    t = m.v["t"][:, :3].astype("f8")
    assert max(abs(length(n) - 127)) < 1 and max(abs(length(t) - 127)) < 1
    assert max(abs(dot(n, t))) < 230


if __name__ == "__main__":
    if not __debug__:
        raise RuntimeError("Checks must be enabled")
    root = Path(sys.argv[sys.argv.index("--") + 1])
    original = Body(root / "body.mod")
    data, stats = refine(original, limit=324)
    result = root / "body.refined"
    result.write_bytes(data)
    verify(original, Body(result), stats)
    print("No.55 mesh:", stats["triangles"], "triangles,", stats["seam_positions"], "seams")
    sys.path.insert(0, str(Path(__file__).resolve().parent))
    from texture import project

    for path in sorted(root.glob("*.tex")):
        i = int(path.stem)
        data = project(path.read_bytes(), path.with_suffix(".rgba").read_bytes(), i % 3 == 1)
        path.with_suffix(".refined").write_bytes(data)
