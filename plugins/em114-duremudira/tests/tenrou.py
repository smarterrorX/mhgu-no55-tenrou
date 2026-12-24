"""No.55 expectations independent of the packager. Asset checks need no emulator."""

from argparse import ArgumentParser
import math
from pathlib import Path
from struct import unpack_from
import sys
from typing import NamedTuple

PLUGIN = Path(__file__).resolve().parents[1]
ROOT = PLUGIN.parents[1]
sys.path[:0] = [str(PLUGIN), str(ROOT / "tools")]
from frontier_quest import EXT, members


class Tier(NamedTuple):
    number: int
    star: int
    bank: int
    source: int
    ranks: tuple[int, int, int]
    attack: float
    base_defense: float
    defense: float
    received: int


TIERS = (
    Tier(11010015, 3, 1, 10334, (30, 96, 89), 6.1, .80, .58, 58),
    Tier(11010016, 7, 2, 10701, (30, 120, 116), 12., .70, .42, 42),
    Tier(11010017, 14, 4, 11408, (30, 139, 126), 20.5, .40, .30, 30),
)


def parser(description, *paths):
    if not __debug__:
        raise RuntimeError("run without -O to enable verification")
    cli = ArgumentParser(description=description)
    for path in paths:
        cli.add_argument(path, type=Path)
    return cli


def u32(data, offset):
    return unpack_from("<I", data, offset)[0]


def u16(data, offset):
    return unpack_from("<H", data, offset)[0]


def sound_rows(bank, srq):
    """Validate the two GU scopes that share a plus-bank voice, without
    counting the tagged requests a second time on the MOT event clock."""
    assert srq[:8] == b"SRQR\x05\0\0\0"
    count = u32(srq, 8)
    assert u32(srq, 32) == 52 + count * 132
    rows = {u16(srq, at) - 4096: srq[at:at + 132] for at in range(52, u32(srq, 32), 132)}
    initial = {35} if bank == "hunter" else set(range(100))
    aliases = {n + 256 for n in initial} if bank == "plus" else set()
    assert len(rows) == count and rows.keys() == initial | aliases
    for cue, row in rows.items():
        scope = unpack_from("<Bx3h", row, 12)
        assert u32(row, 8) == 1 and row[21] == 1 and len(row) == 132
        if bank == "hunter":
            assert scope == (1, 0x4601, 2, -1) and (row[20], row[24]) == (20, 24)
            continue
        n = cue % 256
        assert row[2] == n + 1
        assert (row[20], row[24]) == (50 if n < 67 else 55, 22 if n < 70 else 1)
        if bank == "plus" and cue in initial:
            assert scope == (1, 0x4606, 0, 0)
            tagged = rows[n + 256]
            assert row[2:12] == tagged[2:12] and row[20:] == tagged[20:]
        else:
            assert scope == (2, 0x4606, 167, 30 if n >= 70 else 0)
    return {n: rows[n] for n in sorted(initial)}


def read_member(arc, path, kind=None):
    # The shared ARC reader also checks bounds and expanded sizes. Require a unique match.
    [data] = [load() for name, k, _, _, load in members(arc.read_bytes())
              if name == path and (kind is None or k == kind)]
    return data


def quest_data(native, number):
    return read_member(native / f"loc/arc/quest/q{number:07d}.arc",
                       rf"loc\quest\questData\questData_{number:07d}", EXT)


def packaged_quest(native, number):
    ext = quest_data(native, number)
    assert ext == (native / f"loc/quest/questData/questData_{number}.ext").read_bytes()
    return ext


def difficulty_table(native):
    nan = read_member(native / "loc/arc/resident.arc", r"enemy\resident\em_nando_tbl")
    assert nan[:4] == b"NAN\0" and len(nan) == 16 + 32 * u32(nan, 8)
    return nan


def coefficient(nan, row, column=0):
    return unpack_from("<f", nan, 16 + 32 * row + 4 * column)[0]


def check_rates(ext, tier, nan, base_hp):
    assert (u32(ext, 12), ext[20], ext[22], u16(ext, 100)) == (tier.number, 71, 50, 114)
    assert ext[105:109] == bytes((*tier.ranks, 0))
    hp, attack, defense = (coefficient(nan, row, i) for i, row in enumerate(tier.ranks))
    assert int(base_hp * hp) == 30000 and hp == 1.0
    assert math.isclose(attack, tier.attack, abs_tol=1.e-6)
    assert math.isclose(defense, tier.base_defense, abs_tol=1.e-6)


def attack_rate(nan, native, number, species):
    ext = quest_data(native, number)
    assert (u32(ext, 12), u16(ext, 100), ext[108]) == (number, species, 0)
    return coefficient(nan, ext[106], 1)


def tag(species):
    return f"em{species & 255:03d}_{species >> 8:02d}"


def strikes(native, species=114):
    name = tag(species)
    data = read_member(native / f"arc/enemy/{name}.arc", rf"enemy\hit_data\{name}_attackdata", 0x70BB64BA)
    assert data[:4] == b"HDE\0" and len(data) == 16 + 32 * u32(data, 8)
    return [data[i:i + 32] for i in range(16, len(data), 32)]
