"""District II G: real GU launcher and HDE pair, staged MOT cursors and dummy scene.

Requires the G motion + reaction candidates together, and a matching em114
host. Does not run a game, emulate a network or write a save. The original
GU receiver commits the hunter action; only the incoming fixture HP, pose
and the model's progression are supplied by the harness.
"""
from argparse import ArgumentParser
from hashlib import sha256
from math import dist, isfinite
from pathlib import Path
import gc
import json
from struct import unpack_from

from verify_d2_combat import assets, u16, u32
from verify_d2_ailments import Arena, DEFENSE, HP
from unicorn import UC_HOOK_CODE, arm_const as arm

CASES = ("collision", "late", "phase1", "no_launch", "blocked", "evasion", "stale", "wrong_serial",
         "other_source", "remote", "wrong_area", "handoff", "leave", "lethal", "no_hit", "guard_up",
         "reused_set", "reused_revision")


class Capture(Arena):
    def __init__(self, args, data):
        super().__init__(args, data)
        g, h = self.g, self.h
        # GU AA314 -> 497CC -> 503178 asks the stage for a terrain
        # class during the 111/127 transition. This actor-only scene
        # has no terrain table; exercise GU's own +0x400 null-table
        # fallback (50328C) without stubbing the native query.
        assert g.get(0x1838C70) == 0x18977A0
        if not g.get(0x18977A0):
            g.put(0x18977A0, g.alloc(8192))
        assert g.run(0x497CC, 1, 0) == 1
        # The 111 -> 127 ground stride also calls 49C68 -> 1835B8.
        # Keep its real segment normalization and terrain-mask callback.
        # 182F70 is the query against the unloaded stage BSP, not a
        # monster/hunter damage test. Supply a flat, unobstructed lane.
        self.paths = []
        def terrain(manager, start, end, area):
            assert manager == g.get(0x21270E0) and area == 1
            p = unpack_from("<3f", g.cpu.mem_read(start, 12))
            q = unpack_from("<3f", g.cpu.mem_read(end, 12))
            assert all(isfinite(v) for v in (*p, *q)) and p[1] == q[1]
            self.paths.append(dist(p, q))
            return 0
        g.replace(0x182F70, terrain)
        self.requests = []
        self.transitions = []
        self.status = g.get(self.a + 5160)
        self.body = self.status + 2456
        # Observe the final monster request; keep the native D2 choice and
        # SDK registration. The renderer must not enter another clip for us.
        def request(actor, group, slot, mode):
            assert actor == self.a
            self.requests.append((group,slot))
            return 1
        g.replace(g.trampolines[0x76154], request)
        # Retain GU's reaction table, angle choice, 2831E0 request and
        # 283090 action assignment. Omit the per-weapon multiplayer wrapper.
        g.cpu.hook_del(g.traps.pop(0x2F22E8))
        v = g.get(h)
        g.put(v + 760, 0x283090)
        for offset in (140, 148, 1848):
            g.put(v + offset, g.get(v + 152))
        joint, point = g.alloc(64), g.alloc(4)
        g.stub(point, lambda *_: joint)
        g.put(v + 212, point)
        for pc in (0x281998, 0x282FD8, 0x2A25A8, 0x27C6F8, 0xE6890):
            g.replace(pc)
        # No renderer or camera. Yaw is zero in this fixture.
        for pc, bits in ((0x13EFDE8, 0), (0x13EFDF4, 0x3F800000)):
            g.replace(pc, lambda *_, k=bits: g.cpu.reg_write(arm.UC_ARM_REG_S0, k) or 0)
        def commit(cpu, pc, *_):
            if cpu.reg_read(arm.UC_ARM_REG_R0)==h:
                self.transitions.append((cpu.reg_read(arm.UC_ARM_REG_R1),cpu.reg_read(arm.UC_ARM_REG_R2)))
        g.cpu.hook_add(UC_HOOK_CODE,commit,begin=0x283090,end=0x283090)
        self.tick(129)

    def attempt(self, elevated=False):
        g = self.g
        if elevated:
            g.put(self.status + 880, 20000)
            self.tick(131)
        self.tick(251)
        assert g.clips[-1]==111,g.clips[-5:]
        for next_clip in (127,109):
            assert g.tick(self.a,251,enter=False,frame=1.,ended=True)==(3,251)
            assert g.clips[-1]==next_clip,g.clips[-5:]
        # The SDK asks about a segment 100 units beyond the intended
        # destination. The actor still moves by its own 44 * 32 / rate.
        expected = 44. * 32. / (1.05 if elevated else 1.) + 100.
        assert any(abs(x-expected)<.25 for x in self.paths), (self.paths,expected)
        assert abs(unpack_from("<f",g.cpu.mem_read(self.status+920,4))[0]-1.3)<1e-5
        assert not self.requests,self.requests
        self.opened.clear()
        self.tick(251,1.)
        self.tick(251,2.)
        self.tick(251,3.)
        assert not self.opened
        self.tick(251,4.)
        self.borrow(93 if elevated else 92)
        assert not self.requests
        return self.serial

    def borrow(self, row):
        g = self.g
        assert len(self.opened)==1 and self.opened[0]==(self.body,self.row(row)), self.opened
        assert u16(self.row(row),10) >> 8 == 30
        assert self.row(row)[9] == 1
        assert abs(unpack_from("<f",g.cpu.mem_read(self.body+96,4))[0]-34.) < 1e-5
        assert g.run(0x169328,self.body)
        self.select(self.body,row)

    def launch(self):
        g, h = self.g, self.h
        action = (g.half(h+9478),g.half(h+9482))
        assert action in ((64,6),(64,7)) and action in self.transitions, (action,self.transitions)
        assert g.cpu.mem_read(h+5,1)[0] == 0
        g.run(0x2BB164,h,action[1]-6)
        assert g.cpu.mem_read(h+5,1)[0] == 1
        assert g.run(0x2A680C,h)==1
        vx,vy,vz=unpack_from("<3f",g.cpu.mem_read(h+4112,12))
        assert vy>0, (action,vx,vy,vz)
        return dict(action=action,trajectory=(vx,vy,vz))

    def check(self,case):
        g,a,h=self.g,self.a,self.h
        first=self.attempt(case=="phase1")
        if case=="no_hit":
            for age in range(3,61):
                g.tick(a,251,enter=False,frame=min(30.,age+2.),ended=age>=28)
                if age<36:
                    assert g.half(self.body+52)==first and g.cpu.mem_read(self.body+5,1)[0]
                else:
                    assert not g.cpu.mem_read(self.body+5,1)[0],age
                if self.requests:
                    assert age==58 and self.requests==[(3,254)],(age,self.requests)
                    break
            assert self.requests==[(3,254)] and not self.receipts
            return dict(case=case,serial=first,requests=self.requests)
        if case=="remote":
            # Local authority flag only. No artificial foreign packet.
            g.write(a+29728,"B",0)
        if case=="late":
            for age in range(3,36):
                g.tick(a,251,enter=False,frame=min(30.,age+2.),ended=age>=28)
                assert g.half(self.body+52)==first
        self.start(hp=1 if case=="lethal" else HP,action_bit=int(case=="evasion"),
                   area=0 if case=="wrong_area" else 1,skill=171 if case=="guard_up" else None,
                   new_serial=case=="wrong_serial",other_owner=case=="other_source")
        if case=="guard_up":
            g.cpu.hook_del(g.traps.pop(0x2F2BA0))
            for pc in (0x2F2EDC,0x2F2FA0):
                g.replace(pc)
            for off in (1412,1416,1420,1424,1428):
                g.put(g.get(h)+off,g.get(g.get(h)+520))
            g.write(self.armor+1236,"B",3)
            g.write(h+5088,"f",9000.)
            g.put(h+9488,0x10)
            g.put(h+5280,0)
            g.write(h+12824,"H",0)
        forced_blocked = 0
        if case=="blocked":
            # Invalidate the ticket via the real TEX3 provider, distinct
            # from GU granting a guard. Row 19 cannot be shielded. Keep
            # the receipt of this one injected notification in the trace.
            begin = len(self.trace)
            g.run(self.blocked,h)
            assert self.trace[begin:] == [self.blocked], self.trace[begin:]
            forced_blocked = 1
        if case=="evasion":
            g.write(h+10058,"B",0)
        rec=self.settle(stale=case=="stale")
        proof=dict(case=case,serial=first,receipt=rec,terrain_lengths=self.paths.copy(),
                   forced_block_notifications=forced_blocked,
                   native_block_notifications=rec["guard"]-forced_blocked)
        assert rec["guard"] == forced_blocked,rec
        if forced_blocked:
            assert rec["take"] == rec["settle"] == rec["check_ice"] == 1,rec
        if case=="lethal":
            assert not rec["hp"] and not rec["settle"]
        else:
            assert rec["hp"]==HP-rec["pending_hp"]<HP and not proof["native_block_notifications"],rec
            assert rec["toxin"]==int(case=="phase1"),rec
            assert rec["defense"]==(1 if case=="phase1" else DEFENSE),rec
            if case!="no_launch":
                proof["native"]=self.launch()
        if case=="leave":
            g.write(g.get(0x188CA48)+73,"B",0)
        if case=="handoff":
            g.write(a+29728,"B",0)
        # GU may reuse a slot and controller without changing this address.
        # Change only the spawn key after a real paid native launch.
        replaced = {"reused_set": (438, "H"), "reused_revision": (23744, "B")}.get(case)
        if replaced:
            offset, fmt = replaced
            prior = bytes(g.cpu.mem_read(self.status+offset, 2 if fmt=="H" else 1))
            g.write(self.status+offset,fmt,int.from_bytes(prior,"little")^1)
        sample=30. if case=="late" else 5.
        g.tick(a,251,enter=False,frame=sample,ended=case=="late")
        if replaced:
            g.cpu.mem_write(self.status+offset,prior)
            self.tick(251,6.)
            assert g.half(h+5078)==rec["hp"]
        if case in ("leave","handoff","remote"):
            g.write(a+29728,"B",1)
            g.write(g.get(0x188CA48)+73,"B",1)
            self.tick(251,6.)
        accepted=case in ("collision","phase1","guard_up","late")
        assert self.requests==([(3,253)] if accepted else []),(case,self.requests,g.logs[-5:])
        proof["branch"]=self.requests.copy()
        if accepted:
            self.tick(253)
            assert g.clips[-1]==113,g.clips[-4:]
            self.opened.clear()
            for frame in (87.,88.,89.):
                self.tick(253,frame)
            assert not self.opened
            self.tick(253,90.)
            self.borrow(95 if case=="phase1" else 94)
            assert first!=self.serial and self.row(self.index)[6]==2
            # Separate hunter. Do not bypass protected airborne frames on
            # the previously launched character to force this follow-up.
            self.start()
            second=self.settle()
            assert second["pending_hp"]>0 and second["hp"]==max(0,HP-second["pending_hp"]),second
            assert self.requests==[(3,253)]
            proof["independent_finisher"]=second
        return proof


