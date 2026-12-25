"""Drop-in test for the C library (milestone M4): the SAME compiled programs run with the real libxslt and with ours.

The programs were compiled and linked against the real libxslt (see build.py). For "ours", only libxslt.dll is swapped for
target/release/xslt.dll; libxml2, libexslt and the program itself stay the real ones. Four suites, all part of difftest.py:

  capi            the programs in harness/capi/tests: stdout and exit code must be identical
  capi-exports    one case per public header: every function and variable the real DLL exports from it must exist in ours
  capi-xsltproc   the REAL xsltproc.exe running libxslt's own test files: same success/failure, same stdout, same files written

  capi-libexslt   libexslt.dll swapped too (target/release/exslt.dll): its exports, capi/exslt, and libxslt's exslt test files.
                  These compare output only: our libxslt.dll knows EXSLT by itself, so they pass even when exslt.dll does nothing.
                  What exslt.dll itself does is tested by reg-<module> (one register function called, which modules work then?)
                  and xpctxt-<module> (exslt*XpathCtxtRegister in a plain libxml2 XPath context)

  capi-fixed      our libraries under the real xsltproc with SAFEXSLT_MODE=fixed: the own cases with a folder in tests/fixed

On Linux it is the same with .so files: the real side is the judge, ours comes from harness/linux/build-capi.sh, and
LD_LIBRARY_PATH picks the folder; on macOS DYLD_LIBRARY_PATH does (harness/macos/capi.sh). run_all stops when a program would not load our library. One more case there,
capi-exports/versions (Linux only): every exported name must also carry the real library's symbol version.

The programs find DLLs only in their own folder or in Windows itself, never on PATH: without our exslt.dll all of
capi-libexslt fails.

A crash, a timeout or a DLL that does not load never passes, not even when the real one fails too. "live blocks" (memory
the library did not give back) may be lower than the real library's, never higher and never below zero.

  uv run --project harness python harness/capi/run.py                     # all suites
  uv run --project harness python harness/capi/run.py --case capi/basic   # one case, with both outputs
  ... run.py --real-libxslt --case capi-libexslt/reg-math                 # only exslt.dll is ours: does its port of the module work?
  ... run.py --out <folder>                                               # also write each failing case there; exit 1 if there is one
  CAPI_DLL=<path> ... run.py                                              # test another DLL
"""

from __future__ import annotations

import concurrent.futures as cf
import ctypes
import json
import os
import re
import shutil
import struct
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = Path(os.environ.get("SAFEXSLT_ROOT", HERE.parent.parent))
WINDOWS, MAC = os.name == "nt", sys.platform == "darwin"
CAPI = ROOT / "third_party" / "capi"
PROGRAMS = CAPI / "tests"
if WINDOWS:
    REAL, LIBS, EXE = CAPI, CAPI / "bin", ".exe"
    XSLT, EXSLT, XML2 = "libxslt.dll", "libexslt.dll", "libxml2.dll"
    BUILT = (ROOT / "target" / "release" / "xslt.dll", ROOT / "target" / "release" / "exslt.dll")
else:
    REAL = Path(os.environ.get("JUDGE_PREFIX", "/opt/judge"))
    LIBS, EXE = REAL / "lib", ""
    XSLT, EXSLT, XML2 = ("libxslt.1.dylib", "libexslt.0.dylib", "libxml2.2.dylib") if MAC else ("libxslt.so.1", "libexslt.so.0", "libxml2.so.2")
    LIBRARY_PATH = "DYLD_LIBRARY_PATH" if MAC else "LD_LIBRARY_PATH"
    BUILT = (CAPI / "ours" / XSLT, CAPI / "ours" / EXSLT)
