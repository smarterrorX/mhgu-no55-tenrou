"""Check GU unlocks with a monster-only update, the map pack and both load orders."""
from pathlib import Path
from tenrou import TIERS
from tenrou_replay import TenrouGame, boot, replay_parser
from verify_stage import find_service


def check_sdk_boundaries(args):
    # No GU provider yet. The monster queues its callback, but cannot publish
    # a live encounter or take ownership of a hunter's poison clock.
    game = TenrouGame(args.elf.read_bytes())
    game.prepare({0x2F4448, 0x2F4930})
    boot(game, args.native / "plugins/em114_duremudira.nro", 0x5000000)
    name = b"tenrou::EncountersV1\0"
    ptr = game.alloc(len(name))
    game.cpu.mem_write(ptr, name)
    key = game.run(0x7CBDB4, ptr, 0xFFFFFFFF) & 0x7FFFFFFF
    assert game.run(0x7AEF68, key) == 0
    assert not any("em114_00 registered" in line for _, line in game.logs)
    assert not ({0x2F4448, 0x2F4930} & game.trampolines.keys())

    # Simulate another owner of the name, with an incompatible ABI. GU's real
    # type registry must keep that owner's descriptor, not our callback.
    foreign = game.alloc(40)
    game.put(foreign + 32, int.from_bytes(b"TEST", "little"))
    game.put(foreign + 36, 0)
    game.run(0x7AEDCC, foreign, ptr, 0, 0, 0, 0, 0)
    assert game.run(0x7AEF68, key) == foreign
    snapshot = bytes(game.cpu.mem_read(foreign + 32, 8))
    game.stub(0x13EFD7C, lambda dst, n, *_: game.cpu.mem_write(dst, bytes(n)))
    boot(game, args.sdk, 0x9000000)
    assert game.run(0x7AEF68, key) == foreign
    assert bytes(game.cpu.mem_read(foreign + 32, 8)) == snapshot
    assert any("TWR1 unavailable" in line for _, line in game.logs), game.logs[-5:]
    assert any("em114_00 registered" in line for _, line in game.logs), game.logs[-5:]
    print("SDK missing: no active provider. Occupied service: unchanged, local registration retained.")


def check(args, maps, present, content_first, *, companion=None):
    if b"[tenrou-map] m87 ready" in (args.native / "plugins/em114_duremudira.nro").read_bytes():
        present = present | {87}
    game = TenrouGame(args.elf.read_bytes())
    game.prepare({0x3D7E90})
    # Reverse registration allocates copied equipment records through GU's __aeabi_memclr.
    game.stub(0x13EFD7C, lambda dst, n, *_: game.cpu.mem_write(dst, bytes(n)))
    manifest = "table/quest/duremudira.json"
    game.romfs[f"app:/nativeNX/{manifest}"] = (args.native / manifest).read_bytes()
    # SDKs that validate the merged quest data must see the same loose EXT
    # files as a real game. Keep all missing-map and unlock controls intact.
    for tier in TIERS:
        relative = f"loc/quest/questData/questData_{tier.number}.ext"
        ext = (args.native / relative).read_bytes()
        assert len(ext) == 369 and ext[20] == 87
        game.romfs[f"app:/nativeNX/{relative}"] = ext
    plugins = [(args.sdk, 0x9000000), (args.native / "plugins/em114_duremudira.nro", 0x5000000)]
    if maps:
        plugins.append((maps, 0x6000000))
    if companion:
        plugins.append((companion, 0x6200000))
    for file, base in reversed(plugins) if content_first else plugins:
        game.io_mount = file == args.sdk
        boot(game, file, base)
        game.io_mount = False
    assert any("em114_00 registered" in line for _, line in game.logs), game.logs
    resolve = game.get(find_service(game, b"tenrou::EncountersV1", b"TWR1"))
    for tier in TIERS:
        number = tier.number
        assert game.run(resolve, number, number, 87) == 114
        for other in (71, 74, 174):
            assert not game.run(resolve, number, number, other)
        assert not game.run(resolve, number, number + 1, 87)
        assert not game.run(resolve, number, number, 187)
    assert not game.run(resolve, 10334, 10334, 87)
    registered = game.get(find_service(game, b"mhgu::Stage", b"STG2") + 4)
    actual = {n for n in (70, 71, 74, 87) if game.run(registered, n)}
    assert actual == present, (actual, present, content_first, game.logs[-4:])
    assert 0x3D7E90 in game.trampolines, game.logs
    script, cache, answer = game.alloc(2304), game.alloc(4), game.alloc(4)
    for offset, value in ((567, 1), (568, cache), (569, 1)):
        game.put(script + 4 * offset, value)
    for tier in TIERS:
        for allowed in (0, 1):
            game.put(cache, tier.source | allowed << 31)
            for number, expected in ((tier.source, allowed), (tier.number, allowed and 87 in present)):
                game.put(answer, 255)
                game.run(0x3D7E90, script, answer, number)
                actual = game.cpu.mem_read(answer, 1)[0]
                assert actual == expected, (number, actual, expected, game.logs[-5:])
    print("stages", sorted(present), "content first" if content_first else "SDK first",
          "three custom quests and three retail controls, both progression states")


if __name__ == "__main__":
    cli = replay_parser(__doc__, "native", "sdk", "maps")
    cli.add_argument("--former", type=Path, help="optional m70-only map plugin")
    cli.add_argument("--standalone", action="store_true", help="the maps argument is the m87-only build")
    cli.add_argument("--forest", type=Path, help="optional Great Forest m71 coexistence check")
    args = cli.parse_args()
    check_sdk_boundaries(args)
    for first in (False, True):
        check(args, None, set(), first)
        if args.former:
            check(args, args.former, {70}, first)
        if args.standalone:
            check(args, args.maps, {87}, first)
            if args.forest:
                check(args, args.forest, {71}, first)
                check(args, args.maps, {71, 87}, first, companion=args.forest)
                check(args, args.forest, {71, 87}, first, companion=args.maps)
            if args.former:
                check(args, args.maps, {70, 87}, first, companion=args.former)
                check(args, args.former, {70, 87}, first, companion=args.maps)
        else:
            check(args, args.maps, {70, 87}, first)
