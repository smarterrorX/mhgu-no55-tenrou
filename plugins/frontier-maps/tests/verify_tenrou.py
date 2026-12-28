"""Check the packaged Tower route and replay a combined or standalone map NRO."""

import argparse
import sys
from pathlib import Path
from struct import pack, unpack_from
from zlib import crc32

PLUGIN = Path(__file__).resolve().parents[1]
REPO = PLUGIN.parents[1]
sys.path.insert(0, str(REPO / "tools"))
from frontier_quest import members
sys.path.insert(0, str(REPO / "tools/tests"))
from verify_frontier_music import check_music

MODEL, MRL, TEX, SIS, SBC = 0x58A15856, 0x2749C8A8, 0x241F5DEB, 0x065375D5, 0x51FC779F


def assets(path):
    result = {}
    for name, kind, _, _, unpack in members(path.read_bytes()):
        assert not any(tag in name for tag in ("m16", "m70", "m71", "map_71", "map71", "ase71", "m74", "map_74", "map74", "ase74")), (path, name)
        assert (name, kind) not in result, (path, name, kind)
        result[name, kind] = unpack()
    assert result, path
    return result


def check_surfaces(scene, path, expected):
    """Every normal sampler needs a matching tangent stream and complete TEX."""
    model, mrl = scene[path, MODEL], scene[path, MRL]
    count, textures, _, names, rows = unpack_from("<5I", mrl, 8)
    # A directory rename alone can leave the old stage in material-name
    # hashes. The movable gate model uses the texture stem without "m01".
    stem = path.rsplit("\\", 1)[-1].removesuffix("m01")
    mapped = set()
    maps = set()
    for i in range(count):
        row = unpack_from("<15I", mrl, rows + 60 * i)
        assert row[1] == crc32(f"{stem}_m{i:03}".encode("ascii")) ^ 0xFFFFFFFF, (path, i)
        samplers = {}
        for j in range(row[6] & 0xfff):
            cmd, slot, kind = unpack_from("<3I", mrl, row[13] + j * 12)
            if cmd & 15 == 3:
                assert 1 <= slot <= textures
                off = names + (slot - 1) * 76 + 12
                samplers[kind] = mrl[off:off + 64].split(b"\0", 1)[0].decode("ascii")
        if 0x22660374 not in samplers:
            continue
        assert row[0] == 0x5FB0EBE4 and row[7] == 0x8C800000
        mapped.add(i)
        name = samplers[0x22660374]
        assert name.endswith("_n")
        maps.add(name)
        tex = scene[name, TEX]
        assert tex[:4] == b"TEX\0" and tex[8:16] == scene[samplers[0xCD06F371], TEX][8:16]
        dims, fmt, size = unpack_from("<3I", tex, 8)
        w, h, levels = dims >> 6 & 8191, dims >> 19, dims & 63
        assert w == h and w in (128, 256, 512, 1024) and levels == w.bit_length()
        if "m87a00d" in path:
            # Ground, cracked slabs and the wide pillar texture.
            if name.endswith(("_t010_n", "_t011_n", "_t017_n")):
                assert w == 1024
            elif not name.endswith("_t013_n"):
                assert w == 512
        if "m87a01d" in path and name.endswith(("_t010_n", "_t011_n")):
            assert w == 1024
        assert fmt == 0x10701 and len(tex) == size + 20 + 4 * levels
        offsets = unpack_from(f"<{levels}I", tex, 20)
        assert offsets[0] == 0 and all(a < b for a, b in zip(offsets, offsets[1:] + (size,)))
        top = tex[20 + levels * 4:20 + levels * 4 + offsets[1]]
        assert len(top) == w * h * 4 and min(top[3::4]) == 255
        assert min(top[::4]) < 128 < max(top[::4]) and min(top[2::4]) > 128
        data = tex[20 + levels * 4:]
        for level, (start, end) in enumerate(zip(offsets, offsets[1:] + (size,))):
            pixels = data[start:end]
            # One 512-byte GOB can contain padding on the smallest levels.
            # The Tower normal maps are opaque and padding is all zero.
            assert pixels[3::4].count(255) == (w >> level) * (h >> level)
            for r, g, b, alpha in zip(*(pixels[j::4] for j in range(4))):
                if alpha == 0:
                    assert r == g == b == 0
                    continue
                norm2 = (2*r-255)**2 + (2*g-255)**2 + (2*b-255)**2
                assert alpha == 255 and 253**2 < norm2 < 257**2, (name, level, r, g, b)
    assert len(maps) == expected, (path, maps)
    mesh_count, = unpack_from("<H", model, 8)
    meshes, vb, ib = unpack_from("<3I", model, 48)
    seen = set()
    for i in range(mesh_count):
        _, verts, flags, _, _, stream, kind = unpack_from("<HH5I", model, meshes + 48 * i)
        use_map = (flags >> 12 & 4095) in mapped
        assert kind == (0x926FD032 if use_map else 0x207D603B)
        if not use_map or stream in seen:
            continue
        seen.add(stream)
        assert vb + stream + 32 * verts <= ib
        for j in range(verts):
            p = vb + stream + j * 32
            x, y, z, _, u, v, w, sign = unpack_from("<8b", model, p + 12)
            assert 126**2 <= x*x + y*y + z*z <= 128**2
            assert 126**2 <= u*u + v*v + w*w <= 128**2
            assert abs(x*u + y*v + z*w) < 240 and abs(sign) == 127
            assert model[p+20:p+24] == model[p+24:p+28]
    assert seen


