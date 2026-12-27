"""Shared weapon stems, model paths and release checks."""
import json
import struct
from pathlib import Path

# Archive stems are independent of translated names and existing low IDs.
SOURCES = {
    0: "wi784", 1: "wi284", 2: "wk541", 3: "wi290", 4: "wi786",
    6: "wi293", 7: "wi287", 8: "wi788", 9: "wi291", 10: "wi294",
    11: "wi285", 12: "wi289", 13: "wi290", 14: "wi284", 16: "wk451",
    17: "wi295", 18: "acaxe003",
}
SKINS = {k + offset: stem for k, stem in SOURCES.items() for offset in (0, 40)}
EFFECT = "极傲的侵灭：坏毒侵蚀，身崩魂灭！\n攻击将会提高怪物的受击伤害，\n最高5次累计"
# One iron stack, one other No.55 drop, a GU bone and a GU elder item.
# Only the first two slots belong to this plugin.
IRON = 34893
BLUE = 31466
TIERS = (
    ((12, 2, 4, 2), {31467, 31468}, {409, 413}, {418, 442}),
    ((18, 3, 6, 3), {31465, 31469, 31661, 31662}, {414, 415}, {442, 443}),
    ((27, 1, 8, 4), {BLUE}, {416, 417}, {419, 444}),
)
DROPS = {IRON}.union(*(tier[1] for tier in TIERS))
NATIVE_MATERIALS = set().union(*(group for tier in TIERS for group in tier[2:]))
HANDS = {1, 3, 7, 9, 10, 11, 14, 17}
MODEL = r"weapon\frontier\no55\t"
ARCHIVE = r"arc\frontier\no55\t"


ROOT = Path(__file__).resolve().parents[1]
KINDS = sorted(SOURCES)


def tables():
    from weapon_ids import check_weapons, weapon_sources
    recipes = [(ROOT.name, ROOT / f"weapon/w{kind:02}.json") for kind in KINDS]
    check_weapons(recipes, sources=weapon_sources())
    for kind, (_, path) in zip(KINDS, recipes, strict=True):
        yield kind, path, f"table/equipment/weapon/w{kind:02}/no55.json"


def validate_materials(native):
    """The eight drops and medicine are local. GU supplies the other eleven IDs."""
    source = (ROOT / "materials.json").read_bytes()
    registered = [v["id"] for v in json.loads(source)["items"]]
    if (len(registered) != len(DROPS) + 1 or set(registered) != DROPS | {30674}
            or (native / "table/item/duremudira.json").read_bytes() != source):
        raise ValueError("Expected the eight No.55 drops and the quest-only medicine")


def recipe_items(kind, data):
    """Validate the same populated WTR3 rows at assembly and in menu tests."""
    family = data["equipments"]
    if data["weapon"] != kind or [w["id"] for w in family] != [16700 + kind + n for n in (0, 20, 40)]:
        raise ValueError(f"Incomplete weapon family {kind}")
    used = set()
    for index, weapon in enumerate(family):
        ident = weapon["id"]
        levels = weapon["levels"]
        legacy = index == 1
        if (len(levels) != 3 or ("forge_recipe" in weapon) == legacy
                or "upgrade_recipe" in levels[-1] or any("upgrade_points" in lv for lv in levels)):
            raise ValueError(f"Unexpected transaction on {ident}")
        # An upgrade recipe belongs to the level being left, not the one purchased.
        steps = [weapon.get("forge_recipe"), *(lv.get("upgrade_recipe") for lv in levels[:2])]
        for step, spec in enumerate(steps):
            if legacy and step == 0:
                continue
            counts, drop, bone, elder = TIERS[step]
            if not isinstance(spec, dict) or set(spec) != {"materials"}:
                raise ValueError(f"Missing recipe for {ident} Lv{step + 1}")
            slots = spec["materials"]
            if len(slots) != 4 or any(
                    type(item) is not int or type(number) is not int or item not in choices or number != count
                    for (item, number), choices, count in zip(slots, ({IRON}, drop, bone, elder), counts, strict=True)):
                raise ValueError(f"Invalid ingredients for {ident} Lv{step + 1}")
            used.update(item for item, _ in slots)
    for old, current in zip(family[1]["levels"][:2], family[2]["levels"][:2], strict=True):
        if old["upgrade_recipe"] != current["upgrade_recipe"]:
            raise ValueError(f"Retired upgrade cost differs from thunder route in {kind}")
    return used


