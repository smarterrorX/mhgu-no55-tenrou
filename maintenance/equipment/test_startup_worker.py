import json
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

if os.name == "nt":
    import equipment_setup as setup
    import equipment_store as store
    import installer_order as order
    import startup_worker as worker


@unittest.skipUnless(os.name == "nt", "Windows only")
class StartupTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        (self.root / "mods").mkdir()
        (self.root / setup.PROGRAM).write_bytes(b"fixture")

    def test_worker_is_the_game_child(self):
        table = {1: (10, setup.PROGRAM), 2: (1, "equipmentcheck.exe")}
        worker.verify_session(table, 2, 1)
        for invalid in ((table, 5, 1), (table, 2, 3), ({}, 1, 1),
                        ({**table, 3: (4, setup.PROGRAM)}, 2, 1)):
            with self.assertRaises(ValueError):
                worker.verify_session(*invalid)

    def test_parent_lookup(self):
        table = worker.processes()
        self.assertEqual(table[os.getpid()][0], os.getppid())

    def test_game_fell_back_to_another_save(self):
        with patch.object(worker, "verify_session"), patch.object(worker, "save_location",
                      return_value=self.root / "configured"), patch.object(setup, "run") as run:
            with self.assertRaisesRegex(ValueError, "路径"):
                worker.run(self.root, 4, self.root / "fallback")
            run.assert_not_called()

    def test_initial_opt_in_is_required(self):
        with patch.object(order, "plan", return_value=(None, [order.ADDON])):
            with self.assertRaisesRegex(ValueError, "首次"):
                setup.run(self.root, startup=lambda: None)

    def test_boot_must_not_reorder_mods(self):
        p = self.root / store.ORDER
        p.write_bytes(b"other\n")
        with patch.object(setup, "load_state", return_value={"version": "1.0.0"}), \
                patch.object(order, "plan", return_value=(b"No55-Equipment-Compat\n", [order.ADDON])):
            with self.assertRaisesRegex(ValueError, "加载顺序"):
                setup.run(self.root, startup=lambda: None)
        self.assertEqual(p.read_bytes(), b"other\n")

    def test_native_load_list_encoding(self):
        mod = "中文"
        (self.root / "mods" / mod).mkdir()
        active = [mod, order.ADDON]
        s = "\n".join(active)
        native = s.encode("mbcs")
        if native.decode("mbcs") == s:
            order.check_native(self.root / "mods", native, active)
        bad = s.encode("utf8") if native != s.encode("utf8") else s.encode("gbk")
        with self.assertRaises(ValueError):
            order.check_native(self.root / "mods", bad, active)

    def test_state_1_0_preserves_original_backup(self):
        state = self.root / store.STATE
        state.parent.mkdir(parents=True)
        value = dict(version="1.0.0", snapshot="previous")
        state.write_bytes(store.data(value))
        self.assertEqual(setup.load_state(self.root), value)
        value["version"] = "2.0.0"
        state.write_bytes(store.data(value))
        with self.assertRaises(ValueError):
            setup.load_state(self.root)

    def test_last_report_has_one_entry_and_no_save_data(self):
        worker.record(self.root, dict(passed=False, reason="test"))
        worker.record(self.root, dict(passed=True))
        report = json.loads((self.root / store.VAULT / "last-start.json").read_bytes())
        self.assertTrue(report["passed"])
        self.assertNotIn("reason", report)
        self.assertEqual(report["version"], setup.VERSION)
