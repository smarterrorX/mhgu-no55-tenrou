"""District II is a separate GU commission in the existing Sky Corridor."""
import json
from pathlib import Path
from struct import pack, pack_into, unpack_from
from typing import NamedTuple

from frontier_quest import EXT, LINK, MESSAGE, SUPPLY, archive, emit, quest_messages, reward_table


QUEST = 11010018
SPECIES = 115
MAP = 87
SPAWN = (-114., 10000., -257.)


class Card(NamedTuple):
    title: str
    goal: str
    story: str
    monster: str
    client: str
    fail: str


# The original 21746/21750 client and story fields are unused. Keep the emergency
# commission and identify the second district on both pages of the GU counter.
CARDS = {
    "chS": Card(
        "紧急讨伐委托・第二区", "讨伐一头冰皇龙",
        "天廊第二区的楼梯上，\r\n"
        "我们找到了先遣队留下的最后一盏灯。\r\n"
        "灯芯还在燃烧，火焰却冻在冰里。\r\n"
        "猎人，请讨伐守在出口的冰皇龙，\r\n"
        "为我们打开归途。",
        "冰皇龙（第二区）", "天廊先遣队队长", "力尽五次\r\n时间耗尽",
    ),
    "chT": Card(
        "緊急討伐委託・第二區", "討伐一頭冰皇龍",
        "天廊第二區的樓梯上，\r\n"
        "我們找到了先遣隊留下的最後一盞燈。\r\n"
        "燈芯還在燃燒，火焰卻凍在冰裡。\r\n"
        "獵人，請討伐守在出口的冰皇龍，\r\n"
        "為我們打開歸途。",
        "冰皇龍（第二區）", "天廊先遣隊隊長", "力盡五次\r\n時間耗盡",
    ),
    "eng": Card(
        "Urgent Hunt: District II", "Slay a Duremudira",
        "We found our scouts' last lamp\r\n"
        "on the stairs in District II.\r\n"
        "The wick still burned, its flame\r\n"
        "trapped in ice. Hunter, slay the\r\n"
        "Duremudira guarding the exit\r\n"
        "and open the way home.",
        "Duremudira", "Scout Captain", "Faint 5 times\r\nTime expires",
    ),
    "fre": Card(
        "Urgence au secteur II", "Terrasser un Duremudira",
        "La dernière lampe de nos éclaireurs\r\n"
        "était sur les marches du secteur II.\r\n"
        "La flamme brûlait dans la glace.\r\n"
        "Terrassez le Duremudira qui garde\r\n"
        "la sortie pour nous ouvrir la voie.",
        "Duremudira", "Chef des éclaireurs", "S'évanouir 5 fois\r\nTemps écoulé",
    ),
    "ger": Card(
        "Notruf aus Sektor II", "Erlege einen Duremudira",
        "Die letzte Lampe unserer Späher\r\n"
        "stand auf der Treppe in Sektor II.\r\n"
        "Die Flamme brannte noch im Eis.\r\n"
        "Erlege den Duremudira am Ausgang\r\n"
        "und öffne uns den Heimweg!",
        "Duremudira", "Späherhauptmann", "5-mal ohnmächtig werden\r\nZeit abgelaufen",
    ),
    "ita": Card(
        "Emergenza nel settore II", "Uccidi un Duremudira",
        "Sulle scale del settore II abbiamo\r\n"
        "trovato l'ultima lampada delle\r\n"
        "sentinelle. La fiamma ardeva\r\n"
        "ancora nel ghiaccio. Uccidi il\r\n"
        "Duremudira che sorveglia l'uscita\r\n"
        "e aprici la via del ritorno.",
        "Duremudira", "Capo delle sentinelle", "Svenire 5 volte\r\nTempo scaduto",
    ),
    "spa": Card(
        "Emergencia en el sector II", "Abate a un Duremudira",
        "En la escalera del sector II vimos\r\n"
        "el último farol de los exploradores.\r\n"
        "La llama aún ardía en el hielo.\r\n"
        "Abate al Duremudira que guarda\r\n"
        "la salida y ábrenos el paso a casa.",
        "Duremudira", "Jefe de exploración", "Desmayarse 5 veces\r\nTiempo agotado",
    ),
}


def titles(number):
    if number != QUEST:
        raise ValueError(f"unexpected District II quest {number}")
    return CARDS


