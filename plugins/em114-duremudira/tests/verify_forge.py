"""Replay No.55's packaged gear and item tables through the installed SDK."""
import json
import struct
import sys
from pathlib import Path

from tenrou import ROOT, PLUGIN, parser
sys.path.insert(0, str(ROOT / "plugins/mhgu-sdk-runtime/tests"))
from verify_weapon_ids import HOOKS, MANAGER, SAVE, api_for, boot, character_save, save_character, select_character
from verify_equipment_registry import install_fake_heap, PWL_FNS, make_table_obj
from verify_style import style_descriptor
from verify_trade import A, B, DOWN, LEFT, RIGHT, Facility, setup_items

def extension(g,api,kind):
    descriptor, name, group = g.alloc(8), g.alloc(16), g.alloc(48)
    g.cpu.mem_write(group, f"Type {kind}\0".encode())
    g.cpu.mem_write(descriptor, struct.pack("<H?B", kind, False, 13))
    g.cpu.mem_write(name, b"Trial\0")
    style = style_descriptor(g, 42+kind, 0x10000 | kind)
    g.cpu.mem_write(style + 16, b"\1")
    assert g.run(g.get(api), descriptor, style, group, name, 0) == 0

def prepare(elf,sdk,native,extra_hooks=(),*,controllers=None,reverse=False):
    g=boot(elf,character_save({}),order=())
    install_fake_heap(g)
    hooks=set(HOOKS)|set(extra_hooks)|{0x19355C,0x19222C,0x1943D4,0x194408,0x19443C,0x194460,
        0x19A55C,0x19A4EC,0x19E180,0x19E0AC,0x199AE4,0xB84114}
    g.inline_hooks=g.inline_hooks|hooks
    g.grid_hooks=g.grid_hooks|set(HOOKS)|set(extra_hooks)
    roster={}
    for p in sorted((native/'table/equipment/weapon').glob('*/no55.json')):
        d=json.loads(p.read_bytes())
        g.romfs['app:/nativeNX/'+p.relative_to(native).as_posix()]=p.read_bytes()
        for w in d['equipments']:
            roster[w['id']]=(d['weapon'],w)
    assert len(roster)==51
    g.romfs['app:/nativeNX/table/item/duremudira.json']=(native/'table/item/duremudira.json').read_bytes()
    scene=g.alloc(256)
    g.put(0x188CA48,scene)
    g.cpu.mem_write(scene+165,b'\x08')
    modules=[(sdk,0x9000000)]
    for i,path in enumerate((controllers or {}).values()):
        modules.append((path,0x9200000+i*0x200000))
    for path,address in reversed(modules) if reverse else modules:
        ex=g.load(path,address)
        g.run(ex['forge_onLoad'],MANAGER)
        g.run(ex['forge_onInit'],MANAGER,count=140_000_000)
    api=api_for(g,b'mhgu::WeaponRegistryV9',b'WPN9')
    if controllers is None:
        for kind in (16,17,18):
            extension(g,api,kind)
    select_character(g,0)
    registered=0
    for ident,(kind,w) in roster.items():
        for tier,level in enumerate(w['levels']):
            ptr=g.run(g.get(api+28),ident,tier)
            if kind>=16 and controllers is not None and kind not in controllers:
                assert not ptr,(ident,tier)
                continue
            registered+=1
            assert ptr and g.half(ptr)==level['attack'],(ident,tier,g.logs[-10:])
        assert not g.run(g.get(api+28),ident,3)
    print(f'WPN9: {registered} level records registered, 51 Lv4 queries rejected.',flush=True)
    manager=g.alloc(40032)
    g.put(0x1885B58,manager)
    local=manager+124
    g.stub(0x276278,lambda *_:0)
    g.stub(0x275A30,lambda *_:local)
    g.put(local+28,7|(1<<16))
    g.cpu.mem_write(local+1236,b'\0')
    tables=g.alloc(560)
    pwl=make_table_obj(g,PWL_FNS,200)
    g.put(tables+4*97,pwl)
    g.stub(g.trampolines[0x13C630],lambda *_:1)
    assert g.run(0x13C630,tables)==1
    expected=200+sum(k==0 for k,_ in roster.values())
    # The installed controllers may append their own trial carriers.
    assert g.get(pwl+100)>=expected
    if controllers is None:
        assert g.get(pwl+100)==expected
    # GU reads the stock kinsect model and level from sEquipData when
    # painting an insect glaive upgrade. No kinsect alteration is involved.
    g.put(g.get(0x1838BCC),tables)
    # A populated SDK box can also reference ordinary equipment. Keep GU's
    # empty base records valid during the smith's upgrade-list traversal.
    empty=g.alloc(128)
    for offset in range(0x88,0xc4,4):
        g.put(tables+offset,empty)
    for offset,count,stride in ((0x10c,32,56),(0x110,20,16),(0x114,18,16)):
        table,entries=g.alloc(128),g.alloc(stride*count)
        g.put(tables+offset,table)
        g.put(table+100,count)
        g.put(table+108,entries)
        for i in range(count):
            g.put(entries+i*stride+4,i)
    # Empty skill categories for the unequipped test hunter.
    data=g.get(g.get(0x1838BC4))
    if not data:
        data=g.alloc(3072)
        g.put(g.get(0x1838BC4),data)
    skills=g.alloc(128)
    g.put(data+0x13c,skills)
    g.put(skills+100,512)
    g.put(skills+108,g.alloc(512*24))
    return g,api,roster


