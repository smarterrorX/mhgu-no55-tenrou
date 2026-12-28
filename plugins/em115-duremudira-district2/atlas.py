"""Share byte-identical skin maps and immutable generators in a staged em115 ARC."""
from pathlib import Path
from struct import unpack_from
from tempfile import NamedTemporaryFile
import os

from frontier_quest import archive, members

BODY = r"enemy\em115\em115_00"
MRL = BODY + r"\mod\em115_00"
TEX = BODY + r"\tex\em115_00_"
MATERIAL, TEXTURE = 0x2749C8A8, 0x241F5DEB


BANK = "effect\\frontier_em115_00\\"
PEL = (BANK + "particles", 0x5A525C16)
EFL = 0x6D5AE854


def _rows(pel, count):
    # The GU file has three lists. The converter uses only the middle one.
    if (pel[:8] != b"PEL\0\x0f\0\0\0" or unpack_from("<II", pel, 8) != (0, count)
            or not 0 < count <= 65535):
        raise ValueError("Invalid District II PEL")
    p = 16
    for i in range(count):
        n = pel[p]
        name = pel[p + 1:p + 1 + n].decode("ascii")
        p += n + 1
        # Preserve the empty alternate path and the complete 160-byte row.
        tail = pel[p:p + 161]
        if len(tail) != 161 or tail[0] or unpack_from("<H", tail, 49)[0] != i:
            raise ValueError(f"Invalid PEL selector {i}")
        yield name, tail
        p += 161
    if pel[p:] != bytes(4):
        raise ValueError("Unexpected final PEL list")


def _share_generators(before):
    # Compare full decoded resources and resource flags, not an emitter ID,
    # mesh name, partial curve or flash duration. No live units are shared.
    count = sum(kind == EFL for _, kind in before)
    pel = before[PEL][2]()
    output = bytearray(pel[:16])
    owners = {}
    omit = set()
    saved = 0
    for i, (name, tail) in enumerate(_rows(pel, count)):
        if name != f"{BANK}e{i}":
            raise ValueError(f"Unexpected original PEL path {name}")
        flags, _, load = before[name, EFL]
        data = load()
        if not data.startswith(b"EFL\0\x06\x03\x12\x20"):
            raise ValueError("Unexpected generator class")
        selected = owners.setdefault((flags, data), name)
        if selected != name:
            omit.add(name)
            saved += len(data)
        output.append(len(selected))
        output.extend(selected.encode("ascii"))
        output.extend(tail)
    output.extend(pel[-4:])
    return bytes(output), omit, saved


def _verify_generators(before, after):
    count = sum(kind == EFL for _, kind in before)
    old = _rows(before[PEL][2](), count)
    new = _rows(after[PEL][2](), count)
    used = set()
    for (a, x), (b, y) in zip(old, new, strict=True):
        prior, current = before[a, EFL], after[b, EFL]
        if x != y or prior[0] != current[0] or prior[2]() != current[2]():
            raise ValueError(f"Changed PEL entry or generator: {a}")
        used.add(b)
    if used != {name for name, kind in after if kind == EFL}:
        raise ValueError("Unreferenced EFL remaining")


def _catalogue(raw):
    entries, folded = {}, set()
    for name, kind, flags, packed, unpack in members(raw):
        key = (name.casefold(), kind)
        if key in folded:
            raise ValueError(f"Duplicate ARC resource: {name}")
        folded.add(key)
        entries[name, kind] = (flags, packed, unpack)
    return entries


