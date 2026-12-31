"""Prepare one external No.55 Newtype recipe. Never change the input or overwrite an output."""
from argparse import ArgumentParser
from hashlib import sha256
import json
from pathlib import Path
import re


def convert(data, spec):
    if sha256(data).hexdigest() != spec['before']:
        raise ValueError("Wrong input recipe or edition")
    result, count = re.subn(
        rb'("bow:charge": \{"arc": 1, "levels": )3, "shots": \[[123], [234], [345], [45]\]',
        rb'\g<1>2, "shots": [7, 14, 4, 0]', data)
    if count != 6 or sha256(result).hexdigest() != spec['after']:
        raise ValueError("Unexpected charge count or result")
    return result


def main():
    parser = ArgumentParser(description=__doc__)
    parser.add_argument('edition', choices=['XR', 'Standard'])
    parser.add_argument('source', type=Path)
    parser.add_argument('output', type=Path)
    args = parser.parse_args()
    manifest = json.loads(Path(__file__).with_name('index.json').read_bytes())
    result = convert(args.source.read_bytes(), manifest[args.edition])
    with args.output.open('xb') as stream:
        stream.write(result)
    print(args.edition, sha256(result).hexdigest())


if __name__ == '__main__':
    main()
