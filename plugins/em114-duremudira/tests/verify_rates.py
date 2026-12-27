"""Verify Tenrou's final rate and a real incoming hit in GU ARM, using release NROs."""
from hashlib import sha256
from pathlib import Path
import struct

from tenrou import TIERS, difficulty_table
from tenrou_replay import TenrouGame, replay_parser
from gu_replay import QUEST, SDK_NRO


def replay(elf, sdk, plugin, native, nan, tier):
    number, attack, defense, received = tier.number, tier.attack, tier.defense, tier.received
    game = TenrouGame(elf)
    cpu, write = game.cpu, game.write
    actor = game.spawn(native, number, sdk, plugin, {0x50B64, 0xC0528, 0x9D6F8})
    game.put(QUEST + 224, number)
    desc, roster, status = game.get(QUEST + 164), game.get(0x1851FE0), game.get(actor + 5160)
    resource, data = game.alloc(112), game.alloc(len(nan) - 16)
    cpu.mem_write(data, nan[16:])
    game.put(resource + 100, data)
    game.put(resource + 104, struct.unpack_from("<I", nan, 8)[0])
    game.put(roster + 9596, resource)
    cpu.mem_write(status + 924, bytes(cpu.mem_read(desc + 105, 3)))
    write(status + 912, "f", 1.)
    write(status + 424, "I", 1)
    write(actor + 29728, "B", 1)
    game.run(0x9CE0C, actor)
    game.run(0xC04D8, actor, 1)
    assert game.get(status + 884) == 30000

    def refresh(expected):
        game.run(0xC0528, actor)
        actual = bytes(cpu.mem_read(status + 900, 8))
        assert actual == struct.pack("<ff", attack, expected), struct.unpack("<ff", actual)

    for local in (1, 0, 1):
        write(actor + 29728, "B", local)
        for _ in range(4):
            refresh(defense)
    # Vary just one field at a time. SDK + content must not affect a different
    # species, quest, stage, rank or defense entry, or alter the NAN itself.
    base = tier.base_defense
    for address, fmt, value, expected in (
        (actor + 46576, "H", 1, base), (desc + 8, "I", 11010014, base),
        (desc + 16, "B", 70, base), (desc + 16, "B", 71, base), (desc + 44, "B", 3, base),
        (status + 926, "B", 125, .42), (status + 926, "B", 121, .50),
    ):
        original = bytes(cpu.mem_read(address, struct.calcsize("<" + fmt)))
        write(address, fmt, value)
        refresh(expected)
        cpu.mem_write(address, original)
        refresh(defense)
    assert bytes(cpu.mem_read(data, len(nan) - 16)) == nan[16:]
    write(status + 1092, "B", 1)
    accepted = game.run(0x9D6F8, actor, 0, 100, 0)
    assert accepted == received, (accepted, received)
    print(f"{number}: base HP 30000, attack {attack:.2f}, defense {defense:.2f}, "
          f"GU 9D6F8 100 -> {accepted}, owner and replica, repeated refresh OK.")


def main():
    parser = replay_parser(__doc__, "romfs", "native")
    parser.add_argument("--sdk", type=Path, default=SDK_NRO)
    parser.add_argument("--plugin", type=Path)
    args = parser.parse_args()
    plugin = args.plugin or args.native / "plugins/em114_duremudira.nro"
    print("SDK", sha256(args.sdk.read_bytes()).hexdigest(), "plugin", sha256(plugin.read_bytes()).hexdigest())
    elf = args.elf.read_bytes()
    nan = difficulty_table(args.romfs / "nativeNX")
    for tier in TIERS:
        replay(elf, args.sdk, plugin, args.native, nan, tier)


if __name__ == "__main__":
    main()
