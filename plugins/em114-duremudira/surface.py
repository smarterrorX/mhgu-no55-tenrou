"""Finish the lit HD body. The optional Blender pass never edits motion or combat records."""

import os
from pathlib import Path
import subprocess
import tempfile
from struct import pack_into, unpack_from

from frontier_quest import archive, members


# Only the authored 1024² planes have a removable mip. Keep the close-up
# scales, head, paws, crest and both alpha cutouts. Source masks stay 1:1.
HD_PLANES = frozenset((0, 9, 12, 13, 15, 16, 21, 24, 27))
NATIVE_PLANES = {i for i in range(30) if i % 3 != 2} - HD_PLANES


def native_grid(tex):
    """Reuse the PC-referenced level and its mip tail without resampling."""
    if tex[:4] != b"TEX\0" or tex[12:16] != bytes((1, 7, 1, 0)):
        raise ValueError("Expected a single RGBA8 No.55 atlas")
    size, = unpack_from("<I", tex, 8)
    length, *offsets = unpack_from("<12I", tex, 16)
    if (size != (1024 << 19 | 1024 << 6 | 11) or len(tex) != 64 + length
            or offsets[:2] != [0, 4 * 1024**2]
            or any(a >= b or a % 512 for a, b in zip(offsets, offsets[1:] + [length]))):
        raise ValueError("Unexpected No.55 top level or mip layout")
    skip = offsets[1]
    header = bytearray(tex[:60])
    pack_into("<I", header, 8, 512 << 19 | 512 << 6 | 10)
    pack_into("<11I", header, 16, length - skip, *(v - skip for v in offsets[1:]))
    return bytes(header) + tex[64 + skip:]


def coat(data):
    if data[:3] != b"MRL" or unpack_from("<I", data, 8)[0] != 33:
        raise ValueError("Expected the 33-material HD No.55 body")
    row_base, = unpack_from("<I", data, 24)
    out = bytearray(data)
    touched = []
    for index in range(33):
        row = unpack_from("<15I", data, row_base + 60 * index)
        for command in range(row[6] & 4095):
            kind, offset, semantic = unpack_from("<3I", data, row[13] + 12 * command)
            if kind & 15 != 1 or semantic != 0x6C801214:
                continue
            at = row[13] + offset + 16
            rgb = unpack_from("<3f", data, at)
            if not any(rgb):
                continue
            if not all(abs(v - 0.2) < 1e-6 for v in rgb):
                raise ValueError(f"Unexpected skin specular response for slot {index}")
            pack_into("<3f", out, at, *([0.214] * 3))
            touched.append(index)
    if len(set(touched)) != 19 or len(touched) != 19:
        raise ValueError("Expected exactly 19 lit body materials")
    return bytes(out), touched


def hunter_mix(data):
    """Only No.55's one-note common01 bank. Keep source PCM and pitch unchanged."""
    name = br"sound\se\em\em114_00\hunter\w141"
    at = 32 + len(name) + 1
    if (data[:4] != b"SBKR" or len(data) != at + 80 or unpack_from("<I", data, 12) != (1,)
            or data[32:at] != name + b"\0" or data[at + 9] != 42):
        raise ValueError("Unexpected em167 hunter cue 35")
    # The GU thunder mix masks the first puffs at the original gain.
    out = bytearray(data)
    out[at + 9] = 54
    return bytes(out)


def finish_body(path):
    found = []
    cues = []

    def apply(name, kind, unpack):
        if kind == 0x15D782FB and name == r"sound\se\em\em114_00\hunter":
            cues.append(name)
            return name, hunter_mix(unpack())
        if kind == 0x2749C8A8 and name == r"enemy\em114\em114_00\mod\em114_00":
            updated, slots = coat(unpack())
            found.append(slots)
            return name, updated

    data = archive(path, apply)
    if len(found) != 1 or len(cues) != 1:
        raise ValueError("Expected one No.55 body MRL and one hunter bank")
    path.write_bytes(data)


def build_hd(package):
    """Keep source atlases and the second authoring pass private to this build."""
    blender = os.getenv("DUREMUDIRA_BLENDER")
    if not blender:
        return package(finish_body)
    with tempfile.TemporaryDirectory(prefix="no55-") as directory:
        old = os.environ.get("DUREMUDIRA_REFERENCE")
        os.environ["DUREMUDIRA_REFERENCE"] = directory
        try:
            return package(lambda path: detail(path, Path(directory), blender))
        finally:
            if old is None:
                del os.environ["DUREMUDIRA_REFERENCE"]
            else:
                os.environ["DUREMUDIRA_REFERENCE"] = old


def detail(path, root, blender):
    finish_body(path)
    body = (r"enemy\em114\em114_00\mod\em114_00", 0x58A15856)
    files = {body: root / "body.mod"}
    files.update({
        (rf"enemy\em114\em114_00\tex\em114_00_{i:02}", 0x241F5DEB): root / f"{i:02}.tex"
        for i in range(27) if i % 3 != 2
    })
    pending = files.copy()
    for name, kind, _, _, unpack in members(path.read_bytes()):
        part = pending.pop((name, kind), None)
        if part:
            part.write_bytes(unpack())
    if pending:
        raise ValueError("Missing HD member")
    environment = dict(os.environ, PYTHONDONTWRITEBYTECODE="1")
    environment.pop("PYTHONHOME", None)
    environment.pop("PYTHONPATH", None)
    subprocess.run([blender, "--background", "--factory-startup", "--disable-autoexec",
                    "--threads", "2", "--python-exit-code", "1", "--python",
                    Path(__file__).resolve().parent / "assets/mesh.py", "--", root],
                   env=environment, check=True)

    compact = os.getenv("DUREMUDIRA_FULL_ATLAS") != "1"
    pending = {rf"enemy\em114\em114_00\tex\em114_00_{i:02}" for i in NATIVE_PLANES} if compact else set()

    def replace(name, kind, unpack):
        part = files.get((name, kind))
        if kind == 0x241F5DEB and name in pending:
            pending.remove(name)
            raw = part.with_suffix(".refined").read_bytes() if part else unpack()
            return name, native_grid(raw)
        if part:
            return name, part.with_suffix(".refined").read_bytes()

    data = archive(path, replace, level=8)
    if pending:
        raise ValueError(f"Missing No.55 planes: {sorted(pending)}")
    path.write_bytes(data)
