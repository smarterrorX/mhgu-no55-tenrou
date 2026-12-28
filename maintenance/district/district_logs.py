"""Offline District II four-log comparison. No uploads, game access or file writes."""
import argparse
from collections import Counter
import gzip
import hashlib
import json
from pathlib import Path
import re
import stat
import sys
import zlib

MAX_BYTES = 128 * 1024**2
MAX_LINE = 65536
MAX_REPORTS = 65536
QUEST = 11010018
START = re.compile(rb"\[em115-ai\] mode=district2 build=(\d{1,4}\.\d{1,4}\.\d{1,4})\s*$")
QUEST_ROW = re.compile(rb"\[hpscale\] quest (\d+), (\d+) hunter\(s\): monster (\d+),")
ROLE = rb"ctrl=(?:Some\(([0-3])\)|None) owned=(true|false) hp=(\d+) "
OWNER = re.compile(rb"\[em115-owner\] " + ROLE + rb"set=(\d+) rev=(\d+) action=(\d+):(\d+)\s*$")
BODY = re.compile(rb"\[em115-hp\] " + ROLE + rb"mask=(\d+) stagger=\[([\d, ]+)\] parts=\[([\d, ]+)\]\s*$")
SENT = re.compile(rb"\[hitsync\] (?:report|shot) (\d+) sent: monster 0, damage (\d+)(?:,|\s|$)")
APPLIED = re.compile(rb"\[hitsync\] report (\d+) from slot (\d+) applied: monster 0, damage (\d+), HP now (\d+)")
STAIRS = re.compile(rb"\[em114-stairs\] quest=(\d+) local=(\d+) expected=(\d+) live=(\d+) "
                    rb"present=(\d+) inside=(\d+) remaining=-?\d+ timer=-?\d+ quick=(true|false)")
FX = re.compile(rb"\[em115-return\] stopped=\d+ srqr=\d+ tracked=(\d+) beams=(\d+) missed=(\d+) pulses=(\d+)")
HELLO = re.compile(rb"\[hitsync\] slot ([0-3]) reports its hits")
LOCAL = re.compile(rb"\[ldn\] joined (?:127\.\d+\.\d+\.\d+|localhost|\[?::1\]?)(?=[:'\s])", re.I)
BOOT = re.compile(rb"^(?:\[[\d:.]+\]\s*)?MHGU Recomp\b")
RENDERER = re.compile(rb"MHGU Recomp (\d{1,4}\.\d{1,4}\.\d{1,4})(?:$|\s)")
RELAY = re.compile(rb"\[em115-relay\] from=Some\(([0-3])\) to=([0-3]) hp=(\d+)\s*$")
PUB = re.compile(rb"\[discord\] town 7\s*$")
FOCUS = re.compile(rb"\[(?:em115-|em114-(?:ai|owner|hp|reentry|stairs)|hitsync|hpscale|discord|"
                   rb"qa-observe|ldn|quickhunt|exit|panic)|MHGU Recomp|FATAL:|device_lost", re.I)


class Invalid(ValueError):
    """An error whose message contains only fixed, public diagnostics."""


def require(condition, message):
    if not condition:
        raise Invalid(message)


def eight(raw, limit):
    fields = raw.split(b",")
    require(len(fields) == 8 and all(field.strip().isdigit() for field in fields), "expected_eight_part_values")
    values = tuple(int(field) for field in fields)
    require(all(0 <= v <= limit for v in values), "invalid_part_value")
    return values


def lines(path):
    """Read a bounded local text or gzip stream. Never return input paths."""
    source = Path(path)
    require(not str(source).startswith(("//", "\\\\")), "local_files_required")
    before = source.stat()
    require(stat.S_ISREG(before.st_mode) and before.st_size <= MAX_BYTES, "file_type_or_size")
    with source.open("rb") as raw:
        compressed = raw.read(2) == b"\x1f\x8b"
        raw.seek(0)
        require(source.suffix.lower() != ".gz" or compressed, "invalid_gzip")
        with gzip.GzipFile(fileobj=raw) if compressed else raw as stream:
            size = 0
            while line := stream.readline(MAX_LINE + 1):
                size += len(line)
                require(size <= MAX_BYTES and len(line) <= MAX_LINE, "log_or_line_too_large")
                yield line
    after = source.stat()
    require((before.st_dev, before.st_ino, before.st_size, before.st_mtime_ns)
            == (after.st_dev, after.st_ino, after.st_size, after.st_mtime_ns), "log_changed_during_read")


