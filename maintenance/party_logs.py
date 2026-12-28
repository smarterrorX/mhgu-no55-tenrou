"""Compare one shared No.55 hunt across four existing logs. No game access or uploads."""
import argparse
from collections import Counter
import gzip
import json
from pathlib import Path
import re
import sys
import zlib

START = re.compile(r"\[em114-ai\] mode=(\w+) build=([\w.-]+)")
RUN = re.compile(r"\[hpscale\] quest (\d+), (\d+) hunter")
SNAP = re.compile(r"\[em114-hp\] ctrl=Some\((\d)\) owned=(true|false) hp=(\d+) "
                  r"mask=(\d+) stagger=\[([\d, ]+)\] parts=\[([\d, ]+)\]")
LOCAL = re.compile(r"\[em114-hit\] hunter=(\d) local=true part=(\d+) amount=(\d+)")
HOST_END = re.compile(r"\[ldn\] connection to the host ended \(reason ([0-6])\)")
REPORT = re.compile(r"\[hitsync\] (shot|report) (\d+) sent: monster 0, damage (\d+)")
APPLY = re.compile(r"\[hitsync\] report (\d+) from slot (\d+) applied: monster 0, damage (\d+)")


def require(ok, why):
    if not ok:
        raise ValueError(why)


def seven(values):
    result = tuple(map(int, values.split(",")))
    require(len(result) == 7, "incomplete part data")
    return result


RESUME = re.compile(r"\[em114-resume\] slot=(\d) hp=(\d+) queued=\[([\d, ]+)\]")
RECONCILE = re.compile(r"\[em114-reconcile\] event=([a-z-]+) slot=(\d+) owner=(\d+) "
                       r"live=(\d+) hp=(\d+) age=([\d.]+) gap=([\d.]+) seen=(\d+) time=([\d.]+)"
                       r"(?: held=\[([\d, ]+)\])?")
REJECT = re.compile(r"\[em114-reject\] slot=(\d+) hp=(\d+) sealed=(true|false) reason=([a-z-]+)")
STAIRS = re.compile(r"\[em114-stairs\] quest=(\d+) local=(\d+) expected=(\d+) live=(\d+) "
                    r"present=(\d+) inside=(\d+) remaining=(-?\d+) timer=(-?\d+) quick=(true|false)")
FX_END = re.compile(r"\[em114-fx-end\] missed=(\d+) plume_stopped=(\d+)")
UNRECOGNIZED = re.compile(r"\[hitsync\] slot ([0-3]): its weapon \(kind (\d+), id (\d+)\) "
                          r"isn't in this game: its hit reports aren't used")


def diagnostics(fight):
    """Only return numeric snapshots and reason codes. Do not echo raw player logs."""
    stairs = [dict(quest=int(quest), local=int(local), expected=int(expected), live=int(live), present=int(present),
                   inside=int(inside), remaining=int(left), timer=int(timer), quick=quick == "true")
              for quest, local, expected, live, present, inside, left, timer, quick in STAIRS.findall(fight)]
    return dict(
        # This identifies the observer's decision, not the remote player's
        # actual weapon or a damage amount. Do not infer a correction from it.
        unknown_gear=[dict(slot=int(slot), kind=int(kind), equipment=int(item))
                      for slot, kind, item in UNRECOGNIZED.findall(fight)],
        reconciliation=[dict(event=event, slot=int(slot), owner=int(owner), live=int(live),
                             hp=int(hp), age=float(age), gap=float(gap), seen=int(seen), elapsed=float(t),
                             held=seven(held) if held else None)
                        for event, slot, owner, live, hp, age, gap, seen, t, held in RECONCILE.findall(fight)],
        rejections=[dict(slot=int(slot), hp=int(hp), sealed=sealed == "true", reason=why)
                    for slot, hp, sealed, why in REJECT.findall(fight)],
        stairs=stairs,
        effects=[dict(missed=int(missed), plume_stopped=int(stopped))
                 for missed, stopped in FX_END.findall(fight)],
    )


