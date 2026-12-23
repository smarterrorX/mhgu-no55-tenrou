"""Crash-recoverable file replacement, restricted to the equipment layer."""
from contextlib import contextmanager
from datetime import datetime
from hashlib import sha256
import json
import msvcrt
import os
from pathlib import Path
import re
import shutil
import tempfile
import uuid
import zipfile

from legacy_levels import ADAM, ADDON, TABLES
from weapon_archives import COMMON, EXPECTED, sha

VAULT = Path("No55-backups/Equipment-v1")
LAYER = Path("mods") / ADDON
RAW = Path("mods") / ADAM / "romfs/nativeNX" / COMMON
ORDER = Path("mods/load_order.txt")
STATE = VAULT / "active.json"
MEMBERS = [Path("romfs/nativeNX") / key for key in EXPECTED] + [
    Path("romfs/nativeNX/table/equipment/weapon") / row[0] for row in TABLES]
TARGETS = [RAW, *(LAYER / part for part in MEMBERS), ORDER, STATE]


def require(ok, message):
    if not ok:
        raise ValueError(message)


def safe(path):
    # Never follow a redirected parent, even for a file that does not exist yet.
    require(path.resolve() == path and not path.is_junction() and not path.is_symlink(),
            f"目录或文件使用了链接，请先检查 {path.name}")
    return path


def digest(path):
    safe(path)
    if not path.exists():
        return None
    require(path.is_file() and path.stat().st_nlink == 1, f"不是可独立备份的文件 {path.name}")
    return sha(path)


def data(value):
    return (json.dumps(value, ensure_ascii=False, sort_keys=True, indent=2) + "\n").encode("utf8")


def write(path, source):
    """Atomic copy or creation on the same volume. Never truncates a live file."""
    safe(path).parent.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as stream:
        temp = Path(stream.name)
        try:
            if isinstance(source, bytes):
                stream.write(source)
            else:
                with safe(source).open("rb") as src:
                    shutil.copyfileobj(src, stream, 1024*1024)
            stream.flush()
            os.fsync(stream.fileno())
        except BaseException:
            stream.close()
            temp.unlink(missing_ok=True)
            raise
    try:
        os.replace(temp, path)
    finally:
        temp.unlink(missing_ok=True)


def tree(base):
    result = {}
    if safe(base).exists():
        require(base.is_dir(), "预期的目录被文件占用")
        for path in base.rglob("*"):
            safe(path)
            if path.is_file():
                result[path.relative_to(base).as_posix()] = sha(path)
    return result


def save_tree(save):
    result = {}
    if safe(save).exists():
        for item in save.iterdir():
            if re.fullmatch(r"save_\d+", item.name):
                result.update({item.name + "/" + k: v for k, v in tree(item).items()})
            elif re.fullmatch(r"system(?:_backup)?|mhgu-sdk-\d+\.json", item.name):
                result[item.name] = digest(item)
    return result


def snapshot_save(save, job):
    index = save_tree(save)
    # No restore to save/ is implemented. Newer progress must survive a rollback.
    if index:
        path = job / "存档备份.zip"
        with zipfile.ZipFile(path, "x", zipfile.ZIP_DEFLATED, compresslevel=2) as archive:
            for name in index:
                archive.write(save / name, "save/" + name)
        with zipfile.ZipFile(path) as archive:
            for name, expected in index.items():
                with archive.open("save/" + name) as stream:
                    hasher = sha256()
                    for block in iter(lambda: stream.read(1024*1024), b""):
                        hasher.update(block)
                    require(hasher.hexdigest() == expected, "存档正在变化，未切换模组")
    return index


@contextmanager
def exclusive(root):
    folder = safe(root / VAULT)
    folder.mkdir(parents=True, exist_ok=True)
    file = safe(folder / ".lock")
    with file.open("a+b") as lock:
        lock.seek(0)
        try:
            msvcrt.locking(lock.fileno(), msvcrt.LK_NBLCK, 1)
        except OSError as error:
            raise ValueError("另一个装备助手正在处理这个游戏目录") from error
        yield


