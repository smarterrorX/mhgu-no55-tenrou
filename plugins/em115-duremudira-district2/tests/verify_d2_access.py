"""Load the two guardians and m87 in GU ARM, including incomplete installs."""
import gc
import math
import struct
from hashlib import sha256
import json
from pathlib import Path
import sys

PLUGIN = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(PLUGIN.parent / "em114-duremudira/tests"))
from tenrou import TIERS, difficulty_table, packaged_quest
from tenrou_replay import TenrouGame, boot, replay_parser
from gu_replay import QUEST, SDK_NRO
from verify_encounter import replay as stage_flow
from verify_stage import find_service

NUMBER = 11010018
MODULES = {
    "host": ("em114_duremudira.nro", 0x5000000),
    "district": ("em115_duremudira_district2.nro", 0x5400000),
    "map": ("frontier_tenrou.nro", 0x6000000),
    "sdk": (None, 0x9000000),
}
QUESTS = [(row.number, row.source) for row in TIERS] + [(NUMBER, 11408)]


def foreign_exposure(game, version):
    # All older service names and an incompatible occupant of the current
    # name must remain untouched. The sentinel is not an attach callback.
    name = f"tenrou::ExposureV{version}".encode() + b"\0"
    text, dti, callbacks = game.alloc(len(name)), game.alloc(40), game.alloc(20)
    game.cpu.mem_write(text, name)
    key = game.run(0x7CBDB4, text, 0xFFFFFFFF) & 0x7FFFFFFF
    assert not game.run(0x7AEF68, key)
    game.put(dti + 32, int.from_bytes(b"TEX1", "little"))
    game.put(dti + 36, callbacks)
    game.cpu.mem_write(callbacks, bytes(16) + bytes.fromhex("0000adde"))
    game.run(0x7AEDCC, dti, text, 0, 0, 0, 0, 0)
    return key, dti, callbacks


def occupy(game, number):
    stage = find_service(game, b"mhgu::Stage", b"STG2")
    name, desc = game.alloc(32), game.alloc(64)
    game.cpu.mem_write(name, f"Other stage {number}\0".encode())
    game.cpu.mem_write(desc, struct.pack("<BBH9I", number, 3, 0, *([name] * 9)))
    assert game.run(game.get(stage), desc) == 0


def check(elf, files, native, order, *, legacy=False, foreign=0, older_actor=False, occupied=0):
    game = TenrouGame(elf)
    game.prepare({0x3D7E90})
    # The SDK may be the last module to initialize. Allow GU's queue drain
    # and registry to see all four EXT files and the real manifests.
    game.stub(0x13EFD7C, lambda dst, n, *_: game.cpu.mem_write(dst, bytes(n)))
    for table in ("duremudira", "duremudira_district2"):
        name = f"table/quest/{table}.json"
        manifest = (native / name).read_bytes()
        if table == "duremudira_district2":
            [row] = json.loads(manifest)
            assert row["quest_id"] == NUMBER and row["required_species"] == [115, 114]
            assert row["required_map"] == 87 and row["unlock"] == {"kind": "mirror", "quest_id": 11408}
        game.romfs["app:/nativeNX/" + name] = manifest
    for number, _ in QUESTS:
        ext = packaged_quest(native, number)
        assert len(ext) == 369 and ext[20] == 87
        game.romfs[f"app:/nativeNX/loc/quest/questData/questData_{number}.ext"] = ext
    if foreign:
        key, dti, callbacks = foreign_exposure(game, foreign)
    for name in order:
        game.io_mount = name == "sdk"
        boot(game, files[name], MODULES[name][1])
        game.io_mount = False
        if occupied and name == "sdk":
            occupy(game, occupied)
    if foreign:
        assert game.run(0x7AEF68, key) == dti and game.get(dti + 36) == callbacks
        assert game.get(dti + 32) == int.from_bytes(b"TEX1", "little")
        assert game.get(callbacks + 16) == 0xDEAD0000
    bundled = b"[tenrou-map] m87 ready" in files["host"].read_bytes()
    active_host = "host" in order and not (occupied == 87 and bundled)
    attach = not (legacy or older_actor) and foreign != 3
    for component, monster in (("host", 114), ("district", 115)):
        eligible = active_host and (component == "host" or attach)
        expected = int(component in order and "sdk" in order and eligible)
        lines = [line for _, line in game.logs if f"em{monster}_00 registered" in line]
        assert len(lines) == expected, (order, lines, game.logs[-6:])
    if "sdk" not in order:
        assert 0x3D7E90 not in game.trampolines
        print(order, "neither guardian registered before the GU SDK")
        return
    stage = game.get(find_service(game, b"mhgu::Stage", b"STG2") + 4)
    mapped = "map" in order or ("host" in order and bundled)
    assert game.run(stage, 87) == int(mapped or occupied == 87)
    assert game.run(stage, 74) == int(occupied == 74)
    assert not game.run(stage, 71)
    if occupied == 87:
        assert any("m87 conflict" in line for _, line in game.logs)
    if active_host:
        query = game.get(find_service(game, b"tenrou::EncountersV1", b"TWR1"))
        for number, _ in QUESTS:
            expected = 0 if legacy else (115 if number == NUMBER else 114)
            assert game.run(query, number, number, 87) == expected
            for wrong_map in ((71, 187) if legacy else (71, 74, 174, 187)):
                assert not game.run(query, number, number, wrong_map)
            assert not game.run(query, number, 11408, 87)
        assert not game.run(query, NUMBER, 11010017, 87)
        assert not game.run(query, 11010017, NUMBER, 87)
        assert not game.run(query, 11408, 11408, 87)

    assert 0x3D7E90 in game.trampolines
    script, cache, answer = game.alloc(2304), game.alloc(4), game.alloc(4)
    for offset, value in ((567, 1), (568, cache), (569, 1)):
        game.put(script + 4 * offset, value)
    for number, template in QUESTS:
        present = (active_host and mapped and not legacy and
                   (number != NUMBER or ("district" in order and attach)))
        for allowed in (0, 1):
            game.put(cache, template | allowed << 31)
            for quest, expected in ((template, allowed), (number, int(allowed and present))):
                game.put(answer, 255)
                game.run(0x3D7E90, script, answer, quest)
                actual = game.cpu.mem_read(answer, 1)[0]
                assert actual == expected, (order, quest, expected, actual, game.logs[-5:])
    print(order, "four Duremudira entries and their native templates, both unlock states")


