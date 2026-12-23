"""离线回归。可选环境变量 NO55_TEST_MODS 和 NO55_TEST_ARC 指向已核验的原始包。"""
from copy import deepcopy
import json
import os
from pathlib import Path
import shutil
import struct
from tempfile import TemporaryDirectory
import unittest
import zlib

import adapt
from adapt import arcs, legacy

MODS = os.environ.get('NO55_TEST_MODS')
ARC = os.environ.get('NO55_TEST_ARC')


class Safety(unittest.TestCase):
    def test_duplicate_and_lengths(self):
        with self.assertRaises(ValueError):
            json.loads('{"id":1,"id":2}', object_pairs_hook=adapt.unique)
        src = bytearray(32768)
        struct.pack_into('<4sHHI', src, 0, b'ARC\0', 17, 303, 0)
        arcs.ROW.pack_into(src, 12, b'a', arcs.TEX, 0xffffffff, 0x7fffffff, 32768)
        with self.assertRaises(ValueError):
            adapt.inspect(src)

    def test_update(self):
        previous = {'levels': {'4097': 8, '4353': 8},
                    'identities': {'4097': 'm', '4353': 't'}}
        adapt.check_update(previous, deepcopy(previous))
        for action in ('missing', 'lower', 'different'):
            current = deepcopy(previous)
            if action == 'missing':
                for field in current.values():
                    del field['4353']
            elif action == 'lower':
                current['levels']['4097'] -= 1
            else:
                current['identities']['4097'] = 'other'
            with self.assertRaises(ValueError):
                adapt.check_update(previous, current)

    def test_template_and_slot_protection(self):
        stock = {'id': 4103, 'model': 'local', 'name': '原有', 'details': '校验',
                 'levels': [{'attack': 30, 'slots': 2}]}
        candidate = dict(deepcopy(stock), id=4204, name='追加')
        candidate['levels'][0]['attack'] += 1
        adapt.validate_new([stock, candidate], 16, 4097)
        for key, value in (('slots', 1), ('attack', True), ('attack', 32768)):
            altered = deepcopy(candidate)
            altered['levels'][0][key] = value
            with self.assertRaises(ValueError):
                adapt.validate_new([stock, altered], 16, 4097)

    def test_staging_only(self):
        with TemporaryDirectory() as root:
            mods = Path(root)/'mods'
            mods.mkdir()
            for path in (mods/'test', mods.parent/'save/test', mods.parent):
                with self.assertRaises(ValueError):
                    adapt.build(mods, mods/'not_read', path)


def variant(source, key_index=0, change='pixel'):
    # 仅在内存中改一条压缩流，同时调整后续目录偏移。
    records = list(arcs.directory(source).values())
    _, _, length, _, offset = records[key_index]
    raw = bytearray(arcs.unpack(source, records[key_index]))
    if change == 'pixel':
        raw[-40] ^= 1
    elif change == 'header':
        raw[8] ^= 1
    elif change == 'length':
        raw.extend(b'\0'*500_000)
    payload = zlib.compress(raw, 1)
    buf = bytearray(source[:offset])
    buf.extend(payload)
    buf.extend(memoryview(source)[offset+length:])
    struct.pack_into('<I', buf, 12+80*key_index+68, len(payload))
    for i in range(key_index+1, len(records)):
        struct.pack_into('<I', buf, 12+80*i+76, records[i][4]+len(payload)-length)
    return buf


