"""Replay the em167 weighted selector offline with a local Vita ELF and unpacked EMD."""

import argparse
import ast
from pathlib import Path
import re
from struct import pack, unpack_from
import sys

from unicorn import UC_HOOK_CODE, arm_const as arm

PLUGIN = Path(__file__).resolve().parents[1]
ROOT = PLUGIN.parents[1]
sys.path.insert(0, str(ROOT / "tools/mhfz-monster-port"))
from trace_actions import machine

ACTOR, STACK, STOP = 0x1001000, 0x1060000, 0x1068000
DESCRIPTOR, CALLBACKS, LIMITS = 0x82B36B20, 0x82B10900, 0x824C5610
DISTANCES = (600, 1200, 2500, 4000)


def read_selector():
    src = (PLUGIN / "src/ai.rs").read_text(encoding="utf-8")
    table = re.search(r"const SELECTOR: [^=]+= (.*?);", src, re.S)
    assert table, "missing Rust SELECTOR"
    import os
    local = Path(os.environ["NO55_SELECTOR_RS"])
    return ast.literal_eval(local.read_text(encoding="utf-8"))


def expand(script):
    rows = []
    for marker in re.finditer(b"\x80\x00(.)", script, re.S):
        row = []
        pos = marker.end()
        for case in range(1, marker[1][0] + 1):
            opcode, number, weight, command, kind, macro = script[pos:pos + 6]
            assert (opcode, number, command, kind) == (128, case, 130, 3)
            row.extend([macro] * weight)
            pos += 6
        assert len(row) == 32 and script[pos:pos + 2] == b"\x80\xff"
        rows.append(row)
    assert len(rows) == 9
    return rows


