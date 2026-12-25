"""Read the GU Simplified Chinese glyph index and check packed No.55 labels."""
import json
from struct import unpack_from

from tenrou import parser


def verify(romfs, native):
    font = (romfs / "nativeNX/chS/GUI/02_common/font/font_festa.gfd").read_bytes()
    assert font[:4] == b"GFD\0"
    count, = unpack_from("<I", font, 0x1C)
    name_length, = unpack_from("<I", font, 0x44)
    base = 0x48 + name_length + 1
    assert count and base + 20 * count <= len(font)
    alphabet = {chr(unpack_from("<I", font, base + 20 * n)[0]) for n in range(count)}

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
    assert len(items) == 31 and len(seen) == 51
    print(f"chS GFD: {count} entries, {len(items)} items, {len(seen)} weapons, text fits GU rows.")


if __name__ == "__main__":
    args = parser(__doc__, "romfs", "native").parse_args()
    verify(args.romfs, args.native)