def rates(elf, files, native, romfs):
    """Exercise the real host's attack-rate callback and GU's damage queue.

    The scene, action entries and HP bracket are controlled inputs, not a
    claim about a live AI's choice of transition or the timing of that choice.
    """
    from district_replay import DistrictGame

    game = DistrictGame(elf)
    actor = game.spawn(native, NUMBER, files["sdk"], files["district"],
                       {0x50B64, 0xADB3C, 0x76154, 0xC0528, 0x9D6F8}, host=files["host"])
    game.motion(actor, visible=False, observe_only=True)
    nan = difficulty_table(romfs / "nativeNX")
    data = game.mount_rates(actor, nan)
    status = game.get(actor + 5160)
    assert game.get(0x188AD90) == QUEST and game.get(QUEST + 224) == NUMBER
    desc = game.get(QUEST + 164)
    assert desc and game.get(desc + 8) == NUMBER and game.cpu.mem_read(desc + 16, 1)[0] == 87
    cpu, write = game.cpu, game.write
    game.put(0x1885B58, game.alloc(40100))
    write(actor + 5170, "B", 255)
    write(status + 23856, "h", -1)
    write(status + 24228, "h", -1)
    # Headless world: no camera, damage statistics, player list or HR task.
    # Keep the native NAN, incoming-damage and settlement functions intact.
    for pc in (0xBCC04, 0x8172C, 0x9DD40, 0x49858, 0x227B3C, 0x49624,
               0x276278, 0x526F70, 0x65DD68, 0x88F524, 0xC4354):
        game.replace(pc)
    game.replace(0x13EFDAC, lambda ptr, n, *_: cpu.mem_write(ptr, bytes(n)))

    def refresh(attack, defense):
        game.run(0xC0528, actor)
        values = struct.unpack("<ff", cpu.mem_read(status + 900, 8))
        assert math.isclose(values[0], attack, abs_tol=1e-5), (attack, values, game.logs[-4:])
        assert math.isclose(values[1], defense, abs_tol=1e-6), (defense, values, game.logs[-4:])

    # A nearby rank, the other guardian, a stale EXT and a different NAN
    # index must all retain the corresponding native row.
    refresh(20.5, .40)
    for address, fmt, value, expected in (
        (actor + 46576, "H", 1, .40), (desc + 8, "I", 11010017, .40),
        (desc + 16, "B", 71, .40), (desc + 44, "B", 3, .40),
        (status + 926, "B", 127, .35), (status + 926, "B", 121, .50),
    ):
        original = bytes(cpu.mem_read(address, struct.calcsize("<" + fmt)))
        write(address, fmt, value)
        refresh(20.5, expected)
        cpu.mem_write(address, original)
        refresh(20.5, .40)

    for phase, slot, hp, attack, defense, paid in (
        (0, 129, 30000, 20.5, .40, 40),
        (1, 131, 20000, 20.5, .40, 40),
        (2, 136, 10000, 20.5, .40, 40),
    ):
        write(status + 880, "I", hp)
        game.tick(actor, slot)
        assert any(f"[em115-action] slot={slot} phase={phase} " in line
                   for _, line in game.logs), game.logs[-6:]
        for owner in (1, 0, 1):
            write(actor + 29728, "B", owner)
            for _ in range(4):
                refresh(attack, defense)
        assert bytes(cpu.mem_read(data, len(nan) - 16)) == nan[16:]
        # Native attack scaling remains multiplicative and non-compounding.
        write(status + 912, "f", 1.25)
        refresh(attack * 1.25, defense)
        refresh(attack * 1.25, defense)
        write(status + 912, "f", 1.)
        refresh(attack, defense)
        write(status + 1092, "B", 1)
        before = game.get(status + 880)
        assert before == hp and game.half(status + 1160) == 0
        accepted = game.run(0x9D6F8, actor, 0, 100, 0)
        assert accepted == game.half(status + 1160) == paid, (phase, accepted, paid)
        assert game.get(status + 880) == before
        game.run(0x97DDC, actor)
        actual = before - game.get(status + 880)
        assert actual == paid, (phase, paid, actual, game.logs[-5:])
        game.run(0x9D67C, actor)
        assert not game.half(status + 1160)
        print(f"District II phase {phase} attack {attack:.2f} defense {defense:.2f}, "
              f"GU 9D6F8/97DDC: 100 -> queued {accepted}, HP loss {actual}", flush=True)


