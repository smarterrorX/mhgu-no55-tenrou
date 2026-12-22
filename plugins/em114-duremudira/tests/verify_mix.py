"""Check No.55 motion sounds against a 48 kHz game or SDL stereo capture.

Inputs: verify_audio.py --out directory, MHGU_AUDIO_WAV or SDL float32 .raw,
--start <approximate MOT 147 start in capture seconds>, optional Forge debug log.
An optional --clock CSV maps local seconds since midnight to recording seconds
(wall,recording). Use independent sample counters, never fitted cue peaks.
Requires numpy/scipy. Scores establish presence in the mix, not subjective clarity.
The optional --fly-in check needs a post-fix log and an uninterrupted approach.
Include [em114-ray] as a separate listener-positioned source, outside the PAC.
"""

import argparse
import csv
import re
from functools import lru_cache
from pathlib import Path

import numpy as np
from scipy.io import wavfile
from scipy.signal import correlate


RATE = 48000
BLOCK = RATE // 10
ANCHOR = (147, 48, "plus", 12, 39)


def capture(path):
    if path.suffix.lower() == ".raw":
        samples = np.fromfile(path, dtype="<f4").reshape(-1, 2)
    else:
        rate, samples = wavfile.read(path)
        assert rate == RATE and samples.shape[1] == 2, (rate, samples.shape)
    assert np.isfinite(samples).all() and np.any(samples)
    # Suppress low-frequency rumble and DC before matching either signal.
    return np.diff(samples.mean(axis=1, dtype=np.float64))


def template(path, cents):
    rate, pcm = wavfile.read(path)
    assert pcm.ndim == 1 and pcm.dtype == np.int16
    step = rate / RATE * 2 ** (cents / 1200)
    samples = np.interp(np.arange(0, len(pcm), step), np.arange(len(pcm)), pcm)
    return np.diff(samples)


