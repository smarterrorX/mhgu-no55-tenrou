"""Cross-check the District II BDD/DTT/HDE/HTS against local em145 and 132 sources."""
from argparse import ArgumentParser
from collections import Counter
from hashlib import sha256
import json
import math
from pathlib import Path
from struct import unpack_from
import sys

PLUGIN = Path(__file__).resolve().parents[1]
ROOT = PLUGIN.parents[1]
sys.path[:0] = [str(ROOT / "tools"), str(PLUGIN.parent / "em114-duremudira/tests")]
from frontier_quest import members

# Independently transcribed from the live PC allocator calls. The legacy
# descriptor has no duration in its records. The callback passes ticks.
SDT = (*range(1, 13), *range(14, 19), *range(24, 29))
BODY = ((10, (4, 5, 6, 11, 13, 16, 17, 24, 30, 33, 37)), (11, (5, 10)),
        (12, (4, 5, 10, 17, 33)), (13, (6, 14)), (14, (6,)), (17, (4, 6)),
        (18, (14,)), (19, (19,)), (20, (19,)))
SHELL = ((1, 300), (2, 10), (3, 10), (4, 36), (5, 30), (6, 30), (7, 8),
         (8, 4), (9, 20), (15, 300), (16, 4), (27, 4), (28, 300),
         (32, 8), (33, 4), (38, 50), (39, 54))
COMMON = sorted([(key, timer) for key, times in BODY for timer in times] + list(SHELL))


def u16(data, pos=0):
    return unpack_from("<H", data, pos)[0]


def u32(data, pos=0):
    return unpack_from("<I", data, pos)[0]


class Vita:
    """Bounds-checked ELF32 virtual addresses. No guest execution for static checks."""

    def __init__(self, path):
        blob = self.blob = path.read_bytes()
        assert blob[:6] == b"\x7fELF\x01\x01" and u16(blob, 42) == 32
        ph = u32(blob, 28)
        self.segments = [unpack_from("<8I", blob, ph + i * 32) for i in range(u16(blob, 44))]

    def get(self, address, length):
        for kind, src, start, _, size, *_ in self.segments:
            if kind == 1 and start <= address and address + length <= start + size:
                pos = src + address - start
                data = self.blob[pos:pos + length]
                assert len(data) == length
                return data
        raise AssertionError(hex(address))

    def ptr(self, address):
        return u32(self.get(address, 4))

    def shapes(self, address):
        out = []
        for i in range(100):
            row = self.get(address + i * 40, 40)
            if u16(row) == 65535:
                return out
            out.append(row)
        raise AssertionError("unterminated source group")


def assets(arc):
    found = {}
    paths = {r"enemy\hit_data\em115_00_" + s: s for s in ("bodydata", "attackdata", "hitsize")}
    paths[r"enemy\data\em115_00_dttune"] = "tune"
    for name, _kind, _, _, load in members(arc.read_bytes()):
        if name in paths:
            assert paths[name] not in found
            found[paths[name]] = load()
    assert set(found) == set(paths.values())
    return found


def check_body(assets, vita, emd):
    data = assets["bodydata"]
    master = vita.ptr(0x8257DDF4 + 145 * 40)
    assert master == 0x8256D640
    source = vita.shapes(master)
    assert len(source) == 64 and data[:4] == b"BDD\0" and u32(data, 8) == 64
    assert len(data) == 16 + 65 * 44 and data[-44:] == b"\xff" * 4 + bytes(40)
    for i, raw in enumerate(source):
        pos = 16 + 44 * i
        expected = raw[:2] + b"\xff\xff" + raw[2:8] + bytes(6) + raw[12:]
        assert data[pos:pos + 44] == expected, ("BDD", i)
    for i, joint in enumerate((37, 19, 18)):
        rec = vita.get(0x82583DB0 + i * 28, 28)
        assert unpack_from("<4BHHI", rec) == (145, 0, i, 2, 65535, i + 1, joint)

    rank = 8
    tune = assets["tune"]
    record = u32(emd, 12) + 192 * 145
    hp = u16(emd, record + 168)
    parts = u32(emd, u32(emd, 4) + 4 * rank) + 34 * 145
    zones = u32(emd, record + 12 + 4 * rank)
    ailment = u32(emd, u32(emd, 16) + 4 * rank) + 80 * 145
    assert hp == 6000 and u32(tune, 56) == 30000
    assert emd[record + 60 + rank] == 1
    assert unpack_from("<9h", emd, parts) == (1500, 2000, 1200, 1200, 1200, 1200, 2000, -1, 2400)
    assert tune[8] == 0 and len(tune) >= 380
    for part in range(8):
        actual = unpack_from("<5h", tune, 60 + 10 * part)
        need = max(0, unpack_from("<h", emd, parts + 2 * part)[0])
        assert actual == (need, 0, 0, 0, 0), (part, actual, need)
    for bank in (140, 220):
        for zone in range(7):
            row = zones + 10 * zone
            assert tune[bank + 10 * zone:bank + 10 * zone + 10] == emd[row + 1:row + 10] + b"\0"
        assert tune[bank + 70:bank + 80] == bytes(10)
    assert tune[36:40] == b"\x01\x01\x01\x00"
    initial, interval, decay, time, growth = unpack_from("<5H", emd, ailment + 24)
    assert (initial, interval, decay, time, growth) == (350, 300, 10, 150, 300)
    assert unpack_from("<6h", tune, 348) == (initial, interval * 2, decay, time * 2, growth,
                                               initial + growth * emd[ailment + 72])
    return dict(body=len(source), base_hp=hp, hp=u32(tune, 56), banks=2, zones=7, break_rows=3)


