"""Compare District II's packaged sound requests and particle table with the user's originals.

This test never plays audio, launches GU, or changes an input. It checks the
serialized data; mixer audibility, release and screen-space appearance need
separate game observations.
"""
from collections import Counter, defaultdict
import argparse
import hashlib
from pathlib import Path
import re
from struct import iter_unpack, pack, unpack_from
import sys

PLUGIN = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(PLUGIN.parents[1] / "tools"))
from frontier_quest import members

CLIPS = {93: 15, 95: 15, 108: 11, 109: 9, 113: 4, 126: 3, 127: 3}
FLAGS = {1: 36, 9: 2, 0x13: 1, 0x21: 21}
BANKS = {1160: 33, 1161: 26, 1162: 39, 1163: 38, 1164: 20, 1165: 50, 1166: 52, 1167: 48, 1168: 48}


def u32(data, at):
    return unpack_from("<I", data, at)[0]


def read_fx(data):
    """PC PAC slot 5, expanded type-2 directory member (32-byte records)."""
    count, size, first, end = unpack_from("<HH2xhh", data, 2)
    base = 12 + count * 4
    assert end - first == count and size == 68 and base + size * 32 == len(data)
    clips = defaultdict(list)
    for index, row in enumerate(iter_unpack("<3fh5H8s", data[base:])):
        x, y, z, motion, frame, bone, group, bank, flags, tail = row
        assert tail == bytes(8) and first <= motion < end
        records = clips[motion - 1000]
        assert u32(data, 12 + 4 * (motion - first)) + len(records) == index
        records.append((frame, bone, flags, bank, group, x, y, z))
    # HD 113D4C50 reads actor+812 as unsigned. Do not reinterpret the
    # signed negative key as a positive action on this channel.
    auxiliary = clips.pop(-25112 - 1000)
    assert auxiliary == [(n, 38, 0x23, 1165, 42, 0., 0., 200.) for n in range(10, 81, 10)]
    assert {k: len(v) for k, v in clips.items()} == CLIPS
    assert Counter(row[2] for v in clips.values() for row in v) == FLAGS
    for records in clips.values():
        records.sort(key=lambda row: row[0])
    return dict(clips)


def read_sound(data):
    table = u32(data, u32(data, 0x8FC) + 145 * 4)
    assert table > 0
    by_clip = {}
    for clip in range(200):
        start, count = unpack_from("<II", data, table + clip * 8)
        if not count:
            continue
        assert start and start + count * 16 <= len(data)
        batch = []
        for at in range(start, start + count * 16, 16):
            frame, cue, bone, ch, flags, parameter, plus = unpack_from("<HHBB6shH", data, at)
            assert ch == 0 and flags == bytes(6) and parameter == 0
            assert plus in (0, 1) and bone < 51 and cue < 100
            batch.append((frame, bool(plus), cue, bone))
        by_clip[clip] = sorted(batch, key=lambda r: r[0])
    assert len(by_clip) == 77 and sum(map(len, by_clip.values())) == 990
    assert [(clip, f, c) for clip, rows in by_clip.items() for f, extra, c, _ in rows if extra] == [
        (clip, frame, cue) for clip, frame in ((136, 248), (138, 204), (142, 210)) for cue in (15, 16)]
    return by_clip


