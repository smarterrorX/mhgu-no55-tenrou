"""Read-only MHGU Recomp equipment preflight. Python 3.12+, no imports from mod files."""
import argparse
from collections import Counter, defaultdict
from functools import lru_cache
import gzip
import hashlib
import json
from pathlib import Path
import re
import sys

import legacy_levels

SYMBOL = re.compile(rb'mhgu::[A-Z][A-Za-z0-9]+')
CHECK = {'mhgu::EquipmentEffectV1', 'mhgu::EquipmentManagerV1', 'mhgu::EquipmentManagerStartupV1',
         'mhgu::StrikeWeightsV1', 'mhgu::HunterPartyV1', 'mhgu::EquipmentMenuV1', 'mhgu::EquipmentSessionV2'}
CHECK |= {'mhgu::MonsterCombatV2','mhgu::MonsterBehaviorV3'}
FEATURES = {'legacy_levels', 'final_upgrade_price', 'upgrade_points'}
NRO = {'mhgu-sdk.nro', 'frontier_equipment.nro', 'equipment_newtype.nro', 'nt_gear_session.nro',
       'em114_duremudira.nro', 'frontier_tenrou.nro', 'quest_index.nro', 'tonfa.nro', 'magnet_spike.nro',
       'adam-weapon-hooks.nro', 'accel_axe.nro'}
W_NAMES = ('tonfa', 'magnet_spike')


def regular(path):
    return not (path.is_symlink() or path.is_junction())


