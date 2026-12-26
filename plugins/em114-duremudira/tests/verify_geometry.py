"""Expand packaged beams and stationary tail debris using the SDK and GU allocator."""
import re
from pathlib import Path
from math import cos, dist, pi, sin
from struct import pack, unpack_from

from tenrou import members, u32
from tenrou_replay import contact_parser
from gu_replay import MANAGER, StrictGame
from verify_equipment_registry import find_service, install_fake_heap

BEAMS = (38, 39, 41)


def assets(native):
    arc = native / "arc/enemy/em114_00.arc"
    data = {kind: load() for _, kind, _, _, load in members(arc.read_bytes())
            if kind in (0x70BB64BA, 0x5653C1B0)}
    hde, hts = data[0x70BB64BA], data[0x5653C1B0]
    for i in range(21):
        group = hde[16 + 32 * i + 25]
        count = u32(hts, 16 + 8 * group)
        assert 0 < count <= 60, (i, count)
    result = {}
    assert len(hde) == 16 + 32 * u32(hde, 8)
    owners = hde[16 + 25::32]
    for i in (*BEAMS, 49):
        row = hde[16 + 32 * i:48 + 32 * i]
        # align_volumes filters by actor and HTS group, including when
        # the SDK cannot move the ray. Never reshape an unrelated hit.
        assert row[25] == i - 1 and owners.count(row[25]) == 1, (i, row[25])
        count, start = unpack_from("<II", hts, 16 + 8 * row[25])
        assert count == 1
        shape = hts[start:start + 48]
        assert unpack_from("<3H", shape) == ((0xffff, 0xffff, 0) if i == 49 else (0xfffe, 0xffff, 1))
        assert unpack_from("<f", shape, 12) == (400.,)
        if i != 49:
            assert unpack_from("<7f", shape, 16) == (0., 0., 200., 0., 0., 0., 3800.)
        result[i] = row, shape
    # 1015FEE0 and 1021EF90 launch row 32 at two different offsets.
    # Row 27 shares the same sphere. It must keep the authored 400 radius.
    assert [i for i, group in enumerate(owners) if group == 27] == [27, 32]
    count, start = unpack_from("<II", hts, 16 + 8 * 27)
    assert count == 1
    shape = hts[start:start + 48]
    assert unpack_from("<3H6xf", shape) == (0xffff, 0xffff, 0, 400.)
    for i in (27, 32):
        result[i] = hde[16 + 32 * i:48 + 32 * i], shape
    return result


