"""Replay the enhanced roar/tremor handlers with GU's action state and release branches."""
from itertools import product

from tenrou import members, strikes, u16, u32
from tenrou_replay import contact_parser
from verify_toxin import QUEST, START, load

REACTION = r"player\mot\em114_00\reaction"
CASES = ((0x2BC420, 4, 15, 2), (0x2BCBAC, 1, 22, 0))


def bank(native):
    arc = native / "arc/enemy/em114_00.arc"
    data, = (load_member() for name, kind, _, _, load_member in members(arc.read_bytes())
             if kind == 0x76820D81 and name == REACTION)
    assert data[:6] == b"LMT\0C\0"
    frames = {}
    for i in range(u16(data, 6)):
        off = u32(data, 8 + 4 * i)
        if off:
            assert u32(data, off) == off + 64
            frames[i] = u32(data, off + 8)
    assert frames == {base + i: duration for base in (0, 128)
                      for i, duration in enumerate((269, 95, 279, 113))}, frames
    return frames


def damage(args):
    receive, g, h, armor = load(args)
    rows = strikes(args.native)
    checks = 0
    for index, skill, slot in [(50, 10, 15), (51, 14, 22)]:
        for rate, defence in product((6.1, 12., 20.5), (200, 441, 800, 1600)):
            for active in (None, 11, skill, 24 - skill):
                g.run(START, QUEST)
                hp, calls = receive(rows[index], active, defence=defence, hp=150, rate=rate)
                assert (hp == 150) == (active == skill), (index, rate, defence, active, hp, calls)
                assert calls == ([] if active == skill else [(slot, slot)])
                assert g.half(h + 10380) == 0 and not g.get(h + 10320) & 0x30
                assert g.half(armor + 842) == defence
                checks += 1
    print(f"{checks} enhanced power and immunity checks passed")


def run(args, enhanced):
    frames = bank(args.native)
    rows = strikes(args.native)
    receive, g, h, armor = load(args, enhanced)
    # GU's 53A06C -> 27C6A0 computes the packed IDs. Only replace the
    # renderer, audio, model loader and final request to leave the reaction.
    vt, manager, table, loader, res, release = g.get(h), *(g.alloc(n) for n in (16, 64, 4, 192, 4))
    g.put(0x2126A64, manager)
    g.put(manager, table)
    g.put(table + 48, loader)
    g.put(res + 80, 1)
    g.put(vt + 188, 0x27C6A0)
    g.put(vt + 2004, release)
    g.put(h + 240, res)
    played, exit_actions = [], []

    def motion(actor, layer, clip, _):
        assert actor == h and layer == 0
        g.write(h + 1204, "HB", clip, 0)
        played.append(clip)
        return 1

    def resource(mgr, kind, path, flags):
        assert mgr == manager and kind == 0x2125210 and flags == 1
        assert bytes(g.cpu.mem_read(path, len(REACTION) + 1)) == REACTION.encode() + b"\0"
        return res

    g.stub(loader, resource)
    g.stub(release, lambda actor, group, slot, _: exit_actions.append((actor, slot)) or 0)
    g.replace(0xB49E54, lambda ptr, slot, *_: int(ptr == res and slot in frames))
    g.replace(0x957400, lambda actor, ptr, index, _: g.put(actor + 3844 + 4 * index, ptr) or 0)
    g.replace(0x954640, motion)
    for pc in (0x281998, 0x282FD8, 0x2A25A8, 0x53AA84):
        g.replace(pc)
    for off in (1132, 1848):
        g.put(vt + off, g.get(vt + 152))

    def arm(index):
        # The contact harness refreshes the hunter for each hit. Restore
        # only the model and occupied banks, never the accepted hit ring.
        banks = bytes(g.cpu.mem_read(h + 3844, 64))
        hp, calls = receive(rows[index], None, defence=1600, hp=150, rate=6.1)
        slot = 15 if index == 50 else 22
        assert 0 < hp < 150 and calls == [(slot, slot)], (index, hp, calls)
        assert g.half(armor + 842) == 1600 and g.half(h + 10380) == 0
        g.put(h + 240, res)
        g.cpu.mem_write(h + 3844, banks)

    def start(action, weapon=3, female=0, hp=None, area=1):
        played.clear()
        exit_actions.clear()
        g.put(h + 4, 0)
        g.put(h + 1204, 0)
        g.write(h + 4180, "B", area)
        if hp is not None:
            g.write(h + 5078, "H", hp)
        g.write(h + 9478, "H2xH", 64, action)
        g.write(armor + 1236, "B3xB", weapon, female)

    for index, (pc, grade, action, first) in enumerate(CASES, 50):
        # A 64:15/22 action by itself is insufficient. Same-grade
        # non-Tenrou contacts and newer ring entries must fall through.
        start(action, hp=150)
        g.run(pc, h, grade)
        assert not played
        g.put(receive.enemy + 46576, 113)
        arm(index)
        g.put(receive.enemy + 46576, 114)
        start(action)
        g.run(pc, h, grade)
        assert not played
        arm(index)
        cursor = (g.cpu.mem_read(h + 12776, 1)[0] + 19) % 20
        serial = h + 12778 + 2 * cursor
        g.write(serial, "H", g.half(serial) ^ 1)
        start(action)
        g.run(pc, h, grade)
        assert not played
        arm(51 if index == 50 else 50)
        start(action)
        g.run(pc, h, grade)
        assert not played
        arm(index)
        g.run(START, QUEST)
        start(action)
        g.run(pc, h, grade)
        assert not played
        for weapon, hp, area, slot, strength in (
            (5, 150, 1, action, grade), (15, 150, 1, action, grade),
            (255, 150, 1, action, grade), (1, 0, 1, action, grade),
            (1, 150, 0, action, grade), (1, 150, 1, 9, grade), (1, 150, 1, action, 0),
        ):
            arm(index)
            start(slot, weapon, hp=hp, area=area)
            g.run(pc, h, strength)
            assert not played
        for i in range(8, 16):
            g.put(h + 3844 + 4 * i, res + i)
        arm(index)
        start(action)
        g.run(pc, h, grade)
        assert not played
        g.put(h + 3844 + 4 * 11, 0)
        for female, weapon in product(range(2), (*range(5), *range(6, 15))):
            arm(index)
            start(action, weapon, female)
            g.run(pc, h, grade)
            if enhanced != 1:
                assert not played
                continue
            base = 11 * 256 + 128 * female + first
            assert played == [base], (pc, played, g.logs[-2:])
            g.run(pc, h, grade)
            assert not exit_actions and played == [base]
            g.write(h + 1206, "B", 4)
            g.run(pc, h, grade)
            assert played == [base, base + 1]
            g.run(pc, h, grade)
            assert not exit_actions
            g.write(h + 1206, "B", 4)
            g.run(pc, h, grade)
            assert exit_actions == [(h, 12)], exit_actions
            assert all(g.get(h + 3844 + 4 * i) == res + i for i in range(8, 16) if i != 11)
            # Re-enter the same action without receiving another shell.
            start(action, weapon, female)
            g.run(pc, h, grade)
            assert not played
    print(f"mode {enhanced}: 2 actions x 2 models x 14 weapons and 26 fallback cases passed")


if __name__ == "__main__":
    args = contact_parser(__doc__).parse_args()
    damage(args)
    for mode in (0, 1, 2):
        run(args, mode)
