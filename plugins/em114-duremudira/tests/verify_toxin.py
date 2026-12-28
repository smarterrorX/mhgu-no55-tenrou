"""Compare SDT toxin masks and the full 60-second clock with the two loaded GU NROs."""
import csv
import json
from pathlib import Path
from struct import unpack_from

from tenrou import strikes, u16, u32
from gear.catalogue import DROPS
from tenrou_replay import replay_parser
from verify_senses import receiver
from verify_timing import COMMON, SDT
from gu_replay import QUEST, SDK_NRO

START, UPDATE, STATS = 0x3ABC00, 0x39F8B8, 0x27B9C8
VENOM_HOOKS = (0x2F4448, 0x2F4930)


def masks(data):
    tables = {}
    for off in range(0, len(data) - 27, 28):
        species = u16(data, off + 2)
        if species >= 0x8000:
            break
        if species in (154, 167):
            tables[species] = u32(data, off + 8)
    return [u32(data, tables[family] + row * 40 + 20) for family, row in SDT] + [0] * len(COMMON)


def load(args, enhanced=True, *, number=11010017, extra_hooks=(), species=114):
    plugin = args.plugin or args.native / "plugins/em114_duremudira.nro"
    receive = receiver(args.elf.read_bytes(), (args.sdk, plugin), species=species, extra_hooks=extra_hooks)
    g, h = receive.game, receive.actor
    g.decode(args.native, number)
    g.put(QUEST + 224, number)
    g.put(QUEST + 80, 2)
    g.put(QUEST + 76, 4)
    scene = g.alloc(300)
    g.put(0x188CA48, scene)
    g.put(scene + 28, 5)
    g.write(scene + 73, "B", 1)
    g.write(scene + 165, "B", 8)
    # Commit through GU's options instance before the first monster is created.
    panel, pad = g.alloc(4096), g.alloc(0x7000)
    g.put(0x188C670, pad)
    g.put(pad + 0x6BFC, 0x2000)
    g.put(panel, 0x1772C88)
    for off, value in ((24, 1), (89, 3), (92, 3), (116, 2), (124, int(enhanced))):
        g.write(panel + off, "B", value)
    for addr in (0x54ECC0, 0x54F260, 0x5E635C, 0x65E5BC):
        g.replace(addr)
    g.run(g.get(0x1772C88 + 76), panel)
    assert g.get(panel + 116) == 1
    g.run(START, QUEST)
    return receive, g, h, g.get(h + 5060)


def matrix(args, rows, flags):
    report = []
    for enhanced in (False, True):
        receive, g, h, armor = load(args, enhanced)
        for i, (row, mask) in enumerate(zip(rows, flags, strict=True)):
            bad = enhanced and bool(mask & 0x100000)
            for skill, thunder in [(None, -20), (None, 14), (None, 15), (None, 24), (None, 25),
                                   (1, 0), (60, 0)]:
                g.run(START, QUEST)
                hp, _ = receive(row, skill, hp=150, defence=1600, rate=6.1, thunder=thunder)
                dmg = i not in (47, 48, 50, 51)
                dose, flag = g.half(h + 10380), g.get(h + 0x2770) & 0x10010000
                actual = g.half(armor + 842)
                shock = g.get(h + 10320) & 0x30
                report.append((int(enhanced), i, *(SDT + [(132, r) for r, _ in COMMON])[i], hex(mask), row[25], skill, thunder, hp,
                               actual, dose, hex(flag), hex(shock)))
                assert (hp < 150) == (dmg or i in (50, 51)) and hp > 0, report[-1]
                assert actual == (1 if bad else 1600), report[-1]
                assert dose == (1 if bad else 16 if dmg else 0), report[-1]
                assert flag == (0 if not dmg and not bad else 0x10000 if skill == 1 and not bad else 0x10000000)
                assert shock == (0 if not dmg or thunder >= 25 or skill == 60 else
                                 0x10 if thunder >= 15 else 0x20), report[-1]
        for beam in (38, 39, 41, 49):
            g.run(START, QUEST)
            assert receive(rows[beam], None, hp=150, defence=441, rate=6.1)[0] == 0
            assert g.half(armor + 842) == 441 and not g.half(h + 10380)
    if args.output:
        with args.output.open("w", encoding="utf-8-sig", newline="") as stream:
            writer = csv.writer(stream)
            writer.writerow("enhanced hde family sdt mask hts skill thunder hp defense dose flag shock".split())
            writer.writerows(report)
    print(f"{len(report)} ARM contacts, 8 lethal beam controls, {len(rows) - 4} thunder records and four control variants per mode.")


