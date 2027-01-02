import json
from pathlib import Path
import tempfile
import unittest
import zlib
from struct import pack

from readiness import SHARED, SPECIFIC, SCOPE, audit, digest, template, unique


def fixture(path, number):
    # One opaque synthetic pixel for file-integrity tests. No game data.
    def chunk(name, payload):
        return pack(">I", len(payload)) + name + payload + pack(">I", zlib.crc32(name + payload))
    rgb = bytes([0, number, 64, 128])
    path.write_bytes(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", pack(">IIBBBBB", 1, 1, 8, 2, 0, 0, 0))
                     + chunk(b"IDAT", zlib.compress(rgb)) + chunk(b"IEND", b""))
    return {"media": path.name, "sha256": digest(path), "note": "test", "action": "fixture"}


class Records(unittest.TestCase):
    def setUp(self):
        self.scratch = tempfile.TemporaryDirectory()
        self.addCleanup(self.scratch.cleanup)
        self.root = Path(self.scratch.name).resolve()
        self.doc = template()
        self.item = self.doc["items"]["16714"]
        self.ref = self.doc["types"]["W14"]
        self.ref.update(build="test", controller="test", style="test", model="test", review="test")
        for i, key in enumerate(SHARED + SPECIFIC["W14"]):
            self.ref["shots"][key] = fixture(self.root / f"model_{i}.png", i)
        self.item.update(reference="W14", decision="reviewed")
        for i, key in enumerate(SHARED + SPECIFIC["W14"]):
            self.item["observed"][key] = fixture(self.root / f"current_{i}.png", 100 + i)

    def check(self):
        return audit(self.doc, self.root)["16714"]

    def test_families(self):
        self.assertEqual(len(SCOPE), 12)
        self.assertEqual(len(template()["items"]), 22)
        self.assertEqual(len(set(sum(SCOPE.values(), ()))), 22)
        self.assertEqual(set(SPECIFIC), set(SCOPE))
        self.assertNotIn("16749", template()["items"])

    def test_clean_and_independent(self):
        self.assertFalse(self.check())
        self.assertTrue(audit(self.doc, self.root)["16754"])

    def test_same_shot_on_other_item(self):
        self.doc["items"]["16754"] = self.item.copy()
        results = audit(self.doc, self.root)
        for wid in ("16714", "16754"):
            self.assertIn("item.stowed_side", results[wid])

    def test_copy_of_reference_is_not_observation(self):
        self.item["observed"]["restowed"] = self.ref["shots"]["stowed_rear"]
        self.assertIn("stowed_rear", self.check())
        self.assertIn("item.restowed", self.check())

    def test_real_weapon_motion_required(self):
        del self.item["observed"]["direct_draw_axe"]
        del self.item["observed"]["grip_path"]
        self.assertIn("item.direct_draw_axe", self.check())
        self.assertIn("item.grip_path", self.check())

    def test_incomplete_inventory(self):
        del self.doc["items"]["16754"]
        with self.assertRaises(ValueError):
            self.check()

    def test_missing_second_draw(self):
        del self.item["observed"]["redraw"]
        self.assertIn("item.redraw", self.check())

    def test_forged_file(self):
        rec = self.ref["shots"]["axe"]
        (self.root / rec["media"]).write_bytes(b"not a capture")
        rec["sha256"] = digest(self.root / rec["media"])
        self.assertIn("axe", self.check())

    def test_same_clip_must_identify_frames(self):
        rec = self.ref["shots"]["sword"]
        self.ref["shots"]["axe"] = dict(rec, frame=7)
        self.assertIn("axe", self.check())

    def test_defense_is_not_transform(self):
        self.ref["shots"]["insertion"] = {"action": "guard", "note": "missed"}
        self.assertIn("insertion", self.check())

    def test_digest(self):
        self.ref["shots"]["restowed"]["sha256"] = "0" * 64
        self.assertIn("restowed", self.check())

    def test_unknown_family(self):
        self.item["reference"] = "W16"
        self.assertIn("reference", self.check())

    def test_relative_only(self):
        self.ref["shots"]["opening"]["media"] = "../outside.png"
        self.assertIn("opening", self.check())

    def test_retired(self):
        self.item["decision"] = "hold"
        self.assertIn("item.review", self.check())

    def test_duplicate_key(self):
        with self.assertRaises(ValueError):
            json.loads('{"shots":{}, "shots":{}}', object_pairs_hook=unique)


if __name__ == "__main__":
    unittest.main()
