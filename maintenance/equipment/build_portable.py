"""Build the self-contained Windows x64 assistant from a clean CPython 3.12 venv."""
from importlib.metadata import distribution
import os
import hashlib
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory

SOURCE = Path(__file__).resolve().parent


def main(out):
    assert sys.version_info[:2] == (3, 12) and sys.platform == "win32" and sys.maxsize > 2**32
    bundler = distribution("pyinstaller")
    assert bundler.version == "6.22.3"
    base = Path(sys.base_prefix)
    licenses = [
        ("CPython and included libraries", base / "LICENSE.txt"),
        ("Tcl/Tk", base / "tcl/tk8.6/license.terms"),
        ("PyInstaller bootloader", next(p.locate() for p in bundler.files
                                        if str(p).lower().endswith("dist-info/licenses/copying.txt"))),
    ]
    out.mkdir(exist_ok=True, parents=True)
    notice = out / "NOTICE.txt"
    notice.write_text("\n\n".join(name + "\n\n" + p.read_text("utf8") for name, p in licenses),
                      encoding="utf8")
    with TemporaryDirectory() as tmp:
        payload = Path(tmp) / "payload"
        payload.mkdir()

        def freeze(name, script, dest, extra=()):
            subprocess.run([
                sys.executable, "-m", "PyInstaller", "--clean", "--noconfirm", "--noupx",
                "--onefile", "--windowed", "--name", name, "--distpath", str(dest),
                "--workpath", tmp, "--specpath", tmp, "--add-data", str(notice) + ":.",
                *extra, "--paths", str(SOURCE), str(SOURCE / script),
            ], cwd=SOURCE, env=dict(os.environ, PYINSTALLER_CONFIG_DIR=tmp), check=True)

        freeze("EquipmentCheck", "startup_worker.py", payload)
        key = hashlib.sha256((payload / "EquipmentCheck.exe").read_bytes()).hexdigest()
        subprocess.run([
            os.environ.get("CC", "gcc"), "-std=gnu11", "-shared", "-O2", "-s", "-static-libgcc",
            "-finput-charset=UTF-8", "-Wall", "-Wextra", "-I", os.environ["MHGU_ENGINE_HEADERS"],
            f'-DWORKER_SHA256="{key}"', str(SOURCE / "startup_gate.c"),
            "-o", str(payload / "No55Equipment.dll"), "-luser32", "-ladvapi32",
        ], check=True)
        freeze("No55-Setup", "equipment_app.py", out, ["--add-data", str(payload) + ":payload"])


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve())
