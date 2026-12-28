"""No game files or external services are used by these cases."""
import gzip
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

from party_logs import compare, joint_debits


def lobby(i, mode="classic"):
    return (f"[em114-ai] mode={mode} build=11.5.0\n"
            "[hpscale] quest 11010015, 4 hunter(s)\n[em114-members] mask=15\n"
            f"[em114-hp] ctrl=Some(0) owned={str(i==0).lower()} hp=400 mask=0 "
            "stagger=[0,0,0,0,0,0,0] parts=[1,2,3,4,5,6,7]\n"
            f"[em114-hit] hunter={i} local=true part=2 amount=100\n")


def log(i):
    report = ("".join(f"[hitsync] report 1 from slot {p} applied: monster 0, damage 100\n"
                      for p in (1, 2, 3)) if i == 0 else "[hitsync] shot 1 sent: monster 0, damage 100\n")
    return (lobby(i) + report +
            f"[em114-hp] ctrl=Some(0) owned={str(i==0).lower()} hp=0 mask=0 "
            "stagger=[0,0,1,0,0,0,0] parts=[1,2,3,4,5,6,7]\n"
            "[em114-return] tracked=0 pulses=0\n[discord] town 7\n")


class LogAudit(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.paths = [Path(tmp.name) / f"{i}.txt" for i in range(4)]
        self.raw = [log(i) for i in range(4)]

    def run_case(self, hunt=-1, ledger=False):
        for p, s in zip(self.paths, self.raw):
            data = b"\xdc\xde" + s.encode()
            p.write_bytes(gzip.compress(data) if p.suffix == ".gz" else data)
        return compare(self.paths, hunt, ledger=ledger)

    def test_delivery_totals_separate_late_reports(self):
        # The killing report comes before the receiving slot's zero snapshot.
        original = self.run_case()
        self.assertEqual((original["applied"], original["after_zero"], original["after_zero_amount"]), (3, 0, 0))
        late = ("[hitsync] report 2 from slot 2 applied: monster 0, damage 19\n"
                "[hitsync] report 2 from slot 3 applied: monster 0, damage 4\n")
        self.raw[0] = self.raw[0].replace("[em114-return]", late + "[em114-return]")
        result = self.run_case()
        self.assertEqual((result["applied"], result["after_zero"], result["after_zero_amount"]), (5, 2, 23))
        self.assertEqual([s["after_zero"] for s in result["clients"]], [2, 0, 0, 0])
        self.assertEqual(len(result["unmatched_applied"]), 2)

    def test_nonzero_last_sample_does_not_count_as_a_kill(self):
        self.raw = [s.replace(" hp=0 ", " hp=10 ") for s in self.raw]
        self.raw[0] += "[hitsync] report 3 from slot 2 applied: monster 0, damage 10\n"
        result = self.run_case()
        self.assertIn("no recorded kill", result["review"])
        self.assertEqual(result["after_zero"], 0)

    def test_native_rejection_is_not_a_receipt(self):
        self.raw[0] += ("[em114-reconcile] event=ready slot=0 owner=0 live=13 hp=200 "
                        "age=13.126 gap=0.000 seen=13 time=100.050\n"
                        "[em114-reject] slot=0 hp=200 sealed=true reason=queue\n")
        result = self.run_case()
        owner = result["clients"][0]
        self.assertEqual(owner["reconciliation"][0]["seen"], 13)
        self.assertEqual(owner["rejections"][0]["reason"], "queue")
        self.assertEqual(result["queued"], 0)
        self.assertIn("handover entry rejected before native damage queue", result["review"])

    def test_new_format_requires_real_closing_rows(self):
        self.raw = [s.replace("build=11.5.0", "build=11.9.0") for s in self.raw]
        result = self.run_case()
        self.assertEqual(sum("result decision" in x for x in result["review"]), 4)
        self.assertEqual(sum("effect retirement" in x for x in result["review"]), 4)
        for i in range(4):
            self.raw[i] += (f"[em114-stairs] quest=11010015 local={i} expected=4 live=15 "
                            "present=15 inside=15 remaining=9 timer=5 quick=true\n"
                            "[em114-fx-end] missed=0 plume_stopped=2\n")
        self.raw[3] = self.raw[3].replace("=15 ", "=13 ")
        self.raw[0] = self.raw[0].replace("quest=11010015 local=0", "quest=11010016 local=1")
        self.raw[2] += ("[em114-reconcile] event=ready slot=2 owner=2 live=15 hp=200 "
                        "age=9 gap=0 seen=15 time=43.1 held=[0,0,0,0,0,0,4]\n")
        result = self.run_case()
        self.assertIn("seat 3: inconsistent stair decision", result["review"])
        self.assertIn("seat 0: result belongs to another quest or seat", result["review"])
        self.assertTrue(any("withheld" in r for r in result["review"]))
        self.assertEqual(result["queued"], 0)

    def test_unsupported_peer_with_matching_final_hp_is_not_a_pass(self):
        self.raw[0] += ("[hitsync] slot 2: its weapon (kind 7, id 0) isn't in this game: "
                        "its hit reports aren't used for the rest of this quest\n")
        result = self.run_case()
        self.assertEqual(result["clients"][0]["unknown_gear"], [{"slot": 2, "kind": 7, "equipment": 0}])
        self.assertTrue(any("unrecognized weapon" in text for text in result["review"]))
        self.assertEqual(result["queued"], 0)

    def test_distinguish_stairs_countdown_and_resource_miss(self):
        for i in range(4):
            self.raw[i] += (f"[em114-stairs] quest=11010015 local={i} expected=4 live=15 "
                            "present=15 inside=15 remaining=90 timer=30 quick=true xyz=[]\n"
                            "[em114-fx-end] missed=0 plume_stopped=2\n")
        clean = self.run_case()
        self.assertTrue(all(c["stairs"][0]["quick"] for c in clean["clients"]))
        self.assertFalse(any("stair decision" in r for r in clean["review"]))
        self.raw[2] = self.raw[2].replace("inside=15", "inside=11").replace("missed=0", "missed=1")
        bad = self.run_case()
        self.assertIn("incomplete effect requests", bad["review"])
        self.assertIn("seat 2: inconsistent stair decision", bad["review"])
        self.raw[2] = self.raw[2].replace("quick=true", "quick=false")
        self.assertFalse(any("stair decision" in r for r in self.run_case()["review"]))

    def test_two_hunts_and_legacy_logs(self):
        self.paths[1] = self.paths[1].with_suffix(".gz")
        self.raw = [lobby(i, "script") + log(i) for i in range(4)]
        self.assertEqual(self.run_case()["review"], [])
        self.assertEqual(self.run_case(1)["mode"], "script")
        self.assertTrue(self.run_case(1)["review"])
        with self.assertRaises(ValueError):
            self.run_case(3)

    def test_differing_parts_even_with_matching_hp(self):
        self.raw[3] = self.raw[3].replace(",6,7]", ",6,8]")
        self.assertTrue(self.run_case()["review"])

    def test_matching_omissions_despite_zero_hp(self):
        self.raw[0] = self.raw[0].replace("slot 2 applied", "unconfirmed")
        self.raw[2] = self.raw[2].replace("shot 1 sent", "unconfirmed")
        result = self.run_case()
        self.assertEqual(result["sent"], result["applied"])
        self.assertEqual(result["unmatched_sent"], [])
        self.assertIn("slot 2: local damage differs from sent amount", result["review"])

    def test_coalesced_two_hits_one_report(self):
        self.raw[3] = self.raw[3].replace("amount=100", "amount=67\n[em114-hit] hunter=3 local=true part=5 amount=33")
        result = self.run_case()
        self.assertEqual(result["clients"][3]["reported"], 100)
        self.assertEqual(result["review"], [])

    def test_wrong_receiver_with_matching_totals(self):
        event = "[hitsync] report 1 from slot 2 applied: monster 0, damage 100\n"
        self.raw[0] = self.raw[0].replace(event, "")
        self.raw[3] = self.raw[3].replace("[hitsync]", event + "[hitsync]")
        self.assertIn("reports do not follow the observed authority", self.run_case()["review"])

    def test_pre_entry_change_before_any_hit(self):
        for i in range(4):
            mid = (f"[em114-hp] ctrl=Some(1) owned={str(i==1).lower()} hp=400 mask=0 "
                   "stagger=[0,0,0,0,0,0,0] parts=[1,2,3,4,5,6,7]\n")
            self.raw[i] = self.raw[i].replace("[em114-hp]", mid + "[em114-hp]", 1)
        result = self.run_case()
        self.assertEqual(result["review"], [])
        self.assertEqual(result["clients"][1]["controllers"], [0])

    def test_owner_record_before_first_hit_precedes_new_hp(self):
        self.raw[1] = self.raw[1].replace("Some(0) owned=false hp=400", "Some(1) owned=true hp=400")
        self.raw[1] = self.raw[1].replace("[em114-hit]", "[em114-owner] ctrl=Some(0) owned=false\n[em114-hit]")
        self.assertEqual(self.run_case()["review"], [])

    def test_authority_switch_without_departure(self):
        for i in range(4):
            mid = (f"[em114-hp] ctrl=Some(2) owned={str(i==2).lower()} hp=100 mask=0 "
                   "stagger=[0,0,0,0,0,0,0] parts=[1,2,3,4,5,6,7]\n")
            self.raw[i] = self.raw[i].replace("[hitsync]", mid + "[hitsync]", 1)
        self.assertIn("controller changed; verify attribution around transfer", self.run_case()["review"])

    def test_missing_debit(self):
        self.raw[0] = self.raw[0].replace("slot 2 applied", "unconfirmed")
        self.assertEqual(self.run_case()["unmatched_sent"], [(2, 1, 100)])

    def test_departure_needs_manual_check(self):
        self.raw[2] = log(2).replace("[hitsync]", "[em114-members] mask=13\n[hitsync]")
        self.assertTrue(self.run_case()["review"])

    def test_exit_timing_across_midnight_and_different_clocks(self):
        for i in range(4):
            start, end = ("23:59:38.400", "00:00:18.500") if i % 2 else ("01:22:01.000", "01:22:41.100")
            self.raw[i] = self.raw[i].replace("\n[em114-hp]", f"\n[{start}] [em114-hp]").replace(
                "\n[em114-return]", f"\n[{end}] [em114-return]")
        result = self.run_case()
        self.assertEqual(result["release_spread_ms"], 0)
        self.assertEqual(result["review"], [])
        self.raw[1] = self.raw[1].replace("00:00:18.500", "00:00:54.500")
        result = self.run_case()
        self.assertEqual(result["release_spread_ms"], 36000)
        self.assertEqual(len(result["review"]), 1)

    def test_separate_post_kill_despawn(self):
        self.raw[1] += "[em114-members] mask=14\n[em114-members] mask=6\n"
        self.raw[2] += "[em114-members] mask=4\n"
        result = self.run_case()
        self.assertEqual(result["ending_roster"], 15)
        self.assertEqual(result["clients"][1]["post_kill_rosters"], [14, 6])
        self.assertFalse(result["review"])

    def test_handover_debit_needs_review_even_with_exact_next_hp(self):
        sample = "[em114-resume] slot=0 hp=400 queued=[0, 0, 350, 0, 0, 0, 50] rate=1 flags=0\n"
        self.raw[0] = log(0).replace("[em114-hp] ctrl=Some(0) owned=true hp=0",
                                     sample + "[em114-hp] ctrl=Some(0) owned=true hp=0")
        info = self.run_case()
        self.assertTrue(info["review"])
        self.assertEqual(info["queued"], 400)
        self.assertEqual(info["clients"][1]["by_part"], [0, 0, 100, 0, 0, 0, 0])
        self.assertTrue(info["clients"][0]["recovery"][0]["exact_delta"])
        self.raw[0] = self.raw[0].replace("350,", "349,")
        self.assertFalse(self.run_case()["clients"][0]["recovery"][0]["exact_delta"])

    def test_transient_roster_and_truncated_release(self):
        self.raw[0] = log(0).replace("mask=15", "mask=15\n[em114-members] mask=11\n[em114-members] mask=15")
        self.assertTrue(self.run_case()["review"])
        self.raw[0] = log(0).partition("[em114-return]")[0] + "[em114-return]"
        self.assertFalse(self.run_case()["clients"][0]["resources_clear"])
        self.raw[0] = log(0).replace("town 7", "town 71")
        self.assertFalse(self.run_case()["clients"][0]["pub"])

    def test_one_missing_timestamp(self):
        self.raw[0] = log(0).replace("\n[em114-", "\n[00:00:01.000] [em114-")
        self.assertIn("incomplete death-to-release timing", self.run_case()["review"])

    def test_resource_and_return(self):
        for bad in ("pulses=1", "tracked=1", "town 1"):
            self.raw[3] = log(3).replace(bad[:-1] + ("7" if "town" in bad else "0"), bad)
            self.assertTrue(self.run_case()["review"])

    def test_mixed_version_or_swapped_files(self):
        self.raw[2] = log(2).replace("11.5.0", "11.4.0")
        with self.assertRaises(ValueError):
            self.run_case()
        self.raw[2] = log(3)
        with self.assertRaises(ValueError):
            self.run_case()

    def test_sequential_exits_keep_earlier_logs(self):
        for seat, masks in enumerate(((13, 5), (), (13, 5), (13,))):
            extra = "".join(f"[em114-members] mask={n}\n" for n in masks)
            self.raw[seat] = self.raw[seat].replace("[hitsync]", extra + "[hitsync]", 1)
        info = self.run_case()
        self.assertEqual(info["ending_roster"], 5)
        self.assertIn("departure needs separate recovery review", info["review"])

    def test_fresh_boot_is_not_previous_quest_return(self):
        self.raw[2] = self.raw[2].replace(
            "[discord] town 7", "[01:11:22.333] MHGU Recomp 0.24.1\n[discord] town 7")
        info = self.run_case()
        self.assertFalse(info["clients"][2]["pub"])
        self.assertIn("release or Flying Pub return unconfirmed", info["review"])

    def test_follow_survivors_only(self):
        for seat, release in enumerate(("00:00:14.600", None, "01:00:14.601", "02:00:14.655")):
            if release is None:
                self.raw[seat] = self.raw[seat].split("[hitsync]")[0]
                continue
            row = self.raw[seat].replace("[hitsync]", "[em114-members] mask=13\n[hitsync]", 1)
            self.raw[seat] = "".join(
                (f"[{release[:2]}:00:00.000] " if " hp=0 " in line else
                 f"[{release}] " if "[em114-return]" in line else "") + line
                for line in row.splitlines(True))
        self.raw[3] = self.raw[3].replace("tracked=0", "tracked=1")
        info = self.run_case()
        self.assertIn("departure needs separate recovery review", info["review"])
        self.assertIsNone(info["release_spread_ms"])
        self.assertEqual(info["survivors"], dict(slots=[0, 2, 3], consistent=True,
                                                 zero=[0, 2, 3], released=[0, 2],
                                                 returned=[0, 2, 3], release_spread_ms=55))

    def test_split_room_does_not_claim_a_successor(self):
        for seat in range(4):
            mask = 3 if seat < 2 else 12
            self.raw[seat] = self.raw[seat].replace("[hitsync]", f"[em114-members] mask={mask}\n[hitsync]", 1)
        result = self.run_case(ledger=True)
        self.assertIsNone(result["ending_roster"])
        self.assertNotIn("survivors", result)
        self.assertIsNone(result["direct_hp"])
        self.assertNotIn("ledger", result)
        self.assertTrue(result["review"])

    def test_joint_durability_update(self):
        for i, s in enumerate(self.raw):
            owner = f"[em114-owner] ctrl=Some(0) owned={str(i == 0).lower()}\n"
            self.raw[i] = s.replace("[1,2,3,", "[1,2,400,").replace("[em114-hit]", owner + "[em114-hit]")
        result = self.run_case(ledger=True)
        self.assertFalse(result["review"])
        self.assertEqual(result["joint_debits"], [
            dict(update=0, part=2, hunters=[0, 1, 2, 3], debit=400, reset=True)])

    def test_repeated_owner_hit_and_distinct_parts_are_not_joint(self):
        frame = dict(contacts=[[2, 1, 0, 19], [2, 2, 0, 25], [1, 3, 5, 2]], resets=[])
        later = dict(contacts=[[3, None, 0, 2]], resets=[[0, 1]])
        self.assertEqual(joint_debits([frame, later]), [])

    def test_nonsimultaneous_recovery_does_not_join_the_debit(self):
        frame = dict(contacts=[[2, 1, 1, 7]], resets=[], previous_receipts=[[0, None, 1, 3]],
                     after_kill=[[3, 4, 1, 5]])
        self.assertEqual(joint_debits([frame]), [])

    def test_transport_ended_in_separate_rooms(self):
        for i in [1, 2, 3]:
            self.raw[i] = self.raw[i].replace(
                "[hitsync]", "[ldn] connection to the host ended (reason 6)\n"
                f"[em114-members] mask={1 << i}\n[hitsync]", 1)
        result = self.run_case(ledger=True)
        self.assertTrue(result["room"]["split"])
        self.assertEqual(result["room"]["isolated_slots"], [1, 2, 3])
        self.assertEqual(result["room"]["host_end_by_slot"], {1: [6], 2: [6], 3: [6]})
        self.assertIsNone(result["ending_roster"])
        self.assertIsNone(result["direct_hp"])
        self.assertNotIn("ledger", result)

    def test_one_station_lost_does_not_become_the_shared_outcome(self):
        self.raw[2] = self.raw[2].replace(
            "[hitsync]", "[ldn] connection to the host ended (reason 6)\n"
            "[em114-members] mask=4\n[hitsync]", 1)
        result = self.run_case(ledger=True)
        self.assertFalse(result["room"]["split"])
        self.assertIsNone(result["ending_roster"])
        self.assertNotIn("survivors", result)
        self.assertTrue(result["review"])

    def test_transport_exit_after_death_does_not_change_battle(self):
        self.raw[3] += "[ldn] connection to the host ended (reason 6)\n"
        result = self.run_case()
        self.assertEqual(result["ending_roster"], 15)
        self.assertFalse(result["room"]["host_end_by_slot"])
        self.assertFalse(result["review"])

    def test_connection_failure_on_departing_client(self):
        for i in [0, 2, 3]:
            self.raw[i] = self.raw[i].replace("[hitsync]", "[em114-members] mask=13\n[hitsync]", 1)
        self.raw[1] = self.raw[1].replace(
            "[hitsync]", "[ldn] connection to the host ended (reason 6)\n[hitsync]", 1)
        result = self.run_case()
        self.assertEqual(result["ending_roster"], 13)
        self.assertEqual(result["survivors"]["slots"], [0, 2, 3])
        self.assertFalse(result["room"]["split"])
        self.assertTrue(result["review"])

    def test_despawn_after_failure(self):
        self.raw = [log(i).replace("hp=0", "hp=200") for i in range(4)]
        self.raw[2] += "[em114-members] mask=13\n[em114-members] mask=4\n"
        info = self.run_case()
        self.assertEqual(info["ending_roster"], 15)
        self.assertEqual(info["clients"][2]["after_last_sample"], [13, 4])
        self.assertIn("no recorded kill", info["review"])

    def test_part_ledger_addon_pair_and_overrun(self):
        self.raw = [s.replace(
            "mask=15\n", f"mask=15\n[em114-owner] ctrl=Some(0) owned={str(i==0).lower()}\n")
                    for i, s in enumerate(self.raw)]
        self.raw[2] = self.raw[2].replace("amount=100", "amount=81\n[em114-hit] hunter=2 local=true part=2 amount=19")
        info = self.run_case(ledger=True)
        self.assertFalse(info["review"])
        self.assertEqual(info["ledger"][0]["resets"], [[2, 397]])
        self.assertEqual(info["ledger"][0]["contacts"][2], [2, 1, 2, 100])
        self.raw[2] = self.raw[2].replace("part=2 amount=19", "part=1 amount=19")
        self.assertNotIn("ledger", self.run_case(ledger=True))

    def test_late_report_is_not_a_second_debit(self):
        self.raw = [log(i).replace("mask=15\n",
                    f"mask=15\n[em114-owner] ctrl=Some(0) owned={str(i==0).lower()}\n") for i in range(4)]
        self.raw[3] += "[em114-hit] hunter=3 local=true part=6 amount=9\n[hitsync] shot 2 sent: monster 0, damage 9\n"
        self.raw[0] += "[hitsync] report 2 from slot 3 applied: monster 0, damage 9\n"
        frames = self.run_case(ledger=True)["ledger"]
        self.assertEqual(len(frames[0]["contacts"]), 4)
        self.assertEqual(frames[0]["after_kill"], [[3, 2, 6, 9]])
        self.raw[0] = self.raw[0].replace("report 2", "report 1")
        self.raw[3] = self.raw[3].replace("shot 2", "shot 1")
        self.assertIn("repeated report key", self.run_case(ledger=True)["review"])

    def test_rollback_requires_matching_previous_receipts(self):
        # The controller received the hit. The successor still observed the
        # previous snapshot and queued that exact part once after disconnection.
        def record(ctrl, local, hp, points):
            return (f"[em114-hp] ctrl=Some({ctrl}) owned={str(local).lower()} hp={hp} mask=0 "
                    f"stagger=[0,0,0,0,0,0,0] parts=[1,2,{points},4,5,6,7]\n")

        for i in range(4):
            self.raw[i] = ("[em114-ai] mode=classic build=11.6.0\n"
                           "[hpscale] quest 11010015, 4 hunter(s)\n[em114-members] mask=15\n"
                           f"[em114-owner] ctrl=Some(1) owned={str(i==1).lower()}\n" +
                           record(1, i == 1, 400, 110))
        self.raw[1] += ("[hitsync] report 7 from slot 2 applied: monster 0, damage 10\n" +
                        record(1, True, 390, 100))
        self.raw[2] += ("[em114-hit] hunter=2 local=true part=2 amount=10\n"
                        "[hitsync] shot 7 sent: monster 0, damage 10\n")
        for i in [0, 2, 3]:
            self.raw[i] += ("[em114-members] mask=13\n"
                            f"[em114-owner] ctrl=Some(0) owned={str(i==0).lower()}\n")
            if i == 0:
                self.raw[0] += "[em114-resume] slot=0 hp=400 queued=[0,0,10,0,0,0,0]\n"
            self.raw[i] += record(0, i == 0, 390, 100)
        result = self.run_case(ledger=True)
        self.assertEqual(result["ending_roster"], 13)
        self.assertEqual(result["ledger"][0]["previous_receipts"], [[2, 7, 2, 10]])
        self.assertTrue(result["review"])
        self.raw[1] = self.raw[1].replace("1,2,100", "1,2,99")
        self.assertNotIn("ledger", self.run_case(ledger=True))
