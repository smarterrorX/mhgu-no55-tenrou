"""Check bundle policy against trusted declarations. Does not certify gameplay or read test evidence."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import stat
import sys
import zipfile

FAMILIES = {
    "W16": (16716, 16756), "W14": (16714, 16754), "W09": (16709,),
    "W17": (16717, 16757), "W07": (16707, 16747), "W11": (16711, 16751),
    "W12": (16712, 16752), "W13": (16713, 16753), "W02": (16742,),
    "W01": (16701, 16741), "W03": (16703, 16743), "W06": (16706, 16746),
}
RETAIN = {16700, 16702, 16704, 16708, 16710, 16718, 16740, 16744, 16748, 16749, 16750, 16758}
WEAPONS = RETAIN.union(*FAMILIES.values())
ED = ("XR", "Standard")
MOD = "mods/22-em114-duremudira/"
INDEX = "romfs/nativeNX/plugins/quest_index.nro"
DOC = "No55.md"
CHECKS = ("reference", "drawing", "pose", "grip", "skills", "classic", "newtype",
          "contacts", "performance", "local_party", "remote_party", "save", "rollback")


def ensure(ok, message):
    if not ok:
        raise ValueError(message)


def unique(items):
    result = {}
    for key, val in items:
        ensure(key not in result, "duplicate key: " + key)
        result[key] = val
    return result


def read(p):
    return json.loads(p.read_text("utf-8-sig"), object_pairs_hook=unique)


def model(i):
    return f"romfs/nativeNX/arc/frontier/no55/t{i}.arc"


def hash_ok(value):
    return isinstance(value, str) and re.fullmatch("[0-9a-f]{64}", value) is not None


def inventory(path):
    out = {}
    with zipfile.ZipFile(path) as z:
        for entry in z.infolist():
            name = entry.filename
            ensure(name == entry.orig_filename, "ambiguous path")
            ensure(name.startswith(MOD) and not entry.is_dir(), "bad archive root")
            ensure(not stat.S_ISLNK(entry.external_attr >> 16), "symlink")
            key = name[len(MOD):]
            ensure("\\" not in key and ":" not in key and
                   all(x not in ("", ".", "..") and x == x.rstrip(". ") for x in key.split("/")),
                   "invalid component")
            ensure(key.casefold() not in {x.casefold() for x in out}, "duplicate archive path")
            with z.open(entry) as f:
                out[key] = hashlib.file_digest(f, "sha256").hexdigest()
    return out


def check(bases, packages, approvals):
    ensure(isinstance(approvals, dict), "approval list must be an object")
    expected = {model(i) for i in WEAPONS}
    for ed in ED:
        b, p = bases[ed], packages[ed]
        ensure(b["edition"] == ed and isinstance(b["targets"], dict), "wrong edition")
        t = b["targets"]
        ensure(set(p) == set(t) and len(t) == 169, "inventory changed")
        ensure({k for k in t if re.fullmatch(r"romfs/nativeNX/arc/frontier/no55/t\d+\.arc", k)}
               == expected, "weapon inventory")
        ensure(all(hash_ok(h) for h in [*t.values(), *p.values()]), "bad digest")
        ensure(all(t[k] == p[k] for k in t if k not in expected and k != DOC),
               "non-appearance change")
        ensure(all(t[model(i)] == p[model(i)] for i in RETAIN), "retained item changed")
    for tables in ({k: bases[k]["targets"] for k in ED}, packages):
        a, b = (tables[k] for k in ED)
        ensure(set(a) == set(b) and {k for k in a if a[k] != b[k]} == {INDEX, DOC},
               "edition mismatch")
    changed = {i for i in WEAPONS if bases["XR"]["targets"][model(i)] != packages["XR"][model(i)]}
    ensure(set(approvals) == {str(i) for i in changed}, "approval scope differs")
    approved = []
    used_proofs = set()
    for kind, ids in FAMILIES.items():
        if not changed.intersection(ids):
            continue
        ensure(changed.issuperset(ids), "incomplete family: " + kind)
        for i in ids:
            row = approvals[str(i)]
            ensure(isinstance(row, dict) and row.get("arc") == packages["XR"][model(i)],
                   "approval does not match final ARC")
            proof = row.get("proofs")
            ensure(isinstance(proof, dict) and set(proof) == set(CHECKS)
                   and all(hash_ok(v) for v in proof.values()), "incomplete evidence")
            ensure(len(set(proof.values())) == len(CHECKS) and not used_proofs.intersection(proof.values()),
                   "duplicated evidence reference")
            used_proofs.update(proof.values())
            hits, total = row.get("matched"), row.get("eligible")
            ensure(type(hits) is int and type(total) is int and 0 < hits <= total
                   and 100 * hits >= 99 * total, "unverified remote damage")
        approved.append(kind)
    return {"declared_families": approved, "changed": sorted(changed),
            "retained": sorted(WEAPONS - changed), "files_per_edition": len(packages["XR"])}


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("baseline", type=Path, help="directory containing XR.json and Standard.json")
    ap.add_argument("xr", type=Path)
    ap.add_argument("standard", type=Path)
    ap.add_argument("--approvals", type=Path)
    a = ap.parse_args()
    try:
        result = check({e: read(a.baseline / (e + ".json")) for e in ED},
                       {"XR": inventory(a.xr), "Standard": inventory(a.standard)},
                       read(a.approvals) if a.approvals else {})
    except (KeyError, TypeError, ValueError, RuntimeError, OSError, zipfile.BadZipFile) as exc:
        print(str(exc), file=sys.stderr)
        return 1
    print(json.dumps(result, indent=2))
    return 0


if __name__ == "__main__":
    sys.exit(main())
