"""只读取当前发行包，在独立目录构建装备兼容层。不会读取旧兼容层或存档。"""
from collections import Counter
from copy import deepcopy
from hashlib import sha256
import json
from pathlib import Path
import struct
import zlib

import legacy_levels as legacy
import weapon_archives as arcs

NX = Path('romfs/nativeNX')
MAX_JSON = 1024 * 1024
MAX_ARC = 160 * 1024 * 1024
# 收敛于已核验的成员顺序、路径、类型、尺寸、材质依赖及模型内容。
# 只排除 zlib 码流和纹理的像素区。表的指纹只排除下方允许的数值。
ARC_LAYOUT = '2129244d42146055994b298b7c31be4f8842a7f41f2d47a5ee628d343495ee79'
ARC_STRUCTURE = 'd6ce77378d9849181908a21edf61b580b061eebd956663f31cb8b014cdbfd58e'
SHAPES = {16: '92116d72966dd9f1515ec89ddbf5604b3ff4f42e15ec3afad566ebbb1b1b9798', 17: '21d80335887d795d80fa9dba91330e5180beeac3dda15f0cf81478161a300cb5'}
ROSTER = {
    16: {4097, 4098, 4101, 4103, 4108, 4111, 4112, 4113, 4119, 4123, 4126,
         *range(4129, 4135), *range(4158, 4182), *range(4191, 4204)},
    17: {4353, 4354, 4357, 4360, 4365, 4368, 4369, 4371, 4381, 4382, 4383,
         4390, 4391, 4394, *range(4397, 4404), 4428, 4430, *range(4432, 4452),
         *range(4462, 4473), 4474, 4475, 4476},
}
STATS = {'attack': (1, 32767), 'affinity': (-100, 100),
         'element_value': (0, 32767), 'element_value2': (0, 32767)}


class AdaptError(ValueError):
    """供安装器直接显示的版本或数据问题。"""


def require(ok, reason):
    if not ok:
        raise AdaptError(reason)


def signature(data):
    canonical = json.dumps(data, sort_keys=True, separators=(',', ':'), allow_nan=False)
    return sha256(canonical.encode('ascii')).hexdigest()


def read(path, limit):
    path = path.absolute()
    require(path.is_file() and path.resolve() == path, '缺少原始文件，或文件使用了链接。')
    require(0 < path.stat().st_size <= limit, '源文件长度异常。')
    with path.open('rb') as stream:
        raw = stream.read(limit+1)
    require(0 < len(raw) <= limit, '读入长度超限。')
    return raw


def unique(pairs):
    result = dict(pairs)
    require(len(result) == len(pairs), '清单中存在重复字段。')
    return result


def table(path, kind, digest):
    raw = read(path, MAX_JSON)
    data = json.loads(raw.decode('utf-8-sig'), object_pairs_hook=unique)
    require(isinstance(data, dict) and data['weapon'] == kind, '武器种类不匹配。')
    rows = data['equipments']
    require(isinstance(rows, list) and 1 <= len(rows) <= 255, '武器清单行数不合法。')
    ids = set()
    for row in rows:
        i = row['id']
        require(type(i) is int and 0 < i-kind*256 < 256 and i not in ids,
                '武器编号不在正确号段或重复。')
        ids.add(i)
        require(isinstance(row['levels'], list) and 1 <= len(row['levels']) <= 255,
                '武器强化等级无效。')
    return data, sha256(raw).hexdigest() == digest


def shape(row, fixed=False):
    data = deepcopy(row)
    if not fixed:
        for level in data['levels']:
            for key, (lo, hi) in STATS.items():
                if key in level:
                    require(type(level[key]) is int and lo <= level[key] <= hi,
                            '攻击、属性或会心数值超限。')
                    level[key] = '*'
    return data


def reviewed(data, ids, trial=None):
    rows = [shape(r, r['id'] == trial) for r in data['equipments'] if r['id'] in ids]
    return dict(data, equipments=sorted(rows, key=lambda r: r['id']))


def template(row):
    return signature({k: v for k, v in shape(row).items() if k not in ('id', 'name', 'details')})