def recovery(fight, seat):
    """The queued amount and the next owned snapshot are two different observations."""
    rows = []
    for m in RESUME.finditer(fight):
        require(int(m[1]) == seat, "wrong recovery owner")
        values = seven(m[3])
        before = int(m[2])
        later = SNAP.search(fight, m.end())
        hp = int(later[3]) if later and int(later[1]) == seat and later[2] == "true" else None
        rows.append(dict(before=before, queued=values, next_owned_hp=hp,
                         exact_delta=hp is not None and before - hp == sum(values)))
    return rows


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
    # Some QA clients append on restart. A new process entering the pub is
    # not proof that the old process settled its quest or released any FX.
    fight = re.split(r"(?m)^(?:\[[\d:.]+\]\s*)?MHGU Recomp \d+\.\d+", fight, maxsplit=1)[0]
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


MEMBERS = re.compile(r"\[em114-members\] mask=(\d+)")


def room_evidence(seats, mask):
    """Report only observed disconnects. Do not infer which peer caused them."""
    loss = {s["slot"]: s["host_end"] for s in seats if s["host_end"]}
    isolated = [s["slot"] for s in seats if s["members"][-1] == 1 << s["slot"]]
    # Frozen logs of the other clients can make a disconnected station look
    # like the last survivor. Its local HP is not authoritative for that room.
    if mask is not None and any(mask & (1 << i) for i in loss):
        mask = None
    return mask, dict(host_end_by_slot=loss, isolated_slots=isolated,
                      split=len(isolated) >= 2 and mask is None)


def battle_roster(seats):
    """Accept a chain of shrinking rosters only if the surviving clients agree.

    An exiting client can stop logging before later departures. Taking the
    intersection alone would also hide a partition into independent rooms.
    """
    traces = [c["members"] for c in seats]
    ends = [t[-1] for t in traces]
    final = min(ends, key=int.bit_count)
    for i, history in enumerate(traces):
        for mask in history:
            require(0 < mask <= 15, "invalid roster")
            if not mask & (1 << i) or mask & final != final:
                return None
        if any(a & b != b for a, b in zip(history, history[1:])):
            return None
        if final & (1 << i) and ends[i] != final:
            return None
    return final


OWNER = re.compile(r"\[em114-owner\] ctrl=Some\((\d)\) owned=(true|false)")


def transient_receipts(fights, snapshots, inbox, pending):
    """Exclude acknowledged hits rolled back on a departed controller.

    Use a single identical checkpoint in both logs. Only accept a fully
    observed tail without a durability reset. This is diagnostic evidence,
    never permission to credit another hit in the game.
    """
    saved = {}
    for slot, fight in enumerate(fights):
        for queue in RESUME.finditer(fight):
            anchor = int(queue[2])
            local = [m for m in SNAP.finditer(fight, 0, queue.start())]
            require(local and int(local[-1][3]) == anchor, "unobserved pre-transfer state")
            prior = local[-1]
            old = int(prior[1])
            require(old != slot and prior[2] == "false", "unclear prior controller")
            matches = [(state, pos) for state, owner, pos in snapshots if owner == old and state[0] == anchor]
            require(len(matches) == 1, "ambiguous recovery checkpoint")
            state, start = matches[0]
            require(state[1:] == (seven(prior[5]), seven(prior[6])), "handover disagreement")
            tail = sorted((pos, row) for row, peer, pos in snapshots if peer == old and pos > start)
            if not tail:
                continue
            require(not saved, "multiple overlapping recoveries")
            receipts = sorted(x for x in inbox[old] if x[0] > start)
            require(receipts and receipts[-1][0] < tail[-1][0], "truncated prior controller")
            pointer = 0
            value, flinch, parts = state
            parts = list(parts)
            for position, (end, counts, final) in tail:
                while pointer < len(receipts) and receipts[pointer][0] < position:
                    _, _, _, part, damage = receipts[pointer]
                    pointer += 1
                    parts[part] -= damage
                    pending[part] += damage
                    value -= damage
                require((value, flinch, tuple(parts)) == (end, counts, final), "unresolved prior debit")
            inbox[old] = [x for x in inbox[old] if x[0] <= start]
            snapshots[:] = [x for x in snapshots if x[1] != old or x[2] <= start]
            saved[(slot, anchor)] = [list(x[1:]) for x in receipts]
    return saved


