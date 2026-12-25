"""Joint-aware weapon conversion. Requires NumPy and local game assets only."""
from __future__ import annotations
import json
import math
import struct
import sys
import zlib
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parents[3] / "tools"))
from frontier_quest import members

MOD, TEX = 0x58A15856, 0x241F5DEB
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from gear.articulation import drill, merge_crystals, wings
from gear.catalogue import SKINS, HANDS, MODEL
from gear.finish import drop_collapsed, facet, polish


def matrix(m):
    return np.array(m, dtype=float).reshape(4, 4).T


def joint(i, parent=None, pos=(0, 0, 0)):
    local = np.eye(4)
    local[:3, 3] = pos
    return dict(id=i, parent=parent, local=local.T.ravel().tolist())


def skeleton(d):
    count = struct.unpack_from("<H", d, 6)[0]
    table = struct.unpack_from("<I", d, 36)[0]
    bones = []
    for i in range(count):
        tag, parent = d[table+24*i:table+24*i+2]
        local = struct.unpack_from("<16f", d, table + 24*count + 64*i)
        bones.append(dict(id=tag, parent=None if parent == 255 else parent, local=local))
    return bones


def load_template(nx, kind):
    number = {0: 3, 7: 26}.get(kind, 1)
    arc = nx / f"arc/weapon/w{kind:02}/{number:03}.arc"
    rows = [(n.split("\\")[-1], skeleton(get())) for n, k, _, _, get in members(arc.read_bytes()) if k == MOD]
    if not rows:
        raise ValueError(arc)
    return rows


def triangles(indices):
    run = []
    for index in indices:
        if index == 65535:
            run.clear()
            continue
        run.append(index)
        if len(run) >= 3:
            a, b, c = run[-3:]
            if a != b and b != c and a != c:
                yield [a, b, c] if len(run) % 2 else [b, a, c]


def filtered(source, draw, *, material=0, slots=None, mapping=None, scale=1.,
             shift=(0, 0, 0), rotate=None, pivot=(0, 0, 0), group=0):
    """Split by source material rather than arbitrary vertex ranges."""
    obj = source["draws"][draw]
    faces = [t for m, strip in obj["strips"].items() if slots is None or int(m) in slots
             for t in triangles(strip)]
    if not faces:
        raise ValueError((source["name"], draw, slots))
    used = sorted({i for f in faces for i in f})
    old = [obj["v"][i] for i in used]
    index = {old: new for new, old in enumerate(used)}
    out = []
    for p, n, uv, joints, weights in old:
        pos = np.array(p) * scale
        normal = np.array(n)
        if rotate is not None:
            pos = rotate @ (pos - pivot) + pivot
            normal = rotate @ normal
        if mapping is not None:
            joints = [mapping.get(k, 0) for k in joints]
        totals = {}
        for b, value in zip(joints, weights):
            if value:
                totals[b] = totals.get(b, 0.) + value
        order = sorted(totals, key=totals.get, reverse=True)
        values = [totals[k] for k in order]
        out.append([(pos + shift).tolist(), normal.tolist(), uv,
                    (order + [order[0]]*4)[:4], (values + [0.]*4)[:4]])
    return dict(group=group, material=material, v=out,
                triangles=[[index[i] for i in tri] for tri in faces])


def unit(p):
    return p / max(float(np.linalg.norm(p)), 1.e-9)


def crystal(start, tip, radius, bone=0):
    # Build faces only after socket() seats the base on the moving plate.
    return dict(group=0, material=1,
                _socket=(np.array(start, float), np.array(tip, float), float(radius), bone))


def nearest(p, triangles):
    """Closest surface point, including edge Voronoi regions and thin faces."""
    def dot(x, y):
        return np.einsum("ij,ij->i", x, y)
    candidates = []
    for index in range(3):
        a = triangles[:, index]
        edge = triangles[:, (index+1)%3] - a
        t = dot(p-a, edge) / dot(edge, edge).clip(1.e-12)
        candidates.append(a + edge * t.clip(0,1)[:,None])
    a, b, c = triangles.transpose(1,0,2)
    u, v, r = b-a, c-a, p-a
    uu, uv, vv = dot(u,u), dot(u,v), dot(v,v)
    ru, rv = dot(r,u), dot(r,v)
    det = uu*vv-uv*uv
    x = (ru*vv-rv*uv) / det.clip(1.e-12)
    y = (rv*uu-ru*uv) / det.clip(1.e-12)
    inside = (det > 1.e-12) & (x>=0) & (y>=0) & (x+y<=1)
    candidates.append((a + x[:,None]*u + y[:,None]*v)[inside])
    points = np.concatenate(candidates)
    return points[np.argmin(dot(points-p,points-p))]


