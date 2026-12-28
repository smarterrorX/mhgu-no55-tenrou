"""Replay GU 1.4 item checks, tower gates and stairs with the actual encounter NRO."""

from pathlib import Path
import struct

from tenrou import PLUGIN, TIERS, packaged_quest
from tenrou_replay import TenrouGame, boot, decode_boss, replay_parser
from gu_replay import MANAGER, QUEST, SDK_NRO, STACK, arm
from unicorn import UC_HOOK_CODE, UC_HOOK_INTR

QUESTS = tuple(t.number for t in TIERS)
SELECT, CAN_USE, UPDATE, FINISH = 0x28802C, 0x2F9238, 0x39F8B8, 0x6A1674
IGNORE_PUSH = 0x281920
SUPPORT = 0x12188DC
START, REWARD = 0x3ABC00, 0x3A9E38
HOOKS = {SELECT, CAN_USE, SUPPORT, UPDATE, FINISH, START, REWARD}


def load_battle_ball(g, path):
    """Optionally initialize the 270 edition and locate its item resolver."""
    def query(cpu, _number, _):
        assert g.get(cpu.reg_read(arm.UC_ARM_REG_PC) - 4) == 0xEF000006  # svcQueryMemory
        out = cpu.reg_read(arm.UC_ARM_REG_R0)
        address = cpu.reg_read(arm.UC_ARM_REG_R2)
        for begin, end, perms in cpu.mem_regions():
            if begin <= address <= end:
                cpu.mem_write(out, struct.pack("<QQIIIII", begin, end + 1 - begin, 3, 0, perms, 0, 0))
                cpu.reg_write(arm.UC_ARM_REG_R0, 0)
                return
        cpu.reg_write(arm.UC_ARM_REG_R0, 1)

    handler = g.cpu.hook_add(UC_HOOK_INTR, query)
    exports = g.load(path, 0x6000000)
    g.run(exports["forge_onLoad"], MANAGER)
    g.run(exports["forge_onInit"], MANAGER)
    g.cpu.hook_del(handler)
    assert 0x2F80F8 in g.hooks, "expected Battle Ball 270's animation resolver"
    print(f"Loaded Battle Ball with {len(g.hooks)} hooks.")
    return g.hooks[0x2F80F8]


