"""Rigid ornaments. The lance reuses GU w03/g01, joint 2, slots 238/239."""
from math import cos, sin, tau

import numpy as np
from gear.finish import facet


def merge_crystals(part):
    """Keep all opaque accents in a single material pass, including moving pieces."""
    draws = part["draws"]
    rows = [d for d in draws if d["material"] == 1 and not d["group"]]
    if len(rows) <= 1:
        return
    first = rows[0]
    for d in rows[1:]:
        start = len(first["v"])
        first["v"].extend(d["v"])
        first["triangles"].extend([[i + start for i in t] for t in d["triangles"]])
    part["draws"] = [d for d in draws if d["material"] != 1 or d["group"] or d is first]


def jewel(part, style, a, b, radius, joint, violet=False):
    d = dict(material=1, group=0, _socket=(np.array(a, float), np.array(b, float), radius, joint))
    facet(d, style)
    if violet:
        # A narrow reserved strip on the shared prism texture.
        for vertex in d["v"]:
            vertex[2] = [.017, vertex[2][1]]
    part["draws"].append(d)


def wings(part, style, joint):
    # Both hands use the same two child tags. Keep the stock root and the
    # existing cosmetic joint intact. Fin origins are outside the grip.
    bones = part["bones"]
    if len(bones) == 1:
        bones.append(joint(1, 0))
    assert [b["id"] for b in bones] == [0, 1]
    for bone, sign in ((2, -1), (3, 1)):
        pivot = (sign * 3., -.4, 9.5)
        bones.append(joint(bone, 0, pivot))
        jewel(part, style, (sign * 3., -.4, 8.7),
              (sign * 9.1, -1.9, 33.5 if style else 36.5), 2.58, bone)
        jewel(part, style, (sign * 3., -.4, 8.), (sign * 4.1, -.5, 13.), 1.75, 0, True)


def drill(part, style):
    """Replace only the distal head, after polishing the original grip and shaft."""
    shaft, = part["draws"]
    old = shaft["v"]
    end = max(v[0][2] for v in old)
    if abs(end - 281.012115) > .01 or [b["id"] for b in part["bones"]] != [0, 1, 2]:
        raise ValueError("Unexpected W03 base or pivot")
    faces = [t for t in shaft["triangles"] if all(old[i][0][2] <= 211. for i in t)]
    remap = {v: i for i, v in enumerate(sorted({k for t in faces for k in t}))}
    shaft["v"] = [old[i] for i in remap]
    shaft["triangles"] = [[remap[i] for i in t] for t in faces]
    points, triangles = [], []

    def panel(q, band, joint):
        # Split the facets along the leading edge. UVs follow the helix
        # so that the edge and the darker return face remain distinguishable.
        normal = np.cross(np.subtract(q[1], q[0]), np.subtract(q[-1], q[0]))
        normal /= max(np.linalg.norm(normal), 1e-8)
        left, right = ((.08, .24), (.22, .41), (.38, .62), (.66, .91), (.08, .18))[band]
        idx = len(points)
        for xyz, u in zip(q, (left, right, right, left)):
            v = np.clip((xyz[2] - 185.) / 104., .04, .95)
            if band == 2:
                v = .5 + .48 * v
            elif band == 4:
                v *= .42
            points.append([list(xyz), normal.tolist(), [u, float(v)], [joint]*4, [1., 0., 0., 0.]])
        triangles.append([idx, idx+1, idx+2])
        if len(q) == 4:
            triangles.append([idx, idx+2, idx+3])

    def tube(rings, bands, joint, tip=None):
        n = len(rings[0])
        for a, b in zip(rings, rings[1:]):
            for j in range(n):
                k = (j+1) % n
                panel((a[j], a[k], b[k], b[j]), bands[j % len(bands)], joint)
        lo, hi = rings[0], rings[-1]
        for i in range(1, n-1):
            panel((lo[0], lo[i+1], lo[i]), 4, joint)
            if tip is None:
                panel((hi[0], hi[i], hi[i+1]), 1, joint)
        if tip is not None:
            for i in range(n):
                panel((hi[i], hi[(i+1) % n], tip), 2, joint)

    def radial(z, r, n):
        return [(r*cos(tau*i/n), r*sin(tau*i/n), z) for i in range(n)]

    tube([radial(z, r, 8) for z, r in
          ((183, 4.2), (190, 6.), (193, 6.), (197, 5.), (202, 9.), (209, 10.),
           (211, 11.), (213, 11.), (215, 8.5))], (0, 1, 4, 1), 0)
    for z in (132., 173.):
        tube([radial(z+h, r, 8) for h, r in ((-1.8, 4.), (-.65, 4.5), (.65, 4.5), (1.8, 4.))],
             (1, 2, 1, 4), 0)
    for i in range(6):
        a = tau*i/6
        def at(r, z):
            return r*cos(a), r*sin(a), z
        jewel(part, style, at(5.2, 188.), at(17.2 if style else 15.8, 213.), 3.8, 0)
        jewel(part, style, at(9., 197.), at(13.4, 211.), 1.35, 0, True)

    tube([radial(z, r, 16) for z, r in
          ((212, 6.45), (216, 9.4), (222, 9.85), (240, 7.5),
           (261, 4.2), (272, 2.7), (end-.7, .43))], (4, 0, 4, 1), 2, (0., 0., end))
    blades, steps, turns = (3, 23, 1.12) if style else (2, 26, 1.40)
    edge = ((-.54, .78, 1.8), (-.37, 1.18, 2.1), (-.17, 1.69, .51),
            (.02, 1.75, -.36), (.19, 1.37, -1.45), (.48, .79, -1.75))
    for blade in range(blades):
        rings = []
        for i in range(steps+1):
            t = i/steps
            theta = tau*(blade/blades + turns*t) + .14
            z, r = 216. + (end-219.7)*t, (1.-t)*8.75 + .81
            ring = [(r*m*cos(theta+a), r*m*sin(theta+a), z+h*(1.-.68*t)) for a, m, h in edge]
            rings.append(ring)
        tube(rings, (4, 1, 2, 3, 0, 4), 2)
    part["draws"].append(dict(group=0, material=1, v=points, triangles=triangles))
