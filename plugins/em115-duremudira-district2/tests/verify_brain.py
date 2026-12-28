"""Replay District II selector dispatch in a local Vita image.

Target availability, heading and query responses are controlled inputs.
This checks the interpreter's decisions, not an actual network controller.
"""
import argparse
import ast
import hashlib
import json
from pathlib import Path
from struct import pack, unpack_from
import sys

from unicorn import UC_HOOK_CODE, arm_const as arm

PLUGIN = Path(__file__).resolve().parents[1]
ROOT = PLUGIN.parents[1]
sys.path.insert(0, str(ROOT / "tools/mhfz-monster-port"))
from trace_actions import machine

ACTOR, STACK, STOP = 0x1001000, 0x1060000, 0x1068000
DESCRIPTOR, CALLBACKS, LIMITS = 0x82C57100, 0x82B1F8C0, 0x825763B4
DISTANCES = (300., 700., 2500., 5000.)
# Check each entire program before dispatch. Read the instructions only
# from the local data, with no portion of the script embedded in source.
PROGRAMS = {
    200: (521, "1977f50974920e9c34d3deb27c20a3ed360caf9db96c90cb534d3fcc8dc36e4b"),
    201: (1103, "638f700228161c8fb88c9c7087721bd5f26faa9a80b6d1afac684a9646677b3b"),
    202: (1103, "d7d77496cadadd5d71a0943fe2010077a02373a4592820e3a954d9791280fb3e"),
    203: (1133, "3861ac66a966288efb645a0ae911e9c3861920d5d5f88520137f523cba43e7bf"),
}


def table(bindings):
    selector = bindings.decode("utf8").split("pub const SELECTOR:", 1)[1]
    rows = ast.literal_eval(selector.split("=", 1)[1].split(";", 1)[0].strip())
    assert len(rows) == 8 and all(len(g) == 5 for g in rows)
    assert all(len(b) == 32 and all(type(i) is int and 0 < i < 34 for i in b)
               for g in rows for b in g)
    return rows


