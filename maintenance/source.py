"""Rebuild No.55 from a pinned local Git object without writing the upstream index."""
from pathlib import Path
import argparse
import ast
import hashlib
import json
import os
import re
import subprocess
import tempfile
import tomllib

ROOT = Path(__file__).resolve().parents[1]
MONSTER = "plugins/em114-duremudira/"
QUEST = "separate/quest-index/"
GIT_ENV = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
GIT_ENV.update(GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull,
               GIT_NO_LAZY_FETCH="1", GIT_OPTIONAL_LOCKS="0", GIT_TERMINAL_PROMPT="0")


def require(ok, message):
    if not ok:
        raise ValueError(message)


def git(folder, *args, data=None):
    return subprocess.run(["git", "-c", "core.autocrlf=false", *args], cwd=folder,
                          input=data, stdout=subprocess.PIPE, check=True, env=GIT_ENV).stdout


def read(folder, *args):
    return git(folder, *args).decode("utf-8").strip()


def encode(obj):
    return (json.dumps(obj, ensure_ascii=False, indent=2) + "\n").encode()


def digest(data):
    return hashlib.sha256(data).hexdigest()


# The upstream PC data is a private build input. Keep only an include marker
# and the digest of the canonical local expansion, never the selected rows.
AI = MONSTER + "src/ai.rs"
AI_TEST = MONSTER + "tests/verify_ai.py"
INCLUDE = b'include!(env!("NO55_SELECTOR_RS"))'
SELECTOR_SHA256 = "11a28e9432119ade610d5087fd05c1139b3602b768e90e454a10a559e2fb8f3a"
READ_TABLE = b"    return ast.literal_eval(table[1])"
READ_LOCAL = b"""    import os
    local = Path(os.environ["NO55_SELECTOR_RS"])
    return ast.literal_eval(local.read_text(encoding="utf-8"))"""


def externalize(files):
    ai = files[AI]
    match = re.search(rb"const SELECTOR: [^=]+= (.*?);", ai, re.S)
    require(match and (match[1] == INCLUDE or digest(match[1]) == SELECTOR_SHA256),
            "Unknown selector. Review the local EMD and update the parser first")
    files[AI] = ai[:match.start(1)] + INCLUDE + ai[match.end(1):]
    files[AI_TEST] = files[AI_TEST].replace(READ_TABLE, READ_LOCAL)
    require(READ_LOCAL in files[AI_TEST], "Check verify_ai.py selector input")


def selector(path):
    from struct import unpack_from
    b = path.read_bytes()
    require(len(b) > 40, "Unpacked mhfemd required")
    directory = int.from_bytes(b[36:40], "little")
    require(directory + 437 * 4 <= len(b), "Invalid mhfemd directory")
    lines = ["["]
    for slot in (435, 436):
        off = unpack_from("<I", b, directory + slot * 4)[0]
        stop = b.find(b"\x83\xff\xff\x01", off, off + 4096)
        require(off < stop, f"Missing script {slot}")
        chunk = b[off:stop]
        lines.append("    [")
        markers = list(re.finditer(b"\x80\x00(.)", chunk, re.S))
        require(len(markers) == 9, f"Unexpected row count in {slot}")
        for marker in markers:
            row = []
            pos = marker.end()
            for case in range(1, marker[1][0] + 1):
                op, number, count, command, kind, macro = chunk[pos:pos+6]
                require((op, number, command, kind) == (128, case, 130, 3), "Unexpected opcode")
                row.extend([macro] * count)
                pos += 6
            require(len(row) == 32 and chunk[pos:pos+2] == b"\x80\xff", "Invalid selector row")
            lines.append(f"        {row},")
        lines.append("    ],")
    result = "\n".join([*lines, "]"]).encode()
    require(digest(result) == SELECTOR_SHA256, "Unexpected PC table version")
    return result


def load(folder, rel):
    path = folder / rel
    require(path.resolve() == path and path.is_file(), f"Missing or linked file: {rel}")
    raw = path.read_bytes().replace(b"\r\n", b"\n")
    text = raw.decode("utf-8-sig")
    require(b"\0" not in raw and "\r" not in text and "<" * 7 + " " not in text,
            f"Non-text bytes or conflict markers: {rel}")
    if path.suffix == ".py":
        ast.parse(text, rel)
    elif path.suffix == ".json":
        json.loads(text)
    elif path.suffix == ".toml" or path.name == "Cargo.lock":
        tomllib.loads(text)
    return raw


def put(folder, rel, data):
    target = folder / rel
    require(target.resolve() == target, f"Linked destination: {rel}")
    target.parent.mkdir(exist_ok=True, parents=True)
    if not target.exists() or target.read_bytes() != data:
        target.write_bytes(data)


