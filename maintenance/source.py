"""Rebuild No.55 from a pinned local Git object without writing the upstream index."""
from pathlib import Path
import argparse
import ast
import hashlib
import json
import os
import posixpath
import re
import subprocess
import tempfile
import tomllib

ROOT = Path(__file__).resolve().parents[1]
MONSTER = "plugins/em114-duremudira/"
DISTRICT = "plugins/em115-duremudira-district2/"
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


def check_checkout(folder):
    # Windows Git often checks LF blobs out as CRLF. Normalize only the
    # read-only status comparison. The rebuilt tree must still match HEAD.
    dirty = read(folder, "-c", "core.autocrlf=input", "status", "--porcelain", "--untracked-files=no")
    require(not dirty, "Commit the reviewed tree on a branch before refreshing")
    require(not read(folder, "ls-files", "-u"), "Unresolved conflicts")


def encode(obj):
    return (json.dumps(obj, ensure_ascii=False, indent=2) + "\n").encode()


def digest(data):
    return hashlib.sha256(data).hexdigest()


# The build tool generates SELECTOR from the user's own EMD under
# target/assets. Check the source seam and never stage generated bindings.
AI = MONSTER + "src/ai.rs"
ASSETS = MONSTER + "assets/src/main.rs"
SELECTOR_SHA256 = "11a28e9432119ade610d5087fd05c1139b3602b768e90e454a10a559e2fb8f3a"


def check_selector(added):
    require(b"use crate::port::SELECTOR;" in added[AI] and
            b"[selector(source, 435)?, selector(source, 436)?]" in added[ASSETS],
            "Review the build-time EMD selector")
    if DISTRICT + "Cargo.toml" in added:
        require(b"port::SELECTOR[" in added[DISTRICT + "src/brain.rs"] and
                b"pub const SELECTOR: [[[u8; 32]; 5]; 8] = {bands:?}" in added[DISTRICT + "assets/src/behavior.rs"],
                "Review the District II build-time EMD selector")
    for path, content in added.items():
        require(not path.endswith("/bindings.rs") and not re.search(
                rb"const SELECTOR:[^=]+=[\s]*\[", content), f"Unexpected generated table: {path}")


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
    return validate(rel, path.read_bytes())


def validate(rel, data):
    path = Path(rel)
    raw = data.replace(b"\r\n", b"\n")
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


def scaffold(spec):
    """Expand both plugins from the same verified upstream scaffold."""
    if DISTRICT + "Cargo.toml" in spec["added"]:
        folders = (MONSTER, DISTRICT)
    else:
        folders = (MONSTER,)
    return {root + name: name for root in folders for name in spec["reuse"]}


def scope():
    spec = json.loads(load(ROOT, "scope.json"))
    groups = ["added", "modified", "quest", "reuse", "quest_templates", "player_added", "player_modified"]
    for rel in [spec["template"], *(k for name in groups for k in spec[name])]:
        require(re.fullmatch(r"[a-zA-Z0-9._/-]+", rel) and not rel.startswith(("/", "-"))
                and not set(rel.lower().split("/")) & {"", ".", "..", ".git", "target", "dist"}
                and (rel in (spec["template"], MONSTER + ".gitattributes", DISTRICT + ".gitattributes") or rel.endswith((".toml", ".py", ".rs",
                     ".json", ".md", ".ld", ".gitignore", "Cargo.lock"))), f"Unsafe path: {rel}")
    names = spec["added"] + spec["modified"] + list(scaffold(spec))
    require(len(set(names)) == len(names) and all(n.startswith(("crates/", "plugins/", "tools/", "docs/"))
            for n in names), "Invalid patch scope")
    require(len(names) == len({n.casefold() for n in names}), "Case collision in patch scope")
    require(set(spec["player_added"]) <= set(spec["added"]) and
            set(spec["player_modified"]) <= set(names) - set(spec["player_added"]) and
            all(n.startswith((MONSTER, "plugins/frontier-maps/")) for n in
                spec["player_added"] + spec["player_modified"]), "Invalid player-only split")
    require(set(spec["quest_templates"]) <= set(spec["reuse"]) | {"build.rs"},
            "Unexpected standalone template")
    return spec