def source_zones(source, bank):
    """Read already expanded Head/dbsT inputs; do not decode or export waveforms."""
    suffix = "_plus" if bank == "plus" else ""
    head = (source / f"em132{suffix}.head").read_bytes()
    db = (source / "em999.dbsT").read_bytes()
    assert head[:4] == b"Head" and db[:4] == b"dbsT" and u32(db, 12) == 510
    program, sample, wave = unpack_from("<3I", head, 20)
    assert [head[i:i + 4] for i in (program, sample, wave)] == [b"Prog", b"Smpl", b"Vagi"]
    offsets = [u32(head, program + 16 + 4*i) for i in range(u32(head, program + 8) + 1)]
    [offset] = [v for v in offsets if v != 0xffffffff]
    inst = program + offset
    zones = [head[inst + 8 + 14*i:inst + 22 + 14*i] for i in range(head[inst])]
    signed = lambda b: b - 256 if b > 127 else b
    rows = {}
    for cue in range(100):
        request = db[16 + 32*cue:48 + 32*cue]
        assert request[0] == 1 and request[6] == 0
        note = request[7]
        [zone] = [z for z in zones if z[2] <= note <= z[3]]
        index = unpack_from("<H", zone, 12)[0]
        s = head[sample + 16 + 12*index:sample + 28 + 12*index]
        osc = unpack_from("<H", s, 10)[0]
        assert osc <= u32(head, wave + 8)
        base = wave + 16 + osc*20
        count = u32(head, base + 4)
        rate = unpack_from("<H", head, base + 18)[0]
        gain = head[inst + 2] * zone[8] // 127 * s[6] // 127 * request[12] // 127
        semis = signed(head[inst + 4]) + signed(zone[10]) + signed(s[8]) + note - s[5]
        cents = 100 * semis + signed(zone[11]) + signed(head[inst + 5]) + signed(s[9])
        rows[cue] = (osc, count, rate, gain, cents)
    return rows


def check_banks(data, expected_zones):
    """Inspect both local programs, including scripted calls outside the MOT table."""
    for bank in ("base", "plus"):
        key = rf"sound\se\em\em115_00\{bank}"
        sb, sr = data[key, 0x15D782FB], data[key, 0x1BCC4966]
        assert sb[:4] == b"SBKR" and sr[:8] == b"SRQR\x05\0\0\0"
        assert u32(sb, 12) == 100
        end = u32(sr, 32)
        expected = 100 if bank == "base" else 200
        assert u32(sr, 8) == expected and end == 52 + expected * 132
        requests = {unpack_from("<H", sr, i)[0] - 4096: sr[i:i + 132] for i in range(52, end, 132)}
        cues = set(range(100))
        assert requests.keys() == (cues | {c + 256 for c in cues} if bank == "plus" else cues)
        offset = 32
        for cue in range(100):
            row = requests[cue]
            assert u32(row, 8) == 1 and row[2] == cue + 1
            assert row[21] == 1 and row[24] == (22 if cue < 70 else 1)
            if bank == "plus":
                assert unpack_from("<Bx3h", row, 12) == (1, 0x4606, 0, 0)
                alias = requests[cue + 256]
                assert row[2:12] == alias[2:12] and row[20:] == alias[20:]
                row = alias
            assert unpack_from("<Bx3h", row, 12) == (2, 0x4606, 145, 30 if cue >= 70 else 0)
            stop = sb.index(0, offset)
            address = sb[offset:stop].decode("ascii")
            assert address.startswith(key + "\\")
            blob = data[address, 0x79C47B59]
            assert blob[:8] == bytes((2, 0, 0, 0, 1, 0, 0, 1))
            count, sample_rate = unpack_from("<II", blob, 96)
            assert count > 0 and sample_rate > 0 and count - 1 == u32(blob, 112)
            assert u32(blob, 8) == (count + 1) // 2 + (count + 13) // 14
            assert sb[stop + 10] > 0
            if expected_zones:
                osc, n, rate, gain, cents = expected_zones[bank][cue]
                assert address == key + f"\\w{osc:02}"
                assert (n, rate) == (count, sample_rate)
                assert (gain, cents) == (sb[stop + 10], unpack_from("<h", sb, stop + 17)[0])
            offset = stop + 1 + 80
        assert offset == len(sb)


def check_plume(data):
    # 1122471A selects common01 request 35. It is distinct from base/plus 35.
    key = r"sound\se\em\em115_00\hunter"
    sb, sr = data[key, 0x15D782FB], data[key, 0x1BCC4966]
    assert sb[:4] == b"SBKR" and u32(sb, 12) == 1
    assert sr[:4] == b"SRQR" and u32(sr, 8) == 1 and u32(sr, 32) == 52 + 132
    row = sr[52:184]
    assert unpack_from("<HBB", row) == (4096 + 35, 1, 127)
    assert unpack_from("<Bx3h", row, 12) == (1, 0x4601, 2, -1)
    assert row[20:22] == bytes([20, 1]) and row[24] == 24
    path = sb[32:sb.index(0, 32)].decode("ascii")
    assert path == key + r"\w141"
    wave = data[path, 0x79C47B59]
    assert unpack_from("<2I", wave, 96) == (37699, 48000)