def unpack_groups(data):
    assert data[:4] == b"HTS\0"
    n = u32(data, 8)
    groups, expected = [], 16 + n * 8
    for i in range(n):
        count, start = unpack_from("<II", data, 16 + i * 8)
        assert start == expected and 1 <= count <= 64
        groups.append([data[p:p+48] for p in range(start, start + count * 48, 48)])
        expected += count * 48
    assert expected == len(data)
    return groups


def geometry(row, sweep=False, endpoints=False):
    bone, kind = unpack_from("<2H", row)
    assert bone <= 50 or bone in (121, 126, 127)
    uid = {121: 65534, 126: 65535, 127: 65535}.get(bone, bone)
    if sweep or ((endpoints or bone == 126) and row[16:28] == row[28:40]):
        kind = 0
    return (uid, kind, unpack_from("<f", row, 12)[0], (0.,) * 6 if sweep else unpack_from("<6f", row, 16))


def gu_shape(row):
    assert u16(row, 2) == 65535
    assert row[6:12] == bytes(6)
    values = unpack_from("<4f", row, 12) + unpack_from("<3f", row, 32)
    assert all(map(math.isfinite, values)) and values[0] > 0.
    return (u16(row), u16(row, 4), values[0], values[1:])


def fits(drop, active):
    bone, kind, r, ends = drop
    for joint, other, radius, coords in active:
        if bone != joint:
            continue
        if kind == 0 and other == 1 and r == radius and ends[:3] == coords[:3]:
            return True
        if kind == 1 and other == 0 and all(math.dist(p, coords[:3]) + r < radius
                                            for p in (ends[:3], ends[3:])):
            return True
    return False


