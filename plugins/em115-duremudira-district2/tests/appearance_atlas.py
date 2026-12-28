"""Synthetic ARC controls for full TEX equality. Never read or modify a player installation."""
from pathlib import Path
from struct import pack, pack_into
import sys
import zlib

PLUGIN = Path(__file__).resolve().parents[1]
sys.path[:0] = [str(PLUGIN), str(PLUGIN.parents[1] / "tools")]
import atlas


class Source:
    def __init__(self, contents):
        self.contents = contents

    def read_bytes(self):
        return self.contents


def sample(change=None):
    material = bytearray(28 + 58 * 76)
    pack_into("<4s6I", material, 0, b"MRL\0", 34, 57, 58, 0, 28, len(material))
    entries = []
    for i in range(58):
        alias = i - 33 if 40 <= i <= 56 and i % 3 else i
        pixels = b"TEX\0" + bytes([alias]) * 4096 + bytes([1 if change == (i, "tail") else 0])
        name = atlas.TEX + f"{i:02}" if i < 57 else atlas.BODY + r"\tex\black"
        pack_into("<III64s", material, 28 + 76 * i, atlas.TEXTURE, 0, 0, name.encode())
        entries.append((name, atlas.TEXTURE, pixels))
    # Two independent selector records share a generator. A third differs
    # by a single byte and must remain a distinct physical resource.
    pel = bytearray(pack("<4sIII", b"PEL\0", 15, 0, 3))
    for i in range(3):
        name = atlas.BANK + f"e{i}"
        content = b"EFL\0\x06\x03\x12\x20" + bytes(400) + bytes([int(i == 2)])
        entries.append((name, atlas.EFL, content))
        pel.extend(bytes([len(name)]) + name.encode() + b"\0")
        record = bytearray(160)
        pack_into("<H", record, 48, 0 if change == "duplicate selector" else i)
        record[56] = i
        pel.extend(record)
    pel.extend(bytes(4))
    entries.append((*atlas.PEL, pel))
    if change == "generator elsewhere":
        entries.append(("another", 123, (atlas.BANK + "e1").encode()))
    if change == "broken":
        material[40] = 1
    if change == "duplicate":
        name, kind, data = entries[0]
        entries.append((name.upper(), kind, data))
    if change == "alias elsewhere":
        entries.append(("extra", atlas.MATERIAL, material))
    entries.append((atlas.MRL, atlas.MATERIAL, material))
    entries.append(("other", 0x76820D81, b"unchanged"))
    dst = bytearray(12 + 80 * len(entries))
    pack_into("<4sHH", dst, 0, b"ARC\0", 17, len(entries))
    for i, (name, kind, data) in enumerate(entries):
        packed = zlib.compress(data)
        pack_into("<64s4I", dst, 12 + 80 * i, name.encode(), kind, len(packed), len(data), len(dst))
        dst.extend(packed)
    return bytes(dst)


def main():
    if not __debug__:
        raise SystemExit("Assertions must be enabled")
    for change, count in ((None, 12), ((40, "tail"), 11), ((7, "tail"), 11)):
        raw = sample(change)
        cooked, actual, generators, saved = atlas._rewrite(Source(raw), raw)
        assert count == actual and generators == 1 and saved == count * 4101 + 409
        after = atlas._catalogue(cooked)
        assert len(after) == 63 - count
        rows = list(atlas._rows(after[atlas.PEL][2](), 3))
        assert [name for name, _ in rows] == [atlas.BANK + f"e{i}" for i in (0, 0, 2)]
        assert [props[57] for _, props in rows] == [0, 1, 2]
        assert after["other", 0x76820D81][2]() == b"unchanged"
        assert ((atlas.TEX + "40", atlas.TEXTURE) in after) == (count == 11)
    for case in ("broken", "duplicate", "alias elsewhere", "duplicate selector", "generator elsewhere"):
        raw = sample(case)
        try:
            atlas._rewrite(Source(raw), raw)
        except ValueError:
            continue
        raise AssertionError(f"invalid {case} accepted")
    print("Atlas: exact match, both last-mip changes, distinct properties and five invalid archives verified.")


if __name__ == "__main__":
    main()