def scope():
    spec = json.loads(load(ROOT, "scope.json"))
    groups = ["added", "modified", "quest", "reuse"]
    for rel in [spec["template"], *(k for name in groups for k in spec[name])]:
        require(re.fullmatch(r"[a-zA-Z0-9._/-]+", rel) and not rel.startswith(("/", "-"))
                and not set(rel.lower().split("/")) & {"", ".", "..", ".git", "target", "dist"}
                and (rel == spec["template"] or rel.endswith((".toml", ".py", ".rs",
                     ".json", ".md", ".ld", ".gitignore", "Cargo.lock"))), f"Unsafe path: {rel}")
    names = spec["added"] + spec["modified"] + [MONSTER + n for n in spec["reuse"]]
    require(len(set(names)) == len(names) and all(n.startswith(("crates/", "plugins/", "tools/", "docs/"))
            and not n.startswith("plugins/mhgu-sdk-runtime/") for n in names), "Invalid patch scope")
    return spec


def expected(spec):
    files = {"README.md", "PUBLISHING.md", "MAINTENANCE.md", "CHANGELOG.md", "scope.json",
             "release.json", "shared.patch", ".gitignore", ".gitattributes", "maintenance/source.py"}
    files.update("maintenance/equipment/" + name for name in (
        "preflight.py", "contracts.json", "archive_layers.py", "legacy_levels.py", "weapon_archives.py", "stage_equipment.pyw",
        "test_preflight.py", "adapt.py", "equipment_app.py", "equipment_setup.py", "equipment_store.py",
        "startup_gate.c", "startup_install.py", "startup_worker.py", "test_startup_install.py",
        "test_startup_worker.py", "installer_order.py", "save_guard.py", "build_portable.py",
        "test_adapt.py", "test_equipment_store.py", "test_installer_order.py", "test_save_guard.py"))
    return files | set(spec["added"]) | {QUEST + k for k in spec["quest"]}


def check_scope(spec):
    if (ROOT / ".git").exists():
        visible = set(read(ROOT, "ls-files", "--cached", "--others", "--exclude-standard").splitlines())
        diff = expected(spec) ^ visible
        require(not diff, f"Review unexpected or missing paths in source repository: {sorted(diff)}")
    for name in expected(spec):
        content = load(ROOT, name)
        if name != "maintenance/source.py":
            require(not re.search(rb"(?i)(?:\b[a-z]:[\\/](?!/)|/users/|/home/|gh[pousr]_[a-z0-9]{20}|"
                                  rb"-----BEGIN [A-Z ]*PRIVATE KEY-----)", content), f"Local path or secret in {name}")


def stage(folder, files):
    for name, raw in files.items():
        put(folder, name, raw)
    git(folder, "add", "-f", "--", *sorted(files))


