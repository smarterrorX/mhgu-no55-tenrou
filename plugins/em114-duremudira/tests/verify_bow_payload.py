"""Replay GU 1.4 W10 release, arrow fan, retail HDS contacts and poison.

Use the same arguments as verify_venom.py, plus MHGU_ROMFS (or --romfs)
for the retail arrow archive. Resources, action inputs, affinity and geometry
are controlled. This is not a field test of aiming, inventory or the network.
"""
from hashlib import sha256
import json
import os
from pathlib import Path
from struct import pack, unpack, unpack_from, iter_unpack
import zlib

from unicorn import UC_HOOK_CODE
from unicorn.arm_const import (
    UC_ARM_REG_R0, UC_ARM_REG_R1, UC_ARM_REG_R2, UC_ARM_REG_R3,
    UC_ARM_REG_R5, UC_ARM_REG_R6,
    UC_ARM_REG_R7, UC_ARM_REG_R9, UC_ARM_REG_S16, UC_ARM_REG_S20,
)

from verify_erosion import SAVE, character_save, fixture, replay_parser, select_character

BOW, DT_QUEST = 0x174E9E0, 0x1886BB8
WHITE, AZURE, LEGACY = 16710, 16750, 16730
NO_COATING, POWER, POISON, PARALYSIS = 12, 0, 5, 6
DOSE = (7, 9, 12)


def resources(game, shape, native):
    """The live room, resource manager and final geometry are test doubles."""
    arc = (native / "arc/shell/pl/w10.arc").read_bytes()
    end = 12 + 80 * unpack_from("<H", arc, 6)[0]
    files = {name.rstrip(b"\0").split(b"\\")[-1].decode(): zlib.decompress(arc[offset:offset+size])
             for name, _, size, _, offset in iter_unpack("<64s4I", arc[12:end])
             if name.startswith(b"shell\\pl\\pl_w10_000\\pl_w10_000_hit")}
    data = files["pl_w10_000_hitdata"]
    assert data[:4] == b"HDS\0" and len(data) == 16 + 56 * 40
    bank, vt, raw = game.alloc(128), game.alloc(80), game.alloc(len(data))
    game.cpu.mem_write(raw, data)
    game.put(bank, vt)
    game.put(vt + 64, 0x270D8C)
    game.put(vt + 68, 0x270D98)
    game.put(bank + 100, raw)
    game.put(bank + 104, raw + 16)
    game.replace(0x48AA10, lambda *_: bank)
    game.replace(0x48AA60, lambda *_: shape)
    link, slot, table, lookup, entries = (game.alloc(n) for n in (256, 256, 80, 4, 1024))
    game.put(link, table)
    game.put(table + 64, lookup)
    game.stub(lookup, lambda *_: slot)
    game.put(slot + 16, entries)
    # 4A3060 looks up hit records by the selector generated for each child.
    fup, read = game.alloc(96), game.alloc(4)
    game.put(fup + 68, read)
    game.stub(read, lambda obj, i, *_: game.get(obj + 20 + i * 4))
    for i in range(7):
        values = files[f"pl_w10_000_hit{i:03d}"]
        assert values[:4] == b"FUP\0" and len(values) == 36
        tab, obj = game.alloc(48), game.alloc(68)
        game.put(entries + i * 4, tab)
        game.put(tab + 16, obj)
        game.put(obj, fup)
        game.cpu.mem_write(obj + 20, values[20:])
    return link