def verify(elf, emd):
    selector = read_selector()
    cpu = machine(elf)
    cpu.mem_map(0x1000000, 0x90000)
    read, write = cpu.mem_read, cpu.mem_write
    reg, put = cpu.reg_read, cpu.reg_write

    def word(at):
        return int.from_bytes(read(at, 4), "little")

    def hook(address, fn):
        cpu.hook_add(UC_HOOK_CODE, lambda *_: fn(), begin=address, end=address)

    def ret(value):
        put(arm.UC_ARM_REG_R0, value)
        put(arm.UC_ARM_REG_PC, reg(arm.UC_ARM_REG_LR))

    assert tuple(unpack_from("<4f", read(LIMITS, 16))) == DISTANCES
    assert word(DESCRIPTOR + 72) == 0x82B36A5C
    assert word(CALLBACKS + 12) == 0x810FE6C5
    macros = [word(word(DESCRIPTOR + 72) + 4 * k) for k in range(21)]
    assert unpack_from("<3f2H3I", read(0x8261DCC0, 28)) == (128, 172, 0, 32768, 0, 89, 89, 89)
    directory = unpack_from("<I", emd, 36)[0]
    scripts = [ACTOR + 0x20000, ACTOR + 0x21000]
    for k, slot in enumerate((435, 436)):
        off = unpack_from("<I", emd, directory + slot * 4)[0]
        end = emd.index(b"\x83\xff\xff\x01", off) + 4
        data = emd[off:end]
        assert 4 < len(data) < 0x1000
        assert expand(data) == selector[k], f"EMD slot {slot} differs from src/ai.rs"
        write(scripts[k], data)

    # Stop on macro dispatch, or on a concrete 05 group/slot request.
    # Supply target, hunter availability and environment queries in the fixture.
    result = []
    state = {}

    def fetch():
        pc = reg(arm.UC_ARM_REG_R7)
        if state["selector"] and pc in macros:
            result.append(macros.index(pc))
        elif read(pc, 1)[0] == 5:
            result.append(tuple(read(pc + 1, 3)))
        else:
            return
        put(arm.UC_ARM_REG_PC, STOP | 1)

    def query():
        key = reg(arm.UC_ARM_REG_R1)
        assert key in (6, 10)
        ret(int(state["blocked"]) if key == 10 else 0)

    hook(0x816AAACA, fetch)
    hook(0x81694CF4, lambda: ret(state["yaw"] & 0xFFFF))
    hook(0x810FE6C4, query)
    for address in (0x816950BA, 0x8183FD96):
        hook(address, lambda: ret(0))
    for address in (0x8183B51C, 0x8183EF72, 0x8183B4B2):
        hook(address, lambda: ret(1))
    write(0x83A28E70, b"\x01")

    def run(entry, distance=500., yaw=0, roll=0, blocked=False, follow=False):
        result.clear()
        state.update(selector=entry in scripts and not follow, yaw=yaw, blocked=blocked)
        write(STACK, bytes(160))
        write(ACTOR, bytes(4096))
        write(ACTOR, bytes((1, 0, 0, 167)))
        write(ACTOR + 1140, pack("<I", CALLBACKS))
        write(ACTOR + 2544, pack("<III", DESCRIPTOR, STOP, STOP))
        write(ACTOR + 2560, bytes(read(LIMITS, 16)))
        write(ACTOR + 2580, bytes((1, 1)))
        write(ACTOR + 2740, pack("<f", distance))
        write(ACTOR + 1096, pack("<H", roll))
        put(arm.UC_ARM_REG_R9, ACTOR)
        put(arm.UC_ARM_REG_R7, entry)
        put(arm.UC_ARM_REG_R10, 0)
        put(arm.UC_ARM_REG_R0, ACTOR)
        put(arm.UC_ARM_REG_R1, ACTOR + 1296)
        put(arm.UC_ARM_REG_SP, STACK)
        put(arm.UC_ARM_REG_LR, STOP | 1)
        cpu.emu_start(0x816AAA6B, STOP, count=20000)
        assert len(result) == 1, (hex(entry), hex(reg(arm.UC_ARM_REG_PC)))
        return result[0]

    checks = 0
    for mode, entry in enumerate(scripts):
        for limit in DISTANCES:
            for distance in (limit - 1, limit, limit + 1):
                band = sum(distance > d for d in DISTANCES)
                for yaw in (-32768, -21846, -21845, -21844, 0, 21844, 21845, 21846, 32767):
                    bucket = 0 if not band else band * 2 - (abs(yaw) >= 21845)
                    for roll, expected in enumerate(selector[mode][bucket]):
                        actual = run(entry, distance, yaw, roll)
                        assert actual == expected, (mode, distance, yaw, roll, actual, expected)
                        checks += 1
    print(f"em167 selector: 576 EMD weights and {checks} Vita dispatches match.")

    # Exercise the opener's query 6 after target setup. Resume multi-request
    # macros after request 1:1 to reach the attack and query 10.
    opener = word(word(DESCRIPTOR) + 12)
    assert opener == 0x824C55A4 and run(opener + 5) == (2, 1, 0)
    assert run(macros[1]) == (1, 2, 0)
    direct = {2: 2, 3: 3, 10: 39, 11: 40, 18: 55}
    after_turn = {4: 5, 5: 6, 6: 12, 7: 13, 8: 14, 9: 38,
                  12: 42, 13: 43, 14: 44, 15: 51, 16: 52, 19: 56}
    for macro, slot in direct.items():
        assert run(macros[macro]) == (3, slot, 0)
    for macro, slot in after_turn.items():
        assert run(macros[macro]) == (1, 1, 0)
        assert run(macros[macro] + 4) == (3, slot, 0)
    for macro in (13, 14):
        assert run(macros[macro] + 4, blocked=True) == (3, 38, 0)
    for yaw in (-32768, -32767, -1, 0, 1, 32767):
        slot = 54 if -32768 < yaw < 0 else 53
        assert run(macros[17], yaw=yaw) == (3, slot, 0)
    assert run(macros[20]) == (3, 20, 0)
    assert run(macros[20] + 39) == (3, 52, 0)
    for roll in range(32):
        slot = 56 if roll < 10 else 23 if roll < 20 else 3
        assert run(macros[20], roll=roll, blocked=True) == (3, slot, 0)
    # In the complete path the nested selector reuses the original roll.
    # No occurrence of macro 20 lies in the first twenty entries.
    nested = 0
    for mode, entry in enumerate(scripts):
        for bucket, choices in enumerate(selector[mode]):
            for roll, macro in enumerate(choices):
                if macro != 20:
                    continue
                distance = (500., 800., 800., 1400.)[bucket]
                yaw = 0 if bucket % 2 == 0 else 30000
                for high in (0, 32, 640, 65472):
                    for blocked, slot in ((False, 20), (True, 3)):
                        actual = run(entry, distance, yaw, high + roll, blocked, follow=True)
                        assert actual == (3, slot, 0)
                        nested += 1
    assert nested == 352
    print(f"Vita requests: opener, 20 macros, left/right and {nested} nested choices match.")
    request_gates(cpu, macros)


