"""Shared weapon stems, model paths and release checks."""
import json
from pathlib import Path

# Archive stems are independent of translated names and existing low IDs.
SKINS = {
    0: "wi784", 1: "wi284", 2: "wk541", 3: "wi290", 4: "wi786",
    6: "wi293", 7: "wi287", 8: "wi788", 9: "wi291", 10: "wi294",
    11: "wi285", 12: "wi289", 13: "wi290", 14: "wi284", 16: "wk451",
    17: "wi295", 18: "acaxe003", 20: "wi785", 24: "wi787", 28: "wi789",
}
ORIGINAL = {0, 2, 4, 8, 20, 24, 28}
HANDS = {1, 3, 7, 9, 10, 11, 14, 17}
MODEL = r"weapon\frontier\no55\t"
ARCHIVE = r"arc\frontier\no55\t"


ROOT = Path(__file__).resolve().parents[1]
KINDS = sorted({k % 20 for k in SKINS})


def tables():
    from weapon_ids import check_weapons, weapon_sources
    recipes = [(ROOT.name, ROOT / f"weapon/w{kind:02}.json") for kind in KINDS]
    check_weapons(recipes, sources=weapon_sources())
    for kind, (_, path) in zip(KINDS, recipes, strict=True):
        yield kind, path, f"table/equipment/weapon/w{kind:02}/no55.json"


def verify(native):
    """Check exact paths, both hand models, texture dependencies and tiers."""
    from frontier_quest import members
    mod, mrl, tex = 0x58A15856, 0x2749C8A8, 0x241F5DEB
    known = {v["id"] for v in json.loads((ROOT / "materials.json").read_bytes())["items"]}
    allowed = (known - {30674}) | {21321, 329, 334}
    consumed = set()
    found = set()
    for kind, src, relative in tables():
        raw = (native / relative).read_bytes()
        data = json.loads(raw)
        if raw != src.read_bytes() or data["weapon"] != kind:
            raise ValueError(f"Stale manifest {relative}")
        for weapon in data["equipments"]:
            ident = weapon["id"]
            code = ident - 16700
            primary = MODEL + str(ident)
            model = [primary, primary + "_off"] if kind in HANDS else [primary]
            if (code not in SKINS or code in found or code % 20 != kind
                    or weapon["archive"] != ARCHIVE + str(ident)
                    or [weapon.get("model"), weapon.get("offhand_model")] != [model[0], next(iter(model[1:]), None)]
                    or len(weapon["levels"]) != 3 or weapon.get("shop")
                    or "upgrade_recipe" in weapon["levels"][2]):
                raise ValueError(f"Unexpected weapon {ident}")
            found.add(code)
            recipes = [weapon["forge_recipe"], *(r["upgrade_recipe"] for r in weapon["levels"][:2])]
            for need, recipe in zip((3, 5, 7), recipes, strict=True):
                if recipe["materials"][0] != [34893, need]:
                    raise ValueError(f"Unexpected iron cost on {ident}")
                consumed.update(k for k, _ in recipe["materials"])
            arc = native / f"arc/frontier/no55/t{ident}.arc"
            entries = {(n, k): unpack() for n, k, _, _, unpack in members(arc.read_bytes())}
            actual = {n for n,k in entries if k == mod}
            if actual != set(model) or {n for n,k in entries if k == mrl} != actual:
                raise ValueError(f"Missing weapon part {ident} {set(entries)}")
            for (name, filetype), binary in entries.items():
                if not name.startswith(primary) or filetype not in (mod, mrl, tex):
                    raise ValueError(f"Non-local reference in {arc.name}")
                if filetype == tex and (not binary.startswith(b"TEX\0") or
                    any(name.encode()+b"\0" not in entries[p,mrl] for p in model)):
                    raise ValueError(f"Texture not bound {name}")
    if consumed != allowed or found != SKINS.keys():
        raise ValueError("Unused material, unregistered ingredient or missing weapon")