class Attempt:
    def __init__(self, seat, number, build, renderer, room, peers, loopback):
        self.seat, self.number, self.build = seat, number, build
        self.renderer = renderer
        self.room, self.peers, self.loopback = room, set(peers), loopback
        self.quest = self.spawn = self.role = self.first = self.last = None
        self.fx = self.released = self.pub = self.quick = self.cart = False
        self.life = None
        self.local_seen = False
        self.faints = self.after_zero = self.owner_changes = self.samples = 0
        self.after_zero_amount = 0
        self.history, self.sent, self.applied = [], [], []
        self.relays = []
        self.flags = set()
        self.digest = hashlib.sha256()

    def observe_role(self, row):
        ctrl = int(row[1]) if row[1] is not None else None
        owner = row[2] == b"true"
        require(ctrl is not None and owner == (ctrl == self.seat), "wrong_seat_or_unbound_controller")
        self.local_seen |= owner
        return ctrl

    def feed(self, line, n):
        self.digest.update(line)
        if any(token in line for token in (b"[quickhunt] killed", b"FATAL:", b"[panic]", b"device_lost")):
            self.flags.add("aborted_or_debug_run")
        if b"[ldn] connection to the host ended" in line or (b"[ldn] node " in line and b" left (" in line):
            self.flags.add("connection_change")
        if b"isn't in this game" in line or b"controller declined" in line:
            self.flags.add("host_validation_rejection")
        if b"[hpscale] quest " in line:
            row = QUEST_ROW.search(line)
            require(row is not None and tuple(map(int, row.groups())) == (QUEST, 4, 0), "not_one_four_player_district_quest")
            self.quest = QUEST
        elif b"[em115-owner]" in line:
            row = OWNER.search(line)
            require(row is not None and self.quest and not self.released, "invalid_owner")
            identity = (int(row[4]), int(row[5]))
            require(identity[0] <= 65535 and identity[1] <= 255 and self.spawn in (None, identity), "instance_changed")
            self.spawn = identity
            self.role = self.observe_role(row)
            require(len(self.history) < 256, "too_many_authority_changes")
            self.history.append(self.role)
            if self.last is not None and self.last[1] < self.first[1]:
                self.owner_changes += 1
        elif b"[em115-relay]" in line:
            row = RELAY.search(line)
            require(row is not None and self.last is not None and not self.released, "invalid_relay")
            origin, target, hp = map(int, row.groups())
            require(origin == self.role == self.seat and target != origin, "wrong_relay_origin")
            require(len(self.relays) < 256, "too_many_relays")
            self.relays.append((origin, target, hp))
        elif b"[em115-hp]" in line:
            row = BODY.search(line)
            require(row is not None and not self.released, "bad_or_post_release_sample")
            ctrl = self.observe_role(row)
            require(self.role == ctrl, "owner_sample_disagreement")
            hp, mask = int(row[3]), int(row[4])
            require(0 <= hp <= 0xFFFFFFFF and 0 <= mask <= 65535, "bad_hp_or_mask")
            body = (ctrl, hp, mask, eight(row[5], 14), eight(row[6], 65535))
            if self.last and self.last[1] < hp:
                self.flags.add("hp_increase")
            self.first = self.first or body
            self.last = body
            self.samples += 1
        elif b"[hitsync]" in line:
            if row := HELLO.search(line):
                self.peers.add(int(row[1]))
            elif row := SENT.search(line):
                require(not self.released and self.role is not None, "unbound_sent_report")
                if self.role == self.seat:
                    self.flags.add("controller_reported_as_peer")
                self.sent.append((self.seat, int(row[1]), int(row[2]), n))
            elif row := APPLIED.search(line):
                require(not self.released and self.role is not None, "unbound_applied_report")
                src = int(row[2])
                require(0 <= src < 4 and src != self.seat, "invalid_sender_seat")
                if self.role != self.seat:
                    self.flags.add("applied_by_noncontroller")
                self.applied.append((src, int(row[1]), int(row[3]), n))
                if self.last and self.last[1] == 0:
                    self.after_zero += 1
                    self.after_zero_amount += int(row[3])
            elif b" sent: monster " in line or b" applied: monster " in line:
                self.flags.add("unsupported_or_malformed_report")
            require(len(self.applied) + len(self.sent) <= MAX_REPORTS, "too_many_reports")
        elif b"[em114-stairs]" in line:
            row = STAIRS.search(line)
            require(row is not None and int(row[1]) == QUEST and int(row[2]) == self.seat, "unbound_stairs")
            self.local_seen = True
            if row[7] == b"true":
                # expected is the initial hunter count. Only live, present and inside are seat masks.
                if self.last and self.last[1] == 0 and tuple(map(int, row.groups()[2:6])) == (4, 15, 15, 15):
                    self.quick = True
                else:
                    self.flags.add("stairs_without_full_kill_evidence")
        elif b"[em115-return] last actor released" in line:
            require(not self.released and self.last is not None, "invalid_release_order")
            self.released = True
        elif b"[em115-return]" in line:
            row = FX.search(line)
            require(row is not None and not self.released, "invalid_effect_release")
            if any(map(int, row.groups())):
                self.flags.add("effect_release_needs_review")
            self.fx = True
        elif b"[em114-reentry] local cart" in line:
            self.cart = True
        elif not self.released and (row := re.search(rb"\[qa-observe\] hp=(\d+)/", line)):
            hp = int(row[1])
            if self.life and not hp:
                self.faints += 1
            self.life = hp
        elif PUB.search(line):
            self.pub = self.released
            if not self.released:
                self.flags.add("return_without_actor_release")
            return True
        return False

    def describe(self):
        require(self.quest == QUEST and self.spawn is not None and self.first is not None, "incomplete_district_encounter")
        require(self.first[1] > 0, "invalid_initial_hp")
        require(self.seat not in self.peers, "file_not_in_seat_order")
        identified = self.local_seen or self.peers == set(range(4)) - {self.seat}
        if not identified:
            self.flags.add("seat_identity_insufficient")
        if self.owner_changes:
            self.flags.add("midfight_handover_requires_separate_ledger")
        if not self.released or not self.fx:
            self.flags.add("release_unconfirmed")
        if not self.pub:
            self.flags.add("return_unconfirmed")
        if self.after_zero:
            self.flags.add("reports_after_zero")
        return dict(seat=self.seat, attempt=self.number, client_version=self.renderer, room_role=self.room,
                    identity_hint=identified, voluntary_relay=self.relays,
                    controllers=self.history, samples=self.samples, initial_hp=self.first[1], final_hp=self.last[1],
                    final_mask=self.last[2], final_stagger=self.last[3], final_parts=self.last[4],
                    sent=len(self.sent), applied=len(self.applied), after_zero=self.after_zero,
                    after_zero_amount=self.after_zero_amount,
                    observed_hunter_zero_transitions=self.faints if self.life is not None else None,
                    cart_reentry_seen=self.cart, stairs_full=self.quick, effects_summary=self.fx,
                    actor_released=self.released, return_to_pub=self.pub, review=sorted(self.flags))