def request_gates(cpu, macros):
    """Continue real EMD 05 requests through em167's health interceptor.

    Supply the two HP reads and leave unrelated target refresh and GU state
    changes out of this fixture. Stop immediately before action installation.
    """
    actor, owner = ACTOR, ACTOR + 0x10000
    vtable = CALLBACKS - 0xA3C
    read, write = cpu.mem_read, cpu.mem_write
    reg, put = cpu.reg_read, cpu.reg_write

    def hook(address, fn):
        cpu.hook_add(UC_HOOK_CODE, lambda *_: fn(), begin=address, end=address)

    def ret(value):
        put(arm.UC_ARM_REG_R0, value)
        put(arm.UC_ARM_REG_PC, reg(arm.UC_ARM_REG_LR))

    def word(at):
        return int.from_bytes(read(at, 4), "little")

    assert word(CALLBACKS) == 0x810FEBC3
    assert word(vtable + 4 * 205) == 0x810FF38F
    assert word(0x8257DB30 + 4 * 167) != 0
    p = {}

    def issue():
        assert reg(arm.UC_ARM_REG_R0) == owner
        p["input"] = tuple(reg(a) for a in (arm.UC_ARM_REG_R1, arm.UC_ARM_REG_R2, arm.UC_ARM_REG_R3))

    def intercept():
        p["result"] = reg(arm.UC_ARM_REG_R4), reg(arm.UC_ARM_REG_R5)
        put(arm.UC_ARM_REG_PC, STOP | 1)

    hook(0x81696E72, lambda: ret(0))  # target refresh
    hook(0x810FEBC2, issue)
    hook(0x816A53DC, lambda: ret(0))  # party target flags
    hook(0x818499F8, lambda: ret(30000))
    hook(0x81849A84, lambda: ret(p["hp"]))
    hook(0x810FEC80, intercept)

    def request(entry, previous, phase, hp, airborne=False, internal=False):
        p.clear()
        p["hp"] = hp
        group, slot, _ = read(entry + 1, 3)
        assert read(entry, 1)[0] == 5
        write(STACK - 512, bytes(1024))
        write(actor, bytes(4096))
        write(actor, bytes((1, 0, 0, 167)))
        write(actor + 20, bytes(reversed(previous)))
        write(actor + 1040, bytes((2 if airborne else 0, 0, 2)))
        write(actor + 3452, pack("<I", owner))
        write(owner, pack("<II", vtable, actor))
        write(owner + 212, pack("<II", actor, actor + 5))
        write(owner + 284, bytes((phase,)))
        put(arm.UC_ARM_REG_SP, STACK)
        if internal:
            # Equivalent to the internal 1:2 -> 3:1 call from 10DD46A0.
            put(arm.UC_ARM_REG_R0, owner)
            put(arm.UC_ARM_REG_R1, 3)
            put(arm.UC_ARM_REG_R2, 1)
            put(arm.UC_ARM_REG_R3, 0)
            put(arm.UC_ARM_REG_LR, STOP | 1)
            cpu.emu_start(word(CALLBACKS), STOP, count=2000)
            assert p["input"] == (3, 1, 0)
        else:
            # Opcode 05 sets a distinct call flag even when operand 3 is zero.
            put(arm.UC_ARM_REG_R7, entry)
            put(arm.UC_ARM_REG_LR, entry)
            put(arm.UC_ARM_REG_R9, actor)
            cpu.emu_start(0x816AAEBD, STOP, count=2000)
            assert p["input"] == (group, slot, 1), (entry, p)
        assert read(owner + 284, 1)[0] == phase
        assert read(actor + 2733, 1)[0] == (2 if p["result"] == (3, 55) else 0)
        return p["result"]

    # For 13 and 14 take both the blocked and unblocked 05 destinations.
    branches = []
    for i in (4, 5, 6, 7, 8, 9, 12, 13, 14, 15, 16, 19):
        assert read(macros[i], 4) == bytes((5, 1, 1, 0))
        for offset in ((11, 17) if i in (13, 14) else (4,)):
            branches.append((macros[i] + offset, (1, 1)))
    branches.append((macros[20] + 39, (3, 20)))
    checks = 0
    for entry, previous in branches:
        expected = tuple(read(entry + 1, 2))
        assert expected[0] == 3 and expected[1] != 55
        for phase in range(3):
            for hp in (1, 5999, 6000, 6001, 14999, 15000, 15001, 30000):
                cast = phase == 0 and hp < 15000 or phase == 1 and hp < 6000
                wanted = (3, 55) if cast else expected
                actual = request(entry, previous, phase, hp)
                assert actual == wanted, (hex(entry), previous, phase, hp, actual, wanted)
                checks += 1
        assert request(entry, previous, 0, 1, airborne=True) == expected
        assert request(entry, (3, 55), 1, 1) == expected
        for group in (4, 6):
            assert request(entry, (group, 1), 0, 1) == expected
        checks += 4
    assert request(macros[1], (1, 2), 0, 1, internal=True) == (3, 1)
    print(f"Vita HP request gate: {checks} follow-up cases and internal 1:2 -> 3:1 passed.")


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Assertions must be enabled")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("emd", type=Path, help="unpacked mhfemd")
    parser.add_argument("--vita", type=Path, default=ROOT / "research/mhfz/eboot.bin.elf")
    args = parser.parse_args()
    verify(args.vita.read_bytes(), args.emd.read_bytes())
