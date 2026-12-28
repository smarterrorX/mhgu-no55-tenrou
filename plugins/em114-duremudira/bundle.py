"""Build a single, removable player mod from the monster and standalone map outputs."""
import argparse
from hashlib import sha256
import json
from pathlib import Path
from struct import unpack_from
import sys
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo

ROOT = Path(__file__).resolve().parent
sys.path.insert(0, str(ROOT.parents[1] / "tools"))
from frontier_quest import members, quest_messages
from quest import LOCALES, TENROU_MAP, titles
from gear.catalogue import SKINS, KINDS, verify as verify_gear
from package_release import DUREMUDIRA, FRONTIER_MAPS

VERSION = "12.1.0"
DATA_REVISION = "R16"
DISTRICT = "em115-duremudira-district2"
MOD = "22-em114-duremudira"
INDEX = "romfs/nativeNX/plugins/quest_index.nro"
INDEX_SHA256 = "c5b7c379862aa26b76eb991719c80aecc10f0b663dceb96cc109a00c9be1789b"
BASE = "romfs/nativeNX/"
TENROU = "frontier-tenrou"
DIST = [ROOT / "dist" / DUREMUDIRA, ROOT.parent / FRONTIER_MAPS / "dist" / TENROU]


def check_motion_clock(plugin, archive):
    # MOT 100 uses eight samples per interval. A 4x clock would halve its speed.
    if f"build={VERSION.lower()} ".encode() not in plugin or b"pose100=8" not in plugin:
        raise ValueError("Rebuild the No.55 plugin with the current MOT clock")
    if b"[em114-return] bank=source" not in plugin or b"released PEL cache" in plugin:
        raise ValueError("Rebuild the No.55 plugin using the upstream particle bank source")
    [pose] = [load() for name, kind, _, _, load in members(archive.read_bytes())
              if kind == 0x76820D81 and name == r"enemy\em114\em114_00\mot\fz_pose"]
    for clip, samples in ((11, 65), (100, 2241), (102, 219), (103, 107), (120, 313), (145, 1329), (146, 1329)):
        offset, = unpack_from("<I", pose, 8 + 4 * clip)
        if not offset or unpack_from("<I", pose, offset + 8)[0] != samples:
            raise ValueError(f"Rebuild the No.55 monster ARC (unexpected MOT {clip} length)")
        expected_loop = 58 if clip == 102 else 0xFFFFFFFF
        if unpack_from("<I", pose, offset + 12)[0] != expected_loop:
            raise ValueError(f"Unexpected MOT {clip} loop point")


def check_quest(overlay, number, attack, defense):
    # The zero-payout hook relies on the same faint limit in both data paths.
    arc = overlay[f"loc/arc/quest/q{number}.arc"]
    packed = {key.replace("\\", "/"): read for key, _, _, _, read in members(arc.read_bytes())}

    def matching(key, suffix):
        path = f"{key}.{suffix}"
        data = overlay[path].read_bytes() if path in overlay else None
        if key not in packed or data != packed[key]():
            raise ValueError(f"Stale or missing quest resource: {path}")
        return data

    ext = matching(f"loc/quest/questData/questData_{number}", "ext")
    link = matching(f"loc/quest/questLink/questLink_{number}", "qdl")
    if link[12:25] != f"b_m{TENROU_MAP}em114_00".encode():
        raise ValueError(f"Wrong No.55 map in quest link {number}")
    if ext[20] != TENROU_MAP or ext[22:24] != bytes((50, 5)) or ext[105:109] != bytes((30, attack, defense, 0)):
        raise ValueError(f"Rebuild quest {number}")
    for lang, text in titles(number).items():
        message = matching(f"{lang}/quest/questData/questData_{number}_{lang}", "gmd")
        fields = quest_messages(message)[1]
        # GU stores the requester before the story, and the goal after it.
        published = (fields[0], fields[1], fields[2], fields[3], fields[4], fields[5])
        if published != (text[0], text[4], text[2], LOCALES[lang][0], text[1], text[5]):
            raise ValueError(f"Rebuild quest {number} text ({lang})")


def optional_skill_services(data):
    # Adam is optional. Permit only the marker, combat provider and slot
    # lookup. An Adam menu, startup queue or any other service is out of scope.
    allowed = (b"adam::FrontierSkillsV1\0", b"adam::CombatV1\0", b"adam::RuntimeV1\0")
    return data.count(b"adam::") == sum(data.count(key) for key in allowed)