def extract(path, seat, index=None):
    """Default rejects ambiguous files. Explicit 1..N or -1 selects a single attempt."""
    require(index is None or index == -1 or index > 0, "invalid_hunt_number")
    active = pick = None
    number = 0
    room, peers, loopback, renderer = None, set(), False, None
    for n, line in enumerate(lines(path), 1):
        if n == 1:
            line = line.removeprefix(b"\xef\xbb\xbf")
        if not FOCUS.search(line):
            continue
        created = b"[ldn] network created:" in line
        joined = b"[ldn] joined " in line
        boot = BOOT.search(line)
        if boot or created or joined:
            active = None
            if boot:
                version = RENDERER.search(line)
                renderer = version[1].decode("ascii") if version else None
            room = "creator" if created else "guest" if joined else None
            peers = set()
            loopback = bool(joined and LOCAL.search(line))
        if b"[ldn] connection to the host ended" in line or (b"[ldn] node " in line and b" left (" in line):
            peers.clear()
            room = None
        if match := HELLO.search(line):
            peers.add(int(match[1]))
        if b"[em115-ai]" in line:
            number += 1
            require(index is not None or number == 1, "multiple_attempts_choose_explicitly")
            active = None
            if index in (None, -1, number):
                header = START.search(line)
                require(header is not None, "unsupported_district_mode_or_build")
                active = pick = Attempt(seat, number, header[1].decode("ascii"), renderer, room, peers, loopback)
        if active is None:
            continue
        if (b"[exit] code " in line or b"[em114-ai]" in line or b"[em114-owner]" in line
                or b"[em114-hp]" in line or (active.quest and b"[hpscale] quest " in line)):
            active = None
        elif active.feed(line, n):
            active = None
    require(pick is not None, "district_encounter_not_found")
    return pick


