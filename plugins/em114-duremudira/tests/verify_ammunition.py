"""Check GU ammo rows and replay the item-to-projectile path for both bowguns."""
import json
import sys
from pathlib import Path
from struct import unpack_from

from tenrou import PLUGIN, ROOT, parser

# Per-route order: regular, internal Lv2, piercing Lv1, piercing Lv2.
# The inventory numbers are not indices into either firing table.
ICE = ((150, 18, 18), (182, 46, 53), (190, 54, 61), (191, 55, 62))
THUNDER = ((149, 17, 17), (181, 45, 52), (188, 52, 59), (189, 53, 60))
MODE = {4: ("squatshotData.squs", 74, 2), 6: ("rapidshotData.raps", 55, 4)}
FIELDS = ("special_shots", "unique_shell", "unique_have_shell_count",
          "unique_shell_count", "load_shell_count", "load_enable_shell")


def data_rows(folder, name, count, stride):
    data = (folder / "table" / name).read_bytes()
    assert unpack_from("<I", data, 4)[0] == count and len(data) == 8 + count * stride, name
    return data[8::stride]


def weapon_rows(path, kind):
    table = json.loads(path.read_bytes())
    assert table["weapon"] == kind and len(table["equipments"]) == 3
    rows = {item["id"]: item["levels"] for item in table["equipments"]}
    assert set(rows) == {16700 + kind, 16720 + kind, 16740 + kind}
    assert all(len(levels) == 3 for levels in rows.values())
    return rows


def validate(level, kind, rank, family, special):
    regular, second, pierce1, pierce2 = (row for _, row, _ in family)
    assert level["unique_shell"] == [second, pierce1, pierce2, 74, 74]
    assert level["unique_shell_count"] == [5, 5, 5, 0, 0]
    held = 28 + rank * 8
    assert level["unique_have_shell_count"] == [held, held, held - 8, 0, 0]
    count, active = level["load_shell_count"], level["load_enable_shell"]
    assert len(count) == len(active) == 33
    assert [i for i in range(15, 20) if active[i] or count[i]] == [regular]
    assert active[regular] == 1 and count[regular] == (5 if kind == 4 else 4) + rank
    assert all(n == 0 for n in count[20:22] + active[20:22])  # No native poison rounds.
    # Multiple rapid-fire rows can select the same ammo with different recoil.
    expected = {4: ([19, 54, 55], [18, 52, 53]), 6: ([17, 45], [16, 37])}
    rows = expected[kind][family == THUNDER]
    assert level["special_shots"] == rows + [0] * (5 - len(rows))
    choices = [special[i] for i in rows]
    intended = [regular, pierce1, pierce2] if kind == 4 else [
        regular, pierce1 if family == ICE else second
    ]
    assert choices == intended, (choices, intended)
    return choices


def launch_probe(elf):
    from unicorn.arm_const import UC_ARM_REG_R1, UC_ARM_REG_R4
    sys.path.insert(0, str(ROOT / "plugins/mhgu-sdk-runtime/tests"))
    from gu_replay import StrictGame

    game = StrictGame(elf.read_bytes())
    actor, shell, descriptor = game.alloc(12000), game.alloc(6000), game.alloc(48)
    # Only the room notification is stubbed. Use GU for the class, shell
    # selector, owner and copied roll. No game, save or renderer is started.
    vtable, notify = game.alloc(168), game.alloc(4)
    game.stub(notify, lambda *_: 0)
    game.put(vtable + 164, notify)
    game.put(shell, vtable)
    game.put(actor + 12, 1)
    # Stop at the constructor after the caller has selected the GU projectile.
    # Then replay its argument capture and descriptor writes in isolation,
    # excluding aiming, recoil, sounds and the scene's real allocation.
    paths = {
        4: ((0x11807D8, 0x1180810), (0x11838B4, 0x11838E8)),
        6: ((0x118E808, 0x118E8C8), (0x11903C8, 0x1190404)),
    }
    writers = {
        4: (0x118772C, 0x1187748, 0x11879B0, 0x11879D0),
        6: (0x1193FFC, 0x1194014, 0x119434C, 0x119436C),
    }

    def fire(kind, item, index, expected, alternate):
        assert game.run(0x2793A4, actor, item) == index
        game.run(0x2FFC1C, actor, index)
        game.cpu.reg_write(UC_ARM_REG_R4, actor)
        start, stop = paths[kind][alternate]
        game.run(start, actor, until=stop, count=100)
        selector = game.cpu.reg_read(UC_ARM_REG_R1)
        assert selector == expected, (kind, item, index, selector, expected)
        a, b, c, d = writers[kind]
        game.run(a, actor, selector, 3 if alternate else 0, 1, until=b, count=32)
        game.cpu.mem_write(descriptor, bytes(48))
        game.run(c, descriptor, until=d, count=32)
        game.cpu.mem_write(actor + 9506, bytes([index, expected, 255]))
        game.cpu.mem_write(shell + 5534, bytes(3))
        assert game.run(0x47C6C0, shell, descriptor) == 1
        assert game.run(0x4A1B38, shell) == 42
        assert game.run(0x4A1B50, shell) == expected
        assert game.run(0x4A1B6C, shell) == actor
        assert bytes(game.cpu.mem_read(shell + 5534, 3)) == bytes([index, expected, 255])
    return fire


def check(args):
    fire = None if args.tables_only else launch_probe(args.elf)
    root = args.romfs / "nativeNX"
    data_rows(root, "bowgunShellData.bgsd", 74, 4)
    active = special_count = legacy = 0
    for kind in (4, 6):
        special = data_rows(root, *MODE[kind])
        original = weapon_rows(PLUGIN / "weapon" / f"w{kind:02}.json", kind)
        if args.native:
            current = weapon_rows(args.native / f"table/equipment/weapon/w{kind:02}/no55.json", kind)
            for item, levels in current.items():
                for level, reference in zip(levels, original[item], strict=True):
                    assert all(level[k] == reference[k] for k in FIELDS), item
        for item, levels in original.items():
            for rank, level in enumerate(levels):
                if item == 16720 + kind:
                    assert level["unique_shell"] == [67, 45, 46, 74, 74]
                    assert level["special_shots"] == ([4, 22, 45, 0, 0] if kind == 4 else [19, 20, 0, 0, 0])
                    assert level["load_shell_count"][20:22] == [4 + rank, 3 + rank]
                    legacy += 1
                    continue
                family = ICE if item == 16700 + kind else THUNDER
                try:
                    selected = validate(level, kind, rank, family, special)
                except AssertionError as exc:
                    raise AssertionError((item, rank + 1, "unexpected ammo or special row")) from exc
                for ammo, index, selector in family:
                    if fire:
                        fire(kind, ammo, index, selector, False)
                        if index in selected:
                            fire(kind, ammo, index, selector, True)
                active += len(family)
                special_count += len(selected)
    assert (active, special_count, legacy) == (48, 30, 6)
    scope = "GU launch fragments" if fire else "Tables only"
    print(f"{scope}: {active} regular, {special_count} special, {legacy} legacy level checks.")


if __name__ == "__main__":
    cli = parser(__doc__, "romfs")
    cli.add_argument("--elf", type=Path, default=ROOT / "research/mhgu/main.elf")
    cli.add_argument("--native", type=Path, help="Also verify the exported nativeNX weapon tables.")
    cli.add_argument("--tables-only", action="store_true", help="Do not run the GU ARM fragments.")
    check(cli.parse_args())