def require_host(native, _romfs, _dat):
    """The No.55 NRO owns the tower's timer, stairs and zero-zenny cart fix.

    Only the SDK's registration has two dependencies. Do not extend the
    actual boss roster, objective, spawn table or material owner.
    """
    path = native / "table/quest/duremudira_district2.json"
    entries = json.loads(path.read_bytes())
    if (len(entries) != 1 or entries[0]["quest_id"] != QUEST
            or entries[0]["required_species"] != SPECIES or entries[0]["required_map"] != MAP):
        raise ValueError("unexpected District II registration")
    entries[0]["required_species"] = [SPECIES, 114]
    path.write_bytes((json.dumps(entries, ensure_ascii=False, indent=2) + "\n").encode())


def prepare_quests(native, quests):
    """Keep the original template's fee and the tower's five-cart counter."""
    if len(quests) != 1 or (quests[0].source, quests[0].target) != (11408, QUEST):
        raise ValueError("unexpected District II quest template")
    source = native / f"loc/arc/quest/q{QUEST}.arc"
    loose = {}
    empty = reward_table([], set())
    first = f"rem_7{QUEST % 100000:05d}".encode("ascii").ljust(16, b"\0")
    seen = set()

    # The second guaranteed row uses the tower host's existing iron ID.
    # Resolve both manifests, but never register the common items twice.
    root = Path(__file__).resolve().parent
    materials = {x["id"] for owner in (root, root.parent / "em114-duremudira")
                 for x in json.loads((owner / "materials.json").read_bytes())["items"]
                 if not x.get("supply")}
    district = reward_table([
        {"item": 34893, "quantity": 15, "weight": 2},
        {"item": 30728, "quantity": 1, "weight": 46},
        {"item": 31466, "quantity": 1, "weight": 1},
        {"item": 30729, "quantity": 1, "weight": 51},
    ], materials)

    def patch(name, kind, unpack):
        if kind == 0x5B3C302D and name == rf"quest\rem\rem_8{QUEST % 100000:05d}":
            if unpack() != empty or "district" in seen:
                raise ValueError("unexpected District II material lane")
            seen.add("district")
            return name, district
        if kind == 0x5B3C302D and name == r"quest\rem\rem_530034":
            # The G-rank template has an extra Shagaru reward. Never emit a
            # modified copy under the original shared name.
            seen.add("bonus")
            return r"quest\rem\rem_000000", empty
        if kind not in (EXT, LINK, MESSAGE, SUPPLY):
            return None
        data = bytearray(unpack())
        if kind == SUPPLY:
            if (name != rf"quest\supp\supp_{QUEST}" or len(data) != 168
                    or data[:8] != pack("<fI", 1., 1)):
                raise ValueError("unexpected supply layout")
            seen.add("supplies")
            return name, data[:8] + bytes(160)

        suffix = {EXT: ".ext", LINK: ".qdl", MESSAGE: ".gmd"}[kind]
        path = Path(*name.split("\\")).with_suffix(suffix)
        if path in loose or (native / path).read_bytes() != data:
            raise ValueError(f"inconsistent District II resource {name}")
        if kind == EXT:
            if (len(data) != 369 or unpack_from("<I", data, 12)[0] != QUEST
                    or data[20] != MAP or data[22:24] != bytes((50, 3))
                    or unpack_from("<I", data, 49)[0] != 2900
                    or unpack_from("<H", data, 100)[0] != SPECIES
                    or data[105:109] != bytes((80, 122, 118, 2))):
                raise ValueError("unexpected G-rank template fields")
            data[23] = 5
            data[53:85] = bytes(32)
            data[105:109] = bytes((30, 139, 126, 0))
            pack_into("<HB", data, 109, 100, 0)
            seen.add("quest")
        elif kind == LINK:
            # 11408: QDL[11] references the extra roll and [12] aliases
            # the first lane. There is no subquest for this hunt.
            if (len(data) != 308 or data[232:248] != b"rem_530034".ljust(16, b"\0")
                    or data[252:268] != first):
                raise ValueError("unexpected G-rank reward links")
            data[232:248] = data[252:268] = b"rem_000000".ljust(16, b"\0")
            seen.add("links")
        else:
            lang = path.parts[0]
            start, fields = quest_messages(data)
            if (lang not in CARDS or lang in seen or name != rf"{lang}\quest\questData\questData_{QUEST}_{lang}"
                    or data[40:start] != f"questData_{QUEST}\0".encode()):
                raise ValueError(f"unexpected quest card {name}")
            fields[3] = CARDS[lang].monster
            payload = "\0".join(fields).encode()
            data[start:] = payload
            pack_into("<I", data, 32, len(payload))
            seen.add(lang)
        loose[path] = data
        return name, data

    result = archive(source, patch)
    if seen != {"quest", "links", "bonus", "district", "supplies", *CARDS}:
        raise ValueError(f"incomplete District II resources {sorted(seen)}")
    emit(native, source.relative_to(native), result)
    for path, data in loose.items():
        emit(native, path, data)