def check_attacks(assets, vita, sdt, *, legacy_e=False):
    # 31 strikes, 12 geometry entries and 36 shell parameter slots. Every
    # shell slot is empty for this source, so only code can supply its scale.
    _, family, count, groups, raw, _, shapes, shells, slots = unpack_from("<4H5I", sdt, 0x284)
    assert (family, count, groups, slots) == (145, 31, 12, 36)
    assert sdt[shells:shells + slots * 32] == bytes(slots * 32)
    rows = [sdt[p:p+40] for p in range(raw, raw + count * 40, 40)]
    assert tuple(i for i, row in enumerate(rows) if u16(row, 4)) == SDT
    local = []
    for i in range(groups):
        index = u32(sdt, shapes + 32 * i)
        end = next(j for j in range(65) if u16(sdt, index + 40 * j) == 65535)
        local.append([sdt[p:p+40] for p in range(index, index + end * 40, 40)])
    assert list(map(len, local)) == [1] * 8 + [21, 1, 43, 4]
    assert unpack_from("<f", local[1][0], 12) == (0.,)
    assert all(u16(rows[i], 16) == 1 for i in (13, 19, 20, 21, 22, 23, 29, 30))
    hde, hts = assets["attackdata"], unpack_groups(assets["hitsize"])
    n = 109 if legacy_e else 110
    assert hde[:4] == b"HDE\0" and u32(hde, 8) == n == (len(hde)-16)//32
    assert len(hde) == 16 + n * 32
    specs = [(145, i, 0, rows[i], None) for i in SDT]
    for row, ticks in COMMON:
        for phase, base in enumerate((0x82720CBC, 0x827214E0)):
            specs.append((132, row, phase, vita.get(base + 40 * row, 40), 2 * (ticks-1)))
    specs.append((145, 1, 0, rows[1], None))
    assert len(specs) == 109
    if not legacy_e:
        base = vita.ptr(0x8277174C)
        shape = vita.ptr(0x82C7B2C8)
        assert base == 0x8276E394 and (0x8277174C - base) // 40 == 331
        assert shape == 0x8276AF14
        src = vita.get(base + 328 * 40, 40)
        assert unpack_from("<4H", src) == (0, 255, 100, 2)
        assert u16(src, 10) == 0x92 and u16(src, 16) == 0
        assert (u32(src, 20), u32(src, 24)) == (0x4000, 50)
        assert vita.ptr(0x82C7B560 + 328 * 4) == 0x82771BD8
        assert unpack_from("<2I", vita.get(0x82772B78, 8)) == (10, 30)
        specs.append((62, 328, 0, src, 2 * (82 - 1)))
    assert len(specs) == n
    report = []
    for i, (family, key, bank, src, duration) in enumerate(specs):
        r = hde[16 + 32 * i:48 + 32 * i]
        delay = u16(src) & ~1
        power = u16(src, 4)
        if duration is None:
            duration = u16(src, 2) & ~1
        assert unpack_from("<HHH", r) == (delay, duration, power), (i, family, key)
        reaction = u16(src, 6)
        assert reaction in (1, 2, 3, 38, 48, 120, 122, 123, 152)
        assert (reaction == 152) == (family == 145 and key in (15, 24))
        assert r[6] == {1: 1, 38: 43, 152: 21}.get(reaction, 2)
        assert (r[6] == 21) == (i in (13, 17))
        flags = u16(src, 10)
        assert r[8] == ((16 if flags & 6 == 4 else 0) | (32 if flags & 128 else 0))
        assert r[9] == int(bool(flags & 0x600)) and r[11] == src[14]
        assert src[15] in (1, 128, 129)
        assert u32(r, 12) == (src[15] & 128) and not u32(r, 12) & 0x4000
        assert r[16:25] == bytes(9), "Never copy Frontier 0x4000/0x100000 into GU's status mask"
        assert r[29] == min(127, src[33])
        group = u16(src, 16)
        if family == 62:
            assert i == 109 and r[25] == 24 and r[8:10] == bytes((32, 0))
            pieces = vita.shapes(vita.ptr(0x82C7B2C8))
            assert len(pieces) == 1 and geometry(pieces[0]) == (65535, 0, 120., (0.,)*6)
        else:
            pieces = local[group] if family == 145 else vita.shapes(vita.ptr(0x82C785B8 + 4 * group))
        projected = [geometry(x, sweep=(i == 108 or family == 132 and key == 9),
                              endpoints=family == 145 and key in (4, 15, 24)) for x in pieces]
        actual = [gu_shape(x) for x in hts[r[25]]]
        extra = Counter(actual) - Counter(projected)
        removed = Counter(projected) - Counter(actual)
        assert not extra and all(fits(k, actual) for k in removed), (i, family, key, actual, pieces)
        if family == 132 and key == 10:
            assert (len(projected), len(actual)) == (65, 60)
        report.append(dict(index=i, family=family, source=key, phase=bank, delay=delay, duration=duration,
                           power=power, shape=r[25], quantity=len(actual), ice=bool(u32(r, 12) & 128)))
    assert sum(r["ice"] for r in report) == (42 if legacy_e else 43)
    used = {r["shape"] for r in report}
    spare = set(range(len(hts))) - used
    assert len(spare) == 4 and spare == set(range(len(hts)-4, len(hts)))
    full = next(v["shape"] for v in report if v["family"] == 132 and v["source"] == 10)
    for sub in spare:
        assert len(hts[sub]) + 9 <= 64 and not (Counter(hts[sub]) - Counter(hts[full]))
    return report


def clocks(elf, assets, report):
    from verify_timing import native_counter
    clock = native_counter(elf.read_bytes())
    for r in report:
        start = 16 + r["index"] * 32
        row = assets["attackdata"][start:start+32]
        delay, end = r["delay"], r["delay"] + r["duration"]
        assert clock(row, 2., False) == list(range(max(2, delay), end+1, 2))
        assert clock(row, 1., False) == list(range(max(1, delay), end+1))
        assert clock(row, 1., True) == list(range(max(2, delay), end+1))
    return len(report) * 3