def check_lighting(data, area):
    """Confirm the two Tower rooms no longer load the forest fog channels."""
    assert data[:6] == b"SDL\0\x16\0"
    names, = unpack_from("<I", data, 20)
    count, = unpack_from("<H", data, 6)
    rows = [unpack_from("<8I", data, 24 + 32*i) for i in range(count)]

    def label(i):
        return data[names + rows[i][2]:].split(b"\0", 1)[0]

    def channel(group, name, size):
        row, = [r for i, r in enumerate(rows) if label(i) == name and label(r[1]) == group]
        assert row[0] >> 16 == 1
        return unpack_from(f"<{size}f", data, row[7])

    distance, = channel(b"ColorFog", b"mEnd", 1)
    assert channel(b"StableShadow", b"mShadowDepthBias", 1) == (1.5,)
    assert channel(b"s2-InfiniteLight", b"mBalance", 1) == (0.,)
    direction = channel(b"PL01-InfiniteLight", b"mDir", 3)
    assert abs(sum(x*x for x in direction) - 1.) < 0.001
    assert direction == channel(b"s2-InfiniteLight", b"mDir", 3)
    assert direction == channel(b"StableShadow", b"mLightDir", 3)
    shadow = {
        label(i): data[row[7]] for i, row in enumerate(rows)
        if row[0] >> 16 and label(row[1]) == b"StableShadow"
    }
    assert len(shadow) == 37
    assert shadow[b"Draw"] == shadow[b"mCascadeEnable"] == shadow[b"mTargetLightEnable"] == 1
    assert shadow[b"mCascadeMode"] == 3 and label(shadow[b"mpTargetLight"]) == b"PL01-InfiniteLight"
    assert distance > (5000, 7000)[area]
    r, g, b = channel(b"ColorFog", b"mColor", 3)
    if area == 0:
        assert r > g > b
    else:
        assert b > r > g
        key = channel(b"EM01-InfiniteLight", b"mColor", 3)
        sky = channel(b"EM03-HemiSphereLight", b"mColor", 3)
        ground = channel(b"EM03-HemiSphereLight", b"mRevColor", 3)
        assert key == (0.75,) * 3 and sky == (0.25,) * 3
        assert all(abs(v - 0.2) < 1.e-6 for v in ground)
        assert direction == channel(b"EM01-InfiniteLight", b"mDir", 3)
        for source in (b"PL01-InfiniteLight", b"EM01-InfiniteLight", b"s2-InfiniteLight"):
            assert channel(source, b"ShadowGroup0", 1) == (1.0,)


