"""Synthetic path and feature checks, running only under a local temporary directory."""
from pathlib import Path
import json
import gzip
import struct
import tempfile
import unittest
from unittest.mock import patch
import legacy_levels as levels
from preflight import audit, digest, order, log_summary
from archive_layers import compare

ROOT=Path(__file__).resolve().parent


class Tests(unittest.TestCase):
    def setUp(self):
        self.temp=tempfile.TemporaryDirectory(dir=ROOT)
        self.addCleanup(self.temp.cleanup)
        self.mods=Path(self.temp.name)
        self.order=self.mods/'load_order.txt'
        self.base=self.mods/'0-sdk/romfs/nativeNX'
        self.layer=self.mods/'1-武器/romfs/nativeNX'
        self.replace=self.mods/'2-extra/romfs/nativeNX'
        for p in [self.base,self.layer,self.replace]:
            (p/'plugins').mkdir(parents=True)
        runtime=self.base/'plugins/mhgu-sdk.nro'
        runtime.write_bytes(b'mhgu::EquipmentManagerV1\0mhgu::EquipmentEffectV1\0')
        self.rules={'schema':1,'runtimes':{digest(runtime):{'label':'fixture','extended_fields':['upgrade_points']}}}
        self.file=Path('table/equipment/weapon/w17/tonfa.json')
        self.weapon(self.layer,8)
    def weapon(self,path,n,field=None):
        item={'id':4353, 'levels':[{'upgrade_points':[1,2]}]*n}
        if field: item[field]=1
        (path/self.file).parent.mkdir(parents=True,exist_ok=True)
        (path/self.file).write_text(json.dumps({'weapon':17,'equipments':[item]}),encoding='utf-8')
        (path/'plugins/tonfa.nro').write_bytes(b'mhgu::EquipmentEffectV1\0')
    def test_incomplete_compat(self):
        (self.mods/levels.ADDON).mkdir()
        problem = audit(self.mods, self.rules)['blockers']
        self.assertTrue(any('Check load order for' in x for x in problem))

    def test_stale_compat(self):
        # Synthetic layer order with one minimal fixture table, no game assets.
        source = self.mods/'candidate'
        source.write_bytes(b'old')
        key, extra = 'w17/tonfa.json', 'w17/extra.json'
        prefix = 'nativenx/table/equipment/weapon/'
        inventory = {
            prefix+key: [(n, source) for n in [levels.SRC, levels.ADAM, levels.ADDON]],
            prefix+extra: [(levels.ADAM, source)],
            'nativenx/arc/frontier/tonfa.arc':
                [(n, source) for n in [levels.SRC, levels.PAIR, levels.ADAM]],
        }
        plugins = {'tonfa.nro': {'mod': levels.PAIR}}
        with patch.object(levels.arcs, 'EXPECTED', {}), \
                patch.object(levels, 'TABLES', [(key, extra)]), \
                patch.object(levels, 'generate', return_value={key:b'expected'}):
            with self.assertRaisesRegex(ValueError, 'Stale'):
                levels.verify(self.mods, inventory, plugins)
            source.write_bytes(b'expected')
            levels.verify(self.mods, inventory, plugins)
            with self.assertRaisesRegex(ValueError, 'controller'):
                levels.verify(self.mods, inventory, {})
            del inventory[prefix+extra]
            with self.assertRaisesRegex(ValueError, 'load order'):
                levels.verify(self.mods, inventory, plugins)

    def test_old_archive_below_overlay(self):
        inventory = {'nativenx/arc/frontier/magnet_spike.arc':
                     [('old', levels.arcs.DLC_HASH), ('new', 'another-file')]}
        problems = []
        levels.check_combination(inventory, str, problems)
        self.assertEqual(len(problems), 1)

    def test_keep_original_mip_bytes(self):
        # A square 4x4 resource with 3 levels and a padded third level.
        header = b'TEX\0' + bytes(4)
        pixels = bytes(range(96))
        image = (header + struct.pack('<6I', 3 | (4 << 6) | (4 << 19), 0x10701,
                                      len(pixels), 0, 64, 80) + pixels)
        expected = (header + struct.pack('<5I', 2 | (2 << 6) | (2 << 19), 0x10701,
                                         32, 0, 16) + pixels[64:])
        self.assertEqual(levels.arcs.trim_texture(image, limit=2), expected)
        self.assertIs(levels.arcs.trim_texture(image, limit=4), image)
        with self.assertRaises(AssertionError):
            levels.arcs.trim_texture(image[:-1], limit=2)

    def test_require_compat_archive(self):
        with patch.object(levels, 'TABLES', []):
            with self.assertRaisesRegex(ValueError, 'Missing or modified archive'):
                levels.verify(self.mods, {}, {})

    def test_reject_unreviewed_table(self):
        name = levels.TABLES[0][0]
        source = self.mods/levels.SRC/levels.REL/name
        source.parent.mkdir(parents=True)
        source.write_bytes(b'[]')
        with self.assertRaisesRegex(ValueError, 'Unreviewed'):
            levels.generate(self.mods)

    def test_defaults(self):
        (self.mods/'_disabled').mkdir()
        self.assertIn('_disabled',order(self.mods)[1]['disabled'])
        self.assertEqual(audit(self.mods,self.rules)['verdict'],'no_known_conflict')
    def test_menu_gbk(self):
        self.order.write_bytes('# Written by the Mods tab\n# off: 1-武器\n0-sdk\n'.encode('gb18030'))
        result=order(self.mods)[1]
        self.assertEqual(result['disabled'],['1-武器'])
        self.assertEqual(result['appended'],['2-extra'])
    def test_absent_weapon(self):
        self.order.write_text('# Written by the Mods tab\n# off: Adam-新增武器合集\n4-xr-weapons\n',encoding='utf8')
        result=audit(self.mods,self.rules)
        self.assertEqual(result['order']['listed_but_absent'],['4-xr-weapons'])
        self.assertEqual(result['review'],['Enabled weapon folder missing: 4-xr-weapons'])

    def test_log_summary(self):
        sample = (b'[chat] equipment session unavailable\n'
                  b'[forge] [ERROR] equipment-newtype: equipment session unavailable\n'
                  b'[forge] [WARN] Failed parsing equipment manifest weapon/w16/test.json\n'
                  b'[forge] [WARN] Adam weapon hooks: no supported stock controller found\n')
        for name,raw in [('test.log',sample),('test.gz',gzip.compress(sample))]:
            path=self.mods/name
            path.write_bytes(raw)
            self.assertEqual(log_summary(path),{'missing_session':1,'manifest_error':1,'unsupported_adam_controller':1})
            self.assertEqual(audit(self.mods,self.rules)['verdict'],'no_known_conflict')

    def test_manual(self):
        self.order.write_text('0-sdk\n1-武器\n0-sdk\n',encoding='utf-8')
        self.assertEqual(order(self.mods)[1]['active'],['0-sdk','1-武器'])
    def test_overlaid_manifest(self):
        self.weapon(self.replace,5,'legacy_levels')
        r=audit(self.mods,self.rules)
        self.assertEqual(r['verdict'],'blocked')
        self.assertEqual(r['active_plugins']['tonfa.nro']['mod'],'2-extra')
        self.assertTrue(any('8 to 5' in v for v in r['review']))
        self.assertFalse(r['declared_duplicates'])
        self.rules['runtimes'][next(iter(self.rules['runtimes']))]['extended_fields'].append('legacy_levels')
        self.assertEqual(audit(self.mods,self.rules)['verdict'],'review')
    def test_other_field(self):
        self.weapon(self.layer,8,'final_upgrade_price')
        self.assertEqual(audit(self.mods,self.rules)['verdict'],'blocked')
    def test_unknown(self):
        self.assertEqual(audit(self.mods,{'schema':1})['verdict'],'review')
    def test_menu_vs_manager(self):
        (self.layer/'plugins/equipment_newtype.nro').write_bytes(b'mhgu::EquipmentMenuV1\0')
        self.assertIn('EquipmentMenuV1',audit(self.mods,self.rules)['review'][0])
    def test_no55(self):
        self.assertEqual(audit(self.mods,self.rules,require_no55=True)['verdict'],'blocked')
        for x in ('em114_duremudira.nro','frontier_tenrou.nro'):
            (self.layer/'plugins'/x).write_bytes(b'')
        self.assertEqual(audit(self.mods,self.rules,require_no55=True)['verdict'],'no_known_conflict')
    def test_archives(self):
        stats,actual=compare([('game',(8,{1:'a',2:'b'})),('first',(8,{2:'c'})),('last',(8,{2:'b',3:'d'}))])
        self.assertEqual(stats['entries'],3)
        self.assertEqual(actual[2],('c','first'))
        self.assertEqual(actual[3],('d','last'))


if __name__=='__main__':
    unittest.main()
