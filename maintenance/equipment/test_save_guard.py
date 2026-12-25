"""Synthetic save-guard fixtures. No installed mods or user files required."""
from pathlib import Path
import os
from unittest.mock import patch
import json
import struct
import tempfile
import unittest

import save_guard


class Location(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name).resolve()
        self.ini = self.root / "mhgurecomp.ini"
        self.roaming = self.root / "Roaming"
        self.roaming.mkdir()
        env = patch.dict(os.environ, {k: v for k,v in os.environ.items() if not k.startswith("MHGU_")}, clear=True)
        env.start()
        self.addCleanup(env.stop)
        folders = patch.object(save_guard, "_roaming", return_value=self.roaming)
        folders.start()
        self.addCleanup(folders.stop)

    def where(self):
        return save_guard.save_location(self.root)

    def test_roaming_first_launch_without_writes(self):
        self.assertEqual(self.where(), self.roaming / "MHGURecomp/save")
        self.assertFalse(self.where().exists())
        self.assertFalse(self.ini.exists())

    def test_game_dir_and_override(self):
        os.environ["MHGU_GAME_DIR"] = "data"
        self.assertEqual(self.where(), self.root / "save")
        self.ini.write_text("[Application]\nSaveLocation=foo", encoding="utf8")
        self.assertEqual(self.where(), self.root / "foo")
        os.environ["MHGU_SAVE_DIR"] = "selected"
        self.assertEqual(self.where(), self.root / "selected")

    def test_normalization_last_and_actions(self):
        config = self.root / "alternate.ini"
        config.write_text("[Application]\nSaveLocation = old\nSave_Loca-tion = other saves ; comment\n"
                          "[Actions.Test]\nSaveLocation=ignored\n", encoding="utf8")
        os.environ["MHGU_CONFIG"] = str(config)
        self.assertEqual(self.where(), self.root / "other saves")

    def test_absolute(self):
        target = self.root.parent / (self.root.name + "-other") / "save"
        self.ini.write_text("SaveLocation = " + str(target) + " # trailing", encoding="utf8")
        self.assertEqual(self.where(), target)
        self.assertFalse(target.exists())

    def test_unknown_lengths_and_missing_config(self):
        self.ini.write_text("SaveLocation=" + "A"*256, encoding="utf8")
        with self.assertRaises(ValueError):
            self.where()
        os.environ["MHGU_CONFIG"] = "other.ini"
        with self.assertRaises(ValueError):
            self.where()

    def test_wrong_mods_root(self):
        os.environ["MHGU_MODS_DIR"] = "alternate"
        with self.assertRaises(ValueError):
            self.where()

    def test_alternate_home(self):
        home = self.root / "home"
        home.mkdir()
        os.environ["MHGU_HOME"] = str(home)
        with self.assertRaises(ValueError):
            self.where()
        os.environ["MHGU_MODS_DIR"] = str(self.root / "mods")
        (home / "mhgurecomp.ini").write_text("SaveLocation=custom", encoding="utf8")
        self.assertEqual(self.where(), home / "custom")

    def test_bad_folder(self):
        for value in ("mods", "No55-backups/subdir", "save_0", ".", "../other", self.root.anchor,
                      r"\\server\share\save", "\\\\?\\" + Path.cwd().anchor + "save", "other:stream", "bad|name"):
            with self.subTest(value=value), self.assertRaises(ValueError):
                os.environ["MHGU_SAVE_DIR"] = value
                self.where()

    def test_file_instead_of_directory(self):
        self.ini.write_text("SaveLocation=mhgurecomp.ini", encoding="utf8")
        with self.assertRaises(ValueError):
            self.where()


