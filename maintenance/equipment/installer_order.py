"""Compute the Recomp load list and inspect a staged weapon overlay without writes."""
from collections import defaultdict
from pathlib import Path
import locale

from legacy_levels import ADDON, ADAM, PAIR, SRC, TABLES
from preflight import regular, roots, walk
from weapon_archives import EXPECTED

SDK = '0-mhgu-sdk'
ADAM_SDK = 'Adam-0-SDK'
SHARED = 'Adam-1-武器公共组件'
MARK = '# Written by the Mods tab'
REQUIRED = (SDK, SRC, ADAM_SDK, SHARED, PAIR, ADAM)
PRIVATE = tuple(name for name in EXPECTED if name.startswith('arc/no55_ms/'))
CONTROLLERS = ('dual_blades_extreme', 'great_sword_extreme', 'gunlance_extreme',
               'long_sword_extreme', 'magnet_spike', 'switch_axe_extreme',
               'sword_shield_extreme', 'tonfa')
BINDINGS = {SDK: ('mhgu-sdk',), SRC: ('frontier_equipment',), ADAM_SDK: ('adam-sdk',),
            SHARED: ('paired-weapons',), PAIR: CONTROLLERS,
            ADAM: ('alatreon_fold', 'eclipse_carry', 'fatalis_gaze', 'stygian_spike', 'zin_refresh')}


def _read(raw):
    if b'\0' in raw or b'\x1a' in raw:
        raise ValueError('加载列表含空字节或结束符，请用游戏模组菜单重新保存。')
    try:
        return raw.decode('utf8'), 'utf8'
    except UnicodeDecodeError:
        try:
            return raw.decode('gb18030'), 'gb18030'
        except UnicodeDecodeError as exc:
            raise ValueError('无法识别加载列表编码，请用游戏模组菜单重新保存。') from exc


def _active(names, text):
    # runtime/modorder.c uses the first exact match, and only the first line
    # identifies a Mods-tab list. A manual list is an allowlist.
    if text is None:
        return [n for n in names if not n.startswith('_')], False
    rows = text.split('\n')
    auto = rows[0].lstrip(' \t').startswith(MARK)
    pending = dict.fromkeys(names)
    active = []
    for row in rows:
        name = row.rstrip('\r').lstrip(' \t')
        off = auto and name.startswith('# off: ')
        if off:
            name = name[7:]
        elif name.startswith('#'):
            continue
        if name in pending:
            del pending[name]
            if not off:
                active.append(name)
    return active + (list(pending) if auto else []), auto


def _forge(mods, active):
    # Recomp accepts nested packages and custom folder names. subsdk9 is
    # resolved separately from romfs. Never assume a disabled copy is loaded.
    candidates = []
    for name in active:
        if name == ADDON:
            continue
        level = [mods/name]
        for _ in range(4):
            children = [p for base in level for p in base.iterdir()
                        if not p.name.startswith('.') and p.is_dir() and regular(p)]
            exefs = [p for p in children if p.name.lower() == 'exefs']
            if exefs:
                for folder in exefs:
                    module = folder/'subsdk9'
                    if regular(module) and module.is_file() and module.stat().st_size:
                        candidates.append(name)
                break
            level = children
    if len(candidates) != 1 or 'forge' not in candidates[0].lower():
        raise ValueError('需要且只能启用一份 Forge，请检查 exefs/subsdk9。')


def plan(mods: Path) -> tuple[bytes | None, list[str]]:
    listing = mods/'load_order.txt'
    if not regular(mods) or not regular(listing):
        raise ValueError('模组目录或加载列表为链接，无法安全判断。')
    raw = listing.read_bytes() if listing.exists() else None
    text, enc = _read(raw) if raw is not None else (None, locale.getencoding())
    dirs = [d for d in mods.iterdir() if not d.name.startswith('.') and d.is_dir()]
    names = {d.name for d in dirs}
    fresh = ADDON not in names
    names.add(ADDON)
    if len(names) > 256 or any(not regular(d) for d in dirs):
        raise ValueError('模组目录过多或存在目录链接。')
    try:
        ordered = sorted(names, key=lambda n: n.encode(enc).lower())
        if any(len(n.encode(enc)) >= 128 or any(ord(c)<32 or ord(c)==127 for c in n) for n in names):
            raise ValueError('模组目录名过长或含控制字符。')
    except UnicodeError as exc:
        raise ValueError('加载列表编码与模组目录名不兼容。') from exc
    if raw and (b'\r' in raw.replace(b'\r\n', b'') or any(len(r) > 510 for r in raw.split(b'\n'))):
        raise ValueError('加载列表换行异常或单行过长，请用游戏模组菜单重新保存。')
    active, menu = _active(ordered, text)
    missing = [name for name in REQUIRED if name not in active]
    if missing:
        raise ValueError('缺少或未启用必要模组，请先核对 ' + '、'.join(missing))
    _forge(mods, active)
    if ADDON not in active and (not fresh or menu or '# off: '+ADDON in (text or '')):
        raise ValueError(f'装备兼容层 {ADDON} 已停用，请先在模组菜单确认启用。')

    # Keep unrelated lines, comments, encoding and the order of all other mods.
    # Move only the necessary suffix of the three weapon layers.
    before = set(REQUIRED[:-2]) | {n for n in active if n.startswith(('Adam-1-', 'Adam-2-')) and n != PAIR}
    moved = set()
    for name in (PAIR, ADAM, ADDON):
        if name not in active or active.index(name) < max(active.index(n) for n in before):
            if name in active:
                active.remove(name)
            active.append(name)
            moved.add(name)
        before = {name}
    if not moved:
        return raw, active
    if text is None:
        rows = [MARK+'\n'] + ['# off: '+n+'\n' for n in ordered if n not in active]
    else:
        rows = [r for r in text.splitlines(keepends=True) if r.rstrip('\r\n').lstrip(' \t') not in moved]
    nl = '\r\n' if text and '\r\n' in text else '\n'
    kept = ''.join(rows)
    if kept and not kept.endswith('\n'):
        kept += nl
    # Pin any previously auto-appended directories ahead of the moved suffix.
    explicit = {r.rstrip('\r\n').lstrip(' \t') for r in rows}
    updated = kept + ''.join(n + nl for n in active if n not in explicit)
    if _active(ordered, updated)[0] != active:
        raise ValueError('加载列表存在重复或冲突设置，无法保留原开关。')
    return updated.encode(enc), active


