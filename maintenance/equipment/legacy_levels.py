"""Build reviewed trial-weapon manifests and model archives outside the game. Never read saves."""
import argparse
from hashlib import sha256
import json
from pathlib import Path

import weapon_archives as arcs

REL = Path("romfs/nativeNX/table/equipment/weapon")
ADAM = "Adam-新增武器合集"
SRC = "1-frontier-weapons"
ADDON = "No55-Equipment-Compat"
PAIR = "Adam-1-边境武器配套"
# (shared table, separate roster, trial ID, upstream, Adam, separate roster digests)
TABLES = [
 ('w16/magnet_spike.json','w16/adam_zin_ms.json',4097,
  '46fcb18b0b25092c3448552a2df309ae89121ae26848674b58bc13884086890c',
  '4cb36b1490c4678b87cdcc929b66cd1afb26978bfae22076666d5887a311ae4c',
  'e3fb9e43e371add2f1cbfabdc3d533aed17723c1b0f3da8b8d107fa1a6176fc8'),
 ('w17/tonfa.json','w17/adam_zin_tf.json',4353,
  '65bd66351398913aae9182e1b0801659fb1e3298fc2a986d0cec68f5e9e5fd98',
  'd2e01fb435b53e498bf2af308a5884ef1c4714a8ac43c25c7dce84725220cb80',
  '62bac9ce8092c6e89aa41543fcaf08840a737da2e6c025938200dea4dbee7400')]


def check(condition, message):
    if not condition:
        raise ValueError(message)


def load(path, expected):
    check(path.is_file() and path.resolve() == path, 'Missing or linked input '+path.name)
    raw = path.read_bytes()
    check(sha256(raw).hexdigest() == expected, 'Unreviewed source file '+path.name)
    return json.loads(raw)


def links(rows):
    by_id = {x['id']: x for x in rows}
    check(len(by_id) == len(rows), 'Duplicate weapon ID')
    edges = []
    for row in rows:
        parent = row.get('derived_from', [])
        for edge in [parent] if isinstance(parent, dict) else parent:
            edges.append((edge['from'], edge['level'], row['id'], edge))
        for edge in row.get('derivations', []):
            edges.append((row['id'], edge['level'], edge['target'], edge))
    for source, level, target, _ in edges:
        check(source in by_id and target in by_id and 1 <= level <= len(by_id[source]['levels']),
              'Invalid derivation')
    return edges


def generate(mods):
    """Rebuild from pinned inputs, preserving the other Adam IDs and recipes."""
    mods = mods.resolve(strict=True)
    result = {}
    for key, extra, base, upstream, adam, roster in TABLES:
        original = load(mods/SRC/REL/key, upstream)
        data = load(mods/ADAM/REL/key, adam)
        separate = load(mods/ADAM/REL/extra, roster)
        for field in ('weapon', 'archive', 'effect_presets'):
            check(original[field] == data[field], 'Weapon metadata mismatch')
        check(separate['weapon'] == data['weapon'], 'Inconsistent roster')
        rows = data['equipments']
        recipes = links(rows + separate['equipments'])
        trial, = [row for row in original['equipments'] if row['id'] == base]
        index, = [i for i, row in enumerate(rows) if row['id'] == base]
        check(len(trial['levels']) == 8 and len(rows[index]['levels']) == 5,
              'Unexpected trial level count')
        check(not trial.get('derived_from') and not rows[index].get('derived_from'),
              'Unexpected base derivation')
        rows[index] = trial
        check(recipes == links(rows + separate['equipments']), 'Recipe changed')
        if data['weapon'] == 16:
            for weapon in rows:
                if weapon['id'] in arcs.BY_ID:
                    check('archive' not in weapon, 'New archive override')
                    weapon['archive'] = arcs.path_for(weapon['id']).replace('/', '\\')
        result[key] = (json.dumps(data, ensure_ascii=False, indent=2) + '\n').encode('utf8')
    return result


def check_combination(inventory, digest, problems):
    layers = inventory.get('nativenx/arc/frontier/magnet_spike.arc', [])
    if any(digest(path) == arcs.DLC_HASH for _, path in layers):
        problems.append('Known four-player loading crash with the full W16 DLC archive. '
                        'Check all active layers, including older copies.')


def verify(mods, inventory, plugins):
    """Check effective layers too. Disabled source folders may still exist on disk."""
    for key, extra, *_ in TABLES:
        prefix = 'nativenx/table/equipment/weapon/'
        stem = Path(key).stem
        for path, owners in (
            (prefix+key, [SRC, ADAM, ADDON]),
            (prefix+extra, [ADAM]),
            ('nativenx/arc/frontier/'+stem+'.arc', [SRC, PAIR, ADDON if stem == 'magnet_spike' else ADAM]),
        ):
            check([mod for mod, _ in inventory.get(path, [])] == owners, 'Check load order for '+path)
        check(plugins.get(stem+'.nro', {}).get('mod') == PAIR, 'Check controller for '+stem)
    for name, digest in arcs.EXPECTED.items():
        layers = inventory.get('nativenx/'+name, [])
        check(layers and layers[-1][0] == ADDON and arcs.sha(layers[-1][1]) == digest,
              'Missing or modified archive '+name)
        if name != arcs.COMMON.as_posix():
            check(len(layers) == 1, 'Duplicate archive '+name)
    for key, expected in generate(mods).items():
        path = inventory['nativenx/table/equipment/weapon/'+key][-1][1]
        check(path.read_bytes() == expected, 'Stale or modified compatibility table '+key)


def stage(mods, output_dir):
    tables = generate(mods)
    root = output_dir.resolve()
    check(not root.is_relative_to(mods.resolve()), 'Stage outside mods')
    check(not root.is_relative_to(mods.resolve().parent/'save'), 'Stage outside saves')
    root.mkdir(parents=True, exist_ok=False)
    native = Path('romfs/nativeNX')
    arcs.build(mods.resolve()/ADAM/native/arcs.COMMON, root/ADDON/native,
               json.loads(tables['w16/magnet_spike.json']))
    for key, raw in tables.items():
        path = root/ADDON/REL/key
        path.parent.mkdir(parents=True, exist_ok=True)
        with path.open('xb') as output:
            output.write(raw)
    return root/ADDON


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('mods', type=Path)
    parser.add_argument('stage', type=Path, help='A new directory outside mods')
    args = parser.parse_args()
    print(stage(args.mods, args.stage))


if __name__ == '__main__':
    main()
