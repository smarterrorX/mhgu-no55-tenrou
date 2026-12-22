"""Specular response for the PC HD body only. Does not touch albedo or texture maps."""
from struct import pack_into, unpack_from

from frontier_quest import archive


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


def finish_body(path):
    found = []

    def apply(name, kind, unpack):
        if kind == 0x2749C8A8 and name == r"enemy\em114\em114_00\mod\em114_00":
            updated, slots = coat(unpack())
            found.append(slots)
            return name, updated

    data = archive(path, apply)
    if len(found) != 1:
        raise ValueError("Expected exactly one No.55 body MRL")
    path.write_bytes(data)