def compare(paths, index=None):
    require(len(paths) == 4, "four_logs_in_slot_order_required")
    picks = index if isinstance(index, (list, tuple)) else [index] * 4
    require(len(picks) == 4, "four_hunt_numbers_required")
    attempts = [extract(path, i, picks[i]) for i, path in enumerate(paths)]
    seats = [x.describe() for x in attempts]
    require(len({x.digest.digest() for x in attempts}) == 4, "reused_encounter_log")
    require(len({(x.build, x.spawn, x.quest) for x in attempts}) == 1, "different_build_or_instance")
    issues = set()
    for x in attempts:
        issues.update(x.flags)
    if [x.room for x in attempts].count("creator") != 1 or any(x.room is None for x in attempts):
        issues.add("incomplete_room_evidence")
    if any(x.renderer is None for x in attempts):
        issues.add("client_version_missing")
    if len({x.renderer for x in attempts if x.renderer is not None}) > 1:
        issues.add("client_versions_differ")
    if len({tuple(x.history) for x in attempts}) > 1:
        issues.add("authority_histories_differ")
    else:
        history = attempts[0].history
        offered = [(sender, target) for x in attempts for sender, target, _ in x.relays]
        if Counter(zip(history, history[1:])) != Counter(offered):
            issues.add("authority_change_without_matching_relay")
    if len({x.first[1:] for x in attempts}) != 1:
        issues.add("starting_states_differ")
    final_equal = len({x.last for x in attempts}) == 1
    if not final_equal:
        issues.add("final_states_differ")
    sent, applied = Counter(), Counter()
    for x in attempts:
        for events, book in ((x.sent, sent), (x.applied, applied)):
            for sender, sequence, amount, _ in events:
                if sequence > 0xFFFFFFFF or not 0 < amount <= 0x7FFFFFFF:
                    issues.add("invalid_report_value")
                book[sender, sequence, amount] += 1

    def repeated(entries):
        totals = Counter()
        for (sender, seq, _), count in entries.items():
            totals[sender, seq] += count
        return {k for k, n in totals.items() if n > 1}

    bad_keys = repeated(sent) | repeated(applied)
    if bad_keys:
        issues.add("duplicate_report_key")
    if sent != applied or not sent:
        issues.add("missing_or_mismatched_reports")

    def mismatch(delta):
        return [dict(seat=i, sequence=seq, damage=value, count=count)
                for (i, seq, value), count in sorted(delta.items())[:12]]

    all_zero = final_equal and attempts[0].last[1] == 0
    pub = all(x.pub for x in attempts)
    quick = all(x.quick for x in attempts)
    count = sum(x.faints for x in attempts) if all(x.life is not None for x in attempts) else None
    if all_zero:
        result = "kill_and_stairs_return" if pub and quick else "kill_observed"
        if not quick:
            issues.add("unanimous_stairs_unconfirmed")
    elif final_equal and pub:
        result = "possible_five_faint_loss" if count == 5 else "nonkill_return"
        issues.add("no_kill_observed")
    else:
        result = "inconclusive"
        issues.add("outcome_unconfirmed")
    linked = final_equal and not bad_keys and bool(sent) and sent == applied and not issues.difference({
        "no_kill_observed", "unanimous_stairs_unconfirmed", "return_unconfirmed", "release_unconfirmed"})
    return dict(quest=QUEST, hunters=4, mode="district2", build=attempts[0].build,
                spawn=dict(set=attempts[0].spawn[0], revision=attempts[0].spawn[1]),
                result=result, clients=seats, observed_hunter_zero_transitions=count,
                all_returned=pub, all_quick_stairs=quick, final_state_equal=final_equal,
                sent=sum(sent.values()), applied=sum(applied.values()), duplicate_key_count=len(bad_keys),
                after_zero=sum(x.after_zero for x in attempts),
                after_zero_amount=sum(x.after_zero_amount for x in attempts),
                duplicate_keys=sorted(bad_keys)[:12], sent_without_match=sum((sent - applied).values()),
                applied_without_match=sum((applied - sent).values()),
                unmatched_sent=mismatch(sent - applied), unmatched_applied=mismatch(applied - sent),
                distribution_consistent=linked, loopback_join_observed=any(x.loopback for x in attempts),
                same_hunt_authenticated=False, mod_archive_verified=False, across_computers_verified=False,
                actual_debits_verified=False,
                review=sorted(issues))


class CLI(argparse.ArgumentParser):
    def error(self, message):
        self.exit(2, '{"error":"invalid_arguments"}\n')


def main(argv=None):
    parser = CLI(prog="district_logs.py", description=__doc__, allow_abbrev=False)
    parser.add_argument("logs", type=Path, nargs=4, help="local text or gzip logs in GU seat order 0, 1, 2, 3")
    code = parser.add_mutually_exclusive_group()
    code.add_argument("--hunt", type=int, help="1-based District II encounter in all logs, -1 for last")
    code.add_argument("--hunts", type=int, nargs=4, help="individual encounter numbers in seat order")
    args = parser.parse_args(argv)
    try:
        result = compare(args.logs, args.hunts or args.hunt)
    except Invalid as exc:
        print(json.dumps(dict(error=str(exc))))
        return 2
    except (OSError, EOFError, ValueError, OverflowError, zlib.error):
        print('{"error":"unreadable_or_invalid_log"}')
        return 2
    print(json.dumps(result, indent=2))
    return 1 if result["review"] else 0


if __name__ == "__main__":
    sys.exit(main())