def check_torches(model):
    # The original lantern glows face the approach, beside the flipbook flames.
    meshes, vb = unpack_from("<2I", model, 48)
    assert unpack_from("<H", model, 8) == (51,)
    # The two st460 materials expose one 614-vertex stream. Reject the red delivery box.
    for i in (18, 19):
        _, size, flags, _, _, stream, layout = unpack_from("<HH5I", model, meshes + i*48)
        assert (size, flags >> 12 & 4095, layout) == (614, i + 22, 0x207D603B)
        blue = 0
        for j in range(size):
            off = vb + stream + j*24
            x, y, z = unpack_from("<3f", model, off)
            assert abs(x-1360) <= 130 and -5 <= y <= 181 and abs(z+590) <= 138
            r, g, b = model[off+20:off+23]
            blue += r < g < b
            assert not (r > g and r > b)
        assert blue >= 130
    _, count, flags, _, _, stream, layout = unpack_from("<HH5I", model, meshes + 26*48)
    assert (count, flags >> 12 & 4095, layout) == (9208, 42, 0x207D603B)
    # The strongest warm vertex colours must be around the two sconces.
    lit = [0, 0]
    for i in range(count):
        p = vb + stream + 24*i
        r, g, b, a = model[p+20:p+24]
        if r > 60 and r > g > b:
            x, y, z = unpack_from("<3f", model, p)
            index = int(z > 250)
            assert (x-2260)**2 + (y-710)**2 + (z-(-445, 940)[index])**2 < 1150**2
            lit[index] += 1
    assert min(lit) >= 16, lit
    for i, z0 in enumerate((-445, 940)):
        pos = meshes + (49+i)*48
        _, count, flags, _, _, stream, layout = unpack_from("<HH5I", model, pos)
        assert count == 4 and flags >> 12 & 4095 == 39 and layout == 0x207D603B
        vertices = [vb + stream + j*24 for j in range(count)]
        xyz = [unpack_from("<fff", model, v) for v in vertices]
        assert all(abs(x-2437) < 0.01 and abs(y-703) < 155 and abs(z-z0) <= 145 for x, y, z in xyz)
        assert all(tuple(model[v+20:v+24]) == (127, 75, 50, 255) for v in vertices)


def check_wall_shadows(model):
    meshes, vb, ib = unpack_from("<3I", model, 48)
    count, = unpack_from("<H", model, 8)
    draws = [unpack_from("<HH7I", model, meshes+i*48) for i in range(count)]
    shadow, = [draw for draw in draws if (draw[2] >> 12 & 4095) == 29]
    _, verts, _, _, _, stream, layout, offset, length = shadow
    assert layout == 0x207D603B and verts == 12938 and length == 31175
    data = model[vb+stream:vb+stream+24*verts]
    assert len(data) == 24*verts and min(data[23::24]) == 0 and max(data[23::24]) == 179
    assert all(data[i+20:i+23] == b"\x03\x02\x05" for i in range(0, len(data), 24))
    indices = set(unpack_from(f"<{length}H", model, ib+offset*2))
    assert indices == set(range(verts)) | {65535}


