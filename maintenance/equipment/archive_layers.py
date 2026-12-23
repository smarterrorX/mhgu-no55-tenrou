"""Inspect same-path mod-only archives. Do not read or write game cache."""
import argparse
from collections import Counter
import hashlib
import json
import mmap
from pathlib import Path
import struct


def catalogue(file):
    with file.open('rb') as source, mmap.mmap(source.fileno(), 0, access=mmap.ACCESS_READ) as data:
        magic,version,count = struct.unpack_from('<4sHH',data)
        if magic!=b'ARC\0' or len(data)<12+count*80:
            raise ValueError('unsupported ARC directory')
        result={}
        for ix in range(count):
            raw,typ,size,flags,pos=struct.unpack_from('<64sIIII',data,12+80*ix)
            key=(raw.split(b'\0')[0],typ)
            if key in result or pos+size>len(data):
                raise ValueError('duplicate key or out-of-range ARC entry')
            result[key]=(flags,hashlib.sha256(data[pos:pos+size]).digest())
    return version,result


def compare(layers):
    # Mirrors runtime/romfs.c:288-328 and arcmerge.c:419-451 for a mod-only path.
    version,base=layers[0][1]
    active={key:(item,layers[0][0]) for key,item in base.items()}
    steps=[]
    for ix,(owner,(v,items)) in enumerate(layers[1:],1):
        if v!=version:
            raise ValueError('Versions differ, verify actual loader fallback')
        shared=len(base.keys() & items.keys())
        merge=ix>1 or (0<shared<len(base))
        changes={key:item for key,item in items.items() if item!=base.get(key)}
        previous = sum(1 for key,item in changes.items() if key in active and active[key][0]!=item
                       and active[key][0]!=base.get(key))
        if not merge:
            active={}
        for key,item in (changes if merge else items).items():
            active[key]=(item,owner)
        steps.append(dict(owner=owner, entries=len(items), shared=shared, changes=len(changes),
                          different_from_previous_and_base=previous, mode='merge' if merge else 'replace'))
    return dict(base_count=len(base),entries=len(active),active_sources=Counter(val[1] for val in active.values()),
                steps=steps), active


def inspect(mods,report):
    result={}
    for name in ['magnet_spike','tonfa']:
        key='nativenx/arc/frontier/'+name+'.arc'
        if key not in report['layers']:
            continue
        stack=[]
        for r in report['layers'][key]['layers']:
            path=(mods/r['path']).resolve(strict=True)
            if not path.is_relative_to(mods.resolve()):
                raise ValueError('unexpected ARC path')
            with path.open('rb') as f:
                if hashlib.file_digest(f,'sha256').hexdigest()!=r['sha256']:
                    raise ValueError('inventory changed after preflight')
            stack.append((r['mod'],catalogue(path)))
        stats,active=compare(stack)
        rows=dict(configured=stats)
        if len(stack)==3:
            counter=stack[:1]+stack[:0:-1]
            hypothetical,alternate=compare(counter)
            rows['swap_last_two_only']=hypothetical
            rows['member_order_equal']=list(active)==list(alternate)
            rows['different_final_members']=sum(key not in active or key not in alternate or active[key][0]!=alternate[key][0]
                                                for key in active.keys()|alternate.keys())
        result[key]=rows
    return result


if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('mods',type=Path)
    p.add_argument('report',type=Path)
    args=p.parse_args()
    print(json.dumps(inspect(args.mods,json.loads(args.report.read_bytes())),ensure_ascii=False,indent=2))
