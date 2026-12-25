"""Read-only SDK V1/V2/V3 weapon checks. Never generate, migrate or repair a save."""
from pathlib import Path
import json
import os
import re
import struct

PARTS = ("weapon", "head", "chest", "arms", "waist", "legs", "talisman")


def require(condition, message):
    if not condition:
        raise ValueError(message)


def uint(n, limit=2**32):
    return type(n) is int and 0 <= n < limit


def read(path):
    require(path.resolve() == path.absolute(), "遇到链接文件，未跟随")
    return path.read_bytes()


def _roaming():
    # The Windows port asks the shell for RoamingAppData, not the APPDATA variable.
    # CSIDL_APPDATA resolves the same folder. Do not set the create flag.
    from ctypes import create_unicode_buffer, windll
    buf = create_unicode_buffer(260)
    require(windll.shell32.SHGetFolderPathW(None, 26, None, 0, buf) == 0 and buf.value,
            "无法确认 Windows 漫游应用数据目录，请在游戏中明确指定存档位置")
    return Path(buf.value)


def _path(home, value):
    """Resolve game-relative paths only. Reject ambiguous paths before touching the filesystem."""
    raw = str(value)
    p = Path(raw)
    require(raw and not raw.startswith(("\\\\", "//")) and (os.name != "nt" or not re.match(r"^[\\/]", raw))
            and (not p.drive or p.is_absolute()) and ".." not in p.parts,
            "目录使用网络、设备或不明确的相对路径，无法核对")
    p = home / p
    require(p.is_absolute() and p.parent != p and len(str(p)) < 260, "不支持盘根或超长路径")
    for part in p.parts[1:]:
        require(not re.search(r'[<>:"|?*\x00-\x1f]', part) and part == part.rstrip(". ")
                and not Path(part).is_reserved(), "目录名称无效或使用了保留设备名")
    if os.name == "nt":
        from ctypes import windll
        require(windll.kernel32.GetDriveTypeW(p.anchor) in (2, 3, 6), "请使用可确认的本地磁盘")
        require(str(p).encode("mbcs", "replace").decode("mbcs", "replace") == str(p),
                "游戏可能无法按系统编码访问此目录，请改用可直接识别的本地路径")
    for parent in [*reversed(p.parents), p]:
        require(not parent.is_symlink() and not parent.is_junction(), "存档或配置路径包含链接，已停止")
    require(p.resolve() == p, "无法唯一定位目录")
    return p


def _ini_save(path):
    # runtime/config.c: last normalized key wins outside [Actions] and [Actions.*].
    require(path.is_file() and path.stat().st_size <= 2**20, "游戏配置不可读或尺寸异常")
    raw = read(path)
    require(b"\0" not in raw and b"\x1a" not in raw, "配置包含不支持的控制字符")
    value = b""
    actions = False
    for line in raw.split(b"\n"):
        require(len(line.rstrip(b"\r")) <= 510, "配置行过长，无法确认存档位置")
        line = line.strip()
        if line.startswith(b"["):
            actions = line.lower().startswith((b"[actions]", b"[actions."))
        if not actions:
            key, sep, val = line.partition(b"=")
            if sep and re.sub(rb"[\s_-]", b"", key.strip()[:63]).lower() == b"savelocation":
                value = re.split(rb"[;#]", val, 1)[0].strip()
    require(len(value) < 256, "游戏可能截断存档位置，请先缩短路径")
    try:
        return value.decode("utf8")
    except UnicodeDecodeError as error:
        raise ValueError("存档位置不是有效的 UTF-8 文本，请用游戏设置重新保存") from error