def check_stage(native):
    folder = native / "arc/stage/m87d"
    common = assets(native / "loc/arc/stage/map_com/m87.arc")
    shared = assets(folder / "m87d.arc")
    assert not any("-rock" in name for name, _ in shared)
    # The four NSO 1154 door meshes leave the static model as a unit.
    leaf = shared[r"stage\m87d\m87a01d\m87a01d-k01m01", MODEL]
    assert unpack_from("<HHI", leaf, 8) == (4, 4, 1669)
    check_surfaces(shared, r"stage\m87d\m87a01d\m87a01d-k01m01", 1)
    scheduler = shared[r"stage\m87d\m87a01d\sdl\m87a01d-k01", 0x4C0DB839]
    assert unpack_from("<3f", scheduler, 1696) == (4542, 0, -493)
    assert unpack_from("<3f", scheduler, 2144) == (4542, -2000, -493)
    door = common[r"table\stage\kowareObjData\m87d", 0x02DD067F]
    assert unpack_from("<IBBBBH", door, 4) == (1, 1, 1, 0, 0, 32767)
    areas = common[r"stage\m87d\m87d", 0x6FF78212]
    assert unpack_from("<iih", areas, 28) == (1200, 0, 15000)
    assert sum(kind == SBC for _, kind in common) == 10
    assert sum(kind == SIS for _, kind in common) == 2
    for area, (verts, mats, textures, floor, wall, camera) in enumerate(
        [(46627, 43, 41, 2, 90, 92), (63254, 30, 30, 10, 166, 122)]
    ):
        tag = f"m87a{area:02}d"
        prefix = rf"stage\m87d\{tag}"
        scene = assets(folder / f"a{area:02}.arc")
        check_surfaces(scene, rf"{prefix}\{tag}", (9, 7)[area])
        model = scene[rf"{prefix}\{tag}", MODEL]
        mrl = scene[rf"{prefix}\{tag}", MRL]
        check_lighting(scene[rf"{prefix}\sdl\{tag}-f", 0x4C0DB839], area)
        if area == 0:
            check_torches(model)
        else:
            check_wall_shadows(model)
        assert model[:4] == b"MOD\0" and mrl[:4] == b"MRL\0"
        assert unpack_from("<HI", model, 10) == (mats, verts)
        assert unpack_from("<II", mrl, 8) == (mats, textures)
        table, = unpack_from("<I", mrl, 20)
        for i in range(textures):
            start = table + 76 * i + 12
            path = mrl[start:start + 64].split(b"\0", 1)[0].decode("ascii")
            assert scene[path, TEX].startswith(b"TEX\0"), path
        for suffix, expected in (
            ("g00", floor), ("w00", wall), ("g00-shell", floor),
            ("w00-shell", wall), ("cam", camera),
        ):
            sbc = common[rf"{prefix}\collision\{tag}-a-{suffix}", SBC]
            assert sbc[:4] == b"SBC\xff" and unpack_from("<I", sbc, 24) == (expected,)
            if area and suffix in ("w00", "w00-shell", "cam"):
                assert unpack_from("<H", sbc, 16) == (2,)
                assert [unpack_from("<I", sbc, 84 + 80 * i + 68)[0] for i in range(2)] == [0, 1]
                # All four door faces must disappear with the intact group.
                assert unpack_from("<II", sbc, 84 + 80 + 52) == (expected - 4, 4)

        sis = common[rf"{prefix}\{tag}-info", SIS]
        assert sis.startswith(b"SIS\0\x06\0\0\0")
        x, y, z = unpack_from("<3f", sis, 8)
        acts, = unpack_from("<I", sis, 24)
        assert acts == 1 - area
        moves, = unpack_from("<I", sis, 28 + acts*28)
        assert moves == 1 - area
        if area == 0:
            assert (x, y, z) == (-2416, 0, -247)
            # One native SupplyBox, no shop. Neither the cart nor the gate intersects it.
            _, bx, by, bz, kind, yaw, radius, height = unpack_from("<I3fHH2f", sis, 28)
            assert (bx, by, bz, kind, yaw, radius, height) == (1300, 0, -526, 1, 0, 280, 300)
            gx, gy, gz = unpack_from("<3f", sis, 64)
            assert (gx-bx)**2 + (gz-bz)**2 > (1333 + radius)**2
            assert (1169-bx)**2 + (250-bz)**2 > (340 + radius)**2
            assert (gx, gy, gz) == (3434, -64, 237)
            assert sis[77] == 1 and unpack_from("<2f", sis, 80) == (1333, 1545)
            radius, = unpack_from("<f", sis, 80)
            for lane in (z, bz, -413.5, -407.1, 237, 1000):
                assert (2398 - gx) ** 2 + (lane - gz) ** 2 < radius ** 2
                assert (1580 - gx) ** 2 + (lane - gz) ** 2 > radius ** 2
            assert unpack_from("<I", sis, 88) == (2,)
            assert unpack_from("<3fBBH", sis, 96) == (-75, 0, 285, 0, 255, 0x4000)
            assert unpack_from("<3fBBH", sis, 116) == (x, y, z, 0, 1, 0x4000)
        else:
            assert (x, y, z) == (-3516, 0, 13)
            assert sis[53] == 0 and unpack_from("<3f", sis, 40) == (x, y, z)
    check_music(
        native, shared[r"sound\bgm\map\m87d\bgm_m87d", 0x167DBBFF],
        ["sound/bgm/map/m87d/wav/m87a00d", "sound/bgm/map/m87d/wav/m87a01d"],
        (1538715, 4607938),
    )
    for lang in ("eng", "fre", "ger", "ita", "spa", "chS", "chT"):
        root = native / lang / "arc/stage"
        maps = [(root / f"map_com/m87_{lang}.arc", "map_87dn")]
        for area in (0, 1):
            maps.append((root / f"mapUI/m87d/a{area:02}_ui_{lang}.arc", f"m87a{area:02}dn"))
        for archive, tag in maps:
            # Localized archives can retain the English GUI namespace.
            tex, = [
                data for (path, kind), data in assets(archive).items()
                if kind == TEX and path.endswith(rf"\GUI\99_texture\map\HD_{tag}_BM_NOMIP")
            ]
            assert tex.startswith(b"TEX\0") and len(tex) == 24 + 256 * 256 * 4
            if tag == "m87a01dn":
                # The stair marker must fit in the widened detail projection.
                assert bytes([254, 218, 120, 255]) in tex[24:]
    print("m87: 25 ARCs, 2 ambient streams, both scenes, 10 collisions and both gates verified")


