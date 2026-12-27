"""Compare one-registration-per-route and scoped PEL submission on a local GU ARM fixture.

Use --probe for an existing probe, or --build for a disposable SDK probe.
The resource lookup, allocator and render queue are stubs, not a GPU benchmark.
"""
from argparse import ArgumentParser
from pathlib import Path
from tempfile import TemporaryDirectory
import struct
import sys

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / "plugins/mhgu-sdk-runtime/tests"))

PROBE = r'''#![no_std]
use mhgu_sdk::particle::{Anchor, BankSource};

#[forge::entry]
fn start() {}

// Non-contiguous ranges, a zero-length route and an invalid range.
const R: &[u8] = &[11,0,2,0, 27,0,5,0, 8,0,3,0, 0,0,0,0, 254,255,4,0];
const P: BankSource = BankSource::new(c"effect\\probe\\particles", R);

#[unsafe(no_mangle)]
pub unsafe extern "C" fn compare(grouped: u32) -> u32 {
    let Some(pel) = (unsafe { P.open() }) else { return u32::MAX };
    let anchor = |i: usize| Anchor::World([i as f32,27.25,-4.5],0);
    let mut counts = 0;
    unsafe {
        if grouped == 0 {
            for i in 0..3 {
                pel.emit_tracked(i, anchor(i), |_| counts += 1 << (4 * i));
            }
        } else {
            pel.with_routes(|batch| {
                if batch.emit_tracked(3, anchor(0), |_| counts |= 0x8000) != Some(0)
                    || batch.emit_tracked(4, anchor(0), |_| counts |= 0x8000).is_some()
                    || batch.emit_tracked(5, anchor(0), |_| counts |= 0x8000).is_some()
                {
                    counts |= 0x4000;
                }
                for i in 0..3 {
                    let n = batch.emit_tracked(i, anchor(i), |_| counts += 1 << (4 * i));
                    if n != Some([2,5,3][i]) { counts |= 0x2000; }
                }
            });
        }
    }
    counts
}
'''


def verify(elf, probe):
    from unicorn import UC_HOOK_CODE, arm_const as arm
    from gu_replay import MANAGER, StrictGame
    from verify_equipment_registry import install_libc_stubs

    g = StrictGame(elf.read_bytes())
    install_libc_stubs(g)
    api = g.load(probe, 0x6000000)
    for name in ("forge_onLoad", "forge_onInit"):
        g.run(api[name], MANAGER)

    def stub(fn):
        address = g.alloc(4)
        g.stub(address, fn)
        return address

    owner, methods, pel, rows = [g.alloc(n) for n in (128, 64, 240, 128)]

    def load(_owner, _type, path, flags):
        assert g.string(path) == r"effect\probe\particles" and flags == 1
        g.put(pel + 72, g.get(pel + 72) + 1)
        return pel

    g.put(0x2126A64, owner)
    g.put(owner, methods)
    g.put(methods + 48, stub(load))
    g.put(methods + 60, 0xBC8414)  # GU releases down to our resident reference.
    g.put(pel + 72, 1)
    g.put(pel + 80, 1)
    g.put(pel + 136, rows)
    for i in range(32):
        row = g.alloc(112)
        g.put(row + 80, i)
        g.put(rows + 4 * i, row)

    # One actual GU manager slot. An unrelated registration must survive.
    manager, pointers, handles, counts, invalid = [g.alloc(n) for n in (192, 16, 32, 16, 8)]
    g.put(0x188A0D4, manager)
    g.put(0x2126F48, g.alloc(256))
    for i, value in enumerate((1, pointers, handles, counts, invalid)):
        g.put(manager + 92 + 4 * i, value)
    g.put(invalid + 4, 0xFFFFFFFF)
    g.put(handles + 4, 0xFFFFFFFF)
    calls, units, rejected, pairs = [], [], [], []
    table = g.alloc(80)
    g.put(table + 4, stub(lambda unit, *_: rejected.append(unit)))
    for slot in (72, 76):
        g.put(table + slot, stub(lambda *_: 1))
    g.stub(0x3288C4, lambda size, *_: 0 if mode == "no-memory" else g.alloc(size))
    g.stub(0x328900, lambda unit, *_: g.put(unit, table))
    g.stub(0xC067EC, lambda _, __, unit, ___: units.append(unit))

    def observe(cpu, pc, *_):
        if pc == 0x3267D0:
            selector = g.get(cpu.reg_read(arm.UC_ARM_REG_SP))
            unit = cpu.reg_read(arm.UC_ARM_REG_R1)
            position = struct.unpack("<3f", bytes(cpu.mem_read(unit + 128 + 176, 12)))
            calls.append((selector, position))
        else:
            pairs.append(pc)
            if pc == 0x3268D8 and mode == "retry" and pairs.count(pc) == 2:
                g.put(pointers, 0)

    for pc in (0x3268D8, 0x326C78, 0x3267D0):
        g.cpu.hook_add(UC_HOOK_CODE, observe, begin=pc, end=pc)

    order = [(v, (i, 27.25, -4.5)) for i, group in enumerate(((11, 12), range(27, 32), (8, 9, 10)))
             for v in group]
    for mode, expected in (("ready", 0x352), ("partial", 0x332), ("no-memory", 0),
                           ("full", 0), ("retry", 0x350), ("owned", 0x352)):
        for grouped in (0, 1):
            g.put(pel + 124, 30 if mode == "partial" else 32)
            blocked = mode in ("retry", "full")
            g.put(pointers, 0x1234 if blocked else 0)
            other = g.run(0x3268D8, manager, pel, 0) if mode == "owned" else None
            calls.clear()
            rejected.clear()
            pairs.clear()
            assert g.run(api["compare"], grouped) == expected, (mode, grouped, calls)
            acquisitions, releases = pairs.count(0x3268D8), pairs.count(0x326C78)
            assert acquisitions == (3 if not grouped or mode == "full" else 2 if mode == "retry" else 1)
            assert releases == acquisitions - (3 if mode == "full" else int(blocked))
            assert calls == ([] if mode in ("no-memory", "full") else order[2:] if mode == "retry" else order)
            assert len(rejected) == (2 if mode == "partial" else 0)
            assert len(units) + len(rejected) == len(calls)
            assert g.get(counts) == int(bool(other))
            assert g.get(pointers) == (pel if other else 0x1234 if mode == "full" else 0)
            assert g.get(pel + 72) == 1 + len(units) + int(bool(other))
            while units:
                g.run(0x32A104, units.pop())
            if other:
                g.run(0x326C78, manager, other, 0)
            assert g.get(pel + 72) == 1 and not g.get(counts)
            print(mode, "shared" if grouped else "individual", acquisitions, releases, len(calls))


if __name__ == "__main__":
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("--elf", type=Path, default=ROOT / "research/mhgu/main.elf")
    inputs = parser.add_mutually_exclusive_group(required=True)
    inputs.add_argument("--probe", type=Path)
    inputs.add_argument("--build", action="store_true")
    args = parser.parse_args()
    if not __debug__ or not args.elf.is_file():
        parser.error("select an accessible local test ELF and keep assertions enabled")
    if args.build:
        from gu_replay import build_probe
        with TemporaryDirectory() as tmp:
            verify(args.elf, build_probe(Path(tmp), "ray-batch-probe", PROBE))
    else:
        verify(args.elf, args.probe)
