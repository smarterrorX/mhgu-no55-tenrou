"""Tenrou's three Hub hunts, adapted from MHF-Z 23649 (No.55)."""

import json
from pathlib import Path
import struct

from frontier_quest import EXT, LINK, SUPPLY, archive, emit, reward_table


TENROU_MAP = 74

# Contract fee follows the exact same EXT templates as Howling Zinogre.
FEES = {10334: 1200, 10701: 1600, 11408: 2900}

# In mhfinf, both the client and description for 23649 are 未使用.
# Localize the category and original masked objective in the G-rank blurb.
STORIES = {
    "chS": (
        ("远古的天穹之塔",
         "真糟糕，部队的龙识船居然驶进了\r\n一片完全未知的地区！大地上居然\r\n矗立着一座连接天穹的黑色古老巨塔。\r\n英勇的猎人啊，再次委托您前往探索，\r\n愿您安全归来。"),
        ("童话：永生的巫女与禁忌的门番",
         "天地交接之处，白洁神圣的巫女\r\n永远地留在了巴别塔顶。\r\n古老的终极禁忌将独自徘徊于\r\n生死门扉。"),
        ("轰鸣于忘却彼方的致死雷电", "【讨伐】超高难度任务\r\n讨伐一头？？？\r\n踏入此门者应当舍弃一切希望！"),
    ),
    "chT": (
        ("遠古的天穹之塔",
         "真糟糕，部隊的龍識船居然駛進了\r\n一片完全未知的地區！大地上居然\r\n矗立著一座連接天穹的黑色古老巨塔。\r\n英勇的獵人啊，再次委託您前往探索，\r\n願您安全歸來。"),
        ("童話：永生的巫女與禁忌的門番",
         "天地交接之處，白潔神聖的巫女\r\n永遠地留在了巴別塔頂。\r\n古老的終極禁忌將獨自徘徊於\r\n生死門扉。"),
        ("轟鳴於忘卻彼方的致死雷電", "【討伐】超高難度任務\r\n討伐一頭？？？\r\n踏入此門者應當捨棄一切希望！"),
    ),
}

# Mirror the five-faint rule in the EXT and in all seven languages.
LOCALES = {
    "chS": ("极傲皇冰龙", "讨伐一头极傲皇冰龙", "力尽五次\r\n时间耗尽"),
    "chT": ("極傲皇冰龍", "討伐一頭極傲皇冰龍", "力盡五次\r\n時間耗盡"),
    "eng": ("Arrogant Duremudira", "Slay an Arrogant Duremudira", "Faint 5 times\r\nTime expires"),
    "fre": ("Duremudira arrogant", "Terrasser un Duremudira arrogant", "S'évanouir 5 fois\r\nTemps écoulé"),
    "ger": ("Stolzer Duremudira", "Erlege einen stolzen Duremudira", "5-mal ohnmächtig werden\r\nZeit abgelaufen"),
    "ita": ("Duremudira superbo", "Uccidi un Duremudira superbo", "Svenire 5 volte\r\nTempo scaduto"),
    "spa": ("Duremudira arrogante", "Abate a un Duremudira arrogante", "Desmayarse 5 veces\r\nTiempo agotado"),
}


def titles(number):
    index = list(RANKS).index(number)
    text = {}
    for lang, (name, goal, failure) in LOCALES.items():
        title, story = STORIES[lang][index] if lang in STORIES else (name, goal)
        text[lang] = (title, goal, story, "", "MHF-Z", failure)
    return text


# Quest ID -> (Shagaru template, expected generic ranks, selected GU ranks).
# See docs/quest.md for the reference hunts, rage stage and rounding rule.
RANKS = {
    11010015: (10334, (24, 26, 20), (30, 96, 89)),
    11010016: (10701, (47, 69, 62), (30, 120, 116)),
    11010017: (11408, (80, 122, 118), (30, 139, 126)),
}


# Initial GU chest slots as (item ID, count). Leave the reserve section empty.
SUPPLIES = {number: () for number in RANKS}


def supplies(number, original):
    items = SUPPLIES[number]
    if len(original) != 168 or original[:8] != struct.pack("<fI", 1., 1) or len(items) > 32:
        raise ValueError(f"unexpected supply layout for {number}")
    data = bytearray(original[:8] + bytes(160))
    for slot, (item, count) in enumerate(items):
        if not 0 < item <= 65535 or not 0 < count <= 99:
            raise ValueError(f"invalid supply slot {slot} for {number}")
        struct.pack_into("<HH", data, 8 + slot * 4, item, count)
    return data


