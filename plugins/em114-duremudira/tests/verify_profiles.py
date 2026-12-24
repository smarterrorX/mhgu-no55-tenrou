"""Round-trip the two GU 1.4 send paths to a stock reader and a No.55 reader."""
import struct
from pathlib import Path

from tenrou_replay import TenrouGame, boot, replay_parser

WRITE, READ = 0x1E4D14, 0x1E4F84
TAG = 0x98000000
PAIRS = tuple((16716 + 20 * i + k, 4097 + 256 * k) for i in range(3) for k in range(3))
HELLO = bytes(4) + b'WID1' + struct.pack('<IIH', 123456, 87654, 42) + bytes(14)


def replay(elf, sdk, plugin):
    g, other = TenrouGame(elf), TenrouGame(elf)
    from verify_equipment_registry import install_fake_heap
    install_fake_heap(g)
    install_fake_heap(other)
    g.prepare({WRITE, READ})
    boot(g, sdk, 0x9000000)
    boot(g, plugin, 0x5000000)
    assert {WRITE, READ} <= set(g.trampolines)
    process, eq, host = [g.alloc(n) for n in (128, 1376, 1024)]
    g.put(process + 16, 1)
    g.put(process + 36, 15)
    g.put(host + 520, 1)
    g.run(0x26E354, eq)
    g.put(eq + 1236, 0)
    g.put(eq + 28, 7 | 1 << 16)
    jewels = struct.pack('<3H',2645,2644,2646)
    g.cpu.mem_write(eq + 34, jewels)
    g.put(eq + 830, 321)
    g.put(eq + 842, 517)
    captured = []

    def sink(_, addr, size, target):
        assert 8 < size <= 2048
        captured.append((target, bytes(g.cpu.mem_read(addr, size))))
        return 0

    g.stub(0xB2BF40, sink)
    g.put(0x21267D4, host)
    def receive(t, data, expected):
        stream,payload,decoded = [t.alloc(n) for n in (32,2048,1472)]
        t.cpu.mem_write(payload, data[8:])
        t.run(0x8385E8, stream, payload, len(data)-8, 1)
        t.put(decoded, 0x17425BC)
        t.run(READ,decoded,stream,count=12_000_000)
        assert t.get(stream+8)==len(data)-8
        assert t.get(decoded+1400)==expected, (hex(t.get(decoded+1400)),hex(expected),bytes(t.cpu.mem_read(decoded+1436,32)))
        assert t.cpu.mem_read(decoded+42,6)==jewels
        assert t.half(decoded+1468)==321 and t.half(decoded+1470)==517
        return bytes(t.cpu.mem_read(decoded+1436,32))

    def send(sender, flags, owner, stock, full):
        g.cpu.mem_write(eq+1332,owner)
        before=bytes(g.cpu.mem_read(eq,1376))
        g.run(sender,process,eq,flags,2,count=12_000_000)
        assert bytes(g.cpu.mem_read(eq,1376))==before
        assert len(captured)==1
        target,data=captured.pop()
        assert target==(192 if sender==0x202640 else 2)
        small=receive(other,data,stock)
        tall=receive(g,data,full)
        assert tall==owner and small[:24]==owner[:24],(tall,small,owner)
    total=0
    for sender in (0x202640,0x202764):
        for item,trial in PAIRS:
            for level in range(3):
                for reply in (0,1):
                    real=TAG | (level<<17) | (item<<1) | reply
                    fallback=TAG | (trial<<1) | reply
                    for owner in (bytes(32), HELLO, b'Hunter'.ljust(32,b'\0'),
                                  '天廊猎人'.encode().ljust(32,b'\0'),b'X'*23+bytes(9)):
                        send(sender,real,owner,fallback,real)
                        total+=1
                    for busy in (bytes(24)+b'busytest',b'X'*24+bytes(8),
                                 b'Test\x00hidden'+bytes(21), b'X'*32):
                        send(sender,real,busy,fallback,fallback)
            for unrelated in (trial,trial+1,4103,4356,4740,16719):
                flags=TAG|unrelated<<1
                send(sender,flags,HELLO,flags,flags)
        send(sender,0x4D7000D1,bytes(32),0x4D7000D1,0x4D7000D1)
    print(f'{total} profile round trips, both senders. Trial IDs for stock readers, all three upgrades restored for No.55. Busy owner, third-party IDs and jewels preserved.')


if __name__=='__main__':
    cli=replay_parser(__doc__,'plugin','sdk')
    args=cli.parse_args()
    replay(args.elf.read_bytes(),args.sdk,args.plugin)
