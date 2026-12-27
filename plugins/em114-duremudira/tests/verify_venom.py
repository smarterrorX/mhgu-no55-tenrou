"""Replay GU poison and confirm unmodified bowgun damage and status on every SDK."""
import json
from pathlib import Path
from struct import pack, unpack
from unicorn import UC_HOOK_CODE
from unicorn.arm_const import UC_ARM_REG_S0, UC_ARM_REG_S16, UC_ARM_REG_S20
from verify_erosion import fixture, replay_parser, SAVE, character_save, select_character

KINDS = (0, 1, 2, 3, 4, 6, 7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 18)
ICE, THUNDER = 0x200, 0x40
POISON, SLEEP, PARA, BLAST = 2, 1, 4, 0x20000
SHOT_VT = {4: 0x174BDC4, 6: 0x174C694, 10: 0x174E9E0}
AMMO = {THUNDER: (17, 52, 59, 60), ICE: (18, 53, 61, 62)}


def f32(value):
    return unpack('<f', pack('<f', value))[0]


def expected(kind, rank):
    # Compute from the 11.8.1 baseline, independently of the runtime table.
    if kind in (4, 6):
        return 0
    if kind == 10:
        old = (5, 7, 9)
    elif kind in (1, 11, 17):
        old = (7, 10, 13)
    elif kind in (0, 2, 12):
        old = (16, 22, 28)
    else:
        old = (10, 14, 18)
    return (old[rank] * 13 + 5) // 10


