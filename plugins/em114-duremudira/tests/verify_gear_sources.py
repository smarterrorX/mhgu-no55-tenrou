"""Read back the weapon rigs, both hand paths, animated accents and material bindings."""
import json
import math
import struct
from hashlib import sha256
from pathlib import Path
from zlib import crc32

from tenrou import members, parser
from gear.catalogue import HANDS, KINDS, SKINS

MOD, MRL, TEX = 0x58A15856, 0x2749C8A8, 0x241F5DEB
CHANNELS = {0xCD06F371: "bm", 0x22660374: "nm", 0x0ED1B385: "sm"}
# Physical bone slots. The W13 rear ferrule uses slot 2 (logical tag 1).
MOVING = {3: {2}, 4: {1}, 8: {2, 3}, 9: {1}, 10: {1}, 11: {2, 3},
          13: {1, 2}, 16: {6, 8}, 17: {5, 8}, 18: {3}}
SECOND = {11: {2, 3}, 14: {1, 2}, 17: {14, 17}}


def rig(model):
    rev, count = struct.unpack_from("<HH", model, 4)
    base, = struct.unpack_from("<I", model, 36)
    assert model[:4] == b"MOD\0" and rev == 0xD4 and 0 < count <= 255
    # Exclude the per-joint envelope radii. White and azure accents differ in size.
    links = [tuple(model[p:p+2]) for p in range(base, base + 24*count, 24)]
    assert len(set(tag for tag, _ in links)) == count
    assert all(parent == 255 or parent < i for i, (_, parent) in enumerate(links))
    # The native template stores physical indices in the vertex buffer but
    # LMT enumerates logical tags, e.g. the rod of acaxe003 has tag 7 at slot 6.
    remap = base + count*152
    assert all(tag < 255 and model[remap+tag] == i for i, (tag, _) in enumerate(links))
    local = struct.unpack_from(f"<{count*16}f", model, base + count*24)
    assert all(map(math.isfinite, local))
    return links, local


def references(args, kind):
    if kind in (8, 16, 17):  # Frontier joints, not a stock GU skeleton
        return None
    if kind == 18:
        return [rig(load()) for name, cls, _, _, load in members(args.xr.read_bytes())
                if cls == MOD and name.endswith(r"\acaxe003")]
    number = {0: 3, 7: 26}.get(kind, 1)
    path = args.romfs / f"nativeNX/arc/weapon/w{kind:02}/{number:03}.arc"
    return [rig(load()) for _, cls, _, _, load in members(path.read_bytes()) if cls == MOD]


def gimmick(romfs, kind, weapons):
    """The ornament must follow a joint actually animated by the selected GU bank."""
    number = 1 if kind == 3 else 20
    assert all(row["pwl"]["gmk_mot_no"] == number for row in weapons)
    path = romfs / f"nativeNX/arc/weapon/w{kind:02}/g{number:02}.arc"
    stem = {3: "wg03_L_01", 8: "wg08_20", 10: "wg10_20"}[kind]
    data, = (load() for name, cls, _, _, load in members(path.read_bytes())
             if cls == 0x76820D81 and name.rsplit("\\", 1)[-1] == stem)
    assert data[:6] == b"LMT\0C\0"
    total, = struct.unpack_from("<H", data, 6)
    for key in ((238, 239) if kind == 3 else (2, 3)):
        assert key < total
        slot, = struct.unpack_from("<I", data, 8 + 4*key)
        assert slot
        start, count, frames, loop = struct.unpack_from("<3Ii", data, slot)
        if kind == 3:
            assert (frames, loop) == ((61, 0) if key == 238 else (3, -1))
        animated = set()
        for row in range(start, start + 36*count, 36):
            _, use, _, tag, size = struct.unpack_from("<4B4xI", data, row)
            if use <= 2 and (size or key == 239):
                animated.add(tag)
        assert MOVING[kind] <= animated, (kind, key, animated)