def save_location(root: Path) -> Path:
    """Resolve a Windows Recomp launch from root without reading or creating any saves."""
    root = Path(root).absolute()
    env = os.environ
    standalone = "MHGU_GAME_DIR" not in env
    home = _path(root, env.get("MHGU_HOME") or root) if standalone else root
    require(home.is_dir() and _path(home, env.get("MHGU_MODS_DIR") or "mods") == root / "mods",
            "运行环境改变了模组目录，无法按当前目录安全安装")
    if "MHGU_SAVE_DIR" in env:
        value = env["MHGU_SAVE_DIR"]
        require(value, "MHGU_SAVE_DIR 为空，无法确认存档位置")
    else:
        config = _path(home, env.get("MHGU_CONFIG") or "mhgurecomp.ini")
        value = _ini_save(config) if config.exists() or env.get("MHGU_CONFIG") else ""
    if not value:
        value = _roaming() / "MHGURecomp/save" if standalone else root / "save"
    save = _path(home, value)
    require(not root.is_relative_to(save) and not home.is_relative_to(save)
            and not any(save.is_relative_to(root / name) for name in ("mods", "data", "No55-backups"))
            and not re.fullmatch(r"save_\d+", save.name, re.I), "存档位置与其他目录重叠，请指定包含 save_0 的上级目录")
    # First launch may have neither the game's profile directory nor save_0 yet.
    parent = next(p for p in (save, *save.parents) if p.exists())
    require(parent.is_dir() and os.access(parent, os.W_OK), "存档目录不可用，游戏可能改用默认目录")
    return save


def parse(path):
    def unique(pairs):
        result = dict(pairs)
        require(len(result) == len(pairs), "文件中有重复字段或实例编号")
        return result
    return json.loads(read(path), object_pairs_hook=unique)


def number(key):
    require(re.fullmatch(r"0|[1-9][0-9]{0,9}", key), "实例或配装编号无效")
    return int(key)


def catalog(paths):
    # Low native IDs are per class. Only IDs >= 256 are shared by SDK instances.
    result = {}
    for path in paths:
        doc = parse(Path(path))
        for row in doc["equipments"]:
            key = row["id"]
            require(uint(key, 65536), "武器编号无效")
            if key >= 256:
                require(key not in result, f"生效武器清单存在重复编号 {key}")
                result[key] = doc.get("weapon"), row["levels"]
    return result


def valid_parameters(kind, params):
    """Check the tagged GU and extension bytes used by the pinned V3 reader."""
    if not uint(kind) or type(params) is not dict or len(params) != 1:
        return False
    name, value = next(iter(params.items()))
    if name == "custom":
        # WCM1 stores up to eight bytes, omitting trailing zeroes. The
        # controller owns their meaning. Never normalize or rewrite them.
        return (16 <= kind < 65536 and isinstance(value, list) and 1 <= len(value) <= 8
                and all(uint(n, 256) for n in value) and any(value))
    if kind == 13:
        return (name == "kinsect" and isinstance(value, list) and len(value) == 22
                and all(uint(n, 256) for n in value) and 0 < value[0] < 32
                and value[1] < 18 and max(value[2:5]) < 20)
    if not uint(value, 256):
        return False
    # Bit 3 is the optional scope. Only one barrel attachment may be fitted.
    accessory = value & ~8
    return ((kind == 4 and name == "heavy_bowgun" and accessory in (0, 4, 16))
            or (kind == 6 and name == "light_bowgun" and accessory in (0, 2, 4)))


def jewel_costs(game):
    # GU 1.4 decoData stores one 5-byte row per item. Never embed the game table.
    path = game / "data/romfs/nativeNX/table/decoData.deco"
    if not path.is_file() or any((game / "mods").glob("*/**/decoData.deco")):
        return {}
    raw = read(path)
    count = int.from_bytes(raw[4:8], "little")
    costs = raw[8::5]
    if len(raw) != 8 + 5 * count or not all(1 <= c <= 3 for c in costs):
        return {}
    return dict(enumerate(costs, 2638))


def fnv(raw, value, prime, mask):
    for byte in raw:
        value = ((value ^ byte) * prime) & mask
    return value


def native_bank(folder, slot):
    # Only use a recognized retail layout for advisory fingerprints.
    system = folder / "system"
    if not system.is_file() or system.stat().st_size != 5159100:
        return None
    raw = read(system)
    pointers = struct.unpack_from("<3I", raw, 52)
    if pointers != (1625208, 2803004, 3980800):
        return None
    return memoryview(raw)[36 + pointers[slot]:]


