"""Small invented examples only. Never use actual player files for unit tests."""
from contextlib import redirect_stderr, redirect_stdout
import gzip
import io
import json
from pathlib import Path
import sys
import tempfile
import unittest

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
import district_logs as logs


def fixture(seat, *, exit_scene=True, hp=0, stairs=True, zeroes=None):
    path = "joined 127.0.0.1's network" if seat else "network created:"
    rows = ["MHGU Recomp 1.2.3", f"[ldn] {path} PRIVATE_ROOM"]
    rows += [f"[hitsync] slot {i} reports its hits (UDP)" for i in range(4) if i != seat]
    role = f"ctrl=Some(0) owned={'false' if seat else 'true'}"
    counters = "mask=0 stagger=[0,0,0,0,0,0,0,0] parts=[10,20,30,40,50,60,70,80]"
    rows += ["[em115-ai] mode=district2 build=4.5.6",
             "[hpscale] quest 11010018, 4 hunter(s): monster 0, HP x1",
             f"[em115-owner] {role} hp=100 set=41 rev=6 action=3:128",
             f"[em115-hp] {role} hp=100 {counters}"]
    if zeroes is not None:
        rows += ["[qa-observe] hp=100/100"]
        for _ in range(zeroes):
            rows += ["[qa-observe] hp=0/100"] * 2 + ["[qa-observe] hp=100/100"]
    if seat:
        rows.append(f"[hitsync] shot 7 sent: monster 0, damage {seat}, KO 0")
    else:
        rows += [f"[hitsync] report 7 from slot {i} applied: monster 0, damage {i}, HP now 100" for i in (2, 3, 1)]
    rows.append(f"[em115-hp] {role} hp={hp} {counters}")
    if stairs:
        rows.append(f"[em114-stairs] quest=11010018 local={seat} expected=4 live=15 present=15 "
                    "inside=15 remaining=2 timer=0 quick=true")
    if exit_scene:
        rows += ["[em115-return] stopped=2 srqr=1 tracked=0 beams=0 missed=0 pulses=0",
                 "[em115-return] last actor released", "[discord] town 7"]
    return "\n".join(rows) + "\n"