def part_ledger(fights):
    """Rebuild per-part debits on the controller's own timeline.

    Use report numbers across machines, local log positions within each file
    and decreasing boss HP across owners. Unsynchronized clocks are fine.
    """
    inbox = [[] for _ in fights]
    applied = {}
    snapshots = []
    base = []
    for seat, fight in enumerate(fights):
        for m in APPLY.finditer(fight):
            seq, origin, damage = map(int, m.groups())
            require((origin, seq) not in applied, "duplicate native application")
            applied[origin, seq] = seat, m.start(), damage
        for i, m in enumerate(SNAP.finditer(fight)):
            state = int(m[3]), seven(m[5]), seven(m[6])
            if not i:
                base.append(state)
            if m[2] == "true":
                snapshots.append((state, seat, m.start()))
    require(len(set(base)) == 1 and not any(base[0][1]), "unknown initial part state")
    hp, counts, maximum = base[0]
    require(hp > 0 and all(maximum), "missing initial durability")
    deferred = Counter()
    for origin, fight in enumerate(fights):
        reports = iter(REPORT.finditer(fight))
        events = iter(OWNER.finditer(fight))
        change = next(events, None)
        owner = None
        contacts = iter(LOCAL.finditer(fight))
        for m in contacts:
            while change and change.start() < m.start():
                owner = int(change[1])
                require((owner == origin) == (change[2] == "true"), "owner mismatch")
                change = next(events, None)
            require(owner is not None, "missing owner record")
            part, amount = int(m[2]), int(m[3])
            slot, pos, seq = origin, m.start(), None
            if origin != owner:
                msg = next(reports, None)
                require(msg is not None, "missing native report")
                # A direct hit and its add-on damage can share a report. Only
                # merge consecutive contacts on one part under the same owner.
                while amount < int(msg[3]):
                    extra = next(contacts, None)
                    require(extra and extra[2] == m[2] and (not change or extra.start() < change.start()),
                            "ambiguous burst across parts or owners")
                    amount += int(extra[3])
                require(amount == int(msg[3]), "cannot associate report with local hit")
                seq = int(msg[2])
                delivery = applied.pop((origin, seq), None)
                if delivery is None:
                    deferred[part] += amount
                    continue
                slot, pos, actual = delivery
                require(actual == amount, "report value changed")
            inbox[slot].append((pos, origin, seq, part, amount))
        require(next(reports, None) is None, "report without corresponding contact")
        for m in RESUME.finditer(fight):
            for part, amount in enumerate(seven(m[3])):
                if amount:
                    deferred[part] -= amount
                    inbox[origin].append((m.start(), None, None, part, amount))
    require(not applied, "application without corresponding report")
    rollback = transient_receipts(fights, snapshots, inbox, deferred)
    require(not any(deferred.values()), "unresolved reports or recovery on a different part")
    # Queue order is local to the receiving file, including identical projectiles.
    for queue in inbox:
        queue.sort(key=lambda row: -row[0])
    counts, parts = list(counts), list(maximum)
    frames = []
    for (after, stagger, saved), slot, pos in sorted(snapshots, key=lambda row: -row[0][0]):
        if after == hp:
            require(tuple(parts) == saved and tuple(counts) == stagger, "part-only transition")
            continue
        require(after < hp, "increasing HP")
        pending, paid, events = inbox[slot], [0] * 7, []
        while pending and pending[-1][0] < pos and (not after or sum(paid) < hp - after):
            _, origin, seq, part, damage = pending.pop()
            paid[part] += damage
            events.append([origin, seq, part, damage])
        require(max(0, hp - sum(paid)) == after, f"unexplained HP at {hp} -> {after}")
        reset = []
        for i, debit in enumerate(paid):
            if debit < parts[i]:
                parts[i] -= debit
            else:
                reset.append([i, debit - parts[i]])
                parts[i] = maximum[i]
                counts[i] += 1
        require(tuple(parts) == saved and tuple(counts) == stagger, f"part mismatch at HP {after}")
        frames.append(dict(controller=slot, hp=after, contacts=events, resets=reset))
        if (slot, hp) in rollback:
            frames[-1]["previous_receipts"] = rollback.pop((slot, hp))
        hp = after
        if after == 0:
            # Additional applications on the dead owner have no observable debit.
            # Keep them out of damage attributed to the killing update.
            require(all(row[0] > pos for row in pending), "unresolved contacts before kill")
            frames[-1]["after_kill"] = [list(row[1:]) for row in reversed(pending)]
            pending.clear()
    require(frames and not any(inbox) and not rollback, "no debit or incomplete final sample")
    return frames