def inspect(data, version, bank, levels, costs, warn):
    v1 = version == 1
    box = data.get("inventory" if v1 else "equipment_box", {})
    instances = box.get("instances", {})
    weapons, slots, stale = {}, {}, []
    overflow = box.get("overflow", {})
    external = box.get("decorations", {}) if v1 else {}
    unknown_cost = native_changes = 0
    limit = 2**32 - 1 if v1 else box.get("next_id", 1)
    require(uint(limit) and limit, "实例序号上限无效")

    def weapon(item, where):
        key = item.get("equipment", item.get("weapon") if v1 else None)
        rank = item.get("upgrade", 0)
        require(uint(key, 65536) and key in levels, f"{where}的武器编号 {key} 在生效清单中缺失")
        require(uint(rank, 65536), f"武器 {key} 的强化值无效")
        _, rows = levels[key]
        require(rank < len(rows), f"武器 {key} 已强化至 Lv{rank+1}，当前清单只有 {len(rows)} 级")
        return rows[rank].get("slots", 0)

    typed = 0
    for ident, item in instances.items():
        require(0 < number(ident) < limit, "实例编号越界")
        if not v1 and "native_slot" in item:
            require(item.get("parameters") is None, f"原生实例 {ident} 不应附带扩展武器参数")
            n = item["native_slot"]
            require(uint(n, 2000) and "equipment" not in item, f"实例 {ident} 原生位置无效")
            slots[int(ident)] = n
            if bank is not None:
                pos = 25326 + 36 * n
                record = bytearray(bank[pos:pos+36])
                record[1] &= 127
                record[6:12] = bytes(6)
                mark = fnv(record, 0xcbf29ce484222325, 0x100000001b3, 2**64-1)
                native_changes += item.get("fingerprint") != max(mark, 1)
            continue
        capacity = weapon(item, f"实例 {ident}")
        if item.get("parameters") is not None:
            require(version == 3, f"实例 {ident} 含有与存档版本不符的 V3 参数")
            kind, _ = levels[item["equipment"]]
            require(valid_parameters(kind, item["parameters"]), f"实例 {ident} 的弩配件、猎虫或自定义参数与武器类别不符")
            typed += 1
        require(uint(capacity, 4), "武器清单的孔位数量无效")
        jewels = external.get(ident, [0]*3) if v1 else item.get("decorations", [])
        require(not v1 or len(jewels) == 3, f"实例 {ident} 的旧版装饰珠记录不完整")
        require(isinstance(jewels, list) and len(jewels) <= 3 and all(uint(j, 65536) for j in jewels),
                f"实例 {ident} 的装饰珠数据无效")
        # Nonzero jewels consume 1–3 slots each. Zeroes are padding, not gaps.
        used = sum(costs.get(j, 1) for j in jewels if j)
        unknown_cost += sum(bool(j) and j not in costs for j in jewels)
        require(used <= capacity, f"实例 {ident} 的装饰珠至少需 {used} 孔，当前武器仅 {capacity} 孔")
        weapons[int(ident)] = capacity
    require(version != 3 or typed, "V3 存档中缺少带参数的武器实例")
    if native_changes:
        warn(f"{native_changes} 个原生装备指纹与当前栏位不同，可能已重新排序，请核对旧配装")
    if unknown_cost:
        warn(f"{unknown_cost} 颗装饰珠的实际孔耗无法确认，仅按最低一孔核对")
    require(not (external.keys() - instances.keys()), "装饰珠指向不存在的武器实例")
    require(len(weapons)+len(overflow) <= 10000, "扩展装备箱超过容量")
    worn = box.get("equipped")
    require(worn is None or uint(worn) and worn in weapons, "当前穿戴武器的实例缺失")
    if v1:
        refs = [k for k in box.get("slots", []) if k]
        require(len(box.get("slots", [])) <= 10000 and len(set(refs)) == len(refs)
                and all(k in weapons for k in refs), "旧装备箱存在失效或重复的武器实例")
    else:
        require(all(0 < number(k) < limit and k not in instances for k in overflow), "溢出装备实例编号冲突")
        require(all(len(v) == 9 and 1 <= (v[0] & 31) <= 21 for v in overflow.values()), "溢出装备记录无效")
        require(all((k in instances or k in overflow) and uint(pos, 10000)
                    for k, pos in box.get("positions", {}).items()), "装备位置引用无效")
    card = data.get("guild_card", {}).get("equipment")
    if card:
        weapon(card["weapon"], "公会卡")

    sets = data.get("equipment_sets", {})
    links = box.get("sets", {}) if v1 else {}
    extras = box.get("extra_sets", {}) if v1 else {}
    keys = sets.keys() | links.keys() | extras.keys()
    for k in sorted(keys, key=number):
        i = int(k)
        label = f"第 {i+1} 套配装"
        require(uint(i, 120), f"{label}超出范围")
        row = sets.get(k, {})
        mark = row.get("fingerprint")
        if v1:
            if k in links:
                require(uint(links[k]["instance"]) and links[k]["instance"] in weapons, f"{label}引用的武器实例缺失")
                if mark is not None and mark != links[k].get("fingerprint"):
                    warn(label+"的旧武器与风格记录指纹不一致")
                mark = links[k].get("fingerprint")
            require((i >= 40) == (k in extras), f"{label}缺少或误用了扩展记录")
            if i >= 40:
                require(len(extras[k]) == 34, f"{label}扩展记录不完整")
        else:
            ids = [row.get(p, 0) for p in PARTS]
            backing = row.get("backing", 0)
            if ids[0] in weapons:
                ids[0] = backing
            else:
                require(not backing, f"{label}没有对应的扩展武器")
            require(all(uint(n) and (not n or n in slots) for n in ids), f"{label}引用的装备实例缺失")
            require((i >= 40) == (row.get("details") is not None), f"{label}扩展记录不符")
            if i >= 40:
                require(len(row["details"]) == 20, f"{label}扩展记录不完整")
        if i < 40 and bank is not None:
            pos = 133326 + i * 136
            rec = bytes(bank[pos:pos+136])
            guard = fnv(rec[42:98]+rec[100:135], 0x811c9dc5, 0x1000193, 2**32-1)
            if guard != mark or (not v1 and tuple(slots.get(n, 65535) for n in ids)
                                  != struct.unpack_from("<7H", rec, 42)):
                stale.append(i+1)
    if stale:
        warn("第 " + "、".join(map(str, stale)) + " 套配装的历史指纹或位置不同，不能自动恢复原搭配")
    if bank is None and (slots or keys):
        warn("原生 system 格式未知或不存在，未核对历史指纹")
    return dict(version=version, weapons=len(weapons), native=len(slots), sets=len(keys), stale_sets=stale)


