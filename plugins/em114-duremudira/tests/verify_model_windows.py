"""Replay GU model draws with the SDK and optionally the Frontier equipment renderer."""
from pathlib import Path

from tenrou import members
from tenrou_replay import TenrouGame, boot, replay_parser
from verify_equipment_registry import install_fake_heap

DRAW = 0xA956D8
PUSH, POP = 0x87A7AC, 0x87B778


def verify(args):
    game = TenrouGame(args.elf.read_bytes())
    install_fake_heap(game)
    game.prepare({DRAW})
    boot(game, args.sdk, 0x9000000)
    if args.equipment:
        boot(game, args.equipment, 0x6000000)
    boot(game, args.plugin, 0x5000000)

    gen, ctx, params, node, rest = [game.alloc(n) for n in (560, 0x31000, 600, 640, 640)]
    calls = []

    def render(a, b, c, *_):
        assert (a, b, c) == (gen, ctx, 0x971)
        calls.append("draw")
        return 0x171

    def record(action):
        def check(c, *_):
            assert c == ctx
            calls.append(action)
            return 1

        return check

    # Count actual calls to the GU trampoline, without emulating a GPU.
    game.replace(game.trampolines[DRAW], render)
    game.replace(PUSH, record("push"))
    game.replace(POP, record("pop"))
    game.put(gen + 52, params)
    game.put(gen + 176, node)
    game.write(gen + 70, "B", 5)

    def check(scale, linked=0, *, hidden=False):
        calls.clear()
        game.put(node + 4, linked)
        game.write(node + 224, "3f", *scale)
        actual = game.run(DRAW, gen, ctx, 0x971)
        assert actual == (0 if hidden else 0x171)
        assert calls == (["push", "pop"] if hidden else ["push", "draw", "pop"]), calls

    effects = args.native / "arc/enemy/em114_00.arc"
    zero = (-0., 0., 0.)
    elements = windows = 0
    for name, kind, _, _, unpack in members(effects.read_bytes()):
        if kind != 0x6D5AE854 or not name.startswith("effect\\frontier_em114_00\\e"):
            continue
        raw = unpack()
        offset = raw.index(b"effect\\") - 80
        data = raw[offset:offset + 320]
        assert data[136:139] == b"FZF" and data[80:].startswith(b"effect\\frontier_em114_00\\m")
        game.cpu.mem_write(params, data)
        window = bool(data[139] & 16)
        elements += 1
        check((1., 1., 1.))
        check(zero, hidden=window)
        if window:
            windows += 1
            check(zero, rest)
            check((0., 1., 0.))

    assert (elements, windows) == (950, 244)
    game.cpu.mem_write(params + 80, b"effect\\frontier_em111_00\\m8\x00")
    game.write(params + 139, "B", 16)
    check(zero)
    game.cpu.mem_write(params + 80, b"effect\\frontier_em114_00\\m8\x00")
    game.cpu.mem_write(params + 136, b"ABC")
    check(zero)
    print(f"{elements} PELs, {windows} invisible windows. All pushes and pops balanced.")


if __name__ == "__main__":
    cli = replay_parser(__doc__, "native", "sdk", "plugin")
    cli.add_argument("--equipment", type=Path, help="Optional frontier_equipment.nro")
    verify(cli.parse_args())