def main():
    cli = replay_parser(__doc__, "native")
    cli.add_argument("--sdk", type=Path, default=SDK_NRO)
    cli.add_argument("--romfs", type=Path, help="Also replay phase rates and native HP debits")
    cli.add_argument("--legacy-host", type=Path, help="Unmodified R13, R14 or R15 host")
    cli.add_argument("--legacy-district", type=Path, help="Unmodified R15 district plugin")
    cli.add_argument("--map-nro", type=Path, help="Optional independently built tower for idempotency tests")
    cli.add_argument("--suite", choices=("access", "flow", "rates", "all"), default="all")
    args = cli.parse_args()
    if args.suite == "rates" and not args.romfs:
        cli.error("--suite rates requires --romfs")
    files = {role: args.native / "plugins" / name if name else args.sdk
             for role, (name, _) in MODULES.items()}
    if args.map_nro:
        files["map"] = args.map_nro
    bundled = b"[tenrou-map] m87 ready" in files["host"].read_bytes()
    if not files["map"].exists() and bundled:
        files.pop("map")
    for role, path in files.items():
        print(role, sha256(path.read_bytes()).hexdigest(), flush=True)
    if args.suite in ("access", "all"):
        elf = args.elf.read_bytes()
        plugins = tuple(k for k in MODULES if k != "sdk" and k in files)
        check(elf, files, args.native, plugins)
        check(elf, files, args.native, ("sdk",))
        for absent in (None, *plugins):
            roster = ("sdk", *(mod for mod in plugins if mod != absent))
            for order in (roster, roster[::-1]):
                check(elf, files, args.native, order)
                gc.collect()
        roster = ("sdk", *plugins)
        for version in (1, 2, 3):
            for order in (roster, roster[::-1]):
                check(elf, files, args.native, order, foreign=version)
                gc.collect()
        if bundled:
            for old in (74, 87):
                check(elf, files, args.native, ("sdk", "host", "district"), occupied=old)
                gc.collect()
        if args.legacy_host:
            host = args.legacy_host.read_bytes()
            assert b"[em114-ai]" in host and b"[tenrou-map] m87" not in host
            prior = {**files, "host": args.legacy_host}
            for order in (("host", "district", "sdk"), ("sdk", "district", "host")):
                check(elf, prior, args.native, order, legacy=True)
                gc.collect()
            print("Old m74 host cannot open the new m87 quests")
        if args.legacy_district:
            assert b"mode=district2 build=12.0.1" in args.legacy_district.read_bytes()
            prior = {**files, "district": args.legacy_district}
            for order in (roster, roster[::-1]):
                check(elf, prior, args.native, order, older_actor=True)
                gc.collect()
            print("R15 district remains locked, No.55 is unaffected")
    if args.suite in ("flow", "all"):
        args.plugin = files["host"]
        args.battle_ball = None
        stage_flow(args, NUMBER, species=115, companion=files["district"])
    if args.suite in ("rates", "all") and args.romfs:
        gc.collect()
        rates(args.elf.read_bytes(), files, args.native, args.romfs)


if __name__ == "__main__":
    main()
