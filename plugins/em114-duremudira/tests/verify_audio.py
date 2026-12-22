"""Check No.55's private sound timeline and export local references for mixer comparisons.

The PCMs are decoded from this build's ARC, before any GU pitch or spatial mixing.
Use the matching generated bindings. Reference files must never enter a mod package.
"""

from array import array
import csv
from pathlib import Path
import re
from struct import pack, unpack_from
import sys
import wave

from tenrou import PLUGIN, members, parser, u16, u32


def pcm(blob):
    """Decode the converter's mono DSP ADPCM, including partially used final blocks."""
    assert blob[:8] == bytes((2, 0, 0, 0, 1, 0, 0, 1))
    count, rate = unpack_from("<II", blob, 96)
    assert count > 0 and rate > 0 and count - 1 == u32(blob, 112)
    assert u32(blob, 8) == (count + 1) // 2 + (count + 13) // 14
    samples = array("h")
    prev = older = 0
    for first in range(0, count, 14):
        offset = 120 + 8 * (first // 14)
        index, shift = divmod(blob[offset], 16)
        assert index < 8 and shift <= 12
        a, b = unpack_from("<hh", blob, 24 + index * 4)
        for i in range(min(14, count - first)):
            byte = blob[offset + 1 + i // 2]
            nibble = byte & 15 if i % 2 else byte >> 4
            residual = ((nibble ^ 8) - 8) << shift
            value = ((prev * a + older * b + 1024) >> 11) + residual
            prev, older = min(32767, max(-32768, value)), prev
            samples.append(prev)
    assert any(samples), "silent DSP wave"
    if sys.byteorder != "little":
        samples.byteswap()
    return rate, samples.tobytes()


def requests(data, bank):
    path = rf"sound\se\em\em114_00\{bank}"
    sb, sr = data[path, 0x15D782FB], data[path, 0x1BCC4966]
    assert sb[:4] == b"SBKR" and sr[:4] == b"SRQR"
    assert u32(sb, 12) == u32(sr, 8) == 100
    offset = 32
    notes = {}
    for i in range(1, 101):
        end = sb.index(0, offset)
        name = sb[offset:end].decode("ascii")
        assert name.startswith(path + "\\") and (name, 0x79C47B59) in data
        offset = end + 1
        notes[i] = name, sb[offset + 9], unpack_from("<h", sb, offset + 16)[0]
        offset += 80
    assert offset == len(sb)
    table = {}
    for offset in range(52, u32(sr, 32), 132):
        cue = u16(sr, offset) - 4096
        assert cue not in table and 0 <= cue < 100
        table[cue] = notes[sr[offset + 2]]
    return table


def timeline(bindings, lmt, banks):
    body = bindings.split("pub fn motion_sounds(", 1)[1].split("\n}", 1)[0]
    for mot, block in re.findall(r"(\d+) => &\[(.*?)\]", body, re.S):
        clip = int(mot)
        descriptor = u32(lmt, 8 + 4 * clip)
        assert descriptor
        length = u32(lmt, descriptor + 8)
        previous = 0
        for sample, extra, request, joint in re.findall(r"\((\d+), (true|false), (\d+), (\d+)\)", block):
            stamp, cue = int(sample), int(request)
            assert previous <= stamp < length and int(joint) < 51
            previous = stamp
            bank = "plus" if extra == "true" else "base"
            name, gain, cents = banks[bank][cue]
            assert gain > 0, (clip, stamp, bank, cue)
            yield clip, stamp, bank, cue, int(joint), name, gain, cents


def source_timeline(data, bindings, clips):
    """Frontier PC normal monster directory, species 167, main channel only."""
    joints = {int(i): int(j) for i, j in re.findall(
        r"pub const JOINT_(\d+):i16=(\d+);", bindings)}
    table = u32(data, u32(data, 0x8FC) + 4 * 167)
    assert table and len(joints) == 51
    for clip in clips:
        start, count = unpack_from("<II", data, table + 8 * clip)
        rows = []
        for i in range(count):
            frame, cue, bone, channel, flags, param, plus = unpack_from(
                "<HHBB6shH", data, start + 16 * i)
            assert (channel, flags, param) == (0, bytes(6), 0) and plus in (0, 1)
            rows.append((clip, frame, "plus" if plus else "base", cue, joints[bone]))
        yield from sorted(rows, key=lambda row: row[1])


def verify(arc, bindings, out=None, nro=None, mhfdat=None):
    data = {(n, t): load() for n, t, _, _, load in members(arc)
            if n.startswith("sound\\") or (t == 0x76820D81 and n.endswith("fz_pose"))}
    lmt, = [v for (_, kind), v in data.items() if kind == 0x76820D81]
    banks = {s: requests(data, s) for s in ("base", "plus")}
    events = list(timeline(bindings, lmt, banks))
    assert len({row[0] for row in events}) == 51 and len(events) == 699
    if mhfdat:
        clips = sorted({r[0] for r in events})
        source = list(source_timeline(mhfdat.read_bytes(), bindings, clips))
        assert source == [r[:5] for r in events], "PC timeline mismatch"
        print(f"All {len(source)} motion sounds match PC em167, including same-frame ordering.")
    if nro:
        # Artifact check for the current ARM build. Rust tuple layout is
        # not a stable ABI. Recheck the layout if the toolchain changes.
        tables = {}
        for mot, stamp, bank, cue, joint, *_ in events:
            tables.setdefault(mot, bytearray()).extend(pack("<HBBH", stamp, bank == "plus", cue, joint))
        image = nro.read_bytes()
        missing = [mot for mot, table in tables.items() if table not in image]
        assert not missing, ("check built audio tables", missing)
        print(f"{len(tables)} matching event tables in {nro.name}.")
    assert [row[2:5] for row in events if row[:2] == (147, 48)] == [("base", 51, 39), ("plus", 12, 39)]
    assert [row[1] for row in events if row[0] == 144 and row[2:4] == ("base", 35)] == [64, 122, 182, 254]
    refs = {}
    if out:
        out.mkdir(parents=True, exist_ok=True)
    for name in sorted({note[0] for bank in banks.values() for note in bank.values()}):
        rate, samples = pcm(data[name, 0x79C47B59])
        filename = "-".join(name.split("\\")[-2:]) + ".wav"
        refs[name] = filename, rate, len(samples) // 2
        if out:
            with wave.open(str(out / filename), "wb") as wav:
                wav.setparams((1, 2, rate, 0, "NONE", ""))
                wav.writeframes(samples)
    assert len(refs) == 77
    if out:
        with (out / "events.csv").open("w", newline="", encoding="utf-8") as stream:
            writer = csv.writer(stream)
            writer.writerow(("mot", "stamp", "bank", "cue", "joint", "wave", "rate", "samples", "gain", "cents"))
            for *key, name, gain, cents in events:
                writer.writerow((*key, *refs[name], gain, cents))
    print(f"51 motions, {len(events)} requests, {len(refs)} non-silent waves. Mixer output needs a separate capture.")


if __name__ == "__main__":
    cli = parser(__doc__, "native")
    cli.add_argument("--bindings", type=Path, default=PLUGIN / "target/assets/bindings.rs")
    cli.add_argument("--nro", type=Path, help="check the built ARM sound tables too")
    cli.add_argument("--mhfdat", type=Path, help="optional already expanded PC mhfdat file")
    cli.add_argument("--out", type=Path, help="optional local CSV and decoded mono WAV directory")
    args = cli.parse_args()
    verify((args.native / "arc/enemy/em114_00.arc").read_bytes(),
           args.bindings.read_text(encoding="utf-8"), args.out, args.nro, args.mhfdat)