OURS = LIBS / XSLT if "--real-libxslt" in sys.argv else Path(os.environ.get("CAPI_DLL", BUILT[0]))
OURS_EXSLT = Path(os.environ.get("CAPI_EXSLT_DLL", BUILT[1]))
CORPUS = ROOT / "third_party" / "libxslt" / "tests"
OWN_CASES = ROOT / "tests" / "cases"
FIXED_CASES = ROOT / "tests" / "fixed"
# Corrections in our parser (the numbers in docs/guide/exact-and-fixed.md). With the C library, the libxml2 of the calling program
# reads the document, so they can't change anything there.
PARSER_FIXES = {"16", "18"}
CORPUS_SUITES = ["REC", "REC2", "general", "keys", "namespaces", "numbers", "documents", "exslt/common", "exslt/functions",
                 "exslt/math", "exslt/sets", "exslt/strings", "exslt/dynamic"]
EXSLT_SUITES = [f"exslt/{s}" for s in ("common", "crypto", "date", "dynamic", "functions", "math", "saxon", "sets", "strings")]
# Programs that take a module name; they belong to capi-libexslt only: (case prefix, program, modules).
EXSLT_PROGRAMS = [("reg", "exslt_reg", ["none", "common", "crypto", "math", "sets", "func", "str", "date", "saxon", "dyn"]),
                  ("xpctxt", "exslt_xpctxt", ["math", "sets", "str", "date"])]
TIMEOUT_S = 20
LIVE = re.compile(rb"^live blocks: (-?\d+)\r?\n?$", re.M)


def available() -> bool:
    return (PROGRAMS / "stamp.txt").exists() and (WINDOWS or OURS.exists())


def so_symbols(so: Path) -> set[str]:
    """`name@@VERSION` (or just the name) of everything a .so exports, without the version nodes themselves."""
    r = subprocess.run(["nm", "-D", "--defined-only", "--with-symbol-versions", str(so)], capture_output=True, text=True, check=True)
    return {f[-1] for line in r.stdout.splitlines() if (f := line.split())[-2] != "A"}


def exports(dll: Path) -> set[str]:
    """Names in the export table of a .so, a .dylib or a 64-bit Windows DLL."""
    if MAC:
        r = subprocess.run(["nm", "-gUj", str(dll)], capture_output=True, text=True, check=True)
        return {n.removeprefix("_") for n in r.stdout.split()}
    if not WINDOWS:
        return {n.split("@")[0] for n in so_symbols(dll)}
    b = dll.read_bytes()
    pe = struct.unpack_from("<I", b, 0x3C)[0]
    nsec, optsize = struct.unpack_from("<H", b, pe + 6)[0], struct.unpack_from("<H", b, pe + 20)[0]
    rva = struct.unpack_from("<I", b, pe + 24 + 112)[0]
    secs = [struct.unpack_from("<IIII", b, pe + 24 + optsize + 40 * i + 8) for i in range(nsec)]

    def at(r: int) -> int:
        return next(r - va + raw for vs, va, rs, raw in secs if va <= r < va + max(vs, rs))

    if not rva:
        return set()
    n, names = struct.unpack_from("<I", b, at(rva) + 24)[0], struct.unpack_from("<I", b, at(rva) + 32)[0]
    out = set()
    for i in range(n):
        s = at(struct.unpack_from("<I", b, at(names) + 4 * i)[0])
        out.add(b[s : b.index(b"\0", s)].decode())
    return out


def clean_env() -> dict[str, str]:
    """The environment without PATH folders that hold a libxml2, libxslt or libexslt.

    Windows looks for a DLL on PATH when it is not next to the program. The gate has the real libraries
    there, so a missing DLL of ours was quietly replaced by the real one and its cases passed.
    """
    names = ("libxml2.dll", "libxslt.dll", "libexslt.dll")
    env = {k.upper(): v for k, v in os.environ.items()}
    dirs = [d for d in env.get("PATH", "").split(os.pathsep) if d.strip()]
    env["PATH"] = os.pathsep.join(d for d in dirs if not any((Path(d.strip('"')) / n).exists() for n in names))
    return env


ENV = clean_env()


