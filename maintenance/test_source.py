"""Local refresh must protect edits, including a second run before committing."""
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import source


class DocumentLinksTests(unittest.TestCase):
    doc = "plugins/em/docs/build.md"
    tracked = {"tools/build.py", "plugins/maps/README.md"}
    pin = "9" * 40

    def rewrite(self, source_data, publish):
        return source.document_links(source_data, self.pin, self.tracked, publish=publish)

    def test_publish_and_restore_only_upstream_links(self):
        markdown = ("[构建](../../../tools/build.py) [地图](../../maps/README.md#地图)\n"
                    "[本地](../mine.md) [外部](https://example.invalid/a)\n").encode()
        source_data = {self.doc: markdown, "plugins/em/mine.md": b"# Hello\n",
                       "code.rs": b"// [tool](./tools/build.py)\n"}
        public = self.rewrite(source_data, True)
        self.assertIn(f"/blob/{self.pin}/tools/build.py".encode(), public[self.doc])
        self.assertIn("/maps/README.md#地图".encode(), public[self.doc])
        self.assertEqual(public[self.doc].count(b"<!--no55-base-->"), 2)
        self.assertIn(b"](../mine.md)", public[self.doc])
        self.assertEqual(source_data["code.rs"], public["code.rs"])
        self.assertEqual(source_data[self.doc], markdown)
        self.assertEqual(public, self.rewrite(public, True))
        self.assertEqual(source_data, self.rewrite(public, False))

    def test_foreign_and_stale_pins_are_rejected(self):
        public = self.rewrite({self.doc: b"[x](../../../tools/build.py)\n"}, True)
        for token in (b"9" * 40, b"super-wzk", b"tools/build.py"):
            with self.assertRaisesRegex(ValueError, "document link"):
                self.rewrite({self.doc: public[self.doc].replace(token, b"stale")}, False)

    def test_ordinary_absolute_link_is_never_rewritten(self):
        data = {self.doc: f"[x](https://github.com/super-wzk/mhgu-mods/blob/{self.pin}/tools/build.py)\n".encode()}
        self.assertEqual(data, self.rewrite(data, False))


class RefreshTests(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.root = Path(work.name).resolve()
        self.files = {"release.json": b'{"version": "old"}\n', "plugins/unit.rs": b"fn old() {}\n"}
        for obj in (patch.object(source, "ROOT", self.root),
                    patch.object(source, "expected", return_value=set(self.files))):
            obj.start()
            self.addCleanup(obj.stop)
        source.git(self.root, "init", "-q", "--template=")
        source.stage(self.root, self.files)
        source.git(self.root, "-c", "user.name=Test", "-c", "user.email=local@example.invalid",
                   "commit", "-qm", "initial")
        self.plan = {"release.json": b'{"version": "new"}\n', "plugins/unit.rs": b"fn new() {}\n"}

    def snapshot(self):
        return {name: (self.root / name).read_bytes() for name in self.files}

    def test_retry_without_commit(self):
        self.assertEqual(source.refresh_files({}, self.plan), 2)
        with patch.object(source, "put", side_effect=AssertionError("unexpected write")):
            self.assertEqual(source.refresh_files({}, self.plan), 0)
        self.assertEqual(self.snapshot(), self.plan)

    def test_unexpected_file_is_detected_first(self):
        source.put(self.root, "notes.md", b"Review first")
        with self.assertRaisesRegex(ValueError, "notes.md"):
            source.refresh_files({}, self.plan)
        self.assertEqual(self.snapshot(), self.files)

    def test_broken_release_does_not_touch_sources(self):
        with self.assertRaises(ValueError):
            source.refresh_files({}, {**self.plan, "release.json": b"{"})
        self.assertEqual(self.snapshot(), self.files)

    def test_private_input_rejected_before_any_write(self):
        invalid = b"// " + b"Z:" + b"/private/file.rs"
        with self.assertRaisesRegex(ValueError, "Local path"):
            source.refresh_files({}, {**self.plan, "plugins/unit.rs": invalid})
        self.assertEqual(self.snapshot(), self.files)

    def test_local_edit_names_the_file(self):
        source.put(self.root, "plugins/unit.rs", b"// pending\n")
        original = self.snapshot()
        with self.assertRaisesRegex(ValueError, "plugins/unit.rs"):
            source.refresh_files({}, self.plan)
        self.assertEqual(self.snapshot(), original)

    def test_windows_checkout_accepts_crlf_and_rejects_edits(self):
        path = self.root / "plugins/unit.rs"
        path.unlink()  # Recreate this temporary file using Git for Windows defaults.
        source.git(self.root, "-c", "core.autocrlf=true", "checkout-index", "-u", "plugins/unit.rs")
        self.assertEqual(path.read_bytes(), b"fn old() {}\r\n")
        source.check_checkout(self.root)
        self.assertEqual(source.load(self.root, "plugins/unit.rs"), self.files["plugins/unit.rs"])
        path.write_bytes(b"fn edit() {}\r\n")
        with self.assertRaisesRegex(ValueError, "Commit the reviewed tree"):
            source.check_checkout(self.root)
        source.stage(self.root, self.plan)
        with self.assertRaisesRegex(ValueError, "Commit the reviewed tree"):
            source.check_checkout(self.root)

    def test_staged_change_is_preserved(self):
        source.stage(self.root, {"release.json": b"{}\n"})
        before = self.snapshot()
        with self.assertRaisesRegex(ValueError, "release.json"):
            source.refresh_files({}, self.plan)
        self.assertEqual(self.snapshot(), before)
        self.assertEqual(source.git(self.root, "show", ":release.json"), b"{}\n")


if __name__ == "__main__":
    unittest.main()
