"""Read back No.55's packaged GU resources, optionally comparing the original em167 MOT."""

from collections import Counter, defaultdict
from hashlib import sha256
import math
from pathlib import Path
import re
import sys
from struct import pack, unpack_from
from tenrou import ROOT, TIERS, check_rates, coefficient, difficulty_table, members, packaged_quest, parser, sound_rows, u16, u32


sys.path.insert(0, str(ROOT / "tools/tests"))
from verify_frontier_music import check_music


# Independent No.55 reference. GU order: cut, impact, shot, fire, water, ice, thunder, dragon, stun.
ZONES = {
    "head":     (25, 30, 30, 10, 5, 25, 0, 20, 100),
    "belly":    (10, 15, 10, 10, 5,  5, 0,  5,   0),
    "back":     (15, 10, 15, 10, 5,  5, 0,  5,   0),
    "tail":     (30, 25, 25, 10, 5, 15, 0, 15,   0),
    "forelegs": (15, 20, 10, 10, 5,  5, 0, 10,   0),
    "hindlegs": (15, 15, 10, 10, 5,  5, 0, 10,   0),
    "wings":    (25, 20, 15, 10, 5, 20, 0, 15,   0),
}


def tuning(dtt):
    assert dtt[:4] == b"DTT\0" and u32(dtt, 4) == 20160620 and dtt[8] == 3
    assert u32(dtt, 56) == 30000, "unexpected base HP"
    assert dtt[140:143] == bytes((1, 255, 255)), "cut channel only"
    for i, value in enumerate((1500, 2000, 1200, 1200, 1200, 1200, 2000, 0)):
        assert u16(dtt, 60 + 10 * i) == value
        row = pack("<HBBHH", 1, 1, 255, 2400, 0) if i == 2 else bytes(8)
        assert dtt[62 + 10 * i:70 + 10 * i] == row
    for bank in range(2):
        start = 143 + 80 * bank
        for i, (zone, expected) in enumerate(ZONES.items()):
            p = start + 10 * i
            row = dtt[p:p + 10]
            assert row == bytes((*expected, 0)), (bank, zone, list(row), expected)
        assert dtt[start + 70:start + 80] == bytes(10), ("DTT padding", bank)
    assert unpack_from("<6h", dtt, 351) == (350, 600, 10, 300, 300, 1550)
    assert [i for i in range(18, 53) if dtt[i] == 0] == [18, 19, 20, 39]
    print("DTT: both 7 x 9 hitzone tables and padding match No.55.")
    return u32(dtt, 56)


def difficulty(romfs, native, base):
    nan = difficulty_table(romfs / "nativeNX")

    def hp(row):
        # GU rounds the product to single precision before converting to an integer.
        return int(unpack_from("<f", pack("<f", base * coefficient(nan, row)))[0])

    for tier in TIERS:
        ext = packaged_quest(native, tier.number)
        check_rates(ext, tier, nan, base)
        assert hp(ext[105]) == 30000
        print(f"Quest {tier.number}: NAN {tier.ranks}, {hp(ext[105])} base HP, "
              f"NAN attack x{tier.attack:.2f}, NAN defense x{tier.base_defense:.2f}.")
    samples = {i: hp(i) for i in (24, 47, 80)}
    assert samples == {24: 24600, 47: 45300, 80: 75000}, samples
    print(f"Other GU template HP indices (comparison only): {samples}.")