def immunity(args, rows, flags):
    # E491 and analogous effects can drop GU poison before 2F4448.
    # HD 108B1404 uses SDT +20 instead. Check both policies on real hits.
    for enhanced in (False, True):
        receive, g, h, armor = load(args, enhanced)
        for i, (row, mask) in enumerate(zip(rows, flags, strict=True)):
            g.run(START, QUEST)
            receive(row, None, hp=150, defence=1600, rate=1., damage_only=True)
            g.write(h + 12834, "H", 0)
            g.run(0x2EE508, h)
            bad = enhanced and bool(mask & 0x100000)
            assert g.half(armor + 842) == (1 if bad else 1600)
            assert g.half(h + 10380) == int(bad)
            assert g.get(h + 10320) & 0x30 == (0x20 if row[12] & 0x40 else 0)
        # Skip the current contact or replace the latest accepted serial.
        for stale in (False, True):
            g.run(START, QUEST)
            receive(rows[21], None, hp=150, defence=925, rate=1., damage_only=True)
            if stale:
                slot = (g.cpu.mem_read(h + 12776, 1)[0] + 19) % 20
                addr = h + 12778 + slot * 2
                g.write(addr, "H", g.half(addr) ^ 1)
            else:
                g.write(h + 12768, "B", 0)
            g.run(0x2EE508, h)
            assert g.half(armor + 842) == 925
    print(f"GU venom filtered: {len(rows) * 2} contacts plus 4 skipped or stale contacts passed.")


def evasion(args, rows):
    """Force late contacts after broad phase. GU's ordinary ailment path is independent."""
    from unicorn import UC_HOOK_CODE
    receive, g, h, armor = load(args)
    count = 0

    # Execute GU's real predicate independently of the synthetic late hit.
    for timer, action in ((0., 0), (-1., 0), (.001, 0), (0., 1), (0., 2), (2., 1)):
        g.write(h + 11072, "f", timer)
        g.write(h + 10058, "B", action)
        assert g.run(0x2A680C, h) == int(timer > 0 or bool(action & 1))
    g.write(h + 11072, "f", 0.)
    g.write(h + 10058, "B", 0)
    for index in (38, 39, 41, 49):
        for before, after, flag in ((0., 0., 0), (2., 2., 0), (.01, 0., 0), (0., .01, 0),
                                    (0., 0., 1), (-.01, -.01, 0), (float("nan"), 0., 0)):
            g.run(START, QUEST)

            def arm(*_):
                g.write(h + 11072, "f", before)
                g.write(h + 10058, "B", flag)

            hook = g.cpu.hook_add(UC_HOOK_CODE, arm, begin=0x168BE8, end=0x168BE8)
            try:
                receive(rows[index], None, hp=150, defence=1600, rate=1., damage_only=True)
            finally:
                g.cpu.hook_del(hook)
            g.write(h + 11072, "f", after)
            g.write(h + 10058, "B", 0)
            g.run(0x2EE508, h)
            expected = before <= 0 and after <= 0 and not flag
            assert g.half(armor + 842) == (1 if expected else 1600), (index, before, after, flag)
            count += 1
    print(f"{count} laser admission and delayed resolution checks passed.")


