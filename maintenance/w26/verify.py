"""Check a 21C or W26 checkout, or a complete W26 player package, offline."""
import argparse
import hashlib
import json
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "w25"))
from gate import inventory, read


def require(ok, why):
    if not ok:
        raise ValueError(why)


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def sources(root, stage):
    files = read(HERE / "files.json")
    require(digest(HERE / "six-quests.patch") == files["patch_sha256"], "patch changed")
    require(set(files["before"]) == set(files["after"]) and len(files[stage]) == 13, "scope")
    for key, expected in files[stage].items():
        path = (root / key).resolve()
        require(path.is_relative_to(root.resolve()), "unexpected path")
        actual = hashlib.sha256(path.read_bytes().replace(b"\r\n", b"\n")).hexdigest()
        require(actual == expected, key)
    print("Checked 13 source files and patch:", stage)


def package(edition, path):
    release = read(HERE / "release.json")
    row = release["packages"][edition]
    require(digest(path) == row["sha256"], "wrong edition or modified archive")
    entries = inventory(path)
    require(len(entries) == row["files"] == 169, "inventory")
    require(entries["romfs/nativeNX/plugins/em115_duremudira_district2.nro"] == release["ice"], "ice plugin")
    require(entries["romfs/nativeNX/plugins/quest_index.nro"] == row["index"], "quest index")
    print("Checked SHA-256 and 169 files:", edition)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=("before", "after", "XR", "Standard"))
    parser.add_argument("path", type=Path)
    args = parser.parse_args()
    if args.mode in ("XR", "Standard"):
        package(args.mode, args.path)
    else:
        sources(args.path, args.mode)
