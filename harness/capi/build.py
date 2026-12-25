"""Build what the C API tests need: the REAL libxml2, libxslt, libexslt and xsltproc, and the test programs.

The sources are the official releases in third_party/release-src (scripts/fetch-testsuites.ps1 gets them): the versions
the main oracle (lxml 6.2.1) is built from, so both oracles must agree.

Everything goes to third_party/capi (not committed). Safe to re-run: the libraries are built once, the test programs
again when a file in harness/capi/tests changed. Windows needs the Visual Studio 2022 Build Tools (cl, CMake, Ninja).
On Linux and macOS the real libraries are already in /opt/judge (harness/linux/build-judge.sh, harness/macos/capi.sh), so
only the test programs are built, with the C compiler.

  uv run --project harness python harness/capi/build.py
"""

from __future__ import annotations

import hashlib
import os
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = Path(os.environ.get("SAFEXSLT_ROOT", HERE.parent.parent))
TP = ROOT / "third_party"
SRC = TP / "release-src"
VERSIONS = {"libxml2": "libxml2-2.11.9", "libxslt": "libxslt-1.1.45"}
OUT = TP / "capi"            # include/, lib/, bin/ of the real libraries
TESTS = OUT / "tests"        # the compiled test programs
VS = Path(r"C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools")
JOBS = "2"
JUDGE = Path(os.environ.get("JUDGE_PREFIX", "/opt/judge"))  # Linux and macOS

XML2 = ["-DLIBXML2_WITH_ICONV=OFF", "-DLIBXML2_WITH_ZLIB=OFF", "-DLIBXML2_WITH_LZMA=OFF", "-DLIBXML2_WITH_PYTHON=OFF",
        "-DLIBXML2_WITH_TESTS=OFF", "-DLIBXML2_WITH_PROGRAMS=OFF"]
XSLT = ["-DLIBXSLT_WITH_PYTHON=OFF", "-DLIBXSLT_WITH_TESTS=OFF", "-DLIBXSLT_WITH_PROGRAMS=ON", "-DLIBXSLT_WITH_CRYPTO=ON"]


def vs_env() -> dict[str, str]:
    r = subprocess.run(f'"{VS / "VC/Auxiliary/Build/vcvars64.bat"}" >nul && set', shell=True, capture_output=True, text=True)
    env = dict(line.split("=", 1) for line in r.stdout.splitlines() if "=" in line and not line.startswith("="))
    if not any(k.upper() == "VCTOOLSINSTALLDIR" for k in env):
        sys.exit("Visual Studio 2022 Build Tools not found")
    cm = VS / "Common7/IDE/CommonExtensions/Microsoft/CMake"
    path = next(k for k in env if k.upper() == "PATH")
    env[path] = f"{cm / 'CMake/bin'};{cm / 'Ninja'};{env[path]}"
    return env


def run(cmd: list[str], env: dict[str, str], cwd: Path) -> None:
    path = next(v for k, v in env.items() if k.upper() == "PATH")
    exe = next((Path(d) / f"{cmd[0]}.exe" for d in path.split(";") if d and (Path(d) / f"{cmd[0]}.exe").exists()), cmd[0])
    r = subprocess.run([str(exe), *cmd[1:]], env=env, cwd=cwd, capture_output=True, text=True, errors="replace",
                       creationflags=subprocess.BELOW_NORMAL_PRIORITY_CLASS)
    if r.returncode:
        sys.exit(f"FAILED: {' '.join(cmd)}\n{r.stdout[-5000:]}{r.stderr[-3000:]}")


def unix(sources: list[Path], stamp: str) -> int:
    TESTS.mkdir(parents=True, exist_ok=True)
    for old in TESTS.iterdir():
        old.unlink()
    for c in (p for p in sources if p.suffix == ".c"):
        # No run path on purpose: which libraries a program loads is decided by run.py alone.
        r = subprocess.run(["cc", "-O0", "-g", "-w", "-pthread", f"-I{JUDGE / 'include'}", f"-I{JUDGE / 'include/libxml2'}", str(c), "-o", str(TESTS / c.stem),
                            f"-L{JUDGE / 'lib'}", "-lexslt", "-lxslt", "-lxml2", "-lm"], capture_output=True, text=True, errors="replace")
        if r.returncode:
            sys.exit(f"FAILED: cc {c.name}\n{r.stderr[-5000:]}")
    (TESTS / "stamp.txt").write_text(stamp)
    print(f"built {sum(p.suffix == '.c' for p in sources)} test programs")
    return 0


def main() -> int:
    sources = sorted((HERE / "tests").glob("*.[ch]"))
    stamp = hashlib.sha256(b"".join(p.name.encode() + p.read_bytes() for p in sources) + Path(__file__).read_bytes()).hexdigest()
    stamp_file = TESTS / "stamp.txt"
    if stamp_file.exists() and stamp_file.read_text() == stamp:
        return 0
    if os.name != "nt":
        return unix(sources, stamp)
    env = vs_env()
    for name, opts, product in (("libxml2", XML2, "libxml2.dll"), ("libxslt", XSLT, "xsltproc.exe")):
        mark = OUT / f"{name}.version"
        if (OUT / "bin" / product).exists() and mark.exists() and mark.read_text() == VERSIONS[name]:
            continue
        print(f"building the real {name} ...", flush=True)
        b = OUT / f"build-{name}"
        run(["cmake", "-G", "Ninja", "-S", str(SRC / VERSIONS[name]), "-B", str(b), "-DCMAKE_BUILD_TYPE=RelWithDebInfo", "-DBUILD_SHARED_LIBS=ON",
             f"-DCMAKE_INSTALL_PREFIX={OUT.as_posix()}", f"-DCMAKE_PREFIX_PATH={OUT.as_posix()}", *opts], env, TP)
        run(["cmake", "--build", str(b), "-j", JOBS, "--target", "install"], env, TP)
        mark.write_text(VERSIONS[name])
    TESTS.mkdir(parents=True, exist_ok=True)
    for old in TESTS.glob("*.exe"):
        old.unlink()
    for c in (p for p in sources if p.suffix == ".c"):
        run(["cl", "/nologo", "/MD", "/Od", "/Zi", "/W3", "/D_CRT_SECURE_NO_WARNINGS", "/D_CRT_NONSTDC_NO_WARNINGS", f"/I{OUT / 'include'}",
             f"/I{OUT / 'include/libxml2'}", str(c), f"/Fe:{TESTS / c.stem}.exe", f"/Fo:{TESTS / c.stem}.obj", f"/Fd:{TESTS / c.stem}.pdb",
             "/link", f"/LIBPATH:{OUT / 'lib'}", "libxml2.lib", "libxslt.lib", "libexslt.lib"], env, TESTS)
    stamp_file.write_text(stamp)
    print(f"built {len(list(TESTS.glob('*.exe')))} test programs")
    return 0


if __name__ == "__main__":
    sys.exit(main())
