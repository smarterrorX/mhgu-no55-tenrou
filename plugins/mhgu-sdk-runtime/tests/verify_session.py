"""Replay optional shared callbacks against the SDK NRO and GU service table."""
from pathlib import Path
from gu_replay import MANAGER, SDK_NRO, Game
from verify_item_registry import alloc_cstr, pack_item_reg
from verify_stage import find_service

ROOT = Path(__file__).resolve().parents[3]
CLEAR, GUARD, RECEIVE, PROFILE = 0x9D67C, 0x2F0670, 0x1F51F4, 0x202894
LEAVE, RESET, MODEL, SAVE = 0x2776D4, 0x273BE0, 0x307F18, 0x19E180
RATES = 0xC0528


def check():
    g = Game((ROOT / "research/mhgu/main.elf").read_bytes())
    entries = [CLEAR, GUARD, RECEIVE, PROFILE, LEAVE, RESET, MODEL, SAVE, RATES]
    g.inline_hooks = g.inline_hooks.difference(entries)
    exported = g.load(SDK_NRO, 0x6000000)
    for key in ("forge_onLoad", "forge_onInit"):
        g.run(exported[key], MANAGER)
    item = find_service(g, b"mhgu::ItemRegistry", b"ITM1")
    name = alloc_cstr(g, "Replay")
    assert g.run(g.get(item), pack_item_reg(g, item_id=3001, names=name, descriptions=name)) == 0
    subscribe = g.get(find_service(g, b"mhgu::SessionEventsV1", b"SEV1"))
    subject = g.alloc(40000)
    bag, msg, part, params = (g.alloc(6000) for _ in range(4))
    g.put(subject + 5160, g.alloc(6000))
    g.put(params + 16, 40)
    traces = []

    def original(addr):
        def record(*args):
            traces.append(("gu", addr, args))
            return 1
        return record

    for addr in entries:
        g.stub(addr, original(addr))
    assert all(addr in g.hooks for addr in entries[:-1]), [hex(n) for n in entries if n not in g.hooks]
    assert g.run(g.hooks[CLEAR], subject) == 1
    assert g.run(g.hooks[SAVE], bag, 10) == 1
    assert [t[:2] for t in traces] == [("gu", CLEAR), ("gu", SAVE)]
    traces.clear()
    descriptor = g.alloc(44)

    def observer(index):
        def record(*args):
            traces.append(("callback", index, args))
            if index == 7:
                if args[1]:
                    g.put(args[2], 0x1234)
                else:
                    assert g.get(args[2]) == 0x1234
            return 0
        return record

    for i in range(10):
        ptr = g.alloc(4)
        g.stub(ptr, observer(i))
        g.put(descriptor + 4 * i, ptr)
    assert g.run(subscribe, descriptor) == g.run(subscribe, descriptor) == 1
    assert all(n in g.hooks for n in entries)
    for index, (addr, args) in enumerate([
        (CLEAR, (subject,)), (GUARD, (subject, 0, msg, msg + 4)),
        (RECEIVE, (0, msg, 1, 1)), (PROFILE, (0, msg, 1)),
        (LEAVE, (MANAGER, 1)), (RESET, (MANAGER,)),
        (MODEL, (part, params)), (SAVE, (bag, 10)), (RATES, (subject,))
    ]):
        traces.clear()
        g.run(g.hooks[addr], *args)
        gu = [(tag, n) for tag, n, _ in traces if tag == "gu"]
        assert gu == [("gu", addr)], (addr, traces)
        seen = [n for tag, n, _ in traces if tag == "callback"]
        assert seen == [index] * (2 if addr == SAVE else 1), (addr, traces)
        if addr == SAVE:
            assert traces[0][2][1] == 1 and traces[2][2][1] == 0
    for incoming, sender in [(0, 0), (1, 4)]:
        traces.clear()
        g.run(g.hooks[RECEIVE], 0, msg, incoming, sender)
        assert len(traces) == 1 and traces[0][0] == "gu"
    assert g.get(params + 16) == 40
    print("session callbacks: no registration, idempotence, 8 shared hooks, rates, rejected packets OK")


if __name__ == "__main__":
    check()
