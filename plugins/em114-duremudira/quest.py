"""Tenrou's three Hub hunts, adapted from MHF-Z 23649 (No.55)."""

import json
from pathlib import Path
import struct

from frontier_quest import EXT, LINK, MESSAGE, SUPPLY, archive, emit, quest_messages, reward_table


TENROU_MAP = 74

# Contract fee follows the exact same EXT templates as Howling Zinogre.
FEES = {10334: 1200, 10701: 1600, 11408: 2900}

# 23649 leaves the client and description unused. Each GU commission has
# a separate requester. Line breaks are part of GU's fixed quest detail page.
STORIES = {
    "chS": (
        ("于世界尽头仰望天穹", "边境联合调查队队长",
         "「自王国而上，得见唯一之冠。」\r\n"
         "先遣队刚译完那座通天巨塔的铭文，\r\n"
         "十二盏信号灯便同时熄灭了。\r\n"
         "猎人，拜托你了！"),
        ("慈悲与严厉的摇篮曲", "解读失落文明的龙人学者",
         "「右手赐仙草，巫女长生。\r\n"
         "左手降古龙，万民长眠。」\r\n"
         "碑文竟与村里的童谣一字不差！\r\n"
         "而那头古龙，如今却愈发强大了……"),
        ("轰鸣于忘却彼方的致死雷光", "身着纯白祭服的巫女末裔",
         "「故人长眠，唯君独往。\r\n"
         "巫女与龙，各戴半冠。\r\n"
         "君之登天路，亦是紫雷降世途。\r\n"
         "踏入此门者，当舍弃一切希望！」\r\n"
         "……猎人，我会点亮那十二盏灯，\r\n等你回来。"),
    ),
    "chT": (
        ("於世界盡頭仰望天穹", "邊境聯合調查隊隊長",
         "「自王國而上，得見唯一之冠。」\r\n"
         "先遣隊剛譯完那座通天巨塔的銘文，\r\n"
         "十二盞信號燈便同時熄滅了。\r\n"
         "獵人，拜託你了！"),
        ("慈悲與嚴厲的搖籃曲", "解讀失落文明的龍人學者",
         "「右手賜仙草，巫女長生。\r\n"
         "左手降古龍，萬民長眠。」\r\n"
         "碑文竟與村裡的童謠一字不差！\r\n"
         "而那頭古龍，如今卻愈發強大了……"),
        ("轟鳴於忘卻彼方的致死雷光", "身著純白祭服的巫女末裔",
         "「故人長眠，唯君獨往。\r\n"
         "巫女與龍，各戴半冠。\r\n"
         "君之登天路，亦是紫雷降世途。\r\n"
         "踏入此門者，當捨棄一切希望！」\r\n"
         "……獵人，我會點亮那十二盞燈，\r\n等你回來。"),
    ),
    "eng": (
        ("Sky at the World's End", "Frontier Survey Captain",
         "\"Rise above the kingdom to behold\r\nthe one true crown.\" Our scouts\r\n"
         "had just deciphered those words\r\non the great tower when all twelve\r\n"
         "signal lamps went out at once.\r\nHunter, we're counting on you!"),
        ("A Lullaby Stern and Kind", "Wyverian Historian",
         "\"Her right hand gives the herb of\r\nlife. The maiden lives forever.\r\n"
         "Her left calls down the dragon.\r\nAll sleep forever.\" The inscription\r\n"
         "matches our lullaby word for word!\r\nThe Elder Dragon grows stronger..."),
        ("Thunder Beyond Oblivion", "White-Robed Heiress",
         "\"Old friends sleep. You go alone.\r\nMaiden and dragon each wear half\r\n"
         "a crown. Your ascent brings down\r\nviolet lightning. Abandon all hope,\r\n"
         "you who enter here!\"\r\n...Hunter, I'll light those twelve lamps\r\n"
         "and wait for you to come home."),
    ),
    "fre": (
        ("Le ciel au bout du monde", "Chef de l'expédition",
         "\"Par-delà le royaume, contemple\r\nl'unique couronne.\" Nos éclaireurs\r\n"
         "venaient de déchiffrer ces mots\r\nsur la tour qui perce les cieux.\r\n"
         "Les douze feux se sont alors éteints\r\nd'un coup. On compte sur vous !"),
        ("Berceuse tendre et sévère", "Érudit wyvérien",
         "\"La droite offre l'herbe de vie,\r\nla prêtresse est immortelle.\r\n"
         "La gauche appelle le dragon,\r\nle peuple s'endort à jamais.\"\r\n"
         "C'est mot pour mot notre berceuse !\r\nEt le dragon ancien gagne en force..."),
        ("La foudre de l'oubli", "Héritière en blanc",
         "\"Tes amis dorment. Tu pars seul.\r\nLa prêtresse et le dragon portent\r\n"
         "chacun la moitié d'une couronne.\r\nTu montes, la foudre violette tombe.\r\n"
         "Toi qui entres, perds tout espoir !\"\r\n... Je rallumerai les douze lampes\r\n"
         "et j'attendrai votre retour."),
    ),
    "ger": (
        ("Der Himmel am Ende der Welt", "Leiter der Expedition",
         "\"Steig über das Königreich empor,\r\nerblicke die einzige Krone.\"\r\n"
         "Kaum hatten unsere Späher die\r\nInschrift am hohen Turm entziffert,\r\n"
         "erloschen alle zwölf Signallichter\r\nauf einmal. Jäger, wir zählen auf dich!"),
        ("Lied von Güte und Strenge", "Wyverianer-Gelehrter",
         "\"Rechts das Kraut des Lebens,\r\ndie Priesterin lebt ewig.\r\n"
         "Links der Drache und das Volk\r\nschläft für immer.\" Die Inschrift\r\n"
         "ist unser Wiegenlied, Wort für Wort!\r\nDer Drachenälteste wird stärker..."),
        ("Blitz aus dem Vergessen", "Erbin in Weiß",
         "\"Die Freunde ruhen. Du gehst allein.\r\nDie Priesterin und der Drache\r\n"
         "tragen je eine halbe Krone.\r\nDu steigst auf, violette Blitze fallen.\r\n"
         "Wer eintritt, lasse alle Hoffnung!\"\r\n... Jäger, ich zünde die zwölf Lichter\r\n"
         "an und warte auf deine Heimkehr."),
    ),
    "ita": (
        ("Il cielo ai confini del mondo", "Capo della spedizione",
         "\"Sali oltre il regno per vedere\r\nl'unica corona.\" Gli esploratori\r\n"
         "avevano appena decifrato queste\r\nparole sulla torre che sfiora il cielo\r\n"
         "quando i dodici lumi si spensero\r\ntutti insieme. Contiamo su di te!"),
        ("Ninnananna dolce e severa", "Studioso wyverniano",
         "\"La destra dona l'erba della vita,\r\nla sacerdotessa vive per sempre.\r\n"
         "La sinistra invoca il drago,\r\nil popolo dorme in eterno.\"\r\n"
         "È la nostra ninnananna, parola per\r\nparola! E il drago anziano è sempre\r\n"
         "più forte..."),
        ("Il fulmine dell'oblio", "Erede in bianco",
         "\"Gli amici riposano. Vai da solo.\r\nLa sacerdotessa e il drago portano\r\n"
         "mezza corona ciascuno. Tu sali,\r\nscendono i fulmini viola.\r\n"
         "Chi entra perda ogni speranza!\"\r\n... Accenderò quei dodici lumi\r\n"
         "e aspetterò il tuo ritorno."),
    ),
    "spa": (
        ("El cielo al fin del mundo", "Jefe de la expedición",
         "\"Sube más allá del reino y verás\r\nla única corona\". Nada más descifrar\r\n"
         "nuestros exploradores la inscripción\r\nde la torre que roza el cielo,\r\n"
         "las doce luces se apagaron a la vez.\r\n¡Contamos contigo, cazador!"),
        ("Una nana dulce y severa", "Erudito wyveriano",
         "\"La diestra da la hierba de la vida,\r\nla sacerdotisa vive para siempre.\r\n"
         "La zurda invoca al dragón,\r\nel pueblo duerme eternamente\".\r\n"
         "¡Es nuestra nana, palabra por palabra!\r\nY el dragón anciano es cada vez\r\n"
         "más fuerte..."),
        ("El rayo del olvido", "Heredera de blanco",
         "\"Tus amigos duermen. Vas a solas.\r\nLa sacerdotisa y el dragón llevan\r\n"
         "media corona cada uno. Tú asciendes,\r\ncaen rayos violetas. ¡Quien entre\r\n"
         "que pierda toda esperanza!\"\r\n... Cazador, encenderé las doce luces\r\n"
         "y esperaré tu regreso."),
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
    for lang, (_, goal, failure) in LOCALES.items():
        title, client, story = STORIES[lang][index]
        text[lang] = (title, goal, story, "", client, failure)
    return text


def quest_card(number, lang, data):
    """GU page 2 reads GMD field 3. The shared Shagaru templates leave it empty."""
    start, fields = quest_messages(data)
    title, goal, description, _, client, failure = titles(number)[lang]
    if data[40:start] != f"questData_{number}\0".encode() or fields[4:6] != [goal, failure]:
        raise ValueError(f"unexpected Duremudira quest card {number}/{lang}")
    fields[:4] = [title, client, description, LOCALES[lang][0]]
    payload = "\0".join(fields).encode("utf-8")
    return data[:32] + struct.pack("<I", len(payload)) + data[36:start] + payload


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


def reward_lanes(number, main_rewards):
    """Both resource rows and the inventory still use GU item IDs."""
    groups = json.loads(Path(__file__).with_name("quest_rewards.json").read_bytes())
    if set(map(int, groups)) != set(RANKS):
        raise ValueError("missing Tenrou reward tier")
    rank = list(RANKS).index(number)
    main = bytearray(main_rewards)
    # The last candidate combines extra iron with the guaranteed stack.
    # It is an alternative, never an additional copy of the guarantee.
    if main[8:10] != bytes((1, 9)) or struct.unpack_from("<HB", main, 56) != (34893, 18):
        raise ValueError("unexpected Tenrou iron candidate")
    main[58] += rank
    # The last iron candidate replaces row zero. Every other item is
    # unique, with the supply-only medicine excluded from both pools.
    items = [struct.unpack_from("<H", main, 24 + i * 4)[0] for i in range(9)]
    if (items[0] != items[-1] or len(set(items[:-1])) != 8 or 30674 in items
            or struct.unpack_from("<HB", main, 24) != (34893, 15)):
        raise ValueError("unexpected Tenrou reward IDs or iron guarantee")
    native = groups[str(number)]
    if len(native) != 5 or len({r["item"] for r in native}) != 5:
        raise ValueError("expected five distinct GU supplies")
    return main, reward_table(native, set())


def prepare_quests(native, quests):
    """Apply encounter-specific fields to both the ARC and loose quest files."""
    if [q.target for q in quests] != list(RANKS):
        raise ValueError("unexpected Duremudira quest set")
    for quest in quests:
        prepare_one(native, quest)


def prepare_one(native, quest):
    source, before, after = RANKS[quest.target]
    empty = reward_table([], set())
    primary, secondary = reward_lanes(quest.target, quest.main_rewards)
    if quest.source != source:
        raise ValueError("unexpected Duremudira template")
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
    # The stock template aliases QDL[12] (subquest) to the first main
    # lane. This hunt has no subquest. Do not inherit a second iron roll.
    if (qdl[232:248] != old.ljust(16, b"\0")
            or qdl[252:268] != main.encode("ascii").ljust(16, b"\0")):
        raise ValueError("unexpected additional or subquest reward link")
    empty_link = b"rem_000000".ljust(16, b"\0")
    links = bytearray(qdl)
    links[232:248] = links[252:268] = empty_link
    seen = set()
    cards = {}

    def patch(name, kind, unpack):
        if kind == MESSAGE:
            lang = name.split("\\", 1)[0]
            path = Path(*name.split("\\")).with_suffix(".gmd")
            original_card = unpack()
            if (lang not in LOCALES or path in cards
                    or name != rf"{lang}\quest\questData\questData_{quest.target}_{lang}"
                    or (native / path).read_bytes() != original_card):
                raise ValueError(f"invalid Duremudira quest card {name}")
            cards[path] = quest_card(quest.target, lang, original_card)
            return name, cards[path]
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
                return name, primary
            if leaf == extra:
                seen.add("second")
                return name, secondary
        if kind not in (EXT, LINK):
            return None
        was, now = (original, updated) if kind == EXT else (qdl, links)
        if kind in seen or unpack() != was:
            raise ValueError(f"duplicate or mismatched Duremudira resource {name}")
        seen.add(kind)
        return name, now

    packed = archive(dest, patch)
    if seen != {EXT, LINK, SUPPLY, "lane", "main", "second"} or len(cards) != len(LOCALES):
        raise ValueError(f"incomplete Duremudira quest {quest.target}")
    emit(native, dest.relative_to(native), packed)
    emit(native, loose.relative_to(native), updated)
    emit(native, link.relative_to(native), links)
    for path, card in cards.items():
        emit(native, path, card)