def match(signal, ref, center, tolerance):
    # Same onset lag must explain several non-overlapping 100 ms sections.
    # A loud competing sound or voice steal can mask part of the wave.
    start = round((center - tolerance) * RATE)
    width = round(2 * tolerance * RATE)
    size = min(12, len(ref) // BLOCK) * BLOCK
    if start < 0 or start + size + width > len(signal) or size < 4 * BLOCK:
        raise ValueError(f"need more capture around {center:.3f}s")
    mix = signal[start:start + size + width]
    power = np.r_[0., np.cumsum(mix * mix)]
    norm = np.sqrt(np.maximum(1.e-12, power[BLOCK:] - power[:-BLOCK]))
    correlations = []
    for i in range(0, size, BLOCK):
        block = ref[i:i + BLOCK]
        dot = correlate(mix[i:i + BLOCK + width], block, mode="valid", method="fft")
        correlations.append(dot / norm[i:i + width + 1] / max(1., np.linalg.norm(block)))
    values = np.stack(correlations)
    score = np.partition(values, -4, axis=0)[-4:].mean(axis=0)
    peak = int(score.argmax())
    return (start + peak) / RATE, score[peak], int(np.count_nonzero(values[:, peak] > .08))


def requests(log, events, clock=None):
    if clock and not log:
        raise ValueError("--clock requires a timestamped Forge log")
    if not log:
        # 10.5.8 has no debug markers. Use the source MOT clock for this clip.
        return [(k, (k[1] - 48) / 60) for k in events if k[0] == 147]
    pattern = re.compile(
        r"\[(\d+):(\d+):(\d+\.\d+)] .*?\[em114-sound] "
        r"mot=(\d+) stamp=(\d+) plus=(true|false) cue=(\d+) joint=(\d+)"
    )
    ray = re.compile(r"\[(\d+):(\d+):(\d+\.\d+)] .*?\[em114-ray] mot=(\d+) sample=([\d.]+) cue=36 ")
    markers = []
    for line in log.read_text(encoding="utf-8", errors="replace").splitlines():
        if found := pattern.search(line):
            hour, minute, sec, mot, stamp, plus, cue, joint = found.groups()
            key = (int(mot), int(stamp), "plus" if plus == "true" else "base", int(cue), int(joint))
        elif found := ray.search(line):
            hour, minute, sec, mot, stamp = found.groups()
            key = (int(mot), float(stamp), "ray", 36, "listener")
        else:
            continue
        markers.append((key, int(hour) * 3600 + int(minute) * 60 + float(sec)))
    intro = [k for k in events if k[0] in (11, 120, 147)]
    assert markers, "no [em114-sound] requests in this log. Enable Forge debug or omit --log"
    assert [k for k, _ in markers[:len(intro)]] == intro, "opening request order or count"
    origin = next(t for key, t in markers if key == ANCHOR)
    def offset(t):
        return (t - origin + 43200) % 86400 - 43200

    times = np.array([offset(t) for _, t in markers])
    if clock:
        # SDL disk output and the game log can drift by more than a cue
        # window across a long hunt. Never widen the search to absorb it.
        with clock.open(encoding="utf-8-sig") as f:
            stamps = [(offset(float(row["wall"])), float(row["recording"]))
                      for row in csv.DictReader(f)]
        if len(stamps) < 2:
            raise ValueError("need at least two clock readings")
        wall, recording = np.array(stamps).T
        if not (np.isfinite(stamps).all() and np.all(np.diff(wall) > 0)
                and np.all(np.diff(recording) >= 0) and wall[0] <= 0 <= wall[-1]):
            raise ValueError("clock must be monotonic and span the opening cue")
        # Preserve the original time base outside the observed range.
        drift = recording - wall
        times += np.interp(times, wall, drift) - np.interp(0., wall, drift)
    return [(key, t) for (key, _), t in zip(markers, times)]


def verify(references, recording, start, log, output, fly_in=False, clock=None):
    if fly_in and not log:
        raise ValueError("--fly-in requires a Forge debug log")
    with (references / "events.csv").open(encoding="utf-8") as stream:
        events = {(int(r["mot"]), int(r["stamp"]), r["bank"], int(r["cue"]), int(r["joint"])):
                  (references / r["wave"], int(r["cents"])) for r in csv.DictReader(stream)}
    assert len(events) == 699, "incomplete or duplicate reference rows"
    # HD 11324590 plays the very same base cue as the PAC, from a new position.
    ray, = {v for k, v in events.items() if k[2:4] == ("base", 36)}
    mix = capture(recording)
    load = lru_cache(maxsize=50)(template)
    anchor, score, votes = match(mix, load(*events[ANCHOR]), start + .8, 1.5)
    assert score > .22 and votes >= 3, "could not align the opening PLUS 12 wave"

    @lru_cache(None)
    def control(path, cents):
        # Same reference and metric in the pre-arrival mix, wider lag range.
        return match(mix, load(path, cents), anchor - 6, .5)[1]

    rows = []
    for key, delta in requests(log, events, clock):
        ref = ray if key[2] == "ray" else events[key]
        if anchor + delta + 1.38 >= len(mix) / RATE:
            continue
        at, peak, votes = match(mix, load(*ref), anchor + delta, .17)
        noise = control(*ref)
        strong = votes >= 3 and peak >= max(.14, 2 * noise)
        rows.append((*key, ref[0].name, f"{at:.6f}", f"{peak:.4f}", f"{noise:.4f}", votes, int(strong)))
    if output:
        with output.open("w", newline="", encoding="utf-8") as f:
            writer = csv.writer(f)
            writer.writerow(("mot", "stamp", "bank", "cue", "joint", "wave", "seconds",
                             "top4_ncc", "pre_arrival_ncc", "sections_above_008", "strong"))
            writer.writerows(rows)
    rays = [r for r in rows if r[2] == "ray"]
    if rays:
        print(f"Projected ray cue 36: {sum(r[-1] for r in rays)}/{len(rays)} high-confidence matches")
        rows = [r for r in rows if r[2] != "ray"]
    for clip in dict.fromkeys(r[0] for r in rows):
        marks = [r for r in rows if r[0] == clip]
        print(f"MOT {clip}: {sum(r[-1] for r in marks)}/{len(marks)} high-confidence matches")
    opening = [r for r in rows if r[0] == 147][:24]
    assert len(opening) == 24, "short opening capture"
    required = {(96, "base", 16), (172, "plus", 11), (198, "plus", 11), (414, "plus", 9)}
    assert required <= {r[1:4] for r in opening if r[-1]}, "inspect unmatched cues"
    if fly_in:
        assert [r[1] for r in rows[:3] if r[0] == 11 and r[-1]] == [2, 14, 54], "inspect fly-in"


if __name__ == "__main__":
    if not __debug__:
        raise RuntimeError("run without -O to enable verification")
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("references", type=Path)
    cli.add_argument("recording", type=Path)
    cli.add_argument("--start", type=float, required=True)
    cli.add_argument("--log", type=Path)
    cli.add_argument("--clock", type=Path, help="independent wall,recording seconds from SDL")
    cli.add_argument("--fly-in", action="store_true", help="also require the three aerial cues")
    cli.add_argument("--csv", type=Path, dest="output")
    verify(**vars(cli.parse_args()))
