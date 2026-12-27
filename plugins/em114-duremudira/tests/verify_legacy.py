"""Read every No.55 ID through the SDK, then upgrade retired weapons in place."""

import json
from pathlib import Path

from tenrou import ROOT, parser
from verify_forge import (A, B, Facility, SAVE, character_save, prepare,
                          save_character, select_character, supplies)


PARAMETERS = {
    4: {"heavy_bowgun": 12},
    6: {"light_bowgun": 10},
    13: {"kinsect": [2, 4, 0, 1, 2] + [0] * 17},
}


def archive(roster, version):
    body = json.loads(character_save({}, equipment=16700))
    body["version"] = version
    box = body["data"]["equipment_box"]
    items = {}
    for ident, (kind, row) in sorted(roster.items()):
        for step, level in enumerate(row["levels"]):
            record = {"equipment": ident}
            if step:
                record["upgrade"] = step
            if level["slots"]:
                record["decorations"] = [2638]
            if version == 3 and kind in PARAMETERS:
                record["parameters"] = PARAMETERS[kind]
            items[str(len(items) + 1)] = record
    box["next_id"] = len(items) + 1
    box["instances"] = items
    # Preserve a synthetic guard linking one registered set to a retired
    # instance, without guessing or remapping the native half of the set.
    retired = next(int(key) for key, value in items.items() if value["equipment"] == 16720)
    body["data"]["equipment_sets"] = {"3": {"weapon": retired, "fingerprint": 1234}}
    return body


def replay(g, api, roster, version):
    sample = archive(roster, version)
    box = sample["data"]["equipment_box"]
    instance = g.get(api + 16)
    out = g.alloc(8)
    g.files[SAVE] = json.dumps(sample).encode()
    for cycle in range(2):
        select_character(g, 0)
        for key, record in box["instances"].items():
            assert g.run(instance, int(key), out), (key, g.logs[-4:])
            assert (g.half(out + 4), g.half(out + 6)) == (
                record["equipment"], record.get("upgrade", 0)), key
        assert not g.run(instance, box["next_id"], out)
        save_character(g)
        actual = json.loads(g.files[SAVE])
        assert actual["version"] == version
        assert actual["data"]["equipment_sets"] == sample["data"]["equipment_sets"]
        current = actual["data"]["equipment_box"]
        assert current["equipped"] == 1 and current["next_id"] == box["next_id"]
        assert current["instances"].keys() == box["instances"].keys()
        for key, expected in box["instances"].items():
            assert current["instances"][key] == expected, (key, current["instances"][key], expected)
        select_character(g, 1)
        assert not g.run(instance, 1, out)
    print(f"V{version}: 153 instances, exact IDs, levels, decorations and parameters, two reloads", flush=True)


def retired(args, extended):
    g, api, roster = prepare(args.elf.read_bytes(), args.sdk, args.native)
    stock = supplies(g, args.native)
    instance = g.get(api + 16)
    wallet = g.get(0x1897F78) + 36
    out = g.alloc(8)
    passed = 0
    for ident, (kind, weapon) in sorted(roster.items()):
        if not 16720 <= ident < 16740 or (kind >= 16) != extended:
            continue
        assert "forge_recipe" not in weapon
        sets = {"3": {"weapon": 1, "fingerprint": 1234}}
        g.files[SAVE] = character_save({}, equipment=ident, sets=sets)
        select_character(g, 0)
        stock.reset()
        shop = Facility(g, True)
        shop.connect()
        shop.press(B)
        shop.open_upgrades()
        for step in (0, 1):
            start = g.get(wallet)
            before = stock.inventory()
            keys = (A, A, A, A, 0) if kind == 13 and not step else (A, A, A, 0)
            for key in keys:
                shop.press(key)
            assert g.run(instance, 1, out)
            assert (g.half(out + 4), g.half(out + 6)) == (ident, step + 1), (ident, step)
            assert start - g.get(wallet) == (step + 2) * weapon["price"]
            costs = weapon["levels"][step]["upgrade_recipe"]["materials"]
            assert len(costs) == len(dict(costs)) == 4
            before.subtract(dict(costs))
            assert stock.inventory() == before, (ident, step)
            print(f"{ident} Lv{step + 2} paid {start - g.get(wallet)}z {costs}", flush=True)
        assert not g.run(g.get(api + 12), 1)
        save_character(g)
        saved = json.loads(g.files[SAVE])["data"]
        assert saved["equipment_sets"] == sets
        data = saved["equipment_box"]
        assert data["next_id"] == 2 and set(data["instances"]) == {"1"}
        assert data["equipped"] == 1 and data["instances"]["1"]["equipment"] == ident
        select_character(g, 0)
        assert g.run(instance, 1, out)
        assert (g.half(out + 4), g.half(out + 6)) == (ident, 2)
        passed += 1
        print(f"{ident}: retained, two paid upgrades, Lv4 rejected, equipped on reload", flush=True)
    return passed


def main():
    if not __debug__:
        raise SystemExit("Run without -O so every upgrade is checked")
    cli = parser(__doc__, "native", "sdk")
    cli.add_argument("--elf", type=Path, default=ROOT / "research/mhgu/main.elf")
    cli.add_argument("--v2-only", action="store_true", help="SDK predating V3 support")
    args = cli.parse_args()
    for version in ((2,) if args.v2_only else (2, 3)):
        replay(*prepare(args.elf.read_bytes(), args.sdk, args.native), version)
    assert sum(retired(args, mode) for mode in (False, True)) == 17


if __name__ == "__main__":
    main()