def guarding(args, rows, flags):
    # Use GU's guard angle, stamina, skill and guardability checks. Stub
    # the weapon's guard reaction, sounds and the post-guard buff.
    receive, g, h, armor = load(args)
    g.cpu.hook_del(g.traps.pop(0x2F2BA0))
    methods, nop = g.get(h), g.alloc(4)
    g.stub(nop, lambda *_: 0)
    for off in (1412, 1416, 1420, 1424, 1428):
        g.put(methods + off, nop)
    for pc in (0x2F2EDC, 0x2F2FA0):
        g.replace(pc)

    def contact(row, skill, yaw, fresh=True):
        receive(row, skill, defence=1600, hp=150, damage_only=True, fresh=fresh)
        g.write(armor + 1236, "B", 3)
        g.write(h + 5088, "f", 9000.)
        g.put(h + 5280, 0)
        g.put(h + 9488, 0x10)
        g.write(h + 12824, "H", yaw)
        g.run(0x2EE508, h)

    blocked = marked_blocks = 0
    for index, row in enumerate(rows):
        for skill in (None, 171, 317):
            for yaw in (0, 32768):
                g.run(START, QUEST)
                contact(row, skill, yaw)
                needs_up = index in (15, 16, 17, 23, 38, 39, 41, 49)
                guard = not yaw and index != 42 and (not needs_up or skill is not None)
                blocked += int(guard)
                marked = bool(flags[index] & 0x100000)
                marked_blocks += int(guard and marked)
                bad = marked and not guard
                blocked_status = guard or index in (47, 48, 50, 51)
                assert g.half(armor + 842) == (1 if bad else 1600), (index, skill, yaw)
                assert g.half(h + 10380) == (1 if bad else 0 if blocked_status else 16), (index, skill, yaw)
                assert g.get(h + 10320) & 0x30 == (0 if blocked_status else 0x20), (index, skill, yaw)
    assert marked_blocks > 0
    # An actual unguarded hit after a block must still arm the clock.
    # A second block with the ailment active must not reset or cure it.
    g.run(START, QUEST)
    contact(rows[21], None, 0)
    assert g.half(armor + 842) == 1600
    contact(rows[21], None, 32768, fresh=False)
    assert g.half(armor + 842) == 1
    g.write(h + 28, "f", 299.)
    g.run(UPDATE, QUEST)
    contact(rows[21], None, 0, fresh=False)
    hp = g.half(h + 5078)
    assert hp > 1 and g.half(armor + 842) == 1
    g.write(h + 28, "f", 1.)
    g.run(UPDATE, QUEST)
    assert g.half(h + 5078) == hp - 1
    print("Block, exposed hit and later block preserved the original tick at 300.")

    print(f"GU lance, {6 * len(rows)} contacts, {blocked} guarded, {marked_blocks} marked blocks without new toxin.")


def shield(args, rows):
    """Real guard strength, weapon callbacks, GP, stamina and poison."""
    from struct import unpack
    from unicorn import UC_HOOK_CODE
    from unicorn.arm_const import UC_ARM_REG_R1

    receive, g, h, armor = load(args)
    g.cpu.hook_del(g.traps.pop(0x2F2BA0))
    # No special arts, post-guard buffs, sharpness, audio or action request.
    for pc in (0x2F2EDC, 0x2F2FA0, 0x2AD288, 0x2A309C, 0x2831E0):
        g.replace(pc)
    v = g.get(h)
    g.put(v + 984, g.get(v + 520))
    events = []

    def on_event(cpu, pc, *_):
        events.append((pc, cpu.reg_read(UC_ARM_REG_R1)))

    for pc in (0x2F4B20, 0x117DC84, 0x2A609C, 0x2F4CC8):
        g.cpu.hook_add(UC_HOOK_CODE, on_event, begin=pc, end=pc)

    def test(index, skill=None, weapon=14, point=True, yaw=0, stamina=9000.,
             charge=0, stance=True, stale=False, area=1):
        g.run(START, QUEST)
        table = {14: 0x1750D20, 3: 0x174B4F0}[weapon]
        for off in (1412, 1416, 1420, 1424, 1428, 1432, 1140, 2140, 2164, 2168):
            g.put(v + off, g.get(table + off))
        g.write(armor + 1236, 'B', weapon)
        receive(rows[index], skill, defence=925, hp=150, rate=12., damage_only=True)
        g.write(h + 5088, 'ff', stamina, 9000.)
        g.put(h + 5280, 0)
        g.put(h + 9488, 0x10 if stance else 0)
        g.write(h + 12824, 'H', yaw)
        g.put(h + 13120, 32 if point else 0)
        g.put(h + 13124, charge)
        g.write(h + 4180, 'B', area)
        if stale:
            slot = (g.cpu.mem_read(h + 12776, 1)[0] + 19) % 20
            g.write(h + 12778 + slot * 2, 'H', 0)
        events.clear()
        g.run(0x2EE508, h)
        assert g.cpu.mem_read(h + 12823, 1)[0] == rows[index][11]
        assert g.get(h + 10320) & 0x30 == 0
        heavy = (0x117DC84 if weapon == 3 else 0x2F4B20, 2) in events
        if heavy:
            # GU spends stamina when the recoil action starts. Run its
            # actual stamina entry separately from the intercepted animation.
            assert any(pc == 0x2F4CC8 for pc, _ in events)
            assert all(pc != 0x2A609C for pc, _ in events)
            g.run(0x2A609C, h)
        delta = stamina - unpack('<f', g.cpu.mem_read(h + 5088, 4))[0]
        assert sum(pc == 0x2A609C for pc, _ in events) == int(delta > 0.)
        return g.half(h + 5078), g.half(armor + 842), g.half(h + 10380), delta, heavy

    for index, immune in ((50, 10), (51, 14)):
        for skill, cost in ((None, 360), (169, 200), (168, 150)):
            assert test(index, skill) == (150, 925, 0, cost, False)
            for weapon in (3, 14):
                assert test(index, skill, weapon, False) == (148, 925, 0, 360, True)
        for changes in (dict(yaw=32768), dict(stamina=149.), dict(stance=False)):
            assert test(index, **changes) == (141, 925, 0, 0, False)
        assert test(index, stamina=150.) == (150, 925, 0, 150, False)
        assert test(index, charge=1) == (150, 925, 0, 200, False)
        # A passive immunity does not cancel GU's accepted GP. Keep
        # ordinary guard recoil separate and never arm poison on either.
        assert test(index, immune) == (150, 925, 0, 360, False)
        assert test(index, immune, point=False) == (150, 925, 0, 360, True)
        for changes in (dict(stale=True), dict(area=0)):
            assert test(index, **changes) == (148, 925, 0, 360, True)
        assert test(index - 3) == (150, 925, 0, 360, True)
    print("Empowered roar and tremor: native heavy guard, charge blade GP, costs, skills and stale contacts passed.")


