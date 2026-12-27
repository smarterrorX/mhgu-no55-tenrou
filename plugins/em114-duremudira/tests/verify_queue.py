"""Check the native queue immediately after GU's damage call, before HitSync snapshots."""

from unicorn import UC_HOOK_CODE
from verify_erosion import fixture, replay_parser
from verify_venom import ICE, THUNDER, SAVE, character_save, select_character


def check(args):
    g, hunter, monster, status, _, hit, _, _ = fixture(args)
    # GU 1.4 173A24 and 176AD0 each call 9D6F8. These are *return* PCs.
    # At this point the enclosing 170968 dispatch is still executing, so a
    # post-dispatch observer cannot make this assertion pass.
    snapshots = []
    def watch(cpu, address, *_):
        snapshots.append((address, g.half(status + 1160), g.half(status + 1226)))
    for pc in (0x17420c, 0x177780):
        g.cpu.hook_add(UC_HOOK_CODE, watch, begin=pc, end=pc)
    rolls = [(x,y,bool(g.run(0x302208,x,y))) for x in range(3) for y in range(10)]
    assert sum(ok for _,_,ok in rolls)==10
    good = next((x,y) for x,y,ok in rolls if ok)
    failed = next((x,y) for x,y,ok in rolls if not ok)
    count = 0
    cases = (
        (16700, ICE, 21, False),
        (16748, THUNDER, 13, False),
        (16711, ICE, 9, False),
        (16704, ICE, 0, True),
        (16706, ICE, 0, True),
        (16744, THUNDER, 0, True),
        (16746, THUNDER, 0, True),
        (16710, ICE, 7, True),
        (16750, THUNDER, 7, True),
    )
    for item, element, dose, shot in cases:
        g.files[SAVE] = character_save({}, equipment=item)
        select_character(g, 0)
        for control in (1, 0, 1):
            g.write(monster + 29728, "B", control)
            for flags, roll, expected in ((element,good,dose), (element,failed,0),
                                          (THUNDER if element==ICE else ICE,good,0)):
                snapshots.clear()
                def payload(h):
                    g.put(h+72,flags)
                    g.write(h+80,'H',40)
                    g.write(h+148,'f',1.)
                    if shot:
                        shell = g.get(h + 12)
                        g.write(shell+5534,'HB',*roll)
                        data = g.alloc(48)
                        family = 52 if item % 20 == 10 else 42
                        g.put(shell + 4972, data)
                        g.write(data + 4, 'III', family, 41 if family == 52 else 18, hunter)
                    else:
                        g.write(hunter+9506,'HB',roll[0],roll[1]+1)
                direct=hit(shot=shot,configure=payload)
                assert len(snapshots)==1 and snapshots[0][1:]==(direct,expected), (
                    item,control,flags,roll,snapshots,direct,expected)
                assert g.half(status+1226)==expected
                count+=1
    # Reports include all 38 signed shorts starting at +0x488. Verify the
    # offset and that each contact added exactly one dose, never one per view.
    assert 0x488+2*33==1226
    assert count == len(cases) * 9 == 81
    print(f"{count} positive and negative contacts inspected before 170968 returns, owner/guest/owner.")


if __name__=='__main__':
    check(replay_parser(__doc__,'native','sdk','plugin').parse_args())
