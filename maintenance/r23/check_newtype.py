"""Read-only R23-LTS compatibility check. No network, game launch or save access."""
import argparse
import hashlib
import json
from pathlib import Path
import sys

HERE = Path(__file__).resolve().parent
GUARDIAN = '22-em114-duremudira'
XR = '4-xr-weapons'
JW = ['0-mhgu-sdk', 'equipment-newtype', '1-frontier-weapons']


def digest(path):
    h = hashlib.sha256()
    with path.open('rb') as f:
        for block in iter(lambda: f.read(1048576), b''):
            h.update(block)
    return h.hexdigest()


def ordering(mods):
    raw = (mods / 'load_order.txt').read_bytes()
    try:
        text = raw.decode('utf-8-sig')
    except UnicodeDecodeError:
        text = raw.decode('gb18030')
    names, disabled = [], set()
    for line in text.splitlines():
        line = line.strip()
        if not line:
            continue
        if line.lower().startswith('# off:'):
            disabled.add(line[6:].strip().casefold())
        elif not line.startswith('#'):
            if any(c in line for c in '/\\:') or line in ('.', '..'):
                raise ValueError('Invalid layer name')
            names.append(line)
    keys = [k.casefold() for k in names]
    if len(set(keys)) != len(keys) or set(keys) & disabled:
        raise ValueError('Duplicate or simultaneously enabled and disabled layers')
    unlisted = sorted(p.name for p in mods.iterdir() if p.is_dir()
                      and p.name.casefold() not in set(keys) | disabled
                      and (p / 'romfs/nativeNX').is_dir())
    return names, unlisted


def audit(mods, edition, guardian=None, deps=(), pins=None):
    if pins is None:
        pins = json.loads((HERE / 'newtype-pins.json').read_bytes())
    names, unlisted = ordering(mods)
    problems = []
    if unlisted:
        problems.append('存在未列入加载表的目录，自动追加顺序需要复核')
    packages = {n: mods / n for n in names + unlisted}
    if guardian:
        if GUARDIAN not in names:
            problems.append('加载表没有启用番人目录')
        packages[GUARDIAN] = guardian
    for root in deps:
        found = False
        for n in JW:
            if (root / n).is_dir():
                packages[n] = root / n
                found = True
        if not found:
            raise ValueError('No recognized Sword King layers in the specified dependency directory')
    required = JW + ([XR] if edition == 'XR' else []) + [GUARDIAN]
    for n in required:
        if n not in names or not packages[n].is_dir():
            problems.append('缺失或未显式启用 ' + n)
    if all(n in names for n in required):
        if any(names.index(n) > names.index(GUARDIAN) for n in required[:-1]):
            problems.append('前置的加载顺序晚于番人，需复核')
    targets = pins['guardian'][edition]
    profiles = pins['profiles']
    checks = set(next(iter(profiles.values())))
    if edition == 'XR':
        checks.update(pins['xr'])
    checks.update(GUARDIAN + '/' + rel for rel in targets)
    observed, shadows = {}, {}
    for item in sorted(checks):
        owner, key = item.split('/', 1)
        providers = [n for n, folder in packages.items() if (folder / key).is_file()]
        if providers != [owner]:
            shadows[item] = providers
        if providers:
            observed[item] = digest(packages[providers[-1]] / key)
    if shadows:
        problems.append('缺失、重复或覆盖的依赖路径见 providers')
    diffs = {name: [k for k, h in depset.items() if observed.get(k) != h]
             for name, depset in profiles.items()}
    matches = [name for name, diff in diffs.items() if not diff]
    core = [name for name, diff in diffs.items()
            if not any(k.startswith(('0-mhgu-sdk/', 'equipment-newtype/')) for k in diff)]
    if not core:
        problems.append('SDK、Newtype 或核心用表未匹配已测组合，需核实版本')
    elif not matches:
        problems.append('SDK 与 Newtype 核心匹配，武器插件与同版清单不同，请核对覆盖顺序')
    delta = [k for k, h in targets.items() if observed.get(GUARDIAN + '/' + k) != h]
    if delta:
        problems.append('番人运行文件与所选版别不同')
    unexpected = []
    for layer in (GUARDIAN, 'equipment-newtype'):
        if layer not in packages:
            continue
        folder = packages[layer] / 'romfs/nativeNX'
        if folder.is_dir():
            for p in folder.rglob('*'):
                if p.is_file() and (layer == GUARDIAN or p.suffix.lower() in ('.nro', '.ntc')):
                    item = layer + '/' + p.relative_to(packages[layer]).as_posix()
                    if item not in checks:
                        unexpected.append(item)
    if unexpected:
        problems.append('额外运行文件需单独复核')
    xr_diff = [k for k, h in pins['xr'].items() if edition == 'XR' and observed.get(k) != h]
    if xr_diff:
        problems.append('爆速斧配套不匹配')
    return dict(ok=not problems, edition=edition, profile=matches, core_matches=core,
                mode='candidate' if guardian or deps else 'installed',
                checked_guardian_files=len(targets), problems=problems,
                providers=shadows, unlisted=unlisted, extra=sorted(unexpected),
                guardian_diff=delta, xr_diff=xr_diff, dependency_diff={} if matches else diffs,
                scope='只读文件与显式顺序核对。未执行游戏、读档或联机。')


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument('mods', type=Path, help='Mods root with load_order.txt')
    cli.add_argument('--edition', choices=['XR', 'Standard'], required=True)
    cli.add_argument('--guardian', type=Path, help='Candidate directory containing romfs')
    cli.add_argument('--deps', type=Path, action='append', default=[],
                     help='Optional extracted Sword King package root. Last specified layer wins.')
    args = cli.parse_args()
    try:
        result = audit(args.mods, args.edition, args.guardian, args.deps)
    except (OSError, ValueError, KeyError, StopIteration, TypeError) as e:
        print(json.dumps(dict(ok=False, reason=str(e)), ensure_ascii=False))
        return 2
    print(json.dumps(result, ensure_ascii=False, indent=2))
    return 0 if result['ok'] else 1


if __name__ == '__main__':
    sys.exit(main())