def mount_attacks(g, a, data):
    from verify_identity import load_attack_shapes
    hde, hts = data["attackdata"], data["hitsize"]
    blob, resource = g.alloc(len(hde)), g.alloc(112)
    g.cpu.mem_write(blob, hde)
    g.put(resource + 100, blob)
    g.put(resource + 104, blob + 16)
    g.put(a + 30164, resource)
    shapes = load_attack_shapes(g, hts)
    g.put(a + 30172, shapes)
    n = u32(hde, 8)
    for row in range(n):
        assert g.run(0x70FFC, a, row) == blob + 16 + row * 32
        assert g.run(0x7105C, a, row) == shapes
    assert not g.run(0x70FFC, a, n)
    return hde, hts, n, shapes


def actor_replay(native, elf, sdk, plugin, data):
    """Run the real NRO through the GU marker and channel allocator.

    Clip cursor, terrain and art requests are fixture inputs. Neither the
    register call nor the HDE/HTS lookup, serial or clock are stubs.
    """
    from district_replay import DistrictGame
    from unicorn import UC_HOOK_CODE, arm_const as arm
    g = DistrictGame(elf.read_bytes())
    a = g.spawn(native, 11010018, sdk, plugin, {0x50B64, 0xADB3C, 0x76154})
    g.motion(a, visible=True)
    for pc in (0x7AF3A0, 0x7AF37C):
        g.replace(pc, g.alloc)
    hde, hts, n, shapes = mount_attacks(g, a, data)
    groups = unpack_groups(hts)
    calls, hits = [], []

    def observe(cpu, pc, *_):
        r = tuple(cpu.reg_read(r) for r in (arm.UC_ARM_REG_R0, arm.UC_ARM_REG_R1,
                                             arm.UC_ARM_REG_R2, arm.UC_ARM_REG_R3))
        if pc == 0x7DC2C:
            calls.append(r)
        elif r[2] == a:
            # 7DC84 copies the 32-byte HDE to its own stack frame.
            # Preserve those bytes at 168BE8, not the transient address.
            hits.append((*r[:3], bytes(cpu.mem_read(r[3], 32))))

    for pc in (0x7DC2C, 0x168BE8):
        g.cpu.hook_add(UC_HOOK_CODE, observe, begin=pc, end=pc)
    count = 0

    def action(slot, clip):
        assert g.tick(a, slot) == (3, slot)
        assert g.clips[-1] == clip, (slot, g.clips[-4:])
        calls.clear()
        hits.clear()

    def cross(slot, frame, events):
        nonlocal count
        def pulse(f):
            assert g.tick(a, slot, enter=False, frame=float(f)) == (3, slot)
        calls.clear()
        pulse(frame - 1)
        assert not calls, (slot, frame, calls)
        hits.clear()
        pulse(frame)
        expected = [(a, ch, row, 0x805 if row in (9, 15) else 5) for ch, row in events]
        assert calls == expected, (slot, frame, calls, expected)
        seen = set()
        for ch, row in events:
            contact = g.get(a + 5160) + 2456 + ch * 184
            record = hde[16 + 32 * row:48 + 32 * row]
            initial = bytes(2) + record[2:] if row in (9, 15) else record
            assert (contact, 1, a, initial) in hits, (row, hits)
            assert g.cpu.mem_read(contact + 5, 1)[0]
            serial = g.half(contact + 52)
            assert serial not in seen
            seen.add(serial)
            assert g.half(contact + 56) == u16(record, 4), (row, serial)
            assert g.get(contact + 132) == shapes
            group = g.get(contact + 136)
            if record[25] == 14 and (slot, frame) in ((159, 102), (164, 200)):
                assert group >= len(groups) - 4 and len(groups[group]) + 9 <= 64
            else:
                assert group == record[25], (row, group)
            assert unpack_from("<ff", g.cpu.mem_read(contact + 92, 8)) == unpack_from("<HH", record)
            count += 1
        pulse(frame)
        assert len(calls) == len(events), (slot, frame, "duplicate marker")
        print(f"GU slot {slot} sample {frame}: {events}, serials {sorted(seen)}", flush=True)

    def common(src, life):
        return len(SDT) + 2 * COMMON.index((src, life))
    action(169, 77)
    cross(169, 46, [(0, common(10, 13))])
    action(155, 91)
    cross(155, 256, [(0, common(17, 4))])
    cross(155, 264, [(0, common(11, 5)), (1, common(12, 5))])
    action(159, 94)
    cross(159, 102, [(0, common(10, 33)), (1, common(12, 33))])
    action(164, 100)
    cross(164, 102, [(0, common(13, 6)), (1, common(14, 6))])
    cross(164, 114, [(0, common(12, 4))])
    cross(164, 182, [(1, common(12, 17))])
    cross(164, 200, [(0, common(10, 11))])
    action(179, 137)
    cross(179, 100, [(0, SDT.index(27))])
    cross(179, 164, [(0, SDT.index(28))])
    action(182, 140)
    cross(182, 88, [(1, SDT.index(10))])
    other = g.get(a + 5160) + 2456 + 184
    serial = g.half(other + 52)
    cross(182, 96, [(0, SDT.index(17))])
    assert g.half(other + 52) == serial != g.half(other - 184 + 52)
    # Crossing a mark between cursor samples must not drop the channel or
    # issue a second serial on a repeated sample. GU still owns elapsed time.
    action(169, 77)
    action(182, 140)
    for frame in (86., 90., 90., 99., 99.):
        assert g.tick(a, 182, enter=False, frame=frame) == (3, 182)
    assert calls == [(a, 1, 9, 0x805), (a, 0, 15, 0x805)], calls
    count += 2
    for ch, row, duration in ((0, 15, 40), (1, 9, 26)):
        ptr = g.get(a + 5160) + 2456 + 184 * ch
        clock = unpack_from("<ff", g.cpu.mem_read(ptr + 92, 8))
        assert clock == (6., duration), (row, clock)
        current = g.half(ptr + 52)
        # Tick the actual live channel across every eligible frame and one
        # past expiry. GU admission is independent of hunter proximity.
        for frame in range(1, 6 + duration + 2):
            g.run(0x16919C, ptr)
            assert bool(g.run(0x169328, ptr)) == (6 <= frame <= 6 + duration), (row, frame)
            assert g.half(ptr + 52) == current
    # A missing HDE resource at a crossing cannot create a ghost hit or
    # reuse a previous ticket. Restore the same handle after the test.
    action(169, 77)
    action(182, 140)
    table = g.get(a + 30164)
    g.put(a + 30164, 0)
    try:
        assert not g.run(0x70FFC, a, 9)
        assert g.tick(a, 182, enter=False, frame=99.) == (3, 182)
        assert not calls and not hits
        assert not any(g.cpu.mem_read(other - ch * 184 + 5, 1)[0] for ch in (0, 1))
    finally:
        g.put(a + 30164, table)
    print(f"Em115: {n} loaded HDE/HTS entries, {count} action-channel activations")
    return count



