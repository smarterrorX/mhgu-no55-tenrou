"""Observe the No.55 intro NRO in GU's in-memory ARM harness.

The motion cursor and collision query result are controlled inputs. Native
sequence handling, BF178, BC8B0, timer/gate checks and the plugin are live.
No game installation, network peer, renderer or editable save is used.
"""

from hashlib import sha256
import json
from pathlib import Path
from struct import unpack

from unicorn import arm_const as arm
from tenrou_replay import TenrouGame, replay_parser
from gu_replay import SDK_NRO
from verify_identity import initialize_ailments, observe_monster_audio


def replay(native, sdk, plugin, elf, *, visible, relay=None, approach=False):
    game = TenrouGame(elf)
    actor = game.spawn(native, 11010015, sdk, plugin, {0x50B64, 0xADB3C, 0x76154})
    status = game.get(actor + 5160)
    cpu, write, stub = game.cpu, game.write, game.replace
    scene = game.get(0x188CA48)
    clock = game.get(0x2126764) + 104
    clips, opens, contacts = [], [], []

    def pos():
        return unpack("<3f", cpu.mem_read(status + 64, 12))

    def play(_, clip, *_rest):
        clips.append(clip)
        write(actor + 1204, "HB", clip, 0)
        game.put(actor + 1280, cpu.reg_read(arm.UC_ARM_REG_S1))

    def terrain(*_):
        contacts.append(pos())
        cpu.reg_write(arm.UC_ARM_REG_S0, 0)

    def body(_, channel, row, *_rest):
        opens.append((channel, row, pos()[1]))
        return 0  # Observe the request boundary, not the eventual hunter contact.

    for pc in (0xC46C8, 0xBCAA0, 0x194E8, 0x31B16C, 0x887648, 0x887660,
               0x53A0F8, 0x53A154, 0x16ABAC, game.trampolines[0xADB3C],
               0x32A400, 0x19384, 0x4DF890, 0x27C8F8, 0x274CE4):
        stub(pc)
    stub(0xAFF40, play)
    stub(0x49B4C, terrain)
    stub(0x7DC2C, body)
    observe_monster_audio(game, actor)
    write(status + 416, "2B", 1, 0)
    game.put(status + 424, 1)
    write(status + 564, "B", 255)
    write(actor + 29728, "B", 1)
    write(actor + 4180, "B", 1)
    write(scene + 73, "B", int(visible))
    write(status + 880, "2I", 30000, 30000)
    write(status + 64, "3f", -114., 10000., -257.)
    write(status + 1460, "f", 0.)
    write(actor + 28, "f", 1.)
    write(actor + 5164, "f", 1.)
    game.put(0x21270E0, game.alloc(64))
    initialize_ailments(game, actor)
    # Start from the accepted intro. Action selection is a separate host test.
    write(actor + 29664, "2B", 3, 149)

    def tick(raw, height, *, end=False, dt=1., enter=False):
        if enter:
            write(status + 417, "B", 0)
        write(clock, "f", dt)
        write(actor + 1206, "B", 4 if end else 0)
        write(actor + 1280, "f", raw)
        game.run(0xADB3C, actor)
        assert tuple(cpu.mem_read(actor + 29664, 2)) == (3, 149)
        assert pos() == (-114., height, -257.), (raw, pos(), clips, opens)
        assert game.half(status + 84) == 0xC000, (game.half(status + 84), clips, game.logs[-4:])

    if relay:
        from monster_network import MonsterLink
        target, vt, is_live, dti = [game.alloc(n) for n in (16000, 256, 4, 4)]
        game.put(0x1885B58, game.alloc(40100))
        game.put(target, vt)
        game.put(vt + 136, is_live)
        game.put(vt + 20, dti)
        stub(is_live, lambda *_: 1)
        stub(dti, lambda *_: 0x1886BB8)
        write(target + 4180, "B", 1)
        write(target + 5078, "H", 150)
        write(target + 64, "3f", -240., 0., -257.)
        stub(0x276748, lambda _m, slot, *_: target if slot == 0 else 0)
        stub(0x2A67F4)
        stub(0x49624, lambda *_: 1)
        stub(0xCAFE8)
        calls = []

        # Observe real GU assignment requests. Refuse assignment in the fixture
        # so that subsequent windows remain testable under the same owner.
        def offer(_a, slot, *_):
            calls.append((slot, clips[-1]))

        stub(0xB161C, offer)
        with MonsterLink(game, actor) as link, link.snapshots():
            link.owned(True)
            if approach:
                write(target + 64, "3f", -3516., 0., 13.)
                write(actor + 29664, "2B", 3, 128)
                write(clock, "f", 1.)
                for _ in range(46):
                    game.run(0xADB3C, actor)
                assert not calls and not clips
                write(actor + 29664, "2B", 3, 149)
                write(target + 64, "3f", -240., 0., -257.)
                write(status + 417, "B", 0)
            for n in range(63):
                tick(n, 10000.)
            tick(64., 10000., end=True)
            for n in range(1, 40):
                tick(n * 4., 10000. - 250. * n)
            for n in range(40, 79):
                tick(n * 4., 0., end=n == 78)
            for n in range(1, 49):
                tick(n, 0.)
            expected = [(0, 11)] if approach else []
            if relay == "baseline":
                expected += [(0, 120)] if approach else [(0, 120), (0, 147)]
            assert calls == expected, (approach, calls, expected)
            return dict(prior_approach=approach, attempted_assignments=calls)

    tick(0., 10000.)
    tick(16., 10000.)
    tick(62., 10000., enter=True)
    assert clips == [11]
    tick(64., 10000., end=True)
    assert clips == [11, 120]
    tick(0., 10000.)
    tick(4., 9750.)
    tick(8., 9500.)
    tick(8., 9500., enter=True)
    tick(40., 9500., dt=0.)
    tick(float("nan"), 9500.)
    tick(28., 8250.)
    tick(24., 8250.)  # stale sample must not move back up
    tick(80., 5000.)
    write(actor + 29728, "B", 0)
    tick(94., 4125.)
    write(actor + 29728, "B", 1)
    tick(100., 3750., enter=True)
    tick(159., 62.5)
    tick(160., 0.)
    tick(164., 0.)
    assert cpu.mem_read(status + 442, 1) == b"\x01"
    if visible:
        # No terrain service, even on the terminal sample. Do not enter
        # the roar yet. The next valid terrain sample may unblock the hold.
        terrain_service = game.get(0x21270E0)
        game.put(0x21270E0, 0)
        tick(168., 0.)
        tick(312., 0., end=True)
        assert clips == [11, 120] and cpu.mem_read(status + 442, 1) == b"\x01"
        game.put(0x21270E0, terrain_service)
        tick(312., 0., end=True)
        assert contacts == [(-114., 0., -257.)], contacts
    else:
        tick(168., 0.)
        assert not contacts, "camp is not the arena floor"
        tick(312., 0., end=True)
    assert cpu.mem_read(status + 442, 1) == b"\x00"
    assert clips == [11, 120, 147], clips
    assert opens == ([(0, 57, 9500.)] if visible else []), opens
    assert sum("[em114-landing]" in line for _, line in game.logs) == 1
    return dict(visible=visible, clips=clips, opening_requests=opens, ground_queries=contacts)


