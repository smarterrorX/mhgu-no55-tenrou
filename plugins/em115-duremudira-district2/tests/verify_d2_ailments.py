"""District II contact replay with the actual SDK, tower host, em115 and GU 1.4.

The fixture supplies scene, motion samples, a hunter and an accepted contact
instead of a 3D broad phase.  Serial, HDE, status, defense and HP are read
from the guest. No dispatch to a native status is simulated by a Python flag.
"""
from struct import pack, unpack_from
from unittest.mock import patch

from district_replay import DistrictGame, boot
from gu_replay import QUEST
from verify_item_registry import find_service
import verify_senses
from unicorn import UC_HOOK_CODE, arm_const as arm

START, UPDATE = 0x3ABC00, 0x39F8B8
ID, MED, HP, DEFENSE = 11010018, 30674, 320, 1600


def district_window(source, speed):
    """Native half-open scene times. HD scales D and (D+W) separately."""
    def f(value):
        return unpack_from("<f", pack("<f", value))[0]
    assert 0. <= speed <= 4. and speed > 0.
    if source in (6, 10, 15):
        return {6: (10, 18), 10: (8, 30), 15: (10, 28)}[source]
    d, total = {24: (5, 16), 25: (5, 11)}[source]
    inv = f(1. / speed)
    return 2*(int(f(d*inv))+1), 2*(int(f(total*inv))-1)