def verify(native):
    """Check exact paths, both hand models, texture dependencies and tiers."""
    from frontier_quest import members
    validate_hands(members, native / 'arc/frontier/no55/hands.arc')
    mod, mrl, tex = 0x58A15856, 0x2749C8A8, 0x241F5DEB
    validate_materials(native)
    consumed = set()
    found = set()
    for kind, src, relative in tables():
        raw = (native / relative).read_bytes()
        data = json.loads(raw)
        if raw != src.read_bytes():
            raise ValueError(f"Stale manifest {relative}")
        consumed.update(recipe_items(kind, data))
        distinct = set()
        for weapon in data["equipments"]:
            ident = weapon["id"]
            if weapon["rarity"] != 11:
                raise ValueError(f"Unexpected weapon rarity for {ident}")
            code = ident - 16700
            # Keep an existing instance in its original upgrade tree. Its
            # visual alias never creates a second shop entry or a third ARC.
            legacy = 20 <= code < 40
            view = ident + 20 if legacy else ident
            primary = MODEL + str(view)
            model = [primary, primary + "_off"] if kind in HANDS else [primary]
            if ((view - 16700) not in SKINS or code in found or code % 20 != kind
                    or "derived_from" in weapon
                    or weapon["archive"] != ARCHIVE + str(view)
                    or [weapon.get("model"), weapon.get("offhand_model")] != [model[0], next(iter(model[1:]), None)]
                    or weapon.get("shop")):
                raise ValueError(f"Unexpected weapon {ident}")
            if not legacy and kind in (11, 16, 17, 18):
                doses = [9, 13, 17] if kind in (11, 17) else [13, 18, 23]
                if weapon.get("element2") != 6 or [lv.get("element_value2") for lv in weapon["levels"]] != doses:
                    raise ValueError(f"Secondary poison mismatch on {ident}")
            if kind == 3 and weapon["pwl"]["gmk_mot_no"] != 1:
                raise ValueError(f"Missing native drill action on {ident}")
            if kind == 8 and weapon.get("bin_type") != 0:
                raise ValueError(f"Power phial required on {ident}")
            if not legacy and not weapon["name"].startswith("白皇冰" if code < 20 else "苍皇冰"):
                raise ValueError(f"Wrong family on {ident}")
            if weapon["details"] != EFFECT:
                raise ValueError(f"Effect text lost on {ident}")
            line = code // 20
            # Keep the retail Lv2/3/5 encoding until every shell path handles higher rows.
            if kind == 9 and (weapon["shoot_type"] != line or
                              [lv["shoot_level"] for lv in weapon["levels"]] != [1, 2, 4]):
                raise ValueError(f"Unexpected shell type or unsafe shell level on {ident}")
            if kind not in (4, 6):
                if weapon["element"] != (5, 6, 3)[line] or not all(
                        0 < lvl["element_value"] <= 255 for lvl in weapon["levels"]):
                    raise ValueError(f"Invalid element on {ident}")
            else:
                # W04/W06 have native ammo tables and no weapon element.
                if (any(k in weapon for k in ("element", "element2"))
                        or any(k in lv for lv in weapon["levels"] for k in ("element_value", "element_value2"))):
                    raise ValueError(f"Bowgun must not carry weapon elements on {ident}")
                for lvl in weapon["levels"]:
                    if not lvl["load_shell_count"][(18, 21, 17)[line]]:
                        raise ValueError(f"Missing specialised ammo on {ident}")
            found.add(code)
            if legacy:
                continue
            arc = native / f"arc/frontier/no55/t{ident}.arc"
            entries = {(n, k): unpack() for n, k, _, _, unpack in members(arc.read_bytes())}
            actual = {n for n,k in entries if k == mod}
            # Remove path-specific material hashes. Compare actual geometry.
            body = entries[primary, mod]
            vertex_start, index_start = struct.unpack_from("<II", body, 52)
            distinct.add(body[vertex_start:index_start])
            if actual != set(model) or {n for n,k in entries if k == mrl} != actual:
                raise ValueError(f"Missing weapon part {ident} {set(entries)}")
            lmt = 0x76820D81
            expected = {primary + "_fin"} if kind == 11 else set()
            if {name for name, t in entries if t == lmt} != expected:
                raise ValueError(f"Wrong fin bank for {ident}")
            for (name, filetype), binary in entries.items():
                if not name.startswith(primary) or filetype not in (mod, mrl, tex, lmt):
                    raise ValueError(f"Non-local reference in {arc.name}")
                if filetype == lmt and (binary[:8] != b"LMT\x00C\x00\x02\x00"
                        or not all(struct.unpack_from("<II", binary, 8))):
                    raise ValueError(f"Missing fin clips in {name}")
                if filetype == tex and (not binary.startswith(b"TEX\0") or
                    any(name.encode()+b"\0" not in entries[p,mrl] for p in model)):
                    raise ValueError(f"Texture not bound {name}")
        if len(distinct) != 2:
            raise ValueError(f"Reused primary draw in {kind}")
    if consumed != DROPS | NATIVE_MATERIALS or found != {kind + i for kind in KINDS for i in (0, 20, 40)}:
        raise ValueError("Unused material, unregistered ingredient or missing weapon")

def validate_hands(members, arc):
    # No sound resources, scene references or monster archive dependencies.
    rows = list(members(arc.read_bytes()))
    kinds = {0x241F5DEB: 2, 0x2749C8A8: 2, 0x58A15856: 2, 0x6D5AE854: 10, 0x5A525C16: 1}
    if len(rows) != sum(kinds.values()):
        raise ValueError(f"Unexpected aura asset count in {arc}")
    for kind, count in kinds.items():
        items = [(p, f()) for p, k, _, _, f in rows if k == kind]
        if len(items) != count or any(not p.startswith("effect\\frontier_no55_hands\\") for p, _ in items):
            raise ValueError(f"Missing hand resource {kind:x}")
        if kind == 0x6D5AE854:
            for i in (0, 1):
                variants = [data for _, data in items[i::2]]
                if len(set(variants)) != 5:
                    raise ValueError(f"Lost hand gradient on layer {i}")
                for b in variants:
                    at = 48 + (struct.unpack_from("<I", b, 56)[0] >> 8)
                    if struct.unpack_from("<I", b, at + 4)[0] != 60:
                        raise ValueError("Unexpected plume life")
