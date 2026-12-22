"""Validate a GU STQR bank and its external Switch Opus streams."""

from struct import unpack_from


def check_music(native, bank, streams, loop):
    assert bank.startswith(b"STQR\x08\0\0\0")
    count, requests = unpack_from("<II", bank, 8)
    waves, entries = unpack_from("<II", bank, 32)
    assert count == len(streams)
    if count == 1:
        assert requests == 1 and unpack_from("<H", bank, entries) == (1,)
        assert unpack_from("<I", bank, entries + 92) == (0,)
    for i, name in enumerate(streams):
        pos, size, samples, channels, rate, start, end, kind = unpack_from("<8I", bank, waves + i * 36)
        assert bank[pos:].split(b"\0", 1)[0].decode("ascii").replace("\\", "/") == name
        assert (channels, rate, kind) == (2, 48000, 0x15542770)
        assert (start, end) == loop and end <= samples
        data = (native / f"{name}.opus").read_bytes()
        assert len(data) == size
        assert unpack_from("<5I", data) == (samples, channels, start, end, 248)
        assert unpack_from("<I", data, 48) == (0x80000001,)
        assert unpack_from("<2I", data, 80) == (0x80000004, size - 88)
        assert (size - 88) % 248 == 0 and (size - 88) // 248 * 960 >= samples
        assert all(unpack_from(">I", data, p) == (240,) for p in range(88, size, 248))
