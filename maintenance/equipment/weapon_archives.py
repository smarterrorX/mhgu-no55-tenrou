"""Partition one reviewed DLC archive using its stock mip levels."""
import hashlib
import mmap
from pathlib import Path
import struct
import zlib

TEX, MRL, MOD = 0x241F5DEB, 0x2749C8A8, 0x58A15856
ROW = struct.Struct('<64sIIII')
COMMON = Path('arc/frontier/magnet_spike.arc')
DLC_HASH = 'e64c8926fbef5daafb0c67e1b12bb28949e6b1fe633ecdd97a5755803c02d1fe'

# Two weapons share textures and must use the same archive.
BY_ID = {4176: 4176, 4194: 4194, 4197: 4197, 4198: 4198, 4199: 4199, 4203: 4194}
EXPECTED = {
    "arc/frontier/magnet_spike.arc": "2e78040c1cc4860475f2cd5b98f32aa2401e10afe46b73db941bae11d93e2704",
    "arc/no55_ms/ms4176.arc": "64bd373518db914e4a7e3e20976b3b76cafb0cc4d64bbbc260d25671ea0f86f2",
    "arc/no55_ms/ms4194.arc": "36a6653b687dc6036dcacd7fe8078d5fd883e709f0d220fa200e6982148eedc5",
    "arc/no55_ms/ms4197.arc": "b0e9d545bee24ff44b4960f4604a18a9ff84360b58e76a73753aa79cc04e3b51",
    "arc/no55_ms/ms4198.arc": "95a0e4015c874fabda64a6fea174c1d238e9f725cfbf2fce01befd1aa3911e2c",
    "arc/no55_ms/ms4199.arc": "70dd4c60850b2bc70b10c87ebf375a7d94e9ae2ccee731b2f4eaccfa235e3714",
}


def sha(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def directory(src):
    magic, version, count = struct.unpack_from('<4sHH', src)
    assert magic == b'ARC\0' and version == 17
    records = {}
    for i in range(count):
        raw, kind, length, flags, offset = ROW.unpack_from(src, 12 + ROW.size*i)
        key = (raw.split(b'\0', 1)[0].decode('ascii'), kind)
        assert offset+length <= len(src) and key not in records
        records[key]=(raw, kind, length, flags, offset)
    return records


def unpack(src, row):
    _, _, length, flags, offset = row
    raw=zlib.decompress(src[offset:offset+length])
    assert len(raw)==flags & 0x1fffffff
    return raw


def dependencies(src, records):
    # Same MRL layout as super-wzk/mhgu-mods tools/package_release.py: texture_fields.
    for (name,kind),row in records.items():
        if kind!=MRL:
            continue
        raw=unpack(src,row)
        count, _, start = struct.unpack_from('<3I',raw,12)
        deps={(name,kind),(name,MOD)}
        for i in range(count):
            pos=start+12+i*76
            assert pos+64<=len(raw)
            deps.add((raw[pos:pos+64].split(b'\0',1)[0].decode('ascii'), TEX))
        assert deps <= records.keys()
        yield deps


def volume(records, keys):
    return sum(records[key][3]&0x1fffffff for key in keys)


def partition(src, records):
    groups=[]
    for keys in dependencies(src,records):
        # Connected components keep shared textures, even across apparently unrelated IDs.
        for previous in groups[:]:
            if not previous.isdisjoint(keys):
                groups.remove(previous)
                keys |= previous
        groups.append(keys)
    return [g for g in groups if volume(records,g)>5_000_000]


def trim_texture(data, limit=1024):
    # This exact DLC stores square RGBA8 textures and a complete mip chain.
    # Reuse the original lower levels, including their block layout and padding.
    packed, fmt, size = struct.unpack_from('<III', data, 8)
    width, height, levels = (packed >> 6) & 8191, packed >> 19, packed & 63
    if max(width, height) <= limit:
        return data
    assert data[:4] == b'TEX\0' and fmt == 0x10701
    assert width == height == 1 << (levels-1) and len(data) == 20 + 4*levels + size
    offsets = struct.unpack_from('<'+'I'*levels, data, 20)
    count = limit.bit_length()
    retained = offsets[-count:]
    cut = retained[0]
    assert 0 < cut < size
    dimensions = count | (limit << 6) | (limit << 19)
    return (data[:8] + struct.pack('<III', dimensions, fmt, size-cut)
            + struct.pack('<'+'I'*count, *(x-cut for x in retained))
            + data[20+4*levels+cut:])


def emit(src, records, keys, destination):
    start = (12 + len(keys)*ROW.size + 0x7fff) & ~0x7fff
    destination.parent.mkdir(parents=True, exist_ok=True)
    with destination.open('xb') as stream:
        stream.write(src[:6]+struct.pack('<H', len(keys))+src[8:12])
        tail = start
        for key, row in records.items():
            if key not in keys:
                continue
            name, kind, length, flags, offset = row
            payload = src[offset:offset+length]
            if kind == TEX:
                original = unpack(src, row)
                mip = trim_texture(original)
                if mip is not original:
                    flags = (flags & 0xe0000000) | len(mip)
                    payload = zlib.compress(mip, 6)
            stream.write(ROW.pack(name, kind, len(payload), flags, tail))
            cursor = stream.tell()
            stream.seek(tail)
            stream.write(payload)
            tail += len(payload)
            stream.seek(cursor)
    return sha(destination)


def path_for(weapon):
    return f'arc/no55_ms/ms{BY_ID[weapon]}'


def build(path, dest, data):
    """Called after validating source definitions. Only write to a new staging tree."""
    if not __debug__ or path.resolve() != path or sha(path) != DLC_HASH:
        raise ValueError("Expected the reviewed W16 archive and standard Python checks")
    with path.open('rb') as stream, mmap.mmap(stream.fileno(), 0, access=mmap.ACCESS_READ) as src:
        records = directory(src)
        packs = {}
        found = set()
        for keys in partition(src, records):
            ids = {r['id'] for r in data['equipments'] if (r.get('model'), MOD) in keys}
            name, = {path_for(i) for i in ids}
            assert name+'.arc' not in packs
            packs[name+'.arc'] = keys
            found.update(ids)
        assert found == set(BY_ID)
        packs[COMMON.as_posix()] = set(records) - set.union(*packs.values())
        assert sum(map(len, packs.values())) == len(records)
        assert packs.keys() == EXPECTED.keys()
        for group in dependencies(src, records):
            assert sum(group <= keys for keys in packs.values()) == 1
        for name, keys in packs.items():
            entry = emit(src, records, keys, dest/name)
            if entry != EXPECTED[name]:
                raise ValueError("Unexpected partition content in "+name)
