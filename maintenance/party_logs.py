"""Compare one shared No.55 hunt across four existing logs. No game access or uploads."""
import argparse
from collections import Counter
import gzip
import json
from pathlib import Path
import re
import sys

START = re.compile(r"\[em114-ai\] mode=(\w+) build=([\w.-]+)")
RUN = re.compile(r"\[hpscale\] quest (\d+), (\d+) hunter")
SNAP = re.compile(r"\[em114-hp\] ctrl=Some\((\d)\) owned=(true|false) hp=(\d+) "
                  r"mask=(\d+) stagger=\[([\d, ]+)\] parts=\[([\d, ]+)\]")
LOCAL = re.compile(r"\[em114-hit\] hunter=(\d) local=true part=(\d+) amount=(\d+)")
REPORT = re.compile(r"\[hitsync\] (shot|report) (\d+) sent: monster 0, damage (\d+)")
APPLY = re.compile(r"\[hitsync\] report (\d+) from slot (\d+) applied: monster 0, damage (\d+)")


def require(ok, why):
    if not ok:
        raise ValueError(why)


def seven(values):
    result = tuple(map(int, values.split(",")))
    require(len(result) == 7, "incomplete part data")
    return result


def extract(path, index):
    # Only ASCII markers are needed, even for mixed UTF-8 and legacy logs.
    with (gzip.open if path.suffix.lower() == ".gz" else open)(path, "rb") as stream:
        text = stream.read(128 * 1024**2 + 1)
    require(len(text) <= 128 * 1024**2, "please provide a hunt excerpt no larger than 128 MiB")
    text = text.decode("ascii", "replace")
    starts = list(START.finditer(text))
    require(bool(starts) and index and -len(starts) <= index <= len(starts), "hunt number not found")
    pos = index - 1 if index > 0 else len(starts) + index
    # Cut off a following ordinary quest as well as a second No.55 hunt.
    fight = text[starts[pos].start():starts[pos+1].start() if pos + 1 < len(starts) else None]
    quests = list(RUN.finditer(fight))
    require(bool(quests), "missing quest registration")
    if len(quests) > 1:
        fight = fight[:quests[1].start()]
    spec = (*starts[pos].groups(), *map(int, quests[0].groups()))
    require(spec[2] in (11010015, 11010016, 11010017) and spec[3] == 4, "not a four-hunter No.55 quest")
    return spec, fight


def release_ms(fight):
    """Measure a local duration only. Never subtract timestamps from different PCs."""
    start = None
    for line in fight.splitlines():
        if "[em114-hp]" not in line and "[em114-return]" not in line:
            continue
        stamp = re.search(r"\[(\d\d):(\d\d):(\d\d)\.(\d{3})\]", line)
        if not stamp:
            continue
        h, m, s, frac = map(int, stamp.groups())
        if h >= 24 or m >= 60 or s >= 60:
            continue
        now = ((h * 60 + m) * 60 + s) * 1000 + frac
        if "[em114-return]" in line and start is not None:
            return (now - start) % 86_400_000
        if start is None and "[em114-hp]" in line and " hp=0 " in line:
            start = now
    return None


