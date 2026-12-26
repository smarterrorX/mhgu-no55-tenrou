"""Use the built NRO to apply a second channel. Separate native flag controls from elemental-only probes."""
import json
from pathlib import Path
from verify_erosion import fixture, replay_parser, SAVE, character_save, select_character

KINDS = (0, 1, 2, 3, 4, 6, 7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 18)
ICE, THUNDER = 0x200, 0x40
POISON, SLEEP, PARA, BLAST = 2, 1, 4, 0x20000


def expected(kind, rank):
    if kind in (4, 6, 10):
        return [5, 7, 9][rank]
    if kind in (1, 11, 17):
        return [7, 10, 13][rank]
    if kind in (0, 2, 12):
        return [16, 22, 28][rank]
    return [10, 14, 18][rank]


def check(args):
    g, a, m, s, quest, hit, tick, rate = fixture(args)
    dt = g.get(m + 30188)
    zone = g.run(0xBAB60, m, 0)
    g.cpu.mem_write(zone, bytes([60, 60, 10, 25, 40, 50, 75, 100, 100]))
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

    def equip(item, rank=0):
        g.files[SAVE] = character_save({}, equipment=item, upgrade=rank)
        select_character(g, 0)

    def probe(element, roll=good, *, hand=0, shot=False, crit=False, scale=1., extra=0, value=40):
        g.write(a + 9506, 'HB', roll[0], (roll[1] + 1) & 0xff)
        g.write(s + 904, 'f', 1.)
        def configure(h):
            g.put(h + 72, element)
            g.write(h + 80, 'H', value if element else 0)
            g.write(h + 148, 'f', scale)
            if crit:
                g.write(h + 144, 'HH', 100, 20)
            if shot:
                g.write(g.get(h+12) + 5534, 'HB', *roll)
                # A later player animation must not change an in-flight arrow.
                other = miss if roll == good else good
                g.write(a + 9506, 'HB', other[0], other[1]+1)
        amount = hit(extra=extra, hand=hand, shot=shot, configure=configure)
        return amount, g.half(s + 1226)

    def settle():
        g.run(0x97DDC, m)
        g.run(0x9D67C, m)

    equip(16700)
    for pc in (0xA231C, 0xAAB20, 0x9D67C):
        g.run(pc, m)
    sample = []
    for i in range(3):
        before = g.get(s + 880)
        direct, dose = probe(ICE)
        assert dose == 16, (direct, dose, g.logs[-4:])
        settle()
        assert before - g.get(s + 880) == direct
        sample.append((direct, g.half(s + 23700), g.half(s + 24072) & 2))
    assert [p[1] for p in sample[:2]] == [16, 32] and sample[2][2], sample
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
                assert none == skipped == 0 and main == fail > raw > 0, (item, rank, raw, fail, main, skipped, none)
                assert dose == expected(kind, rank), (item, rank, dose)
                assert probe(THUNDER if flag == ICE else ICE, shot=shot)[1] == 0
                if kind == 11:
                    assert probe(flag, hand=1) == (main, dose)
                    assert probe(flag, hand=1, extra=1 << 27)[1] == 0
                records.append(dict(item=item, level=rank+1, physical=raw, with_element=main,
                                    failed_roll=fail, poison=dose))
            equip(16720 + kind, 2)
            assert probe(flag, shot=shot)[1] == 0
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
    for scale, units in ((1.,10),(.5,5),(.01,1),(0.,1)):
        assert probe(POISON, scale=scale, value=10)[1] == units
        assert probe(ICE, scale=scale)[1] == units
    assert probe(ICE, scale=-1.)[1] == 0
    assert probe(ICE, value=0)[1] == 0
    for skill, expected_dose in ((78, 13), (79, 12), (80, 9), (148, 12)):
        g.replace(0x2864C4, lambda actor, sid, *_: int(sid == skill))
        got = probe(ICE, crit=(skill == 148))
        assert got[1] == expected_dose, (skill, got, expected_dose)
    g.replace(0x2864C4)
    g.write(m + 29728, 'B', 0)
    # The local shooter must contribute the same signed queue delta to HitSync.
    assert probe(ICE)[1] == 10
    g.write(m + 29728, 'B', 1)
    for kind in (4, 6, 10):
        equip(16700 + kind)
        assert probe(POISON, shot=True)[1] == 40
        for status in (SLEEP, PARA, BLAST):
            assert probe(status, shot=True)[1] == 0
        assert probe(ICE | POISON, shot=True)[1] == 40
        assert probe(ICE, shot=True)[1] == 5
    equip(16700)
    for quest_id in (11010015, 11010016, 11010017):
        g.put(quest + 224, quest_id)
        for species in (114, 57, 114):
            g.put(m + 46576, species)
            assert probe(ICE)[1] == (16 if species == 57 else 0)
    assert len(records) == 102
    if args.output:
        args.output.write_text(json.dumps(dict(rows=records, threshold=sample, tick=7, rolls=rng),
                                          indent=2) + '\n', encoding='utf8')
    print('102 active tiers, both hands, 17 legacy aliases, skills, coatings, ownership and immunity OK.')


if __name__ == '__main__':
    cli = replay_parser(__doc__, 'native', 'sdk', 'plugin')
    cli.add_argument('--output', type=Path)
    check(cli.parse_args())
