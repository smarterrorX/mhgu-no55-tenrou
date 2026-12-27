"""Use the GU 1.4 hit dispatcher, rate field, SDK loadout and both hand anchors."""
from pathlib import Path
import math
import struct
from tenrou_replay import TenrouGame, boot, replay_parser
from verify_forge import prepare, SAVE, character_save, select_character
from verify_strike_hitzones import retail_hdp, damage_target
from verify_style import api_for
from unicorn import UC_HOOK_CODE
from unicorn.arm_const import UC_ARM_REG_SP

UPDATE, RESET = 0x39F8B8, 0x9D67C
HOOKS = {0x178030, 0x1748A8, 0x17885C, 0x16C0C0, 0x170968, 0x9D6F8, 0xC0528, RESET}


def fixture(args, equipment=16700, rank=0, *, controllers=None, reverse=False, style=None):
    g, _, _ = prepare(args.elf.read_bytes(), args.sdk, args.native, HOOKS,
                      controllers=controllers, reverse=reverse)
    TenrouGame.prepare(g, HOOKS)
    boot(g, args.plugin, 0x5000000)
    assert {0x170968, UPDATE, 0x9D6F8, 0xC0528} <= g.hooks.keys(), g.logs[-4:]
    def replace(p, f=lambda *_: 0):
        if p in g.traps:
            g.cpu.hook_del(g.traps.pop(p))
        g.stub(p, f)
    def write(p, fmt, *values):
        g.cpu.mem_write(p, struct.pack('<'+fmt, *values))
    g.replace, g.write = replace, write
    kind, selected, vtable = style or (0, 0, 0x1749A88)
    g.files[SAVE] = character_save({kind: selected} if selected else {}, equipment=equipment, upgrade=rank)
    select_character(g, 0)
    mgr, actor, vt = g.get(0x1885B58), g.alloc(25000), g.alloc(2224)
    equip = mgr + 124
    g.put(mgr + 28, actor)
    write(equip + 1236, 'B', kind)
    g.cpu.mem_write(vt, bytes(g.cpu.mem_read(vtable, 2224)))
    g.put(actor, vt)
    g.put(actor + 5060, equip)
    g.put(actor + 5068, 1)
    g.put(actor + 5104, 3)
    g.put(equip + 800, 200)
    write(actor + 5078, "h", 150)
    write(actor + 10057, "B", 1)
    write(actor + 9478, "H2xH", 16, 0x8013)
    replace(0x276278, lambda *_: actor)
    for addr in (0x3F8398, 0x887648, 0x887660, 0x27B918, 0x2AD288, 0x27C90C, 0x2864D4,
                 0x2864E0, 0xBAD1C, 0x1720D4, 0x3A8D68, 0x2864C4):
        replace(addr)
    replace(0x65FA04, lambda *_: 0x800)
    replace(0x13EFDC4, lambda dest, n, *_: g.cpu.mem_write(dest, bytes(n)))
    quest = g.alloc(8200)
    g.put(0x188AD90, quest)
    g.put(quest + 224, 10101)
    g.put(quest + 80, 2)
    g.put(g.get(0x188CA48) + 28, 5)
    replace(g.originals.get(UPDATE, UPDATE))
    g.run(0x29B12C, actor, 255, 255)
    m, status, table, part, collision, _ = damage_target(g, vt, native_affinity=True)
    for addr in (0x178030, 0x710F0):
        g.cpu.hook_del(g.traps.pop(addr))
    g.put(m + 46576, 57)
    g.put(table + 1036, 0x9D8B4)
    channels = g.alloc(3)
    g.cpu.mem_write(channels, bytes([0, 1, 255]))
    g.put(g.get(m + 30188) + 108, channels)
    zone = g.run(0xBAB60, m, 0)
    shape, shape_vt, lookup, group, rows, entry = (g.alloc(n) for n in (112, 72, 4, 12, 4, 32))
    g.put(shape, shape_vt)
    g.put(shape_vt + 68, lookup)
    g.stub(lookup, lambda *_: group)
    g.put(group + 4, 1)
    g.put(group + 8, rows)
    g.put(rows, entry)
    sphere = struct.pack("<B3x7f", 1, 5., 0., 0., 0., 0., 0., 0.)
    g.cpu.mem_write(collision + 28, sphere)
    g.cpu.mem_write(collision + 8240, sphere)
    roster = g.alloc(12000)
    g.put(0x1851FE0, roster)
    g.put(roster + 28 + 4 * 7, m)  # sparse
    write(m + 46585, 'B', 1)
    write(m + 30290, 'B', 1)
    write(status + 416, 'B', 1)
    write(status + 438, 'H', 321)
    write(status + 904, 'f', 0.50)
    write(status + 912, 'f', 1.)
    g.put(status + 880, 30000)
    g.put(status + 884, 30000)
    g.cpu.mem_write(zone, bytes([60, 20, 10, 0, 0, 0, 0, 0, 100]))
    row = g.alloc(56)
    g.cpu.mem_write(row, retail_hdp(0)[72:128])
    events = []
    listener = g.alloc(4)
    replace(listener, lambda ev,*_: events.append(struct.unpack("<fI5xB", g.cpu.mem_read(ev+12,14))))
    assert g.run(g.get(api_for(g, b"mhgu::HunterDamageV2", b"HDM2")), listener)
    g.contact_test = (shape, entry, collision, events)
    def read_rate():
        return struct.unpack('<f', g.cpu.mem_read(status+904,4))[0]
    def hit(extra=0, hand=0, shot=False, actor=actor, configure=None):
        shell = g.alloc(8192) if shot else None
        contact = shell + 5032 if shot else actor + 12320 + hand * 184
        g.run(RESET, m)
        g.run(0x1687A8, contact)
        g.run(0x168960, contact, 0, actor, row, shape, 0, 15, 1)
        g.put(contact + 48, 0x20020 | extra)
        write(contact + 144, 'HH', 0, 20)
        if shot:
            write(contact+16,'B',2)
            write(contact+110,'B',0)
            g.put(contact+112,actor)
            g.put(shell,0x1761870)
            g.put(contact+12,shell)
            replace(0x4A1B38, lambda *_: 42)
        if configure is not None:
            configure(contact)
        events.clear()
        trace=[]
        hooks=[]
        if shot and configure is None:
            for pc in (0x170968,0x176AD0,0x17885C,0x9D6F8):
                hooks.append(g.cpu.hook_add(UC_HOOK_CODE,lambda c,p,*_:trace.append(hex(p)),begin=pc,end=pc))
        result=g.run(0x16C0C0, collision, contact, m)
        if shot and configure is None:
            assert '0x176ad0' in trace, trace
            print('Direct projectile path', trace, events)
        for h in hooks:g.cpu.hook_del(h)
        assert len(events) == 1 and g.half(status+1160) == events[0][1], (events, g.logs[-5:])
        return events[0][1]
    def tick(frames):
        write(g.get(0x2126764)+104, 'f', frames)
        g.run(g.hooks[UPDATE], quest)
    return g, actor, m, status, quest, hit, tick, read_rate