def main():
    if not __debug__:
        raise RuntimeError("assertions required")
    ap=ArgumentParser(description=__doc__)
    ap.add_argument("native",type=Path)
    for option in ("elf","sdk","romfs","output"):
        ap.add_argument("--"+option,type=Path,required=True)
    ap.add_argument("--case",nargs="+",choices=CASES,default=CASES)
    args=ap.parse_args()
    args.host=args.native/"plugins/em114_duremudira.nro"
    args.plugin=args.native/"plugins/em115_duremudira_district2.nro"
    arc=args.native/"arc/enemy/em115_00.arc"
    data=assets(arc)
    hde=data["attackdata"]
    assert u32(hde,8)==112
    assert [hde[16+32*i+6] for i in range(92,96)]==[3,3,2,2]
    report=dict(sha256={p.name:sha256(p.read_bytes()).hexdigest() for p in
                (args.elf,args.sdk,args.host,args.plugin,arc)},cases=[])
    with args.output.open("x",encoding="utf8") as f:
        for name in args.case:
            print("capture",name,flush=True)
            rec=Capture(args,data).check(name)
            report["cases"].append(rec)
            print(name,rec["serial"],rec.get("branch",rec.get("requests")),flush=True)
            gc.collect()
            f.seek(0)
            json.dump(report,f,indent=2)
            f.truncate()
            f.flush()


if __name__=="__main__":
    main()
