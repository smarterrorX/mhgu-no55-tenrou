"""Verify an R23-LTS Git tree against the local upstream object database. No checkout or network."""
from pathlib import Path
import argparse
import hashlib
import json
import os
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("upstream", type=Path)
    args = parser.parse_args()
    ref = json.loads((HERE / 'source.json').read_bytes())
    payload = (HERE / 'guardian.patch').read_bytes()
    if hashlib.sha256(payload).hexdigest() != ref['sha256']:
        raise ValueError('source patch digest mismatch')
    with tempfile.TemporaryDirectory() as temp:
        env = {k: v for k, v in os.environ.items() if not k.startswith('GIT_')}
        env.update(GIT_INDEX_FILE=str(Path(temp)/'index'), GIT_NO_LAZY_FETCH='1',
                   GIT_TERMINAL_PROMPT='0', GIT_CONFIG_NOSYSTEM='1', GIT_CONFIG_GLOBAL=os.devnull)
        def git(*cmd, data=None):
            return subprocess.run(['git', '-c', 'core.autocrlf=false', *cmd],
                                  cwd=args.upstream, env=env, input=data,
                                  stdout=subprocess.PIPE, check=True).stdout.decode().strip()
        # Keep both the real index and local working tree untouched.
        objects = git('rev-parse', '--path-format=absolute', '--git-path', 'objects')
        env['GIT_ALTERNATE_OBJECT_DIRECTORIES'] = objects
        stage = Path(temp)/'objects'
        stage.mkdir()
        env['GIT_OBJECT_DIRECTORY'] = str(stage)
        git('read-tree', ref['base'])
        git('apply', '--cached', '--whitespace=nowarn', '-', data=payload)
        actual = git('write-tree')
        if actual != ref['tree']:
            raise ValueError('reconstructed tree mismatch')
        print('Verified R23-LTS', actual)


if __name__ == '__main__':
    main()