def validate_new(rows, kind, trial):
    # 新编号只能复用已有武器的完整模型和配方，不能借用专属特效或修改旧派生。
    options = {template(r) for r in rows if r['id'] in ROSTER[kind]
               and r['id'] != trial and not r.get('effects') and not r.get('derivations')}
    for row in rows:
        if row['id'] in ROSTER[kind]:
            continue
        for field, limit in [('name', 60), ('details', 240)]:
            text = row[field]
            require(isinstance(text, str) and '\0' not in text and
                    0 < len(text.encode('utf-16-le')) <= limit*2, '新增武器名称或说明异常。')
        require(template(row) in options, '新增武器的模型、派生或配方没有可核对的既有模板。')


def prepare(mods):
    tables = {}
    info = {'levels': {}, 'identities': {}, 'known': True}
    for key, extra, trial, a, b, c in legacy.TABLES:
        kind = trial >> 8
        src, ok1 = table(mods/legacy.SRC/legacy.REL/key, kind, a)
        data, ok2 = table(mods/legacy.ADAM/legacy.REL/key, kind, b)
        side, ok3 = table(mods/legacy.ADAM/legacy.REL/extra, kind, c)
        info['known'] &= ok1 and ok2 and ok3
        # 旧版 Adam 试作行只有五级，按本次剑王八级试作行重建，避免旧档降级。
        proof = [reviewed(src, {trial, trial+1}), reviewed(data, ROSTER[kind], trial),
                 reviewed(side, {trial+2, trial+3})]
        require(len(src['equipments']) == len(side['equipments']) == 2
                and signature(proof) == SHAPES[kind],
                f'W{kind} 已知编号、强化级别、配方、模型或结构发生未核验变更。')
        rows = data['equipments']
        validate_new(rows, kind, trial)
        original = legacy.links(rows + side['equipments'])
        require(all(n <= 7 for n in Counter(line[0] for line in original).values()),
                '派生数超过剑王 SDK 的单把武器上限。')
        base, = [r for r in src['equipments'] if r['id'] == trial]
        index, = [i for i, r in enumerate(rows) if r['id'] == trial]
        rows[index] = base
        if kind == 16:
            # 使用模型路径进行映射，新增的同模武器也必须进入相同的分卷。
            routes = {r['model']: arcs.path_for(r['id']).replace('/', '\\') for r in rows
                      if r['id'] in arcs.BY_ID}
            for row in rows:
                if row['model'] in routes:
                    row['archive'] = routes[row['model']]
        merged = rows + side['equipments']
        require(original == legacy.links(merged), '派生路径异常。')
        for row in merged:
            i = str(row['id'])
            info['levels'][i] = len(row['levels'])
            info['identities'][i] = signature(shape(row))
        tables[key] = (json.dumps(data, ensure_ascii=False, indent=2) + '\n').encode('utf8')
    return tables, info


def inputs(mods):
    try:
        return prepare(mods)
    except AdaptError:
        raise
    except (ValueError, KeyError, IndexError, TypeError, AttributeError, RecursionError) as error:
        raise ValueError('武器表校验失败，请确认剑王和 Adam 版本、编号、配方及等级。') from error


def summary(mods: Path) -> dict:
    """只校验六张输入表。结果不含任何本机路径或游戏文本。"""
    return inputs(mods)[1]


def check_update(previous: dict, current: dict):
    for report in (previous, current):
        require(isinstance(report, dict), '装备摘要格式有误。')
        levels, ids = report.get('levels'), report.get('identities')
        require(isinstance(levels, dict) and isinstance(ids, dict) and levels.keys() == ids.keys()
                and all(isinstance(k, str) and k.isdecimal() and isinstance(ids[k], str) for k in levels)
                and all(type(n) is int and n > 0 for n in levels.values())
                and all(str(k) in levels for k in (4097, 4353)), '装备摘要不完整。')
    for key, count in previous['levels'].items():
        require(current['levels'].get(key, 0) >= count, '旧武器编号已缺失或强化等级缩水。')
        require(previous['identities'][key] == current['identities'][key], '旧武器身份、配方或派生发生变化。')


