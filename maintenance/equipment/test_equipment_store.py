"""Exercise equipment transactions with disposable files, including a real child-process exit."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch
import zipfile

if os.name == 'nt':
    import equipment_store as store


def interrupted_child(root, token, stop):
    # Bypass Python cleanup in THIS child, like a crash after an atomic file
    # replacement. The parent validates the on-disk journal with a new Store.
    path = root/'interruption.json'
    before, after = json.loads(path.read_bytes())
    with store.exclusive(root):
        def interrupt(target):
            if target == root/stop:
                os._exit(91)
        store.Store(root).commit(token, before, after, lambda: None, interrupt)


@unittest.skipUnless(os.name == 'nt', 'The installer uses Windows file locks')
class Transactions(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()
        self.db = store.Store(self.root)
        self.old = b'# test\r\n' + '原模组'.encode('gb18030') + b'\r\n'
        self.raw = self.put(store.RAW, b'archived-original')
        self.order = self.put(store.ORDER, self.old)
        self.save = self.put('save/save_0/system', b'previous progress')
        self.other = self.put('mods/other/mod.bin', b'untouched')

    def put(self, rel, payload):
        path = self.root/rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(payload)
        return path

    def prepare(self, revision='A'):
        token = self.db.new()
        before = self.db.current()
        after = dict(before)
        after[store.RAW.as_posix()] = None
        for part in store.MEMBERS:
            after[(store.LAYER/part).as_posix()] = self.db.keep((revision + str(part)).encode())
        after[store.ORDER.as_posix()] = self.db.keep(self.old + b'layer\r\n')
        after[store.STATE.as_posix()] = self.db.keep(store.data({'snapshot': token}))
        return token, before, after

    def check(self, expected):
        self.assertEqual(self.db.current(), expected)
        self.assertFalse(self.db.pending.exists())
        self.assertEqual(self.other.read_bytes(), b'untouched')

    def test_invalid_digests_cannot_delete_a_file(self):
        token, before, after = self.prepare()
        for key in ("", 0, False, [], "not-a-digest"):
            after[store.ORDER.as_posix()] = key
            with self.assertRaises(ValueError):
                self.db.commit(token, before, after, lambda: None)
            self.check(before)

    def test_install_backups_and_undo_preserve_new_game_progress(self):
        self.put('save/save_1/mhgu-sdk-0.json', b'{}')
        token, before, after = self.prepare()
        job = self.db.folder(token)
        self.assertEqual(store.snapshot_save(self.root/'save', job), store.tree(self.root/'save'))
        with zipfile.ZipFile(job/'存档备份.zip') as backup:
            self.assertEqual(backup.read('save/save_0/system'), b'previous progress')
            self.assertEqual(backup.read('save/save_1/mhgu-sdk-0.json'), b'{}')
        log = []
        self.db.commit(token, before, after, lambda: self.assertEqual(self.db.current(), after), log.append)
        self.assertEqual(log, [self.root/rel for rel in store.TARGETS])
        self.check(after)
        self.assertFalse(self.raw.exists())
        self.assertEqual(self.db.object(before[store.ORDER.as_posix()]).read_bytes(), self.old)
        self.assertEqual(self.db.keep(self.old), before[store.ORDER.as_posix()])
        self.save.write_bytes(b'new progress')
        undo = self.db.undo(token, lambda: None)
        self.assertEqual(self.db.record(undo)['before'], after)
        self.check(before)
        self.assertEqual(self.order.read_bytes(), self.old)
        self.assertEqual(self.raw.read_bytes(), b'archived-original')
        self.assertFalse((self.root/store.LAYER).exists())
        self.assertEqual(self.save.read_bytes(), b'new progress')

    def test_custom_save_location_skips_unrelated_folders_and_root_files(self):
        custom = self.root/'custom'
        allowed = ['save_12/角色/slot.bin', 'save_1/system', 'mhgu-sdk-0.json',
                   'mhgu-sdk-12.json', 'system', 'system_backup']
        ignored = ['Documents/personal.txt', 'system.bak', 'save_1-old/system',
                   'save_N/system', 'misc/mhgu-sdk-0.json', 'mhgu-sdk-test.json']
        for name in allowed + ignored:
            self.put(custom/name, name.encode())
        job = self.db.folder(self.db.new())
        index = store.snapshot_save(custom, job)
        self.assertEqual(set(index), set(allowed))
        with zipfile.ZipFile(job/'存档备份.zip') as backup:
            self.assertEqual(set(backup.namelist()), {'save/'+x for x in allowed})
            for name in allowed:
                self.assertEqual(backup.read('save/'+name), name.encode())
        self.assertEqual(self.save.read_bytes(), b'previous progress')

    def test_empty_save_location_does_not_create_zip(self):
        job = self.db.folder(self.db.new())
        self.put('custom/Documents/unrelated.txt', b'skip')
        self.assertEqual(store.snapshot_save(self.root/'custom', job), {})
        self.assertFalse((job/'存档备份.zip').exists())

    def test_save_changed_while_snapshotting(self):
        job = self.db.folder(self.db.new())
        original = zipfile.ZipFile.write
        before = self.db.current()

        def changed(archive, source, name):
            self.save.write_bytes(b'changed during backup')
            original(archive, source, name)

        with patch.object(zipfile.ZipFile, 'write', changed), self.assertRaises(ValueError):
            store.snapshot_save(self.root/'save', job)
        self.assertEqual(self.save.read_bytes(), b'changed during backup')
        self.check(before)

    def test_update_then_undo_and_remove_initially_absent_list(self):
        self.order.unlink()
        first, before, installed = self.prepare()
        self.db.commit(first, before, installed, lambda: None)
        second, previous, updated = self.prepare('B')
        self.db.commit(second, previous, updated, lambda: None)
        self.check(updated)
        self.db.undo(second, lambda: None)
        self.check(installed)
        note = self.put(store.LAYER/'user.txt', b'personal')
        self.db.undo(first, lambda: None)
        self.check(before)
        self.assertFalse(self.order.exists())
        self.assertEqual(note.read_bytes(), b'personal')

    def test_exception_at_each_replacement(self):
        for step in store.TARGETS:
            with self.subTest(step=step):
                def progress(path):
                    if path == self.root/step:
                        raise OSError('injected interruption')
                args = self.prepare()
                with self.assertRaisesRegex(OSError, 'injected'):
                    self.db.commit(*args, lambda: None, progress)
                self.check(args[1])

    def test_rename_error_removes_temp_file(self):
        args = self.prepare()
        actual_replace = os.replace
        target = self.root/store.LAYER/store.MEMBERS[0]

        def replace(src, dst):
            if dst == target:
                raise PermissionError('injected sharing violation')
            actual_replace(src, dst)

        with patch.object(os, 'replace', replace), self.assertRaises(PermissionError):
            self.db.commit(*args, lambda: None)
        self.check(args[1])
        self.assertFalse((self.root/store.LAYER).exists())

    def test_verification_failure_during_install_and_undo(self):
        def fail():
            raise KeyboardInterrupt
        args = self.prepare()
        with self.assertRaises(KeyboardInterrupt):
            self.db.commit(*args, fail)
        self.check(args[1])
        token, before, after = self.prepare()
        self.db.commit(token, before, after, lambda: None)
        with self.assertRaises(KeyboardInterrupt):
            self.db.undo(token, fail)
        self.check(after)

    def crash(self, step):
        token, before, after = self.prepare()
        self.put('interruption.json', store.data([before, after]))
        child = ('import sys; from pathlib import Path; sys.path.insert(0,sys.argv[1]); '
                 'from test_equipment_store import interrupted_child; '
                 'interrupted_child(Path(sys.argv[2]),sys.argv[3],Path(sys.argv[4]))')
        proc = subprocess.run(
            [sys.executable, '-I', '-B', '-c', child, Path(__file__).resolve().parent,
             self.root, token, step], cwd=self.root, capture_output=True,
            creationflags=subprocess.CREATE_NO_WINDOW, timeout=20)
        self.assertEqual(proc.returncode, 91, proc.stderr)
        self.assertTrue(self.db.pending.exists())
        return token, before, after

    def test_process_loss_then_recover_exactly_once(self):
        for step in (store.RAW, store.LAYER/store.MEMBERS[4], store.STATE):
            with self.subTest(step=step):
                token, before, _ = self.crash(step)
                with store.exclusive(self.root):
                    restart = store.Store(self.root)
                    self.assertEqual(restart.recover(), token)
                    self.assertIsNone(restart.recover())
                self.check(before)

    def test_edit_during_verification_is_not_success(self):
        token, before, after = self.prepare()
        external = b'external edit after the file switch'
        with self.assertRaises(ValueError):
            self.db.commit(token, before, after, lambda: self.order.write_bytes(external))
        self.assertEqual(self.order.read_bytes(), external)
        self.assertTrue(self.db.pending.exists())
        self.order.write_bytes(self.db.object(after[store.ORDER.as_posix()]).read_bytes())
        self.assertEqual(self.db.recover(), token)
        self.check(before)

    def test_snapshot_record_cannot_be_reused(self):
        token, before, after = self.prepare()
        self.db.commit(token, before, after, lambda: None)
        original = self.db.record(token)
        with self.assertRaises(ValueError):
            self.db.commit(token, after, before, lambda: None)
        self.assertEqual(self.db.record(token), original)
        self.check(after)

    def test_unknown_transaction_target_rejected_before_backup(self):
        token, before, after = self.prepare()
        after['save/save_0/system'] = None
        with self.assertRaises(ValueError):
            self.db.commit(token, before, after, lambda: None)
        self.assertEqual(self.save.read_bytes(), b'previous progress')
        self.assertFalse((self.db.folder(token)/'record.json').exists())
        self.check(before)

    def test_foreign_edits_protect_commit_and_undo(self):
        args = self.prepare()
        self.order.write_bytes(b'user')
        with self.assertRaises(ValueError):
            self.db.commit(*args, lambda: None)
        self.assertEqual(self.order.read_bytes(), b'user')
        updated = self.prepare()
        self.db.commit(*updated, lambda: None)
        self.order.write_bytes(b'other program')
        snapshot = self.db.current()
        with self.assertRaises(ValueError):
            self.db.undo(updated[0], lambda: None)
        self.check(snapshot)

    def test_recovery_never_overwrites_foreign_edit(self):
        token, before, _ = self.crash(store.ORDER)
        planned = self.order.read_bytes()
        self.order.write_bytes(b'external edit')
        interrupted = self.db.current()
        with self.assertRaises(ValueError):
            self.db.recover()
        self.assertTrue(self.db.pending.exists())
        self.assertEqual(self.db.current(), interrupted)
        self.order.write_bytes(planned)
        self.assertEqual(self.db.recover(), token)
        self.check(before)

    def test_corrupt_backup_fails_before_undo_writes(self):
        token, before, after = self.prepare()
        self.db.commit(token, before, after, lambda: None)
        self.db.object(before[store.RAW.as_posix()]).write_bytes(b'corrupt')
        with self.assertRaises(ValueError):
            self.db.undo(token, lambda: None)
        self.check(after)

    def test_hardlinked_target_and_invalid_identifiers(self):
        os.link(self.order, self.root/'sibling.txt')
        for call in (self.db.current, lambda: self.db.object('../save'), lambda: self.db.folder('../save')):
            with self.assertRaises(ValueError):
                call()
        self.assertEqual(self.order.read_bytes(), self.old)

    def test_reentry_and_lock_release(self):
        with self.assertRaises(KeyboardInterrupt):
            with store.exclusive(self.root):
                with self.assertRaises(ValueError):
                    with store.exclusive(self.root):
                        self.fail('second writer acquired the lock')
                with store.exclusive(self.root/'another'):
                    pass
                raise KeyboardInterrupt
        with store.exclusive(self.root):
            self.assertTrue(self.raw.is_file())


if __name__ == '__main__':
    unittest.main()