def check_carts(g, number):
    """Exercise retail startup, faint processing and the actual zenny credit."""
    c = g.cpu
    desc = g.get(QUEST + 164)
    limit = c.mem_read(desc + 19, 1)[0]
    assert limit == 5 and not g.get(desc + 56)
    assert g.get(desc + 8) == number
    scene = g.get(0x188CA48)
    selector = g.get(0x188AE38)
    online = False

    stub = g.replace
    # Execute the native budget calculation and post-hook. Skip subsequent
    # unrelated monster placement, weather and random initialization.
    def skip_to_return(cpu, *_):
        cpu.reg_write(arm.UC_ARM_REG_PC, 0x3ACC10)

    c.hook_add(UC_HOOK_CODE, skip_to_return, begin=0x3ABD30, end=0x3ABD30)
    stub(0x227A98, lambda *_: int(online))
    stub(0x3F8634, lambda *_: 1)
    stub(0x227B3C, lambda manager, kind, *_: 1 if kind == 85 else 0)
    stub(0x215AA0, lambda *_: 0)  # transport only, keep GU's packet builder
    for pc in (0x3F8398, 0x3A980C, 0x65DF24, 0x275A30, 0x3C0C30):
        stub(pc, lambda *_: 0)
    result, tally = g.alloc(512), g.alloc(256)
    stub(0x65CB3C, lambda *_: tally)
    g.put(0x188B458, g.alloc(3100))
    wallet = g.get(0x1897F78) + 36

    def start(count, ident=number, pay=0):
        nonlocal online
        online = count > 1
        c.mem_write(selector + 3414, bytes((0, 0, count)))
        c.mem_write(selector + 55128, b"\x00")
        c.mem_write(scene + 161, b"\x00")
        g.put(QUEST + 224, ident)
        g.put(desc + 8, ident)
        c.mem_write(desc + 19, bytes((limit if ident == number else 3,)))
        g.put(desc + 56, pay)
        c.mem_write(QUEST + 80, bytes(16))
        c.mem_write(QUEST + 5728, bytes(16))
        g.put(QUEST + 76, 4)
        g.put(QUEST + 80, 2)
        g.run(START, QUEST)
        assert c.mem_read(QUEST + 5736, 1)[0] == count

    def credit(expected):
        # Success at this cart count. Preserve the active state for the next
        # faint, and run 38A950 through division and the 523150 wallet add.
        c.mem_write(tally, bytes(256))
        g.put(wallet, 10000)
        g.put(QUEST + 80, 4)
        assert g.run(0x3AE21C, QUEST) == 1
        g.run(0x38A950, result)
        assert g.get(tally + 92) == g.get(tally + 108) == expected
        assert g.get(wallet) == 10000 + expected
        g.put(QUEST + 80, 2)

    # Controls on a different quest: reproduce first-faint failure with
    # zero zenny, and preserve a paid hunt's full budget and split.
    start(1, 10334)
    assert g.run(0x3AE260, QUEST) == 1
    g.run(0x3A9BB8, QUEST, 0, 0)
    assert c.mem_read(QUEST + 80, 1)[0] == 5
    start(2, 10334, 300)
    assert g.run(REWARD, QUEST) == 300 and g.get(QUEST + 196) == 100
    credit(150)
    g.run(0x3A9BB8, QUEST, 1, 1)
    credit(100)

    for count in range(1, 5):
        start(count)
        assert g.get(QUEST + 196) == 1 and c.mem_read(QUEST + 5737, 1)[0] == limit
        for remaining in range(limit, 0, -1):
            i = limit - remaining
            assert g.get(QUEST + 192) == remaining and g.run(REWARD, QUEST) == 0
            assert g.run(0x3AE260, QUEST) == int(remaining == 1)
            credit(0)
            # Offline local event or online receipt from a party slot.
            g.run(0x3A9BB8, QUEST, int(online), (i + 1) % count)
            assert c.mem_read(QUEST + 5738, 1)[0] == i + 1
            assert g.get(QUEST + 192) == remaining - 1
            if remaining > 1:
                assert g.get(QUEST + 76) == 4 and g.get(QUEST + 80) == 2
                assert not c.mem_read(scene + 161, 1)[0]
        if online:
            assert g.get(QUEST + 76) == 5 and g.get(QUEST + 140) & 255 == 5
        else:
            assert g.get(QUEST + 80) & 255 == 5
    start(2)
    for left in range(limit, -1, -1):
        g.run(0x3A9BB8, QUEST, 2, 1)
        assert g.get(QUEST + 192) == left  # insurance only saves the first
        if left:
            assert g.get(QUEST + 76) == 4 and g.get(QUEST + 80) == 2
    assert g.get(QUEST + 76) == 5 and g.get(QUEST + 140) & 255 == 5
    print("Native 1-4 hunter five-faint budget, insurance, failure, zero zenny and paid controls passed.")


