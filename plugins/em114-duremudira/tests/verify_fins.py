"""Replay GU's lance selector and the built dual blade update/retirement path."""
from pathlib import Path
import json
import math
import struct
from unicorn.arm_const import UC_ARM_REG_S1, UC_ARM_REG_S2, UC_ARM_REG_SP
from verify_erosion import fixture, replay_parser
from tenrou import read_member


def lance(g, actor):
    part = g.alloc(5600)
    g.put(part + 5104, 1)  # Native g01 in w03.json
    calls = []
    g.replace(0x30E274)
    g.replace(0x3090CC)
    g.replace(0x53AA70)
    g.replace(0x283060)
    g.replace(0x308210, lambda p, _, layer, bank:
              calls.append((layer, bank, g.get(g.cpu.reg_read(UC_ARM_REG_SP)))))
    for motion, frame, expect in ((5001, 0, 239), (5102, 0, 238), (5102, 19, 238),
                                  (5103, 3, 239), (5109, 0, 239), (5120, 39, 239),
                                  (5120, 40, 239), (5120, 40.5, 238), (5120, 41, 238),
                                  (5121, 23, 238), (5121, 24.5, 238), (5121, 25, 239)):
        g.replace(0x53A058, lambda *_: motion)
        g.write(actor + 1280, 'f', frame)
        g.run(0x30D9A0, part, actor)
        assert calls == [(3, 1, expect)], (motion, frame, calls)
        calls.clear()
    print('GU 30D9A0: idle, charge loop, finish, cancel and frame windows selected 238/239.')


def rotations(data):
    assert data[:8] == b'LMT\0C\0\2\0'
    tracks = {}
    for slot in range(2):
        offset, = struct.unpack_from('<I', data, 8 + slot*4)
        header, n, frames, loop = struct.unpack_from('<IIIi', data, offset)
        assert n == 2 and frames == 12 and loop == -1
        for idx in range(n):
            row = header + idx*36
            kind, usage, _, bone = data[row:row+4]
            length, start = struct.unpack_from('<II', data, row+8)
            assert (kind, usage, bone, length) == (6, 0, idx+2, frames*8)
            angles = []
            for i in range(frames):
                q, = struct.unpack_from('<Q', data, start+8*i)
                def component(shift):
                    n = (q >> shift) & 16383
                    return (n - 16384 if n > 8191 else n) / 4096
                x, y, z, w = (component(v) for v in (42, 28, 14, 0))
                assert x == z == 0 and abs(y*y + w*w - 1) < .001
                angles.append(math.degrees(2*math.atan2(y, w)))
            tracks[slot, bone] = angles
    return tracks