def inspect(src):
    require(len(src) >= 32768 and src[:12] == struct.pack('<4sHHI', b'ARC\0', 17, 303, 0),
            '磁斩锤归档标头不属于已核验格式。')
    # 先比对目录摘要，任何声明长度或索引变化都不能进入解压函数。
    layout = sha256()
    end = 32768
    require(not any(src[12+303*arcs.ROW.size:end]), '归档预留区存在未知数据。')
    for i in range(303):
        name, kind, size, flags, start = arcs.ROW.unpack_from(src, 12+i*arcs.ROW.size)
        require(start == end and size > 0 and start+size <= len(src), '归档成员范围异常。')
        layout.update(struct.pack('<64sII', name, kind, flags))
        end += size
    require(end == len(src) and layout.hexdigest() == ARC_LAYOUT, '归档目录或资源尺寸改变。')
    records = arcs.directory(src)
    proof = sha256()
    for name, kind, length, flags, start in records.values():
        limit = flags & 0x1fffffff
        codec = zlib.decompressobj()
        raw = codec.decompress(src[start:start+length], limit+1)
        require(len(raw) == limit and codec.eof and not codec.unused_data, '资源解压长度或流结束位置不符。')
        if kind == arcs.TEX:
            # TEX 的完整头部与 mip 偏移表不变时，只允许替换像素数据。
            raw = raw[:20+4*(raw[8] & 63)]
        proof.update(sha256(raw).digest())
    require(proof.hexdigest() == ARC_STRUCTURE, '模型、材质依赖、纹理头或特效发生未知变化。')
    return records


def build(mods: Path, original_arc: Path, target: Path) -> dict:
    require(__debug__, '请使用标准 Python 模式运行适配。')
    mods = mods.resolve(strict=True)
    target = target.absolute()
    require(not target.exists() and target.resolve() == target
            and not target.is_relative_to(mods) and not target.is_relative_to(mods.parent/'save'),
            '请使用模组及存档目录以外的新暂存目录。')
    tables, info = inputs(mods)
    src = read(original_arc, MAX_ARC)
    info['original_arc'] = sha256(src).hexdigest()
    info['known'] &= info['original_arc'] == arcs.DLC_HASH
    active = mods/legacy.ADAM/NX/arcs.COMMON
    require(not active.is_symlink(), '新增武器原始归档使用了链接。')
    if active.exists() and active.absolute() != original_arc.absolute():
        require(sha256(read(active, MAX_ARC)).hexdigest() == info['original_arc'],
                '发现正在安装的新版归档，不能用旧备份覆盖。')
    try:
        records = inspect(src)
    except zlib.error as error:
        raise ValueError('归档压缩流损坏。') from error
    rows = json.loads(tables[legacy.TABLES[0][0]])['equipments']
    packs = {}
    for group in arcs.partition(src, records):
        tag, = {row['archive'].replace('\\', '/') for row in rows
                if (row['model'], arcs.MOD) in group}
        packs[tag+'.arc'] = group
    packs[arcs.COMMON.as_posix()] = set(records) - set.union(*packs.values())
    require(packs.keys() == arcs.EXPECTED.keys()
            and sum(map(len, packs.values())) == len(records), '分卷覆盖范围异常。')
    # 仅在所有输入校验通过后创建独立目录，主程序负责最终替换和回退。
    target.mkdir(parents=True, exist_ok=False)
    files = {}
    for name, group in packs.items():
        path = NX/name
        digest = arcs.emit(src, records, group, target/path)
        if info['original_arc'] == arcs.DLC_HASH:
            require(digest == arcs.EXPECTED[name], '分卷与已核验版本不一致。')
        files[path.as_posix()] = digest
    for name, raw in tables.items():
        path = legacy.REL/name
        (target/path).parent.mkdir(parents=True, exist_ok=True)
        with (target/path).open('xb') as stream:
            stream.write(raw)
        files[path.as_posix()] = sha256(raw).hexdigest()
    return dict(info, files=files)
