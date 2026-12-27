"""Build No.55 equipment in a staging overlay from the supplied game files."""
from pathlib import Path
import argparse
import os
import shutil
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[2] / "tools"))
from catalogue import SKINS, tables, validate_materials, verify
from geometry import build


def assemble(nx, dat, xr, native):
    if not xr.is_file():
        raise FileNotFoundError("NO55_XR_ARCHIVE must point to the matching accel_axe.arc")
    validate_materials(native)
    tool = ["cargo", "run", "--release", "--quiet", "--locked",
            "--manifest-path", HERE / "Cargo.toml", "--"]
    sources = sorted({s for s in SKINS.values() if s.startswith(("wi","wk"))})
    with tempfile.TemporaryDirectory(prefix="no55-gear-") as path:
        work = Path(path)
        subprocess.run([*tool, "extract", dat, work, *sources], cwd=HERE.parents[2], check=True)
        build(nx, work, xr)
        subprocess.run([*tool, "pack", nx, work, native / "arc/frontier/no55"],
                       cwd=HERE.parents[2], check=True)
        subprocess.run([*tool, "aura", dat, nx, native / "arc/frontier/no55/hands.arc"],
                       cwd=HERE.parents[2], check=True)
    # The shared trade service reads all four costs directly from these files.
    for _, src, relative in tables():
        target = native / relative
        target.parent.mkdir(exist_ok=True, parents=True)
        shutil.copyfile(src, target)
    verify(native)


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    for key in ("nx", "dat", "native"):
        cli.add_argument(key, type=Path)
    cli.add_argument("--xr", type=Path, default=os.environ.get("NO55_XR_ARCHIVE"))
    args = cli.parse_args()
    if not args.xr:
        cli.error("provide --xr or NO55_XR_ARCHIVE for the Accel Axe")
    assemble(*(p.resolve() for p in (args.nx, args.dat, args.xr, args.native)))
