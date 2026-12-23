"""No installed game or save is used."""
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import installer_order as order
from installer_order import ADDON, ADAM, PAIR, SRC, MARK, REQUIRED, plan, manifests


class LoadOrder(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.mods = self.root/'mods'
        self.listing = self.mods/'load_order.txt'
        self.addon = self.root/'candidate'
        self.names = ['forge', *REQUIRED, 'extra', '_unused']
        for name in self.names:
            (self.mods/name).mkdir(parents=True)

        (self.mods/'forge/exefs').mkdir()
        (self.mods/'forge/exefs/subsdk9').write_bytes(b'test')

    def test_forge(self):
        self.write([MARK, '# off: forge'])
        with self.assertRaisesRegex(ValueError, 'Forge'):
            plan(self.mods)
        self.write([MARK])
        (self.mods/'forge/exefs/subsdk9').unlink()
        with self.assertRaisesRegex(ValueError, 'Forge'):
            plan(self.mods)

    def write(self, names, enc='utf8'):
        raw = '\r\n'.join(names).encode(enc)
        self.listing.write_bytes(raw)
        return raw

    def test_correct_order_not_reencoded(self):
        for enc in ('utf8', 'gb18030'):
            raw = self.write([MARK, *self.names[:-1], ADDON, '# off: _unused'], enc)
            result, names = plan(self.mods)
            self.assertEqual(result, raw)
            self.assertEqual(names, [*self.names[:-1], ADDON])

    def test_menu_appends_new_mod_but_keeps_off(self):
        balance = 'Adam-2-游戏平衡调整'
        (self.mods/balance).mkdir()
        raw = self.write([MARK, 'forge', *REQUIRED, '# unrelated', '# off: _unused', '_unused', balance], 'gb18030')
        result, names = plan(self.mods)
        self.assertEqual(self.listing.read_bytes(), raw)
        self.assertIn(b'# unrelated\r\n# off: _unused\r\n', result)
        self.assertEqual(names[-3:], [PAIR, ADAM, ADDON])
        self.assertIn('extra', names)
        self.assertNotIn('_unused', names)
        self.listing.write_bytes(result)
        self.assertEqual(plan(self.mods), (result, names))

    def test_manual_allowlist(self):
        raw = self.write(['# 我的选择', 'forge', *REQUIRED])
        result, names = plan(self.mods)
        self.assertEqual(result, raw+b'\r\n'+ADDON.encode()+b'\r\n')
        self.assertEqual(names, ['forge', *REQUIRED, ADDON])

    def test_default_preserves_underscore(self):
        data, names = plan(self.mods)
        self.assertNotIn('_unused', names)
        self.assertIn('extra', names)
        self.assertIn(ADDON, names)
        self.assertFalse(self.listing.exists())
        if data is not None:
            self.listing.write_bytes(data)
            self.assertEqual(plan(self.mods), (data, names))

    def test_first_install_matches_recomp_preflight(self):
        from preflight import order as game_order
        (self.mods/'Adam-2-游戏平衡调整').mkdir()
        for enc in ('cp936', 'utf8'):
            with patch('locale.getencoding', return_value=enc):
                data, names = plan(self.mods)
                self.assertIn(ADAM.encode(enc), data)
                self.listing.write_bytes(data)
                (self.mods/ADDON).mkdir()
                self.assertEqual(game_order(self.mods)[1]['active'], names)
                self.assertEqual(plan(self.mods), (data, names))
                self.listing.unlink()
                (self.mods/ADDON).rmdir()

    def test_disabled_never_reenabled(self):
        for name in (*REQUIRED, ADDON):
            self.write([MARK, '# off: '+name, *self.names])
            with self.assertRaisesRegex(ValueError, name):
                plan(self.mods)
        (self.mods/ADDON).mkdir()
        self.write(self.names)
        with self.assertRaises(ValueError):
            plan(self.mods)

    def test_unsafe_orders(self):
        for data in (b'', b'#'*512, b'\x00', b'\xff'):
            self.listing.write_bytes(data)
            with self.assertRaises(ValueError):
                plan(self.mods)

    def layer(self, name, key):
        path = (self.addon if name == ADDON else self.mods/name)/'romfs/nativeNX'/key
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(b'future data')
        return path

    def fixture(self):
        self.write(['forge', *REQUIRED, 'extra'])
        for provider, tokens in order.BINDINGS.items():
            for token in tokens:
                self.layer(provider, f'plugins/{token}.nro')
        for file, extra, *_ in order.TABLES:
            for name in [SRC, ADAM, ADDON]:
                self.layer(name, 'table/equipment/weapon/'+file)
            self.layer(ADAM, 'table/equipment/weapon/'+extra)
            for name in [SRC, PAIR, ADAM] + ([ADDON] if file.startswith('w16') else []):
                self.layer(name, 'arc/frontier/'+Path(file).stem+'.arc')
        for key in order.PRIVATE:
            self.layer(ADDON, key)
        return plan(self.mods)[1]

    def test_effective_weapons_with_replaced_addon(self):
        names = self.fixture()
        (self.mods/ADDON/'romfs/nativeNX/plugins').mkdir(parents=True)
        (self.mods/ADDON/'romfs/nativeNX/plugins/tonfa.nro').touch()
        key = 'table/equipment/weapon/third.json'
        self.layer(SRC, key)
        late = self.layer('extra', key)
        selected = manifests(self.mods, names, self.addon)
        self.assertEqual(len(selected), 5)
        self.assertIn(late, selected)
        self.assertEqual(sum(x.is_relative_to(self.addon) for x in selected), 2)

    def test_foreign_layers(self):
        names = self.fixture()
        for key in ['plugins/tonfa.nro', 'arc/frontier/magnet_spike.arc',
                    'table/equipment/weapon/w17/tonfa.json', 'plugins/sub/mhgu-sdk.nro', *order.PRIVATE]:
            file = self.layer('extra', key)
            with self.assertRaises(ValueError, msg=key):
                manifests(self.mods, names, self.addon)
            file.unlink()

    def test_missing_controller(self):
        names = self.fixture()
        (self.mods/PAIR/'romfs/nativeNX/plugins/tonfa.nro').unlink()
        with self.assertRaisesRegex(ValueError, 'tonfa'):
            manifests(self.mods, names, self.addon)


if __name__ == '__main__':
    unittest.main()
