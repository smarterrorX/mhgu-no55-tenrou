"""Compare packaged strikes against GU HDE/HDS data and replay hunter damage."""
import csv
from itertools import product
import math

from tenrou import TIERS, attack_rate, difficulty_table, read_member, strikes, u16
from tenrou_replay import contact_parser
from verify_senses import receiver


def verify(romfs, native, elf, output, plugin, sdk):
    nx = romfs / "nativeNX"
    levels = difficulty_table(nx)

    def rate(folder, number, kind, expected):
        value = attack_rate(levels, folder, number, kind)
        assert math.isclose(value, expected, abs_tol=1e-6)
        return value

    ex = rate(nx, 41816, 1031, 14)
    g = rate(nx, 11431, 84, 10)
    addons = [(t.number, rate(native, t.number, 114, t.attack)) for t in TIERS]
    bloodbath = [u16(row, 4) for row in strikes(nx, 1031)]
    nakarkos = read_member(nx / 'arc/enemy/em084_00.arc', r'shell\em\em084_00_shell31\em084_00_31_hitdata')
    assert len(nakarkos) == 128 and [u16(nakarkos, i) for i in (20, 76)] == [250, 250]
    assert max(bloodbath) == 140 and 40 in bloodbath
    print(f'Bloodbath EX example 40 x {ex:g} = {40*ex:g}, HDE max {140*ex:g}. '
          f'Nakarkos G shell31: 250 x {g:g} = {250*g:g} per record.')
    rows = strikes(native)
    assert len(rows) == 63
    assert [i for i, r in enumerate(rows) if u16(r, 4) > 120] == [38, 39, 41, 49]
    game = elf.read_bytes()
    receive, limited = receiver(game), receiver(game, (sdk, plugin or native / "plugins/em114_duremudira.nro"))
    results = []
    defenses = (0, 200, 300, 350, 441, 600, 800, 1000)
    for (number, addon), defense, thunder, scale in product(addons, defenses, (-20, 0, 3, 20), (1., 1.25)):
        for index, row in enumerate(rows):
            args = dict(defence=defense, thunder=thunder, rate=addon*scale, hp=150)
            amount = receive(row, None, damage_only=True, **args)
            after = limited(row, None, damage_only=True, **args)
            assert after == (amount if index in (38,39,41,49) else min(149,amount)), (index,args,amount,after)
            hp, _ = limited(row, None, **args)
            assert hp == max(0, 150 - after), (args, index, amount, hp)
            if index not in (38, 39, 41, 49):
                assert hp > 0
            if index in (47, 48):
                assert amount == 0
            results.append((index, u16(row,4), defense, thunder, scale, amount, after, hp, number, addon))
    if output:
        with output.open('w', newline='') as f:
            w = csv.writer(f)
            w.writerow(['hde','power','defense','thunder','extra_multiplier','uncapped_damage','damage','verified_hp','quest','attack_rate'])
            w.writerows(results)
    worst = max(r[6] for r in results if r[1] <= 120)
    print(f'Native 178B00: {len(results)} cases, 2EE508: {sum(r[7] != "" for r in results)} grounded HP checks. '
          f'Worst non-beam hit in matrix: {worst}.')
    for number, _ in addons:
        for d, t in [(200, -20), (350, -20), (441, 3), (800, 0)]:
            cells = [r for r in results if r[8] == number and r[2:5] == (d, t, 1.)]
            print(f'{number}: DEF {d}, thunder {t}, single non-beam max {max(r[6] for r in cells if r[1]<=120)}, '
                  f'beam contact {cells[38][6]}')


if __name__ == "__main__":
    verify(**vars(contact_parser(__doc__).parse_args()))