def timer(args, rows):
    # The custom clock calls GU's environment function via a different caller.
    receive, g, h, armor = load(args, extra_hooks=VENOM_HOOKS)
    def advance(frames=1.):
        g.write(h + 28, "f", frames)
        g.run(UPDATE, QUEST)
        return g.half(h + 5078)

    def start(index=23):
        g.run(START, QUEST)
        hp = receive(rows[index], 1, hp=150, defence=925, rate=1.)[0]
        assert g.half(armor + 842) == 1
        return hp

    # Healing between ticks lets a live actor see every tick even past 150 damage.
    start()
    due = []
    for frame in range(1, 3601):
        if frame == 123:
            g.run(0x2F51D8, h)  # ordinary cure must not remove the custom clock
        if frame == 151:
            g.write(armor + 842, "H", 990)
            g.run(STATS, h)
            assert g.half(armor + 842) == 1
        if frame in (297, 315, 3575):
            # A second toxic hit, a non-toxic one, and a late toxic hit.
            g.write(h + 5078, "HHH", 150, 150, 150)
            receive(rows[0 if frame == 315 else 21], None, rate=0.25, fresh=False)
        g.write(h + 5078, "HHH", 150, 150, 150)
        g.write(h + 28, "f", 1.)
        # Include the real GU poison countdown, checking for double drain.
        g.run(0x2A49C0, h, until=0x2A4B48)
        assert g.half(h + 5078) == 150, (frame, g.half(h + 5078), g.half(h + 10380))
        hp = advance()
        if hp != 150:
            assert hp == 149, (frame, hp)
            due.append(frame)
        assert g.half(armor + 842) == (990 if frame == 3600 else 1), frame
    assert due == list(range(300, 3601, 16)), due[:5]
    assert not g.half(h + 10380) and not g.get(h + 0x2770) & 0x10010000
    assert advance(60.) == 150
    hp = start(21)
    assert advance(0.) == advance(299.5) == hp
    assert advance(.5) == hp - 1 and advance(32.) == hp - 3
    g.write(h + 5078, "H", 1)
    assert advance(16.) == 0
    assert g.half(armor + 842) == 925 and not g.half(h + 10380)
    start()
    g.put(QUEST + 80, 3)
    g.put(QUEST + 236, 0x20)
    g.put(QUEST + 240, 114)
    advance()
    assert g.half(armor + 842) == 925 and not g.half(h + 10380)
    g.put(QUEST + 80, 2)
    start()
    g.put(QUEST + 80, 5)
    advance()
    assert g.half(armor + 842) == 925 and not g.half(h + 10380)
    print("GU clock 300..3596 every 16, 207 ticks, no overlap. Tested repeat hits, native cure, "
          "DEF refresh, pauses, late ticks, death and victory.")


