"""GU ARM fixtures for Tenrou, sharing the Howling Zinogre monster harness."""

from pathlib import Path
from struct import pack
import sys

from tenrou import PLUGIN, ROOT, packaged_quest, parser, quest_data

sys.path.insert(0, str(ROOT / "plugins/em057_11-howling-zinogre/tests"))
from verify_identity import Game, boot as load_plugin, create
from monster_replay import decode_boss, load_defense


def boot(game, path, base):
    # MHGURecomp runtime/forge.c hook_install saves the previous detour
    # as original when a second plugin hooks the same entry. Without this
    # step the retail fixture silently skips the first plugin's callbacks.
    register = game.hook

    def chain(ret, address, detour, saved):
        previous = game.hooks.get(address)
        result = register(ret, address, detour, saved)
        if previous and saved:
            game.put(saved, previous)
        return result

    game.hook = chain
    try:
        return load_plugin(game, path, base)
    finally:
        game.hook = register


def replay_parser(description, *paths):
    cli = parser(description, *paths)
    cli.add_argument("--elf", type=Path, default=ROOT / "research/mhgu/main.elf", help="GU 1.4 main.elf")
    return cli


def contact_parser(description):
    cli = replay_parser(description, "romfs", "native")
    from gu_replay import SDK_NRO
    cli.add_argument("--plugin", type=Path, help="Override packaged em114 NRO")
    cli.add_argument("--sdk", type=Path, default=SDK_NRO)
    cli.add_argument("--output", type=Path)
    return cli


class TenrouGame(Game):
    def write(self, address, fmt, *values):
        self.cpu.mem_write(address, pack("<" + fmt, *values))

    def replace(self, pc, fn=lambda *_: 0):
        if pc in self.traps:
            self.cpu.hook_del(self.traps.pop(pc))
        self.stub(pc, fn)

    def prepare(self, hooks):
        # SDK hook sets are class attributes. Never mutate them across replays.
        self.grid_hooks = self.grid_hooks | hooks
        self.inline_hooks = self.inline_hooks | hooks
        parent, name = 0x18533F8, self.alloc(16)
        self.cpu.mem_write(name, b"uFestaEnemy\0")
        self.run(0x7AEDCC, parent, name, 0, 51904, 0, 1, 0)
        self.put(parent, 0x17351C4)

    def decode(self, native, number, ext=None):
        if ext is None:
            ext = quest_data(native, number)
        return decode_boss(self, ext, number, map_id=87, species=114, native=native, position=(-114., 10000., -257.))

    def spawn(self, native, number, sdk, plugin, hooks):
        self.prepare(hooks)
        boot(self, sdk, 0x9000000)
        assert 0xC0528 not in self.hooks
        boot(self, plugin, 0x5000000)
        assert hooks <= self.hooks.keys(), self.logs
        self.decode(native, number, packaged_quest(native, number))
        actor = create(self, 114, common_large=True)
        load_defense(self, actor, native / "arc/enemy/em114_00.arc", "em114_00", 114)
        for address, size in ((0x188CA48, 8192), (0x2126764, 4096), (0x1851FE0, 12000),
                              (0x188AE38, 65536), (0x1857830, 11000), (0x18570D0, 8192)):
            self.put(address, self.alloc(size))
        self.put(self.get(0x188CA48) + 28, 5)
        self.put(self.get(0x1851FE0) + 28, actor)
        return actor
