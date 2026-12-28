"""Optional post-build pass for District II. The original full archive stays intact."""
import argparse
from collections import Counter, defaultdict
from hashlib import sha256
from heapq import heappop, heappush
from pathlib import Path
import os
import re
import struct
import sys
import zlib
from tempfile import TemporaryDirectory

PLUGIN = Path(__file__).resolve().parent
REPO = PLUGIN.parents[1]
sys.path[:0] = [str(PLUGIN), str(REPO / "tools")]
import atlas
from frontier_quest import archive

NRO = "em115_duremudira_district2.nro"
ARC = "em115_00.arc"
FX = re.compile(r"\bFX_\d+_\d+\b")
COUNT = 4640
# Preserve previously observed entries even if a later version drops a caller.
# These are the HD bank and definition, not numerical GU route indices.
PROTECTED = {
    1160: (0, 6, 7, 8, 10, 11, 12, 13, 14, 20, 24, 25, 29),
    1161: (0, 3, 6, 7, 8, 9, 10, 11, 12, 15, 18, 25),
    1162: (2, 3, 4, 8, 9, 10, 14, 24, 27, 28, 35, 36, 37, 38),
    1163: (0, 6, 7, 8, 10, 11, 12, 13, 14, 20, 24, 29, 34, 36, 37),
    1164: (0, 3, 6, 7, 8, 9, 10, 11, 12, 15, 18, 19),
    1165: (2, 3, 4, 8, 9, 10, 13, 24, 25, 26, 31, 34, 35, 38, 50, 60, 61),
    1166: (0, 6, 7, 8, 10, 11, 12, 13, 14, 20, 24, 25, 31, 32, 33, 34, 36, 37, 38, 41, 43, 45, 48, 49, 50),
    1167: (0, 3, 6, 7, 8, 9, 10, 11, 12, 15, 18, 19, 20, 24, 27, 28, 35, 36, 38, 39, 42, 44, 45, 46),
    1168: (2, 3, 4, 8, 9, 10, 13, 14, 24, 25, 26, 50, 52, 53),
}

# Changed dispatch logic requires review. New named constants only add coverage.
CONSUMERS = (
    "effects.rs", "effects/calls.rs", "effects/plume.rs", "effects/units.rs",
    "effects/units/pulses.rs",
)
AUDIT = "d21f92a7a8e6a613502b84e2ad159070d6c9fc7d6d1372f853abf798ae90becb"


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def read_sources():
    src = PLUGIN / "src"
    files = {p.relative_to(src).as_posix(): p.read_text("utf-8") for p in src.rglob("*.rs")}
    return files


def callers(files):
    roots = set()
    digest = sha256()
    for name in CONSUMERS:
        source = files[name]
        roots.update(FX.findall(source))
        if name == "effects.rs":
            # A standalone, named invocation cannot select an unlisted layer.
            source = re.sub(r"(?m)^[ \t]*flash\(ctx, port::FX_\d+_\d+, \w+, \w+\);[ \t]*\n", "", source)
        body = "\n".join(line.strip() for line in source.splitlines()
                         if line.strip() and not line.lstrip().startswith("//"))
        digest.update(FX.sub("@FX", body).encode() + b"\0")
    for rel in ("mhgu-sdk/src/particle.rs", "mhfz-sdk/src/effects/children.rs"):
        digest.update((REPO / "crates" / rel).read_text("utf-8").encode() + b"\0")
    require(digest.hexdigest() == AUDIT, f"review particle dispatch {digest.hexdigest()}")
    paths = {"brain.rs": "brain/motion.rs", "brain/motion.rs": "capture.rs",
             "lib.rs": "../target/assets/bindings.rs"}
    for name, source in files.items():
        if name in CONSUMERS:
            continue
        if name in paths:
            source = source.replace(f'#[path = "{paths[name]}"]', "", 1)
        require(not re.search(r"\bFX_|EFFECTS|GROUND_SHADOW|emit_tracked|child_tracks|with_routes|"
                              r"RouteBatch|BankSource|frontier_em115|motion_effects|units::(?:emit|attach)|"
                              r"include\w*\s*!|#\s*\[\s*path", source), f"review additional consumer {name}")
    return roots


