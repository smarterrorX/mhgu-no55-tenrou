"""Check actual SDK snapshots, serialized GU fallback rows and same-build reads."""
from pathlib import Path
import struct
from tenrou_replay import replay_parser, TenrouGame, boot
from verify_forge import prepare, SAVE, character_save, select_character
from verify_weapon_ids import strncpy
from verify_profiles import READ, WRITE

# These are row numbers, not the physical model numbers.
ROWS = [11,11,8,10,15,0,15,9,11,13,13,9,9,10,8]
LABELS = ['铁剑','猎人匕首','铁锤','铁长枪','十字重弩',None,'猎枪','铁刀','铁斧',
          '铁铳枪','强力猎弓','双短剑','铁号角','铁刺刀','精锐讨伐队盾斧']

def wire(elf, sdk, plugin, native, romfs, mode="wid2"):
    g, api, roster = prepare(elf,sdk,native)
    TenrouGame.prepare(g,{WRITE,READ})
    boot(g, plugin, 0x5000000)
    raw = TenrouGame(elf)
    from verify_equipment_registry import install_fake_heap
    install_fake_heap(raw)
    manager=g.get(0x1885B58)
    local,peer=manager+124,manager+7004+1376
    g.run(0x26E354,local)
    g.put(local+28,7|(1<<16))
    g.put(local+1236,0)
    g.put(0x18843F0,g.alloc(0x16280))
    g.stub(0x3F8398,lambda *_:0)
    g.stub(0x22D8B4,lambda _,i,*rest:i==1)
    g.stub(0x22E474,lambda *_:0)
    g.stub(0x83EC90,lambda *_:938521)
    for addr in (0x9FBA6C,0x4D390C,0x26FCA4,0x4D399C,0xE173C,0x26E50C,
                 0x26E580,0x4D31E8,0x26FC24,0xE174C,0x561F44):
        g.stub(addr,lambda *_:0)
    g.stub(0x13EFE3C,lambda dst,src,n,_:strncpy(g,dst,src,n))
    g.stub(0x26FDE8,lambda obj,ready,*_:g.put(obj+1288,ready))
    g.stub(0x26FDDC,lambda obj,*_:g.get(obj+1288))
    process, packet, stream, data = (g.alloc(n) for n in (128,1472,32,2048))
    sent=[]
    def capture(_,__,p,kind):
        assert kind==16
        sent.append(bytes(g.cpu.mem_read(p,1472)))
    g.stub(0x9FC394,capture)
    g.stub(g.originals[0x9FC3D8],capture)
    def receive(blob):
        g.cpu.mem_write(packet,blob)
        g.run(0x202894,process,packet,1,count=12_000_000)
    def broadcast():
        sent.clear()
        g.run(0x202640,process,local,0,count=12_000_000)
        return list(sent)
    def send(buf):
        g.cpu.mem_write(packet,buf)
        g.run(0x8385E8,stream,data,2048,2)
        g.run(WRITE,packet,stream,count=12_000_000)
        assert bytes(g.cpu.mem_read(packet,1472))==buf
        n=g.get(stream+8)
        assert 128<n<=2048,n
        return bytes(g.cpu.mem_read(data,n))
    def decode(t,blob):
        msg,p,st=t.alloc(1472),t.alloc(2048),t.alloc(32)
        t.cpu.mem_write(p,blob)
        t.run(0x8385E8,st,p,len(blob),1)
        t.put(msg,0x17425BC)
        t.run(READ,msg,st,count=12_000_000)
        assert t.get(st+8)==len(blob)
        return bytes(t.cpu.mem_read(msg,1472))
    def show(blob,kind):
        obj=decode(raw,blob)
        carrier=struct.unpack_from('<I',obj,36)[0]
        assert carrier&~0x8000==((7+kind)|(ROWS[kind]<<16)),(kind,hex(carrier),obj[1436:1468])
        return obj
    def named(hello,item,kind):
        # Real guild rooms can populate the temporary owner even for a human.
        # A receiver with no add-on still sees an unchanged, terminated name.
        entries=[(b'Tester'.ljust(32,b'\0'),True),('天廊猎人'.encode().ljust(32,b'\0'),True),
                 (b'A'*23+bytes(9),True),(b'X'*24+bytes(8),False),
                 (b'Test\x00busy'.ljust(32,b'\0'),False),(b'Test'+bytes(20)+b'busytest',False)]
        for owner,room in entries:
            src=bytearray(hello)
            src[1436:1468]=owner
            blob=send(bytes(src))
            stock=show(blob,kind)
            tail=(b'T55b'+struct.pack('<HH',item,ROWS[kind])) if room else owner[24:]
            assert stock[1436:1468]==owner[:24]+tail,(item,owner)
            assert decode(g,blob)[1436:1468]==stock[1436:1468]
        # A different stock row and Palico record are not ours.
        for pos,val in ((38,2),(1244,15)):
            src=bytearray(hello)
            src[1436:1468]=entries[0][0]
            src[pos]=val
            dst=decode(raw,send(bytes(src)))
            assert dst[1436:1468]==entries[0][0] and dst[36:40]==src[36:40]
    def labels(value):
        first,second=value
        return first.ljust(32,b'\0')+second.ljust(32,b'\0')
    def named_roundtrip(item,kind,i,level,first):
        # GU sends two 32-byte temporary strings. The receiving SDK still
        # validates the original WID1 session, serial, profile and jewels.
        names=labels([(b'Alpha',b'Alpha'),('天廊'.encode(),b'Player'),(b'A'*17,b'A'*17)][i])
        before=bytes(g.cpu.mem_read(local,1376))
        g.cpu.mem_write(local+1300,names)
        def roundtrip(record,announced):
            payload=send(record)
            stock=show(payload,kind)
            # The GU bit 15 in the low half is independent of class/row.
            assert stock[36:38]==record[36:38]
            assert stock[1422:1426]==b'WIDN'
            assert stock[1404:1422]+bytes(14)+stock[1436:1454]+bytes(14)==names
            assert struct.unpack_from('<H',stock,1454)[0]==announced
            return decode(g,payload)
        try:
            if first:
                for owner in (b'x'*24+bytes(8),b'Name'+bytes(20)+b'occupied'):
                    busy=labels((b'Hunter',owner))
                    g.cpu.mem_write(local+1300,busy)
                    base=show(send(broadcast()[0]),kind)
                    assert base[1404:1468]==busy
                    assert bytes(g.cpu.mem_read(local+1300,64))==busy
                g.cpu.mem_write(local+1300,names)
            first_packet=roundtrip(broadcast()[0],0)
            if first:
                receive(first_packet)
            def directed():
                g.run(0x202764,process,local,0,1,count=12_000_000)
                return roundtrip(sent[-1],item)
            if first:
                corrupted=bytearray(directed())
                corrupted[1467]^=1
                receive(bytes(corrupted))
                g.run(0xDB7E0,peer+24,until=0xDB81C)  # GU retail data lookup, no extension bound
            record=directed()
            assert struct.unpack_from('<I',record,36)[0]&~0x8000==((7+kind)|(1<<16))
            receive(record)
            assert g.run(0xDB7E0,peer+24)==level['attack'],(item,i,g.logs[-3:])
            assert bytes(g.cpu.mem_read(peer+1300,64))==names
            if first:
                receive(first_packet)
                assert g.run(0xDB7E0,peer+24)==level['attack']
                assert bytes(g.cpu.mem_read(peer+1300,64))==names
            assert bytes(g.cpu.mem_read(local+1300,64))==names
        finally:
            g.cpu.mem_write(local+1300,before[1300:1364])
        assert bytes(g.cpu.mem_read(local,1376))==before
    def wid2(item,kind,i,level,first):
        # Armor union only. No byte of either name belongs to a high-ID weapon.
        # One legal GU Lv.1 row remains usable by an unmodified game.
        original=bytes(g.cpu.mem_read(local,1376))
        names=labels([(b'Alpha',b'Alpha'),('天廊'.encode(),b'Player'),
                      (b'Hunter',b'Named player with a long label')][i])
        slots=range(1,6)
        def check(record):
            blob=send(record)
            stock=decode(raw,blob)
            member=decode(g,blob)
            header=struct.unpack_from('<I',stock,36)[0]
            assert header&~0x8000==((7+kind)|(1<<16)),(item,kind,hex(header))
            assert stock[36:40]==member[36:40]==record[36:40]
            assert stock[1404:1468]==member[1404:1468]==names
            places=[48+44*s for s in slots if member[48+44*s:52+44*s]==b'WID2']
            assert len(places)==1,(item,places)
            at=places[0]
            assert stock[at:at+24]==member[at:at+24]==record[at:at+24]
            assert struct.unpack_from('<H',member,at+10)[0]==item
            assert member[at+12]==i and member[at+13]&127==kind
            return member,at
        try:
            g.cpu.mem_write(local+1300,names)
            hello,at=check(broadcast()[0])
            if first:
                bad=bytearray(hello)
                bad[at+20]^=1
                receive(bytes(bad))
                g.run(0xDB7E0,peer+24,until=0xDB81C)
            else:
                receive(hello)
                assert g.run(0xDB7E0,peer+24)==level['attack'],(item,i,'broadcast')
            g.run(0x202764,process,local,0,1,count=12_000_000)
            direct,pos=check(sent[-1])
            receive(direct)
            assert bytes(g.cpu.mem_read(packet+pos,24))==bytes(24)
            assert g.run(0xDB7E0,peer+24)==level['attack'],(item,i,'unicast')
            assert bytes(g.cpu.mem_read(peer+1300,64))==names
            if first:
                receive(hello)
                assert g.run(0xDB7E0,peer+24)==level['attack']
            assert bytes(g.cpu.mem_read(local+1300,64))==names
        finally:
            g.cpu.mem_write(local+1300,original[1300:1364])
        assert bytes(g.cpu.mem_read(local,1376))==original

    first=True
    first_named=True
    assert mode in ("wid2","all","named","blank")
    checked=0
    for item,(kind,w) in roster.items():
        if kind>=15:continue
        b=(romfs/f'nativeNX/chS/table/weapon{kind:02}MsgData_chS.gmd').read_bytes()
        names=b[41+struct.unpack_from('<I',b,36)[0]:].decode().split('\0')[::6]
        assert names[ROWS[kind]]==LABELS[kind]
        for i,level in enumerate(w['levels']):
            checked+=1
            g.files[SAVE]=character_save({},equipment=item,upgrade=i)
            select_character(g,0)
            assert g.run(0xDB7E0,local+24)==level['attack']
            if mode=='wid2':
                wid2(item,kind,i,level,first)
                first=False
                continue
            if mode!='blank':
                named_roundtrip(item,kind,i,level,first_named)
                first_named=False
            if mode=='named':
                continue
            before=bytes(g.cpu.mem_read(local,1376))
            hello=broadcast()[0]
            assert hello[1440:1444]==b'WID1' and not any(hello[1454:1456])
            offer=send(hello)
            show(offer,kind)
            if i==2:named(hello,item,kind)
            if first:
                receive(decode(g,offer))
                first=False
            g.run(0x202764,process,local,0,1,count=12_000_000)
            full=sent[-1]
            assert struct.unpack_from('<H',full,1454)[0]==item
            payload=send(full)
            show(payload,kind)
            decoded=decode(g,payload)
            assert struct.unpack_from('<I',decoded,36)[0]&~0x8000==((7+kind)|(1<<16))
            receive(decoded)
            assert g.run(0xDB7E0,peer+24)==level['attack'],(item,i,g.logs[-3:])
            assert bytes(g.cpu.mem_read(local,1376))==before
        print(item,'Lv1-3','GU row 1' if mode=='wid2' else LABELS[kind],mode,'restored',flush=True)
    if mode=='wid2':
        assert checked==126
        print("WID2: 42 native weapons x 3 levels, broadcast and unicast, GU Lv.1, original names, mismatch and stale update OK")
        return
    if mode!='named':
        print('42 native weapons, 126 broadcast and 126 directed packets. GU reader, matching SDK/plugin reader. 336 named or unrelated profile checks.')
    if mode!='blank':
        print(f'WIDN: {checked} named profiles, GU carrier, SDK levels, visible names, mismatched definition and delayed announcement checked.')

if __name__=='__main__':
    parser=replay_parser(__doc__,'native','sdk','plugin','romfs')
    parser.add_argument('--mode',choices=('wid2','blank','named','all'),default='wid2')
    a=parser.parse_args()
    wire(a.elf.read_bytes(),a.sdk,a.plugin,a.native,a.romfs,a.mode)