def check_native(mods, order, active):
    """modorder.c compares local-codepage bytes, not decoded Unicode names."""
    names = {d.name for d in mods.iterdir() if d.is_dir() and not d.name.startswith('.')}
    names.add(ADDON)
    try:
        ordered = sorted(names, key=lambda n: n.encode("mbcs").lower())
        text = order.decode("mbcs") if order is not None else None
        if ((text is None or text.encode("mbcs") == order)
                and all(n.encode("mbcs").decode("mbcs") == n for n in ordered)
                and _active(ordered, text)[0] == active):
            return
    except UnicodeError:
        pass
    raise ValueError("加载列表与本机编码不一致，请在本机游戏模组菜单重新保存顺序")


def manifests(mods: Path, active: list[str], addon: Path) -> list[Path]:
    """Inspect effective files, with the original Adam W16 monolith taken out."""
    if len(active) != len(set(active)) or not set((*REQUIRED, ADDON)) <= set(active):
        raise ValueError('有效模组列表不完整或重名。')
    layers = defaultdict(list)
    count = 0
    weapon = 'nativenx/table/equipment/weapon/'
    common = 'nativenx/arc/frontier/'
    private = 'nativenx/arc/no55_ms/'
    plugins = 'nativenx/plugins/'
    for name in active:
        folder = addon if name == ADDON else mods/name
        if Path(name).name != name or not regular(folder) or not folder.is_dir():
            raise ValueError('模组目录缺失或为链接 ' + name)
        try:
            root = roots(folder)
            if not root:
                continue
            count += 1
            if count > 64:
                raise ValueError('超过游戏可读取的 64 层资源上限。')
            for path in walk(root):
                key = path.relative_to(root).as_posix().lower()
                if not key.startswith((weapon, common, private, plugins)):
                    continue
                if name == ADAM and key == common+'magnet_spike.arc':
                    continue
                layers[key].append((name, path))
        except ValueError as exc:
            raise ValueError('模组资源路径有歧义、含链接或超过 64 层，请核对 '+name) from exc

    def expect(key, owners):
        actual = [name for name, _ in layers.get(key, ())]
        if actual != owners:
            raise ValueError(f'武器层缺失或冲突 {key}，需要 {" → ".join(owners)}，实际 {" → ".join(actual) or "缺失"}')

    for shared, extra, *_ in TABLES:
        stem = Path(shared).stem
        expect(weapon+shared, [SRC, ADAM, ADDON])
        expect(weapon+extra, [ADAM])
        expect(common+stem+'.arc', [SRC, PAIR, ADDON if stem == 'magnet_spike' else ADAM])
    for key in PRIVATE:
        expect('nativenx/'+key, [ADDON])
    for key in layers:
        if key.startswith(private) and key.endswith('.arc') and key.removeprefix("nativenx/") not in PRIVATE:
            raise ValueError('存在未识别的磁斩锤分卷 '+key)

    for provider, tokens in BINDINGS.items():
        for token in tokens:
            file = token+'.nro'
            paths = [k for k in layers if k.startswith(plugins) and k.endswith('/'+file)]
            if len(paths) != 1 or layers[paths[0]][-1][0] != provider:
                raise ValueError(f'缺失或覆盖了 {provider} 的控制器 {file}')
    return [rows[-1][1] for key, rows in sorted(layers.items())
            if key.startswith(weapon) and key.endswith('.json')]
