"""Check pre-design capture records for the W24 project. No game, network or save access."""
import argparse
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path
import sys

# The other member of a pair may be a retained original or a released item.
SCOPE = {
    "W16": (16716, 16756), "W14": (16714, 16754),
    "W09": (16709,), "W17": (16717, 16757),
    "W07": (16707, 16747), "W11": (16711, 16751),
    "W12": (16712, 16752), "W13": (16713, 16753), "W02": (16742,),
    "W01": (16701, 16741), "W03": (16703, 16743), "W06": (16706, 16746),
}
SHARED = (
    "stowed_rear", "stowed_side", "draw", "ready", "opening", "combo",
    "recovery", "sheathe", "restowed", "redraw", "grip_path",
)
SPECIFIC = {
    "W16": ("slash", "hammer", "fold", "unfold", "stow_from_hammer", "direct_draw_hammer", "both_halves"),
    "W14": ("sword", "axe", "insertion", "separation", "stow_from_axe", "direct_draw_axe", "guard_back"),
    "W09": ("guard", "fire", "reload", "folded_barrel"),
    "W17": ("long", "short", "air", "detonate"),
    "W07": ("spirit", "roundslash", "scabbard"),
    "W11": ("demon", "dual_return"),
    "W12": ("performance", "encore"),
    "W13": ("vault", "recall"),
    "W02": ("charge", "spin", "slam"),
    "W01": ("shield", "item", "guard"),
    "W03": ("high", "charge", "guard"),
    "W06": ("aim", "reload", "rapid_fire"),
}


def template():
    return {
        "schema": 1,
        "types": {
            key: {"build": "", "controller": "", "style": "", "model": "",
                  "shots": {}, "review": ""}
            for key in SCOPE
        },
        "items": {str(wid): {"reference": "", "observed": {}, "decision": ""}
                  for pair in SCOPE.values() for wid in pair},
    }


def digest(path):
    h = sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def present(record, keys):
    return isinstance(record, dict) and all(
        isinstance(record.get(k), str) and record[k].strip() for k in keys
    )


def proof(base, sample, cache):
    if not present(sample, ("media", "sha256", "action", "note")):
        return False
    try:
        rel = Path(sample["media"])
        if rel.is_absolute() or ".." in rel.parts or rel.drive:
            return False
        p = (base / rel).resolve(strict=True)
        if not p.is_relative_to(base) or not p.is_file():
            return False
        if p not in cache:
            with p.open("rb") as f:
                sig = f.read(12)
            kind = p.suffix.lower()
            ok = ((kind == ".png" and sig.startswith(b"\x89PNG\r\n\x1a\n"))
                  or (kind == ".mp4" and sig[4:8] == b"ftyp"))
            cache[p] = digest(p) if ok else None
        if cache[p] != sample["sha256"]:
            return False
        if p.suffix.lower() == ".mp4":
            return type(sample.get("frame")) is int and sample["frame"] >= 0
        return True
    except (OSError, ValueError, RuntimeError):
        return False


def missing(root, reports, keys, cache, conflicts):
    if not isinstance(reports, dict):
        return list(keys)
    gaps = []
    seen = set()
    for key in keys:
        rec = reports.get(key)
        if not proof(root, rec, cache):
            gaps.append(key)
            continue
        marker = (rec["sha256"], rec["frame"] if rec["media"].lower().endswith(".mp4") else None)
        if marker in conflicts or marker in seen:
            gaps.append(key)
        seen.add(marker)
    return gaps


def audit(doc, root):
    """A complete record allows drawing review only. Never approve a release."""
    if not isinstance(doc, dict) or type(doc.get("schema")) is not int or doc["schema"] != 1:
        raise ValueError("unknown schema")
    want = template()
    for field in ("types", "items"):
        if not isinstance(doc.get(field), dict) or set(doc[field]) != set(want[field]):
            raise ValueError("unexpected " + field + " inventory")
        if any(not isinstance(x, dict) for x in doc[field].values()):
            raise ValueError("invalid record in " + field)
    root = Path(root).resolve(strict=True)
    cache, result = {}, {}
    used = Counter()
    for family, ids in SCOPE.items():
        sets = [doc["types"][family].get("shots")]
        sets.extend(doc["items"][str(wid)].get("observed") for wid in ids)
        for group in sets:
            if not isinstance(group, dict):
                continue
            for label in SHARED + SPECIFIC[family]:
                rec = group.get(label)
                if proof(root, rec, cache):
                    frame = rec["frame"] if rec["media"].lower().endswith(".mp4") else None
                    used[rec["sha256"], frame] += 1
    conflicts = {item for item, n in used.items() if n > 1}
    for key, ids in SCOPE.items():
        ref = doc["types"][key]
        gaps = missing(root, ref.get("shots"), SHARED + SPECIFIC[key], cache, conflicts)
        if not present(ref, ("build", "controller", "style", "model", "review")):
            gaps.append("reference_metadata")
        for wid in ids:
            it = doc["items"][str(wid)]
            issues = gaps.copy()
            if it.get("reference") != key:
                issues.append("reference")
            # Record the current installed appearance separately from its motion template.
            checks = SHARED + SPECIFIC[key]
            issues.extend("item." + k for k in missing(root, it.get("observed"), checks, cache, conflicts))
            if it.get("decision") != "reviewed":
                issues.append("item.review")
            result[str(wid)] = issues
    return result


def unique(pairs):
    counts = Counter(k for k, _ in pairs)
    if any(n > 1 for n in counts.values()):
        raise ValueError("duplicate field")
    return dict(pairs)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("file", type=Path)
    args = parser.parse_args()
    try:
        doc = json.loads(args.file.read_text("utf-8-sig"), object_pairs_hook=unique)
        rows = audit(doc, args.file.parent)
    except (OSError, ValueError) as exc:
        print(str(exc), file=sys.stderr)
        return 2
    print(json.dumps({"ready_for_drawing_review": [k for k, v in rows.items() if not v],
                      "missing": {k: v for k, v in rows.items() if v}}, indent=2))
    return int(any(rows.values()))


if __name__ == "__main__":
    sys.exit(main())