def coverage(files, names, image, reserve=()):
    declarations = re.compile(r"pub const (FX_\d+_\d+):usize=(\d+);")
    ids = {name: int(i) for name, i in declarations.findall(names)}
    require(len(declarations.findall(names)) == len(ids) == 354 and set(ids.values()) == set(range(354)),
            "invalid generated FX catalogue")
    sources = callers(files) | set(reserve)
    # Keep every reference in the generated binding, including every child parent
    # and destination whether or not a particular actor happens to use that branch.
    refs = declarations.sub("", names)
    sources.update(FX.findall(refs))
    sources.update(f"FX_{bank}_{n}" for bank, indices in PROTECTED.items() for n in indices)
    require(sources <= ids.keys(), "unmapped route")
    mot = re.findall(r"MotionEffect\{[^{}\n]+route:FX_\d+_\d+\},", names)
    kids = re.findall(r"ChildEmitter \{ route: (FX_\d+_\d+),[^{}\n]+\},", names)
    parents = re.findall(r"pub const CHILDREN_(\d+_\d+): &\[ChildEmitter\] = &\[", names)
    links = re.findall(r"^(FX_\d+_\d+) => CHILDREN_(\d+_\d+),", names, re.M)
    require(len(links) == len(parents) == len(set(parents)) >= 36
            and {key for _, key in links} == set(parents)
            and all(tag == "FX_" + key and tag not in kids for tag, key in links),
            "nested child or mismatched parent controller")
    require(len(mot) == names.count("MotionEffect{") >= 60 and len(kids) == names.count("ChildEmitter {") >= 48
            and names.count("route:") == len(mot) + len(kids) + 2, "unreviewed MOT/child dispatch")
    require("pub const GROUND_SHADOW: usize = 354;" in names, "missing shadow")
    matches = re.findall(r'pub const EFFECTS: .+BankSource::new\(c".+?", &\[(.*?)\]\);', names)
    require(len(matches) == 1, "ambiguous bank")
    bank = bytes(map(int, matches[0].split(",")))
    layout = "\n".join(sorted(ids, key=ids.get)).encode() + bank
    require(sha256(layout).hexdigest() == "34617dd66919ccf2c95f0c33a274838edf4b93b036c3cc1e9c1ba9edd8830c2c",
            "review changed names, route numbers or selector ranges")
    ro, size = struct.unpack_from("<II", image, 0x28)
    require(image[16:20] == b"NRO0" and ro + size <= len(image)
            and image[ro:ro+size].count(bank) == image.count(bank) == 1
            and image.count(atlas.PEL[0].encode() + b"\0") == image.lower().count(b"effect\\frontier_em") == 1
            and b"em939" not in image.lower(), "NRO or bank mismatch")
    ranges = list(struct.iter_unpack("<HH", bank))
    require(len(ranges) == 355 and ranges[-1] == (COUNT - 1, 1), "unexpected route layout")
    selected = {ids[name] for name in sources} | {354}
    end, keep = 0, set()
    for i, (start, length) in enumerate(ranges):
        require(start == end and length, "route gap or overlap")
        end = start + length
        if i in selected:
            keep.update(range(start, end))
    require(end == COUNT and len(keep) >= 2892, "incomplete coverage")
    return keep


def catalogue(raw):
    objects = atlas._catalogue(raw)
    header = 12 + 80 * len(objects)
    pos = (header + 0x7fff) & ~0x7fff
    require(not any(raw[header:pos]), "invalid ARC directory padding")
    for i, (flags, block, _) in enumerate(objects.values()):
        offset = struct.unpack_from("<I", raw, 12 + i * 80 + 76)[0]
        require(offset == pos and flags >> 29 == 2 and block, "overlap, alignment or compression changed")
        pos += len(block)
    require(pos == len(raw), "unexpected ARC tail")
    return objects


def validate(objects):
    require(len(objects) == 4388 and [k for k in objects if k[1] == atlas.PEL[1]] == [atlas.PEL],
            "expected a complete District II archive after atlas sharing")
    refs = set()
    bank = atlas.BANK.encode()
    for key, (_, _, read) in objects.items():
        name, kind = key
        if key == atlas.PEL:
            continue
        data = read()
        if kind == atlas.EFL:
            require(name.startswith(atlas.BANK + "e") and data.startswith(b"EFL\0\x06\x03\x12\x20"),
                    "unexpected generator")
        # Only generated material/model and texture references may bypass PEL.
        for field in data.lower().split(bank.lower())[1:]:
            suffix = field.split(b"\0", 1)[0]
            require(re.fullmatch(rb"[mt]\d+", suffix), "unknown reference or direct EFL consumer")
            dest = atlas.BANK + suffix.decode("ascii")
            if kind == atlas.EFL:
                require(suffix.startswith(b"m"), "unknown emitter dependency")
                refs.update(((dest, atlas.MATERIAL), (dest, 0x58A15856)))
            else:
                require(kind == atlas.MATERIAL, "unexpected particle bank reader")
                refs.add((dest, atlas.TEXTURE))
    require(refs <= objects.keys(), "unresolved particle model, material or skin")