def expected(spec):
    files = {"README.md", "PUBLISHING.md", "MAINTENANCE.md", "CHANGELOG.md", "scope.json",
             "release.json", "shared.patch", ".gitignore", ".gitattributes", "maintenance/source.py",
             "maintenance/player.patch", "maintenance/party_logs.py", "maintenance/test_party_logs.py",
             "maintenance/verify_lobby.py", "maintenance/wid2-guest.patch", "maintenance/test_source.py",
             "maintenance/verify_volley.rs", "maintenance/replay.py", "maintenance/verify_reactions.py",
             "SOURCES.md", "VALIDATION.md"}
    files.update("maintenance/equipment/" + name for name in (
        "preflight.py", "contracts.json", "archive_layers.py", "legacy_levels.py", "weapon_archives.py", "stage_equipment.pyw",
        "test_preflight.py", "adapt.py", "equipment_app.py", "equipment_setup.py", "equipment_store.py",
        "startup_gate.c", "startup_install.py", "startup_worker.py", "test_startup_install.py",
        "test_startup_worker.py", "installer_order.py", "save_guard.py", "build_portable.py",
        "test_adapt.py", "test_equipment_store.py", "test_installer_order.py", "test_save_guard.py"))
    files.update("maintenance/district/" + name for name in (
        "README.md", "district_logs.py", "test_district_logs.py"))
    files.update("maintenance/newtype/" + name for name in ("README.md", "bridge.patch", "gear.patch"))
    return files | set(spec["added"]) | {QUEST + k for k in spec["quest"]}


def check_scope(spec, pending=None):
    pending = pending or {}
    if (ROOT / ".git").exists():
        visible = set(read(ROOT, "ls-files", "--cached", "--others", "--exclude-standard").splitlines())
        diff = expected(spec) ^ (visible | pending.keys())
        require(not diff, f"Review unexpected or missing paths in source repository: {sorted(diff)}")
    for name in expected(spec):
        content = validate(name, pending[name]) if name in pending else load(ROOT, name)
        if name != "maintenance/source.py":
            require(not re.search(rb"(?i)(?:\b[a-z]:[\\/](?!/)|/users/|/home/|gh[pousr]_[a-z0-9]{20}|"
                                  rb"-----BEGIN [A-Z ]*PRIVATE KEY-----)", content), f"Local path or secret in {name}")


def refresh_files(spec, proposed):
    # Reject unexpected files and bad generated content BEFORE changing the manifest.
    # Repeating an identical refresh must never need a commit or a forced checkout.
    check_scope(spec, proposed)
    writes = {}
    for name, data in proposed.items():
        path = ROOT / name
        require(path.resolve() == path, f"Linked destination: {name}")
        if not path.exists() or path.read_bytes() != data:
            writes[name] = data
    protected = sorted(writes.keys() - {"scope.json"})
    if protected:
        dirty = read(ROOT, "status", "--porcelain", "--", *protected)
        require(not dirty, f"Review local edits before replacing these files:\n{dirty}")
    for name, data in writes.items():
        put(ROOT, name, data)
    return len(writes)


