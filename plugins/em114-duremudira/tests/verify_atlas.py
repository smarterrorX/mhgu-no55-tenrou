"""Compare the full and compact builds of the same HD body (loose ARC or player ZIP)."""
from hashlib import sha256
from pathlib import Path
from struct import unpack_from
from zipfile import ZipFile

from tenrou import members, parser


def load(path: Path):
    if path.suffix.lower() == ".zip":
        with ZipFile(path) as archive:
            name, = [p for p in archive.namelist() if p.endswith("/arc/enemy/em114_00.arc")]
            return archive.read(name)
    return path.read_bytes()


def levels(data):
    assert data[:4] == b"TEX\0"
    shape, fmt, size = unpack_from("<III", data, 8)
    assert fmt == 0x10701
    count = shape & 63
    width = (shape >> 6) & 8191
    assert width == shape >> 19 == 1 << (count - 1)
    base = 20 + 4 * count
    assert len(data) == base + size
    offsets = [*unpack_from(f"<{count}I", data, 20), size]
    assert offsets[0] == 0
    assert all(a < b and a % 512 == 0 for a, b in zip(offsets, offsets[1:]))
    return [data[base+a:base+b] for a, b in zip(offsets, offsets[1:])]


def check(full, compact):
    reduced = {rf"enemy\em114\em114_00\tex\em114_00_{i:02}"
               for i in (1, 3, 4, 6, 7, 10, 18, 19, 22, 25, 28)}
    a, b = list(members(full)), list(members(compact))
    before = after = changed = 0
    unchanged = sha256()
    for (name, kind, _, _, read_a), (other, tag, _, _, read_b) in zip(a, b, strict=True):
        assert (name, kind) == (other, tag), (name, other)
        old, new = read_a(), read_b()
        if kind == 0x241F5DEB:
            before += len(old)
            after += len(new)
        if name not in reduced:
            assert old == new, name
            unchanged.update(old)
            continue
        assert kind == 0x241F5DEB and old[:8] == new[:8], name
        mip = levels(old)
        assert len(mip) == 11 and len(mip[0]) == 1024**2 * 4, name
        assert mip[1:] == levels(new), name
        reduced.remove(name)
        changed += 1
    assert not reduced and before - after == 11 * (1024**2 * 4 + 4)
    print(f"ARC bytes {len(full)} -> {len(compact)}. TEX bytes {before} -> {after}.")
    print(f"Removed {changed} top levels. All remaining mip payloads identical.")
    print(f"{len(a) - changed} unchanged ARC members (in order) SHA-256 {unchanged.hexdigest()}")


if __name__ == "__main__":
    paths = parser(__doc__, "full", "compact").parse_args()
    check(load(paths.full), load(paths.compact))