def replay_cart(game, native):
    # Populate the parsed SIPosition fields from the actual Tower SIS.
    data = assets(native / "loc/arc/stage/map_com/m87.arc")
    sis = data[r"stage\m87d\m87a00d\m87a00d-info", SIS]
    stage, room, entry, pointers = [game.alloc(n) for n in (1200, 240, 48, 8)]
    game.put(0x18977A0, stage)
    game.put(stage + 904, room)
    game.cpu.mem_write(room + 128, sis[8:20] + bytes(4) + sis[20:24])
    game.put(room + 204, 2)
    game.put(room + 216, pointers)
    game.put(pointers, entry)
    game.cpu.mem_write(entry + 16, sis[96:108] + bytes(4) + sis[108:112])
    # GU 6A0BCC uses the first SIPosition on a faint (bit 3); bit 2 uses
    # the default position. Intercept only the handoff to the hunter.
    control = game.alloc(100)
    game.put(0x188CA48, control)
    handoffs = []

    def arrival(_, p, yaw, area):
        handoffs.append((*unpack_from("<3f", game.cpu.mem_read(p, 12)), yaw, area))
        return 0

    game.stub(0x2778CC, arrival)
    for flag in (4, 8):
        game.put(stage + 420, flag)
        game.run(0x6A0BCC)
    assert handoffs == [(-2416, 0, -247, 0x4000, 0), (-75, 0, 285, 0x4000, 0)], handoffs

    # Seed the native uQuestNpcCatCart with the local hunter from above.
    # Stub the root matrix query, local-player test and animation loader;
    # GU's state machine, 0x200 action checks and transform copy are real.
    cat, hunter, vtable, root, matrix = [game.alloc(n) for n in (5008, 9600, 100, 64, 4)]
    game.put(cat + 5004, hunter)
    game.put(hunter, vtable)
    game.put(vtable + 84, matrix)
    game.put(hunter + 4076, handoffs[1][3])
    game.cpu.mem_write(root + 48, sis[96:108])
    game.stub(matrix, lambda *_: root)
    game.stub(0x27BCD0, lambda *_: 1)
    clips = []
    game.stub(0x24A020, lambda actor, clip, *_: clips.append(clip) or 0)
    for action, sub, state in [(1, 0, 0), (0x200, 0, 1), (0x200, 0, 1), (0x200, 1, 2), (0x200, 1, 2)]:
        game.put(hunter + 9478, action)
        game.put(hunter + 9482, sub)
        game.run(0x24A708, cat)
        assert game.cpu.mem_read(cat + 4987, 1)[0] == state
        if state:
            assert game.cpu.mem_read(cat + 64, 12) == sis[96:108]
            assert game.get(cat + 4076) == handoffs[1][3]
    assert clips == [2, 3], clips
    print("ARM32: separate default/faint SIS records, cat cart position, yaw and ride/dismount verified")


