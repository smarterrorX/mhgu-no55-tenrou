"""Measure paid GU venom ticks on the real poison clock and grade parameter bank."""
from hashlib import sha256
from pathlib import Path
from struct import unpack_from
import gc
import json

from unicorn import UC_HOOK_CODE
from unicorn.arm_const import UC_ARM_REG_R1

from tenrou import TIERS, attack_rate, difficulty_table, read_member, strikes
from tenrou_replay import contact_parser
from verify_toxin import QUEST, START, UPDATE, VENOM_HOOKS, load

FLAGS = 0x10010000
DEADLY, STRONG = 0x10000000, 0x10000
CLOCK = 0x2A49C0


def parameters(g, romfs):
    # 29A7E0 assigns the quest common FUP to +0x2638. Retain the real
    # 282828 -> virtual 76 -> 3CBF90 lookup, including the reset at 2F5170.
    data = read_member(romfs / "nativeNX/arc/player/quest/com.arc", r"player\param\pl_com", 0x496F8F22)
    magic, version, ints, floats = unpack_from("<4s3I", data)
    assert (magic, version, ints, floats) == (b"FUP\0", 2, 22, 122)
    bank = data[20 + 4 * ints:20 + 4 * (ints + floats)]
    assert unpack_from("<6f", bank, 12 * 4)[::2] == (60., 40., 24.)
    handle, rows = g.alloc(128), g.alloc(len(bank))
    g.put(handle, 0x17543D8)
    assert g.get(g.get(handle) + 76) == 0x3CBF90
    g.put(handle + 104, floats)
    g.put(handle + 116, rows)
    g.cpu.mem_write(rows, bank)
    return handle