class Tests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.paths = [Path(temporary.name) / ("PRIVATE_NAME-%d.txt" % i + (".gz" if i % 2 else "")) for i in range(4)]
        self.logs = [fixture(i) for i in range(4)]

    def save(self):
        for p, raw in zip(self.paths, self.logs):
            data = raw.encode("ascii")
            p.write_bytes(gzip.compress(data) if p.suffix == ".gz" else data)

    def compare(self, index=None):
        self.save()
        return logs.compare(self.paths, index)

    def test_four_distinct_logs_with_same_sequence_on_different_seats(self):
        report = self.compare()
        self.assertEqual(report["result"], "kill_and_stairs_return")
        self.assertEqual(report["review"], [])
        self.assertEqual(report["sent"], 3)
        self.assertTrue(report["loopback_join_observed"])
        self.assertEqual(report["clients"][3]["final_parts"][-1], 80)
        for k in ("same_hunt_authenticated", "across_computers_verified", "actual_debits_verified", "mod_archive_verified"):
            self.assertIs(report[k], False)

    def test_stair_count_is_not_a_mask(self):
        for old, wrong in (("expected=4", "expected=15"), ("expected=4", "expected=3"),
                           ("live=15", "live=13"), ("present=15", "present=13"), ("inside=15", "inside=7")):
            self.logs[0] = fixture(0).replace(old, wrong)
            with self.subTest(field=old, value=wrong):
                result = self.compare()
                self.assertFalse(result["all_quick_stairs"])
                self.assertEqual(result["result"], "kill_observed")
                self.assertIn("stairs_without_full_kill_evidence", result["review"])

    def test_five_faint_clue_not_victory(self):
        self.logs = [fixture(i, hp=8, stairs=False, zeroes=n) for i, n in enumerate((2, 0, 1, 2))]
        r = self.compare()
        self.assertEqual(r["result"], "possible_five_faint_loss")
        self.assertTrue(r["all_returned"])
        self.assertEqual(r["observed_hunter_zero_transitions"], 5)
        self.assertIn("no_kill_observed", r["review"])

    def test_plain_nonkill_return_has_no_inferred_cat_count(self):
        self.logs = [fixture(i, hp=8, stairs=False) for i in range(4)]
        r = self.compare()
        self.assertEqual(r["result"], "nonkill_return")
        self.assertIsNone(r["observed_hunter_zero_transitions"])

    def test_no_return_and_no_kill(self):
        self.logs = [fixture(i, hp=8, stairs=False, exit_scene=False) for i in range(4)]
        self.assertEqual(self.compare()["result"], "inconclusive")

    def test_death_does_not_prove_stairs_or_return(self):
        self.logs[2] = fixture(2, stairs=False, exit_scene=False)
        r = self.compare()
        self.assertEqual(r["result"], "kill_observed")
        self.assertFalse(r["all_returned"])
        self.assertFalse(r["all_quick_stairs"])

    def test_cannot_borrow_release_from_next_process_or_quest(self):
        for cut in ("MHGU Recomp 1.2.3", "[hpscale] quest 12, 4 hunter(s): monster 0, HP x1",
                    "[em114-ai] mode=hunt build=4.5.6", "[exit] code 0", "[ldn] network created:"):
            self.logs[1] = fixture(1, exit_scene=False) + cut + "\n[em115-return] last actor released\n[discord] town 7\n"
            self.assertFalse(self.compare()["all_returned"], cut)

    def test_explicit_selection_and_same_name(self):
        self.logs = [fixture(i, hp=22, stairs=False) + fixture(i) for i in range(4)]
        with self.assertRaises(logs.Invalid):
            self.compare()
        self.assertEqual(self.compare(1)["result"], "nonkill_return")
        self.assertEqual(self.compare(-1)["result"], "kill_and_stairs_return")
        self.assertFalse(self.compare([1, 2, 2, 2])["final_state_equal"])
        for invalid in (0, -2, 3):
            with self.assertRaises(logs.Invalid):
                self.compare(invalid)

    def test_new_incomplete_hunt_is_not_replaced_by_older_clear(self):
        self.logs[3] += "[em115-ai] mode=district2 build=4.5.6\n"
        with self.assertRaises(logs.Invalid):
            self.compare(-1)

    def test_reports_repeated_at_both_ends_still_fail(self):
        self.logs[0] = self.logs[0].replace("[hitsync] report 7 from slot 1",
            "[hitsync] report 7 from slot 1 applied: monster 0, damage 1, HP now 100\n[hitsync] report 7 from slot 1")
        self.logs[1] = self.logs[1].replace("[hitsync] shot 7", "[hitsync] report 7 sent: monster 0, damage 1\n[hitsync] shot 7")
        r = self.compare()
        self.assertEqual(r["sent"], r["applied"])
        self.assertIn("duplicate_report_key", r["review"])
        self.assertFalse(r["distribution_consistent"])

    def test_same_key_changed_value(self):
        self.logs[1] = self.logs[1].replace("damage 1,", "damage 13,")
        r = self.compare()
        self.assertEqual((r["sent_without_match"], r["applied_without_match"]), (1, 1))

    def test_wrong_session_evidence(self):
        for before, after in [("mode=district2", "mode=classic"), ("4.5.6", "7.8.9"), ("11010018", "11010015"),
                              ("4 hunter", "3 hunter"), ("set=41", "set=5"), ("rev=6", "rev=50"),
                              ("local=2", "local=3"), ("owned=false", "owned=true"), ("70,80", "70")]:
            self.logs[2] = fixture(2).replace(before, after)
            with self.subTest(before=before), self.assertRaises(logs.Invalid):
                self.compare()

    def test_client_version_disagreement_and_eighth_slot(self):
        self.logs[3] = self.logs[3].replace("1.2.3", "1.2.9").replace("70,80", "70,90")
        r = self.compare()
        self.assertFalse(r["final_state_equal"])
        self.assertIn("client_versions_differ", r["review"])
        self.assertIn("final_states_differ", r["review"])

    def test_duplicated_file_and_swapped_guests(self):
        self.save()
        for order in ((0, 1, 3, 2), (0, 1, 1, 3)):
            with self.assertRaises(logs.Invalid):
                logs.compare([self.paths[n] for n in order])

    def test_loopback_absence_never_certifies_wan(self):
        self.logs = [s.replace("127.0.0.1", "host.invalid") for s in self.logs]
        report = self.compare()
        self.assertFalse(report["loopback_join_observed"])
        self.assertFalse(report["across_computers_verified"])

    def test_wrong_report_receiver(self):
        self.logs[3] = self.logs[3].replace("[hitsync] shot", "[hitsync] report 8 from slot 1 applied: monster 0, damage 1, HP now 99\n[hitsync] shot")
        self.assertIn("applied_by_noncontroller", self.compare()["review"])

    def test_full_health_entry_relay_is_not_a_disconnect(self):
        for i, data in enumerate(self.logs):
            ctrl = "ctrl=Some(1) owned=" + ("true" if i == 1 else "false")
            prior = f"[em115-owner] {ctrl} hp=100 set=41 rev=6 action=0:0\n"
            prior += (f"[em115-hp] {ctrl} hp=100 mask=0 stagger=[0,0,0,0,0,0,0,0] "
                      "parts=[10,20,30,40,50,60,70,80]\n")
            if i == 1:
                prior += "[em115-relay] from=Some(1) to=0 hp=100\n"
            self.logs[i] = data.replace("[em115-owner]", prior + "[em115-owner]")
        valid = self.compare()
        self.assertEqual(valid["review"], [])
        self.assertEqual(valid["clients"][2]["controllers"], [1, 0])
        self.logs[1] = self.logs[1].replace("[em115-relay]", "[unused]")
        self.assertIn("authority_change_without_matching_relay", self.compare()["review"])

    def test_sequence_repetition_with_changed_amount(self):
        self.logs[2] = self.logs[2].replace("[hitsync] shot 7", "[hitsync] shot 7 sent: monster 0, damage 9\n[hitsync] shot 7")
        r = self.compare()
        self.assertEqual(r["duplicate_keys"], [(2, 7)])
        self.assertEqual(r["sent_without_match"], 1)

    def test_unbound_terminal_state_and_late_report(self):
        self.logs[0] = self.logs[0].replace("[em114-stairs]", "[hitsync] report 9 from slot 2 applied: monster 0, damage 1, HP now 0\n[em114-stairs]")
        self.logs[2] = self.logs[2].replace("missed=0", "missed=1")
        r = self.compare()
        self.assertIn("reports_after_zero", r["review"])
        self.assertEqual((r["after_zero"], r["after_zero_amount"]), (1, 1))
        self.assertEqual(r["clients"][0]["after_zero_amount"], 1)
        self.assertIn("effect_release_needs_review", r["review"])

    def test_gzip_line_limit_and_truncation(self):
        self.save()
        target = self.paths[3]
        target.write_bytes(target.read_bytes()[:-4])
        with self.assertRaises((EOFError, OSError)):
            logs.compare(self.paths)
        target.write_bytes(gzip.compress(b"x" * (logs.MAX_LINE + 1)))
        with self.assertRaises(logs.Invalid):
            logs.compare(self.paths)

    def test_no_raw_content_or_file_names_on_success_or_errors(self):
        self.save()
        args = [str(p) for p in self.paths]
        output = io.StringIO()
        with redirect_stderr(output), redirect_stdout(output):
            self.assertEqual(logs.main(args), 0)
            self.paths[1].write_bytes(b"PRIVATE_CORRUPT")
            self.assertEqual(logs.main(args), 2)
            self.paths[1].unlink()
            self.assertEqual(logs.main(args), 2)
            with self.assertRaises(SystemExit):
                logs.main(args + ["--PRIVATE_KEY"])
        self.assertNotIn("PRIVATE", output.getvalue())
        self.assertNotIn("127.0.0.1", output.getvalue())
        self.assertNotIn(str(self.paths[0].parent), output.getvalue())

    def test_output_roundtrip(self):
        self.save()
        output = io.StringIO()
        with redirect_stdout(output):
            self.assertEqual(logs.main([str(p) for p in self.paths]), 0)
        self.assertEqual(json.loads(output.getvalue())["quest"], 11010018)


if __name__ == "__main__":
    unittest.main()