def replay(native, elf, sdk, *, standalone=False):
    sys.path.insert(0, str(REPO / "plugins/mhgu-sdk-runtime/tests"))
    from gu_replay import MANAGER, QUEST, SDK_NRO, Game
    from verify_stage import find_service, path_hash

    game = Game(elf.read_bytes())
    game.inline_hooks |= {
        0x3A30F4, 0x3BD2A8, 0x3AD988, 0x15339C, 0x4FE9C0, 0x518C08,
        0x61225C, 0x613170, 0x6135FC, 0x614778,
    }
    maps = native / "plugins" / ("frontier_tenrou.nro" if standalone else "frontier_maps.nro")
    stages = (87,) if standalone else (70, 87)
    entries = [(sdk or SDK_NRO, 0x6000000, ()), (maps, 0x5000000, stages)]
    for nro, base, expected in entries:
        exports = game.load(nro, base)
        game.run(exports["forge_onLoad"], MANAGER)
        game.run(exports["forge_onInit"], MANAGER)
        service = find_service(game, b"mhgu::Stage", b"STG2")
        registered = game.get(service + 4)
        for stage in range(70, 90):
            assert game.run(registered, stage) == int(stage in expected), (nro, stage)

    # Both old slots must be available to independent maps. Use synthetic
    # names and a third area so neither stage can pass by aliasing the other.
    name, registration = game.alloc(32), game.alloc(64)
    for old in (71, 74):
        game.cpu.mem_write(name, f"Map fixture {old}\0".encode())
        game.cpu.mem_write(registration, pack("<BBH9I", old, 3, 0, *([name] * 9)))
        assert game.run(game.get(service), registration) == 0
        assert game.run(registered, old) == game.run(registered, 87) == 1

    # Serve the real daytime areas and distinct 71 sentinels. Check day and
    # fallback from night, as well as the two-area boundary and spawn policy.
    desc = game.alloc(256)
    game.put(QUEST + 164, desc)
    cache, table, lookup = game.alloc(4), game.alloc(64), game.alloc(4)
    game.put(0x2126A64, cache)
    game.put(cache, table)
    game.put(table + 56, lookup)
    resources = {
        (path_hash(rf"stage\m{old}d\m{old}a{area:02}d\m{old}a{area:02}d"), MODEL): old * 10 + area
        for old in (71, 74) for area in range(3)
    }
    game.stub(lookup, lambda _, __, h, kind: resources.get((h, kind), 0))
    for stage in entries[-1][2]:
        for area in (0, 1):
            arc = native / f"arc/stage/m{stage}d/a{area:02}.arc"
            for name, kind, *_ in members(arc.read_bytes()):
                if kind == MODEL:
                    resources[path_hash(name), kind] = stage * 10 + area
    # GU supplies keys for slot 16 with one or two areas, and slot 2
    # with three or more. Exercise the day and night keys at both limits.
    # Switch back to the Tower after 71 to rule out stale carrier state.
    for stage in (*stages, 71, 74, 87):
        count, carrier = (3, 2) if stage in (71, 74) else (2, 16)
        for encoded, bank in ((stage, 51007), (100 + stage, 51007), (100 + stage, 51371)):
            game.cpu.mem_write(desc + 16, bytes([encoded]))
            first = bank + 13 * carrier
            for area in range(count):
                if stage not in (71, 74):
                    game.cpu.mem_write(desc + 17, bytes([area * 2]))
                    assert game.run(0x3AD988, 0, desc) == area
                actual = game.run(0x152960, 0, first + area)
                assert actual == stage * 10 + area, (encoded, carrier, area, actual)
            assert game.run(0x152960, 0, first + count) == 0, (encoded, carrier, count)
    print(f"ARM32: stages {stages}, day/night model lookup, 71/74 isolation and spawn selection verified")
    replay_cart(game, native)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--native", type=Path, help="override the selected build's romfs/nativeNX")
    parser.add_argument("--replay", action="store_true", help="also run ARM32 checks with Unicorn")
    parser.add_argument("--standalone", action="store_true", help="verify the isolated frontier_tenrou.nro")
    parser.add_argument("--elf", type=Path, default=REPO / "research/mhgu/main.elf")
    parser.add_argument("--sdk", type=Path, help="override the locally built mhgu-sdk.nro")
    args = parser.parse_args()
    if not __debug__:
        parser.error("Python assertions are required")
    folder = "frontier-tenrou" if args.standalone else "frontier-maps"
    native = args.native or PLUGIN / "dist" / folder / "romfs/nativeNX"
    check_stage(native)
    if args.replay:
        replay(native, args.elf, args.sdk, standalone=args.standalone)


if __name__ == "__main__":
    main()
