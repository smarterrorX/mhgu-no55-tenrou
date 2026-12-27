"""Check No.55 item and weapon labels and the seven localized quest pages."""
import json
from struct import unpack_from

from tenrou import TIERS, parser
from frontier_quest import quest_messages
from gear.catalogue import DROPS
from quest import LOCALES, titles


def advances(romfs, lang):
    font = (romfs / f"nativeNX/{lang}/GUI/02_common/font/font_festa.gfd").read_bytes()
    assert font[:4] == b"GFD\0"
    count, = unpack_from("<I", font, 0x1C)
    name_length, = unpack_from("<I", font, 0x44)
    base = 0x48 + name_length + 1
    assert count and base + 20 * count <= len(font)
    return {chr(unpack_from("<I", font, pos)[0]): font[pos + 12]
            for pos in range(base, base + count * 20, 20)}


def quest_page(number, lang, data, widths):
    """Use conservative line budgets from stock quest pages at the original font size."""
    start, fields = quest_messages(data)
    assert data[:4] == b"GMD\0" and data[40:start] == f"questData_{number}\0".encode()
    title, goal, story, _, client, failure = titles(number)[lang]
    monster = LOCALES[lang][0]
    assert fields[:6] == [title, client, story, monster, goal, failure]
    lines = story.split("\r\n")
    assert 1 <= len(lines) <= 7 and all(lines)
    assert all("\n" not in line and "\r" not in line for line in (title, client, *lines))
    assert title and client and client != "MHF-Z"
    missing = set(title + client + monster + "".join(lines)) - widths.keys()
    assert not missing, (number, lang, sorted(missing))

    def width(line):
        return sum(widths[c] for c in line)

    actual = width(title), width(client), max(map(width, lines))
    assert width(monster) <= 240 and monster, (number, lang, monster)
    assert all(w <= limit for w, limit in zip(actual, (320, 240, 376), strict=True)), (number, lang, actual)
    if number == 11010017 and lang in ("chS", "chT"):
        expected = {"chS": "……猎人，我会点亮那十二盏灯，等你回来。",
                    "chT": "……獵人，我會點亮那十二盞燈，等你回來。"}
        assert lines[-3].endswith("希望！」") and "".join(lines[-2:]) == expected[lang]
    return (*actual, len(lines))


def verify_pages(romfs, native):
    for lang in LOCALES:
        widths = advances(romfs, lang)
        for tier in TIERS:
            path = f"{lang}/quest/questData/questData_{tier.number}_{lang}.gmd"
            quest_page(tier.number, lang, (native / path).read_bytes(), widths)


def verify(romfs, native):
    alphabet = set(advances(romfs, "chS"))

    def check(item, label):
        missing = set(label) - alphabet - set("\r\n")
        assert not missing, (item, sorted(missing))

    items = json.loads((native / "table/item/duremudira.json").read_bytes())["items"]
    for item in items:
        for name in ("name", "description"):
            check(item["id"], item[name]["chS"])

    seen = set()
    for path in (native / "table/equipment/weapon").glob("w*/no55.json"):
        for gear in json.loads(path.read_bytes())["equipments"]:
            key = gear["id"]
            # The extended W16/W17/W18 manifest rejects final_name.
            if key % 20 >= 16:
                assert "final_name" not in gear, key
            elif "forge_recipe" in gear:
                assert gear["final_name"] == gear["name"] + "【绝】", key
            seen.add(key)
            for name in ("name", "final_name", "details"):
                check(key, gear.get(name, ""))
            # GU page 2 in the equipment menu does not wrap the description.
            lines = gear["details"].splitlines()
            assert len(lines) <= 3 and all(len(line) <= 16 for line in lines), (key, lines)
    assert len(items) == 9 and {x["id"] for x in items} == DROPS | {30674}
    assert len(seen) == 51
    verify_pages(romfs, native)
    print(f"chS GFD: {len(alphabet)} entries, {len(items)} items, {len(seen)} weapons. "
          "Checked 21 quest pages against their localized font tables.")


if __name__ == "__main__":
    args = parser(__doc__, "romfs", "native").parse_args()
    verify(args.romfs, args.native)
