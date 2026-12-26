"""Exercise GU's shop pose and the private resource filter with a loaded SDK and NRO."""
import math
import struct

from unicorn.arm_const import UC_ARM_REG_S0
from tenrou_replay import TenrouGame, boot, replay_parser
from verify_forge import SAVE, character_save, select_character, prepare
from verify_erosion import HOOKS

CENTERS = {16: (0., 90., -36.), 18: (-49., 142., -8.)}
NATIVE = (25., 40., 0., 0., -90., 0., -30., 0.)


def verify(args):
    hooks = HOOKS | {0x3078B8, 0x307F18}
    g, _, catalogue = prepare(args.elf.read_bytes(), args.sdk, args.native, hooks)
    TenrouGame.prepare(g, hooks)
    boot(g, args.plugin, 0x5000000)
    part, actor, pose, model = [g.alloc(x) for x in (5600, 10000, 64, 260)]
    g.put(part + 48, actor)
    g.put(part + 5132, pose)
    manager = g.get(0x1885B58)
    g.put(manager + 28, actor)
    g.put(actor + 5060, manager + 124)
    g.put(actor + 9120, part)
    g.put(part + 240, model)
    g.stub(g.trampolines[0x3078B8], lambda *_: 1)
    g.cpu.mem_write(pose, struct.pack("<8f", *NATIVE))

    # The original GU code calls ARM hard-float sinf and cosf.
    def trig(fn):
        def call(*_):
            val, = struct.unpack("<f", struct.pack("<I", g.cpu.reg_read(UC_ARM_REG_S0)))
            g.cpu.reg_write(UC_ARM_REG_S0, struct.unpack("<I", struct.pack("<f", fn(val)))[0])
            return 0
        return call

    for addr, fn in ((0x13EFDE8, math.sin), (0x13EFDF4, math.cos)):
        g.stub(addr, trig(fn))

    # The callback runs on the SDK part path after the controller sets
    # its wrist or back socket. Only the floating role may replace it.
    before = struct.pack("<8f", 0., -8., -45., 0., 0., 0., 0., 1.)
    positive = negative = 0
    for ident in (16716, 16718, 16736, 16738, 16756, 16758, 16711, 16717):
        kind, meta = catalogue[ident]
        g.files[SAVE] = character_save({}, equipment=ident)
        select_character(g, 0)
        for name in ("preview", "hunter", "remote", "lobby", "offhand", "old_model",
                     "suffix", "waiting", "absent", "reenter"):
            role = {"hunter": 0, "remote": 1, "lobby": 2}.get(name, 3)
            g.put(actor + 5064, role)
            offhand = name == "offhand"
            g.put(actor + 9120, 0 if offhand else part)
            g.put(actor + 9124, part if offhand else 0)
            g.put(part + 240, 0 if name == "absent" else model)
            current = 0 if name == "waiting" else pose
            g.put(part + 5132, current)
            path = meta["model"]
            if name == "old_model":
                path = catalogue[16718 if ident != 16718 else 16758][1]["model"]
            if name == "suffix":
                path += "_foreign"
            g.cpu.mem_write(model + 8, path.encode("ascii") + b"\0")
            g.cpu.mem_write(part + 64, before)
            g.run(0x3078B8, part, actor, kind)
            actual = bytes(g.cpu.mem_read(part + 64, 32))
            assert g.get(part + 5132) == current
            assert bytes(g.cpu.mem_read(pose, 32)) == struct.pack("<8f", *NATIVE)
            if kind in (16, 18) and name in ("preview", "reenter"):
                x, y, z, _, *rotation = struct.unpack("<8f", actual)
                assert (x, y, z) == CENTERS[kind], (ident, name, x, y, z)
                assert math.isclose(math.hypot(*rotation), 1., abs_tol=1e-5)
                positive += 1
            else:
                assert actual == before, (ident, name, actual)
                negative += 1
    assert (positive, negative) == (12, 68)
    print(f"GU viewer: {positive} centered models and {negative} unchanged controls")


if __name__ == "__main__":
    verify(replay_parser(__doc__, "native", "sdk", "plugin").parse_args())