def timed_bonuses(args, rows):
    # Run the native stat setters. Compare against GU clearing only the two
    # timed slots. Preserve consumable bonuses, unrelated flags and penalties.
    from struct import pack
    from unicorn.arm_const import UC_ARM_REG_S0, UC_ARM_REG_S1
    receive, g, h, armor = load(args)

    def set_slot(atk, defense, duration):
        v = g.get(h)
        for off in (476, 608, 612, 1536):
            g.put(v + off, g.get(0x174A354 + off))
        g.write(h + 10240, "bb", 7, 0)
        g.run(0x301EE8, h, 25)
        assert g.run(g.get(v + 476), h) == 25
        g.put(h + 10096, 0x10008000)
        def reg(index, value):
            g.cpu.reg_write(index, int.from_bytes(pack("<f", value), "little"))
        reg(UC_ARM_REG_S0, duration)
        g.run(0x301E90, h, atk, 0)
        reg(UC_ARM_REG_S0, defense)
        reg(UC_ARM_REG_S1, duration)
        assert g.run(0x301F2C, h, 1, 0) == 1
        assert g.get(h + 10096) == 0x10008080

    def check(atk, defense, duration, marker, permanent=25):
        assert g.get(h + 10096) == marker | 0x10000000
        assert g.cpu.mem_read(h + 10240, 16) == pack("<bbbx3f", 7, permanent, atk, defense, duration, duration)
        assert g.run(g.get(g.get(h) + 476), h) == permanent

    for row in (0, 21):
        g.run(START, QUEST)
        receive(rows[row], None, defence=925, rate=.25)
        set_slot(10, 20., 1800.)
        check(10, 20., 1800., 0x8080)
        for off in (520, 524, 528):
            g.put(g.get(h) + off, g.get(0x174A354 + off))
        g.write(h + 10717, "3B", 2, 6, 1)
        g.write(h + 10752, "3f", 600., 3600., 1200.)
        g.run(0x2A3FDC, h)
        assert g.get(h + 10328) & 14 == 14
        g.run(STATS, h)
        for refresh in (False, True):
            if refresh:
                g.run(0x2A3FDC, h)
            # Both live query and replicated flag must survive a GU refresh.
            for i, level in enumerate((2, 6 if row == 0 else 0, 1), start=1):
                assert g.run(0x26941C, h, 1 << i) == bool(level)
                assert g.run(0x269430, h, i) == level
                assert g.run(0x2AF834, h, i) == bool(level)
        if row == 0:
            check(10, 20., 1800., 0x8080)
            g.run(0x2F4788, h)  # GU's own defense clear, same permanent slot.
            assert not g.get(h + 10244) and not g.get(h + 10252) and g.get(h + 10096) == 0x10008000
            assert g.run(g.get(g.get(h) + 476), h) == 0
        else:
            check(0, 0., 0., 0x8000, 0)
            set_slot(-5, -2., 123.)
            g.run(STATS, h)
            check(-5, -2., 123., 0x8080, 0)
    print("GU timed bonuses and defense melody vs clean hits, penalties and permanent slots.")