def launch(args: list[str], cwd: Path, **more: str) -> tuple[int | str, bytes, bytes]:
    env = {**ENV, **more} if WINDOWS else {**ENV, **more, LIBRARY_PATH: str(Path(args[0]).parent)}
    try:
        r = subprocess.run(args, cwd=cwd, capture_output=True, timeout=TIMEOUT_S, stdin=subprocess.DEVNULL, env=env)
        return r.returncode & 0xFFFFFFFF if WINDOWS else r.returncode, r.stdout, r.stderr
    except subprocess.TimeoutExpired as e:
        return "timeout", e.stdout or b"", b""


def broken(code: int | str) -> str | None:
    if code == "timeout":
        return "TIMEOUT"
    if not WINDOWS and isinstance(code, int):
        # 127: the loader found no library or no symbol. No test program ends with it.
        return f"CRASH: signal {-code}" if code < 0 else "LIBRARY NOT LOADED" if code == 127 else None
    if isinstance(code, int) and code >= 0xC0000000:
        return {0xC0000139: "DLL NOT LOADED: an exported function or variable is missing", 0xC0000135: "DLL NOT FOUND",
                0xC0000005: "CRASH: access violation", 0xC0000374: "CRASH: heap corruption", 0xC00000FD: "CRASH: stack overflow",
                }.get(code, f"CRASH 0x{code:08X}")
    return None


def result(cid: str, ok: bool, oracle: bytes, ours: bytes) -> dict:
    return {"id": cid, "suite": cid.rsplit("/", 1)[0], "pass": ok, "oracle": oracle, "ours": ours}


def files_in(d: Path) -> dict[str, bytes]:
    return {p.relative_to(d).as_posix(): p.read_bytes() for p in d.rglob("*") if p.is_file()}


def program_case(name: str, box: Path, side2: str = "ours", suite: str = "capi", program: str | None = None, args: tuple[str, ...] = ()) -> dict:
    got = {}
    for side, key in (("real", "real"), (side2, "ours")):
        cwd = box / "work" / suite / side / name
        cwd.mkdir(parents=True)
        code, out, err = launch([str(box / side / f"{program or name}{EXE}"), *args], cwd)
        got[key] = (code, out, err, files_in(cwd))
    (rc, ro, _, rf), (oc, oo, oe, of) = got["real"], got["ours"]
    rl, ol = LIVE.search(ro), LIVE.search(oo)
    leak_ok = not rl or bool(ol and 0 <= int(ol[1]) <= max(0, int(rl[1])))
    ok = not broken(oc) and rc == oc and LIVE.sub(b"", ro) == LIVE.sub(b"", oo) and leak_ok and rf == of
    extra = b"".join(f"\nfile differs: {f}".encode() for f in sorted(rf.keys() | of.keys()) if rf.get(f) != of.get(f))
    return result(f"{suite}/{name}", ok, ro + f"\nexit {rc}".encode(), oo + f"\nexit {broken(oc) or oc}\n".encode() + oe[-1500:] + extra)


def corpus_case(suite: str, xsl: Path, box: Path, side2: str = "ours", group: str = "capi-xsltproc") -> dict:
    got = {}
    cid = f"{group}/{suite.replace('/', '-')}-{xsl.stem}"
    for side, key in (("real", "real"), (side2, "ours")):
        # In place: the stylesheets load their neighbours. None of these files writes anything.
        got[key] = launch([str(box / side / f"xsltproc{EXE}"), xsl.name, xsl.with_suffix(".xml").name], xsl.parent)
    (rc, ro, re_), (oc, oo, oe) = got["real"], got["ours"]
    ok = not broken(oc) and (rc == 0) == (oc == 0) and (rc != 0 or ro == oo)
    return result(cid, ok, ro + f"\nexit {rc}\n".encode() + re_[-1500:], oo + f"\nexit {broken(oc) or oc}\n".encode() + oe[-1500:])


