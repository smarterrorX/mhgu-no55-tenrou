"""Regression for the stock WID2 runtime plus the No.55 player adapter.

Run with an exported player worktree and an unmodified upstream SDK.
Requires the GU 1.4 ELF locally, the same as the native weapon tests.
"""
from pathlib import Path
import argparse
import hashlib
import struct
import sys


def verify(tree, sdk, native, plugin):
    if not __debug__:
        raise ValueError("assertions required")
    sys.path.insert(0, str(tree / "plugins/em114-duremudira/tests"))
    from tenrou_replay import TenrouGame, boot
    from verify_forge import prepare, SAVE, character_save, select_character
    from verify_weapon_ids import strncpy
    from verify_profiles import READ, WRITE
    g, _, roster = prepare((tree / "research/mhgu/main.elf").read_bytes(), sdk, native)
    TenrouGame.prepare(g, {WRITE, READ})
    if plugin is not None:
        boot(g, plugin, 0x5000000)
    manager, scene = g.get(0x1885B58), g.get(0x188CA48)
    local = manager + 124
    g.run(0x26E354, local)
    g.put(local + 28, 10 | (1 << 16))
    g.put(local + 1236, 3)
    g.put(0x18843F0, g.alloc(0x16280))
    g.stub(0x3F8398, lambda *_: g.get(scene + 48))
    g.stub(0x22D8B4, lambda _, i, *rest: 0 <= i < 4)
    g.stub(0x22E474, lambda *_: 0)
    g.stub(0x83EC90, lambda *_: 730701)
    for addr in (0x9FBA6C, 0x4D390C, 0x26FCA4, 0x4D399C, 0xE173C, 0x26E50C,
                 0x26E580, 0x4D31E8, 0x26FC24, 0xE174C, 0x561F44):
        g.stub(addr, lambda *_: 0)
    g.stub(0x13EFE3C, lambda dst, src, n, _: strncpy(g, dst, src, n))
    g.stub(0x26FDE8, lambda obj, ready, *_: g.put(obj + 1288, ready))
    g.stub(0x26FDDC, lambda obj, *_: g.get(obj + 1288))
    process, packet, actor = g.alloc(128), g.alloc(1472), g.alloc(24000)
    sent = []

    def capture(_, __, p, kind):
        assert kind == 16
        sent.append(bytes(g.cpu.mem_read(p, 1472)))

    g.stub(0x9FC394, capture)
    g.stub(g.originals[0x9FC3D8], capture)

    def profile(me, mask, stage=2, flags=0, target=1, wide=False):
        g.put(scene + 28, stage)
        g.put(scene + 48, me)
        for seat in range(4):
            g.put(manager + 28 + seat * 4, actor if mask & (1 << seat) else 0)
        sent.clear()
        if wide:
            g.run(0x202640, process, local, flags, count=12_000_000)
        else:
            g.run(0x202764, process, local, flags, target, count=12_000_000)
        return sent.copy()

    def receive(msg, slot=2):
        g.cpu.mem_write(packet, msg)
        g.run(0x202894, process, packet, slot, count=12_000_000)

    def clear(slot=2):
        g.run(0x2776D4, manager, slot, count=12_000_000)

    def ready(slot=2):
        return g.get(manager + 7004 + 1376 * slot + 1288) != 0

    g.files[SAVE] = character_save({})
    select_character(g, 0)
    assert profile(2, 1), "ordinary GU equipment must be unchanged"
    g.files[SAVE] = character_save({}, equipment=16703, upgrade=2)
    select_character(g, 0)
    assert g.run(0xDB7E0, local + 24) == roster[16703][1]['levels'][2]['attack']
    eq = bytes(g.cpu.mem_read(local, 1376))
    # A guest with only the pre-join actor in slot zero must not advertise.
    for me in range(1, 4):
        assert not profile(me, 1, target=0), f"premature reply from guest {me}"
    # As soon as GU finishes binding, no request, host or broadcast is lost.
    actual = profile(2, 4, wide=True)
    assert actual
    first = actual[0]
    address = next(i for i in range(92, 269, 44) if first[i:i+4] == b'WID2')
    assert struct.unpack_from('<HH', first, address + 8) == (1, 16703)
    for me, mask, stage, flags, target in ((0, 1, 2, 0, 2), (1, 2, 2, 0, 0), (2, 4, 2, 0, 3),
                                            (3, 8, 2, 0, 1), (2, 1, 5, 0, 1), (2, 1, 2, 1, 1)):
        assert profile(me, mask, stage, flags, target)
    assert profile(2, 1, wide=True)
    assert eq == bytes(g.cpu.mem_read(local, 1376))
    # Real removal followed by a later packet of that session stays retired.
    g.put(scene + 48, 1)
    for seat in range(4):
        g.put(manager + 28 + seat * 4, 0)
    assert not ready()
    receive(first)
    assert ready()
    clear()
    assert not ready()
    next_msg = bytearray(first)
    struct.pack_into('<H', next_msg, address + 8, 2)
    receive(bytes(next_msg))
    assert not ready(), "stale WID2 resumed after real departure"
    struct.pack_into('<I', next_msg, address + 4, 730702)
    receive(bytes(next_msg))
    assert ready(), "new session must be accepted"
    print("PASS: GU fallback, 3 premature replies, normal host/guests, quest, request, broadcast, leave and rejoin")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("tree", type=Path)
    parser.add_argument("sdk", type=Path)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--plugin", type=Path)
    mode.add_argument("--sdk-only", action="store_true", help="test the separate SDK proposal without loading No.55")
    args = parser.parse_args()
    root = args.tree.resolve()
    resources = root / 'plugins/em114-duremudira/dist/em114-duremudira/romfs/nativeNX'
    nro = args.plugin or resources / 'plugins/em114_duremudira.nro'
    for name, item in (('sdk', args.sdk), ('No.55', nro)):
        if name == "sdk" or not args.sdk_only:
            print(name, hashlib.sha256(item.read_bytes()).hexdigest())
    verify(root, args.sdk, resources, None if args.sdk_only else nro)
