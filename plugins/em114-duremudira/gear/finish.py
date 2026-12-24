"""Contour refinement and the three cuts of a Tenrou crystal.

Keep every input vertex. Only split interior edges shared by two triangles
with the same dominant joint. Boundary vertices, grips and animated sockets
remain on the original surface.
"""
from collections import Counter
import math
import numpy as np


def polish(draw):
    verts = draw["v"]
    tris = draw["triangles"]
    edges = Counter(tuple(sorted(e)) for a,b,c in tris for e in ((a,b),(b,c),(c,a)))
    p = np.asarray([v[0] for v in verts])
    n = np.asarray([v[1] for v in verts])
    mids = {}
    for (a,b), uses in edges.items():
        if uses != 2 or a == b or verts[a][3][0] != verts[b][3][0]:
            continue
        delta = p[b] - p[a]
        arc = delta @ delta
        alignment = n[a] @ n[b]
        if arc < 16 or not .45 < alignment < .9999:
            continue
        # Cubic endpoint tangents projected onto the authored normal planes.
        da,db = delta @ n[a], delta @ n[b]
        if max(da**2,db**2) > .40 * arc:
            continue
        shift = (db*n[b] - da*n[a]) / 8
        length = np.linalg.norm(shift)
        if length < .035:
            continue
        xyz = (p[a]+p[b])*.5 + shift * min(1., .35/length)
        normal = n[a]+n[b]
        normal /= np.linalg.norm(normal)
        uv = [(u+v)*.5 for u,v in zip(verts[a][2],verts[b][2])]
        w = {}
        for k in (a,b):
            for bone, amount in zip(verts[k][3],verts[k][4]):
                if amount > 0:
                    w[bone] = w.get(bone,0.) + amount * .5
        if not 0 < len(w) <= 4:
            continue
        ids = sorted(w, key=w.get, reverse=True)
        weights = [w[i] for i in ids]
        mids[a,b] = mids[b,a] = len(verts)
        verts.append([xyz.tolist(), normal.tolist(), uv, (ids+[ids[0]]*4)[:4],
                      (weights+[0.]*4)[:4]])

    faces=[]
    for a,b,c in tris:
        points = [mids.get(e) for e in ((a,b),(b,c),(c,a))]
        splits = 3-points.count(None)
        if splits == 0:
            faces.append([a,b,c])
        elif splits == 3:
            x,y,z = points
            faces.extend([[a,x,z],[x,b,y],[z,y,c],[x,y,z]])
        else:
            # Rotate the marked edges to AB (and BC). This shares a single
            # split at every interior seam, even for adjacent narrow faces.
            while points[0] is None or (points[1] is None) != (splits==1):
                a,b,c = b,c,a
                points = points[1:]+points[:1]
            x,y,_ = points
            if splits==1:
                faces.extend([[a,x,c],[x,b,c]])
            else:
                faces.extend([[a,x,c],[x,y,c],[x,b,y]])
    draw["triangles"]=faces


def facet(draw, style):
    """Frost spear, swept fang, or stepped lightning. All share one socket."""
    start, tip, radius, bone = draw.pop("_socket")
    axis = tip - start
    length = np.linalg.norm(axis)
    if length < .1:
        raise ValueError("empty crystal")
    axis /= length
    side = np.cross(axis, np.eye(3)[np.argmin(abs(axis))])
    side /= np.linalg.norm(side)
    up = np.cross(axis, side)
    # Taper before the point. In the lightning cut the ridge steps back
    # towards the centreline so the distal corner stays inside the blade.
    profiles = [
        ((0.,.77,0.), (.11,1.,0.), (.42,.86,.02), (.77,.39,.04)),
        ((0.,.80,0.), (.14,.96,.10), (.46,.88,.41), (.77,.47,.34)),
        ((0.,.75,0.), (.18,1.,.02), (.49,.70,.33), (.53,.89,-.17), (.81,.40,-.08)),
    ]
    count = (6,7,5)[style]
    points, faces = [],[]
    rings = []
    for h, width, bend in profiles[style]:
        center = start + h*length*axis + side*bend*radius
        ring=[]
        for j in range(count):
            t = math.tau*j/count + (h * .25 if style == 1 else 0.)
            ring.append(center + radius*width*(math.cos(t)*side+math.sin(t)*up))
        rings.append((ring,h))

    def face(a,b,c,uv):
        normal = np.cross(b-a, c-a)
        normal /= max(1.e-8, np.linalg.norm(normal))
        idx=len(points)
        for pos, coord in zip((a,b,c), uv):
            points.append([pos.tolist(),normal.tolist(),coord,[bone]*4,[1.,0.,0.,0.]])
        faces.append([idx,idx+1,idx+2])

    for i in range(count):
        j = (i+1)%count
        u,v = (.09,.72) if i%2 else (.26,.93)
        for (lo,h), (hi,k) in zip(rings,rings[1:]):
            face(lo[i],lo[j],hi[j], ((u,h),(v,h),(v,k)))
            face(lo[i],hi[j],hi[i], ((u,h),(v,k),(u,k)))
        lo, _ = rings[0]
        hi, h = rings[-1]
        face(hi[i], hi[j], tip, ((u,h),(v,h),(.55,.99)))
        face(lo[i], start, lo[j], ((u,.01),(.5,.18),(v,.01)))
    draw.update(v=points,triangles=faces)


def drop_collapsed(draws):
    """Drop only edges that collapse to one skinned point on the GU grid.

    Use the full part bounds just like mhgu_resource::model::row. Keep
    seam vertices, and keep faces whose joints can separate during motion.
    """
    xyz = [np.asarray([v[0] for v in draw["v"]], dtype=np.float32) for draw in draws]
    all_points = np.concatenate(xyz)
    low = all_points.min(axis=0)
    side = (all_points.max(axis=0) - low).max()
    if not side > 0:
        raise ValueError("Empty weapon bounds")
    for draw, points in zip(draws, xyz, strict=True):
        packed = np.floor((points - low) / side * 32767 + .5).astype(np.int32)
        keys = []
        for q, v in zip(packed, draw["v"], strict=True):
            weights = tuple((bone, w) for bone, w in zip(v[3], v[4], strict=True) if w)
            keys.append((tuple(q), weights))
        faces = [t for t in draw["triangles"] if len({keys[i] for i in t}) == 3]
        if not faces:
            raise ValueError("All triangles collapsed after GU quantization")
        draw["triangles"] = faces