def check_children(names, used):
    # Controllers are authored per parent, not per GU layer. Signature is
    # (child, delay, interval, life, world offset). Do not deduplicate.
    channels = {}
    pattern = (r"ChildEmitter \{ route: FX_(\d+_\d+), delay: (\d+), interval: (\d+), "
               r"life: (\d+), offset: \[(.*?)\] \},")
    blocks = re.findall(r"pub const CHILDREN_(\d+_\d+): &\[ChildEmitter\] = &\[\n(.*?)\];", names, re.S)
    for parent, body in blocks:
        assert parent not in channels
        channels[parent] = [(child, int(delay), int(interval), int(life), tuple(map(float, pos.split(","))))
                            for child, delay, interval, life, pos in re.findall(pattern, body)]
        assert channels[parent] and body.count("ChildEmitter {") == len(channels[parent])
    assert len(channels) == 36 and sum(map(len, channels.values())) == 48
    zero = (0., 0., 0.)
    expected = {
        "1163_37": [("1163_8", 0, 48, 180, (0., 1., 0.))],
        "1166_37": [("1166_8", 0, 48, 180, (0., 1., 0.))],
        "1165_34": [("1165_35", 0, 12, 120, zero)] * 2,
        "1167_27": [("1167_28", 0, 2, 3000, zero)],
        "1167_38": [("1167_9", 0, 2, 3000, zero)],
    }
    for bank in (1160, 1163, 1166):
        expected[f"{bank}_7"] = [(f"{bank}_8", 0, 48, 300, (0., 1., 0.))]
    for bank in (1161, 1164, 1167):
        spacing = 4 if bank == 1161 else 2
        expected[f"{bank}_10"] = [(f"{bank}_11", spacing*i, 10, 60, (0., 0., 1000. + 2000.*i))
                                  for i in range(4)]
        for group, selector in ((3, 18), (8, 9)):
            expected[f"{bank}_{group}"] = [(f"{bank}_{selector}", 0, 2, 3000, zero)]
    assert {p: tracks for p, tracks in channels.items() if "FX_" + p in used} == expected
    for tracks in expected.values():
        for child, *_ in tracks:
            assert child not in channels, "new nested controller requires explicit playback"
            used.add("FX_" + child)


def check_routes(names, pel, image):
    locations = {name: int(i) for name, i in re.findall(r"pub const (FX_\d+_\d+):usize=(\d+);", names)}
    assert Counter(int(k.split("_")[1]) for k in locations) == BANKS
    assert set(locations.values()) == set(range(sum(BANKS.values())))
    count = u32(pel, 12)
    assert pel[:8] == b"PEL\0\x0f\0\0\0" and count == 4640
    match = re.search(r'pub const EFFECTS: .+BankSource::new\(c".+?", &\[(.*?)\]\);', names)
    assert match
    body = bytes(map(int, match[1].split(",")))
    routes = list(iter_unpack("<HH", body))
    assert len(routes) == len(locations) + 1
    shadow = int(re.search(r"pub const GROUND_SHADOW: usize = (\d+);", names)[1])
    assert shadow == len(locations) and routes[shadow] == (count - 1, 1)
    assert all(i + size <= count for i, size in routes)
    sources = [PLUGIN / "src/effects.rs", *(PLUGIN / "src/effects").rglob("*.rs")]
    code = "\n".join(path.read_text("utf-8") for path in sources)
    used = set(re.findall(r"FX_\d+_\d+", code))
    used.update(re.findall(r"route:(FX_\d+_\d+)", names))
    check_children(names, used)
    assert used and all(name in locations and routes[locations[name]][1] > 0 for name in used)
    assert body in image
    print(f"{len(locations)} catalogued routes, {len(used)} used by this actor or its MOT, {count} PEL selectors, one ground shadow.")


