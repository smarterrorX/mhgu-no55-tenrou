"""Compare the offline motion callbacks with the local HD em167_events.csv export."""

import argparse
from collections import defaultdict
import csv
from pathlib import Path
import re
import subprocess


def rows(executable):
    # Combat opens primary / secondary body rows first, then dispatches shells.
    source = Path(__file__).resolve().parents[1] / "src/actor/combat.rs"
    combat = source.read_text(encoding="utf-8")
    assert "if clip == 146 { 145 }" in combat
    swings = r"\((\d+), (\d+), (?:Primary|Secondary), ATTACK_SDT_(\d+)\.0\)"
    for clip, stamp, row in re.findall(swings, combat):
        yield (int(clip), int(stamp)), int(row)
        if clip == "145":
            yield (146, int(stamp)), int(row)

    # Some SDT entries have no contact. Match them by their original visual
    # side effect, without adding extra rows for new GU effects or status checks.
    output = subprocess.check_output([str(executable.resolve())], text=True)
    for entry in output.splitlines():
        clip, stamp, tag, value = entry.split()
        c = int(clip)
        if tag.startswith("ATTACK_SDT_"):
            row = int(tag.removeprefix("ATTACK_SDT_"))
        else:
            row = {
                "FX_1402_16": 18, "FX_1402_17": 19, "FX_1400_25": 39,
                "FX_1402_9": 27, "FX_1400_7": 6, "FX_1400_27": 38,
                "FX_1401_2": {143: 3, 145: 11, 146: 9}.get(c),
                "FX_1402_12": {143: 5, 145: 12, 146: 10}.get(c),
                "wave": 22 if c == 90 else 23, "warning": 20, "bolt": 14, "beam": int(value),
            }.get(tag)
        if row is not None:
            yield (c, int(stamp)), row


def verify(export, executable):
    expected, actual = defaultdict(list), defaultdict(list)
    with export.open(encoding="utf-8-sig", newline="") as f:
        for event in csv.DictReader(f):
            expected[int(event["clip"]), int(event["frame"])].append(int(event["sdt"]))
    assert expected
    for key, row in rows(executable):
        actual[key].append(row)
    for key in sorted(expected.keys() | actual.keys()):
        assert actual[key] == expected[key], (key, actual[key], expected[key])
    clips = len({clip for clip, _ in expected})
    print(f"HD dispatch: {clips} motions, {len(expected)} markers, {sum(map(len, expected.values()))} SDT calls match in order.")


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Assertions must be enabled")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("export", type=Path, help="local em167_events.csv")
    parser.add_argument("executable", type=Path, help="compiled tests/offline/dispatch.rs")
    args = parser.parse_args()
    verify(args.export, args.executable)