def collect(trees):
    files = {"No55.md": ROOT / "PLAY.md"}
    paths = set()
    for tree, plugin, count in zip(
        trees, (DUREMUDIRA, TENROU), (39 + len(SKINS) + len(KINDS), 28), strict=True
    ):
        native = tree.resolve() / BASE
        overlay = {p.relative_to(native).as_posix(): p for p in native.rglob("*") if p.is_file()}
        nro = f"plugins/{plugin.replace('-', '_')}.nro"
        if len(overlay) != count or [p for p in overlay if p.endswith(".nro")] != [nro]:
            raise ValueError(f"Rebuild {plugin} with package.py")
        data = overlay[nro].read_bytes()
        if data[16:20] != b"NRO0":
            raise ValueError(f"Invalid plugin: {nro}")
        if any(marker in data for marker in (b"[lab-", b"[qa-", b"[side-lab]", b"[side-accept]")):
            raise ValueError(f"Test instrumentation found in {nro}")
        if plugin == DUREMUDIRA:
            if (b"[em114-menu] GU options" not in data or "极傲皇冰龙模式".encode() not in data
                    or b"forge_onImGuiRender" in data or not optional_skill_services(data)):
                raise ValueError(f"Rebuild {plugin}")
            if (b"[em114-rewards] quest=" not in data or b"mhgu::WeaponTradeV5" in data
                    or b"tenrou::EncountersV1\0" not in data or b"[tenrou-sdk] TWR1 ready" not in data
                    or b"tenrou::ExposureV3\0" not in data or b"tenrou::ExposureV1\0" in data):
                raise ValueError("Rebuild the guardian and its SDK against the standard runtime")
            if b"[tenrou-map] m87 ready" not in data or b"Sky Corridor" not in data:
                raise ValueError("Player build requires TENROU_BUNDLE=1 for embedded map registration")
            check_motion_clock(data, overlay["arc/enemy/em114_00.arc"])
            verify_gear(native)
            if b"[em114-gear] trial profiles" not in data or b"[em114-supply] expired" not in data:
                raise ValueError("Rebuild the No.55 loadout and quest-only supply handlers")
            if overlay["table/item/duremudira.json"].read_bytes() != (ROOT / "materials.json").read_bytes():
                raise ValueError("Rebuild the item manifest")
            for quest, attack, defense in ((11010015, 96, 89), (11010016, 120, 116), (11010017, 139, 126)):
                check_quest(overlay, quest, attack, defense)
            if "sound/bgm/em/bgm_em114_00.stqr" not in overlay or "sound/bgm/em/wav/bgm_em114_00_p1.opus" not in overlay:
                raise ValueError("Missing private battle music")
        elif ("loc/arc/stage/map_com/m87.arc" not in overlay or b"Sky Corridor" not in data
              or b"Historical Site" in data or any("m87" not in k for k in overlay if k != nro)):
            raise ValueError("Build the m87 add-on with frontier-maps/package.py --tenrou-only")
        for key, path in overlay.items():
            stage = "/stage/" in key or key.startswith("sound/bgm/map/")
            if (key != nro and stage != (plugin == TENROU) or path.resolve() != path
                    or key.casefold() in paths or path.suffix not in {
                        ".arc", ".nro", ".stqr", ".opus", ".emc", ".tex", ".json", ".qdl", ".gmd", ".ext"
                    }):
                raise ValueError(f"Misplaced or duplicate asset: {key}")
            # Validate the separate map build, ship only its data. The
            # registrar belongs to em114 in player builds to save one slot.
            if plugin == TENROU and key == nro:
                continue
            paths.add(key.casefold())
            files[BASE + key] = path
    return files