def native_ice(elf, data):
    """Exercise the raw GU receiver with the actual HDE bytes, not the boss AI.

    This separates the elemental records from the D2-specific frost
    remap, which is conditional on the living actor and final phase.
    """
    from struct import pack
    from unicorn import UC_HOOK_CODE
    from verify_senses import receiver

    receive = receiver(elf.read_bytes(), species=115)
    g, h = receive.game, receive.actor
    armor = g.get(h + 5060)
    transcript = []

    def observe(_cpu, pc, *_):
        transcript.append(pc)
    for address in (0x2F331C, 0x2F38F8):
        g.cpu.hook_add(UC_HOOK_CODE, observe, begin=address, end=address)

    hde = data["attackdata"]
    checks = []
    for row in range(u32(hde, 8)):
        raw = hde[16 + 32 * row:48 + 32 * row]
        ice = u32(raw, 12) == 0x80
        if not ice and row not in (5, 8):
            continue
        freeze = row in (13, 17)
        bank = [(14, None), (15, None), (24, None), (25, None), (-20, None), (14, 60)]
        if freeze:
            bank.extend(((14, 15), (14, 322)))
        for resistance, skill in bank:
            transcript.clear()
            g.cpu.mem_write(armor + 850, pack("<h", resistance))
            hit = receive(raw, skill, defence=1600, hp=320, damage_only=True)
            assert g.run(0xE173C, armor + 4, 25) & 65535 == resistance & 65535
            pending = g.half(h + 12862)
            tier = 0 if not ice or resistance >= 25 else (1 if resistance >= 15 else 41)
            assert pending == tier, (row, resistance, skill, pending, tier)
            g.run(0x2EE508, h)
            hp = g.half(h + 5078)
            flags = g.get(h + 10320) & 0xC0
            timer, = unpack_from("<f", g.cpu.mem_read(h + 10492, 4))
            mark = 0 if skill == 60 or not tier else (0x40 if tier == 1 else 0x80)
            assert flags == mark, (row, skill, resistance, flags, mark)
            assert timer == (3600 if mark else 0), (row, skill, timer)
            assert transcript == [0x2F331C, 0x2F38F8], (row, skill, transcript)
            snow = g.cpu.mem_read(h + 10532, 1)[0]
            if freeze:
                assert raw[6] == 21 and snow == int(skill not in (15, 322)), (row, skill, snow)
            checks.append(dict(row=row, skill=skill, resistance=resistance, pending=pending, flags=flags,
                               timer=timer, hit=hit, hp=hp, frost_action=snow, settlement=True))
    elemental = 43 if u32(hde, 8) == 110 else 42
    assert len(checks) == (elemental + 2) * 6 + 4
    print(f"GU ice: {elemental} HDE rows and 2 non-elemental controls, {len(checks)} settlements, 21 immunity controls.")
    return checks