def second_rewards(number):
    """GU guarantees the first item in each reward lane, even on a short roll."""
    root = Path(__file__).resolve().parent
    items = json.loads((root / "materials.json").read_bytes())["items"]
    config = json.loads((root / "quest_rewards.json").read_bytes())
    tier = config["tier"]
    if (set(map(int, tier)) != set(RANKS) or len(set(tier.values())) != len(RANKS)
            or set(tier.values()) & {row["item"] for row in config["second"]}):
        raise ValueError("tier materials must be disjoint")
    first = {"item": tier[str(number)], "quantity": 5, "weight": 12}
    return reward_table([first, *config["second"]], {r["id"] for r in items if not r.get("supply")})


def prepare_quests(native, quests):
    """Apply encounter-specific fields to both the ARC and loose quest files."""
    if [q.target for q in quests] != list(RANKS):
        raise ValueError("unexpected Duremudira quest set")
    for quest in quests:
        prepare_one(native, quest)


def prepare_one(native, quest):
    source, before, after = RANKS[quest.target]
    empty = reward_table([], set())
    if quest.source != source or struct.unpack_from("<HB", quest.main_rewards, 24) != (34893, 15):
        raise ValueError("unexpected Duremudira template or missing Frostwrought Iron")
    main, extra = (f"rem_{i}{quest.target % 100000:05d}" for i in (7, 8))
    dest = native / f"loc/arc/quest/q{quest.target}.arc"
    loose = native / f"loc/quest/questData/questData_{quest.target}.ext"
    link = native / f"loc/quest/questLink/questLink_{quest.target}.qdl"
    original = loose.read_bytes()
    if (original[20] != TENROU_MAP or original[22] != 50 or original[105:109] != bytes((*before, 2))
            or struct.unpack_from("<H", original, 100)[0] != 114):
        raise ValueError("unexpected Duremudira encounter fields")
    updated = bytearray(original)
    if original[23] != 3 or struct.unpack_from("<I", original, 49)[0] != FEES[source]:
        raise ValueError("unexpected cart limit or contract fee")
    updated[23] = 5  # Team-wide limit before GU applies Felyne Insurance.
    updated[53:85] = bytes(32)  # retain the fee, clear all payouts
    updated[105:109] = bytes((*after, 0))  # no random HP/attack offsets
    struct.pack_into("<HB", updated, 109, 100, 0)
    # 11408 has a fourth nonempty reward lane. Replace its QDL reference
    # and resource name, preserving GU's shared rem_530034 in other quests.
    old = b"rem_530034" if source == 11408 else b"rem_000000"
    qdl = link.read_bytes()
    if qdl[232:243] != old + b"\0":
        raise ValueError("unexpected additional reward link")
    links = qdl.replace(old, b"rem_000000")
    seen = set()

    def patch(name, kind, unpack):
        if kind == SUPPLY:
            if kind in seen or name != rf"quest\supp\supp_{quest.target}":
                raise ValueError(f"unexpected supply resource {name}")
            seen.add(kind)
            return name, supplies(quest.target, unpack())
        if kind == 0x5B3C302D:
            leaf = name.split("\\")[-1]
            if leaf.encode() == old:
                seen.add("lane")
                return r"quest\rem\rem_000000", empty
            expected = quest.main_rewards if leaf == main else empty
            if unpack() != expected:
                raise ValueError(f"unexpected reward lane {name}")
            if leaf == main:
                seen.add("main")
            if leaf == extra:
                seen.add("second")
                return name, second_rewards(quest.target)
        if kind not in (EXT, LINK):
            return None
        was, now = (original, updated) if kind == EXT else (qdl, links)
        if kind in seen or unpack() != was:
            raise ValueError(f"duplicate or mismatched Duremudira resource {name}")
        seen.add(kind)
        return name, now

    packed = archive(dest, patch)
    if seen != {EXT, LINK, SUPPLY, "lane", "main", "second"}:
        raise ValueError(f"incomplete Duremudira quest {quest.target}")
    emit(native, dest.relative_to(native), packed)
    emit(native, loose.relative_to(native), updated)
    emit(native, link.relative_to(native), links)