def district_files(tree):
    """Keep the sister species independent at build time, never ship a second SDK."""
    root = tree.resolve() / BASE
    stem = "em115_00"
    plugin = "plugins/" + DISTRICT.replace("-", "_") + ".nro"
    quest = 11010018
    arc = f"loc/arc/quest/q{quest}.arc"
    ext = f"loc/quest/questData/questData_{quest}.ext"
    qdl = f"loc/quest/questLink/questLink_{quest}.qdl"
    table = "table/quest/duremudira_district2.json"
    items = "table/item/duremudira_district2.json"
    expected = {
        plugin, arc, ext, qdl, table, items, f"GUI/frontier/species/{stem}.tex",
        f"arc/enemy/{stem}.arc", f"enemy/{stem}/main.emc",
        *(f"{lang}/quest/questData/questData_{quest}_{lang}.gmd" for lang in LOCALES),
    }
    files = {p.relative_to(root).as_posix(): p for p in root.rglob("*") if p.is_file()}
    if set(files) != expected or any(p.resolve() != p for p in files.values()):
        raise ValueError(f"Unexpected District II overlay: {sorted(set(files) ^ expected)}")
    data = files[plugin].read_bytes()
    if (data[16:20] != b"NRO0" or b"mode=district2 build=" + VERSION.encode() not in data
            or b"tenrou::ExposureV3\0" not in data or b"tenrou::ExposureV1\0" in data
            or any(bad in data for bad in (b"[lab-", b"[qa-", b"forge_onImGuiRender"))):
        raise ValueError("Rebuild the District II guardian")
    [record] = json.loads(files[table].read_bytes())
    if (record["quest_id"], record["required_species"], record["required_map"], record["icons"]) != (
            quest, [115, 114], TENROU_MAP, [10145]):
        raise ValueError("Missing guardian, host, stage or icon dependency")
    materials = json.loads(files[items].read_bytes())["items"]
    if sorted(x["id"] for x in materials) != [30728, 30729]:
        raise ValueError("Unreviewed item registration")
    if files[qdl].read_bytes()[12:25] != f"b_m{TENROU_MAP}em115_00".encode():
        raise ValueError("Wrong District II quest link")
    params = files[ext].read_bytes()
    if len(params) != 369 or params[20] != TENROU_MAP or params[22:24] != bytes((50, 5)) or params[105:109] != bytes((30, 139, 126, 0)):
        raise ValueError("Rebuild District II parameters")
    archive = {k.replace("\\","/"): load for k, _, _, _, load in members(files[arc].read_bytes())}
    for name in (ext, qdl, *(k for k in files if k.endswith(".gmd"))):
        if archive[name.rsplit(".",1)[0]]() != files[name].read_bytes():
            raise ValueError(f"Stale District II quest file: {name}")
    return {BASE + key: path for key, path in files.items()}


def package(output, trees=DIST, *, quest_index=None, district=None):
    files = collect(trees)
    if district is None:
        district = ROOT.parent / DISTRICT / "dist" / DISTRICT
    extra = district_files(district)
    if set(k.casefold() for k in files) & set(k.casefold() for k in extra):
        raise ValueError("Shared resource path between guardian plugins")
    files.update(extra)
    if quest_index is not None:
        # The third NRO uses the same RomFS. Never scan an installed mods tree.
        if sha256(quest_index.read_bytes()).hexdigest() != INDEX_SHA256:
            raise ValueError("Review the quest index build before updating the release hash")
        if INDEX.casefold() in {key.casefold() for key in files}:
            raise ValueError("Quest index already present in a build input")
        files[INDEX] = quest_index
    files = {f"mods/{MOD}/{name}": path for name, path in files.items()}
    if len(files) != (135 if quest_index is not None else 134):
        raise ValueError("Unexpected bundle file count")
    output.mkdir(parents=True, exist_ok=True)
    suffix = "" if quest_index is not None else "-NoIndex"
    target = output / f"No55-Tenrou-{VERSION}-{DATA_REVISION}{suffix}.zip"
    tmp = target.with_suffix(".zip.tmp")
    with ZipFile(tmp, "w") as z:
        for name, path in sorted(files.items()):
            info = ZipInfo(name, (2026, 12, 26, 12, 0, 0))
            info.create_system = 0
            z.writestr(info, path.read_bytes(), ZIP_DEFLATED, compresslevel=5)
    manifest = {}
    with ZipFile(tmp) as z:
        if sorted(z.namelist()) != sorted(files) or z.testzip() is not None:
            raise ValueError("Unexpected ZIP contents or invalid CRC")
        for name, path in sorted(files.items()):
            data = z.read(name)
            if data != path.read_bytes():
                raise ValueError(f"ZIP mismatch: {name}")
            manifest[name] = sha256(data).hexdigest()
    tmp.replace(target)
    (output / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    digest = sha256(target.read_bytes()).hexdigest()
    (output / "SHA256SUMS.txt").write_text(f"{digest}  {target.name}\n", encoding="ascii")
    return target


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--quest-index", type=Path, help="Include the reviewed quest index in the same mod folder")
    parser.add_argument("--monster", type=Path, default=DIST[0], help="No.55 overlay built with TENROU_BUNDLE=1")
    parser.add_argument("--map-root", type=Path, default=DIST[1], help="Standalone tower overlay")
    parser.add_argument("--district", type=Path, help="Use an independently built em115 overlay")
    args = parser.parse_args()
    print(package(args.output, [args.monster, args.map_root], quest_index=args.quest_index, district=args.district))