FIXED = {
    92: [80], 97: [120, 236], 107: [30],
    135: [60, 66, 72, 78, 84, 90, 96, 134], 136: [30, 246], 137: [104, 108],
    138: [146, 156, 162, 202, 218, 234, 250, 266, 282, 298], 142: [68, 204, 360],
}


def check_cursor_budget(audio, particles):
    """Match the SDK's 254-value sequence cursor on all registered clips."""
    def source(name):
        return (PLUGIN / "src" / name).read_text("utf8")

    def singles(text):
        pattern = r"([\d |]+?) => &\[([\d,\s]+?)\]"
        for selected, body in re.findall(pattern, text):
            for key in selected.split("|"):
                yield int(key), [int(v) for v in body.split(",") if v.strip()]

    timeline = defaultdict(set)
    for group in (audio, particles):
        for clip, rows in group.items():
            timeline[clip].update(row[0] for row in rows)
    for clip, stamps in FIXED.items():
        timeline[clip].update(stamps)
    for clip, value in re.findall(r"^\s*\((\d+),\s*(\d+),", source("combat/schedule.rs"), re.M):
        timeline[int(clip)].add(int(value))
    for name in ("combat/common.rs", "combat/shots.rs"):
        marks = source(name).split("fn markers(", 1)[1].split("\n}", 1)[0]
        for clip, values in singles(marks):
            timeline[clip].update(values)
        for clip, a, inclusive, b, step, extra in re.findall(
            r"(\d+) => \{\s*out\.extend\(\((\d+)\.\.(=?)(\d+)\)\.step_by\((\d+)\)\);\s*&\[(.*?)\]", marks):
            timeline[int(clip)].update(range(int(a), int(b) + bool(inclusive), int(step)))
            timeline[int(clip)].update(int(v) for v in extra.split(",") if v.strip())
    clips = source("brain/motion.rs").split("pub fn clips(", 1)[1].split("\n}", 1)[0]
    sequences = [list(map(int, v.split(","))) for v in re.findall(r"=> &\[([\d, ]+)\]", clips)]
    assert set(FIXED) <= {clip for seq in sequences for clip in seq}
    maximum = max(sum(len(timeline[clip] | {0}) + 1 for clip in seq) for seq in sequences)
    assert maximum <= 254
    print(f"{len(sequences)} clip sequences, highest merged marker count with sentinels {maximum}/254.")


def check_callbacks(image, motion):
    """The long arrays reject an older NRO using the same PAC and sound catalogue."""
    # NRO0 segment descriptors start at 0x20. Take the second (RO) range
    # from the file. Build-specific virtual addresses are deliberately unused.
    off, size = unpack_from("<II", image, 0x28)
    assert 0 < off < off + size <= len(image)
    ro = image[off:off + size]
    source = (PLUGIN / "src/effects/calls.rs").read_text("utf8")
    rows = {int(k): [int(n) for n in v.split(",") if n.strip()]
            for k, v in re.findall(r"(\d+) => &\[(.*?)\],", source, re.S)}
    assert rows == FIXED and not (rows.keys() & CLIPS.keys())
    assert sum(map(len, rows.values())) == 29
    for clip, stamps in FIXED.items():
        desc = u32(motion, 8 + clip*4)
        assert desc and stamps[-1] < u32(motion, desc + 8), clip
        # The compiler can inline a single value or a short pair. Require
        # the long arrays, including both added by the callback pass.
        if len(stamps) > 2:
            expected = pack(f"<{len(stamps)}I", *stamps)
            assert expected in ro, f"MOT {clip}: check callback build and current compiler layout"
    print("29 fixed markers in range, 135/138/142 marker arrays present in NRO read-only data.")