def socket(part):
    """Inset each fin into the same moving plate in the rest pose.

    The arrow is freestanding. The glaive's end caps and charge blade
    jaws hinge on controller joints that have no parent plate of their own.
    """
    surfaces = []
    joints = []
    for draw in part["draws"]:
        if draw["material"] == 1 or draw["group"]:
            continue
        faces = np.asarray(draw["triangles"], dtype=int)
        surfaces.append(np.asarray([v[0] for v in draw["v"]])[faces])
        joints.append(np.asarray([v[3][0] for v in draw["v"]])[faces])
    if not surfaces:
        return
    surfaces, joints = np.concatenate(surfaces), np.concatenate(joints)
    for i, draw in enumerate(part["draws"]):
        if draw["material"] != 1:
            continue
        start, tip, radius, bone = draw.pop("_socket")
        own = surfaces[(joints==bone).all(axis=1)]
        point = nearest(start, own if len(own) else surfaces)
        outward = unit(tip-point)
        # The cap overlaps by 0.36 radii even after signed vertex packing.
        inset = point-outward*radius*.36
        part["draws"][i] = crystal(inset,tip,radius,bone)

def png_from_tex(d, output):
    """Untile a local RGBA8 NX surface. Preserve the top mip, including alpha."""
    header = struct.unpack_from("<I", d, 8)[0]
    w, h, levels = (header>>6)&8191, header>>19, header&63
    assert d[:4] == b'TEX\0' and d[13] == 7 and (w,h) == (128,128)
    base = 20 + levels*4
    height = min(16, 1 << ((h+7)//8 - 1).bit_length())
    def pixel(i,y):
        x = i*4
        gob = (y//(8*height)*((w*4+63)//64) + x//64)*height + (y//8)%height
        p = base + 512*gob + (x%64//32)*256 + y%8//2*64 + x%32//16*32 + y%2*16 + x%16
        return d[p:p+4]
    def chunk(tag,payload):
        return struct.pack('>I',len(payload)) + tag + payload + struct.pack('>I',zlib.crc32(tag+payload))
    raw = b''.join(b'\0'+b''.join(pixel(x,y) for x in range(w)) for y in range(h))
    output.write_bytes(b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR',struct.pack('>2I5B',w,h,8,6,0,0,0))
                       + chunk(b'IDAT',zlib.compress(raw)) + chunk(b'IEND',b''))


def accel(arc, dest):
    """Read the XR trial rig without copying its battle plugin, effects or other rows."""
    parts = {(name.rsplit("\\",1)[-1],k):get for name,k,_,_,get in members(arc.read_bytes())
             if name.startswith("weapon\\") and k in (MOD,TEX)}
    d = parts["acaxe003", MOD]()
    png_from_tex(parts["acaxe003_BM",TEX](),dest/"acaxe003_0.png")
    _,_,_,draw,vo,io,_ = struct.unpack_from('<7I',d,36)
    low,high = np.array(struct.unpack_from('<3f4x3f',d,80)).reshape(2,3)
    _,count,_,flag,start,stream,layout,first,size=struct.unpack_from('<HH7I',d,draw)
    assert layout == 0x14d40022 and not start and struct.unpack_from('<H',d,8)[0]==1
    v = []
    for j in range(count):
        row = struct.unpack_from('<4h8b4B4e', d, vo+stream+((flag>>16)&255)*j)
        p = np.array(row[:3])/32767*max(high-low)+low
        n = unit(np.array(row[4:7],float))
        weights = [row[3]/32767,row[18],row[19]]
        weights.append(max(0.,1-sum(weights)))
        v.append([p.tolist(),n.tolist(),row[16:18],row[12:16],weights])
    idx = struct.unpack_from(f'<{size}H',d,io+2*first)
    return skeleton(d),dict(group=0,material=0,v=v,triangles=list(triangles(idx)))


def build_weapon(code, stem, nx, root, xr):
    style, kind = divmod(code, 20)
    ident = 16700+code
    src = json.loads((root/f'{stem}.json').read_bytes()) if kind != 18 else {}
    mode = "original" if kind in (0,2,4,8) else "drive" if kind == 18 else "alloy"
    skins = [dict(source=f"{stem}_0.png", mode=mode),
             dict(source="wi784_0.png", mode="prism")]
    # Keep vanilla GU part and joint IDs. FZ's outer root is never a grip.
    if kind < 15:
        rigs = [b for _,b in load_template(nx,kind)]
    elif kind in (16,17):
        rig = [dict(id=i, parent=b["parent"], local=b["local"]) for i,b in enumerate(src["bones"])]
        rigs = [rig, rig] if kind == 17 else [rig]
    else:
        rig, drive = accel(xr,root)
        rigs = [rig]
    assert len(rigs) == 1+(kind in HANDS)
    parts=[dict(name=MODEL+str(ident)+("_off" if i else ""),bones=b,draws=[]) for i,b in enumerate(rigs)]
    def add(*draws, hand=0):
        parts[hand]["draws"].extend(draws)
    def draw(i=0, scale=1., slots=None, mapping=None, **kw):
        return filtered(src,i,scale=scale,slots=slots,mapping={} if mapping is None else mapping,**kw)
    def fins(left,right,base,r,hand=0,bone=0):
        for sign in (-1,1):
            add(crystal(np.array(left)*[sign,1,1],np.array(right)*[sign,1,1],r,bone),hand=hand)
            add(crystal(np.array(left)*[sign,1,1],np.array(base)*[sign,1,1],r*.64,bone),hand=hand)
    if kind == 0:
        add(draw(scale=.605),draw(1,.605))
        # Short ridge stones sit below the cutting edge.
        fins((8,0,67),(23,1,100),(21,1,86),4.4)
    elif kind == 1:
        add(draw(scale=.56))
        fins((6,0,12),(17,1,32),(18,1,18),3.7)
        add(draw(2,.83),hand=1)
        fins((10,9,0),(23,16,13),(17,10,19),5,hand=1)
    elif kind == 2:
        add(draw(scale=.72),draw(1,.72))
        fins((15,12,119),(38,26,160),(41,27,138),6)
    elif kind == 3:
        add(draw(scale=.61))
        add(draw(2,.79),hand=1)
        fins((16,11,8),(36,17,44),(29,12,51),8,hand=1)
    elif kind == 4:
        # Frontier stores its barrel folded back. Rotate only the rigid
        # front assembly about its source hinge. GU controls the new pivot.
        for i in (0,1):
            d=draw(i,mapping={2:1})
            for v in d["v"]:
                if v[3][0]==1:
                    v[0][1],v[0][2] = -73.6-v[0][1], 35.8-v[0][2]
                    v[1][1],v[1][2] = -v[1][1],-v[1][2]
            add(d)
        fins((12,-37,23),(22,-48,54),(24,-42,39),4,bone=1)
    elif kind == 6:
        add(draw(0,1.09,{0}),draw(0,1.09,{1},group=1),draw(0,1.09,{2},group=2))
        fins((7,-25,35),(16,-33,76),(19,-41,61),5)
    elif kind == 7:
        add(draw(0,.94,{0,1,2}))
        fins((6,0,13),(18,0,39),(22,0,24),3.5)
        add(draw(0,.94,{3,4}),hand=1)
        fins((6,0,196),(11,0,225),(12,0,207),3,hand=1)
    elif kind == 8:
        # Same four working joints as Tekifu: omit dummy 0 and tip 5.
        src_bones=src["bones"][1:5]
        parts[0]["bones"]=[dict(id=i,parent=0 if i else None,local=b["local"])
                            for i,b in enumerate(src_bones)]
        assert all(b["parent"] == 1 for b in src_bones[1:])
        # Draws 1 and 2 are two states of the same 28-point luminous strip.
        # Superposing them produces depth fighting (<0.053 GU apart). Keep
        # one surface, select a state and draw its energy in the crystal pass.
        overlay = draw(1, material=2)
        for point in overlay["v"]:
            x,y,z = point[0]
            point[2] = [min(.97,max(.03,.5+x/26)), min(.99,max(.01,z/166))]
        skins.append(dict(source=f"{stem}_0.png",mode="prism"))
        add(draw(0,mapping={1:0,2:1,3:2,4:3}),overlay)
        # The two cheek stones ride the hinge, not the stationary handle.
        for side in (-1,1):
            add(crystal((-27,side*17,34),(-50,side*23,72),4.9,2),
                crystal((31,side*7,63),(49,side*11,91),3.2,3))
        add(crystal((29,0,64),(40,0,100),4.5,3))
    elif kind == 9:
        add(draw(0,.98,{1,2,3},{2:1}),draw(2,.98,{10},{3:2}))
        fins((8,-11,126),(22,-24,197),(24,-13,161),5,bone=1)
        add(draw(0,.98,{0}),hand=1)
        fins((20,15,8),(40,19,44),(31,23,56),7,hand=1)
    elif kind == 10:
        add(draw(0,1.03,{0,3,4},{2:1}))
        # GU g20 rotates the lower limb on joint 1. Do not move the arrow.
        add(crystal((0,-66,-57),(0,-108,-124),7,1),
            crystal((0,18,38),(0,62,95),6))
        # The independent GU arrow is a weapon part, not a projectile hitbox.
        add(crystal((-65,0,0),(48,0,0),1.25),crystal((37,0,0),(60,0,0),5),hand=1)
    elif kind == 11:
        for hand in (0,1):
            add(draw(2*hand,.73),hand=hand)
            add(crystal((3,0,12),(11,1,18),2.4),hand=hand)
    elif kind == 12:
        add(draw(scale=.86))
        fins((28,-11,146),(57,-23,204),(60,-8,169),10)
    elif kind == 13:
        # Twin-ended tower polearm. The lower ferrule extends with GU's
        # retracting staff joint. Keep the grip and the insect mount clear.
        add(draw(scale=.49,shift=(0,0,-39)))
        add(crystal((0,0,-63),(0,0,-173),7,2),crystal((0,0,132),(0,0,202),9,1))
        fins((6,0,113),(27,0,171),(24,0,139),6,bone=1)
    elif kind == 14:
        # The charge blade has separate sword and shield parts. Use the
        # tower blade plus an articulated lance guard and its two ice jaws.
        add(draw(scale=.91))
        fins((7,0,28),(25,0,61),(31,0,35),6)
        shield = json.loads((root/"wi290.json").read_bytes())
        skins.append(dict(source="wi290_0.png",mode="alloy"))
        add(filtered(shield,2,scale=1.04,shift=(0,-13,0),material=2,mapping={}),hand=1)
        for s in (-1,1):
            add(crystal((s*23,-5,4),(s*61,-6,62),12,1 if s>0 else 2),
                crystal((s*31,-5,-12),(s*57,-6,-47),9,1 if s>0 else 2),hand=1)
    elif kind == 16:
        add(draw(mapping={i:i for i in range(11)}))
        for sign,j in ((-1,6),(1,8)):
            add(crystal((sign*67,0,32),(sign*113,0,96),10,j),
                crystal((sign*70,0,25),(sign*118,0,48),8,j),
                crystal((sign*53,0,27),(sign*93,0,9),5,j))
    elif kind == 17:
        for hand in (0,1):
            add(draw(2*hand,mapping={i:i for i in range(18)}),hand=hand)
            add(crystal((34,-26,0),(87,-28,0),7,9*hand+5),
                crystal((-21,-25,0),(-55,-25,0),6,9*hand+8),hand=hand)
    elif kind == 18:
        add(drive)
        fins((9,-51,86),(14,-112,142),(20,-103,99),8)
        # Keep the jet vanes on their original moving joint.
        for side in (-1,1):
            add(crystal((side*9,-10,116),(side*19,-11,175),6,3),
                crystal((side*11,-16,122),(side*25,-20,153),3.8,3))
    else:
        raise ValueError(kind)
    for p in parts:
        socket(p)
        for band in p["draws"]:
            if "_socket" in band:
                facet(band, style)
            elif not band["group"]:
                polish(band)
        if kind == 3 and p is parts[0]:
            drill(p, style)
        elif kind == 11:
            wings(p, style, joint)
        merge_crystals(p)
        drop_collapsed(p["draws"])
    return dict(id=ident,parts=parts,skins=skins,style=style)


def build(nx,root,xr):
    jobs=[]
    for code,name in SKINS.items():
        job=build_weapon(code,name,nx,root,xr)
        path=root/f't{job["id"]}.json'
        path.write_text(json.dumps(job,allow_nan=False,separators=(',',':')),encoding="utf8")
        jobs.append(path.name)
    (root/'index.json').write_text(json.dumps(jobs),encoding="utf8")


if __name__=="__main__":
    build(*map(Path,sys.argv[1:]))