class Hunt:
    def __init__(self, args, number, mode, species=114, reference=None):
        # Supplying the previous NRO is optional. The grade controls below
        # always run with this release installed, including the queen.
        hooks = VENOM_HOOKS
        if reference:
            from argparse import Namespace
            args = Namespace(**vars(args))
            args.plugin = reference
            hooks = ()
        self.hit, g, h, self.armor = load(args, mode, number=number, extra_hooks=hooks, species=species)
        self.g, self.h, self.number, self.mode = g, h, number, mode
        self.table = parameters(g, args.romfs)
        self.source, self.paid = [], []
        for pc, target in ((0x2A4B20, self.source), (0x2F0C9C, self.paid)):
            def record(cpu, _pc, _size, _user, out=target):
                delta = cpu.reg_read(UC_ARM_REG_R1)
                out.append((1 << 32) - delta if delta >= 0x80000000 else -delta)
            g.cpu.hook_add(UC_HOOK_CODE, record, begin=pc, end=pc)

    def f32(self, offset):
        return unpack_from("<f", self.g.cpu.mem_read(self.h + offset, 4))[0]

    def hp(self):
        return self.g.half(self.h + 5078)

    def arrive(self, row, skill=None, *, fresh=True, rate=1., before_apply=None, hp=320, defence=2400, thunder=0):
        g, h = self.g, self.h
        if fresh:
            g.run(START, QUEST)
        self.hit(row, skill, defence=defence, hp=hp, fresh=fresh, rate=rate, thunder=thunder, damage_only=True)
        g.put(h + 9784, self.table)
        if before_apply:
            before_apply(g, h)
        g.run(0x2EE508, h)
        self.source.clear()
        self.paid.clear()
        return self.hp()

    def step(self, ticks=1., lethal=False):
        self.g.write(self.h + 28, "f", ticks)
        self.g.run(CLOCK, self.h, until=0x2A5974 if lethal else 0x2A4B48)

    def due(self, expected, *, raw=2, lethal=False, blocked=False):
        old = self.hp()
        self.g.write(self.h + 10388, "f", 1.)
        self.source.clear()
        self.paid.clear()
        self.step(lethal=lethal)
        assert self.source == [raw], (self.source, expected)
        # 2F0C9C dispatches virtual +1264. GU 2A451C rejects negative
        # requests at 2A4564 for the completed/failed quest states. Check
        # both the exact request and the exact HP change independently.
        assert self.paid == ([expected] if expected else []), self.paid
        assert self.g.run(0x3A5ED0, QUEST, 0, 1) == int(blocked)
        assert old - self.hp() == (0 if blocked else expected), (old, self.hp(), expected, self.paid)

    def timeline(self, row, skill, rate, scaled, step=1):
        g, h = self.g, self.h
        start = self.arrive(row, skill, rate=rate)
        assert start > 160
        grade = STRONG if skill == 1 or unpack_from("<Q", row, 16)[0] == 1 << 16 else DEADLY
        interval = 40 if grade == STRONG else 24
        raw = 4 if skill == 2 else 2
        assert (g.half(h + 10380), g.get(h + 0x2770) & FLAGS) == (16, grade)
        assert self.f32(10384) == 60 and self.f32(10388) == interval
        thunder = g.get(h + 10320) & 0x30
        actual = []
        # Pulse 40 (or 24) lands on frame 960 when dose has just reached 0.
        for frame in range(step, 961, step):
            self.step(step)
            counts = frame // interval
            expected = (counts * raw * 3 + 5) // 10 if scaled else counts * raw
            assert len(self.source) == counts and start - self.hp() == expected, (
                self.number, self.mode, skill, frame, start, self.hp(), expected, self.source, self.paid)
            assert g.half(h + 10380) == 16 - frame // 60
            assert self.f32(10384) == 60 - frame % 60
            assert self.f32(10388) == interval - frame % interval
            if not frame % interval:
                actual.append(expected - sum(actual))
        assert self.source == [raw] * (960 // interval)
        assert self.paid == [v for v in actual if v], self.paid
        self.step(step)
        assert not g.get(h + 0x2770) & FLAGS and not g.half(h + 10380)
        assert g.get(h + 10320) & 0x30 == thunder
        assert sum(self.paid) == start - self.hp()
        return dict(quest=self.number, mode=self.mode, skill=skill, step=step, post_hit_hp=start,
                    grade=hex(grade), dose=16, interval=interval, turns=len(self.source),
                    raw=sum(self.source), paid=sum(self.paid), thunder=thunder, losses=actual)


def edges(t, rows):
    g, h = t.g, t.h
    row = rows[0]
    scene = g.get(0x188CA48)

    def mismatch(g, h):
        last = (g.cpu.mem_read(h + 12776, 1)[0] + 19) % 20
        p = h + 12778 + 2 * last
        g.write(p, "H", g.half(p) ^ 1)

    t.arrive(row, before_apply=mismatch)
    t.due(2)
    t.arrive(row, before_apply=lambda game, p: game.write(p + 12834, "h", 0))
    assert not g.half(h + 10380) and not g.get(h + 0x2770) & FLAGS
    # A native strong dose does not inherit the incoming severe classification.
    t.arrive(row, before_apply=lambda game, p: game.write(p + 12832, "2h", 16, 0))
    assert g.get(h + 0x2770) & FLAGS == STRONG
    t.due(2)
    # Adam may reduce the actual positive severe dose before 2F4448.
    t.arrive(row, before_apply=lambda game, p: game.write(p + 12834, "h", 8))
    assert g.half(h + 10380) == 8
    t.due(1)
    # Refresh the same pool. The second pulse rounds down, not up.
    t.arrive(row, fresh=False)
    assert g.half(h + 10380) == 24
    t.due(0)
    t.due(1)
    g.run(0x2F51D8, h)
    assert not g.half(h + 10380)
    t.arrive(row, fresh=False)
    t.due(1)
    # An unrelated poison additive invalidates attribution in either order.
    g.run(0x2F4448, h, 10, 0, 0)
    assert g.half(h + 10380) == 26
    t.due(2)
    g.run(0x2F51D8, h)
    g.run(0x2F4448, h, 10, 0, 0)
    t.arrive(row, fresh=False)
    assert g.half(h + 10380) == 26
    t.due(2)
    # An environment debit of the same value reaches the same callee
    # but must not be classified as poison or advance the rounding clock.
    old = t.arrive(row)
    assert g.run(0x2F4930, h, 0xFFFFFFFE) == 0 and t.hp() == old - 2
    t.due(1)
    for at, fmt in ((5220, "f"), (5232, "I")):
        t.arrive(row)
        g.write(h + at, fmt, 1)
        t.due(0)
        g.write(h + at, fmt, 0)
        t.due(1)
    # After a cart the second pulse cannot carry into the new hunter.
    t.arrive(row)
    t.due(1)
    g.write(h + 5078, "H", 1)
    t.due(0)
    t.due(1, lethal=True)
    assert not t.hp()
    t.arrive(row)
    t.due(1)
    # An existing authenticated dose keeps its loss in the entrance area
    # and victory sequence. Neither permits a fresh claim.
    for area, state in ((0, 2), (1, 3)):
        t.arrive(row)
        g.write(h + 4180, "B", area)
        g.write(scene + 73, "B", area)
        g.put(QUEST + 80, state)
        g.put(QUEST + 236, 0x20 if state == 3 else 0)
        g.put(QUEST + 240, 114)
        g.run(UPDATE, QUEST)
        t.due(1, blocked=state == 3)
        g.run(0x2F51D8, h)
        t.arrive(row, fresh=False)
        t.due(2, blocked=state == 3)
        g.put(QUEST + 80, 2)
        g.put(QUEST + 236, 0)
        g.write(scene + 73, "B", 1)
    # New identity, mismatched descriptors and invalid maps cannot inherit.
    desc = g.get(QUEST + 164)
    for live, packed, location in ((11010015, 11010015, 87), (11010017, 11010015, 87),
                                   (11010017, 11010017, 71), (11010017, 11010017, 74), (40416, 40416, 87)):
        t.arrive(row)
        g.put(QUEST + 224, live)
        g.put(desc + 8, packed)
        g.write(desc + 16, "B", location)
        t.due(2)
        g.put(QUEST + 224, t.number)
        g.put(desc + 8, t.number)
        g.write(desc + 16, "B", 87)
    t.arrive(row)
    g.put(QUEST + 80, 5)
    t.due(2, blocked=True)
    g.put(QUEST + 80, 2)
    t.arrive(row)
    g.run(START, QUEST)
    t.due(2)
    # A proxy handler or background thread cannot claim this local tick.
    t.arrive(row)
    g.replace(0x276278, lambda *_: 0)
    t.due(2)
    g.replace(0x276278, lambda *_: h)
    t.due(1)
    t.arrive(row)
    g.thread += 4
    t.due(2)
    g.thread -= 4
    t.due(1)
    # No reduction of the 149 direct hit cap or the fatal 300-power beams.
    assert t.arrive(rows[3], rate=6.1, defence=200, hp=150, thunder=-20) == 1
    t.due(1, lethal=True)
    assert t.arrive(rows[38], rate=6.1, defence=441, hp=150) == 0
    assert not g.half(h + 10380)
    print("Cure, mixed grade, unrelated damage, protection, cart, scene and serial controls passed.")


def run(args):
    nx = args.romfs / "nativeNX"
    rows = strikes(args.native)
    queen = strikes(nx, 0x401)
    nan = difficulty_table(nx)
    samples = []
    for tier in TIERS:
        rate = attack_rate(nan, args.native, tier.number, 114)
        for mode in (0, 2, 1):
            t = Hunt(args, tier.number, mode)
            roster = [(0, None), (0, 1), (0, 2), (52, None)]
            if mode == 1:
                # HD-marked beam suppresses ordinary drain. Its clock is
                # tested separately by verify_toxin.
                t.arrive(rows[23], rate=rate)
                assert t.g.half(t.armor + 842) == 1 and t.g.half(t.h + 10380) == 1
                for _ in range(24):
                    t.step()
                assert not t.source and not t.paid
            else:
                roster.append((23, None))
            for index, skill in roster:
                rec = t.timeline(rows[index], skill, rate, True)
                samples.append(dict(rec, hde=index, scope="current"))
            if tier.number == 11010017 and mode == 2:
                samples.append(dict(t.timeline(rows[0], None, rate, True, 2), hde=0, scope="current"))
                edges(t, rows)
            print(f"{tier.number} mode={mode}: {len(roster)} complete clocks passed.", flush=True)
            del t
            gc.collect()
    for species, data, index, skill in ((0x401, queen, 2, None), (0x401, queen, 3, None),
                                        (0x401, queen, 2, 1)):
        t = Hunt(args, 11010015, 2, species)
        rec = t.timeline(data[index], skill, 1., False)
        samples.append(dict(rec, hde=index, scope="queen"))
        del t
        gc.collect()
    if args.reference:
        baseline = Hunt(args, 11010015, 2, reference=args.reference)
        for skill in (None, 1, 2):
            rec = baseline.timeline(rows[0], skill, TIERS[0].attack, False)
            now = next(v for v in samples if v["scope"] == "current" and v["quest"] == 11010015
                       and v["skill"] == skill and v["mode"] == 2 and v["hde"] == 0)
            for field in ("post_hit_hp", "grade", "dose", "interval", "turns", "raw", "thunder"):
                assert now[field] == rec[field], (field, now, rec)
            samples.append(dict(rec, hde=0, scope="previous"))
    if args.output:
        plugin = args.plugin or args.native / "plugins/em114_duremudira.nro"
        summary = {k: sha256(f.read_bytes()).hexdigest() for k, f in (
            ("plugin", plugin), ("sdk", args.sdk), ("elf", args.elf), ("quest_com", nx / "arc/player/quest/com.arc"))}
        if args.reference:
            summary["reference"] = sha256(args.reference.read_bytes()).hexdigest()
        with args.output.open("x", encoding="utf8") as fd:
            json.dump(dict(inputs=summary, clocks=samples, controls=True), fd, indent=2)
    print(f"{len(samples)} natural GU clocks, observed poison pulses and actual HP deltas.")


if __name__ == "__main__":
    cli = contact_parser(__doc__)
    cli.add_argument("--reference", type=Path, help="Optional previous player NRO with native poison loss")
    run(cli.parse_args())
