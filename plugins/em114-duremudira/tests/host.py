"""Run host-only Rust tests after building the monster, without a Forge test runtime."""
import argparse
import ast
import os
from pathlib import Path
import re
import subprocess
import tempfile


ROOT = Path(__file__).resolve().parents[1]


def selector():
    text = (ROOT / "target/assets/bindings.rs").read_text(encoding="utf-8")
    match = re.search(r"pub const SELECTOR: [^=]+ = (.*?);", text, re.S)
    if not match:
        raise ValueError("generate the EMD tables before running host tests")
    rows = ast.literal_eval(match[1])
    if not (len(rows) == 2 and all(len(matrix) == 9 and all(
            len(row) == 32 and all(type(v) is int and 0 <= v < 21 for v in row)
            for row in matrix) for matrix in rows)):
        raise ValueError("invalid selector")
    return rows


def run(compiler, flags):
    with tempfile.TemporaryDirectory() as stage:
        tmp = Path(stage)
        source = tmp / "test_host.rs"
        names = ["ai", "pose", "senses", "settings", "wire", "gear/erosion", "units/tracked", "encounter/stairs"]
        modules = [f'#[path = "{(ROOT / "src" / name).as_posix()}.rs"] mod {Path(name).name};'
                   for name in names]
        source.write_text(
            "#![allow(dead_code, unused_imports)]\n"
            f"mod port {{ pub const SELECTOR: [[[u8; 32]; 9]; 2] = {selector()}; }}\n"
            + "\n".join(modules), encoding="utf-8")
        exe = tmp / ("tenrou.exe" if os.name == "nt" else "tenrou")
        subprocess.run([compiler, *flags, "--test", "--edition=2024", source, "-o", exe],
                       check=True, cwd=tmp)
        subprocess.run([exe, "--test-threads=1"], check=True, cwd=tmp)
        # A separate test crate exercises the real motion dispatcher. Keep
        # its scene and effect fixtures in sync with gameplay changes.
        dispatch = ROOT / "tests/offline/dispatch.rs"
        subprocess.run([compiler, *flags, "--test", "--edition=2024", dispatch, "-o", exe],
                       check=True, cwd=tmp)
        subprocess.run([exe, "--test-threads=1"], check=True, cwd=tmp)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--rustc", default="rustc")
    parser.add_argument("flags", nargs=argparse.REMAINDER)
    args = parser.parse_args()
    run(args.rustc, [flag for flag in args.flags if flag != "--"])