def digest(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def order(mods):
    # runtime/modorder.c. A menu-generated list appends new directories; a hand-edited allowlist does not.
    items = [p for p in mods.iterdir() if p.is_dir() and not p.name.startswith('.')]
    if len(items) > 256 or any(not regular(p) for p in items):
        raise ValueError('Verify the directory count or linked mods separately')
    listing = mods / 'load_order.txt'
    raw = listing.read_bytes() if listing.is_file() else b''
    encoding = 'utf-8'
    try:
        raw.decode(encoding)
    except UnicodeDecodeError:
        encoding = 'gb18030'
    paths = sorted(items, key=lambda p: p.name.encode(encoding).lower())
    if any(len(p.name.encode(encoding)) >= 128 for p in paths):
        raise ValueError('Unsupported long mod directory name')
    lines = raw.decode(encoding).splitlines()
    auto = bool(lines) and lines[0].lstrip(' \t').startswith('# Written by the Mods tab')
    names = {p.name: p for p in paths}
    active, disabled, unlisted, missing = [], [], [], []
    for row in lines:
        name = row.lstrip(' \t')
        off = auto and name.startswith('# off: ')
        if off:
            name = name[7:]
        elif not name or name.startswith('#'):
            continue
        if name in names:
            (disabled if off else active).append(names.pop(name))
        elif not off and name not in missing and name not in {p.name for p in paths}:
            missing.append(name)
    for name, path in names.items():
        if auto or (not listing.is_file() and not name.startswith('_')):
            unlisted.append(name)
            active.append(path)
        else:
            disabled.append(path)
    return active, dict(encoding=encoding, source=('menu' if auto else 'manual') if listing.is_file() else 'directory',
                        active=[p.name for p in active], disabled=[p.name for p in disabled],
                        appended=unlisted, listed_but_absent=missing)


def roots(mod):
    # Recomp searches romfs first and treats a bare nativeNX as its fallback.
    level = [mod]
    bare = []
    for _ in range(4):
        children = [q for p in level for q in p.iterdir()
                    if not q.name.startswith('.') and q.is_dir() and regular(q)]
        roots = [q for q in children if q.name.lower() == 'romfs']
        if len(roots) > 1:
            raise ValueError('Ambiguous romfs folder in '+mod.name)
        if roots:
            return roots[0]
        if not bare:
            bare = [q.parent for q in children if q.name.lower() == 'nativenx']
        level = children
    if len(bare) > 1:
        raise ValueError('Ambiguous nativeNX folder in '+mod.name)
    return bare[0] if bare else None


def walk(folder):
    stack = [folder]
    while stack:
        for p in stack.pop().iterdir():
            if not regular(p):
                raise ValueError('Refusing to follow a linked asset: '+p.name)
            if p.is_dir():
                stack.append(p)
            elif p.is_file():
                yield p


def compare_reference(mods, ref, sha):
    # Hash freshly on each invocation. No cache is shared across checks.
    roots = [p for p in ref.iterdir() if p.is_dir() and regular(p) and (p / 'romfs').is_dir()]
    if not roots or not any(p.name == '0-mhgu-sdk' for p in roots):
        raise ValueError('Reference requires original mod directories including 0-mhgu-sdk')
    expected = {p.relative_to(ref).as_posix(): sha(p) for root in roots for p in walk(root)}
    actual = {p.relative_to(mods).as_posix(): sha(p) for root in roots if (mods/root.name).is_dir()
              for p in walk(mods/root.name)}
    delta = sorted(k for k in actual.keys() & expected.keys() if actual[k] != expected[k])
    return dict(files=len(expected), equal=len(expected.keys() & actual.keys()) - len(delta), changed=delta,
                extra=sorted(actual.keys() - expected.keys()), missing=sorted(expected.keys() - actual.keys()))


def audit(mods, contracts, reference=None, require_no55=False):
    if contracts.get("schema")!=1:
        raise ValueError("Unsupported contract schema")
    mods = Path(mods)
    active, listing = order(mods)
    sha = lru_cache(maxsize=None)(digest)
    table = defaultdict(list)
    for mod in active:
        base = roots(mod)
        if base:
            for p in walk(base):
                key = p.relative_to(base).as_posix().lower()
                if key.startswith(('nativenx/plugins/', 'nativenx/table/equipment/weapon/',
                                   'nativenx/arc/no55_ms/', 'nativenx/arc/frontier/', 'nativenx/gui/frontier_')):
                    table[key].append((mod.name, p))
    shadow, plugins, syms, problems, review = {}, {}, {}, [], []
    for name in listing['listed_but_absent']:
        if 'weapon' in name.lower() or '武器' in name:
            review.append('Enabled weapon folder missing: '+name)
    for key, layers in sorted(table.items()):
        if len(layers) > 1:
            rows = [dict(mod=name, path=p.relative_to(mods).as_posix(), sha256=sha(p)) for name,p in layers]
            same = len({r['sha256'] for r in rows})==1
            archive = key.endswith('.arc')
            shadow[key] = dict(layers=rows, identical=same,
                               rule='check_arc_merge' if archive else 'last_layer',
                               effective=None if archive else rows[-1]['mod'])
            if not same and any(w in key for w in W_NAMES):
                review.append('Different files at '+key)
        name,p = layers[-1]
        if key.startswith('nativenx/plugins/') and (p.name.lower() in NRO or re.fullmatch(r'em\d+.*\.nro',p.name.lower())):
            plugin = p.name.lower()
            if plugin in plugins:
                problems.append('Duplicate active plugin basename '+plugin)
            plugins[plugin] = dict(mod=name,path=p.relative_to(mods).as_posix(),sha256=sha(p))
            syms[plugin] = {x.decode() for x in SYMBOL.findall(p.read_bytes())}
    # Keep this check independent of the optional addon. A later Adam update can
    # restore the large archive even after an earlier repair was verified.
    if 'em114_duremudira.nro' in plugins:
        legacy_levels.check_combination(table, sha, problems)
    if any(folder.name == legacy_levels.ADDON for folder in active):
        try:
            legacy_levels.verify(mods, table, plugins)
        except (ValueError, OSError) as error:
            problems.append(legacy_levels.ADDON+' requires review. '+str(error))
    key = plugins.get('mhgu-sdk.nro',{}).get('sha256')
    profile = contracts.get('runtimes',{}).get(key)
    if not key:
        problems.append('No active mhgu-sdk.nro')
    elif not profile:
        review.append('Unknown SDK build. Review service and manifest contracts manually')
    if 'nt_gear_session.nro' in plugins:
        review.append('Old session bridge present. Its bound service versions require a separate check')
    for name, values in syms.items():
        if name=='mhgu-sdk.nro':
            continue
        missing = sorted((values & CHECK)-syms.get('mhgu-sdk.nro',set()))
        if missing:
            review.append(name+' references symbols absent from the SDK: '+', '.join(missing))
    tables, registered = [], defaultdict(list)
    for path, layers in sorted(table.items()):
        if not (path.startswith('nativenx/table/equipment/weapon/') and path.endswith('.json')):
            continue
        name,p = layers[-1]
        manifest = json.loads(p.read_bytes())
        if not isinstance(manifest,dict) or not isinstance(manifest.get('weapon'),int) or not isinstance(manifest.get('equipments'),list):
            review.append('Unrecognized weapon manifest '+path)
            continue
        weapon = manifest['weapon']
        counts, owners, sizes = Counter(), defaultdict(list), {}
        for item in manifest['equipments']:
            if not isinstance(item,dict) or not isinstance(item.get('id'),int):
                review.append('Unrecognized item in '+path)
                continue
            ident = item['id']
            slot = 'global' if ident>=256 else f'w{weapon:02d}'
            registered[f'{slot}/{ident}'].append(path)
            levels = item.get('levels',[])
            for row in (item,*levels):
                for field in sorted(FEATURES.intersection(row)):
                    counts[field]+=1
                    if ident not in owners[field]:
                        owners[field].append(ident)
            if ident in (4097,4353):
                sizes[str(ident)] = len(levels)
        if profile is not None and weapon>=16:
            unsupported = sorted(set(counts)-set(profile['extended_fields']))
            if unsupported:
                problems.append('Unsupported extended weapon fields '+','.join(unsupported)+' in '+path)
        if len(layers)>1 and weapon in (16,17):
            for earlier,q in layers[:-1]:
                first = json.loads(q.read_bytes())
                for prev in first.get('equipments',[]):
                    k = str(prev.get('id'))
                    if k in sizes and sizes[k]!=len(prev.get('levels',[])):
                        review.append(f'Level count for {k} changes from {len(prev["levels"])} to {sizes[k]} ({earlier} -> {name})')
        tables.append(dict(path=path,mod=name,sha256=sha(p),weapon=weapon,items=len(manifest['equipments']),
                           features=counts,affected_ids=owners,trial_level_counts=sizes))
    collisions = {k:v for k,v in registered.items() if len(v)>1}
    if collisions:
        problems.append('Repeated declared equipment IDs. Check registration results separately')
    for w in W_NAMES:
        n = w+'.nro'
        owners = {r['mod'] for r in tables if r['path'].endswith('/'+w+'.json')}
        if owners and (n not in plugins or plugins[n]['mod'] not in owners):
            review.append('Weapon controller and manifest do not share a provider: '+w)
    if ('em114_duremudira.nro' in plugins)!=('frontier_tenrou.nro' in plugins):
        problems.append('No.55 monster and map must be installed together')
    if require_no55 and not {'em114_duremudira.nro', 'frontier_tenrou.nro'} <= set(plugins):
        problems.append('No.55 requested but monster or map plugin is not active')
    return dict(schema=1, order=listing, profile=profile and profile['label'], active_plugins=plugins,
                sdk_service_strings=sorted(CHECK & syms.get('mhgu-sdk.nro',set())), layers=shadow,
                weapon_manifests=tables, declared_duplicates=collisions, blockers=problems, review=review,
                reference=compare_reference(mods,Path(reference),sha) if reference else None,
                verdict='blocked' if problems else 'review' if review else 'no_known_conflict')


# Runtime observations stay separate from the installed snapshot. A log may
# come from a different machine or an older build. Never echo player data.
EVENTS = {
    'unsupported_adam_controller': b'adam weapon hooks: no supported stock controller found',
    'missing_session': b'equipment session unavailable',
    'manifest_error': b'failed parsing equipment manifest',
    'rejected_native': b'rejected native weapon',
}


def log_summary(path):
    counts = Counter()
    opener = gzip.open if path.suffix.lower() == '.gz' else open
    with opener(path, 'rb') as stream:
        for line in stream:
            lower = line.lower()
            if b'[forge]' in lower:
                for name, marker in EVENTS.items():
                    if marker in lower:
                        counts[name] += 1
    return dict(counts)


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('mods',type=Path,help='Directory containing mod folders and optional load_order.txt')
    p.add_argument('--reference',type=Path,help='Compare installed files to an extracted reference release')
    p.add_argument('--require-no55',action='store_true',help='Require both active monster and map plugins')
    p.add_argument('--contracts',type=Path,default=Path(__file__).with_name('contracts.json'))
    p.add_argument('--log', type=Path, help='Optional Recomp log or .gz, summarized separately from installed files')
    args=p.parse_args()
    try:
        result=audit(args.mods,json.loads(args.contracts.read_bytes()),args.reference,args.require_no55)
        if args.log:
            result['observed_log'] = log_summary(args.log)
    except (OSError,EOFError,ValueError,KeyError,TypeError,AttributeError) as exc:
        p.exit(3,f'Preflight failed: {exc}\n')
    print(json.dumps(result,ensure_ascii=False,indent=2))
    return {'blocked':2,'review':1,'no_known_conflict':0}[result['verdict']]


if __name__=='__main__':
    sys.exit(main())