def combat(data, native, bones):
    body = data[0x1AC7B52D][r"enemy\hit_data\em114_00_bodydata"]
    assert body[:4] == b"BDD\0" and u32(body, 8) == 64
    assert len(body) == 16 + 44 * 65 and body[-44:] == b"\xff" * 4 + bytes(40)
    zones = Counter()
    for p in range(16, len(body) - 44, 44):
        assert u16(body, p) < bones and u16(body, p + 8) < 8, ("BDD", p)
        zones[u16(body, p + 6)] += 1
    assert zones == dict(enumerate([7, 7, 2, 8, 12, 12, 16])), zones
    hde = data[0x70BB64BA][r"enemy\hit_data\em114_00_attackdata"]
    hts = data[0x5653C1B0][r"enemy\hit_data\em114_00_hitsize"]
    attacks, groups = u32(hde, 8), u32(hts, 8)
    assert hde[:4] == b"HDE\0" and hts[:4] == b"HTS\0"
    assert 0 < groups <= 256 and 0 < attacks <= 256 and len(hde) == 16 + 32 * attacks
    for p in range(16, len(hde), 32):
        delay, duration = unpack_from("<Hh", hde, p)
        assert duration > 0 and not (delay | duration) & 1, ("HDE", p)
    # Every damaging contact carries thunder and Dreadqueen's severe poison.
    assert (attacks, groups) == (63, 59)
    powers = [100, 100, 100, 120, 100, 100, 20, 90, 100, 120, 120, 120, 100, 100,
              90, 120, 120, 120, 90, 90, 90, 90, 85, 100, 80, 85, 85, 85, 95, 85,
              85, 85, 95, 90, 80, 100, 85, 85, 300, 300, 95, 300, 95, 95, 95, 85, 85]
    for i, power in enumerate(powers):
        row = 16 + 32 * i
        assert u16(hde, row + 4) == power, ("power", i)
        assert unpack_from("<IQB", hde, row + 12) == (0x40, 1 << 35, 16), ("status", i)
    assert [hde[22+32*i] for i in (18,19,20,21)] == [2,2,2,3]
    for i, delay, kind, radius in [(47,4,46,1000.),(48,6,19,2200.)]:
        at = 16 + 32*i
        assert unpack_from("<HHHB",hde,at)==(delay,10,0,kind)
        assert hde[at+28]==9 and u32(hde,at+12)==1
        assert hde[at+16:at+25] == bytes(9), ("control status", i)
        shape_at = u32(hts,20+8*hde[at+25])
        assert unpack_from("<f",hts,shape_at+12)[0]==radius
    # Runtime alternatives, never additional pulses. Swept beam keeps
    # the same HDE except the HTS group. Zenith shells change only power.
    for i, source in [(49, 38), (49, 39), (49, 41), (50, 47), (51, 48)]:
        expected = bytearray(hde[16 + 32 * source:48 + 32 * source])
        if i == 49:
            expected[25] = 48
        else:
            expected[4] = 10
        assert hde[16 + 32 * i:48 + 32 * i] == expected
    # Executable family 132. The jump and descent share body shapes.
    for i, (group, count, power, live) in enumerate([
        (49, 1, 95, 14), (50, 60, 120, 24), (51, 9, 100, 32),
        (52, 6, 20, 26), (53, 6, 20, 26), (50, 60, 120, 58),
    ], 52):
        row = 16 + 32 * i
        assert unpack_from("<HHH", hde, row) == (0, live, power)
        assert unpack_from("<IQB", hde, row + 12) == (0x40, 1 << 35, 16)
        assert hde[row + 25] == group and u32(hts, 16 + 8 * group) == count
    # Family 132 rage changes direction only. The SDK supplies owner yaw.
    for i in range(53, 58):
        row = bytearray(hde[16 + i * 32:48 + i * 32])
        assert row[8] == 0x10
        row[8] = 0
        assert hde[16 + (i + 5) * 32:48 + (i + 5) * 32] == row
    # HTS 54..58 only replace the live body group during the MOT 100 overlap.
    assert set(hde[16 + 25::32]) == set(range(54)), "unresolved HDE/HTS groups"

    def shapes(group):
        n, start = unpack_from("<II", hts, 16 + 8 * group)
        return [hts[i:i + 48] for i in range(start, start + 48 * n, 48)]

    full = shapes(9)
    assert len(full) == 60
    for i, omitted in enumerate(((35, 36, 37, 38), (7, 16, 17, 18), (12, 16, 17, 18),
                                 (22, 23, 24, 25, 27, 28, 29, 30), (4, 5, 6, 7, 9, 10, 11, 12)), 54):
        subset = shapes(i)
        assert subset == [shape for shape in full if u16(shape, 0) not in omitted]
        assert len(subset) + len(shapes(51)) + 3 <= 64
    end = 16 + 8 * groups
    for i in range(groups):
        count, offset = unpack_from("<II", hts, 16 + 8 * i)
        assert count and offset == end, ("HTS", i)
        end += 48 * count
    assert end == len(hts)
    emc = data[0x3AABBA02][r"enemy\cmd_tbl\em114_00_cmdtbl"]
    assert emc[:4] == b"EMC\0" and 0 < u32(emc, 8) <= (len(emc) - 16) // 16
    assert emc == (native / "enemy/em114_00/main.emc").read_bytes(), "EMC copies differ"
    print(f"BDD: {u32(body, 8)}. HDE: {attacks} attacks. HTS: {groups} groups. "
          f"EMC: {u32(emc, 8)} entries, both copies identical.")