def document_links(files, base, tracked, *, publish):
    """The standalone mirror omits unchanged files. Export restores the exact local links."""
    prefix = f"https://github.com/super-wzk/mhgu-mods/blob/{base}/"
    marker = "<!--no55-base-->"
    links = re.compile(r"\]\(([^()\s#]+)(#[^()\s]*)?\)(" + marker + r")?")

    def link(match):
        target, anchor, marked = match.groups()
        if publish:
            if marked or not target.startswith(("./", "../")):
                return match[0]
            remote = posixpath.normpath(posixpath.join(parent, target))
            if remote in files or remote not in tracked:
                return match[0]
            require(posixpath.relpath(remote, parent) == target, f"Noncanonical link in {name}")
            return f"]({prefix}{remote}{anchor or ''}){marker}"
        if not marked:
            return match[0]
        path = target.removeprefix(prefix)
        require(path != target and path in tracked, f"Check upstream document link in {name}")
        return f"]({posixpath.relpath(path, parent)}{anchor or ''})"

    result = files.copy()
    for name, data in files.items():
        if name.endswith(".md"):
            parent = posixpath.dirname(name) or "."
            result[name] = links.sub(link, data.decode()).encode()
    return result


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
    paths = set(spec["added"]) | set(scaffold(spec))
    require(paths.isdisjoint(tracked) and set(spec["modified"]) <= tracked, "Upstream path ownership changed")
    source = upstream if refresh else ROOT
    added = {k: load(source, k) for k in spec["added"]}
    if not refresh:
        added = document_links(added, base, tracked, publish=False)
    check_selector(added)
    quest = {k: load(ROOT, QUEST + k) for k in spec["quest"]}
    templates = {k: git(work, "show", f"{base}:{spec['template']}/{k}") for k in spec["reuse"]}
    quest.update({k: git(work, "show", f"{base}:{spec['template']}/{k}") for k in spec["quest_templates"]})
    diff = ["diff", "--cached", "--no-ext-diff", "--no-color", "--no-renames", "--full-index", base]
    if refresh:
        git(upstream, "merge-base", "--is-ancestor", base, "HEAD")
        check_checkout(upstream)
        selected = paths | set(spec["modified"])
        changed = set(read(upstream, "diff", "--no-ext-diff", "--no-renames",
                           "--name-only", base, "HEAD").splitlines())
        differing = changed ^ selected
        require(not differing, f"Reconcile these paths with scope.json: {sorted(differing)}")
        for path, name in scaffold(spec).items():
            require(load(upstream, path) == templates[name], f"Upstream scaffold changed: {path}")
        stage(work, {k: load(upstream, k) for k in spec["modified"]})
        shared = git(work, *diff)
    else:
        shared = load(ROOT, "shared.patch")
        git(work, "apply", "--whitespace=error", "--cached", "-", data=shared)
    actual = read(work, "diff", "--cached", "--name-only", "--diff-filter=M", base).splitlines()
    require(sorted(actual) == sorted(spec["modified"]) and git(work, *diff) == shared,
            "Unexpected shared change or noncanonical diff")
    stage(work, {**added, **{path: templates[name] for path, name in scaffold(spec).items()}})
    git(work, "diff", "--cached", "--check", base)
    patch = git(work, *diff)
    tree = read(work, "write-tree")
    if refresh:
        require(tree == read(upstream, "rev-parse", "HEAD^{tree}"), "Local checkout differs from reconstructed tree")
    # A clean index must reconstruct exactly the same complete tree.
    git(work, "read-tree", base)
    git(work, "apply", "--check", "--cached", "--whitespace=error", "-", data=patch)
    git(work, "apply", "--cached", "--whitespace=error", "-", data=patch)
    require(read(work, "write-tree") == tree and git(work, *diff) == patch, "Replay differs")
    # In a disposable index, remove the declared player-only files and reverse
    # the reviewed hunks. Verify the two-stage result in both directions.
    overlay = load(ROOT, "maintenance/player.patch")
    git(work, "apply", "--cached", "--reverse", "--whitespace=error", "-", data=overlay)
    git(work, "restore", "--staged", "--source", base, "--", *spec["player_added"])
    git(work, "diff", "--cached", "--check", base)
    review_tree = read(work, "write-tree")
    review = git(work, *diff)
    delta = git(work, "diff", "--no-ext-diff", "--no-color", "--no-renames", "--full-index", review_tree, tree)
    additions = set(spec["player_added"])
    changes = set(spec["player_modified"])
    names = read(work, "diff", "--name-only", "--no-renames", review_tree, tree).splitlines()
    require(set(names) == additions | changes, "Unexpected changes in private adapter")
    git(work, "read-tree", base)
    for payload, target in ((review, review_tree), (delta, tree)):
        git(work, "apply", "--cached", "--whitespace=error", "-", data=payload)
        require(read(work, "write-tree") == target, "Staged reconstruction differs")
    meta = dict(base=base, tree=tree, patch_sha256=digest(patch),
                review_tree=review_tree, review_sha256=digest(review), player_sha256=digest(delta),
                added=len(paths), modified=len(actual), quest={k: digest(quest[k]) for k in sorted(quest)})
    if refresh:
        public = document_links(added, base, tracked, publish=True)
        require(document_links(public, base, tracked, publish=False) == added, "Link round trip failed")
        added = public
    return meta, patch, quest, shared, added, review, delta