def check(args):
    g, a, m, s, quest, hit, tick, rate = fixture(args)
    assert not any('[em114-ammo] element=' in msg for _, msg in g.logs)
    dt = g.get(m + 30188)
    zone = g.run(0xBAB60, m, 0)
    standard_zone = bytes([60, 60, 10, 25, 40, 50, 75, 100, 100])
    g.cpu.mem_write(zone, standard_zone)
    g.replace(0x173944, lambda mgr, obj, value, *_: value)
    g.write(m + 28, "f", 1.)
    g.write(m + 5164, "f", 1.)
    g.write(s + 904, "4f", 1., 1., 1., 1.)
    g.write(s + 958, "H", 4000)
    g.write(g.get(dt + 104), "H", 4000)
    tune = g.alloc(64)
    g.put(dt + 152, tune)
    g.write(tune, "8h", 48, 600, 5, 120, 24, 192, 7, 10)
    nan = g.alloc(512)
    g.write(nan, "32f", *[1.] * 32)
    g.replace(0xBAAAC, lambda *_: nan)
    g.replace(0x13EFDAC, lambda addr, size, *_: g.cpu.mem_write(addr, bytes(size)))
    g.replace(0x9DD40)
    g.write(g.get(0x2126764) + 104, 'f', 1.)
    rng = [(x, y, bool(g.run(0x302208, x, y))) for x in range(3) for y in range(10)]
    good = next((x, y) for x, y, ok in rng if ok)
    miss = next((x, y) for x, y, ok in rng if not ok)
    assert len([ok for x, y, ok in rng if ok]) == 10
    print('Native status selector: 10 of 30 input pairs accepted.', flush=True)

    # Read-only ARM probes. Keep the physical and elemental floats separate
    # until the real GU addition, then check the integer at the HP debit.
    trace, ammo = [], []
    def observe(cpu, pc, *_):
        def value(reg):
            return unpack('<f', pack('<I', cpu.reg_read(reg)))[0]
        if pc == 0x178660:
            trace.append(pc)
        elif pc == 0x1774F8:
            trace.append((value(UC_ARM_REG_S16), value(UC_ARM_REG_S20)))
        else:
            trace.append(value(UC_ARM_REG_S0))
    for pc in (0x178660, 0x1774F8, 0x177500):
        g.cpu.hook_add(UC_HOOK_CODE, observe, begin=pc, end=pc)

    def equip(item, rank=0):
        g.files[SAVE] = character_save({}, equipment=item, upgrade=rank)
        select_character(g, 0)
        kind = item % 20
        g.write(g.get(a + 5060) + 1236, 'B', kind if kind in SHOT_VT else 0)
        g.put(g.get(a) + 740, g.get(SHOT_VT.get(kind, 0x1749A88) + 740))

    def probe(element, roll=good, *, hand=0, shot=False, crit=False, scale=1., extra=0, value=40,
              shot_class=None, row=None, valid_owner=True):
        g.write(a + 9506, 'HB', roll[0], (roll[1] + 1) & 0xff)
        g.write(s + 904, 'f', 1.)
        shell_hit = None
        def configure(h):
            nonlocal shell_hit
            g.put(h + 72, element)
            g.write(h + 80, 'H', value if element else 0)
            g.write(h + 148, 'f', scale)
            if crit:
                g.write(h + 144, 'HH', 100, 20)
            if shot:
                shell_hit = h
                # The shared fixture starts from a melee HDP template.
                # Select the native shot hitzone branch explicitly.
                g.put(h + 48, 0x20001 | extra)
                shell = g.get(h + 12)
                g.write(shell + 5534, 'HB', *roll)
                # Restore GU's own class and ammunition lookups. 46B70C
                # references the descriptor populated by the weapon.
                g.cpu.hook_del(g.traps.pop(0x4A1B38))
                data = g.alloc(48)
                g.put(shell + 4972, data)
                bow = g.cpu.mem_read(g.get(a + 5060) + 1236, 1)[0] == 10
                family = (52 if bow else 42) if shot_class is None else shot_class
                code = (41 if bow else AMMO.get(element & 0x2f0, (0,))[0]) if row is None else row
                g.write(data + 4, 'III', family, code, a if valid_owner else 0)
                # A later player animation must not change an in-flight arrow.
                other = miss if roll == good else good
                g.write(a + 9506, 'HB', other[0], other[1]+1)
        trace.clear()
        amount = hit(extra=extra, hand=hand, shot=shot, configure=configure)
        if shot:
            assert trace and trace[0] == 0x178660, trace
            assert g.half(shell_hit + 80) == (value if element else 0)
        return amount, g.half(s + 1226)

    def settle():
        g.run(0x97DDC, m)
        g.run(0x9D67C, m)

    def gunner(item, rank, own):
        # Use a fractional case where scaling an integer payload early
        # cannot stand in for scaling the post-hitzone float.
        other = THUNDER if own == ICE else ICE
        baseline = None
        for element, value, hz in ((0, 0, 25), (own, 40, 25), (own, 13, 37),
                                   (own, 13, 0), (other, 40, 25)):
            g.cpu.mem_write(zone, bytes([60, 20, 60, hz, hz, hz, hz, hz, 100]))
            before = g.get(s + 880)
            queued, poison = probe(element, shot=True, value=value)
            _, (physical, actual), total = trace
            settle()
            assert queued == before - g.get(s + 880) == int(total)
            assert total == f32(physical + actual)
            if baseline is None:
                baseline = physical
            assert physical == baseline and physical > 0
            assert poison == 0, (item, rank, element, poison)
            basic = f32(value * f32(hz / 100))
            assert abs(actual - basic) < 1e-5, (item, rank, element, value, hz, basic, actual)
            ammo.append(dict(item=item, level=rank + 1, flags=element, payload=value,
                             hitzone=hz, physical=physical, element=actual, poison=poison,
                             actual_debit=queued, target_debit=int(f32(physical + basic)),
                             matched=abs(actual - basic) < 1e-5))
        g.cpu.mem_write(zone, standard_zone)

    def shot_scope(kind, element):
        # Basic shot has a payload of 40. The native ice/thunder zones are
        # 50%/75%. Compare against the other element on the same weapon.
        baseline = 20. if element == ICE else 30.
        other = THUNDER if element == ICE else ICE
        poison = expected(kind, 0)
        for row in AMMO[element]:
            assert probe(element, shot=True, row=row)[1] == poison
            assert abs(trace[1][1] - baseline) < 1e-5, (kind, element, row, trace)
        for invalid in (dict(row=0), dict(row=AMMO[other][0]), dict(shot_class=41),
                        dict(valid_owner=False), dict(extra=1 << 27)):
            assert probe(element, shot=True, **invalid)[1] == 0, invalid
            assert trace[1][1] == baseline, (kind, element, invalid, trace)
        assert probe(ICE | THUNDER, shot=True)[1] == 0
        assert trace[1][1] == 50.
        for critical in (False, True):
            g.replace(0x2864C4, lambda actor, sid, *_: int(critical and sid == 149))
            normal = f32(baseline * (f32(1.30) if critical else 1.))
            _, dose = probe(element, shot=True, crit=critical)
            physical, amount = trace[1]
            assert abs(amount - normal) < 1e-5 and dose == poison, (kind, critical, trace)
            assert probe(other, shot=True, crit=critical)[1] == 0
            assert trace[1][0] == physical
            untouched = f32((50. - baseline) * (f32(1.30) if critical else 1.))
            assert abs(trace[1][1] - untouched) < 1e-5
        g.replace(0x2864C4)
        # A native status channel must retain GU's own buildup.
        assert probe(element | POISON, shot=True)[1] == 40
        assert trace[1][1] == baseline
        # The target's poison immunity must not block direct ice damage.
        g.put(quest + 224, 11010015)
        g.put(m + 46576, 114)
        assert probe(element, shot=True)[1] == 0
        assert abs(trace[1][1] - baseline) < 1e-5
        g.put(m + 46576, 57)
        g.put(quest + 224, 10101)

    equip(16700)
    for pc in (0xA231C, 0xAAB20, 0x9D67C):
        g.run(pc, m)
    sample = []
    for i in range(3):
        before = g.get(s + 880)
        direct, dose = probe(ICE)
        assert dose == 21, (direct, dose, g.logs[-4:])
        settle()
        assert before - g.get(s + 880) == direct
        sample.append((direct, g.half(s + 23700), g.half(s + 24072) & 2))
    assert [p[1] for p in sample[:2]] == [21, 42] and sample[2][2], sample
    before = g.get(s + 880)
    for _ in range(10):
        g.run(0xA2664, m)
        if g.half(s + 23910):
            settle()
    assert before - g.get(s + 880) == 7
    print('Native queue -> threshold -> tick:', sample, 'tick HP -7', flush=True)

    records = []
    for kind in KINDS:
        shot = kind in (4, 6, 10)
        for route, flag in ((0, ICE), (40, THUNDER)):
            item = 16700 + route + kind
            for rank in range(3):
                equip(item, rank)
                raw, none = probe(0, shot=shot)
                fail, skipped = probe(flag, miss, shot=shot)
                main, dose = probe(flag, shot=shot)
                if kind == 10:
                    assert trace[1][1] == (20. if flag == ICE else 30.)
                    assert probe(flag, shot=True, shot_class=42)[1] == 0
                    assert probe(flag, shot=True, valid_owner=False)[1] == 0
                assert none == skipped == 0 and main == fail > raw > 0, (item, rank, raw, fail, main, skipped, none)
                assert dose == expected(kind, rank), (item, rank, dose)
                assert probe(THUNDER if flag == ICE else ICE, shot=shot)[1] == 0
                if kind == 11:
                    assert probe(flag, hand=1) == (main, dose)
                    assert probe(flag, hand=1, extra=1 << 27)[1] == 0
                if kind in (4, 6):
                    gunner(item, rank, flag)
                    if rank == 0:
                        shot_scope(kind, flag)
                records.append(dict(item=item, level=rank+1, physical=raw, with_element=main,
                                    failed_roll=fail, poison=dose))
            equip(16720 + kind, 2)
            assert probe(flag, shot=shot)[1] == 0
            if shot:
                assert trace[1][1] == (20. if flag == ICE else 30.)
        print('W%02d all tiers, both routes and legacy alias OK' % kind, flush=True)

    # 176AD0 accepts independent channel flags, but uses a shared attack
    # amount. A pre-existing coating or status must win without extra poison.
    # These are injected hit fields, not a claim about stock weapon records.
    equip(16700)
    for flag, damage in ((0, 60), (0x10, 70), (THUNDER, 90), (ICE, 80)):
        for index, ailment in enumerate((POISON, PARA, BLAST)):
            amount, _ = probe(flag | ailment)
            queued = [g.half(s + 1202 + 2 * slot) for slot in (12, 13, 15)]
            assert amount == damage and queued == [40 * (i == index) for i in range(3)], (
                flag, ailment, amount, queued)
    print("GU 176AD0: 12 native channels, no duplicate buildup.")

    equip(16708)
    assert [bool(probe(ICE, (x, y))[1]) for x, y, _ in rng] == [ok for _, _, ok in rng]
    for seed in range(3):
        assert bool(probe(ICE, (seed, 255))[1]) == bool(g.run(0x302208, seed, 255))
    # GU 176AD0 retains one point for an enabled status if the positive
    # source amount rounds to zero. A malformed negative factor is ignored
    # by our supplemental channel, without rewriting the native damage.
    for scale, units in ((1., 13), (.5, 6), (.01, 1), (0., 1)):
        assert probe(POISON, scale=scale, value=13)[1] == units
        assert probe(ICE, scale=scale)[1] == units
    assert probe(ICE, scale=-1.)[1] == 0
    for scale in (1., 0.):
        assert probe(ICE, value=0, scale=scale)[1] == 0
        assert probe(POISON, value=0, scale=scale)[1] == 0
    for skill, expected_dose in ((78, 16), (79, 15), (80, 11), (148, 15)):
        g.replace(0x2864C4, lambda actor, sid, *_: int(sid == skill))
        got = probe(ICE, crit=(skill == 148))
        assert got[1] == expected_dose, (skill, got, expected_dose)
    for abil in ({148}, {148, 150}, {150}):
        g.replace(0x2864C4, lambda actor, sid, *_: int(sid in abil))
        assert probe(ICE, crit=True)[1] == (15 if 148 in abil else 13)
        assert probe(ICE, crit=False)[1] == 13
    g.replace(0x2864C4)
    g.write(m + 29728, 'B', 0)
    # The local shooter must contribute the same signed queue delta to HitSync.
    assert probe(ICE)[1] == 13
    g.write(m + 29728, 'B', 1)
    for kind in (4, 6, 10):
        equip(16700 + kind)
        assert probe(POISON, shot=True)[1] == 40
        for status in (SLEEP, PARA, BLAST):
            assert probe(status, shot=True)[1] == 0
        assert probe(ICE | POISON, shot=True)[1] == 40
        assert probe(ICE, shot=True)[1] == (7 if kind == 10 else 0)
    equip(16700)
    for quest_id in (11010015, 11010016, 11010017):
        g.put(quest + 224, quest_id)
        for species in (114, 57, 114):
            g.put(m + 46576, species)
            assert probe(ICE)[1] == (21 if species == 57 else 0)
    assert len(records) == 102
    assert len(ammo) == 60
    missing = sum(not row["matched"] for row in ammo)
    if args.output:
        args.output.write_text(json.dumps(dict(rows=records, threshold=sample, tick=7, rolls=rng,
                                               element_service="native",
                                               gunner=ammo, gunner_mismatches=missing),
                                          indent=2) + '\n', encoding='utf8')
    print('102 active tiers, both hands, 17 legacy aliases, skills, coatings, ownership and immunity OK.')
    assert not missing, (missing, "unexpected modification of native bowgun damage")
    assert sum(row["poison"] > 0 for row in records) == 90
    print('GU 178660: 60 bowgun probes, native damage and zero supplemental poison.', flush=True)


if __name__ == '__main__':
    cli = replay_parser(__doc__, 'native', 'sdk', 'plugin')
    cli.add_argument('--output', type=Path)
    check(cli.parse_args())
