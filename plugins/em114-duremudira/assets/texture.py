"""Use PC HD as the reference mip of the 2x GU atlas. Keep GOB padding and alpha unchanged."""

from functools import lru_cache
from struct import unpack_from
import numpy as np


@lru_cache(None)
def address(width):
    # 32-bit pixels, 16 per GOB row, 8 rows per GOB.
    rows = min(16, 1 << (((width + 7) // 8 - 1).bit_length()))
    x = np.arange(width, dtype=np.int32)[None, :]
    y = x.T
    column = x // 16 * rows * 128 + (x % 16 // 8) * 64 + (x % 8 // 4) * 8 + x % 4
    line = (
        (y // (8 * rows) * ((width + 15) // 16) * rows + y // 8 % rows) * 128
        + (y % 8 // 2) * 16
        + (y % 2) * 4
    )
    return column + line


def unit(v):
    length = np.sqrt(np.sum(v * v, axis=-1, keepdims=True))
    assert np.min(length) > 0 and np.min(v[..., 2]) > 0
    return v / length


def project(tex, source, normal):
    assert tex[:4] == b"TEX\0" and tex[13] == 7
    assert unpack_from("<I", tex, 8)[0] == (1024 << 19) | (1024 << 6) | 11
    data = bytearray(tex)
    buf = np.frombuffer(data, "u1", offset=64).reshape(-1, 4)
    starts = unpack_from("<11I", tex, 20)

    def decode(p):
        rgb = p[..., :3].astype(np.float32)
        return unit(rgb - 127.5) if normal else rgb

    def write(level, current, target, mask):
        v = unit(target) * 127.5 + 127.5 if normal else target
        current[..., :3][mask] = np.minimum(255, np.floor(np.maximum(0, v[mask]) + 0.5)).astype("u1")
        buf[starts[level] // 4 + address(current.shape[0])] = current

    pc = np.frombuffer(source, "u1").reshape(512, 512, 4)
    reference = decode(pc)
    if not normal:
        rgb = pc[:, :, :3].astype(np.int32)
        reference = ((rgb * (768 - rgb.max(axis=-1, keepdims=True)) + 384) // 768).astype(np.float32)
    # Move each 2x2 block's base towards its actual 512x512 source sample.
    # Bounded correction preserves the detail gradients painted in Blender.
    middle = buf[starts[1] // 4 + address(512)]
    mask = (pc[:, :, 3] == 255) & (middle[:, :, 3] == 255)
    cap, gain = (0.12, 0.84) if normal else (11.0, 0.94)
    delta = (reference - decode(middle)).clip(-cap, cap) * gain
    top = buf[starts[0] // 4 + address(1024)]
    high = decode(top)
    high.reshape(512, 2, 512, 2, 3)[:] += delta[:, None, :, None, :]
    write(0, top, high, mask.repeat(2, 0).repeat(2, 1) & (top[:, :, 3] == 255))
    write(1, middle, reference, mask)

    for level in range(2, 11):
        current = buf[starts[level] // 4 + address(1024 >> level)]
        rgb = decode(middle)
        avg = (rgb[::2, ::2] + rgb[::2, 1::2] + rgb[1::2, ::2] + rgb[1::2, 1::2]) * 0.25
        write(level, current, avg, current[:, :, 3] == 255)
        middle = current
    assert data[3::4] == tex[3::4]
    return bytes(data)