def replay(args):
    beams = assets(args.native)
    g = StrictGame(args.elf.read_bytes())
    install_fake_heap(g)
    g.inline_hooks = g.inline_hooks | {0x16B15C}
    exports = g.load(args.sdk, 0x6000000)
    for name in ("forge_onLoad", "forge_onInit"):
        g.run(exports[name], MANAGER)
    service = find_service(g, b"mhgu::MonsterWorldV1", b"MWD1")
    world = g.get(service)
    create, cancel = unpack_from("<II", g.cpu.mem_read(world, 8))

    def write(addr, fmt, *values):
        g.cpu.mem_write(addr, pack("<" + fmt, *values))

    manager, owner, status, roster = (g.alloc(n) for n in (10400, 48000, 26000, 64))
    g.put(0x1857830, manager)
    g.put(owner + 5160, status)
    g.put(status + 880, 1000)
    write(status + 900, "f", 1.)
    write(owner + 29728, "B", 1)
    g.put(0x1851FE0, roster)
    g.put(roster + 28, owner)
    hts, header, groups, group, shapes, shape, methods = (
        g.alloc(n) for n in (128, 16, 256, 12, 4, 48, 80)
    )
    g.put(hts, methods)
    g.put(methods + 64, 0x16A4D8)
    g.put(methods + 68, 0x16A4E4)
    g.put(hts + 100, header)
    g.put(hts + 104, groups)
    g.put(header + 8, 49)
    g.put(group + 4, 1)
    g.put(group + 8, shapes)
    g.put(shapes, shape)
    cfg, arg, noop, vt, dti, desc = (g.alloc(n) for n in (32, 32, 4, 2048, 4, 20))
    g.put(owner, vt)
    g.put(vt + 20, dti)
    g.put(desc + 4, g.get(0x1898674))
    g.stub(dti, lambda *_: desc)
    for off in (148, 152, 360, 432, 436, 440, 520, 528, 548, 624, 1704):
        g.put(vt + off, noop)
    for pc in (noop, 0x16ABAC, 0x887648, 0x887660):
        g.stub(pc, lambda *_: 0)
    g.stub(0x13EFDC4, lambda dst, n, *_: g.cpu.mem_write(dst, bytes(n)) or dst)
    g.stub(0x70FFC, lambda *_: cfg)
    g.stub(0x7105C, lambda *_: hts)

    origin = (518., 195., -673.)
    checks = 0
    source = (Path(__file__).resolve().parents[1] / "src/frost/terrain.rs").read_text(encoding="utf8")
    scale = float(re.search(r"const TAIL_DEBRIS_SCALE: f32 = ([0-9.]+);", source)[1])
    assert "contact(ctx, ATTACK_SDT_28, q, dir, TAIL_DEBRIS_SCALE)" in source
    debris = {row: beams.pop(row) for row in (27, 32)}
    swept = beams.pop(49)
    for row, (record, geometry) in beams.items():
        g.put(groups + 4 * record[25], group)
        g.cpu.mem_write(shape, geometry)
        g.cpu.mem_write(cfg, record)
        radius, near, far = (unpack_from("<f", geometry, i)[0] for i in (12, 24, 40))
        for yaw in range(0, 65536, 2048):
            write(arg, "HH3ffffI", row, yaw, *origin, 1., 0., 0., 0)
            shot = g.run(create, owner, arg)
            assert shot, (row, yaw)
            g.put(manager + 8224, 0)
            g.put(manager + 10288, 0)
            g.run(g.hooks[0x16ABAC], manager)
            contact = g.get(manager + 8224)
            assert contact and not g.get(contact + 44)
            write(contact + 6, "B", 255)
            assert g.run(g.hooks[0x1696FC], contact) == 1
            shape_type, r, *ends = unpack_from("<B3x7f", g.cpu.mem_read(manager + 8240, 32))
            assert shape_type == 2 and r == radius
            theta = yaw * pi / 32768.
            for delta, actual in ((near, ends[:3]), (far, ends[3:])):
                expect = (origin[0] + delta * sin(theta), origin[1], origin[2] + delta * cos(theta))
                assert dist(expect, actual) < 1., (yaw, actual, expect)
            g.run(cancel, owner, shot)
            checks += 1
    # Use the exact endpoints the content callback submits through
    # MonsterWorldV1.world.keep and .swept. No old leg, extra sweep or fresh hit serial.
    keep = g.get(world + 8)
    move = g.get(g.get(service + 16))
    record, geometry = swept
    g.put(groups + 4 * record[25], group)
    g.cpu.mem_write(shape, geometry)
    g.cpu.mem_write(cfg, record)
    write(arg, "HH3ffffI", 49, 0, *origin, 1., 0., 0., 0)
    shot = g.run(create, owner, arg)
    assert shot
    serial = None
    for n in range(97):
        theta = n * pi / 16
        def endpoint(length):
            return (origin[0] + n + length * sin(theta), origin[1], origin[2] + length * cos(theta))
        start = endpoint(0.)
        # Before the No.55 width correction, the SDK emits a full-size
        # sphere when the axis collapses on 145/146's last source tick.
        end = start if n == 96 else endpoint(760. * min(n // 2 + 1, 5))
        write(arg, "3f", *start)
        g.run(keep, owner, shot, arg)
        write(arg, "3f", *end)
        assert g.run(move, owner, shot, arg)
        g.put(manager + 8224, 0)
        g.put(manager + 10288, 0)
        g.run(g.hooks[0x16ABAC], manager)
        hit = g.get(manager + 8224)
        assert hit and not g.get(hit + 44)
        if serial is None:
            serial = g.half(hit + 52)
        assert g.half(hit + 52) == serial
        write(hit + 6, "B", 255)
        assert g.run(g.hooks[0x1696FC], hit) == 1
        tag, r, *ends = unpack_from("<B3x7f", g.cpu.mem_read(manager + 8240, 32))
        assert (tag, r) == (1 if n == 96 else 2, 400.), (n, tag, r)
        assert dist(ends[:3], start) < .01 and dist(ends[3:], end) < .01, (n, ends, start, end)
    g.run(cancel, owner, shot)
    for row, (record, geometry) in debris.items():
        g.put(groups + 4 * record[25], group)
        g.cpu.mem_write(shape, geometry)
        g.cpu.mem_write(cfg, record)
        for offset in (-500, -1000):
            for yaw in range(0, 65536, 4096):
                target = (origin[0], origin[1], origin[2] + offset)
                write(arg, "HH3ffffI", row, yaw, *target, scale if row == 32 else 1., 0., 0., 0)
                shot = g.run(create, owner, arg)
                assert shot, (row, yaw)
                g.put(manager + 8224, 0)
                g.put(manager + 10288, 0)
                g.run(g.hooks[0x16ABAC], manager)
                hit = g.get(manager + 8224)
                assert hit and not g.get(hit + 44)
                write(hit + 6, "B", 255)
                assert g.run(g.hooks[0x1696FC], hit) == 1
                tag, r, *center = unpack_from("<B3x4f", g.cpu.mem_read(manager + 8240, 20))
                assert (tag, r) == (1, 376. if row == 32 else 400.), (row, yaw, r)
                assert dist(center, target) < .01
                g.run(cancel, owner, shot)
    print("64 debris checks at two offsets. SDT 28 radius 376, SDT 17 unchanged at 400.")
    print(f"{checks} static directions and 96 swept poses + 1 collapse, one serial, one shape per pass.")


if __name__ == "__main__":
    replay(contact_parser(__doc__).parse_args())