def joint_debits(frames):
    """Find several hunters in one durability update, not a wall-clock frame."""
    rows = []
    for n, frame in enumerate(frames):
        for part in sorted({hit[2] for hit in frame["contacts"]}):
            contacts = [hit for hit in frame["contacts"] if hit[2] == part]
            hunters = sorted({hit[0] for hit in contacts})
            if len(hunters) > 1:
                rows.append(dict(update=n, part=part, hunters=hunters,
                                 debit=sum(hit[3] for hit in contacts),
                                 reset=any(i == part for i, _ in frame["resets"])))
    return rows


def compare(paths, index=-1, *, ledger=False):
    require(len(paths) == 4, "four logs are required in hunter slot order")
    sent, applied = Counter(), Counter()
    seats, end_states = [], []
    entries = [extract(path, index) for path in paths]
    spec = entries[0][0]
    for seat, (meta, fight) in enumerate(entries):
        require(spec == meta, "different builds, modes or quests")
        positions = list(SNAP.finditer(fight))
        require(positions, f"seat {seat}: missing HP samples")
        states = [m.groups() for m in positions]
        local = LOCAL.findall(fight)
        owner_slots = {int(o) for o, mine, *_ in states if mine == "true"}
        require(({int(x) for x, _, _ in local} | owner_slots) <= {seat}, f"wrong file for slot {seat}")
        # Other hunters despawn independently at the end of a clear. A late
        # mask change there is not a change in the battle's authority.
        death = next((m.end() for m in positions if m[3] == "0"), None)
        # After a failed hunt the last HP can be nonzero. Preserve late membership
        # changes separately since neither their cause nor a new HP is known.
        cutoff = death or positions[-1].end()
        members = list(map(int, MEMBERS.findall(fight[:cutoff])))
        despawn = list(map(int, MEMBERS.findall(fight[cutoff:])))
        require(members and members[0] == 15, f"seat {seat}: initial four-player roster missing")
        emissions = REPORT.findall(fight)
        sent.update((seat, int(seq), int(d)) for _, seq, d in emissions)
        incoming = APPLY.findall(fight)
        # Use this receiver's own line order. Other machines' clocks may differ.
        # A report accepted here can still be too late to reduce any HP.
        late = APPLY.findall(fight, death) if death is not None else []
        applied.update((int(p), int(seq), int(d)) for seq, p, d in incoming)
        # Ownership may move from the quest poster to the first entrant before
        # combat. Start with the last sample before the first hit or HP change.
        first_change = next((m.start() for m in positions if m[3] != states[0][2]), cutoff)
        first_hit = min([first_change] + [m.start() for regex in (LOCAL, REPORT, APPLY)
                                        if (m := regex.search(fight))])
        # The outgoing controller may log the new owner without publishing
        # another HP sample until after the first remote hit.
        authority = positions + list(OWNER.finditer(fight, 0, cutoff))
        for m in authority:
            require((int(m[1]) == seat) == (m[2] == "true") and int(m[1]) < 4,
                    f"seat {seat}: invalid controller identity")
        baseline = max((m.start() for m in authority if m.start() < first_hit), default=0)
        active = {int(m[1]) for m in authority if baseline <= m.start() and m.end() <= cutoff}
        owner, _, hp, mask, stagger, parts = states[-1]
        end_states.append((int(owner), int(hp), int(mask), seven(stagger), seven(parts)))
        exit_lines = fight.split("[em114-return]")
        tail = exit_lines[-1] if len(exit_lines) == 2 else ""
        flags = dict(re.findall(r"(\w+)=(\d+)", tail.partition("\n")[0]))
        by_part = [0] * 7
        for _, part, value in local:
            require(int(part) < 7, "unknown No.55 hit slot")
            by_part[int(part)] += int(value)
        resumed = recovery(fight, seat)
        seats.append(dict(slot=seat, initial=int(states[0][2]), final=int(hp), owner=int(owner),
                          final_parts=seven(parts), stagger=seven(stagger), mask=int(mask),
                          hits=len(local), direct=sum(by_part), by_part=by_part, sent=len(emissions),
                          reported=sum(int(d) for _, _, d in emissions), received=len(incoming),
                          after_zero=len(late), after_zero_amount=sum(int(row[2]) for row in late),
                          controllers=sorted(active),
                          recovery=resumed, **diagnostics(fight),
                          shots=sum(kind == "shot" for kind, *_ in emissions),
                          identified=bool(local or owner_slots), release_ms=release_ms(fight),
                          members=members,
                          host_end=list(map(int, HOST_END.findall(fight, 0, cutoff))),
                          post_kill_rosters=despawn if death else [],
                          after_last_sample=[] if death else despawn,
                          resources_clear=len(exit_lines) == 2 and flags.get("tracked") == flags.get("pulses") == "0",
                          pub=bool(re.search(r"\[discord\] town 7\b", tail))))
    mask, room = room_evidence(seats, battle_roster(seats))
    survivors = [s for i, s in enumerate(end_states) if mask is None or mask & (1 << i)]
    hp = survivors[0][1]
    hp_from_contacts = max(0, seats[0]["initial"] - sum(s["direct"] for s in seats))
    reasons = []
    modern = re.match(r"^(\d+)\.(\d+)(?:\.|$)", spec[1])
    detailed = bool(modern and tuple(map(int, modern.groups())) >= (11, 9))
    if any(any(row["held"] or ()) for s in seats for row in s["reconciliation"]):
        reasons.append("ambiguous part balance withheld; inspect subsequent native receipts")
    if any(s["unknown_gear"] for s in seats):
        reasons.append("unrecognized weapon: compare controller copies and reported damage separately")
    if any(s["rejections"] for s in seats):
        reasons.append("handover entry rejected before native damage queue")
    if any(end["missed"] for s in seats for end in s["effects"]):
        reasons.append("incomplete effect requests")
    if detailed or any(s["stairs"] for s in seats):
        for s in seats:
            if detailed and s["final"] == 0 and len(s["effects"]) != 1:
                reasons.append(f"seat {s['slot']}: missing or repeated effect retirement")
            if s["final"] == 0 and len(s["stairs"]) != 1:
                reasons.append(f"seat {s['slot']}: expected one result decision")
            for step in s["stairs"]:
                if step["quest"] != spec[2] or step["local"] != s["slot"] or step["expected"] != spec[3]:
                    reasons.append(f"seat {s['slot']}: result belongs to another quest or seat")
                if step["quick"] and not (
                    step["live"] == step["present"] == step["inside"]
                    and step["live"] == mask
                    and step["inside"] & (1 << s["slot"])
                    and step["inside"].bit_count() >= 2
                    and step["remaining"] > 0
                ):
                    reasons.append(f"seat {s['slot']}: inconsistent stair decision")
    if room["host_end_by_slot"]:
        reasons.append("LDN host connection ended during combat")
    if room["split"]:
        reasons.append("multiple isolated rosters; no shared outcome")
    if mask == 15:
        # The sender may coalesce hits. Reconcile amounts, not the number of rows.
        # Matching omissions on both ends escape a simple sent == applied test.
        controllers = {owner for s in seats for owner in s["controllers"]}
        if len(controllers) != 1:
            reasons.append("controller changed; verify attribution around transfer")
        else:
            controller = next(iter(controllers))
            if seats[controller]["sent"] or any(s["received"] for s in seats if s["slot"] != controller):
                reasons.append("reports do not follow the observed authority")
            for s in seats:
                if s["slot"] != controller and s["reported"] != s["direct"]:
                    reasons.append(f"slot {s['slot']}: local damage differs from sent amount")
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
            (mask is None or hp_from_contacts == hp, "HP not explained by logged local contacts"),
            (bool(sent) and sent == applied, "inspect reports and any handover recovery"),
            (len({(src, seq) for src, seq, _ in sent}) == sent.total(), "repeated report key"),
            (mask is not None, "no consensus roster; inspect reconnection or split room"),
            (mask in (None, 15), "departure needs separate recovery review"),
            (not any(s["after_last_sample"] for s in seats), "membership changed after last live sample"),
            (not any(s["recovery"] for s in seats), "inspect recovery against the next native snapshots"),
            (hp == 0, "no recorded kill"),
            (all(s["resources_clear"] and s["pub"] for s in seats), "release or Flying Pub return unconfirmed")):
        if not good:
            reasons.append(label)
    result = dict(mode=spec[0], build=spec[1], quest=spec[2], ending_roster=mask, room=room, clients=seats,
                sent=sent.total(), applied=applied.total(), direct_hp=hp_from_contacts,
                after_zero=sum(s["after_zero"] for s in seats),
                after_zero_amount=sum(s["after_zero_amount"] for s in seats),
                release_spread_ms=spread,
                queued=sum(sum(r["queued"]) for s in seats for r in s["recovery"]),
                unmatched_damage=sum(v for _, _, v in (sent-applied).elements()),
                unmatched_sent=sorted((sent-applied).elements()), unmatched_applied=sorted((applied-sent).elements()),
                review=reasons)
    if mask is not None and mask != 15:
        # Never silently turn a three-client return into a four-client pass.
        # A shutdown can predate other departures. Use the agreed final roster
        # and keep every existing full-session warning above.
        live = [s for s in seats if mask & (1 << s["slot"])]
        times = [s["release_ms"] for s in live]
        result["survivors"] = dict(
            slots=[s["slot"] for s in live],
            consistent=len(set(survivors)) == 1,
            zero=[s["slot"] for s in live if s["final"] == 0],
            released=[s["slot"] for s in live if s["resources_clear"]],
            returned=[s["slot"] for s in live if s["pub"]],
            release_spread_ms=max(times) - min(times)
            if len(times) > 1 and None not in times else None,
        )
    if mask is None:
        # There is no single authoritative end state for a partitioned session.
        result["direct_hp"] = None
        if ledger:
            reasons.append("ledger unavailable without an agreed roster")
    elif ledger:
        try:
            result["ledger"] = part_ledger([fight for _, fight in entries])
            result["joint_debits"] = joint_debits(result["ledger"])
            if result["ledger"][-1]["hp"] != hp:
                reasons.append("last controller debit differs from final HP")
        except ValueError as exc:
            reasons.append("ledger requires review: " + str(exc))
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("logs", nargs=4, type=Path, help="text or gzip logs for slots 0 through 3")
    parser.add_argument("--hunt", type=int, default=-1, help="1-based No.55 hunt, last by default")
    parser.add_argument("--ledger", action="store_true", help="replay part debits from controller logs")
    args = parser.parse_args()
    try:
        result = compare(args.logs, args.hunt, ledger=args.ledger)
    except (ValueError, OSError, EOFError, zlib.error) as err:
        parser.error(str(err) if isinstance(err, ValueError) else "unreadable file or invalid gzip data")
    print(json.dumps(result, indent=2))
    sys.exit(1 if result["review"] else 0)