class Arena:
    """Two actual NROs. Use the same hunter ABI as the No.55 regression tests."""

    def __init__(self, args, data):
        from verify_d2_combat import mount_attacks
        hooks = {0x50B64, 0xC0528, 0xADB3C, 0x76154, 0x2F4448, 0x2F4930}
        with patch.object(verify_senses, "TenrouGame", DistrictGame):
            recv = verify_senses.receiver(args.elf.read_bytes(), (args.sdk, args.host),
                                          extra_hooks=hooks, species=115)
        g = self.g = recv.game
        self.h = h = recv.actor
        self.armor = g.get(h + 5060)
        self.empty = bytes(g.cpu.mem_read(h, 16000))
        boot(g, args.plugin, 0x5400000)
        assert any("em115_00 registered" in s for _, s in g.logs), g.logs[-8:]
        provider = find_service(g, b"tenrou::ExposureV3", b"TEX3")
        self.take, self.blocked = g.get(provider), g.get(provider + 4)
        assert 0x5400000 <= self.take < 0x5800000
        assert self.take != self.blocked
        self.a = a = g.mount_actor(args.native, ID)
        g.motion(a, visible=True)
        # GU 1687A8 calls the platform __aeabi_memclr8 import.
        g.replace(0x13EFDC4, lambda dst, n, *_: g.cpu.mem_write(dst, bytes(n)))
        for pc in (0x7AF3A0, 0x7AF37C):
            g.replace(pc, g.alloc)
        self.hde, _, n, _ = mount_attacks(g, a, data)
        # The static entry verifies the selected generation. The legacy
        # edge harness also authenticates its input against the E manifest.
        assert n in (109, 110, 112)
        self.generation_g = n == 112
        # Legacy synthetic serials cannot identify an actor-bound MWD1
        # claim. Use 168C38 -> 16B920 and the actual scene counter in G.
        if self.generation_g and 0x16B920 in g.traps:
            g.cpu.hook_del(g.traps.pop(0x16B920))
        self.manager, self.point = g.alloc(11000), g.alloc(16)
        g.write(g.get(0x188CA48) + 165, "B", 8)
        from frontier_quest import members
        path = next(p for p in (args.romfs, args.romfs / "nativeNX", args.romfs / "romfs/nativeNX")
                    if (p / "loc/arc/resident.arc").is_file())
        [nan] = [load() for name, _, _, _, load in members((path / "loc/arc/resident.arc").read_bytes())
                 if name == r"enemy\resident\em_nando_tbl"]
        g.mount_rates(a, nan)
        # Flat terrain at Y=0 for the actor-only FX floor probe. No
        # geometry claim is made for a synthetic map with one joint.
        g.replace(0x18192C, lambda *_: 1)
        g.run(0xC0528, a)
        rates = unpack_from("<ff", g.cpu.mem_read(g.get(a + 5160) + 900, 8))
        assert abs(rates[0] - 20.5) < 1e-5 and abs(rates[1] - .40) < 1e-6, rates
        g.replace(0x2864C4, lambda _, skill, *_rest: int(skill == self.skill))
        self.skill = None
        self.opened, self.trace, self.receipts = [], [], []
        self._observe()
        print("D2: SDK, em114 and em115 share one TEX3 service", flush=True)

    def _observe(self):
        g, a = self.g, self.a

        def observe(cpu, pc, *_):
            if pc == 0x168BE8:
                if cpu.reg_read(arm.UC_ARM_REG_R2) == a:
                    self.opened.append((cpu.reg_read(arm.UC_ARM_REG_R0),
                                        bytes(cpu.mem_read(cpu.reg_read(arm.UC_ARM_REG_R3), 32))))
            else:
                self.trace.append(pc)

        # Use hook trampolines only to observe. Calls still execute the
        # actual SDK handler, its predecessor and the retail settlement.
        for pc in (0x168BE8, 0x2F331C, 0x2F4B20, 0x2F4CC8, 0x2A609C, g.trampolines[0x2F38F8], self.take, self.blocked):
            g.cpu.hook_add(UC_HOOK_CODE, observe, begin=pc, end=pc)

    def row(self, index):
        return self.hde[16 + 32 * index:48 + 32 * index]

    def tick(self, slot, sample=None):
        state = self.g.tick(self.a, slot, enter=sample is None, frame=float(sample or 0))
        assert state == (3, slot), (slot, sample, state)

    def capture(self, slot, clip, sample, row):
        self.tick(slot)
        assert self.g.clips[-1] == clip, self.g.clips[-5:]
        self.tick(slot, sample - 1)
        self.opened.clear()
        self.tick(slot, sample)
        if self.generation_g:
            # SDT 10 now uses its own attached contact, so a change of
            # the primary action cannot pre-empt this delayed hit.
            source = {9: 10, 5: 6}[row]
            speed, = unpack_from("<f", self.g.cpu.mem_read(self.g.get(self.a+5160)+920, 4))
            first, end = district_window(source, speed)
            expected = self.row(row)
            for age in range(1, first + 1):
                assert not [p for p, rec in self.opened if rec == expected], (row, age-1)
                self.opened.clear()
                self.tick(slot, sample + age*speed)
            [ptr] = [p for p, rec in self.opened if rec == expected]
            assert self.g.run(0x169328, ptr) and self.g.get(ptr+12) == self.a
            assert unpack_from("<f", self.g.cpu.mem_read(ptr+92, 4))[0] == 0.
            self.select(ptr, row)
            print(f"GU MOT {clip} marker {sample} HDE {row} eligible {first}..{end-1} serial {self.serial}",flush=True)
            return
        # 7DC2C(0x805) skips the absolute animation offset for delayed
        # channels. The SDK puts this row's native delay on the live hit.
        expected = self.row(row)
        raw = bytes(2) + expected[2:] if row in (9, 15) else expected
        candidates = [p for p, record in self.opened if record == raw]
        assert len(candidates) == 1, (row, self.row(row).hex(), [(p, b.hex()) for p, b in self.opened], self.g.logs[-5:])
        [ptr] = candidates
        window = unpack_from("<ff", self.g.cpu.mem_read(ptr + 92, 8))
        assert window == unpack_from("<HH", expected), (row, window)
        # Capture a private copy of one actual GU contact as the immutable
        # input of each receiver scenario. Leave the live actor unchanged.
        self.select(ptr, row)
        print(f"GU MOT {clip} sample {sample} row {row} serial {self.serial}", flush=True)

    def select(self, ptr, row):
        g = self.g
        token = g.alloc(184)
        g.cpu.mem_write(token, bytes(g.cpu.mem_read(ptr, 184)))
        for _ in range(64):
            if g.run(0x169328, token):
                break
            g.run(0x16919C, token)
        assert g.run(0x169328, token) and g.get(token + 12) == self.a
        self.hit = bytes(g.cpu.mem_read(token, 184))
        self.index = row
        self.serial = g.half(token + 52)

    def start(self, resistance=14, *, skill=None, before=0., action_bit=0, area=1,
              new_serial=False, other_owner=False, hp=HP, restart=True):
        g, h = self.g, self.h
        self.skill = skill
        if restart:
            g.run(START, QUEST)
        g.cpu.mem_write(h, self.empty)
        g.write(h + 5078, "HHH", hp, hp, hp)
        g.write(self.armor + 842, "h", DEFENSE)
        g.write(self.armor + 850, "h", resistance)
        g.write(h + 4180, "B", area)
        g.write(h + 11072, "f", before)
        g.write(h + 10058, "B", action_bit)
        hit = g.alloc(184)
        g.cpu.mem_write(hit, self.hit)
        if new_serial:
            g.write(hit + 52, "H", (self.serial + 1) & 65535)
        if other_owner:
            # Genuine monster, same power/shape and serial but no D2 attack history.
            if not hasattr(self, "copy"):
                self.copy = g.alloc(51904)
                g.cpu.mem_write(self.copy, bytes(g.cpu.mem_read(self.a, 51904)))
            g.put(hit + 12, self.copy)
        self.trace.clear()
        g.run(0x178B00, self.manager, hit, h, self.point, self.point, self.point)
        assert g.cpu.mem_read(h + 12768, 1)[0] and g.half(h + 12778) == g.half(hit + 52)
        return g.half(h + 12862)

    def settle(self, *, after=None, stale=False):
        g, h = self.g, self.h
        if after is not None:
            g.write(h + 11072, "f", after)
        if stale:
            g.run(0x170758, self.manager, h + 12772, (self.serial + 2) & 65535)
        pending = g.half(h + 12828)
        g.run(0x2EE508, h)
        record = dict(index=self.index, serial=self.serial, pending_hp=pending, hp=g.half(h + 5078),
                      skill=self.skill, defense=g.half(self.armor + 842), ice=g.get(h + 10320) & 0xC0,
                      freeze=g.get(h + 10532), toxin=g.half(h + 10380), guard=self.trace.count(self.blocked),
                      take=self.trace.count(self.take), check_ice=self.trace.count(0x2F331C),
                      settle=self.trace.count(g.trampolines[0x2F38F8]))
        self.receipts.append(record)
        return record

    def advance(self, delta):
        g, h = self.g, self.h
        g.write(h + 28, "f", delta)
        g.run(UPDATE, QUEST)
        return g.half(h + 5078)

    def verify_ice(self, frost, element):
        g, h = self.g, self.h
        for resist in (-25, 0, 14, 15, 24, 25):
            for skill in (None, 60):
                pending = self.start(resist, skill=skill)
                tier = int(frost and resist < 15)
                assert pending == tier, (self.index, self.serial, resist, skill, pending, tier)
                result = self.settle()
                assert result["take"] == result["settle"] == result["check_ice"] == 1, result
                assert result["ice"] == (0x40 if tier and skill != 60 else 0), result
                assert result["hp"] == HP - result["pending_hp"] < HP, result
                assert result["defense"] == result["toxin"] == 1, result
                assert g.run(self.take, h) == 0
                assert self.row(self.index)[12] == 128 * element
        print(f"D2 HDE {self.index}: 12 contacts, weak={frost}, ice damage={element}", flush=True)

    def reject(self):
        # The same HDE on another actor or on another GU ring ID cannot
        # claim this channel. No suppression of base GU ice in either case.
        for options in (dict(new_serial=True), dict(other_owner=True), dict(area=0),
                        dict(before=.01), dict(action_bit=1)):
            assert self.start(**options) == 41, options
            result = self.settle(after=0.)
            assert result["defense"] == DEFENSE and not result["toxin"], (options, result)
        for options in (dict(stale=True), dict(after=.1)):
            assert self.start() == 1
            result = self.settle(**options)
            assert result["defense"] == DEFENSE and not result["toxin"], (options, result)
        assert self.start(hp=1) == 1
        result = self.settle()
        assert not result["hp"] and result["defense"] == DEFENSE and not result["settle"], result
        print("D2: stale owner, mixed serial, area, dodge frames and lethal overkill rejected", flush=True)

    def guard(self):
        g, h = self.g, self.h
        # Real GU angle, power and block decision. Guard reaction animations
        # and sounds are outside this assertion.
        g.cpu.hook_del(g.traps.pop(0x2F2BA0))
        v = g.get(h)
        for offset in range(1412, 1432, 4):
            g.put(v + offset, g.get(v + 520))
        for pc in (0x2F2EDC, 0x2F2FA0):
            g.replace(pc)
        for yaw in (0, 32768):
            assert self.start(skill=171) == 1
            g.write(self.armor + 1236, "B", 3)
            g.write(h + 5088, "f", 9000.)
            g.put(h + 5280, 0)
            g.put(h + 9488, 0x10)
            g.write(h + 12824, "H", yaw)
            rec = self.settle()
            if yaw:
                assert rec["take"] and rec["defense"] == 1 and rec["ice"] == 0x40, rec
            else:
                assert rec["guard"] and not rec["take"] and not rec["settle"], rec
                assert not rec["ice"] and not rec["toxin"] and rec["defense"] == DEFENSE, rec
                assert g.run(self.take, h) == 0
        # GU charge blade, separately with shield and GP. The weapon's
        # real 11DDD34 handler and stamina calculation are not replaced.
        for pc in (0x2AD288, 0x2A309C, 0x2831E0):
            g.replace(pc)
        g.put(v + 984, g.get(v + 520))
        for off in (1412, 1416, 1420, 1424, 1428, 1432, 1140, 2140, 2164, 2168):
            g.put(v + off, g.get(0x1750D20 + off))
        for point in (False, True):
            assert self.start(skill=171) == 1
            g.write(self.armor + 1236, "B", 14)
            g.write(h + 5088, "ff", 9000., 9000.)
            g.put(h + 5280, 0)
            g.put(h + 9488, 0x10)
            g.write(h + 12824, "H", 0)
            g.put(h + 13120, 32 if point else 0)
            rec = self.settle()
            rec["charge_blade_gp"] = point
            rec["stamina_spent_before_motion"] = 9000. - unpack_from("<f", g.cpu.mem_read(h + 5088, 4))[0]
            if (0x2F4B20 in self.trace or 0x2F4CC8 in self.trace) and 0x2A609C not in self.trace:
                # GU defers a shield recoil cost to the action. The replay
                # does not launch motion playback, so execute that entry once.
                g.run(0x2A609C, h)
            rec["stamina_spent"] = 9000. - unpack_from("<f", g.cpu.mem_read(h + 5088, 4))[0]
            assert self.trace.count(0x2A609C) == 1 and rec["stamina_spent"] > 0, (rec, self.trace)
            assert rec["guard"] and not rec["take"] and not rec["settle"], rec
            assert not rec["ice"] and not rec["toxin"] and rec["defense"] == DEFENSE, rec
        g.write(self.armor + 1236, "B", 0)
        g.replace(0x2F2BA0)
        print("D2: Guard Up facing and rear controls passed", flush=True)

    def clock(self):
        g, h = self.g, self.h
        self.start()
        rec = self.settle()
        assert rec["defense"] == 1 and rec["toxin"] == 1, rec
        hp, due = rec["hp"], []
        elapsed = 0.
        # Split every native deadline: just before it and on the exact
        # boundary. No healing, no substitute health/defense function.
        for deadline in (*range(300, 3600, 16), 3600):
            while elapsed < deadline:
                dt = min(30., deadline - .5 - elapsed) if elapsed < deadline - .5 else .5
                g.write(h + 28, "f", dt)
                g.run(0x2A49C0, h, until=0x2A4B48)
                assert g.half(h + 5078) == hp, "GU applied an extra venom tick"
                live = self.advance(dt)
                elapsed += dt
                if elapsed == deadline and deadline != 3600:
                    assert live == hp - 1, (deadline, live, hp)
                    due.append(deadline)
                else:
                    assert live == hp, (elapsed, live, hp)
                hp = live
        assert due == list(range(300, 3600, 16)) and len(due) == 207
        assert hp == rec["hp"] - 207 and hp > 0 and self.advance(30.) == hp
        assert not g.half(h + 10380) and g.half(self.armor + 842) == DEFENSE
        print("D2: 207 independent HP deductions at 300..3596; DEF restored at 3600", flush=True)
        return dict(due=due, direct_hp=rec["hp"], end_hp=hp)

    def medicine(self):
        g, h = self.g, self.h
        for pc in (0x2A702C, 0x283060, 0x2A98AC, 0x2A80E8, 0x3A5ED0, 0x2FD6E8, 0x2772C4):
            g.replace(pc)
        g.cpu.hook_del(g.traps.pop(0x19C21C))
        bag, table, resource, items = (g.alloc(n) for n in (512, 9600, 128, (MED + 1) * 56))
        g.put(0x18584B8, bag)
        g.put(0x18583A8, table)
        g.put(table + 28, resource)
        g.put(resource + 100, MED + 1)
        g.put(resource + 108, items)
        # Minimal runtime item descriptor, not an assertion on localization.
        row = items + MED * 56
        g.put(row + 8, MED)
        for offset, value in ((14, 6), (19, 1), (21, 1)):
            g.write(row + offset, "B", value)
        v, out = g.get(h), g.alloc(32)
        for off in (864, 1464, 1468):
            g.put(v + off, g.get(0x174A354 + off))
        g.put(v + 784, g.get(v + 624))

        def check(action):
            accepted = g.run(g.get(v + 1464), h, out, out + 2, out + 4, out + 8, MED, out + 12, out + 16)
            assert (accepted, g.half(out), g.half(out + 2)) == ((1, 1, action) if action else (0, 255, 255))

        g.run(START, QUEST)
        scene, chest, pad = g.get(0x188CA48), QUEST + 6740, g.alloc(0x7000)
        g.put(0x188C670, pad)
        g.put(pad + 27644, 0x2000)
        g.write(h + 4180, "B", 0)
        g.write(scene + 73, "B", 0)
        g.write(chest + 234, "B", 255)
        g.write(QUEST + 5736, "B", 1)
        self.advance(1.)
        assert g.get(chest + 12) == MED | (5 << 16)
        assert g.run(0x3AF5B4, chest) == 1 and g.get(chest + 12) == 0
        assert g.half(bag + 26) == MED and g.half(bag + 28) == 5
        g.write(h + 4180, "B", 1)
        g.write(scene + 73, "B", 1)
        check(0)
        self.start(restart=False)
        r = self.settle()
        assert r["defense"] == 1 and r["ice"] == 0x40, r
        for mask, action in ((0, 85), (0x4000, 109)):
            g.put(h + 0x2510, mask)
            check(action)
        assert g.half(bag + 28) == 5 and g.half(self.armor + 842) == 1
        g.write(h + 0x2520, "H", MED)
        g.run(0x2FAFC4, h)
        assert g.half(self.armor + 842) == DEFENSE and not g.half(h + 10380)
        assert g.get(h + 10320) & 0xC0 == 0x40 and g.half(bag + 28) == 4
        check(0)
        # The medicine is scoped to a single quest, including the other four doses.
        g.run(START, QUEST)
        assert not g.get(bag + 26)
        print("D2: personal medicine 0 -> 5 -> 4 -> 0; weak ice preserved", flush=True)
        return [0, 5, 4, 0]

    def pulses(self):
        g, a, h = self.g, self.a, self.h
        # One synthetic model joint. The actual AI marker and SDK world
        # allocator create the contacts. No collision geometry is claimed.
        joint, mapping = g.alloc(64), g.alloc(256)
        g.write(joint, "16f", 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 1., 70., 2., 1.)
        g.put(a + 1172, joint)
        g.put(a + 1176, mapping)
        # Bone 0 alone is valid. Other appearance and particle requests
        # cannot fabricate a second confirmed joint for the fixture.
        g.cpu.mem_write(mapping, bytes([0]) + bytes([255]) * 255)
        assert g.get(g.get(a) + 208) != 0
        g.replace(g.get(g.get(a) + 208), lambda obj, bone, *_: joint if obj == a and not bone else 0)
        g.replace(0xC1628, lambda obj, bone, *_: joint if obj == a and not bone else 0)
        self.tick(186)
        assert g.clips[-1] == 142
        speed, = unpack_from("<f", g.cpu.mem_read(g.get(a+5160)+920, 4))
        self.tick(186, 203)
        sequence = []
        first, stop = district_window(24, speed) if self.generation_g else (10, 32)
        for age in range(stop+2):
            self.opened.clear()
            self.tick(186, 204 + age*speed)
            pulses = [p for p, record in self.opened if record == self.row(17)]
            want = age in range(first, stop, 2)
            assert len(pulses) == int(want), (age, speed, pulses)
            if want:
                assert g.run(0x169328, pulses[0])
                self.select(pulses[0], 17)
                assert self.serial not in (v for _, v in sequence)
                sequence.append((204 + age*speed, self.serial))
            if age == first:
                self.freeze()
        assert len(sequence) == len(range(first, stop, 2))
        first, stop = district_window(25, speed) if self.generation_g else (0, 1)
        final = None
        for age in range(stop+1):
            self.opened.clear()
            self.tick(186, 360 + age*speed)
            emitted = [p for p, record in self.opened if record == self.row(18)]
            assert len(emitted) == int(age == first), (age, first, emitted)
            if emitted:
                [final] = emitted
                assert g.half(final+52) not in (v for _, v in sequence)
            if final and self.generation_g:
                assert bool(g.run(0x169328, final)) == (first <= age < stop), (age, first, stop)
        print(f"D2: MOT 142 x{speed} pulses {sequence}, independent final strike", flush=True)
        return sequence

    def freeze(self):
        g, h = self.g, self.h
        for off in (0x46C, 0x738):
            g.put(g.get(h) + off, g.get(g.get(h) + 520))
        # No 3D body or pose queue. GU's pending flag, restraint selection,
        # timer initialization and item release execute on the guest.
        for pc in (0x2FFD54, 0x281B4C):
            g.replace(pc)
        for skill in (15, 322, None, 60):
            assert self.start(skill=skill) == 1
            rec = self.settle()
            assert rec["defense"] == 1 and rec["toxin"] == 1, rec
            assert rec["ice"] == (0 if skill == 60 else 0x40), rec
            assert rec["freeze"] == int(skill not in (15, 322)), rec
            before = unpack_from("<f", g.cpu.mem_read(h + 10536, 4))[0]
            self.advance(1.)
            # GU 2F1FD0 preloads 1800 even when the skill blocked +10532.
            # A positive timer alone is not a restraint or a reason to cap it.
            assert before == 1800. and g.get(h + 10536) == 0x44E10000, (rec, before)
            if not rec["freeze"]:
                continue
            g.write(h + 9478, "H", 64)
            g.write(h + 9482, "H", 39)
            g.run(0x2BF3AC, h, 1, 0, until=0x2BF584)
            def remaining():
                return unpack_from("<f", g.cpu.mem_read(h + 10536, 4))[0]
            assert not g.get(h + 10532) and remaining() == 1800.
            self.advance(1.)
            assert remaining() == 600., (skill, remaining(), g.logs[-8:])
            g.write(h + 10536, "f", 599.)
            self.advance(1.)
            assert remaining() == 599.
            g.run(0x2F53CC, h, 0)
            assert remaining() == 0. and g.half(self.armor + 842) == 1
        print("D2: native restraint request, 64:39 initialization 1800 -> 600 and immunity", flush=True)

    def targets(self):
        g, h = self.g, self.h
        # Four local guest representations in the real SDK roster. This is
        # per-seat target selection, not a four-machine admission claim.
        team = [h] + [g.alloc(16000) for _ in range(4)]
        joints = {actor: g.alloc(64) for actor in team}
        manager, table = g.get(0x1885B58), g.get(h)
        mapping, transform = g.alloc(256), g.alloc(4)
        g.cpu.mem_write(mapping, b"\xff\xff\x02" + b"\xff" * 253)
        g.put(table + 208, transform)
        g.replace(transform, lambda who, bone, *_: joints.get(who, 0) if bone == 2 else 0)
        g.replace(g.get(table + 20), lambda who, *_: 0x1886BB8 if who in joints else 0)
        for i, actor in enumerate(team):
            g.cpu.mem_write(actor, self.empty)
            g.write(actor + 5078, "HHH", HP, HP, HP)
            g.put(actor + 1172, joints[actor])
            g.put(actor + 1176, mapping)
            g.write(joints[actor], "16f", 1., 0., 0., 0., 0., 1., 0., 0.,
                    0., 0., 1., 0., 3000. * i, 120., 200., 1.)
        g.write(manager + 28, "4I", *team[:4])
        self.tick(178)
        assert g.clips[-1] == 136
        self.tick(178, 245)
        groups, seen = [], set()
        speed, = unpack_from("<f", g.cpu.mem_read(g.get(self.a+5160)+920, 4))
        first, stop = district_window(15, speed) if self.generation_g else (8, 30)
        for age in range(stop+2):
            if age == first+2:
                g.put(manager + 32, team[4])
            if age == first+4:
                g.write(team[2] + 5078, "H", 0)
            if age == first+6:
                g.write(team[3] + 4180, "B", 0)
            if age == first+8:
                # Reappearing after a skipped pulse cannot inherit an old target.
                g.write(team[2] + 5078, "H", HP)
                g.write(team[3] + 4180, "B", 1)
            self.opened.clear()
            sample = 246 + age * (speed if self.generation_g else 1.)
            self.tick(178, sample)
            contacts = [p for p, record in self.opened if record == self.row(13)]
            expected = max(1, 4 - (age - first)//2) if age in range(first,stop,2) else 0
            assert len(contacts) == expected, (age, len(contacts), expected)
            if not contacts:
                continue
            serials = [g.half(p+52) for p in contacts]
            assert len(set(serials) - seen) == expected
            assert all(g.run(0x169328,p) for p in contacts)
            seen.update(serials)
            groups.append((sample, serials))
            if age == stop-2:
                self.select(contacts[0], 13)
                self.freeze()
        waves = len(range(first,stop,2))
        assert len(groups) == waves and len(seen) == waves + 6
        g.write(manager + 28, "4I", 0, 0, 0, 0)
        print(f"D2: MOT 136 admitted {waves} waves at 4/3/2/1 slots, {len(seen)} serials", flush=True)
        return groups

def replay(args, data):
    from verify_d2_combat import body_windows
    arena = Arena(args, data)
    observed = []
    def form(stage, slot, hp, attack, defense):
        g = arena.g
        status = g.get(arena.a + 5160)
        g.put(status + 880, hp)
        arena.tick(slot)
        assert any(f"[em115-action] slot={slot} phase={stage} " in s for _, s in g.logs), g.logs[-5:]
        g.run(0xC0528, arena.a)
        rates = unpack_from("<ff", g.cpu.mem_read(status + 900, 8))
        assert abs(rates[0] - attack) < 1e-5 and abs(rates[1] - defense) < 1e-6, rates
    form(0, 129, 30000, 20.5, .40)
    # MOT 140:88 opens 145:10. Physical channels carry an exact serial.
    arena.capture(182, 140, 88, 9)
    arena.verify_ice(False, True)
    form(1, 131, 20000, 20.5, .40)
    if arena.generation_g:
        observed.extend(body_windows(arena.g, arena.a, arena.hde, rate=1.05))
    arena.capture(182, 140, 88, 9)
    arena.verify_ice(False, True)
    form(2, 136, 10000, 20.5, .40)
    arena.capture(182, 140, 88, 9)
    arena.verify_ice(True, True)
    arena.reject()
    arena.guard()
    timer = arena.clock()
    # 145:6 has no ice damage but gains frost on the final phase.
    arena.capture(180, 138, 96, 5)
    arena.verify_ice(True, False)
    series = arena.pulses()
    arena.capture(182, 140, 88, 9)
    allocation = arena.medicine()
    targets = arena.targets()
    return dict(receipts=arena.receipts, timer=timer, pulses=series, pouch=allocation,
                targets=targets, accelerated=observed)