def medicine(args, rows):
    # Exercise the supply pickup and the drink action on a disposable GU pouch.
    from unittest.mock import patch
    import verify_item_registry

    directory = args.native / "table/item"
    manifest = directory / "duremudira.json"
    items = json.loads(manifest.read_bytes())["items"]
    [item] = [v for v in items if v.get("supply")]
    assert len(items) == 9 and {x["id"] for x in items} == DROPS | {30674}
    assert not any(x.get("show_window") for x in items if x is not item)
    med = item["id"]
    assert med == 20000 + 0x29B2 and item["max_carry"] == 6 and item["supply"]
    # The SDK helper loads its own default path. Use the selected SDK
    # for the real registry lookup too, then restore the caller's path.
    with patch.object(verify_item_registry, "SDK_NRO", args.sdk):
        names = verify_item_registry.verify_item_manifests(args.elf.read_bytes(), directory)
    assert item["show_window"] and names[med] == "特效药"
    receive, g, h, armor = load(args)
    for pc in (0x2A702C, 0x283060, 0x2A98AC, 0x2A80E8, 0x3A5ED0, 0x2FD6E8):
        g.replace(pc)
    g.cpu.hook_del(g.traps.pop(0x19C21C))
    bag, table, resource, data = (g.alloc(n) for n in (512, 9600, 128, (med + 1) * 56))
    g.put(0x18584B8, bag)
    g.put(0x18583A8, table)
    g.put(table + 28, resource)
    g.put(resource + 100, med + 1)
    g.put(resource + 108, data)
    row = data + med * 56
    g.put(row + 8, med)
    for offset, field in ((14, "max_carry"), (19, "supply"), (21, "show_window")):
        g.write(row + offset, "B", item[field])
    v, out = g.get(h), g.alloc(32)
    for off in (864, 1464, 1468):
        g.put(v + off, g.get(0x174A354 + off))
    g.put(v + 784, g.get(v + 624))

    def drink(ident, action):
        ok = g.run(g.get(v + 1464), h, out, out + 2, out + 4, out + 8, ident, out + 12, out + 16)
        assert (ok, g.half(out), g.half(out + 2)) == ((1, 1, action) if action else (0, 255, 255))

    # Open the real 40-slot box at camp, including full bag and a short
    # stack. Neither failure may spend the private allotment.
    chest, scene = QUEST + 6740, g.get(0x188CA48)
    pad = g.get(0x188C670)
    g.replace(0x2772C4)
    g.write(h + 4180, "B", 0)
    g.write(h + 5078, "HHH", 120, 120, 120)
    g.write(scene + 73, "B", 0)
    g.write(chest + 234, "B", 255)
    g.put(pad + 27644, 0x2000)
    for n in (0, 2, 3, 4, 5):
        g.write(QUEST + 5736, "B", n)
        g.run(UPDATE, QUEST)
        assert not g.get(chest + 12)  # no multiplayer policy yet
    g.write(QUEST + 5736, "B", 1)
    g.run(UPDATE, QUEST)
    stack = med | (6 << 16)
    assert g.get(chest + 12) == stack and g.get(chest + 192) & 1
    for i in range(50):
        g.write(bag + 26 + 4 * i, "HH", 51 + i, 10)
    for item_id, amount in ((51, 10), (med, 1)):
        g.write(bag + 26, "HH", item_id, amount)
        assert g.run(0x3AF5B4, chest) == 1
        assert g.half(bag + 28) == amount and g.get(chest + 12) == stack
    g.write(bag + 26, "HH", 0, 0)
    assert g.run(0x3AF5B4, chest) == 1
    assert not g.get(chest + 12) and g.get(chest + 236) == stack
    assert g.half(bag + 26) == med and g.half(bag + 28) == 6
    g.write(bag + 26, "HH", 0, 0)
    for area in (0, 1, 0):
        g.write(scene + 73, "B", area)
        g.write(h + 4180, "B", area)
        g.run(UPDATE, QUEST)
        assert not g.get(chest + 12)
    g.run(START, QUEST)
    g.write(chest + 234, "B", 255)
    g.run(UPDATE, QUEST)
    assert g.get(chest + 12) == stack
    assert g.run(0x3AF5B4, chest) == 1 and g.get(chest + 12) == 0
    g.write(h + 4180, "B", 1)
    g.write(scene + 73, "B", 1)
    drink(med, 0)
    receive(rows[21], None, hp=150, rate=1., defence=1000)
    assert g.half(armor + 842) == 1
    g.write(bag + 26, "HH", 13, 1)
    drink(13, 85)
    drink(med, 0)
    g.write(bag + 26, "HH", med, 6)
    # 2EBA04 dispatches through each weapon's own vtable. A single
    # sword-and-shield table can pass the pouch test and miss every lance.
    for table in (
        0x1749a88, 0x174a354, 0x174ac20, 0x174b4f0, 0x174bdc4, 0x174c694, 0x174cf64,
        0x174d838, 0x174e110, 0x174e9e0, 0x174f2b4, 0x174fb80, 0x1750450, 0x1750d20,
    ):
        g.put(v + 1464, g.get(table + 1464))
        assert g.get(v + 1464) != 0x2F80F8, f"missing item dispatch at {table:#x}"
        for flag, action in ((0, 85), (0x4000, 109)):
            g.put(h + 0x2510, flag)
            drink(med, action)
    for table in (0x1746FF0, 0x17491BC):
        assert g.get(table + 1464) == 0x2F80F8
    assert g.half(bag + 28) == 6 and g.half(armor + 842) == 1
    g.write(h + 0x2520, "H", med)
    g.run(0x2FAFC4, h)
    assert g.half(armor + 842) == 1000 and not g.half(h + 10380)
    assert g.half(bag + 26) == med and g.half(bag + 28) == 5
    assert g.get(h + 10320) & 0x30 == 0x20
    drink(med, 0)
    print("Tower-only medicine, 14 weapon tables x 2 actions, blue box: 0 -> 6 -> 5, DEF restored, thunder preserved.")

    # The next handler is the SDK's custom_pouch writer. Verify the exact
    # contents visible during serialization and after control comes back.
    save, finish = 0x19E180, 0x6A1674
    if g.session_service and save not in g.trampolines:
        # Storage starts on the first registered custom item in the SDK.
        from verify_item_registry import find_service, pack_item_reg, alloc_cstr
        registry = find_service(g, b"mhgu::ItemRegistry", b"ITM1")
        label = alloc_cstr(g, "Temporary")
        assert g.run(g.get(registry), pack_item_reg(
            g, item_id=med, names=label, descriptions=label)) == 0
    assert save in g.trampolines and finish in g.trampolines
    observed = []
    def snapshot(p, stream, *_):
        observed.append(bytes(g.cpu.mem_read(p + 26, 50 * 4)))
        return stream
    g.replace(g.trampolines[save], snapshot)
    g.replace(g.trampolines[finish], lambda *_: 73)
    g.write(bag + 26 + 4*31, "HH", 34893, 15)
    g.write(bag + 26 + 4*49, "HH", med, 1)
    def pouch():
        return bytes(g.cpu.mem_read(bag + 26, 50 * 4))
    active = pouch()
    expired = bytes(4) + active[4:-4] + bytes(4)
    # The SDK moves permanent wide-ID stacks to its sidecar before GU serialization.
    serialized = expired
    if g.session_service:
        serialized = expired[:4*31] + bytes(4) + expired[4*32:]
    assert g.run(save, bag, 901) == 901 and observed[-1] == serialized
    assert pouch() == active
    g.write(QUEST + 5736, "B", 4)
    g.run(UPDATE, QUEST)
    g.write(QUEST + 5736, "B", 1)
    g.run(UPDATE, QUEST)
    assert pouch() == active
    def end(*_):
        g.put(QUEST + 80, 3)
        return 0
    g.replace(g.trampolines[UPDATE], end)
    g.run(UPDATE, QUEST)
    assert pouch() == expired
    g.cpu.mem_write(bag + 26, active)
    assert g.run(finish, 0) == 73 and pouch() == expired
    g.cpu.mem_write(bag + 26, active)
    g.put(QUEST + 80, 0)
    assert g.run(save, bag, 902) == 902 and observed[-1] == serialized and pouch() == expired
    g.cpu.mem_write(bag + 26, active)
    g.run(START, QUEST)
    assert pouch() == expired
    print("Supply expiry: 50-slot snapshot, active 4 -> 1, clear, result, late save and next start. Iron preserved.")