def fixed_case(folder: Path, box: Path) -> dict:
    """An own case with a corrected answer (tests/fixed, see harness/difftest.py), on our libraries with SAFEXSLT_MODE=fixed."""
    name = folder.name.removeprefix("own__")
    cwd = box / "work" / "capi-fixed" / name
    shutil.copytree(OWN_CASES / name, cwd)
    read = lambda f: json.loads((cwd / f).read_text(encoding="utf-8")) if (cwd / f).exists() else []
    args = [x for kind, *rest in read("params.json") for x in (f"--{kind}", *rest)] + read("options.json")
    code, out, err = launch([str(box / "ours-both" / f"xsltproc{EXE}"), *args, "style.xsl", "input.xml"], cwd, SAFEXSLT_MODE="fixed")
    out = out.replace(b"\r\n", b"\n") if WINDOWS else out
    want = None if (folder / "fails").exists() else (folder / "output").read_bytes()
    ok = not broken(code) and (code != 0 if want is None else code == 0 and out == want)
    return result(f"capi-fixed/{name}", ok, b"(an error)" if want is None else want, out + f"\nexit {broken(code) or code}\n".encode() + err[-1500:])


def export_cases() -> list[dict]:
    real, ours = exports(LIBS / XSLT), exports(OURS)
    res, seen = [], set()
    for h in sorted((REAL / "include" / "libxslt").glob("*.h")):
        want = {w for w in re.findall(r"\bxslt\w+|\bxslt[A-Z]\w*", h.read_text(encoding="utf-8", errors="replace")) if w in real} - seen
        seen |= want
        if want:
            missing = sorted(want - ours)
            res.append(result(f"capi-exports/{h.stem}", not missing, "\n".join(sorted(want)).encode(), ("missing:\n" + "\n".join(missing)).encode()))
    rest = sorted(real - seen)
    if rest:  # exported but in no public header
        missing = sorted(set(rest) - ours)
        res.append(result("capi-exports/no-header", not missing, "\n".join(rest).encode(), ("missing:\n" + "\n".join(missing)).encode()))
    if not WINDOWS and not MAC:
        want = so_symbols(LIBS / XSLT)
        missing = sorted(want - so_symbols(OURS))
        res.append(result("capi-exports/versions", not missing, "\n".join(sorted(want)).encode(), ("missing:\n" + "\n".join(missing)).encode()))
    return res


def exslt_export_case() -> dict:
    real = exports(LIBS / EXSLT)
    missing = sorted(real - exports(OURS_EXSLT)) if OURS_EXSLT.exists() else [f"everything: {OURS_EXSLT} does not exist"]
    return result("capi-libexslt/exports", not missing, "\n".join(sorted(real)).encode(), ("missing:\n" + "\n".join(missing)).encode())


def check_loaded(side: Path, names: tuple[str, ...]) -> None:
    """Linux and macOS: stop unless the programs in this folder really load these libraries from it (xsltproc has a run path to the judge)."""
    for program in ("exslt", "xsltproc"):
        if MAC:
            r = subprocess.run([str(side / program), "--version"], capture_output=True, text=True, errors="replace", cwd=side,
                               env={**ENV, LIBRARY_PATH: str(side), "DYLD_PRINT_LIBRARIES": "1"})
        else:
            r = subprocess.run(["ldd", str(side / program)], capture_output=True, text=True, env={**ENV, LIBRARY_PATH: str(side)})
        for n in names:
            if (str(side / n) not in r.stderr) if MAC else (f"{n} => {side / n} " not in r.stdout):
                raise SystemExit(f"{program} does not load {side / n}:\n{r.stdout}{r.stderr}")