def _rewrite(path, raw):
    before = _catalogue(raw)
    mrl = bytearray(before[MRL, MATERIAL][2]())
    if (mrl[:8] != b"MRL\0\x22\0\0\0" or unpack_from("<II", mrl, 8) != (57, 58)
            or unpack_from("<II", mrl, 20) != (28, 28 + 76 * 58)):
        raise ValueError("Unexpected District II skin or texture table")

    def image(i):
        return f"{TEX}{i:02}"

    # These pairs are shared across the two native HD skins. Keep a new
    # revision's map when any byte, including the last mip, differs.
    omit = set()
    saved = 0
    for i in range(57):
        row = 28 + 76 * i
        if (unpack_from("<III", mrl, row) != (TEXTURE, 0, 0)
                or mrl[row + 12:row + 76] != image(i).encode().ljust(64, b"\0")
                or (image(i), TEXTURE) not in before):
            raise ValueError(f"Unexpected texture slot {i}")
        if i < 40 or i % 3 == 0:
            continue
        source, alias = image(i - 33), image(i)
        flags, _, load = before[alias, TEXTURE]
        original = before[source, TEXTURE]
        data = load()
        if flags != original[0] or data != original[2]():
            continue
        if not data.startswith(b"TEX\0") or sum(name.casefold() == alias.casefold() for name, _ in before) != 1:
            raise ValueError(f"Ambiguous texture {alias}")
        omit.add(alias)
        saved += len(data)
        mrl[row + 12:row + 76] = source.encode().ljust(64, b"\0")
    pel, duplicate, efl_bytes = _share_generators(before)
    if not omit and not duplicate:
        return raw, 0, 0, 0
    # archive() omits by name. Do not accidentally drop a different class
    # or leave a second directory that still expects the original EFL paths.
    discard = omit | duplicate
    if sum(name in discard for name, _ in before) != len(discard):
        raise ValueError("Conflicting resource names")
    for key, (_, _, load) in before.items():
        if key != PEL and (BANK + "e").encode() in load():
            raise ValueError(f"Independent EFL reference in {key}")

    def replace(name, kind, _load):
        if (name, kind) == (MRL, MATERIAL):
            return name, bytes(mrl)
        if (name, kind) == PEL:
            return name, pel

    rebuilt = archive(path, replace, omit=discard)
    after = _catalogue(rebuilt)
    if set(after) != {key for key in before if key[0] not in discard}:
        raise ValueError("Unexpected District II ARC membership change")
    if after[MRL, MATERIAL][2]() != mrl:
        raise ValueError("District II texture remap lost on readback")
    _verify_generators(before, after)
    for key, (flags, packed, load) in after.items():
        if key not in (PEL, (MRL, MATERIAL)) and (flags, packed) != before[key][:2]:
            raise ValueError(f"Other member changed: {key}")
        if key[1] == MATERIAL:
            data = load()
            for i in range(unpack_from("<I", data, 12)[0]):
                start = unpack_from("<I", data, 20)[0] + 76 * i + 12
                name = data[start:start + 64].split(b"\0", 1)[0].decode("ascii")
                if name in omit or (key[0] == MRL and (name, TEXTURE) not in after):
                    raise ValueError(f"Unresolved material texture {name}")
    return rebuilt, len(omit), len(duplicate), saved + efl_bytes


def finish_enemy(path):
    """Called only on the temporary new overlay from frontier_package.stage_overlay."""
    path = Path(path).absolute()
    if (path.parts[-6:] != ("new", "romfs", "nativeNX", "arc", "enemy", "em115_00.arc")
            or not path.parents[5].name.startswith("tmp") or path.resolve() != path
            or path.stat().st_nlink != 1):
        raise ValueError("District II atlas edits require a private package staging file")
    raw = path.read_bytes()
    result, textures, generators, saved = _rewrite(path, raw)
    if not textures and not generators:
        return
    with NamedTemporaryFile(dir=path.parent, prefix=".em115-", delete=False) as tmp:
        tmp.write(result)
        tmp.flush()
        os.fsync(tmp.fileno())
    # The outer temporary package owns the scratch file on error.
    if Path(tmp.name).read_bytes() != result or path.read_bytes() != raw:
        raise ValueError("District II archive changed while staging")
    os.replace(tmp.name, path)
    print(f"Shared {textures} TEX and {generators} EFL files, {saved} decoded bytes saved.")