def rgba8(tex, x, y):
    """First block-linear mip, 16 GOBs per block and 16 RGBA pixels per GOB row."""
    header = u32(tex, 8)
    width, levels = (header >> 6) & 8191, header & 63
    gob = (y // 128 * (width // 16) + x // 16) * 16 + y // 8 % 16
    offset = (x % 16 // 8 * 256 + y % 8 // 2 * 64 + x % 8 // 4 * 32
              + y % 2 * 16 + x % 4 * 4)
    return unpack_from("<4B", tex, 20 + 4 * levels + 512 * gob + offset)


HIGH_DETAIL = {0, 9, 12, 13, 15, 16, 21, 24, 27}


def skin_colors(textures, studio, compact):
    def pixel(index, x, y):
        scale = 2 if studio and index < 30 and index % 3 != 2 and (not compact or index in HIGH_DETAIL) else 1
        return rgba8(textures[rf"enemy\em114\em114_00\tex\em114_00_{index:02}"], x*scale, y*scale)

    # Full archives include 18 revised data planes. For the reduced profile
    # cover both cutouts and their normal planes as well.
    refined = False
    if studio:
        digest = sha256()
        for i in range(30 if compact else 27):
            if i % 3 != 2:
                digest.update(textures[rf"enemy\em114\em114_00\tex\em114_00_{i:02}"])
        if compact:
            assert digest.hexdigest() == "bc8d8ac19697a9ccdefc936a2d1286c796f11a179289ba83eddb6859066ae60d"
            refined = True
        else:
            refined = digest.hexdigest() == "164e3390fa91f5b51c63c625f4ee4af7d5cd9648c84102ca76ebe3af8fd3c00b"
            assert refined or digest.hexdigest() == "ef67f41a1c394390ba033ea389b0c133c9c2ef4c6a3cb9940f73479cddd08089"
    projected = {
        (0, 50, 50): (105, 95, 110, 255),
        (0, 25, 5): (135, 136, 167, 255),
        (24, 164, 424): (72, 100, 160, 255),
        (24, 185, 488): (117, 140, 160, 255),
    }

    # Decoded HD material and bounded 2x resampling. Anchors cover scales,
    # highlights, specular masks, claws, crystal cutouts, eyes and glow.
    # No frame from filtered footage participates in this comparison.
    for index, x, y, base, resized in (
        (0, 50, 50, (132, 123, 141, 255), (124, 114, 132, 255)),
        (0, 25, 5, (199, 199, 245, 255), (202, 200, 238, 255)),
        (24, 164, 424, (107, 145, 228, 255), (104, 145, 221, 255)),
        (24, 185, 488, (166, 200, 228, 255), (162, 200, 229, 255)),
        (27, 150, 150, (57, 107, 201, 1), (53, 104, 186, 1)),
        (27, 82, 36, (140, 184, 213, 255), (146, 180, 218, 255)),
        (27, 193, 208, (68, 117, 126, 255), (65, 118, 126, 255)),
        (27, 207, 299, (214, 178, 255, 255), (222, 188, 255, 255)),
        (27, 450, 450, (97, 255, 230, 255), (102, 255, 235, 255)),
        (27, 129, 275, (155, 128, 222, 255), (149, 126, 212, 255)),
    ):
        expected = resized if studio else base
        if studio and index < 27 and index % 3 == 0:
            gain = 768 - max(expected[:3])
            expected = tuple((c * gain + 384) // 768 for c in expected[:3]) + expected[3:]
        if refined:
            expected = projected.get((index, x, y), expected)
        assert pixel(index, x, y) == expected, (index, x, y)
    assert pixel(2, 283, 96) == (255, 255, 255, 255)
    assert pixel(30, 435, 134) == (137, 115, 221, 255)


def hd_surface(model, mrl, textures):
    """Read GU draw streams, skin weights and actual bound shader samplers."""
    groups = {}
    triangles = 0
    restarts = 0
    primitive_order = sha256()
    draw, vertices, indices, end = unpack_from("<4I", model, 48)
    assert len(model) == end and end - indices == 2 * u32(model, 16)
    assert indices - vertices == 28 * u32(model, 12) == u32(model, 24)
    # Original skinned buffers remain shared, only the PartsDisp group
    # changes. HD 10164BF0 swaps the body and its matching glow together.
    sources = [g for g, n in enumerate((7, 6, 4, 4, 2, 1, 4, 3, 2)) for _ in range(n)]
    switches = {6: 9, 24: 9, 17: 12, 28: 12, 16: 11, 25: 11, 18: 13, 29: 13,
                11: 10, 12: 10, 31: 10, 19: 14, 20: 14, 30: 14}
    for i in range(33):
        p = draw + 48 * i
        count, flags, layout = u16(model, p + 2), u32(model, p + 4), u32(model, p + 20)
        group, material = flags & 4095, (flags >> 12) & 4095
        assert layout == 0x14D40022 and material == i and model[p + 10] == 28
        stream = u32(model, p + 16)
        assert group == switches.get(i, sources[i]), ("PartsDisp", i, group)
        assert groups.setdefault(sources[i], (stream, count)) == (stream, count)
        first, size = unpack_from("<II", model, p + 24)
        strip = unpack_from(f"<{size+1}H", model, indices + 2 * first)
        assert strip[-1] == 65535
        used = set(strip) - {65535}
        assert 0 <= min(used) <= max(used) < count < 65535
        assert (min(used), max(used)) == unpack_from("<HH", model, p + 40)
        run = 0
        for j, z in enumerate(strip):
            if z == 65535:
                run = 0
                restarts += 1
                continue
            run += 1
            if run < 3:
                continue
            x, y = strip[j-2:j]
            if x != y and y != z and z != x:
                if run % 2 == 0:
                    x, y = y, x
                primitive_order.update(pack("<4H", i, x, y, z))
                triangles += 1
    vertex_count = u32(model, 12)
    studio = vertex_count in (27666, 27990)
    if vertex_count == 27990:
        expected = [9945, 6485, 4058, 498, 2510, 926, 2658, 93, 817]
        assert (triangles, u32(model, 16), restarts) == (32568, 112610, 26680)
        assert primitive_order.hexdigest() == "3b9d6c98067298cefa841157a25cfe7fa79b3c33255ec8ab671593a1fe12f7d9"
        counts = {127: 13729, 129: 14261}
        orientation = "ca3853530a1b73760beeb1a929af11b105c6d701333e0ac49f557cac5519e7f3"
    elif studio:
        expected = [9795, 6384, 3985, 498, 2510, 926, 2658, 93, 817]
        assert (triangles, u32(model, 16), restarts) == (31920, 110030, 26036)
        assert primitive_order.hexdigest() == "19d339d5bd3d04ef36aad56c929f3260df1cad83208ccf4d8352b4146771ea3e"
        counts = {127: 13588, 129: 14078}
        orientation = "faa4f329a7d5f88afb78fb169d11b6aaaddf33f15c102ba6b461ec1401d50ad4"
    else:
        expected = [6537, 4451, 2792, 317, 1958, 926, 2658, 93, 817]
        assert (triangles, u32(model, 16), restarts) == (17686, 47106, 9806)
        assert primitive_order.hexdigest() == "a3525a471105de5e7b328c9c408dd24df86492752327a4e50ec97f0ef7e93085"
        counts = {127: 10140, 129: 10409}
        orientation = "191cd405977e98fd8f5b36c697f71f01583fba0c5bac4eaff1eefb6ca0ae0c09"
    assert sum(expected) == u32(model, 12)
    assert [groups[i] for i in range(9)] == [(28 * sum(expected[:i]), n) for i, n in enumerate(expected)]
    signs = Counter()
    for p in range(vertices, indices, 28):
        n = unpack_from("<3b", model, p + 8)
        t = unpack_from("<3b", model, p + 12)
        assert all(abs(math.hypot(*axis) - 127) < 1 for axis in (n, t)), p
        assert abs(sum(a*b for a, b in zip(n, t))) < 230, p
        signs[model[p + 15]] += 1
        assert max(model[p + 16:p + 20]) < 51
        u, v, w1, w2 = unpack_from("<4e", model, p + 20)
        w0 = u16(model, p + 6) / 32767
        assert math.isfinite(u) and math.isfinite(v) and w1 >= 0 and w2 >= 0
        assert 0 < w0 + w1 + w2 <= 1.000001, p
    assert signs == counts, "unexpected mirrored vertex count"
    # A single flipped tangent at a UV seam can invert one specular highlight.
    signed = model[vertices+15:indices:28]
    assert sha256(signed).hexdigest() == orientation
    assert u32(mrl, 12) == 37
    compact = studio and (u32(textures[r"enemy\em114\em114_00\tex\em114_00_01"], 8) >> 19) == 512
    for index in range(36):
        tex = textures[rf"enemy\em114\em114_00\tex\em114_00_{index:02}"]
        packed = u32(tex, 8)
        wh, levels = (64, 7) if index in (31, 32, 34, 35) else (512, 10)
        if studio and index < 30 and index % 3 != 2 and (not compact or index in HIGH_DETAIL):
            wh, levels = 1024, 11
        assert (packed >> 19, (packed >> 6) & 8191, packed & 63) == (wh, wh, levels)
        assert tex[13] == 7 and len(tex) == 20 + levels*4 + u32(tex, 16)
        if index % 3 == 1 and index < 30:
            # Block-linear mips below 16x8 have unused, zero-filled GOB padding.
            first = 20 + levels * 4
            offsets = [*unpack_from(f"<{levels}I", tex, 20), u32(tex, 16)]
            for mip, (start, stop) in enumerate(zip(offsets, offsets[1:])):
                pixels = tex[first + start:first + stop]
                count = 0
                for r,g,b,a in zip(pixels[::4], pixels[1::4], pixels[2::4], pixels[3::4]):
                    if not (a or r or g or b):
                        continue
                    norm2 = (2*r-255)**2 + (2*g-255)**2 + (2*b-255)**2
                    assert a == 255 and b > 127 and 253**2 < norm2 < 257**2, (index, mip)
                    count += 1
                assert count == (wh >> mip)**2, (index, mip, count)
    source = [0,1,4,5,7,3,4,1,2,5,3,2,2,6,7,8,6,7,7,8,7,8,9,9,11,10,10,11,11,11,11,10,10]
    for i, slot in enumerate(source):
        row = unpack_from("<15I", mrl, u32(mrl, 24) + 60*i)
        cmds = [unpack_from("<III", mrl, row[13] + 12*j) for j in range(row[6] & 4095)]
        refs = {h: v-1 for op, v, h in cmds if op & 15 == 3}
        assert refs[0xCD06F371] == 3 * slot
        if i < 23:
            assert row[3] == 0x62B2D186 and bool(row[7] & 0x1000000) == (slot in (8, 9))
            assert refs[0x22660374] == 3 * slot + 1 and refs[0x0ED1B385] == 3 * slot + 2
        else:
            assert row[3] == 0xD3B1D18E and 0x22660374 not in refs and refs[0x0ED1B385] == 36
    skin_colors(textures, studio, compact)
    print(f"HD: {triangles} triangles, 23 normal-mapped materials, 10 overlays, valid weights and tangent frames.")


def bind_pose(model, bones):
    """World * inverse bind must recover the same dequantization on every joint."""
    def multiply(a, b):
        return [sum(a[r+4*k] * b[4*c+k] for k in range(4)) for c in range(4) for r in range(4)]
    lo = unpack_from("<3f", model, 80)
    hi = unpack_from("<3f", model, 96)
    side = max(b-a for a,b in zip(lo, hi))
    expected = [side,0,0,0, 0,side,0,0, 0,0,side,0, *lo,1]
    start = u32(model, 36)
    remap = start + bones * (24 + 64 + 64)
    assert model[remap:remap+256] == bytes(range(bones)) + bytes([255])*(256-bones)
    world = []
    worst = 0.
    for i in range(bones):
        p = start + 24*i
        logical, parent, index = model[p:p+3]
        assert logical == index == i and (parent < i if i else parent == 255), (i, parent, index)
        local = unpack_from("<16f", model, start + 24*bones + 64*i)
        inverse = unpack_from("<16f", model, start + 88*bones + 64*i)
        assert all(math.isfinite(x) for x in (*local,*inverse))
        assert unpack_from("<3f", model, p+12) == local[12:15]
        world.append(multiply(world[parent], local) if i else local)
        error = max(abs(a-b) for a,b in zip(multiply(world[-1], inverse), expected))
        assert error < 0.002, (i, error)
        worst = max(worst, error)
    print(f"Rig: {bones} consistent bind transforms, max error {worst:.7f}.")


def geometry(data):
    models, materials, textures = data[0x58A15856], data[0x2749C8A8], data[0x241F5DEB]
    assert models.keys() == materials.keys() and len(textures) == 51
    assert all(t[:4] == b"TEX\0" for t in textures.values())
    model = models[r"enemy\em114\em114_00\mod\em114_00"]
    bones, draws, nmat, vertices = unpack_from("<HHHI", model, 6)
    assert (bones, draws, nmat) == (51, 33, 33) and vertices in (20549, 27666, 27990)
    hd_surface(model, materials[r"enemy\em114\em114_00\mod\em114_00"], textures)
    bind_pose(model, bones)
    for name, mat in materials.items():
        mod = models[name]
        assert mat.startswith(b"MRL\0\x22") and mod.startswith(b"MOD\0\xd4\0")
        assert u16(mod, 10) == u32(mat, 8), name
        for i in range(u32(mat, 12)):
            p = u32(mat, 20) + 76 * i + 12
            ref = mat[p:p + 64].split(b"\0")[0].decode("ascii")
            assert ref in textures, (name, ref)
    print(f"Model: {bones} bones, {vertices} vertices, {len(models)} MOD/MRL pairs, {len(textures)} TEX.")
    return bones


def shadow(data, efl):
    """The additional model is a depth-tested floor plane, never a billboard."""
    name = r"effect\frontier_em114_00\m999"
    mod = data[0x58A15856][name]
    assert u32(mod, 12) == 4 and u32(mod, 24) == 96
    vb = u32(mod, 52)
    assert [unpack_from("<3f", mod, vb + 24*i) for i in range(4)] == [
        (-525, 0, -735), (-525, 0, 735), (525, 0, -735), (525, 0, 735)]
    tex = data[0x241F5DEB][name]
    assert u32(tex, 8) == (128 << 19 | 128 << 6 | 1)
    assert len(tex) == 24 + 128 * 128 * 4
    assert all(tex[i:i+3] == b"\x04\x04\x08" for i in range(24, len(tex), 4))

    def alpha(x, y):
        return rgba8(tex, x, y)[3]

    assert all(alpha(0, i) == alpha(127, i) == alpha(i, 0) == alpha(i, 127) == 0
               for i in range(128))
    ramp = [alpha(x, 64) for x in range(64)]
    assert ramp == sorted(ramp) and ramp[-1] == 255 and len(set(ramp)) > 40
    assert unpack_from("<f", efl, 12) == (60.,)
    assert u32(efl, 48 + (u32(efl, 56) >> 8) + 4) == 30000
    model = 48 + (u32(efl, 52) >> 8)
    assert efl[model + 80:].split(b"\0", 1)[0] == name.encode("ascii")
    assert efl[model + 3] == 1 and u32(efl, model + 256) >> 8 == 0
    assert efl[model + 136:model + 140] == b"FZF\x60"
    color = model + u16(efl, model + 66)
    assert efl[color + 11] == 202


def particles(data):
    pel = data[0x5A525C16][r"effect\frontier_em114_00\particles"]
    effects = data[0x6D5AE854]
    assert pel[:8] == b"PEL\0\x0f\0\0\0"
    cursor, refs = 8, []
    for _ in range(3):
        count = u32(pel, cursor)
        cursor += 4
        for i in range(count):
            n = pel[cursor]
            refs.append(pel[cursor + 1:cursor + 1 + n].decode("ascii"))
            cursor += 1 + n
            cursor += 1 + pel[cursor]
            assert u16(pel, cursor + 48) == i
            cursor += 160
    assert cursor == len(pel) and len(refs) == len(effects) == 950 and set(refs) == effects.keys()
    shadow(data, effects[refs[-1]])
    # The marker in the packed EFL must retire with the SDT20 parent.
    # Check only the eight beam meshes, not arbitrary uses of each mesh.
    def layer(index):
        blob = effects[refs[index]]
        model = 48 + (u32(blob, 52) >> 8)
        mesh = blob[model + 80:].split(b"\0", 1)[0].rsplit(b"\\", 1)[1]
        life = u32(blob, 52 + (u32(blob, 56) >> 8))
        pos = unpack_from("<3f", blob, 48 + u32(blob, 64) + 32)
        return mesh, life, pos

    assert layer(762) == (b"m30", 50, (0., 0., 0.))
    assert [layer(i)[0] for i in range(13, 21)] == [
        b"m32852", b"m8", b"m7", b"m8", b"m6", b"m6", b"m62", b"m62"]
    assert layer(18)[2][2] == 3700.
    # Verify every opacity key of the flash correction. Keep the three
    # unmodified beam siblings as controls, including the alpha-blended m8.
    opacity = {
        # Layer 16 rounds 64 × 0.9033 to 58. Shell, end key and siblings
        # are checked independently to catch changes outside 1400/5.
        13: [64], 14: [64], 15: [128], 16: [58], 17: [56], 18: [0, 28],
        19: [43], 20: [43], 22: [58, 7, 0], 24: [58, 7, 0], 28: [127],
        29: [118] * 5, 31: [72, 9, 0], 207: [39, 5, 0], 209: [107],
        210: [96] * 5, 249: [33, 12, 0], 260: [28, 3, 0], 261: [28, 3, 0],
        262: [28, 3, 0], 263: [110] * 5, 265: [50, 6, 0],
    }
    for i, expected in opacity.items():
        blob = effects[refs[i]]
        model = 48 + (u32(blob, 52) >> 8)
        color = model + u16(blob, model + 66)
        assert blob[color] == len(expected), ("color keys", i)
        for key, alpha in enumerate(expected):
            offset = color + key * 12
            assert blob[offset + 11] == blob[offset + 15] == alpha, ("opacity", i, key)
        if i in (14, 16):
            assert blob[color + 8:color + 11] == bytes([255, 128, 255])
    # Sibling meshes must share their initial random transform. Existing
    # animated mesh windows have their own groups. Check those too.
    groups = defaultdict(list)
    for i, name in enumerate(refs):
        blob = effects[name]
        p = 48 + (u32(blob, 52) >> 8) + 116
        if blob[p:p + 3] == b"FZR" and u16(blob, p + 10) > 1:
            key, index, count = unpack_from("<IHH", blob, p + 4)
            assert (key & 0xFFFF) + index == i, name
            animated = blob[p + 23] & 16
            bias = unpack_from("<i", blob, p + 172)[0]
            expected = 0 if animated else (index - (count - 1) // 2) << 12
            assert bias == expected, (name, bias, expected)
            groups[key & 0xFFFF].append((key, index, count))
    for first, entries in groups.items():
        assert entries == [(entries[0][0], i, len(entries)) for i in range(len(entries))], first
    assert len(groups[13]) == 8
    assert all(len(groups[i]) == 2 for i in (11, 25, 202, 205))
    assert [layer(i)[0] for i in (202, 203)] == [b"m35", b"m36"]
    assert layer(202)[1:] == layer(203)[1:] == (60, (0., -100., 0.))
    for i in (25, 231, 233, 235):
        assert layer(i)[0] == b"m11" and layer(i+1)[0] == b"m12"
        assert layer(i)[1:] == layer(i+1)[1:]
        assert layer(i)[2][1] == -100.  # authored offset for both stone and arc

    links = set()
    for name, efl in effects.items():
        assert efl[:4] == b"EFL\0" and u32(efl, 8) + 48 == len(efl), name
        [ref] = re.findall(rb"effect\\[0-9a-zA-Z_\\]+", efl)
        links.add(ref.decode("ascii"))
    assert len(links) == 100 and links == {n for n in data[0x58A15856] if n.startswith("effect\\")}
    print(f"Particles: {len(refs)} PEL entries, {len(effects)} EFL, {len(links)} referenced FX models.")


def sounds(data):
    refs = set()
    for bank, expected, cues in (("base", 61, 100), ("plus", 16, 100), ("hunter", 1, 1)):
        path = rf"sound\se\em\em114_00\{bank}"
        sbk, srq = data[0x15D782FB][path], data[0x1BCC4966][path]
        assert sbk[:4] == b"SBKR" and u32(sbk, 12) == len(sound_rows(bank, srq)) == cues
        items = {m.decode("ascii") for m in re.findall(rb"sound\\[a-zA-Z0-9_\\]+", sbk)}
        assert len(items) == expected and all(n.startswith(path + "\\") for n in items)
        if bank == "hunter":
            wave = path + r"\w141"
            assert items == {wave} and u16(srq, 52) == 4096 + 35
            assert sbk[-80 + 9] == 54 and u16(sbk, len(sbk) - 64) == 0
            assert unpack_from("<II", data[0x79C47B59][wave], 96) == (37699, 48000)
        refs.update(items)
    assert refs == data[0x79C47B59].keys(), "sound bank and wave entries differ"
    print(f"Sound: base, plus and hunter banks reference {len(refs)} unique waves.")


def motions(lmt, bones):
    assert lmt[:6] == b"LMT\0C\0" and u16(lmt, 6) == 200
    offsets = {i: u32(lmt, 8 + 4 * i) for i in range(200) if u32(lmt, 8 + 4 * i)}
    assert len(offsets) == len(set(offsets.values())) == 51
    frames, tracks = {}, 0
    for clip, p in offsets.items():
        assert 808 <= p <= len(lmt) - 64 and p % 16 == 0, clip
        table, count, frames[clip] = unpack_from("<III", lmt, p)
        assert count and frames[clip] and table == p + 64 and table + 36 * count <= len(lmt), clip
        tracks += count
        channels = set()
        for j in range(count):
            t = table + 36 * j
            kind, use, _, bone = lmt[t:t + 4]
            assert (use, bone) not in channels, (clip, use, bone)
            channels.add((use, bone))
            assert kind in (1, 2, 4, 6) and (bone < bones or (bone == 255 and use == 4)), (clip, j)
            assert all(math.isfinite(f) for f in unpack_from("<4f", lmt, t + 16))
            size, start = unpack_from("<II", lmt, t + 8)
            if kind in (4, 6):
                assert start and size == 8 * frames[clip] and start + size <= len(lmt), (clip, j)
            else:
                assert size == start == 0
            if kind == 4:
                assert 0 < u32(lmt, t + 32) <= len(lmt) - 32
        missing = set(range(1, bones)) - {b for use,b in channels if use == 0}
        assert missing in (set(), {1}, {39}), (clip, missing)
        assert all(use == 0 or (use,b) in {(1,1),(1,2),(2,32),(2,42),(4,255)} for use,b in channels)
    assert tracks == 2756, tracks
    assert (frames[62], frames[102],frames[103]) == (107, 219, 107), "break, stun and recovery clips"
    assert {clip:u32(lmt,p+12) for clip,p in offsets.items() if u32(lmt,p+12)!=0xffffffff} == {102:58}
    # GU consumes two generated transition keys. Source events remain 0..216.
    frames[102]=217
    # Check each physical length before comparing markers on MOT time.
    intervals = {77: 152, 91: 296, 95: 76, 96: 298, 100: 280, 101: 452,
                 104: 68, 105: 68, 108: 326, 109: 30, 110: 140, 120: 78,
                 121: 132, 137: 310, 143: 256, 145: 332, 146: 332}
    for clip, count in intervals.items():
        factor = 8 if clip == 100 else 4
        assert frames[clip] == count * factor + 1, (clip, frames[clip])
        frames[clip] = count + 1
    # Latest marker from actor/combat.rs and frost/events.rs. Stamps count from zero.
    last = {7: 40, 89: 172, 90: 330, 91: 96, 93: 366, 95: 70, 96: 250,
            100: 158, 101: 336, 104: 46, 105: 46, 107: 240, 108: 236, 109: 2,
            110: 0, 132: 312, 134: 312, 136: 390, 137: 196, 138: 200, 140: 120,
            143: 44, 144: 328, 145: 260, 146: 260, 147: 610}
    assert {11, 25, 26, 31, 68, 77, 106, 120, 131, 133} <= frames.keys()
    for clip, sample in last.items():
        assert frames[clip] > sample, (clip, sample)
    print(f"LMT: {len(frames)} populated clips, {tracks} tracks.")
    return frames


def compare_mot(mot, frames):
    """Independently read channel lengths and last key times from the raw PC MOT."""
    def children(p, header=12):
        count, size = unpack_from("<II", mot, p + 4)
        end = p + size
        p += header
        assert p <= end <= len(mot)
        for _ in range(count):
            kind, n, width = unpack_from("<III", mot, p)
            assert width >= 12 and p + width <= end
            yield p, kind, n, width
            p += width

    layouts = {17: (4, 2, "<h"), 18: (8, 2, "<h"), 19: (12, 6, "<h"),
               33: (8, 4, "<f"), 34: (16, 4, "<f"), 35: (20, 8, "<f")}
    source = defaultdict(dict)
    assert u32(mot, 4) & ~3 == 5 * 8
    for group, expected in enumerate((100, 100, 100, 100, 0)):
        count, table = unpack_from("<II", mot, 8 * group)
        assert count == expected
        for slot in range(count):
            pos = u32(mot, (table & ~3) + 4 * slot)
            if pos == 0xFFFFFFFF:
                continue
            channel, clip = divmod(group * 100 + slot, 200)
            end = -1
            for track, *_ in children(pos, 20):
                for curve, kind, keys, width in children(track):
                    stride, at, fmt = layouts[(kind >> 16) & 255]
                    keys &= 0xFFFF
                    assert kind >> 31 and keys and 12 + keys * stride <= width
                    frame = unpack_from(fmt, mot, curve + 12 + (keys - 1) * stride + at)[0]
                    assert 0 <= frame <= 65535
                    end = max(end, frame)
            source[clip][channel] = (u32(mot, pos + 4), end)
    assert len(source) == 59 and all(set(channels) == {0, 1} for channels in source.values())
    valid = {clip: 1 + max(end for _, end in channels.values()) for clip, channels in source.items()
             if (channels[0][0], channels[1][0]) == (21, 30)}
    omitted = sorted(source.keys() - valid.keys())
    assert omitted == [177, 178, 179, 180, 181, 183, 184, 186], omitted
    assert all((source[i][0][0], source[i][1][0]) == (9, 12) for i in omitted)
    assert {62, 102} <= valid.keys(), "full-rig break and stun clips"
    assert frames == valid, "MOT/LMT clip IDs or frame counts differ"
    print(f"MOT: all {len(valid)} full-rig IDs and frame counts match. Outside monster LMT: {omitted}. Hunter reactions are checked in verify_zenith.py.")


def main():
    cli = parser(__doc__, "romfs", "native")
    cli.add_argument("--mot", type=Path, help="Optional raw em167 motion.mot from the PC version")
    args = cli.parse_args()
    data = defaultdict(dict)
    arc = args.native / "arc/enemy/em114_00.arc"
    for name, kind, _, _, load in members(arc.read_bytes()):
        assert name not in data[kind], (name, kind)
        # A valid path alone is insufficient. GU drops a generator if its
        # model loads after the emitter definition in the same ARC.
        if kind == 0x6D5AE854 and name.endswith(r"\e949"):
            assert all(r"effect\frontier_em114_00\m999" in data[t]
                       for t in (0x241F5DEB, 0x2749C8A8, 0x58A15856)), "late shadow dependency"
        data[kind][name] = load()
        assert data[kind][name], (name, kind)
    base = tuning(data[0x48E8AC29][r"enemy\data\em114_00_dttune"])
    difficulty(args.romfs, args.native, base)
    bones = geometry(data)
    combat(data, args.native, bones)
    particles(data)
    sounds(data)
    check_music(
        args.native, (args.native / "sound/bgm/em/bgm_em114_00.stqr").read_bytes(),
        ["sound/bgm/em/wav/bgm_em114_00_p1"], (792000, 6424000),
    )

    frames = motions(data[0x76820D81][r"enemy\em114\em114_00\mot\fz_pose"], bones)
    if args.mot:
        compare_mot(args.mot.read_bytes(), frames)
    else:
        print("No --mot supplied. Skipped PC motion comparison.")
    print(f"Checked {sum(map(len, data.values()))} ARC members offline.")


if __name__ == "__main__":
    main()
