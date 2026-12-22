"""MOT 138 on GU. Use GU's launch action and real target/collision checks."""
from math import isclose
from struct import unpack

from tenrou import strikes
from tenrou_replay import contact_parser
from verify_toxin import load


def run(args):
    from unicorn.arm_const import UC_ARM_REG_S0
    receive, g, h, _ = load(args, False)
    rows, hit, enemy = strikes(args.native), receive.hit, receive.enemy
    assert [i for i, row in enumerate(rows) if row[25] in (21, 43)] == [21, 44]
    vtable = g.get(h)
    for off in (140, 148, 1848):
        g.put(vtable + off, g.get(vtable + 152))
    joint, point = g.alloc(64), g.alloc(4)
    g.stub(point, lambda *_: joint)
    g.put(vtable + 212, point)
    for pc in (0x281998, 0x282FD8, 0x2A25A8, 0x27C6F8):
        g.replace(pc)
    # No renderer or input. Both fixed-angle sin/cos imports use yaw 0.
    g.replace(0x13EFDE8, lambda *_: g.cpu.reg_write(UC_ARM_REG_S0, 0) or 0)
    g.replace(0x13EFDF4, lambda *_: g.cpu.reg_write(UC_ARM_REG_S0, 0x3f800000) or 0)
    manager, shape, table, group, item, find, record = (
        g.alloc(n) for n in (11000, 128, 80, 12, 4, 4, 32)
    )
    g.put(shape, table)
    g.put(table + 68, find)
    g.stub(find, lambda ptr, i, *_: group if ptr == shape and i == 43 else 0)
    g.write(group + 4, "II", 1, item)
    g.put(item, item)
    g.cpu.mem_write(record, rows[44])
    g.write(manager + 8240, "B3x4f", 1, 2000, 0, 0, 0)

    def eligible():
        assert g.run(0x169878, hit, h) == 1
        return g.run(0x2A680C, h) == 0

    def volley(x, y):
        g.write(manager + 28, "B3x7f", 2, 40, x, y, 0, x, y+80, 0)
        g.write(h + 12768, "B", 0)
        if eligible():
            g.run(0x16BB38, manager, hit, h)
        return g.cpu.mem_read(h+12768, 1)[0] != 0

    for kind in (0, 1):
        receive(rows[21], None, damage_only=True)
        slot = 6 + kind
        g.write(h + 9478, "H2xH", 64, slot)
        g.run(0x2BB164, h, kind)
        x, y, z, _, _, gravity = unpack("<6f", g.cpu.mem_read(h + 4112, 24))
        assert x == 0 and abs(z) == 5 and isclose(gravity, -1/11, abs_tol=1e-6)
        assert isclose(y + gravity/4, 12, abs_tol=1e-6)
        assert g.run(0x2A680C, h) == 1
        g.run(0x168BE8, hit, 1, enemy, record, shape, rows[44][25], 0, 2)
        assert eligible()
        assert g.run(0x2A680C, h) == 1
        for addr, fmt, value in [
            (h+11072, "f", 1), (h+5, "B", 2), (h+9482, "H", 9),
            (h+9488, "I", 1 << 30), (hit+12, "I", enemy+4), (hit+136, "I", 42),
            (hit+56, "H", 90), (hit+58, "B", 46),
        ]:
            old = bytes(g.cpu.mem_read(addr, 4))
            g.write(addr, fmt, value)
            assert not eligible(), (addr, fmt, value)
            g.cpu.mem_write(addr, old)
        assert not volley(2100, 650)
        assert not volley(1900, 900)
        assert volley(1350, 650)
        assert g.cpu.mem_read(h + 12822, 1)[0] == 2 and g.half(h+12828) > 0
        assert not eligible()
    print("Both directions, 16 exclusion checks, 4 misses and 2 hits through GU 16BB38/178B00.")


if __name__ == "__main__":
    run(contact_parser(__doc__).parse_args())