def run_all(only: str | None = None, jobs: int = 8) -> list[dict]:
    """Results as difftest.py wants them. `only` is a case id or a suite name."""
    if not OURS.exists():
        raise SystemExit(f"missing {OURS}; run: " + ("cargo build --release -p safexslt-capi" if WINDOWS else "harness/linux/run.sh capi"))
    if WINDOWS:
        ctypes.windll.kernel32.SetErrorMode(0x8003)  # no error windows; the programs started here inherit this
    want = lambda cid: not only or cid == only or cid.rsplit("/", 1)[0] == only
    with tempfile.TemporaryDirectory(prefix="safexslt-capi-", ignore_cleanup_errors=True) as tmp:
        box = Path(tmp).resolve()
        programs = [p for p in PROGRAMS.iterdir() if p.is_file() and p.suffix == EXE]
        progs = sorted({p.stem for p in programs} - {program for _, program, _ in EXSLT_PROGRAMS})
        for side, dll in (("real", LIBS / XSLT), ("ours", OURS)):
            (box / side).mkdir()
            for f in [LIBS / XML2, LIBS / EXSLT, REAL / "bin" / f"xsltproc{EXE}", *programs]:
                shutil.copy2(f, box / side)
            shutil.copy2(dll, box / side / XSLT)
        both = box / "ours-both"
        shutil.copytree(box / "ours", both)
        (both / EXSLT).unlink()
        if OURS_EXSLT.exists():
            shutil.copy2(OURS_EXSLT, both / EXSLT)
        if not WINDOWS:
            for side in (box / "real", box / "ours", both):
                check_loaded(side, (XSLT, EXSLT, XML2))
        todo = [(program_case, (n, box)) for n in progs if want(f"capi/{n}")]
        for s in CORPUS_SUITES:
            for x in sorted((CORPUS / s).glob("*.xsl")):
                if x.with_suffix(".xml").exists() and want(f"capi-xsltproc/{s.replace('/', '-')}-{x.stem}"):
                    todo.append((corpus_case, (s, x, box)))
        if want("capi-libexslt/exslt"):
            todo.append((program_case, ("exslt", box, "ours-both", "capi-libexslt")))
        for prefix, program, modules in EXSLT_PROGRAMS:
            for m in modules:
                if want(f"capi-libexslt/{prefix}-{m}"):
                    todo.append((program_case, (f"{prefix}-{m}", box, "ours-both", "capi-libexslt", program, (m,))))
        for s in EXSLT_SUITES:
            for x in sorted((CORPUS / s).glob("*.xsl")):
                if x.with_suffix(".xml").exists() and want(f"capi-libexslt/{s.replace('/', '-')}-{x.stem}"):
                    todo.append((corpus_case, (s, x, box, "ours-both", "capi-libexslt")))
        for folder in sorted(FIXED_CASES.glob("own__*")):
            if (folder / "why.txt").read_text(encoding="utf-8").split("\n", 1)[0].strip() in PARSER_FIXES:
                continue
            if want(f"capi-fixed/{folder.name.removeprefix('own__')}"):
                todo.append((fixed_case, (folder, box)))
        with cf.ThreadPoolExecutor(jobs) as ex:
            res = [f.result() for f in [ex.submit(fn, *a) for fn, a in todo]]
    return res + [r for r in [*export_cases(), exslt_export_case()] if want(r["id"])]


def main() -> int:
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    only = sys.argv[sys.argv.index("--case") + 1] if "--case" in sys.argv else None
    if not available():
        sys.exit("run harness/capi/build.py first")
    res = run_all(only, int(os.environ.get("CAPI_JOBS", "8")))
    for s in sorted({r["suite"] for r in res}):
        rs = [r for r in res if r["suite"] == s]
        print(f"  {s:16} {sum(r['pass'] for r in rs):4}/{len(rs)}")
    if only and len(res) == 1:
        print("===== REAL libxslt =====", res[0]["oracle"].decode("utf-8", "replace"), "===== OURS =====", res[0]["ours"].decode("utf-8", "replace"), sep="\n")
    else:
        bad = [r["id"] for r in res if not r["pass"]]
        print(f"{len(bad)} failing: {', '.join(bad[:40])}")
        if "--out" in sys.argv:
            out = Path(sys.argv[sys.argv.index("--out") + 1])
            out.mkdir(parents=True, exist_ok=True)
            for r in res:
                if not r["pass"]:
                    (out / (r["id"].replace("/", "__") + ".txt")).write_bytes(b"===== REAL libxslt =====\n" + r["oracle"] + b"\n===== OURS =====\n" + r["ours"])
            return 1 if bad else 0
    return 0


if __name__ == "__main__":
    sys.exit(main())