def plume(args, rows):
    """Record the plume, its matching sound and their independent lifetimes."""
    from unicorn.arm_const import UC_ARM_REG_SP
    receive, g, h, _ = load(args)
    receive(rows[23], None, hp=150, defence=925, rate=1.)
    cache, vt, fetch, pel, handle, matrix = (g.alloc(n) for n in (64, 72, 4, 128, 8, 64))
    for addr, value in [(0x188A0D4, g.alloc(128)), (0x2126F48, g.alloc(128)), (0x2126A64, cache),
                        (cache, vt), (vt + 48, fetch), (handle + 4, 1), (pel + 80, 1),
                        (h + 1172, matrix), (h + 1176, g.alloc(128))]:
        g.put(addr, value)
    bank, engine = g.alloc(128), g.alloc(128)
    g.put(bank + 80, 1)
    g.put(0x1896F5C, engine)
    resources = {r"effect\frontier_em114_00\particles": pel, r"sound\se\em\em114_00\hunter": bank}
    g.stub(fetch, lambda _, kind, p, mode: resources.get(g.string(p), 0))
    g.replace(0xB68280, lambda resource, cue, *_: int((resource, cue) == (bank, 4131)))
    sound = []

    # Simulate an unmapped joint during the second pulse. Both layers
    # and the cue should still share the same finite world-space origin.
    def expected():
        return (float(frame), 26., -105.) if frame < 100 else (44., 94., 12.)

    def queue(system, group, resource, cue):
        actor, position = unpack_from("<II", g.cpu.mem_read(g.cpu.reg_read(UC_ARM_REG_SP), 8))
        assert (system, group, resource, cue, actor) == (engine, 7, bank, 4131, h)
        assert unpack_from("<3f", g.cpu.mem_read(position, 12)) == expected()
        sound.append(frame)
        return 1

    g.replace(0x4EEAA4, queue)
    g.replace(0xC1628, lambda actor, joint, *_: matrix if (actor, joint) == (h, 4) and frame < 100 else 0)
    g.replace(0x3268D8, lambda *_: handle)
    g.replace(0x3288C4, lambda n, *_: g.alloc(n))
    for addr in (0x328900, 0x326C78, 0x8A7DC4):
        g.replace(addr)
    calls, units, stopped, drops = [], [], [], []
    g.replace(0x887660, lambda p, *_: drops.append(p))
    g.replace(0x32A400, lambda u, *_: stopped.append(u))
    for entry in (0x32A104, 0xC9D98):
        g.replace(g.trampolines.get(entry, entry))

    def spawn(_, unit, *args):
        assert unpack_from("<3f", g.cpu.mem_read(unit + 304, 12)) == expected()
        calls.append((frame, g.get(g.cpu.reg_read(UC_ARM_REG_SP))))
        units.append(unit)
        return 1

    g.replace(0x3267D0, spawn)
    g.write(h + 28, "f", 1.)
    g.write(h + 64, "3f", 44., 14., 12.)
    for frame in range(1, 125):
        g.write(matrix + 48, "3f", frame, 26., -105.)
        g.run(UPDATE, QUEST)
    assert calls == [(56, 689), (56, 690), (102, 689), (102, 690)], calls
    assert sound == [56, 102], sound
    assert drops.count(pel) == 2 and not stopped
    # Native retirement removed one unit before the hunter crossed the gate.
    # The second update must neither stop it again nor repeat any cleanup.
    scene = g.get(0x188CA48)
    g.run(g.hooks[0x32A104], units[0])
    g.write(scene + 73, "B", 0)
    for _ in range(2):
        g.run(UPDATE, QUEST)
    assert sorted(stopped) == sorted(units[1:]), (stopped, units)

    # A recycled address now belongs to the new dose. One of its layers
    # could not be allocated. Only the accepted one may be retired.
    g.write(scene + 73, "B", 1)
    receive(rows[23], None, hp=150, defence=925, rate=1.)
    g.write(h + 28, "f", 65.)
    g.write(h + 64, "3f", 44., 14., 12.)
    allocations = iter([units[0], 0])
    g.replace(0x3288C4, lambda *_: next(allocations))
    g.run(UPDATE, QUEST)
    assert units[4:] == [units[0]] and drops.count(pel) == 3
    g.run(g.hooks[0xC9D98], receive.enemy)
    assert sorted(stopped) == sorted(units[:4]), (stopped, units)
    assert drops.count(bank) == 1
    # A quest update can still see the old combat phase after actor teardown.
    g.run(UPDATE, QUEST)
    assert len(sound) == 3 and drops.count(pel) == 3
    print("HD 1402:2, both layers and one common01 cue 35 at joint 4 (56), player fallback (102).")
    print("Plume: native release, area exit, same-address reuse, partial allocation and final bank retirement.")


if __name__ == "__main__":
    cli = replay_parser(__doc__, "sdt", "native")
    cli.add_argument("--sdk", type=Path, default=SDK_NRO)
    cli.add_argument("--plugin", type=Path)
    cli.add_argument("--output", type=Path)
    args = cli.parse_args()
    rows, flags = strikes(args.native), masks(args.sdt.read_bytes())
    assert len(rows) == 63 and sum(bool(f & 0x100000) for f in flags) == 25
    matrix(args, rows, flags)
    immunity(args, rows, flags)
    evasion(args, rows)
    guarding(args, rows, flags)
    shield(args, rows)
    timer(args, rows)
    timed_bonuses(args, rows)
    medicine(args, rows)
    plume(args, rows)
