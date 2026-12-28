"""Load the two guardians and m74 in GU ARM, including incomplete installs."""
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
    # Four callbacks existed in the private V1 prototype. In both cases GU
    # must keep this entry and must never interpret the adjacent sentinel
    # as our new fifth callback. No fake gameplay events are supplied.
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


def check(elf, files, native, order, *, legacy=False, foreign=0):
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
            assert row["required_map"] == 74 and row["unlock"] == {"kind": "mirror", "quest_id": 11408}
        game.romfs["app:/nativeNX/" + name] = manifest
    for number, _ in QUESTS:
        ext = packaged_quest(native, number)
        assert len(ext) == 369 and ext[20] == 74
        game.romfs[f"app:/nativeNX/loc/quest/questData/questData_{number}.ext"] = ext
    if foreign:
        key, dti, callbacks = foreign_exposure(game, foreign)
    for name in order:
        game.io_mount = name == "sdk"
        boot(game, files[name], MODULES[name][1])
        game.io_mount = False
    if foreign:
        assert game.run(0x7AEF68, key) == dti and game.get(dti + 36) == callbacks
        assert game.get(dti + 32) == int.from_bytes(b"TEX1", "little")
        assert game.get(callbacks + 16) == 0xDEAD0000
    attach = not legacy and foreign != 2
    for component, monster in (("host", 114), ("district", 115)):
        eligible = component == "host" or ("host" in order and attach)
        expected = int(component in order and "sdk" in order and eligible)
        lines = [line for _, line in game.logs if f"em{monster}_00 registered" in line]
        assert len(lines) == expected, (order, lines, game.logs[-6:])
    if "sdk" not in order:
        assert 0x3D7E90 not in game.trampolines
        print(order, "neither guardian registered before the GU SDK")
        return
    stage = game.get(find_service(game, b"mhgu::Stage", b"STG2") + 4)
    assert game.run(stage, 74) == int("map" in order)
    assert not game.run(stage, 71)
    if "host" in order:
        query = game.get(find_service(game, b"tenrou::EncountersV1", b"TWR1"))
        for number, _ in QUESTS:
            expected = (0 if legacy else 115) if number == NUMBER else 114
            assert game.run(query, number, number, 74) == expected
            for wrong_map in (71, 174):
                assert not game.run(query, number, number, wrong_map)
            assert not game.run(query, number, 11408, 74)
        assert not game.run(query, NUMBER, 11010017, 74)
        assert not game.run(query, 11010017, NUMBER, 74)
        assert not game.run(query, 11408, 11408, 74)

    assert 0x3D7E90 in game.trampolines
    script, cache, answer = game.alloc(2304), game.alloc(4), game.alloc(4)
    for offset, value in ((567, 1), (568, cache), (569, 1)):
        game.put(script + 4 * offset, value)
    for number, template in QUESTS:
        present = ("host" in order and "map" in order and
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
    assert desc and game.get(desc + 8) == NUMBER and game.cpu.mem_read(desc + 16, 1)[0] == 74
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
    refresh(12., .20)
    for address, fmt, value, expected in (
        (actor + 46576, "H", 1, .35), (desc + 8, "I", 11010017, .35),
        (desc + 16, "B", 71, .35), (desc + 44, "B", 3, .35),
        (status + 926, "B", 126, .40), (status + 926, "B", 121, .50),
    ):
        original = bytes(cpu.mem_read(address, struct.calcsize("<" + fmt)))
        write(address, fmt, value)
        refresh(12., expected)
        cpu.mem_write(address, original)
        refresh(12., .20)

    for phase, slot, hp, attack, defense, paid in (
        (0, 129, 30000, 12., .20, 20),
        (1, 131, 20000, 18., .12, 12),
        (2, 136, 10000, 20., .10, 10),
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
    cli.add_argument("--legacy-host", type=Path, help="Optional unmodified R13 plugin for mixed-host rejection")
    cli.add_argument("--suite", choices=("access", "flow", "rates", "all"), default="all")
    args = cli.parse_args()
    if args.suite == "rates" and not args.romfs:
        cli.error("--suite rates requires --romfs")
    files = {role: args.native / "plugins" / name if name else args.sdk
             for role, (name, _) in MODULES.items()}
    for role, path in files.items():
        print(role, sha256(path.read_bytes()).hexdigest(), flush=True)
    if args.suite in ("access", "all"):
        elf = args.elf.read_bytes()
        plugins = ("host", "district", "map")
        check(elf, files, args.native, plugins)
        check(elf, files, args.native, ("sdk",))
        for absent in (None, "host", "district", "map"):
            roster = ("sdk", *(mod for mod in plugins if mod != absent))
            for order in (roster, roster[::-1]):
                check(elf, files, args.native, order)
                gc.collect()
        for version in (1, 2):
            for order in (("sdk", "host", "district", "map"), ("map", "district", "host", "sdk")):
                check(elf, files, args.native, order, foreign=version)
                gc.collect()
        print("The earlier four-entry service is never called as the five-entry ABI")
        if args.legacy_host:
            digest = sha256(args.legacy_host.read_bytes()).hexdigest()
            assert digest == "5b50308b92c7e07efb90c187023c950029b3bd63894f3ce7acb9d0ea62ceff8c"
            prior = {**files, "host": args.legacy_host}
            for order in (("host", "district", "map", "sdk"), ("sdk", "map", "district", "host")):
                check(elf, prior, args.native, order, legacy=True)
                gc.collect()
            print("R13 legacy host keeps all three No.55 quests, District II stays locked", digest)
    if args.suite in ("flow", "all"):
        args.plugin = files["host"]
        args.battle_ball = None
        stage_flow(args, NUMBER, species=115, companion=files["district"])
    if args.suite in ("rates", "all") and args.romfs:
        gc.collect()
        rates(args.elf.read_bytes(), files, args.native, args.romfs)


if __name__ == "__main__":
    main()
