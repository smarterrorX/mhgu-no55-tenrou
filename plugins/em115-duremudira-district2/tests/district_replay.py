"""District II GU 1.4 replay fixture. Real NRO and ARM callbacks, simulated scene and input."""
from pathlib import Path
import struct
import sys

PLUGIN = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(PLUGIN.parent / "em114-duremudira/tests"))
from tenrou import packaged_quest
from tenrou_replay import TenrouGame, boot, create, decode_boss, load_defense
from verify_identity import initialize_ailments, observe_monster_audio
from gu_replay import QUEST
from unicorn import arm_const as arm


class DistrictGame(TenrouGame):
    def prepare(self, hooks):
        # GU invokes the registered species initializer after constructing
        # an actor. No lifecycle record may be invented by the first tick.
        super().prepare(hooks | {0x6FB14})

    def decode(self, native, number, ext=None):
        assert number == 11010018
        return decode_boss(self, packaged_quest(native, number) if ext is None else ext,
                           number, map_id=74, species=115, native=native,
                           position=(-114., 10000., -257.))

    def spawn(self, native, number, sdk, plugin, hooks, *, host=None):
        """Load one real em115 actor. Require the real paired tower host."""
        self.prepare(hooks)
        boot(self, sdk, 0x9000000)
        if host is None:
            host = native / "plugins/em114_duremudira.nro"
        boot(self, host, 0x5000000)
        assert any("em114_00 registered" in s for _, s in self.logs)
        boot(self, plugin, 0x5400000)
        assert any("em115_00 registered" in s for _, s in self.logs), self.logs[-5:]
        assert hooks <= self.hooks.keys(), (hooks - self.hooks.keys(), self.logs[-5:])
        return self.mount_actor(native, number)

    def mount_actor(self, native, number):
        """Attach a District II actor after the selected NROs finished registering."""
        self.decode(native, number)
        assert 0x6FB14 in self.trampolines
        before = sum("[em115-ai]" in line for _, line in self.logs)
        actor = create(self, 115, common_large=True)
        assert sum("[em115-ai]" in line for _, line in self.logs) == before + 1
        load_defense(self, actor, native / "arc/enemy/em115_00.arc", "em115_00", 115)
        for address, size in ((0x188CA48, 8192), (0x2126764, 4096), (0x1851FE0, 12000),
                              (0x188AE38, 65536), (0x1857830, 11000), (0x18570D0, 8192)):
            self.put(address, self.alloc(size))
        self.put(QUEST + 224, number)
        self.put(QUEST + 76, 4)
        self.write(QUEST + 80, "B", 2)
        self.put(self.get(0x188CA48) + 28, 5)
        self.write(self.get(0x188CA48) + 73, "B", 0)
        self.put(self.get(0x1851FE0) + 28, actor)
        status = self.get(actor + 5160)
        self.write(status + 416, "BB", 1, 0)
        self.put(status + 424, 1)
        self.write(status + 880, "II", 30000, 30000)
        self.write(actor + 4180, "B", 1)
        self.write(actor + 29728, "B", 1)
        return actor

    def motion(self, actor, visible=False, *, observe_only=False):
        """Provide the actor's clip cursor, floor, audio queue and scene timing.

        No renderer or model is loaded. Accepted action/clip samples are fixture
        inputs. The default does not replace GU's attack registration entry.
        """
        assert 0xADB3C in self.trampolines
        status = self.get(actor + 5160)
        self.clips = []
        self.opens = []

        def play(a, clip, *_):
            assert a == actor
            self.clips.append(clip)
            self.write(actor + 1204, "HB", clip, 0)
            self.put(actor + 1280, self.cpu.reg_read(arm.UC_ARM_REG_S1))

        def terrain(*_):
            self.cpu.reg_write(arm.UC_ARM_REG_S0, 0)

        def body(_actor, channel, row, *_):
            self.opens.append((channel, row))
            return 0

        for pc in (0xC46C8, 0xBCAA0, 0x194E8, 0x31B16C, 0x887648, 0x887660,
                   0x53A0F8, 0x53A154, 0x16ABAC, self.trampolines[0xADB3C],
                   0x32A400, 0x19384, 0x4DF890, 0x27C8F8, 0x274CE4):
            self.replace(pc)
        self.replace(0xAFF40, play)
        self.replace(0x49B4C, terrain)
        if observe_only:
            self.replace(0x7DC2C, body)
        self.audio, self.banks = observe_monster_audio(self, actor)
        self.write(status + 564, "B", 255)
        self.write(self.get(0x188CA48) + 73, "B", int(visible))
        self.write(status + 64, "3f", -114., 10000., -257.)
        self.write(status + 1460, "f", 0.)
        self.write(actor + 28, "f", 1.)
        self.write(actor + 5164, "f", 1.)
        self.put(0x21270E0, self.alloc(64))
        initialize_ailments(self, actor)

    def tick(self, actor, slot, *, group=3, enter=True, frame=0., dt=1., ended=False):
        """Start a supplied GU action or advance the current accepted one."""
        action = (group, slot)
        if enter:
            self.write(actor + 29664, "BB", *action)
            self.write(self.get(actor + 5160) + 417, "B", 0)
        else:
            assert tuple(self.cpu.mem_read(actor + 29664, 2)) == action
        self.write(self.get(0x2126764) + 104, "f", dt)
        self.write(actor + 1206, "B", 4 if ended else 0)
        self.write(actor + 1280, "f", frame)
        self.run(0xADB3C, actor)
        return tuple(self.cpu.mem_read(actor + 29664, 2))

    def mount_rates(self, actor, nan):
        assert nan[:4] == b"NAN\0"
        count, = struct.unpack_from("<I", nan, 8)
        assert len(nan) == 16 + 32 * count
        resource, data = self.alloc(112), self.alloc(len(nan) - 16)
        self.cpu.mem_write(data, nan[16:])
        self.put(resource + 100, data)
        self.put(resource + 104, count)
        self.put(self.get(0x1851FE0) + 9596, resource)
        status = self.get(actor + 5160)
        ranks = bytes(self.cpu.mem_read(self.get(QUEST + 164) + 105, 3))
        assert ranks == bytes((30, 120, 127))
        self.cpu.mem_write(status + 924, ranks)
        self.write(status + 912, "f", 1.)
        self.run(0x9CE0C, actor)
        self.run(0xC04D8, actor, 1)
        assert self.get(status + 884) == 30000
        self.put(status + 880, 30000)
        for part in range(8):
            self.run(0x99DB8, actor, part, 0)
        return data