def trial(work, spec, candidate, meta, patch, review, delta):
    """Check a descendant using only the disposable repository created by replay()."""
    base = spec["base"]
    require(re.fullmatch("[0-9a-f]{40}", candidate), "Provide a full upstream commit ID")
    require(read(work, "cat-file", "-t", candidate) == "commit", "Expected a commit")
    require(read(work, "merge-base", base, candidate) == base, "Upstream history diverged")
    changed = set(read(work, "diff", "--no-renames", "--name-only", base, candidate).splitlines())
    templates = {f"{spec['template']}/{name}" for name in spec["reuse"] + spec["quest_templates"]}
    owned = set(spec["added"]) | set(scaffold(spec))
    conflicts = changed & (templates | owned)
    require(not conflicts, f"Review changed templates or occupied paths: {sorted(conflicts)}")

    def compare(before, after):
        # Retain file names, modes, whitespace and exact edits, ignoring blob IDs
        # and hunk positions. Even a clean three-way merge can absorb a change.
        diff = git(work, "diff", "--no-ext-diff", "--no-textconv", "--no-renames",
                   "--no-color", "--unified=0", before, after)
        return [line for line in diff.split(b"\n") if not line.startswith((b"index ", b"@@ "))]

    def apply(payload):
        git(work, "apply", "--quiet", "--cached", "--3way", "--whitespace=error", "-", data=payload)
        git(work, "diff", "--cached", "--check", candidate)
        return read(work, "write-tree")

    git(work, "read-tree", candidate)
    reviewed = apply(review)
    player = apply(delta)
    git(work, "read-tree", candidate)
    require(apply(patch) == player, "Full and staged builds disagree")
    require(compare(base, meta["review_tree"]) == compare(candidate, reviewed)
            and compare(meta["review_tree"], meta["tree"]) == compare(reviewed, player)
            and compare(base, meta["tree"]) == compare(candidate, player),
            "Patch contents changed during upstream replay")
    return dict(base=base, candidate=candidate, upstream_files=len(changed),
                shared=sorted(changed & set(spec["modified"])),
                review_tree=reviewed, player_tree=player)


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("upstream", type=lambda p: Path(p).resolve(), help="local mhgu-mods Git checkout")
    flags = cli.add_mutually_exclusive_group()
    flags.add_argument("--export", type=Path, help="write a new output directory")
    flags.add_argument("--refresh", metavar="VERSION", help="update source from a reviewed local checkout")
    flags.add_argument("--trial", metavar="SHA", help="test both trees on a newer local upstream commit")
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
    else:
        check_scope(spec)
    with tempfile.TemporaryDirectory(dir=ROOT, prefix=".replay-") as tmp:
        work = Path(tmp).resolve()
        meta, patch, quest, shared, added, review, delta = replay(work, args.upstream, spec, args.refresh)
        if args.trial is not None:
            lock = json.loads(load(ROOT, "release.json"))
            lock.pop("version")
            require(meta == lock, "Verify the pinned release before trying a different commit")
            print(json.dumps(trial(work, spec, args.trial, meta, patch, review, delta), indent=2))
            return
    if args.refresh:
        changed = refresh_files(spec, {
            **added, "shared.patch": shared, "scope.json": encode(spec),
            "release.json": encode(dict(version=args.refresh, **meta)),
        })
        print(f"Updated {changed} local files. Review git diff before committing.")
    lock = json.loads(load(ROOT, "release.json"))
    version = lock.pop("version")
    require(meta == lock, "Mismatch with release.json, review the source and upstream revision")
    if args.export:
        output = args.export.resolve()
        require(not output.is_relative_to(ROOT) and not output.is_relative_to(args.upstream),
                "Choose a separate destination outside both repositories")
        output.mkdir(parents=True, exist_ok=False)
        put(output, "No55.patch", patch)
        put(output, "No55-review.patch", review)
        put(output, "player-only.patch", delta)
        if weights:
            print("Verified supplied mhfemd. The asset builder generates the Rust bindings locally.")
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