class Guard(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name).resolve()
        self.save = self.root / "save"
        self.player = self.save / "save_0" / "mhgu-sdk-0.json"
        self.player.parent.mkdir(parents=True)
        self.weapon = self.root / "weapon.json"
        self.table = self.root / "data/romfs/nativeNX/table/decoData.deco"
        self.table.parent.mkdir(parents=True)
        self.table.write_bytes(struct.pack("<fI", 1, 2) + bytes([2,0,0,0,0,1,0,0,0,0]))
        self.kind = 16
        self.row = {"id": 50111, "levels": [{"slots": 1}, {"slots": 3}]}
        self.box = {"next_id": 4, "equipped": 1,
                    "instances": {"1": {"equipment": 50111, "upgrade": 1, "decorations": [2638, 2639]},
                                  "3": {"native_slot": 0, "fingerprint": 1}}}
        self.link = {"weapon": 1, "backing": 3, "fingerprint": 1}
        self.data = {"equipment_box": self.box, "equipment_sets": {"4": self.link}}
        self.doc = {"slot": 0, "version": 2, "data": self.data}

    def audit(self):
        self.player.write_text(json.dumps(self.doc), encoding="utf8")
        self.weapon.write_text(json.dumps({"weapon": self.kind, "equipments": [self.row]}), encoding="utf8")

        def snapshot():
            return {p: p.read_bytes() for p in self.save.rglob("*") if p.is_file()}

        before = snapshot()
        result = save_guard.check(self.save, [self.weapon])
        self.assertEqual(before, snapshot())
        return result

    def blocked(self, token):
        self.assertIn(token, "".join(self.audit()["blockers"]))

    def test_legacy_and_v2_ignore_backup_copies(self):
        old = {"slot": 2, "version": 1, "data": {
            "inventory": {"instances": {"6": {"weapon": 50111, "upgrade": 1}},
                          "equipped": 6, "sets": {"11": {"instance": 6, "fingerprint": 1}},
                          "slots": [0, 6], "decorations": {"6": [0, 2638, 2639]}},
            "equipment_sets": {}}}
        self.player.with_name("mhgu-sdk-2.json").write_text(json.dumps(old), encoding="utf8")
        self.player.with_suffix(".v1.bak").write_bytes(b"unused")
        other = self.save / "save_0 - old"
        other.mkdir()
        (other / self.player.name).write_bytes(b"unused")
        result = self.audit()
        self.assertFalse(result["blockers"])
        self.assertEqual([r["version"] for r in result["characters"]], [2, 1])
        old["data"]["inventory"]["sets"]["11"]["instance"] = 5
        self.player.with_name("mhgu-sdk-2.json").write_text(json.dumps(old), encoding="utf8")
        self.blocked("配装")

    def test_v3_accessory_bits_and_kind(self):
        self.doc["version"] = 3
        for kind, name, allowed in [(4, "heavy_bowgun", {0, 4, 8, 12, 16, 24}),
                                    (6, "light_bowgun", {0, 2, 4, 8, 10, 12})]:
            self.kind = kind
            self.assertEqual({v for v in range(256) if save_guard.valid_parameters(kind, {name: v})}, allowed)
            for flags in (min(allowed), max(allowed)):
                self.box["instances"]["1"]["parameters"] = {name: flags}
                result = self.audit()
                self.assertFalse(result["blockers"])
                self.assertEqual(result["characters"][0]["version"], 3)
            self.kind = 10 - kind
            self.blocked("武器类别")

    def test_v3_kinsect_bytes_and_bounds(self):
        self.doc["version"] = 3
        self.kind = 13
        insect = [31, 17, 19, 19, 19] + [255] * 17
        self.box["instances"]["1"]["parameters"] = {"kinsect": insect}
        self.assertFalse(self.audit()["blockers"])
        for i, v in [(0, 0), (0, 32), (1, 18), (2, 20), (3, 20), (4, 20), (21, 256), (9, True)]:
            bad = list(insect)
            bad[i] = v
            self.box["instances"]["1"]["parameters"] = {"kinsect": bad}
            self.blocked("武器类别")
        for params in ({"kinsect": insect[:-1]}, {"kinsect": insect, "extra": 0}, {}, 1, "bad"):
            self.box["instances"]["1"]["parameters"] = params
            self.blocked("武器类别")

    def test_compact_wcm1_records(self):
        self.doc["version"] = 3
        self.kind = 100
        item = self.box["instances"]["1"]
        for value in ([1], [0, 1], [0] * 7 + [255], [7, 0, 0]):
            item["parameters"] = {"custom": value}
            self.assertFalse(self.audit()["blockers"])
            self.assertEqual(item["parameters"], {"custom": value})
        for value in ([], [0], [0] * 8, [1] * 9, [True], [256], [-1], 1, "1", [None]):
            item["parameters"] = {"custom": value}
            self.blocked("武器类别")

    def test_wcm1_never_disables_v3_or_native_guards(self):
        import equipment_setup
        self.box["instances"]["1"]["parameters"] = {"custom": [1]}
        self.kind = 100
        self.doc["version"] = 2
        self.blocked("存档版本")
        self.doc["version"] = 3
        for self.kind in (0, 4, 6, 13, 15, True, 65536):
            self.blocked("武器类别")
        self.kind = 100
        self.assertFalse(self.audit()["blockers"])
        with patch.object(save_guard, "save_location", return_value=self.save):
            with self.assertRaisesRegex(ValueError, "V3"):
                equipment_setup.check_saves(self.root, [self.weapon])

    def test_v3_header_cannot_be_downgraded(self):
        self.doc["version"] = 3
        self.blocked("缺少带参数")
        self.kind = 4
        self.box["instances"]["1"]["parameters"] = {"heavy_bowgun": 4}
        self.doc["version"] = 2
        self.blocked("版本不符")
        self.doc["version"] = 3
        self.box["instances"]["3"]["parameters"] = {"light_bowgun": 8}
        self.blocked("原生实例")

    def test_v3_unsupported_legacy_installer_stops(self):
        import equipment_setup
        self.doc["version"] = 3
        self.kind = 4
        self.box["instances"]["1"]["parameters"] = {"heavy_bowgun": 4}
        self.assertFalse(self.audit()["blockers"])
        with patch.object(save_guard, "save_location", return_value=self.save):
            with self.assertRaisesRegex(ValueError, "V3"):
                equipment_setup.check_saves(self.root, [self.weapon])

    def test_missing_weapon(self):
        self.row["id"] += 1
        self.blocked("50111")

    def test_truncated_upgrades(self):
        self.row["levels"].pop()
        self.blocked("Lv2")

    def test_slot_cost_not_just_jewel_count(self):
        self.row["levels"][1]["slots"] = 2
        self.blocked("至少需 3 孔")

    def test_unknown_costs(self):
        self.table.unlink()
        result = self.audit()
        self.assertFalse(result["blockers"])
        self.assertIn("孔耗", "".join(result["warnings"]))
        self.row["levels"][1]["slots"] = 1
        self.blocked("至少需 2 孔")

    def test_padded_single_jewel(self):
        self.box["instances"]["1"].update(upgrade=0, decorations=[0, 0, 2639])
        self.assertFalse(self.audit()["blockers"])

    def test_missing_gear_and_equipped_references(self):
        self.link["arms"] = 2
        self.blocked("第 5 套")
        del self.link["arms"]
        self.box["equipped"] = 3
        self.blocked("穿戴")

    def test_historical_mismatch_is_advisory(self):
        raw = bytearray(5159100)
        struct.pack_into("<3I", raw, 52, 1625208, 2803004, 3980800)
        self.player.with_name("system").write_bytes(raw)
        result = self.audit()
        self.assertFalse(result["blockers"])
        self.assertEqual(result["characters"][0]["stale_sets"], [5])

    def test_unknown_version_and_bad_slot(self):
        self.doc["version"] = 99
        self.assertIn("版本未知", "".join(self.audit()["warnings"]))
        self.doc.update(version=2, slot=1)
        self.blocked("序号")

    def test_extra_set_and_position(self):
        self.data["equipment_sets"] = {"40": {"weapon": 1, "backing": 3, "details": [0]*20}}
        self.assertFalse(self.audit()["blockers"])
        self.box["positions"] = {"2": 5}
        self.blocked("位置")

    def test_duplicate_keys_are_not_silently_discarded(self):
        self.player.write_text('{"version": 2, "version": 1}', encoding="utf8")
        result = save_guard.check(self.save, [])
        self.assertIn("重复", "".join(result["blockers"]))

    def test_card_references_checked(self):
        self.data["guild_card"] = {"equipment": {"weapon": {"equipment": 50512, "upgrade": 0}}}
        self.blocked("公会卡")

    def test_invalid_indices(self):
        self.box["next_id"] = 3
        self.blocked("实例编号")

    def test_no_save(self):
        result = save_guard.check(self.save / "absent", [])
        self.assertTrue(result["warnings"])
        self.assertFalse(result["blockers"])


if __name__ == "__main__":
    unittest.main()
