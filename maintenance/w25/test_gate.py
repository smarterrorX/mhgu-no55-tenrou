"""Regression fixtures for the archive family policy. No game files."""
import copy
from hashlib import sha256
import io
import unittest
import zipfile

import gate


def h(s):
    return sha256(str(s).encode()).hexdigest()


class Bundles(unittest.TestCase):
    def setUp(self):
        m = {gate.model(i): h(i) for i in gate.WEAPONS}
        for i in range(133):
            m[f"data/{i}.dat"] = h(i)
        self.base = {}
        self.pair = {}
        for edition in gate.ED:
            self.base[edition] = {"edition": edition, "targets": dict(m)}
            self.base[edition]["targets"][gate.INDEX] = h("index " + edition)
            self.base[edition]["targets"][gate.DOC] = h(edition)
            self.pair[edition] = copy.copy(self.base[edition]["targets"])
        self.approvals = {}

    def approve(self, *ids):
        for i in ids:
            a = h(f"model {i}")
            self.approvals[str(i)] = dict(arc=a, matched=99, eligible=100,
                                          proofs={k: h(f"{k}{i}") for k in gate.CHECKS})
            for p in self.pair.values():
                p[gate.model(i)] = a

    def result(self):
        return gate.check(self.base, self.pair, self.approvals)

    def test_unchanged(self):
        self.assertEqual(len(self.result()["retained"]), 34)

    def test_pair_passes(self):
        self.approve(16716, 16756)
        self.assertEqual(self.result()["declared_families"], ["W16"])

    def test_completed_partner_is_not_replaced(self):
        self.approve(16709, 16742)
        self.assertEqual(self.result()["changed"], [16709, 16742])
        for i in (16749, 16702):
            self.assertIn(i, self.result()["retained"])

    def test_half_pair(self):
        self.approve(16714)
        self.assertRaisesRegex(ValueError, "incomplete family", self.result)

    def test_unchanged_old_items(self):
        for i in gate.RETAIN:
            with self.subTest(i=i):
                self.setUp()
                self.approve(i)
                self.assertRaisesRegex(ValueError, "retained", self.result)

    def test_stale_arc(self):
        self.approve(16709)
        self.approvals["16709"]["arc"] = h("old")
        self.assertRaisesRegex(ValueError, "final ARC", self.result)

    def test_missing_proof(self):
        self.approve(16709)
        del self.approvals["16709"]["proofs"]["remote_party"]
        self.assertRaisesRegex(ValueError, "evidence", self.result)

    def test_duplicate_reference(self):
        self.approve(16716, 16756)
        a, b = (self.approvals[str(i)]["proofs"] for i in (16716, 16756))
        b["grip"] = a["grip"]
        self.assertRaisesRegex(ValueError, "duplicated evidence", self.result)

    def test_truthy_is_not_a_count(self):
        self.approve(16709)
        for good, n in [(True, 1), (0, 0), (98, 100), (9899, 10000), (101, 100), (99., 100)]:
            self.approvals["16709"].update(matched=good, eligible=n)
            self.assertRaisesRegex(ValueError, "damage", self.result)

    def test_extra_asset(self):
        self.pair["XR"]["pending.arc"] = h("unfinished")
        self.assertRaisesRegex(ValueError, "inventory", self.result)

    def test_cross_edition(self):
        self.pair["XR"][gate.INDEX] = self.pair["Standard"][gate.INDEX]
        self.assertRaisesRegex(ValueError, "non-appearance", self.result)

    def test_different_art(self):
        self.pair["Standard"][gate.model(16709)] = h("different")
        self.assertRaisesRegex(ValueError, "edition mismatch", self.result)

    def test_incorrect_approval(self):
        self.approvals["16756"] = {}
        self.assertRaisesRegex(ValueError, "scope", self.result)

    def test_file_names(self):
        for name in ["../No55.md", "NO55.md", "tree/../file", "a:b", "trailing."]:
            b = io.BytesIO()
            with zipfile.ZipFile(b, "w") as z:
                z.writestr(gate.MOD + "No55.md", "v")
                z.writestr(gate.MOD + name, "v")
            self.assertRaises(ValueError, gate.inventory, b)

    def test_backslash_on_disk(self):
        b = io.BytesIO()
        with zipfile.ZipFile(b, "w") as z:
            z.writestr(gate.MOD + "a/b", "")
        # The Windows zip writer converts local separators before writing.
        original = io.BytesIO(b.getvalue().replace(b"a/b", b"a\\b"))
        self.assertRaises(ValueError, gate.inventory, original)


if __name__ == "__main__":
    unittest.main()