def replay(args, number, *, species=114, companion=None):
    g = TenrouGame(args.elf.read_bytes())

    def byte(address, value):
        g.cpu.mem_write(address, bytes([value]))

    def position(actor, x=6952., y=0., z=-508.):
        g.cpu.mem_write(actor + 64, struct.pack("<3f", x, y, z))

    def xyz(actor):
        return struct.unpack("<3f", g.cpu.mem_read(actor + 64, 12))

    def push_time(actor):
        return struct.unpack("<f", g.cpu.mem_read(actor + 5292, 4))[0]

    io, draw = g.alloc(2048), g.alloc(128)
    g.cpu.mem_write(io + 8, struct.pack("<2f", 960., 540.))
    messages = []

    def measure(out, begin, end, _):
        messages.append(bytes(g.cpu.mem_read(begin, end - begin)).decode())
        g.cpu.mem_write(out, struct.pack("<2f", 120., 14.))
        return out

    imgui = {
        "igGetIO_Nil": lambda *_: io,
        "igGetBackgroundDrawList_Nil": lambda *_: draw,
        "igCalcTextSize": measure,
        "ImDrawList_AddRectFilled": lambda *_: 0,
        "ImDrawList_AddText_Vec2": lambda *_: 0,
    }
    g.prepare(HOOKS)
    resolver = load_battle_ball(g, args.battle_ball) if args.battle_ball else 0x2F80F8
    plugin = args.plugin or args.native / "plugins/em114_duremudira.nro"
    for base, path in ((0x9000000, args.sdk), (0x5000000, plugin)):
        assert HOOKS.isdisjoint(g.hooks)
        exports = g.load(path, base, imgui)
        g.run(exports["forge_onLoad"], MANAGER)
        g.run(exports["forge_onInit"], MANAGER)
    assert HOOKS <= g.trampolines.keys(), g.logs
    render = exports["forge_onImGuiFreeRender"]

    if companion is None:
        assert species == 114 and number in QUESTS
        g.decode(args.native, number)
        wrong_quest = QUESTS[(QUESTS.index(number) + 1) % len(QUESTS)]
    else:
        # The same stage controller must distinguish the active target from
        # the tower host. The companion is not a second boss in the quest.
        assert species != 114 and number not in QUESTS
        boot(g, companion, 0x5400000)
        assert any(f"em{species:03}_00 registered" in line for _, line in g.logs)
        decode_boss(g, packaged_quest(args.native, number), number, map_id=87, species=species,
                    native=args.native, position=(-114., 10000., -257.))
        wrong_quest = QUESTS[-1]
    desc = g.get(QUEST + 164)
    g.put(QUEST + 224, number)
    g.put(QUEST + 76, 4)
    byte(QUEST + 80, 2)
    scene, stage, players, selector = (g.alloc(n) for n in (300, 1024, 400, 65536))
    g.put(0x188CA48, scene)
    g.put(0x18977A0, stage)
    g.put(0x1885B58, players)
    g.put(0x188AE38, selector)
    g.put(scene + 28, 5)
    byte(scene + 73, 1)
    byte(scene + 165, 8)
    clock = g.alloc(128)
    g.put(0x2126764, clock)
    g.cpu.mem_write(clock + 56, struct.pack("<f", 30.))
    g.put(0x1896F5C, g.alloc(7200))
    door = g.alloc(600)
    g.put(stage + 540, door)
    g.put(stage + 636, 1)
    byte(door + 386, 1)
    byte(door + 392, 1)
    byte(door + 389, 1)
    vtable, dtype, status = g.alloc(1800), g.alloc(4), g.alloc(4)
    g.put(vtable + 1464, resolver)
    g.put(vtable + 20, dtype)
    g.stub(dtype, lambda *_: 0x1886BB8)
    for offset in (624, 784, 1704):
        g.put(vtable + offset, status)
    gauge, spend = g.alloc(4), g.alloc(4)
    g.put(vtable + 1136, gauge)
    g.put(vtable + 776, spend)
    used = []
    g.stub(gauge, lambda *_: 1)
    g.stub(spend, lambda actor, move, *_: used.append(move))
    g.stub(0xE8CE4, lambda *_: 1)
    hunters = [g.alloc(16000) for _ in range(4)]
    local, peer = hunters[:2]
    g.stub(0x276278, lambda *_: local)
    for actor in hunters:
        g.put(actor, vtable)
        g.put(actor + 5068, 1)
        g.put(actor + 5078, 100)
        byte(actor + 4180, 1)
        position(actor)
    byte(QUEST + 5736, 2)
    g.put(players + 28, local)
    g.put(players + 32, peer)
    for pc in (status, 0x2A702C, 0x283060, 0x2A98AC, 0x2A80E8, 0x227B3C, 0x227BA8,
               0x65DD68, 0x5543D4, 0x3AF2CC, 0x3C300C, 0x55E2BC, 0x526F70, 0x3BCF68, 0x3B5B28):
        g.stub(pc, lambda *_: 0)
    out = g.alloc(4)
    bag = g.alloc(512)
    g.put(0x18584B8, bag)
    chosen = g.alloc(4)

    def select(item, blocked):
        # Replay the actual item command through its stack query, stopping on
        # either the native failure branch or the entry of vtable slot +1464.
        g.put(bag + 26, item | (5 << 16))
        g.put(chosen, item)
        g.put(STACK + 0x90, chosen)
        g.cpu.reg_write(arm.UC_ARM_REG_R4, local)
        g.run(0x2EB9CC, until=0x2EBDC0 if blocked else resolver, count=1500)
        assert g.cpu.reg_read(arm.UC_ARM_REG_R6) == (0 if blocked else bag + 26)
        assert g.get(bag + 26) == item | (5 << 16)

    def support(move, animation):
        # GU's command itself must decline Far-cat-ster without spending gauge.
        used.clear()
        before, after = g.alloc(4), g.alloc(4)
        ok = g.run(0x1218204, local, before, after, out, 0, move)
        assert bool(ok) == bool(animation)
        assert (g.half(before), g.half(after)) == ((16, animation) if animation else (255, 255))
        assert used == ([move] if animation else [])

    byte(scene + 73, 0)
    byte(local + 4180, 0)
    position(local, 1270., 0., -247.)
    g.run(UPDATE, QUEST)
    for _ in range(9):
        g.run(render)
    assert not messages
    select(270, False)
    assert g.run(SUPPORT, local, 49) & 8
    support(49, None)
    byte(scene + 73, 1)
    byte(local + 4180, 1)
    position(local)
    for offset, wrong, correct in ((QUEST + 224, wrong_quest, number), (desc + 8, 10334, number),
                                   (desc + 16, 71, 87), (desc + 16, 72, 87), (desc + 16, 74, 87), (scene + 28, 0, 5)):
        write = byte if offset == desc + 16 else g.put
        write(offset, wrong)
        g.run(UPDATE, QUEST)
        assert xyz(local) == xyz(peer)
        support(49, 85)
        for item in (77, 270, 1735, 257):
            assert g.run(CAN_USE, local, item, out) == 1
            select(item, False)
        write(offset, correct)
    for item in (77, 270, 1735):
        assert g.run(CAN_USE, local, item, out) == 0
        select(item, True)
    select(257, False)
    select(2978, False)
    assert g.run(SUPPORT, local, 49) & 8
    support(49, None)
    support(47, 84)
    assert g.run(CAN_USE, local, 257, out) == 1
    position(local, 4600., 123., -505.)
    g.run(UPDATE, QUEST)
    g.run(render)
    assert not messages
    assert xyz(local) == (4200., 123., -505.) and xyz(peer) == (6952., 0., -508.)
    assert not g.run(0x501104, stage, 1, 1)
    position(local, 850., 0., -275.)
    g.run(UPDATE, QUEST)
    assert not g.run(IGNORE_PUSH, local)

    # The local actor must faint, return to camp alive, then actually re-enter.
    timer = local + 11072
    assert g.get(timer) == 0
    for existing in (0., 120.):
        # A peer's faint and a normal area change are not a local cart.
        g.put(peer + 5078, 0)
        g.run(UPDATE, QUEST)
        g.put(peer + 5078, 100)
        byte(scene + 73, 0)
        byte(local + 4180, 0)
        g.run(UPDATE, QUEST)
        byte(scene + 73, 1)
        byte(local + 4180, 1)
        g.run(UPDATE, QUEST)
        assert g.get(timer) == 0
        g.put(local + 5078, 0)
        g.run(UPDATE, QUEST)
        byte(scene + 73, 0)
        byte(local + 4180, 0)
        g.put(local + 5078, 100)
        g.run(UPDATE, QUEST)
        assert not g.get(timer)
        byte(scene + 73, 1)
        g.run(UPDATE, QUEST)
        assert not g.get(timer)
        byte(local + 4180, 1)
        g.cpu.mem_write(timer, struct.pack("<f", existing))
        g.run(UPDATE, QUEST)
        assert struct.unpack("<f", g.cpu.mem_read(timer, 4))[0] == max(90., existing)
        assert g.get(peer + 11072) == 0
        g.put(timer, 0)
        g.run(UPDATE, QUEST)
        assert not g.get(timer)
    print("Local cart re-entry grants once, never on first entry, peer faint, ordinary transition or area mismatch.")
    print("Item, Prowler, quest restriction, gate and remote actor checks passed.")

    controller = g.alloc(224)
    # 692AC stores absent slots, not present ones. This is a separate
    # manager from sPlayer and a stale actor may survive a roster change.
    roster = g.alloc(9648)
    g.put(0x1851FE0, roster)
    g.put(roster + 9644, 15 ^ 3)
    g.put(controller + 188, 1200)
    g.put(QUEST + 236, 0x129)
    g.put(QUEST + 240, species)

    def wait():
        before = g.get(QUEST + 80)
        g.run(FINISH, controller)
        assert g.get(QUEST + 80) == before
        assert g.get(controller + 188) == 1200 and g.get(controller + 4) == 0

    wait()
    wrong_species = 113 if species == 114 else 114
    for state, flags, target in ((5, 0x129, species), (3, 0x109, species),
                                 (3, 0x169, species), (3, 0x129, wrong_species)):
        byte(QUEST + 80, state)
        g.put(QUEST + 236, flags)
        g.put(QUEST + 240, target)
        g.run(UPDATE, QUEST)
        assert not g.run(0x501104, stage, 1, 1)
        assert not g.run(IGNORE_PUSH, local)
        wait()

    # Derive the native slay timeout from the actual quest description.
    sender = g.alloc(6144)
    g.put(sender + 164, desc)
    g.put(sender + 224, number)
    byte(sender + 80, 3)
    g.run(0x3A24AC, sender, 12000)
    assert g.get(sender + 208) == 60 * 30

    # Replay GU's receive path, including the receiver's absent +81 sender flag.
    packet = g.alloc(52)
    g.put(packet, 12000)
    g.put(packet + 4, 0x129)
    g.put(packet + 8, species)
    byte(packet + 40, 3)
    byte(packet + 42, 1)
    g.put(packet + 44, g.get(sender + 208))
    g.put(QUEST + 80, 2)
    assert g.run(0x3A9490, QUEST, packet) == 1
    assert g.half(QUEST + 80) == 3 and g.get(QUEST + 208) == 1800
    # A carted hunter can receive the win before respawning or entering area 1.
    for actor_area, scene_area, hp in ((1, 1, 0), (0, 0, 100), (0, 1, 100), (1, 0, 100)):
        byte(local + 4180, actor_area)
        byte(scene + 73, scene_area)
        g.put(local + 5078, hp)
        g.run(UPDATE, QUEST)
        assert not g.run(IGNORE_PUSH, local)
        wait()
    byte(scene + 73, 1)
    g.run(UPDATE, QUEST)
    assert g.run(0x501104, stage, 1, 1)
    assert xyz(local) == (850., 0., -275.)
    assert g.run(IGNORE_PUSH, local) and push_time(local) == 4.
    assert not g.run(IGNORE_PUSH, peer) and g.get(local + 11072) == 0
    g.cpu.mem_write(local + 5292, struct.pack("<f", 24.))
    g.run(UPDATE, QUEST)
    assert push_time(local) == 24.
    g.put(local + 5292, 0)
    position(local)
    g.run(UPDATE, QUEST)
    assert not g.run(IGNORE_PUSH, local)
    g.run(render)
    assert not messages
    assert xyz(local) == (6952., 0., -508.)
    for x, y, z in ((6243., 0., -508.), (6952., 0., 201.), (6952., -61., -508.),
                    (6952., 1551., -508.), (float("nan"), 0., -508.)):
        position(peer, x, y, z)
        wait()
    position(peer)
    for live in (0, 1, 5, 7):
        g.put(roster + 9644, 15 ^ live)
        wait()
    g.put(roster + 9644, 15 ^ 3)
    g.put(players + 32, local)  # two slots pointing at one hunter
    wait()
    g.put(players + 28, hunters[2])
    g.put(players + 32, peer)  # no local hunter
    wait()
    g.put(players + 28, local)
    byte(door + 392, 0)  # no registered exit despite matching actors
    wait()
    byte(door + 392, 1)
    for address, temporary, original in ((peer + 4180, 0, 1), (scene + 73, 0, 1), (stage + 420, 2, 0),
                                         (QUEST + 5736, 1, 2), (QUEST + 5736, 0, 2)):
        byte(address, temporary)
        wait()
        byte(address, original)
    for address, temporary, original in ((peer + 5078, 0, 100), (players + 32, 0, peer)):
        g.put(address, temporary)
        wait()
        g.put(address, original)

    for size in range(1, 5):
        mask = (1 << size) - 1
        live = mask if size > 1 else 0
        g.put(roster + 9644, 15 ^ live)
        for index, actor in enumerate(hunters):
            g.put(players + 28 + 4 * index, actor if index < size else 0)
        byte(QUEST + 5736, size)
        g.put(controller + 4, 0)
        g.put(controller + 188, 1200)
        byte(QUEST + 80, 3)
        byte(QUEST + 81, 4 if size == 1 else 0)
        position(local, 6244.)
        if size == 4:
            g.put(roster + 9644, 2)  # all four actors alive, slot 1 is disconnected
            wait()
            g.put(roster + 9644, 0)
            byte(hunters[3] + 4180, 0)
            wait()
            byte(hunters[3] + 4180, 1)
            position(hunters[3], 850., 0., -275.)
            wait()
            position(hunters[3])
            position(hunters[2], 6952., 1550., 200.)
            position(peer, 6952., -60., -1216.)
        before_log = len(g.logs)
        g.run(FINISH, controller)
        assert g.get(QUEST + 80) & 255 == 4
        assert g.get(controller + 4) == 1 << 24 and g.get(controller + 188) == 30
        assert g.get(QUEST + 208) == 1800
        stamps = [msg for _, msg in g.logs[before_log:] if "[em114-stairs]" in msg]
        assert len(stamps) == 1 and (
            f"quest={number} local=0 expected={size} live={live} present={mask} inside={mask} "
            "remaining=1200 timer=30 quick=true xyz="
        ) in stamps[0], stamps
    print("Native peer success, gate, timer fallback and 1-4 hunter stair checks passed.")

    # The fourth hunter remains at camp. GU must start its regular success
    # sequence after the full minute, including the usual 15-second cue.
    byte(QUEST + 80, 3)
    byte(hunters[3] + 4180, 0)
    fallback = g.alloc(224)
    g.run(0x6A0EB4, fallback)
    assert g.get(fallback + 188) == 1800
    g.cpu.mem_write(clock + 104, struct.pack("<f", 1.))
    for remaining in range(1799, 0, -1):
        g.run(0x6A11C8, fallback)
        assert g.get(fallback + 188) == remaining and g.get(QUEST + 80) & 255 == 3
    g.run(0x6A11C8, fallback)
    assert g.get(fallback + 188) == 450 and g.get(QUEST + 80) & 255 == 4
    assert any("expected=4 live=15 present=15 inside=7 remaining=0 timer=450 quick=false" in msg
               for _, msg in g.logs)
    print("Native one-minute slay countdown with a hunter missing passed.")

    if species == 115 and companion is not None:
        for after_slay in (False, True):
            # No em114 actor tick. Only the paired host's normal quest update
            # can remember the original party. Retain the actual starter count.
            byte(QUEST + 5736, 4)
            byte(QUEST + 80, 2)
            byte(QUEST + 81, 0)
            for index, hunter in enumerate(hunters):
                g.put(players + 28 + index * 4, hunter)
                byte(hunter + 4180, 1)
                position(hunter, 850., 0., -275.)  # on the arena side of the gate
            g.put(roster + 9644, 0)
            for _ in range(16):
                g.run(UPDATE, QUEST)
            if not after_slay:
                g.put(roster + 9644, 2)
                g.run(UPDATE, QUEST)
            byte(QUEST + 80, 3)
            g.put(QUEST + 236, 0x129)
            g.put(QUEST + 240, species)
            g.put(controller + 4, 0)
            g.put(controller + 188, 1200)
            g.run(UPDATE, QUEST)
            if after_slay:
                g.put(roster + 9644, 2)
                g.run(UPDATE, QUEST)
            assert xyz(local) == (850., 0., -275.)
            wait()  # the party has not entered the stair volume yet
            for hunter in hunters:
                position(hunter)
            wait()  # slot 1 is gone, but its character is still present
            g.put(players + 32, 0)
            byte(hunters[3] + 4180, 0)
            wait()  # one survivor is still in camp
            byte(hunters[3] + 4180, 1)
            g.put(roster + 9644, 6)
            wait()  # another seat is missing from the live mask only
            g.put(roster + 9644, 2)
            before_log = len(g.logs)
            g.run(FINISH, controller)
            assert g.get(QUEST + 80) & 255 == 4
            assert g.get(controller + 4) == 1 << 24 and g.get(controller + 188) == 30
            stamps = [msg for _, msg in g.logs[before_log:] if "[em114-stairs]" in msg]
            assert len(stamps) == 1 and (
                f"quest={number} local=0 expected=4 live=13 present=13 inside=13 "
                "remaining=1200 timer=30 quick=true xyz="
            ) in stamps[0], stamps
            g.put(players + 32, peer)
            g.put(roster + 9644, 0)
            # Starting the clear at the arena centre grants four frames of
            # body pass-through. Finish this fixture before simulating a new
            # live quest on the same guest; the next test owns its own timer.
            assert push_time(local) == 4. and not push_time(peer)
            g.put(local + 5292, 0)
            print("District II 4→3 stairs and four controls, after_slay =", after_slay)

    # Exercise the actual GU push dispatcher. Supply one nearby monster and
    # observe dispatches at its body solver without simulating mesh geometry.
    active, enemy, context = g.alloc(4), g.alloc(6000), g.alloc(32)
    g.put(vtable + 136, active)
    g.stub(active, lambda *_: 1)
    g.put(enemy, vtable)
    g.put(enemy + 5160, g.alloc(1500))
    byte(enemy + 4180, 1)
    g.put(0x1857830, g.alloc(9000))
    g.stub(0x276748, lambda mgr, slot, *_: local if slot == 0 else 0)
    g.stub(0x5CEB4, lambda mgr, slot, *_: enemy if slot == 0 else 0)
    g.stub(0x7E174, lambda *_: 0)
    g.stub(0x49240, lambda *_: 0)
    g.stub(0x27BCD0, lambda *_: 1)
    calls = []
    g.stub(0x17CF40, lambda mgr, hunter, mob, *_: calls.append((hunter, mob)))
    position(local, 850., 0., -275.)
    for state in (2, 3):
        calls.clear()
        byte(QUEST + 80, state)
        g.run(UPDATE, QUEST)
        g.run(0x17C9D0, context)
        assert calls == ([(local, enemy)] if state == 2 else [])
    print("Native body push dispatch, remote isolation and post-cart return checks passed.")
    check_carts(g, number)


def main():
    parser = replay_parser(__doc__)
    parser.add_argument("--native", type=Path, default=PLUGIN / "dist/em114-duremudira/romfs/nativeNX")
    parser.add_argument("--plugin", type=Path, help="Override the NRO in the packaged nativeNX")
    parser.add_argument("--sdk", type=Path, default=SDK_NRO)
    parser.add_argument("--battle-ball", type=Path, help="Also load a local 270 edition battle_ball.nro")
    args = parser.parse_args()
    for number in QUESTS:
        print(f"Tenrou quest {number}")
        replay(args, number)


if __name__ == "__main__":
    main()