def replay(work, upstream, spec, refresh):
    base = spec["base"]
    require(re.fullmatch("[a-f0-9]{40}", base), "Expected a full upstream commit")
    git(upstream, "cat-file", "-e", base + "^{commit}")
    objects = Path(read(upstream, "rev-parse", "--path-format=absolute", "--git-path", "objects"))
    git(work, "init", "-q", "--template=", "--object-format=sha1")
    put(work, ".git/objects/info/alternates", (objects.as_posix() + "\n").encode())
    git(work, "read-tree", base)
    tracked = set(read(work, "ls-tree", "-r", "--name-only", base).splitlines())
    paths = set(spec["added"]) | {MONSTER + k for k in spec["reuse"]}
    require(paths.isdisjoint(tracked) and set(spec["modified"]) <= tracked, "Upstream path ownership changed")
    source = upstream if refresh else ROOT
    added = {k: load(source, k) for k in spec["added"]}
    if refresh:
        externalize(added)
    require(INCLUDE in added[AI] and READ_LOCAL in added[AI_TEST], "Keep the EMD selector outside Git")
    quest = {k: load(ROOT, QUEST + k) for k in spec["quest"]}
    templates = {k: git(work, "show", f"{base}:{spec['template']}/{k}") for k in spec["reuse"]}
    quest.update({k: v for k, v in templates.items() if k != ".gitignore"})
    diff = ["diff", "--cached", "--no-ext-diff", "--no-color", "--no-renames", "--full-index", base]
    if refresh:
        require(read(upstream, "rev-parse", "HEAD") == base, "Rebase the reviewed source checkout first")
        require(not read(upstream, "ls-files", "-u"), "Unresolved conflicts")
        modified = set(read(upstream, "diff", "--no-ext-diff", "--name-only", base).splitlines())
        new = set(read(upstream, "ls-files", "--others", "--exclude-standard").splitlines())
        selected = paths | set(spec["modified"])
        # Git for Windows may leave CRLF in unmodified checkout files.
        # Compare only unexpected tracked paths against the pinned LF contents.
        for k in modified - selected:
            if k in tracked and load(upstream, k) == git(work, "show", f"{base}:{k}"):
                modified.remove(k)
        differing = (modified | new) ^ selected
        require(not differing, f"Reconcile these paths with scope.json: {sorted(differing)}")
        for name, data in templates.items():
            require(load(upstream, MONSTER + name) == data, f"Upstream scaffold changed: {name}")
        stage(work, {k: load(upstream, k) for k in spec["modified"]})
        shared = git(work, *diff)
    else:
        shared = load(ROOT, "shared.patch")
        git(work, "apply", "--whitespace=error", "--cached", "-", data=shared)
    actual = read(work, "diff", "--cached", "--name-only", "--diff-filter=M", base).splitlines()
    require(sorted(actual) == sorted(spec["modified"]) and git(work, *diff) == shared,
            "Unexpected shared change or noncanonical diff")
    stage(work, {**added, **{MONSTER + name: data for name, data in templates.items()}})
    git(work, "diff", "--cached", "--check", base)
    patch = git(work, *diff)
    tree = read(work, "write-tree")
    # A clean index must reconstruct exactly the same complete tree.
    git(work, "read-tree", base)
    git(work, "apply", "--check", "--cached", "--whitespace=error", "-", data=patch)
    git(work, "apply", "--cached", "--whitespace=error", "-", data=patch)
    require(read(work, "write-tree") == tree and git(work, *diff) == patch, "Replay differs")
    meta = dict(base=base, tree=tree, patch_sha256=digest(patch),
                added=len(paths), modified=len(actual), quest={k: digest(quest[k]) for k in sorted(quest)})
    return meta, patch, quest, shared, added


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("upstream", type=lambda p: Path(p).resolve(), help="local mhgu-mods Git checkout")
    flags = cli.add_mutually_exclusive_group()
    flags.add_argument("--export", type=Path, help="write a new output directory")
    flags.add_argument("--refresh", metavar="VERSION", help="update source from a reviewed local checkout")
    cli.add_argument("--base", help="new upstream SHA, only with --refresh")
    cli.add_argument("--emd", type=Path, help="optional local unpacked mhfemd")
    args = cli.parse_args()
    weights = selector(args.emd) if args.emd else None
    spec = scope()
    require(args.refresh or not args.base, "Use --base with --refresh")
    if args.refresh:
        require(re.fullmatch(r"\d+\.\d+\.\d+(?:-[a-z0-9.-]+)?", args.refresh), "Invalid version")
        if args.base:
            spec["base"] = args.base
        # Manual edits to the separately maintained index, docs and scope are allowed.
        protected = ["shared.patch", "release.json", *spec["added"]]
        require(not read(ROOT, "status", "--porcelain", "--", *protected),
                "Commit or set aside local source changes first")
    else:
        check_scope(spec)
    with tempfile.TemporaryDirectory(dir=ROOT, prefix=".replay-") as tmp:
        meta, patch, quest, shared, added = replay(Path(tmp).resolve(), args.upstream, spec, args.refresh)
    if args.refresh:
        for k, data in added.items():
            put(ROOT, k, data)
        put(ROOT, "shared.patch", shared)
        put(ROOT, "scope.json", encode(spec))
        put(ROOT, "release.json", encode(dict(version=args.refresh, **meta)))
        check_scope(spec)
        print("Updated local files. Review git diff before committing.")
    lock = json.loads(load(ROOT, "release.json"))
    version = lock.pop("version")
    require(meta == lock, "Mismatch with release.json, review the source and upstream revision")
    if args.export:
        output = args.export.resolve()
        require(not output.is_relative_to(ROOT) and not output.is_relative_to(args.upstream),
                "Choose a separate destination outside both repositories")
        output.mkdir(parents=True, exist_ok=False)
        put(output, "No55.patch", patch)
        if weights:
            put(output, "local/selector.rs", weights)
        else:
            print("Source only. Provide --emd for a local build.")
        for k, data in quest.items():
            put(output, "quest-index/" + k, data)
        put(output, "release.json", load(ROOT, "release.json"))
    print(f"No.55 {version} | {meta['added']} added, {meta['modified']} modified | QuestIndex {len(quest)}")
    print(f"Tree {meta['tree']}\nSHA256 {meta['patch_sha256']}")


if __name__ == "__main__":
    try:
        main()
    except (ValueError, OSError, subprocess.CalledProcessError) as exc:
        raise SystemExit(f"Source verification failed: {exc}")