def check(args):
    g, actor, target, status, quest, *_ = fixture(args, WHITE, style=(10, 0, BOW))
    shape, _, collision, events = g.contact_test
    equip = g.get(actor + 5060)
    equipped_slot = equip + 24
    # The shared fixture only creates the Great Sword type relationship.
    # W10 has its own MtDTI. Let the unmodified is_quest() walk that chain.
    bow_type = g.run(g.get(g.get(actor) + 20))
    assert bow_type == 0x18870D8
    g.put(bow_type + 16, DT_QUEST)
    g.put(actor + 12, 1)
    g.write(actor + 4178, "B", 0)
    g.write(actor + 9478, "H2xH", 16, 0)
    g.replace(0x269370)  # No temporary special-art charge override.
    g.replace(0x173944, lambda mgr, obj, value, *_: value)
    g.write(target + 28, "f", 1.)
    g.write(target + 5164, "f", 1.)
    g.write(status + 904, "4f", 1., 1., 1., 1.)
    g.write(status + 958, "H", 4000)
    g.write(g.get(g.get(target + 30188) + 104), "H", 4000)
    g.write(g.get(0x2126764) + 104, "f", 1.)
    zone = g.run(0xBAB60, target, 0)
    g.cpu.mem_write(zone, bytes([60, 60, 60, 25, 40, 50, 75, 100, 100]))
    link = resources(g, shape, args.romfs / "nativeNX")
    table = json.loads((args.native / "table/equipment/weapon/w10/no55.json").read_bytes())
    weapons = {row["id"]: row for row in table["equipments"]}
    assert set(weapons) == {WHITE, AZURE, LEGACY}
    flags = {WHITE: 0x200, AZURE: 0x40, LEGACY: 0}
    def byte(addr):
        return g.cpu.mem_read(addr, 1)[0]

    shell, desc = g.alloc(8192), g.alloc(36)
    hit = shell + 5032
    g.put(shell, 0x1761870)
    assert g.get(g.get(shell) + 316) == 0x4784B8 and g.get(g.get(shell) + 320) == 0x4A2790
    heap, ops, alloc = g.alloc(32), g.alloc(72), g.alloc(4)
    g.put(heap, ops)
    g.put(ops + 32, alloc)
    g.replace(0x4783C4, lambda *_: desc)
    g.replace(0x7AA47C, lambda *_: heap)
    g.stub(alloc, lambda *_: g.alloc(36))
    children = []
    g.replace(0x48C4F0, lambda _, child, *_args: children.append(child))
    queue, components, rolls = [], [], []
    # Stock SDKs lack QUE1. Observe GU's contact and HP request directly,
    # then match the actual accepted amount, HDM2 report and HP change.
    # A provider that advertises QUE1 must also accept and fire the listener.
    name = b"mhgu::QueuedContactV1"
    query = g.alloc(len(name) + 1)
    g.cpu.mem_write(query, name + b"\0")
    descriptor = g.run(0x7AEF68, g.run(0x7CBDB4, query, 0xFFFFFFFF) & 0x7FFFFFFF)
    if descriptor:
        assert g.get(descriptor + 32) == int.from_bytes(b"QUE1", "little")
        listener = g.alloc(4)
        g.stub(listener, lambda enemy, h, part, mode: queue.append((enemy, h, part, mode)))
        assert g.run(g.get(g.get(descriptor + 36)), listener)
    else:
        assert name not in args.sdk.read_bytes(), "QUE1 present in SDK but not registered"
    observed = []

    def contact(cpu, pc, *_):
        if pc == 0x176AD0:
            observed.append((pc, cpu.reg_read(UC_ARM_REG_R2), cpu.reg_read(UC_ARM_REG_R1)))
        else:
            observed.append((pc, cpu.reg_read(UC_ARM_REG_R0), cpu.reg_read(UC_ARM_REG_R1),
                             cpu.reg_read(UC_ARM_REG_R2), cpu.reg_read(UC_ARM_REG_R3)))

    for pc in (0x176AD0, 0x9D6F8):
        g.cpu.hook_add(UC_HOOK_CODE, contact, begin=pc, end=pc)

    def final_sum(cpu, *_):
        components.append(unpack("<ff", pack("<II", cpu.reg_read(UC_ARM_REG_S16),
                                               cpu.reg_read(UC_ARM_REG_S20))))
    g.cpu.hook_add(UC_HOOK_CODE, final_sum, begin=0x1774F8, end=0x1774F8)

    def record_roll(cpu, *_):
        rolls.append((cpu.reg_read(UC_ARM_REG_R0), cpu.reg_read(UC_ARM_REG_R1)))
    g.cpu.hook_add(UC_HOOK_CODE, record_roll, begin=0x302208, end=0x302208)

    def equip_bow(item, tier):
        g.files[SAVE] = character_save({}, equipment=item, upgrade=tier)
        select_character(g, 0)
        # Retail W10 backing slot. The equipped instance selects the SDK row.
        g.put(equipped_slot + 4, 17 | (tier << 5) | (1 << 16))
        assert g.run(0xDB028, equipped_slot) == tier + 1
        g.run(0xDEE34, equip + 4)
        g.run(0xE1FE4, equip + 4, 0, 0, 0, 0)
        row = g.run(0x13F0F0, g.get(0x1856B18), equipped_slot)
        weapon, level = weapons[item], weapons[item]["levels"][tier]
        assert g.half(row + 10) == level["attack"] and g.half(row + 14) == level["element_value"]
        assert list(g.cpu.mem_read(row + 23, 12)) == level["coatings"]
        assert level["charge_levels"] == 3 and level["coatings"][POWER]
        assert not level["coatings"][POISON] and not level["coatings"][PARALYSIS]
        assert g.run(0x27C708, actor, 17) == weapon["element"]
        # Isolate a no-skill attack: publish GU's own computed base values
        # to the two current attack lanes (no hand-written element payload).
        for dest, source, field in [(0, 15, "attack"), (2, 19, "element_value")]:
            value = g.run(0x27C708, actor, source)
            assert value == level[field]
            g.run(0xE174C, equip + 4, dest, value)
        return level

    def release(charge, coating, tip):
        children.clear()
        g.run(0x2FFC1C, actor, coating)
        g.write(actor + 11124, "f", float(60 * charge + 1))
        assert g.run(0x11B88CC, actor) == charge
        g.cpu.reg_write(UC_ARM_REG_R7, actor)
        g.run(0x11B3164, until=0x11B32A8)
        assert g.cpu.reg_read(UC_ARM_REG_R1) == desc
        assert g.get(desc + 4) == 52 and g.get(desc + 8) == 41
        assert byte(desc + 17) == charge and g.get(desc + 28) == coating and byte(desc + 34) == tip
        g.run(0x4784B8, shell, desc, until=0x47867C)
        pack_ids = [desc, *children]
        expected = [n for n in g.cpu.mem_read(0x162B4A8 + 5 * tip, 5) if n != 41]
        assert [g.get(d + 8) for d in pack_ids] == expected and expected
        return pack_ids

    def contact(d, roll, *, native_seed=False):
        g.run(0x9D67C, target)
        g.write(status + 904, "f", 1.)
        g.write(actor + 9506, "HB", *roll)
        g.put(shell + 4996, 0)
        assert g.run(0x47C6C0, shell, d) == 1
        assert g.run(0x4A1B38, shell) == 52 and g.run(0x4A1B6C, shell) == actor
        assert (g.half(shell + 5534), byte(shell + 5536)) == roll
        if native_seed:
            # GU gives each arrow of the same volley its own odd multiplier.
            # Replay the original U16 truncation at 478718 and save that value
            # separately from the later critical-affinity update.
            g.cpu.reg_write(UC_ARM_REG_R5, shell)
            g.cpu.reg_write(UC_ARM_REG_R6, d)
            g.run(0x4786D8, actor, until=0x478720, count=64)
            index = g.half(d + 20)
            initial = (roll[0] * (2 * index + 1)) & 0xffff
            assert g.half(shell + 5534) == g.half(shell + 5604) == initial
        g.put(shell + 4996, link)
        g.run(0x1687A8, hit)
        g.cpu.reg_write(UC_ARM_REG_R5, shell)
        # Execute the real HDS lookup, 4A2790 and 4792FC. Stop only
        # after the GU caller sets the native ranged bit at 4788FC.
        g.run(0x478854, until=0x478900)
        assert g.get(hit + 12) == shell and g.get(hit + 112) == actor
        assert (byte(hit + 16), byte(hit + 109), byte(hit + 110)) == (2, 1, 0)
        assert g.get(hit + 48) & 1
        if native_seed:
            # 4792FC has already read the original seed. Next GU advances
            # +5534 for affinity. Supplemental poison is evaluated on impact.
            assert g.cpu.reg_read(UC_ARM_REG_R9) == shell + 5534
            g.run(0x478910, until=0x478928, count=48)
            current = g.half(shell + 5534)
            assert current == (176 * initial % 65363 if initial else 176)
            assert byte(shell + 5536) == roll[1]
            g.run(0x16915C, hit, 0, current)
        else:
            # Controlled pair. Hold the seed constant for all children and
            # vary the cached index alone to isolate proc vs no proc.
            g.run(0x16915C, hit, 0, 20)
        element, payload = g.get(hit + 72), g.half(hit + 80)
        passing = bool(g.run(0x302208, g.half(shell + 5534), byte(shell + 5536)))
        g.write(actor + 9506, "HB", *(miss if passing else good))
        rolls.clear()
        events.clear()
        components.clear()
        queue.clear()
        observed.clear()
        before = g.get(status + 880)
        g.run(0x16C0C0, collision, hit, target)
        accepted, poison = g.half(status + 1160), g.half(status + 1226)
        assert observed == [(0x176AD0, target, hit), (0x9D6F8, target, 0, accepted, 0)], observed
        if descriptor:
            assert queue == [(target, hit, 0, 0)]
        assert len(events) == len(components) == 1
        phys, elem = components[0]
        assert events[0][1] == accepted == int(unpack("<f", pack("<f", phys + elem))[0]) > 0
        g.run(0x97DDC, target)
        assert before - g.get(status + 880) == accepted
        return element, payload, accepted, poison, phys, elem

    good, miss = (0, 0), (0, 2)
    assert g.run(0x302208, *good) == 1 and g.run(0x302208, *miss) == 0
    results, immune, volley = [], [], []
    for item in (WHITE, AZURE, LEGACY):
        for tier in range(3):
            level = equip_bow(item, tier)
            for charge in range(level["charge_levels"]):
                tip = level["charge_shots"][charge]
                # Poison and paralysis are negative controls for a pre-existing
                # coating. Neither is normally enabled in these weapon rows.
                for coating in (NO_COATING, POWER, POISON, PARALYSIS):
                    for d in release(charge, coating, tip):
                        positive, negative = (contact(d, roll) for roll in (good, miss))
                        for triggered, record in ((True, positive), (False, negative)):
                            typ, payload, amount, poison, physical, element = record
                            if coating in (POISON, PARALYSIS):
                                assert typ == (2 if coating == POISON else 4)
                                assert payload > 0 and element == 0
                                assert poison == (payload if coating == POISON else 0)
                            else:
                                assert typ == flags[item], (item, tier, charge, typ)
                                assert (element > 0) == (item != LEGACY)
                                assert (payload > 0) == (item != LEGACY)
                                expected = DOSE[tier] if item != LEGACY and triggered else 0
                                assert poison == expected, (item, tier, charge, coating, record)
                        assert positive[:3] == negative[:3] and positive[4:] == negative[4:]
                        results.append((item, tier, charge, coating, g.get(d + 8), positive, negative))
                # Each release uses a single actor seed and step. Test both a
                # normal fan and wraparound; inspect each generated child.
                seeds = [(NO_COATING, (0x1234, 0)), (POWER, (0xFFFF, 2))]
                if charge == tier == 2 and item != LEGACY:
                    seeds.append((NO_COATING, (0, 255)))
                for coating, start in seeds:
                    for index, d in enumerate(release(charge, coating, tip)):
                        assert g.half(d + 20) == index
                        hit_data = contact(d, start, native_seed=True)
                        expected = (g.half(shell + 5534), start[1])
                        assert hit_data[0] == flags[item]
                        if item != LEGACY:
                            assert rolls == [expected], (item, tier, charge, index, rolls)
                            assert hit_data[3] == DOSE[tier] * g.run(0x302208, *expected)
                        else:
                            assert not rolls and hit_data[3] == 0
                        volley.append((item, tier, charge, coating, index, start,
                                       g.half(shell + 5604), expected[0], hit_data))
            if item != LEGACY:
                g.put(quest + 224, 11010015)
                g.put(target + 46576, 114)
                r = contact(release(2, NO_COATING, level["charge_shots"][2])[0], good)
                assert r[0] == flags[item] and r[3] == 0 and r[-1] > 0
                immune.append((item, tier, r))
                g.put(target + 46576, 57)
                g.put(quest + 224, 10101)
            print(f"W10 {item} Lv{tier+1}: three charges and four coating states passed.", flush=True)
    assert len(results) == 312 and len(immune) == 6 and len(volley) == 164
    assert {r[-1][3] for r in volley if r[0] != LEGACY} == {0, *DOSE}
    if args.output:
        inputs = dict(elf=args.elf, plugin=args.plugin, sdk=args.sdk,
                      bow=args.native / "table/equipment/weapon/w10/no55.json",
                      archive=args.romfs / "nativeNX/arc/shell/pl/w10.arc", test=Path(__file__))
        evidence = dict(hashes={name: sha256(path.read_bytes()).hexdigest() for name, path in inputs.items()},
                        scope="isolated GU ARM, all emitted arrow selectors, controlled contacts, no network",
                        queue_observer="native+QUE1" if descriptor else "native",
                        fields=["weapon", "zero_based_tier", "charge", "coating", "selector", "pass", "fail"],
                        hit_fields=["flag", "payload", "hp_debit", "poison_queue", "physical", "elemental"],
                        volley_fields=["weapon", "zero_based_tier", "charge", "coating", "arrow_index",
                                       "source_roll", "launch_seed", "contact_seed", "hit"],
                        pairs=results, immune=immune, volleys=volley)
        args.output.write_text(json.dumps(evidence, separators=(",", ":")) + "\n", encoding="utf-8")
    print(f"GU W10: {len(results)} paired and {len(volley)} fan contacts, six immunity controls.")


if __name__ == "__main__":
    cli = replay_parser(__doc__, "native", "sdk", "plugin")
    cli.add_argument("--romfs", type=Path, default=Path(os.getenv("MHGU_ROMFS", ".")))
    cli.add_argument("--output", type=Path)
    options = cli.parse_args()
    os.environ["MHGU_ROMFS"] = str(options.romfs)
    check(options)