class Store:
    """Immutable file objects are shared between snapshots to avoid repeated ARC copies."""
    def __init__(self, root):
        self.root = root
        self.vault = safe(root / VAULT)
        self.pending = safe(self.vault / "pending.json")

    def object(self, key):
        require(re.fullmatch("[a-f0-9]{64}", str(key)), "不认识的备份摘要")
        return safe(self.vault / "objects" / key)

    def keep(self, source):
        key = sha256(source).hexdigest() if isinstance(source, bytes) else digest(source)
        obj = self.object(key)
        if not obj.exists():
            write(obj, source)
        require(digest(obj) == key, "备份校验失败，拒绝继续")
        return key

    def folder(self, token):
        require(re.fullmatch("[0-9]{8}-[0-9]{6}-[0-9a-f]{12}", str(token)), "快照编号异常")
        return safe(self.vault / "runs" / token)

    def new(self):
        token = datetime.now().strftime("%Y%m%d-%H%M%S-") + uuid.uuid4().hex[:12]
        self.folder(token).mkdir(parents=True)
        return token

    def record(self, token):
        source = safe(self.folder(token) / "record.json")
        record = json.loads(source.read_bytes())
        require(record["id"] == token and set(record["before"]) == set(record["after"]) ==
                {p.as_posix() for p in TARGETS}, "快照目标不完整")
        self._validate(record)
        return record

    @staticmethod
    def _validate(record):
        # None is the only valid instruction to remove a managed file.
        for side in ("before", "after"):
            require(all(key is None or isinstance(key, str) and re.fullmatch("[0-9a-f]{64}", key)
                        for key in record[side].values()), "快照文件摘要已损坏，请保留备份")

    def current(self):
        return {p.as_posix(): digest(self.root / p) for p in TARGETS}

    def _switch(self, record, backward=False, progress=None):
        a, b = ("after", "before") if backward else ("before", "after")
        current = self.current()
        steps = []
        for rel in (reversed(TARGETS) if backward else TARGETS):
            key = rel.as_posix()
            old, new = record[a][key], record[b][key]
            if current[key] == new:
                continue
            require(current[key] == old, f"文件已被其他程序更改，未覆盖 {key}")
            if new:
                require(digest(self.object(new)) == new, "回退文件不完整，请保留备份")
            steps.append((self.root / rel, old, new))
        for path, old, new in steps:
            require(digest(path) == old, f"操作期间文件发生变化 {path.name}")
            if new:
                write(path, self.object(new))
            else:
                path.unlink()
            if progress:
                progress(path)
        if not record[b].get((LAYER / MEMBERS[0]).as_posix()):
            # Only remove empty directories created under our own namespace.
            for part in MEMBERS:
                parent = (self.root / LAYER / part).parent
                while parent.is_relative_to(self.root / LAYER):
                    try:
                        safe(parent).rmdir()
                    except OSError:
                        break
                    parent = parent.parent
        require(self.current() == record[b], "安装后文件未通过校验")

    def recover(self):
        if self.pending.exists():
            token = json.loads(self.pending.read_bytes())["id"]
            self._switch(self.record(token), backward=True)
            self.pending.unlink()
            return token

    def commit(self, token, before, after, verify, progress=None):
        job = self.folder(token)
        require(not (job / "record.json").exists(), "不能覆盖已有安装记录")
        require(set(before) == set(after) == {p.as_posix() for p in TARGETS}, "文件清单不完整")
        require(not self.pending.exists() and self.current() == before, "配置正在变化，请稍后重试")
        for name, key in before.items():
            if key and key != after[name]:
                require(self.keep(self.root / name) == key, "备份期间文件变化")
        record = dict(id=token, before=before, after=after)
        self._validate(record)
        write(job / "record.json", data(record))
        write(self.pending, data({"id": token}))
        try:
            self._switch(record, progress=progress)
            verify()
            require(self.current() == after, "校验期间文件再次变化，请保留备份")
            self.pending.unlink()
        except BaseException:
            self.recover()
            raise

    def undo(self, token, verify):
        previous = self.record(token)
        require(self.current() == previous["after"], "当前文件已经变化，无法安全撤销。请保留现有备份")
        job = self.new()
        self.commit(job, previous["after"], previous["before"], verify)
        return job