def supplies(g,native):
    g.put(0x188C670,g.alloc(27704))
    g.put(g.get(0x1897F78)+36,9_999_999)
    _,box,_=setup_items(g)
    table=g.get(0x18583A8)
    raw=g.get(table+28)
    block=g.alloc(8+56*2991)
    g.put(block,56)
    g.put(block+4,2991)
    g.put(raw+100,2991)
    g.put(raw+108,block+8)
    for item in (329,334):
        row=block+8+item*56
        g.put(row,0x173ED80)
        g.put(row+8,item)
        g.cpu.mem_write(row+13,bytes((4,99)))
    empty,gmd=g.alloc(128),g.alloc(32)
    g.put(table+56,gmd)
    g.put(0x18583AC,gmd)
    g.stub(0x152960,lambda _m,k,*_:raw if k==56790 else (empty if k==56791 else gmd))
    g.stub(0x1937C4, lambda *_:0)
    g.stub(0x1938C4, lambda *_:0)
    g.run(0x19355C,table,count=100_000_000)
    assert g.get(raw+100)>34893,(g.get(raw+100),g.logs[-5:])
    itm=api_for(g,b'mhgu::ItemRegistry',b'ITM1')
    rows=json.loads((native/'table/item/duremudira.json').read_bytes())['items']
    check=g.get(itm+8)
    for item in rows:
        k=item['id']
        assert g.run(check,k)==1,k
        label=g.string(g.run(0xB84114,gmd,k*2))
        assert label==item['name']['chS'],(k,label)
    assert not g.run(check,21321)
    print('ItemRegistry: medicine, 30 materials, no external ingredients. Confirmed name of 34893.',flush=True)
    stock={x['id'] for x in rows if x['id']!=30674}
    positions={}
    for index,item in enumerate(sorted(stock)):
        addr=box+26+4*index
        g.put(addr,item|(500<<16))
        positions[item]=addr
        assert g.run(0x199048,box,item)==500,item
    return positions

def main():
    cli=parser(__doc__,'native','sdk')
    cli.add_argument('--elf',type=Path,default=ROOT/'research/mhgu/main.elf')
    cli.add_argument('--from-kind',type=int,default=0)
    args=cli.parse_args()
    # The fixture heap never frees. Reset between routes and controller groups.
    passed=0
    for line in (0, 2):
        for extended in (False, True):
            passed += trade(args, line, extended)
    print(f'{passed} forges and {2*passed} upgrades passed.')
    if args.from_kind==0:
        assert passed==34


def check_existing(before, after, added):
    """An in-memory forge may append one item. Never renumber old equipment."""
    assert before["version"] == after["version"]
    for key in ("equipment_sets", "weapon_styles"):
        assert before["data"].get(key) == after["data"].get(key), key
    original = before["data"]["equipment_box"]
    changed = after["data"]["equipment_box"]
    assert changed.get("equipped") == original.get("equipped")
    assert changed["next_id"] == added + 1
    assert changed["instances"].keys() == original["instances"].keys() | {str(added)}
    for key, item in original["instances"].items():
        assert changed["instances"][key] == item, key
    for key, item in original.get("positions", {}).items():
        assert changed["positions"].get(key) == item, key