def particles(g, actor):
    # GU 32AA44 dereferences the particle parent delivered by vtable +304.
    # Passing the actor directly can call a null method at 9BD070.
    g.put(actor+1172,g.alloc(2048))
    g.put(actor+1176,g.alloc(256))
    g.put(g.get(actor)+304,0x6BE88)
    parent = g.run(0x6BE88,actor)
    assert parent == actor+4048
    calls, stopped, drops, requests, sounds = [], [], [], [], []
    mgr, vt, fetch, arc, pel, handle = [g.alloc(n) for n in (64, 60, 4, 128, 128, 8)]
    for address, value in [(0x188A0D4, g.alloc(128)), (0x2126F48, g.alloc(128)),
                           (0x2126A64, mgr), (mgr, vt), (vt+48, fetch),
                           (handle+4, 1), (pel+80, 1), (arc+80, 1)]:
        g.put(address, value)
    def load(_, kind, name, flags):
        path = g.string(name)
        requests.append(path)
        assert flags == 1
        if path == r"arc\frontier\no55\hands":
            assert kind == 0x2124DF0
            return arc
        assert path == r"effect\frontier_no55_hands\particles", path
        return pel

    def spawn(_, unit, *args):
        selector = g.get(g.cpu.reg_read(UC_ARM_REG_SP))
        proof = unit+128
        assert g.get(proof+4) == (0x28 | (1<<30))
        assert g.get(proof+12) == 2 and g.get(proof+192) == parent
        assert 0 <= selector < 10
        scale = (.275, .300, .325, .350, .375)[selector // 2]
        assert bytes(g.cpu.mem_read(proof+48,12)) == struct.pack('<3f', scale, scale, scale)
        calls.append((selector, g.half(proof+66), unit))
        return 1
    g.replace(fetch,load)
    g.replace(0x3268D8, lambda *_: handle)
    g.replace(0x3288C4, lambda n, *_: g.alloc(n))
    for addr in (0x328900, 0x326C78, 0x8A7DC4):
        g.replace(addr)
    g.replace(0x887660, lambda p,*_:drops.append(p))
    g.replace(0x3267D0,spawn)
    g.replace(0x32A400, lambda u,*_:stopped.append(u))
    g.replace(0x4EEAA4, lambda *p:sounds.append(p))
    g.replace(g.originals.get(0x32A104,0x32A104))

    def check(level):
        assert [(idx, joint) for idx,joint,u in calls[-4:]] == [
            (2*level-2+i, j) for j in (8,12) for i in (0,1)
        ], (level,calls[-4:],requests[-2:])
        assert not sounds
    def drained():
        assert not sounds and drops.count(arc) == requests.count(r"arc\frontier\no55\hands")
        assert drops.count(pel) == requests.count(r"effect\frontier_no55_hands\particles")
        assert len(set(stopped)) == len(stopped)
    return calls, stopped, check, drained


def run(args):
    g, actor, m, status, quest, hit, tick, rate = fixture(args)
    g.write(g.get(0x188CA48)+73, 'B', 1)
    g.write(actor+4180, 'B', 1)
    calls, stopped, check, drained = particles(g,actor)
    def expect(value):
        assert math.isclose(rate(), value, abs_tol=1e-6), (rate(),value,g.logs[-4:])

    # Reflections (518), Kaiki (522) and Kenshin (525) are SDK reports,
    # not fresh hunter/target pairs. Check both empty and expiring stacks.
    msg = g.alloc(36)
    report = g.get(api_for(g, b'mhgu::HunterDamageV2', b'HDM2')+4)

    def secondary_contacts():
        for ident in (518, 522, 525):
            g.write(msg, '3ffIH6BII', 1., 2., 3., 1., 25, 57, 0, 0, 1, 20, 0, 0, 0x314B5346, ident)
            assert g.run(report, msg) == 1
        for hand in (0, 1):
            hit(0x08000000, hand)

    secondary_contacts()
    expect(.50)
    first = hit()
    expect(.55)
    second = hit()
    assert second > first, (first,second)
    expect(.55)
    tick(1)
    check(1)
    tick(178)
    hit()
    expect(.55)
    tick(1)
    hit()
    expect(.60)
    tick(1)
    check(2)
    for level in (3,4,5,5):
        tick(179)
        hit()
        expect(.5+.05*level)
        tick(1)
        check(level)
    top = hit()
    assert top > second
    print('GU 16C0C0 / 9D6F8 direct damage:',first,second,top,'levels 0, 1, 5. 180 frame shared CD.')
    # Simulate a native particle release, then sheathe. A recycled unit
    # must never be stopped after its native release notification.
    dead = calls[-1][2]
    g.run(g.hooks[0x32A104], dead)
    g.write(actor+10057, 'B', 0)
    n = len(calls)
    tick(1)
    assert dead not in stopped and len(calls) == n and len(stopped)+1 == len(calls)
    drained()
    g.write(actor+10057, 'B', 1)
    tick(1)
    check(5)
    g.write(actor+5078, 'H', 0)
    tick(1)
    drained()
    g.write(actor+5078, 'H', 150)
    tick(1)
    check(5)
    previous = g.get(actor+1176)
    g.put(actor+1176,0)
    count = len(calls)
    tick(1)
    assert len(calls) == count
    drained()
    g.put(actor+1176,previous)
    tick(1)
    check(5)
    print('1402:2: ten selectors, joints 8 and 12, five scales, no sound, release, sheathe, faint, redraw.')
    tick(599 - 6)  # sheathe, redraw, faint, revive, skeleton loss, rebind
    secondary_contacts()
    g.run(0x9D6F8,m,0,7,0)
    expect(.75)
    tick(1)
    expect(.70)
    tick(600)
    expect(.65)
    tick(1800)
    expect(.50)
    drained()
    print('No stack or idle reset by 518/522/525, Wolf’s Maw on either hand or an unpaired queue. 600 frames per step.')

    hit()
    expect(.55)
    # Exercise real C0528 with a replacement monster difficulty row.
    tune = g.run(0xBAAAC,m,2)
    for base in (.8, .5, .42, .42):
        g.write(tune+8,'f',base)
        g.run(0xC0528,m)
        expect(base+.05)
    g.put(quest+80,3)
    tick(1)
    expect(.42)
    hit()
    expect(.42)
    drained()
    g.put(quest+80,2)
    hit()
    expect(.47)
    g.write(status+23744, 'B', 1)
    g.write(status+904,'f',.8)
    tick(1)
    expect(.8)
    drained()
    hit(shot=True)
    expect(.85)
    tick(599)
    # A slot missing from the live hunter roster cannot extend a stack.
    mgr = g.get(0x1885B58)
    g.put(mgr+28,0)
    hit()
    g.put(mgr+28,actor)
    tick(1)
    expect(.8)
    hit()
    expect(.85)
    tick(599)
    g.files[SAVE] = character_save({})
    select_character(g, 0)
    g.put(mgr+124+28, 7 | 1<<16)
    # The bare fixture has no retail workbench table. Supply only the stock Lv1 getter.
    g.replace(0xDB028, lambda *_: 1)
    hit()
    tick(1)
    expect(.85)
    tick(599)
    expect(.8)
    hit()
    expect(.8)
    drained()
    # A named guest sends a GU starter row and T55b after the owner's
    # terminator. The row by itself, a malformed pair and a stale session
    # must never create a stack. Use the real damage dispatcher on slot one.
    peer = g.alloc(25000)
    g.cpu.mem_write(peer,bytes(g.cpu.mem_read(actor,25000)))
    eq = mgr+7004+1376
    g.cpu.mem_write(eq,bytes(g.cpu.mem_read(mgr+124,1376)))
    g.put(eq+28,7 | 11<<16)
    g.put(peer+5060,eq)
    g.put(peer+5064,1)
    g.put(peer+5068,1)
    g.write(peer+4177,'B',1)
    g.write(peer+10057,'B',0)
    g.put(mgr+32,peer)
    pkt = g.alloc(1472)
    g.put(pkt,0x17425BC)
    g.put(pkt+36,7 | 11<<16)
    g.cpu.mem_write(pkt+1436,b'Hunter\0')
    def announce(id):
        g.cpu.mem_write(pkt+1460,b'T55b'+struct.pack('<2H',id,11))
        g.run(g.hooks[0x202894],0,pkt,1)
    for fn in (0x202894,0x2776D4):
        g.replace(g.trampolines.get(fn,fn))
    data = g.alloc(128)
    g.put(data+80,1)
    def lookup(manager,kind,name,flags):
        assert g.string(name) in (r'arc\frontier\no55\t16700',r'weapon\frontier\no55\t16700')
        return data
    g.replace(g.get(g.get(g.get(0x2126A64))+48), lookup)
    hit(actor=peer)
    expect(.8)
    announce(16708)
    hit(actor=peer)
    expect(.8)
    announce(16700)
    expect(.8)
    hit(actor=peer)
    expect(.85)
    # A guest can stay drawn and fully rigged even when its area is stale.
    # Change only presentation inputs. Keep the existing stack and real CD.
    calls, stopped, check, drained = particles(g,peer)
    g.write(peer+10057, 'B', 1)
    def area(local, guest, shown, visible):
        g.write(actor+4180, 'B', local)
        g.write(peer+4180, 'B', guest)
        g.write(g.get(0x188CA48)+73, 'B', shown)
        before = len(calls)
        tick(1)
        expect(.85)
        assert len(calls) == before + (4 if visible else 0)
        assert len(stopped) == before
        if visible:
            check(1)
        else:
            drained()
    area(1, 1, 1, True)
    area(1, 2, 1, False)
    area(1, 2, 2, False)
    area(2, 2, 2, True)
    area(2, 2, 1, False)
    area(1, 1, 1, True)
    area(2, 2, 2, True)  # No intermediate frame; cannot carry old joints over.
    area(255, 255, 255, False)
    area(1, 1, 1, True)
    g.run(g.hooks[0x2776D4],mgr,1)
    tick(1)
    assert len(stopped) == len(calls)
    drained()
    print('Drawn guest: separated zones, scene transition, same-frame rebind and departure.')
    tick(600)
    hit(actor=peer)
    expect(.8)
    print('Named guest: class, slot, live model and direct hit required. Cleared on leave.')
    print('Direct shot owner at +112, non-roster hit rejected, plain weapon maintains only.')
    print('Real C0528 replacement, exit restoration, no post-hunt stack, no carry to reused spawn revision.')


if __name__ == '__main__':
    cli = replay_parser(__doc__, 'native', 'sdk', 'plugin')
    run(cli.parse_args())