def verify(elf, emd, bindings):
    rows = table(bindings)
    cpu = machine(elf)
    cpu.mem_map(0x1000000, 0x90000)
    read, write = cpu.mem_read, cpu.mem_write
    reg, put = cpu.reg_read, cpu.reg_write

    def word(address):
        return int.from_bytes(read(address, 4), "little")

    assert tuple(unpack_from("<4f", read(LIMITS, 16))) == DISTANCES
    assert word(DESCRIPTOR + 72) == 0x82C57008
    assert word(CALLBACKS + 12) == 0x81B31B6D
    macros = [word(word(DESCRIPTOR + 72) + 4 * k) for k in range(34)]
    assert len(set(macros)) == len(macros)
    assert word(word(DESCRIPTOR) + 12) == 0x82628A5C
    directory, = unpack_from("<I", emd, 36)
    assert 0 < directory < len(emd) - 4 * max(PROGRAMS)
    scripts = [ACTOR + 0x20000 + 4096 * i for i in range(4)]
    for entry, number in zip(scripts, PROGRAMS, strict=True):
        offset, = unpack_from("<I", emd, directory + number * 4)
        length, digest = PROGRAMS[number]
        assert 0 < offset <= len(emd) - length and 0 < length < 4096
        data = emd[offset:offset + length]
        assert hashlib.sha256(data).hexdigest() == digest, number
        write(entry, data)

    def hook(address, fn):
        cpu.hook_add(UC_HOOK_CODE, lambda *_: fn(), begin=address, end=address)

    def ret(value):
        put(arm.UC_ARM_REG_R0, value)
        put(arm.UC_ARM_REG_PC, reg(arm.UC_ARM_REG_LR))

    # The handlers below are entered by actual Vita interpreter dispatch.
    # Fetch is observed before execution, so no attack is fabricated.
    result = []
    state = {}

    def fetch():
        pc = reg(arm.UC_ARM_REG_R7)
        if state["selector"] and pc in macros:
            result.append(macros.index(pc))
        elif read(pc, 1)[0] == 5:
            result.append(tuple(read(pc + 1, 3)))
        elif read(pc, 1)[0] == 0x84:
            result.append("retry")
        else:
            return
        put(arm.UC_ARM_REG_PC, STOP | 1)

    def query():
        key = reg(arm.UC_ARM_REG_R1)
        assert key in (0, 1, 2, 6, 8), key
        state["queries"].append(key)
        ret(state["return"].get(key, 0))

    hook(0x816AAACA, fetch)
    hook(0x81694CF4, lambda: ret(state["yaw"] & 0xFFFF))
    hook(0x81B31B6C, query)
    for address in (0x816950BA, 0x8183FD96):
        hook(address, lambda: ret(0))
    for address in (0x8183B51C, 0x8183EF72, 0x8183B4B2):
        hook(address, lambda: ret(1))
    write(0x83A28E70, b"\x01")

    def run(entry, distance=500., yaw=0, roll=0, responses=None):
        result.clear()
        state.update(selector=entry in scripts, yaw=yaw, queries=[])
        state["return"] = responses or {}
        write(STACK, bytes(160))
        write(ACTOR, bytes(4096))
        write(ACTOR, bytes((1, 0, 0, 145)))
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

    ledger = {"weights": 0, "forced": 0, "commands": 0}
    for phase, script in enumerate(scripts):
        for boosted in (0, 1):
            for threshold in DISTANCES:
                for distance in (threshold - 1, threshold, threshold + 1):
                    band = sum(distance > limit for limit in DISTANCES)
                    for roll, expected in enumerate(rows[2 * phase + boosted][band]):
                        observed = run(script, distance, roll=roll, responses={1: boosted})
                        assert observed == expected and state["queries"] == [0, 1], (
                            phase, boosted, distance, roll, observed, expected, state["queries"])
                        ledger["weights"] += 1
            # Forced restoration is tested separately and bypasses query 1.
            for roll in range(32):
                actual = run(script, roll=roll, responses={0: 1, 1: boosted})
                assert actual == 14 and state["queries"] == [0], (phase, roll, actual, state)
                ledger["forced"] += 1
    print("District II Vita decisions", ledger, flush=True)

    def expect(address, expected, **inputs):
        actual = run(address, **inputs)
        assert actual == expected, (hex(address), actual, expected, inputs)
        ledger["commands"] += 1

    # Resume after the target binder and after a completed 1:1 turn.
    expect(0x82628A5C + 5, (2, 1, 0), responses={6: 0})
    expect(macros[1], (1, 2, 0))
    for macro, action in ((15, 20), (24, 35), (28, 40), (33, 45)):
        expect(macros[macro], (3, action, 0))
    for macro, action in ((6, 6), (7, 7), (9, 9), (10, 10), (11, 11), (12, 12),
                          (13, 13), (19, 30), (21, 32), (22, 33), (23, 34),
                          (27, 38), (30, 42)):
        expect(macros[macro], (1, 1, 0))
        expect(macros[macro] + 4, (3, action, 0))
    for macro, angle, action in ((2, 10923, 2), (3, 16384, 3), (17, 5461, 23)):
        for sign in (-1, 1):
            for magnitude in (angle - 1, angle, angle + 1):
                accept = (magnitude >= angle) != (macro == 2)
                expect(macros[macro], (3, action, 0) if accept else "retry", yaw=sign * magnitude)
    expect(macros[4], "retry", responses={2: 0})
    for yaw in (-32768, -32767, -1, 0, 1, 32767):
        expect(macros[16] + 4, (3, 22 if -32768 < yaw < 0 else 21, 0), yaw=yaw)
    for macro, default in ((25, 37), (31, 43), (32, 44)):
        expect(macros[macro], (1, 1, 0))
        for branch, attack in enumerate((default, 32, 38)):
            expect(macros[macro] + 4, (3, attack, 0), responses={8: branch})
    return ledger


if __name__ == "__main__":
    if not __debug__:
        raise RuntimeError("Assertions required")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("emd", type=Path, help="Local expanded mhfemd")
    parser.add_argument("--elf", type=Path, default=ROOT / "research/mhfz/eboot.bin.elf")
    parser.add_argument("--bindings", type=Path, default=PLUGIN / "target/assets/bindings.rs")
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    blobs = [file.read_bytes() for file in (args.elf, args.emd, args.bindings)]
    counts = verify(*blobs)
    assert counts == {"weights": 3072, "forced": 256, "commands": 69}, counts
    if args.output:
        with args.output.open("x", encoding="utf8") as log:
            json.dump({"checks": counts, "inputs": [hashlib.sha256(x).hexdigest() for x in blobs]},
                      log, indent=2)
    print("District II Vita replay passed", counts)