@unittest.skipUnless(MODS and ARC, '未提供本地实包')
class Release(unittest.TestCase):
    def setUp(self):
        scratch = TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name)
        self.mods = self.root/'mods'
        self.target = self.root/legacy.ADDON
        for key, extra, *_ in legacy.TABLES:
            for folder, path in ((legacy.SRC, key), (legacy.ADAM, key), (legacy.ADAM, extra)):
                rel = Path(folder)/legacy.REL/path
                (self.mods/rel).parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(Path(MODS)/rel, self.mods/rel)
        self.path = self.mods/legacy.ADAM/legacy.REL/legacy.TABLES[0][0]
        self.stock = json.loads(self.path.read_bytes())

    def write(self, data):
        self.path.write_text(json.dumps(data, ensure_ascii=False), encoding='utf8')

    def test_stock(self):
        result = adapt.build(self.mods, Path(ARC), self.target)
        self.assertTrue(result['known'])
        self.assertEqual(len(result['files']), 8)
        self.assertEqual(len(result['levels']), 115)
        self.assertEqual({result['levels'][i] for i in ('4097', '4353')}, {8})
        for key, digest in arcs.EXPECTED.items():
            self.assertEqual(arcs.sha(self.target/adapt.NX/key), digest)
        for key, raw in legacy.generate(self.mods).items():
            self.assertEqual((self.target/legacy.REL/key).read_bytes(), raw)

    def test_new_model_alias_and_pixel_update(self):
        previous = adapt.summary(self.mods)
        row = next(r for r in self.stock['equipments'] if r['id'] == 4176)
        row['levels'][0]['attack'] += 1
        alias = dict(deepcopy(row), id=4204, name='新派生')
        self.stock['equipments'].append(alias)
        self.write(self.stock)
        # 故意留下错误旧配置，确保只读取本次源文件。
        stale = self.mods/legacy.ADDON/legacy.REL/legacy.TABLES[0][0]
        stale.parent.mkdir(parents=True)
        stale.write_bytes(b'{}')
        newer = self.root/'updated.arc'
        newer.write_bytes(variant(Path(ARC).read_bytes()))
        actual = adapt.build(self.mods, newer, self.target)
        self.assertFalse(actual['known'])
        adapt.check_update(previous, actual)
        data = json.loads((self.target/legacy.REL/legacy.TABLES[0][0]).read_bytes())
        updated = {r['id']: r for r in data['equipments']}
        self.assertEqual(updated[4176]['levels'], row['levels'])
        self.assertEqual(updated[4176]['archive'], updated[4204]['archive'])
        self.assertNotEqual(arcs.sha(self.target/adapt.NX/arcs.COMMON), arcs.EXPECTED[arcs.COMMON.as_posix()])
        with self.assertRaises(ValueError):
            adapt.check_update(actual, previous)

    def test_reject_invalid_tables_before_write(self):
        for change in ('missing','levels','model','duplicates','recipe','slots','overflow','wrong_kind'):
            with self.subTest(change=change):
                data = deepcopy(self.stock)
                rows = data['equipments']
                row = next(x for x in rows if x['id'] == 4103)
                if change == 'missing':
                    rows.pop()
                elif change == 'levels':
                    row['levels'].pop()
                elif change == 'model':
                    row['model'] = 'unexpected'
                elif change == 'duplicates':
                    rows.append(row)
                elif change == 'recipe':
                    row['forge_recipe']['materials'][0][1] += 1
                elif change == 'slots':
                    row['levels'][0]['slots'] = 3 - row['levels'][0]['slots']
                elif change == 'overflow':
                    row['levels'][0]['attack'] = 0x10000
                else:
                    data['weapon'] = 17
                self.write(data)
                with self.assertRaises(ValueError):
                    adapt.build(self.mods, Path(ARC), self.target)
                self.assertFalse(self.target.exists())

    def test_recompressed_and_reject_header_or_bomb(self):
        source = Path(ARC).read_bytes()
        self.assertEqual(len(adapt.inspect(variant(source, change='compress'))), 303)
        for change in ('header', 'length'):
            with self.assertRaises(ValueError):
                adapt.inspect(variant(source, change=change))
        forged = self.root/'bad.arc'
        forged.write_bytes(variant(source, key_index=2))
        with self.assertRaises(ValueError):
            adapt.build(self.mods, forged, self.target)
        self.assertFalse(self.target.exists())

    def test_reject_wrong_backup(self):
        active = self.mods/legacy.ADAM/adapt.NX/arcs.COMMON
        active.parent.mkdir(parents=True)
        active.write_bytes(b'new')
        with self.assertRaises(ValueError):
            adapt.build(self.mods, Path(ARC), self.target)
        self.assertFalse(self.target.exists())


if __name__ == '__main__':
    unittest.main()
