"""No game files or external services are used by these cases."""
import gzip
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

from party_logs import compare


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

    def run_case(self, hunt=-1):
        for p, s in zip(self.paths, self.raw):
            data = b"\xdc\xde" + s.encode()
            p.write_bytes(gzip.compress(data) if p.suffix == ".gz" else data)
        return compare(self.paths, hunt)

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