def compare(paths, index=-1):
    require(len(paths) == 4, "four logs are required in hunter slot order")
    sent, applied = Counter(), Counter()
    seats, end_states, roster = [], [], set()
    entries = [extract(path, index) for path in paths]
    spec = entries[0][0]
    for seat, (meta, fight) in enumerate(entries):
        require(spec == meta, "different builds, modes or quests")
        states = SNAP.findall(fight)
        require(states, f"seat {seat}: missing HP samples")
        local = LOCAL.findall(fight)
        owner_slots = {int(o) for o, mine, *_ in states if mine == "true"}
        require(({int(x) for x, _, _ in local} | owner_slots) <= {seat}, f"wrong file for slot {seat}")
        # Other hunters despawn independently at the end of a clear. A late
        # mask change there is not a change in the battle's authority.
        cutoff = next((m.end() for m in SNAP.finditer(fight) if m[3] == "0"), len(fight))
        membership = re.compile(r"\[em114-members\] mask=(\d+)")
        members = membership.findall(fight[:cutoff])
        despawn = list(map(int, membership.findall(fight[cutoff:])))
        require(members and int(members[0]) == 15, f"seat {seat}: initial four-player roster missing")
        if len(set(members)) > 1:
            roster.add(int(members[-1]))
        emissions = REPORT.findall(fight)
        sent.update((seat, int(seq), int(d)) for _, seq, d in emissions)
        applied.update((int(p), int(seq), int(d)) for seq, p, d in APPLY.findall(fight))
        owner, _, hp, mask, stagger, parts = states[-1]
        end_states.append((int(owner), int(hp), int(mask), seven(stagger), seven(parts)))
        exit_lines = fight.split("[em114-return]")
        flags = dict(re.findall(r"(\w+)=(\d+)", exit_lines[-1].splitlines()[0])) if len(exit_lines) > 1 else {}
        seats.append(dict(slot=seat, initial=int(states[0][2]), final=int(hp), owner=int(owner),
                          final_parts=seven(parts), stagger=seven(stagger), mask=int(mask),
                          hits=len(local), direct=sum(int(n) for _, _, n in local), sent=len(emissions),
                          shots=sum(kind == "shot" for kind, *_ in emissions),
                          identified=bool(local or owner_slots), release_ms=release_ms(fight),
                          post_kill_rosters=despawn,
                          resources_clear=len(exit_lines) == 2 and flags.get("tracked") == flags.get("pulses") == "0",
                          pub=len(exit_lines) == 2 and "[discord] town 7" in exit_lines[-1]))
    require(len(roster) <= 1, "inconsistent final roster; check multiple handovers")
    mask = next(iter(roster), 15)
    require(mask in (15, 14, 13, 11, 7), "expected four seats or one departure")
    survivors = [s for i, s in enumerate(end_states) if mask & (1 << i)]
    hp = survivors[0][1]
    hp_from_contacts = max(0, seats[0]["initial"] - sum(s["direct"] for s in seats))
    reasons = []
    durations = [s["release_ms"] for s in seats if s["release_ms"] is not None]
    spread = max(durations) - min(durations) if len(durations) == 4 else None
    # Different frame rates and stalls can skew this. Flag for review only,
    # without interpreting a short interval as proof of stair activation.
    if spread is not None and spread > 3000:
        reasons.append("death-to-release intervals differ by more than 3 s")
    if durations and len(durations) != 4:
        reasons.append("incomplete death-to-release timing")
    for good, label in (
            (all(s["identified"] for s in seats), "slot identity not established"),
            (len({s["initial"] for s in seats}) == 1, "different starting HP"),
            (len(set(survivors)) == 1, "different final owner, HP, break counters or parts"),
            (hp_from_contacts == hp, "HP not explained by logged local contacts"),
            (bool(sent) and sent == applied, "inspect reports and any handover recovery"),
            (all(v == 1 for v in sent.values()), "repeated report key"),
            (mask == 15, "departure needs separate recovery review"),
            (hp == 0, "no recorded kill"),
            (all(s["resources_clear"] and s["pub"] for s in seats), "release or Flying Pub return unconfirmed")):
        if not good:
            reasons.append(label)
    return dict(mode=spec[0], build=spec[1], quest=spec[2], ending_roster=mask, clients=seats,
                sent=sent.total(), applied=applied.total(), direct_hp=hp_from_contacts,
                release_spread_ms=spread,
                unmatched_sent=sorted((sent-applied).elements()), unmatched_applied=sorted((applied-sent).elements()),
                review=reasons)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("logs", nargs=4, type=Path, help="text or gzip logs for slots 0 through 3")
    parser.add_argument("--hunt", type=int, default=-1, help="1-based No.55 hunt, last by default")
    args = parser.parse_args()
    try:
        result = compare(args.logs, args.hunt)
    except (ValueError, OSError, EOFError) as err:
        parser.error(str(err) if isinstance(err, ValueError) else "unreadable file or invalid gzip data")
    print(json.dumps(result, indent=2))
    sys.exit(1 if result["review"] else 0)
