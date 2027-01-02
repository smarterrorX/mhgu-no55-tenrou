"""Produce the self-contained offline companion from public manifest fields only."""
import argparse
import json
from pathlib import Path
import re

from gate import read, hash_ok, ED, ensure, INDEX, DOC, MOD


def valid_path(k):
    return (isinstance(k, str) and bool(k) and not k.startswith("/") and
            all(c not in k for c in "\\:") and
            all(p and p not in (".", "..") and p == p.strip() for p in k.split("/")))


def render_html(editions, known):
    ensure(set(editions) == set(ED), "expected two editions")
    payload = {}
    for key in ED:
        values = editions[key]
        filename, size = values["file"], values["bytes"]
        ensure(valid_path(filename) and "/" not in filename and filename.endswith(".zip"), "filename")
        ensure(type(size) is int and size > 0, "size")
        ensure(hash_ok(values["sha256"]) and hash_ok(values["priorGuide"]), "hash")
        targets = values["targets"]
        ensure(len(targets) == 169 and INDEX in targets and DOC in targets, "inventory")
        ensure(all(valid_path(k) and not k.startswith(MOD) and hash_ok(h) for k, h in targets.items()),
               "unexpected mod member")
        payload[key] = {k: values[k] for k in ("file", "bytes", "sha256", "targets", "priorGuide")}
    ensure(known and all(valid_path(path) and re.fullmatch(r"[^/]+/romfs/nativeNX/plugins/[^/]+\.nro", path)
                         and isinstance(d, list) and len(d) == 2 and all(hash_ok(s) for s in d)
                         for path, d in known.items()), "invalid dependency pair")
    def encode(obj):
        return json.dumps(obj, ensure_ascii=True, separators=(",", ":")).replace("<", r"\u003c")
    src = Path(__file__).with_name("validate.html").read_text("utf-8-sig")
    return src.replace("__PACK__", encode(payload)).replace("__PINS__", encode(known))


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("editions", type=Path)
    parser.add_argument("pins", type=Path)
    parser.add_argument("output", type=Path)
    a = parser.parse_args()
    html = render_html(read(a.editions), read(a.pins))
    with a.output.open("x", encoding="utf-8", newline="\n") as dest:
        dest.write(html)


if __name__ == "__main__":
    main()