def material(assets, name, model):
    """Resolve the MOD name through the MRL command, not a substring search."""
    data = assets[name, MRL]
    count, maps, _, table, rows = struct.unpack_from("<5I", data, 8)
    names, = struct.unpack_from("<I", model, 44)
    assert data[:8] == b"MRL\0\x22\0\0\0" and maps == count*3
    assert struct.unpack_from("<H", model, 10)[0] == count
    textures = {}
    for i in range(maps):
        cls, path = struct.unpack_from("<I8x64s", data, table + 76*i)
        path = path.partition(b"\0")[0].decode("ascii")
        assert cls == TEX and (path, TEX) in assets
        textures[i+1] = path
    stem = name.removesuffix("_off")
    for i in range(count):
        label = model[names+128*i:names+128*(i+1)].partition(b"\0")[0]
        row = rows + 60*i
        assert struct.unpack_from("<I", data, row+4)[0] == (~crc32(label) & 0xFFFFFFFF)
        flags, start = struct.unpack_from("<I24xI", data, row+24)
        bound = {}
        for cmd, index, slot in struct.iter_unpack("<3I", data[start:start+12*(flags & 4095)]):
            if cmd & 15 == 3 and slot in CHANNELS:
                assert slot not in bound
                bound[slot] = textures[index]
        assert bound == {key: f"{stem}_{i}_{suffix}" for key, suffix in CHANNELS.items()}, (name, bound)


def component(assets, path, moving, source):
    model = assets[path, MOD]
    material(assets, path, model)
    links, local = rig(model)
    if source is not None:
        ids, rest = source
        assert links[:len(ids)] == ids and local[:len(rest)] == rest, path
    draws, materials = struct.unpack_from("<HH", model, 8)
    first, vertices, indices = struct.unpack_from("<3I", model, 48)
    live = set()
    for i in range(draws):
        count, flags, fmt, _, stream, layout, offset, size = struct.unpack_from(
            "<H7I", model, first + 48*i + 2)
        channel = (flags >> 12) & 4095
        assert channel < materials and (fmt >> 16) & 255 == 28 and layout == 0x14D40022
        used = set(struct.unpack_from(f"<{size}H", model, indices + 2*offset)) - {65535}
        assert used and max(used) < count and vertices + stream + count*28 <= indices
        for j in used:
            vertex = vertices + stream + 28*j
            assert max(model[vertex+16:vertex+20]) < len(links)
            assert all(map(math.isfinite, struct.unpack_from("<4e", model, vertex+20)))
            if channel == 1:
                live.add(model[vertex+16])
    assert moving <= live, (path, moving, live)
    return links, local, sha256(model[vertices:]).digest()


def verify(args):
    for kind in KINDS:
        data = json.loads((args.native / f"table/equipment/weapon/w{kind:02}/no55.json").read_bytes())
        ice, old, storm = data["equipments"]
        assert [ice["id"], old["id"], storm["id"]] == [16700+kind, 16720+kind, 16740+kind]
        assert all(old.get(k) == storm.get(k) for k in ("archive", "model", "offhand_model"))
        if kind in (3, 8, 10):
            gimmick(args.romfs, kind, data["equipments"])
        refs = references(args, kind)
        if refs is None:
            refs = [None] * (1 + (kind in HANDS))
        routes = []
        for row in (ice, storm):
            path = args.native / (row["archive"].replace("\\", "/") + ".arc")
            assets = {(p, t): load() for p, t, _, _, load in members(path.read_bytes())}
            parts = [row["model"]] + ([row["offhand_model"]] if kind in HANDS else [])
            assert {p for p, t in assets if t == MOD} == set(parts)
            routes.append([component(assets, part, (SECOND if index else MOVING).get(kind, set()), ref)
                           for index, (part, ref) in enumerate(zip(parts, refs, strict=True))])
        for a, b in zip(*routes, strict=True):
            assert a[:2] == b[:2] and a[2] != b[2], kind
        if kind in (3, 8, 10, 11):
            links = routes[0][0][0]
            assert all(links[i][0] == i for i in MOVING[kind]), kind
        print(f"W{kind:02} {SKINS[kind]}/{SKINS[kind+40]}: {len(refs)} part(s) verified per route")


if __name__ == "__main__":
    cli = parser(__doc__, "romfs", "native")
    cli.add_argument("--xr", required=True, type=Path, help="XR controller's accel_axe.arc")
    verify(cli.parse_args())
