"""Run the source-only volley first. Optional ARM mode uses a local exported player tree."""
import argparse
import hashlib
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

HERE = Path(__file__).resolve().parent
PLUGIN = Path("plugins/em114-duremudira")


def digest(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def run(*command, cwd):
    flags = 0
    if os.name == "nt":
        flags = subprocess.BELOW_NORMAL_PRIORITY_CLASS | subprocess.CREATE_NO_WINDOW
    result = subprocess.run(command, cwd=cwd, creationflags=flags, stdout=subprocess.PIPE,
                            stderr=subprocess.STDOUT, encoding="utf-8", errors="replace",
                            env={**os.environ, "PYTHONUTF8": "1"})
    if result.stdout:
        print(result.stdout.rstrip(), flush=True)
    result.check_returncode()


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--tree", type=Path, help="player worktree with built NRO and local GU ELF")
    cli.add_argument("--sdk", type=Path, help="existing SDK binary to replay")
    cli.add_argument("--romfs", type=Path, help="GU romfs containing nativeNX")
    cli.add_argument("--sdt", type=Path, help="add frame checks with expanded mhfsdt")
    cli.add_argument("--emd", type=Path, help="add AI checks with expanded mhfemd and local Vita fixture")
    cli.add_argument("--workshop", action="store_true",
                     help="add dual-element, queued-contact and animated-weapon tests")
    cli.add_argument("--reactions", action="store_true",
                     help="add GU head KO tiers and native part-break windows")
    opts = cli.parse_args()
    if not __debug__:
        cli.error("run without -O")
    arm = (opts.tree, opts.sdk, opts.romfs)
    if any((*arm, opts.sdt, opts.emd, opts.workshop, opts.reactions)) and not all(arm):
        cli.error("--tree, --sdk and --romfs are required together")
    start = time.monotonic()
    with tempfile.TemporaryDirectory(prefix="tenrou-replay-") as temp:
        exe = Path(temp).resolve() / ("volley.exe" if os.name == "nt" else "volley")
        run("rustc", "--test", "--edition=2024", "-Ccodegen-units=1", HERE / "verify_volley.rs",
            "-o", exe, cwd=temp)
        run(exe, "--test-threads=1", "--nocapture", "--quiet", cwd=temp)
    print(f"Wire and effect tests: {time.monotonic()-start:.1f}s", flush=True)
    if not opts.tree:
        return
    tree, sdk, romfs = (path.resolve(strict=True) for path in arm)
    root = tree / PLUGIN
    tests = root / "tests"
    native = root / "dist/em114-duremudira/romfs/nativeNX"
    nro = native / "plugins/em114_duremudira.nro"
    # Stop before executing tests from a player workspace with local edits.
    for subdir, pattern in (("src", "*.rs"), ("tests", "*.py")):
        def snapshot(folder):
            return {p.relative_to(folder): p.read_bytes().replace(b"\r\n", b"\n")
                    for p in (folder / subdir).rglob(pattern)}
        recorded, local = snapshot(HERE.parent / PLUGIN), snapshot(root)
        if not recorded:
            raise ValueError(f"Empty source directory: {subdir}")
        for name in sorted(recorded.keys() | local.keys()):
            if recorded.get(name) != local.get(name):
                raise ValueError(f"Player checkout differs: {name}")
    versions = {path: digest(path) for path in (sdk, nro)}
    for path, sha in versions.items():
        print(path.name, sha, flush=True)
    steps = [(HERE / "verify_lobby.py", tree, sdk),
             (tests / "verify_encounter.py", "--native", native, "--sdk", sdk, "--plugin", nro),
             (tests / "verify_rates.py", romfs, native, "--sdk", sdk, "--plugin", nro),
             (tests / "verify_status.py", romfs, native, "--sdk", sdk, "--plugin", nro),
             (tests / "verify_erosion.py", native, sdk, nro)]
    if opts.workshop:
        steps.extend((tests / f"verify_{name}.py", native, sdk, nro)
                     for name in ("queue", "venom", "fins"))
    if opts.reactions:
        steps.append((HERE / "verify_reactions.py", tree, sdk))
    if opts.sdt:
        steps.append((tests / "verify_timing.py", opts.sdt.resolve(strict=True),
                      "--native", native, "--sdk", sdk))
    if opts.emd:
        steps.append((tests / "verify_ai.py", opts.emd.resolve(strict=True)))
    for step in steps:
        print(f"Checking {step[0].name}", flush=True)
        run(sys.executable, "-B", *step, cwd=tree)
    if any(digest(path) != sha for path, sha in versions.items()):
        raise RuntimeError("Binary changed during replay")
    print(f"Completed {len(steps)} checks plus host tests in {time.monotonic()-start:.1f}s")


if __name__ == "__main__":
    main()