def check(save: Path, effective: list[Path], *, game=None) -> dict:
    """Check active save_N folders or a single test profile. Ignore backups and copies."""
    result = {"blockers": [], "warnings": [], "characters": []}
    save = Path(save).absolute()
    try:
        levels = catalog(effective)
        if not save.exists():
            result["warnings"].append("没有找到存档目录，无法核对旧装备")
            return result
        require(save.is_dir() and save.resolve() == save, "存档目录异常或为链接")
        folders = [save] + sorted(p for p in save.iterdir() if re.fullmatch(r"save_\d+", p.name))
        game = game or (save.parent.parent if re.fullmatch(r"save_\d+", save.name) else save.parent)
        costs = jewel_costs(Path(game))
        for folder in folders:
            require(folder.resolve() == folder and folder.is_dir(), "角色目录异常或为链接")
            for file in sorted(folder.glob("mhgu-sdk-*.json")):
                if not (match := re.fullmatch(r"mhgu-sdk-([012])\.json", file.name)):
                    result["warnings"].append("存在无法识别的 SDK 角色文件，未参与核对")
                    continue
                slot = int(match[1])
                label = f"{folder.name} 的角色 {slot+1} "
                try:
                    doc = parse(file)
                    version = doc.get("version")
                    if type(version) is not int or version not in (1, 2, 3):
                        result["warnings"].append(label+"存档版本未知，未核验")
                        continue
                    require(uint(doc.get("slot")) and doc["slot"] == slot, "存档角色序号与文件名不符")
                    info = inspect(doc["data"], version, native_bank(folder, slot), levels, costs,
                                   lambda msg: result["warnings"].append(label+msg))
                    result["characters"].append(dict(slot=slot, **info))
                except ValueError as error:
                    msg = "无法读取 SDK 角色文件" if isinstance(error, (json.JSONDecodeError, UnicodeError)) else str(error)
                    result["blockers"].append(label+msg)
                except (TypeError, AttributeError, KeyError, OSError, RecursionError):
                    result["blockers"].append(label+"装备数据不可读，无法保证原有装备兼容")
        if not any(result.values()):
            result["warnings"].append("未发现 SDK 角色文件，未核验旧装备")
    except (OSError, KeyError, TypeError, AttributeError, RecursionError, json.JSONDecodeError, UnicodeError):
        result["blockers"].append("武器清单或存档目录无法读取，已停止兼容性检查")
    except ValueError as error:
        result["blockers"].append(str(error))
    return result