def trade(args, line, extended, *, sample=None):
    g,api,roster=prepare(args.elf.read_bytes(),args.sdk,args.native)
    labels={k: (roster[16700+k][1]['name'],roster[16740+k][1]['name'],roster[16720+k][1]['name'])
            for k,_ in roster.values()}
    roster={i:(k,w) for i,(k,w) in roster.items() if (i-16700)//20 == line and (k>=16) == extended and k>=args.from_kind}
    positions=supplies(g,args.native)
    out=g.alloc(8)
    instance=g.get(api+16)
    wallet=g.get(0x1897F78)+36
    order=[0,7,1,11,2,12,3,9,8,14,13,6,4,10]
    def inventory():
        return {k:g.half(addr+2) for k,addr in positions.items()}
    def paid(ident,step,cost,before,recipe):
        assert g.run(instance,ident_id,out) and (g.half(out+4),g.half(out+6))==(ident,step), (
            ident,step,bytes(g.cpu.mem_read(out,8)),shop.rows,bytes(g.cpu.mem_read(shop.owner+4,4)),g.logs[-3:])
        used=inventory()
        diff={k:before[k]-used[k] for k in before if used[k]!=before[k]}
        assert diff==dict(recipe['materials']),(ident,step,diff,recipe)
        base=roster[ident][1]['price']
        fee=(base+base//2,2*base,3*base)[step]
        assert cost-g.get(wallet)==fee,(ident,step,cost,g.get(wallet),fee)
    for ident,(kind,w) in roster.items():
        g.files[SAVE]=sample if sample else character_save({})
        baseline=json.loads(g.files[SAVE])
        box=baseline['data'].get('equipment_box',{})
        ident_id=box.get('next_id',1)
        select_character(g,0)
        assert not g.run(instance,ident_id,out)
        shop=Facility(g,True)
        shop.connect()
        if kind<15:
            g.run(0x557D90,shop.cursor,order.index(kind))
        else:
            g.run(0x557D90,shop.cursor,13)
            for _ in range(kind-15):
                shop.press(DOWN)
            assert shop.render_category()[kind-16]==f'Type {kind}',shop.rows
        shop.press(A)
        white,blue,legacy=labels[kind]
        visible=set(shop.rows.values())
        assert {white,blue} <= visible and legacy not in visible,(kind,shop.rows)
        target=next((index for index,name in shop.rows.items() if name==w['name']),None)
        assert target is not None,(ident,shop.rows)
        for _ in range(target):shop.press(DOWN)
        old,stocks=g.get(wallet),inventory()
        if ident in (16700,16716,16740,16756):
            shop.press(A)
            shop.press(B)
            # GU keeps the cursor on No until the negative choice is acknowledged.
            if g.cpu.mem_read(shop.owner+4,2)==bytes((3,14)):
                shop.press(A)
            assert g.cpu.mem_read(shop.owner+4,2)==bytes((3,0))
            assert g.get(wallet)==old and inventory()==stocks
            assert not g.run(instance,ident_id,out)
            print(f'{ident} cancelled: no debit, no instance',flush=True)
        if ident in (16700,16716):
            # Recheck a changing box at confirmation. A shortfall must neither
            # debit other materials or cash nor create a partial instance.
            shop.press(A)
            g.put(positions[34893],34893|(2<<16))
            short=inventory()
            shop.press(A)
            assert g.get(wallet)==old and inventory()==short
            assert not g.run(instance,ident_id,out)
            g.put(positions[34893],34893|(stocks[34893]<<16))
            print(f'{ident} insufficient iron at confirmation: no debit, no instance',flush=True)
        shop.press(A)
        shop.press(A)
        paid(ident,0,old,stocks,w['forge_recipe'])
        shop.answer_equip(False)
        shop.press(B)
        shop.press(B)
        if sample:
            save_character(g)
            current=json.loads(g.files[SAVE])
            check_existing(baseline,current,ident_id)
            # This isolated smith starts with an empty native box. The SDK
            # reuses the first available cell when no position is recorded.
            inventory_box=current['data']['equipment_box']
            occupied=set()
            for key in sorted(inventory_box['instances'],key=int):
                if 'equipment' not in inventory_box['instances'][key]:
                    continue
                slot=inventory_box.get('positions',{}).get(key)
                if slot is None or slot in occupied:
                    slot=next(i for i in range(1000) if i not in occupied)
                occupied.add(slot)
                if key==str(ident_id):
                    break
            select_character(g,0)
        shop.open_upgrades()
        if sample:
            # Move through GU's cursor handler to refresh the highlighted
            # weapon. A coordinate write alone leaves the previous row's
            # upgrade state active when the equipped weapon is at max level.
            page, cell = divmod(slot, 100)
            row, col = divmod(cell, 10)
            pos = shop.owner + 8380
            g.cpu.mem_write(pos, bytes((col - 1 if col else 1, row)))
            g.cpu.mem_write(pos + 4, struct.pack('<H', page))
            shop.press(RIGHT if col else LEFT, repeat=True)
            assert bytes(g.cpu.mem_read(pos, 2)) == bytes((col, row)) and g.half(pos + 4) == page
        for i in range(2):
            old,stocks=g.get(wallet),inventory()
            # GU shows a separate kinsect/weapon choice on the first glaive upgrade.
            keys=(A,A,A,A,0) if kind==13 and not i else (A,A,A,0)
            for key in keys:
                shop.press(key)
            paid(ident,i+1,old,stocks,w['levels'][i]['upgrade_recipe'])
        assert not g.run(g.get(api+12),ident_id)
        save_character(g)
        after=json.loads(g.files[SAVE])
        items=after['data']['equipment_box']
        item=items['instances'][str(ident_id)]
        if sample:
            check_existing(baseline,after,ident_id)
        assert item['equipment']==ident and item['upgrade']==2,item
        select_character(g,0)
        assert g.run(instance,ident_id,out) and (g.half(out+4),g.half(out+6))==(ident,2)
        print(f'{ident} {w["name"]} forge, two upgrades, exact materials and fees, no Lv4, V{after["version"]} reload',flush=True)
    return len(roster)

if __name__=='__main__':main()