def main():
    if not __debug__:
        raise SystemExit("Assertions must be enabled")
    cli = ArgumentParser(description=__doc__)
    cli.add_argument("native", type=Path, help="District II romfs/nativeNX")
    for key in ("vita", "sdt", "emd"):
        cli.add_argument("--" + key, type=Path, required=True)
    cli.add_argument("--elf", type=Path, help="Also replay the independent GU contact clock")
    cli.add_argument("--legacy-e", action="store_true", help="Require the previous 109-row E archive")
    cli.add_argument("--prior-arc", type=Path, help="Compare the original 109 entries to a sealed E monster ARC")
    cli.add_argument("--output", type=Path)
    cli.add_argument("--ice", action="store_true", help="With --elf replay GU 178B00 → 2EE508 against this HDE")
    cli.add_argument("--sdk", type=Path)
    cli.add_argument("--romfs", type=Path, help="GU romfs/nativeNX for --contact")
    cli.add_argument("--host", type=Path, help="Tower em114 host plugin, required with --contact")
    cli.add_argument("--contact", action="store_true", help="Verify jointly registered NROs and local status admission")
    cli.add_argument("--plugin", type=Path, help="Replay District II motions with this plugin and --sdk")
    args = cli.parse_args()
    arc = args.native / "arc/enemy/em115_00.arc"
    data = assets(arc)
    vita = Vita(args.vita)
    body = check_body(data, vita, args.emd.read_bytes())
    report = check_attacks(data, vita, args.sdt.read_bytes(), legacy_e=args.legacy_e)
    if args.prior_arc:
        assert not args.legacy_e
        prior = assets(args.prior_arc)
        assert u32(prior["attackdata"], 8) == 109
        assert data["attackdata"][16:16 + 109*32] == prior["attackdata"][16:]
        old, new = unpack_groups(prior["hitsize"]), unpack_groups(data["hitsize"])
        assert len(old) == 28 and len(new) == 29
        assert old[:24] == new[:24] and old[24:] == new[25:]
    if args.plugin or args.sdk:
        assert args.plugin and args.sdk and args.elf
    if args.ice:
        assert args.elf and not args.plugin
    ice = native_ice(args.elf, data) if args.ice else []
    windows = clocks(args.elf, data, report) if args.elf and not args.plugin and not args.ice else 0
    if args.contact:
        assert args.elf and args.plugin and args.sdk and args.host and args.romfs
        from verify_d2_ailments import replay
        contact = replay(args, data)
    else:
        assert not args.host
        if args.plugin:
            args.host = args.native / "plugins/em114_duremudira.nro"
        contact = {}
    emitted = actor_replay(args.native, args.elf, args.sdk, args.plugin, data) if args.plugin and not args.contact else 0
    if args.output:
        inputs = {key: sha256(path.read_bytes()).hexdigest() for key, path in
                  (("arc", arc), ("prior", args.prior_arc), ("vita", args.vita), ("sdt", args.sdt), ("emd", args.emd), ("elf", args.elf),
                   ("sdk", args.sdk), ("plugin", args.plugin), ("host", args.host))
                  if path is not None}
        with args.output.open("x", encoding="utf8") as f:
            json.dump(dict(inputs=inputs, body=body, rows=report, clocks=windows, actor_channels=emitted,
                           ice=ice, contact=contact), f, indent=2)
    print("District II: 64 BDD, 14 DTT zone rows, 3 breaks, 31 SDT / 12 groups / 36 shell slots, "
          f"{len(report)} HDE rows, {windows} optional ARM clocks. Event placement audited separately.")


if __name__ == "__main__":
    main()