def packaged(native, bindings, source_fx, source_audio, expected_zones):
    arc = native / "arc/enemy/em115_00.arc"
    nro = native / "plugins/em115_duremudira_district2.nro"
    image = nro.read_bytes()
    assert image[16:20] == b"NRO0"
    names = bindings.read_text("utf-8")
    assert {int(k): int(v) for k, v in re.findall(
        r"pub const JOINT_(\d+):i16=(\d+);", names)} == {i: i for i in range(51)}
    data = {}
    for name, kind, _, _, load in members(arc.read_bytes()):
        if name.startswith("sound\\se\\em\\") or kind in (0x76820D81, 0x5A525C16):
            assert (name, kind) not in data
            data[name, kind] = load()
    motion = data[r"enemy\em115\em115_00\mot\fz_pose", 0x76820D81]
    check_banks(data, expected_zones)
    check_plume(data)
    check_callbacks(image, motion)
    check_routes(names, data[r"effect\frontier_em115_00\particles", 0x5A525C16], image)
    effects = {}
    for clip, block in re.findall(r"(\d+) => &\[\n((?:MotionEffect.*\n)+)\],", names):
        pattern = r"frame:(\d+),joint:(\d+),offset:\[(.*?)\],flags:(\d+),route:FX_(\d+)_(\d+)"
        effect_rows = [(int(f), int(j), int(flags), int(bank), int(group), *map(float, xyz.split(",")))
                       for f, j, xyz, flags, bank, group in re.findall(pattern, block)]
        assert int(clip) not in effects
        effects[int(clip)] = effect_rows
    assert effects == source_fx, "PAC particle mismatch, including same-frame ordering"
    timeline = names.split("pub fn motion_sounds(", 1)[1].split("\n}", 1)[0]
    sounds = {}
    for clip, block in re.findall(r"(\d+) => &\[(.*?)\]", timeline, re.S):
        sound_rows = [(int(f), extra == "true", int(c), int(j))
                      for f, extra, c, j in re.findall(r"\((\d+), (true|false), (\d+), (\d+)\)", block)]
        # Current Rust target layout. Recheck on a toolchain change.
        assert sound_rows and b"".join(pack("<HBBH", *r) for r in sound_rows) in image
        assert int(clip) not in sounds
        sounds[int(clip)] = sound_rows
    assert sounds == source_audio
    for rows in (effects, sounds):
        for clip, batch in rows.items():
            desc = u32(motion, 8 + 4 * clip)
            assert desc and max(r[0] for r in batch) < u32(motion, desc + 8), clip
    print("ARC", hashlib.sha256(arc.read_bytes()).hexdigest())
    print("NRO", hashlib.sha256(image).hexdigest())
    print("Packaged motion, sound aliases, PEL and retained marker order verified. No runtime or mixer observation.")


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Do not disable verification with -O.")
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--mhfdat", required=True, type=Path, help="Expanded PC mhfdat")
    cli.add_argument("--fx-table", required=True, type=Path, help="Expanded em145 PAC slot 5, member 10")
    cli.add_argument("--sfx", type=Path, help="Expanded em132 Head files and em999.dbsT")
    cli.add_argument("--bindings", type=Path, default=PLUGIN / "target/assets/bindings.rs")
    cli.add_argument("--native", type=Path, help="Combined nativeNX root with the ARC and NRO to check")
    opt = cli.parse_args()
    fx = read_fx(opt.fx_table.read_bytes())
    audio = read_sound(opt.mhfdat.read_bytes())
    print("PC em145: 60 primary particle rows, 8 non-primary controls, 990 cues across 77 clips, 6 extra-bank calls.")
    source = opt.sfx or (opt.mhfdat.parent.parent / "sound")
    expected_zones = {}
    if opt.sfx is not None or (source / "em999.dbsT").is_file():
        expected_zones = {k: source_zones(source, k) for k in ("base", "plus")}
        print("Read 200 sound zones from em132 / em132_plus and em999.dbsT.")
    else:
        print("No expanded sound bank metadata supplied. Gain and tuning will not be compared.")
    check_cursor_budget(audio, fx)
    if opt.native is not None:
        packaged(opt.native, opt.bindings, fx, audio, expected_zones)
    else:
        print("Input check only, no packaged assets examined.")