def main():
    cli = replay_parser(__doc__, "native")
    cli.add_argument("--sdk", type=Path, default=SDK_NRO)
    cli.add_argument("--plugin", type=Path)
    cli.add_argument("--output", type=Path)
    cli.add_argument("--relay", choices=("baseline", "guarded"), help="Check the old or guarded voluntary camp relay")
    args = cli.parse_args()
    plugin = args.plugin or args.native / "plugins/em114_duremudira.nro"
    elf = args.elf.read_bytes()
    info = dict(
        sdk=sha256(args.sdk.read_bytes()).hexdigest(),
        plugin=sha256(plugin.read_bytes()).hexdigest(),
        elf=sha256(elf).hexdigest(),
        arc=sha256((args.native / "arc/enemy/em114_00.arc").read_bytes()).hexdigest(),
        tests=[replay(args.native, args.sdk, plugin, elf, visible=v) for v in (False, True)],
        scope="GU ARM, forced cursor and ownership inputs, mocked terrain response, no real renderer or network",
    )
    if args.relay:
        info["camp_relay"] = [
            replay(args.native, args.sdk, plugin, elf, visible=False, relay=args.relay, approach=warm)
            for warm in (False, True)
        ]
    print(json.dumps(info))
    if args.output:
        with args.output.open("x", encoding="utf-8") as f:
            json.dump(info, f, indent=2)
            f.write("\n")


if __name__ == "__main__":
    main()