def run(args):
    g, actor, _, _, _, _, tick, _ = fixture(args, equipment=16711)
    lance(g, actor)
    g.write(actor + 5064, 'I', 0)
    g.write(g.get(actor + 5060) + 1236, 'B', 11)
    g.write(actor + 10057, 'B', 1)
    g.write(actor + 5078, 'h', 150)
    manager, vt, load = g.alloc(96), g.alloc(64), g.alloc(4)
    for address, value in ((0x2126A64, manager), (manager, vt), (vt+48, load)):
        g.put(address, value)
    retained, released, loaded, plays = [], [], [], []
    bank = 3844 + 4*15
    layer = 4*320

    def fetch(manager, kind, name, mode):
        assert g.string(name) == stem + '_fin' and kind == 0x2125210 and mode == 1
        loaded.append(motion)
        return motion

    def play(part, index, packed, *_):
        assert index == 4 and packed in (0xf00, 0xf01)
        def flt(reg):
            return struct.unpack('<f', struct.pack('<I', g.cpu.reg_read(reg)))[0]
        plays.append((part, packed, flt(UC_ARM_REG_S1), flt(UC_ARM_REG_S2)))
        g.write(part + layer + 1204, 'H', packed)
        g.write(part + layer + 1280, 'f', 0.)

    g.replace(load, fetch)
    g.replace(0x887648, lambda ref, *_: retained.append(ref))
    g.replace(0x887660, lambda ref, *_: released.append(ref))
    g.replace(0x954640, play)
    records = []
    for item, limit in ((16711, 12), (16751, 15)):
        stem = rf'weapon\frontier\no55\t{item}'
        arc = args.native / f'arc/frontier/no55/t{item}.arc'
        data = read_member(arc, stem + '_fin', 0x76820D81)
        curves = rotations(data)
        for bone in (2, 3):
            opening = curves[1, bone]
            assert opening == curves[0, bone][::-1]
            assert abs(opening[0]) < .05 and abs(opening[-1] - limit*(1 if bone == 3 else -1)) < .05
            assert all(abs(v) < abs(w) for v, w in zip(opening, opening[1:]))
        motion = g.alloc(160)
        g.put(motion+80, 1)
        g.cpu.mem_write(motion+8, (stem+'_fin').encode()+b'\0')
        parts = [g.alloc(5600), g.alloc(5600)]
        for side, part in enumerate(parts):
            model = g.alloc(160)
            g.cpu.mem_write(model+8, (stem+('_off' if side else '')).encode()+b'\0')
            g.put(part+240, model)
            g.put(part+48, actor)
            g.put(actor+9120+4*side, part)
            g.put(part+1188, 4)
            for layer_index in range(5):
                g.write(part+layer_index*320+1204, 'H', 0xffff)
        before = len(plays)
        tick(1)
        assert len(plays) == before
        g.put(parts[0]+5088, (1 << 24) | 2)
        # A failed load owns a temporary reference but must not bind a bank.
        g.put(motion+80, 0x10)
        tick(1)
        assert len(plays) == before and not any(g.get(p+bank) for p in parts)
        assert loaded.count(motion) == released.count(motion) == 2
        assert motion not in retained
        g.put(motion+80, 1)
        tick(1)
        tick(1)
        assert len(plays) == before+2 and [c[:2] for c in plays[-2:]] == [(p, 0xf01) for p in parts], plays
        # The two hands may have sampled different points before interrupt.
        samples = (4., 8.5)
        for p, sample in zip(parts, samples):
            assert g.get(p+bank) == motion and g.get(p+1188) == 5
            g.write(p+layer+1280, 'f', sample)
        g.write(actor+10057, 'B', 0)
        tick(1)
        # The SDK passes the initial frame in S1 and the playback rate in S2.
        assert len(plays) == before+4
        assert plays[-2:] == [(p, 0xf00, 11.-f, 1.) for p, f in zip(parts, samples)], plays
        g.write(actor+10057, 'B', 1)
        tick(1)
        g.write(actor+5078, 'h', 0)
        tick(1)
        assert len(plays) == before+8 and all(c[1] == 0xf00 for c in plays[-2:])
        g.write(actor+5078, 'h', 150)
        g.put(parts[0]+5088, (1 << 25) | 2)
        tick(1)
        assert len(plays) == before+8
        for p in parts:
            # GU 95745C reads the bank nibble from +1204. It requests a stop
            # at +1206, leaving the actual key for the next animation update.
            # Keep a different bank live to catch accidental cross-layer stops.
            other = p + 3*320
            g.write(other+1204, 'HH', 0x0307, 1)
            assert g.half(p+layer+1204) == 0xf00
            g.write(p+layer+1206, 'H', 0)
            g.run(0x957400, p, 0, 15)
            assert not g.get(p+bank)
            assert g.half(p+layer+1206) == 2
            assert (g.half(other+1204), g.half(other+1206)) == (0x0307, 1)
            assert all(g.half(p+320*i+1204) == 0xffff for i in range(3))
        assert loaded.count(motion) == 4 and retained.count(motion) == 2
        assert released.count(motion) == 6, released
        records.append(dict(item=item, degrees=curves[1, 3], motion_bytes=len(data), per_hand_plays=4))
        print(item, 'peak', round(curves[1, 3][-1], 3), 'degrees, both hands, interrupted close, faint and release.')
    if args.output:
        args.output.write_text(json.dumps(records, indent=2)+'\n', encoding='utf8')


if __name__ == '__main__':
    cli = replay_parser(__doc__, 'native', 'sdk', 'plugin')
    cli.add_argument('--output', type=Path)
    run(cli.parse_args())