def projection(objects, keep):
    pel = objects[atlas.PEL][2]()
    rows = list(atlas._rows(pel, COUNT))
    counts = Counter(path for path, _ in rows)
    require(len(counts) == 3766 and counts.keys() == {path for path, kind in objects if kind == atlas.EFL},
            "generator or PEL inventory changed")
    live = {rows[i][0] for i in keep}
    omit = counts.keys() - live
    require(len(omit) == sum(path in omit for path, _ in objects), "omitted name aliases a different class")
    # Reuse an existing path of equal length. Keep the original offsets, IDs
    # and all timing/pose data. Do not turn the shadow into a global fallback.
    pools = defaultdict(list)
    for name in live - {rows[-1][0]}:
        size = objects[name, atlas.EFL][0] & 0x1fffffff
        heappush(pools[len(name)], (counts[name], size, name))
    out = bytearray(pel[:16])
    for index, (name, tail) in enumerate(rows):
        if name in omit:
            pool = pools[len(name)]
            require(index not in keep and pool and pool[0][0] < 3, "no safe equal-length substitute")
            links, size, name = heappop(pool)
            heappush(pool, (links + 1, size, name))
        out.append(len(name))
        out.extend(name.encode("ascii"))
        out.extend(tail)
    out.extend(pel[-4:])
    require(len(out) == len(pel), "PEL offset drift")
    return bytes(out), omit


def verify(before, candidate, keep, expected, omit):
    after = catalogue(candidate)
    require(list(after) == [k for k in before if k[0] not in omit], "membership or load order changed")
    for key, (flags, block, _) in after.items():
        original, packed, _ = before[key]
        require(flags == original and (key == atlas.PEL or block == packed), f"unexpected change to {key}")
    data = after[atlas.PEL][2]()
    require(data == expected, "different PEL from projection")
    old = atlas._rows(before[atlas.PEL][2](), COUNT)
    paths = set()
    for i, ((a, original), (b, current)) in enumerate(zip(old, atlas._rows(data, COUNT), strict=True)):
        require(original == current and len(a) == len(b), "selector, offset or timing changed")
        require(a == b or (i not in keep and a in omit), "redirected a live or shared generator")
        paths.add(b)
    require(paths == {path for path, kind in after if kind == atlas.EFL}, "unresolved PEL or stray generator")


def inputs(native):
    binary = (native / "plugins" / NRO).read_bytes()
    require(binary == (PLUGIN / NRO).read_bytes(), "use the matching local NRO and bindings")
    require(not any((native / "arc/enemy").glob("em939*.arc")), "split archive is outside this profile")
    for plugin in (native / "plugins").rglob("*.nro"):
        if plugin != native / "plugins" / NRO:
            require(atlas.BANK.lower().encode() not in plugin.read_bytes().lower(), "bank used by sibling plugin")
    return read_sources(), (PLUGIN / "target/assets/bindings.rs").read_text("utf-8"), binary


def process(native, *, output=None, check=None, reserve=(), limit=3009):
    source = native / "arc/enemy" / ARC
    initial = inputs(native)
    keep = coverage(*initial, reserve)
    raw = source.read_bytes()
    before = catalogue(raw)
    validate(before)
    pel, omit = projection(before, keep)
    count = len(before) - len(omit)
    require(0 < count <= limit < len(before), f"projected {count} exceeds reviewed limit {limit}")
    print(f"{len(keep)} protected selectors. {len(before)} -> {count} members. Omit {len(omit)} EFL.")
    if not output and not check:
        return
    if check:
        result = check.read_bytes()
    else:
        def replace(name, kind, _load):
            if (name, kind) == atlas.PEL:
                return name, pel
        result = archive(source, replace, omit=omit)
    verify(before, result, keep, pel, omit)
    require(initial == inputs(native) and source.read_bytes() == raw, "rebuild after concurrent source changes")
    if output:
        # Link only after readback. Never replace the input or an older candidate.
        with TemporaryDirectory(dir=output.parent) as scratch:
            staged = Path(scratch) / ARC
            staged.write_bytes(result)
            require(staged.read_bytes() == result, "staging readback failed")
            os.link(staged, output)
    print(f"Saved {len(raw)-len(result)} bytes. SHA-256 {sha256(result).hexdigest()}.")

if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--native", type=Path, required=True, help="complete nativeNX source folder")
    parser.add_argument("--reserve", action="append", default=[], help="also retain this named FX route")
    parser.add_argument("--max-members", type=int, default=3009, help="reviewed upper bound (default 3009)")
    action = parser.add_mutually_exclusive_group()
    action.add_argument("--output", type=Path, help="new candidate ARC, parent must already exist")
    action.add_argument("--verify", type=Path, help="read back an existing candidate")
    args = parser.parse_args()
    try:
        process(args.native, output=args.output, check=args.verify, reserve=args.reserve, limit=args.max_members)
    except (OSError, ValueError, KeyError, IndexError, struct.error, zlib.error) as error:
        parser.error(f"keep the complete ARC: {error}")
