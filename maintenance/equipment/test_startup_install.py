"""Only temporary, inert payloads are used here. No game is launched."""
from codecs import BOM_UTF8
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

if os.name == "nt":
    import startup_install as si


@unittest.skipUnless(os.name == "nt", "Windows loader")
class Registration(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.root = Path(work.name) / "测试 游戏"
        self.base = self.root / "engine_modules"
        self.base.mkdir(parents=True)
        self.folder = self.base / si.ID
        self.lst = self.base / "enabled.txt"
        self.src = Path(work.name) / "payload"
        self.src.mkdir()
        self.args = self.root, self.src
        for name in si.FILES:
            (self.src / name).write_bytes(name.encode())
        env = patch.dict(os.environ, MHGU_ENGINE_MODULES_DIR="")
        env.start()
        self.addCleanup(env.stop)

    def test_first_install(self):
        self.base.rmdir()
        si.verify(*self.args)
        self.assertFalse(list(self.root.iterdir()))
        si.enable(*self.args)
        self.assertTrue((self.root / si.ABSENT).is_file())
        self.assertEqual(self.lst.read_bytes(), si.ENTRY + b"\r\n")
        si.enable(*self.args)
        self.assertEqual(self.lst.read_bytes(), si.ENTRY + b"\r\n")
        si.disable(*self.args)
        si.disable(*self.args)
        self.assertFalse(self.lst.exists())
        self.assertEqual(sorted(p.name for p in self.folder.iterdir()), sorted(si.FILES))

    def test_preserve_text(self):
        original = BOM_UTF8 + b" # No55Equipment\r\nFSR4\r\n# \x81\xff"
        self.lst.write_bytes(original)
        si.enable(*self.args)
        self.assertEqual(self.lst.read_bytes(), original + b"\r\n" + si.ENTRY + b"\r\n")
        si.disable(*self.args)
        self.assertEqual(self.lst.read_bytes(), original)
        self.assertEqual((self.root / si.BACKUP).read_bytes(), original)
        si.enable(*self.args)
        later = b"\r\nSky\r\n"
        self.lst.write_bytes(self.lst.read_bytes()+later)
        si.disable(*self.args)
        self.assertEqual(self.lst.read_bytes(), original + b"\r\n" + later)
        self.assertEqual((self.root / si.BACKUP).read_bytes(), original)

    def test_duplicate_and_space(self):
        self.lst.write_bytes(BOM_UTF8 + b"\t No55Equipment \n# No55Equipment\nSky\nNo55Equipment\n")
        si.enable(*self.args)
        si.disable(*self.args)
        self.assertEqual(self.lst.read_bytes(), BOM_UTF8 + b"# No55Equipment\nSky\n")

    def test_limit_and_comments(self):
        raw = b"".join(b"mod%d\n" % n for n in range(31)) + b"mod0\n #mod31\n"
        self.lst.write_bytes(raw + b"mod31\n")
        with self.assertRaisesRegex(ValueError, "32"):
            si.enable(*self.args)
        self.assertFalse(self.folder.exists())
        self.lst.write_bytes(raw)
        si.enable(*self.args)
        self.assertEqual(self.lst.read_bytes(), raw + si.ENTRY + b"\n")

    def test_do_not_replace(self):
        self.folder.mkdir()
        for name in (*si.FILES, "external"):
            with self.subTest(name=name):
                other = self.folder / name
                other.write_bytes(b"unknown")
                with self.assertRaises(ValueError):
                    si.enable(*self.args)
                self.assertEqual(other.read_bytes(), b"unknown")
                self.assertFalse(self.lst.exists())
                other.unlink()

    def test_interrupted_then_retry(self):
        self.folder.mkdir()
        first = self.folder / si.FILES[0]
        first.write_bytes((self.src / first.name).read_bytes())
        self.lst.write_bytes(b"Other\n")

        def fail_listing(path, source):
            if path == self.lst:
                raise PermissionError()
            real(path, source)

        real = si.write
        with patch.object(si, "write", side_effect=fail_listing), self.assertRaises(ValueError):
            si.enable(*self.args)
        self.assertEqual(list(self.folder.iterdir()), [first])
        self.assertEqual(self.lst.read_bytes(), b"Other\n")
        si.enable(*self.args)
        self.assertEqual(self.lst.read_bytes(), b"Other\nNo55Equipment\n")

    def test_invalid_or_redirected(self):
        for raw in (b"no55Equipment\n", b"#\0", b"#\x1a", b"x"*300):
            self.lst.write_bytes(raw)
            with self.assertRaises(ValueError):
                si.enable(*self.args)
        self.lst.write_bytes(b"")
        with patch.dict(os.environ, MHGU_ENGINE_MODULES_DIR="other"), self.assertRaises(ValueError):
            si.verify(*self.args)
        self.assertFalse(self.folder.exists())
