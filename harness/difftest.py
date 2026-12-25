"""Differential tester: safexslt (sxsltproc) vs the real libxslt (through lxml).

A case PASSES when:
  * both succeed, the output bytes are identical, and so are all extra files the stylesheet writes
    (xsl:document, exsl:document, saxon:output, ...), or
  * both fail (we do not compare error text).

The oracle is the REAL xsltproc.exe (libxslt 1.1.45 + libxml2 2.11.9), built by harness/capi/build.py. That build has no
iconv, so cases that use other encodings than UTF-8/16, ASCII and ISO-8859-* go to the same libxslt inside lxml. lxml is a
wrapper with rules of its own (it refuses files with namespace errors, for example), so it only judges those cases.

Extra files are compared for own cases (tests/cases); no libxslt or Xalan case we run writes any. Each side runs in a
fresh temporary copy of the case, laid out as <tmp>/tests/cases/<name> with an empty <tmp>/target, so a href such as
"out.xml" and one such as "../../../target/out.xml" both work and nothing is left behind. Files are compared only when
both sides succeed.

Usage:
  uv run --project harness python harness/difftest.py              # all suites
  uv run --project harness python harness/difftest.py --suite general --show 5
  uv run --project harness python harness/difftest.py --case general/bug-1-
  uv run --project harness python harness/difftest.py --suite corpus/docbook   # real-world stylesheets (corpus/fetch.py first)

An own case (tests/cases/<name>/) may have params.json ([["stringparam", "name", "value"], ...]) and options.json (more
xsltproc options for both sides, e.g. ["--html"] or ["--novalid", "--maxdepth", "50"]). Options can't name files outside
the case's folder.
  uv run --project harness python harness/difftest.py --messages --show 5   # also compare stderr and the exact exit code
                                                                            # (not part of the score)

Every case also runs with `sxsltproc --fixed` (docs/guide/exact-and-fixed.md). The answer has to be the original's there too,
unless tests/fixed/<case id with __ for />/ says otherwise. That folder holds:
  why.txt    first line: the number of the correction in the table of that page; then the paragraph of the specification
  output     the bytes that are right, written from the specification; or an empty file `fails` when an error is right
  files/     the same for extra files, when the stylesheet writes any
  windows    an empty file: only the original for Windows makes the mistake in this case
A folder whose case gives the original's answer is an error as well. These results are not part of the score: all must be right.

The suites capi, capi-exports and capi-xsltproc test the C library (milestone M4); see harness/capi/run.py.

Writes reports/run/difftest.json and, for each failing case, a file in
reports/run/failures/ with expected vs actual output.
"""

from __future__ import annotations

import argparse
import concurrent.futures as cf
import ctypes
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
from dataclasses import dataclass, field
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from capi import run as capi  # noqa: E402
from threads import threads  # noqa: E402

ROOT = Path(__file__).resolve().parent.parent
LIBXSLT_TESTS = ROOT / "third_party" / "libxslt" / "tests"
XALAN_TESTS = ROOT / "third_party" / "xalan-test" / "tests"
OWN_CASES = ROOT / "tests" / "cases"
FIXED_CASES = ROOT / "tests" / "fixed"
FIXES = ROOT / "docs" / "guide" / "exact-and-fixed.md"
CORPUS = ROOT / "third_party" / "corpus"  # real-world stylesheets (harness/corpus/fetch.py)
CORPUS_CASES = ROOT / "harness" / "corpus"
RUN_DIR = ROOT / "reports" / "run"
WINDOWS = os.name == "nt"
# On Linux the build output lives outside the synced tree (harness/linux/run.sh sets CARGO_TARGET_DIR).
TARGET = ROOT / "target" if WINDOWS else Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target"))
EXE = TARGET / "release" / ("sxsltproc.exe" if WINDOWS else "sxsltproc")

# Same list (and order) libxslt's own runtest.c uses.
LIBXSLT_SUITES = [
    "REC2", "REC", "general", "encoding", "documents", "numbers", "keys",
    "namespaces", "extensions", "reports", "exslt/common", "exslt/crypto",
    "exslt/date", "exslt/dynamic", "exslt/functions", "exslt/math",
    "exslt/saxon", "exslt/sets", "exslt/strings",
]
XSLTPROC = ROOT / "third_party" / "capi" / "bin" / "xsltproc.exe" if WINDOWS else Path(os.environ.get("JUDGE_PREFIX", "/opt/judge")) / "bin" / "xsltproc"
BUILTIN_ENCODING = re.compile(rb"utf-?8|utf-?16(le|be)?|(us-)?ascii|iso-?8859-?\d+|iso-latin-\d|latin-?\d|html", re.I)
TIMEOUT_S = 10
# Cases whose oracle output is not the same on every run (or every day), so they can't be compared.
XALAN_SKIP = {"xalan/exslt-datetime/datetime1", "xalan/exslt-math/math15"}  # current time / random()


@dataclass
class Case:
    id: str            # e.g. "general/bug-1-" or "own/identity"
    suite: str
    cwd: Path
    xsl: str           # file name relative to cwd
    xml: str
    params: list = field(default_factory=list)  # [["param"|"stringparam", name, value], ...]
    options: list = field(default_factory=list)  # more xsltproc options, e.g. ["--html", "--novalid"]
    timeout: int = 0   # seconds; 0 = TIMEOUT_S


def discover() -> list[Case]:
    cases: list[Case] = []
    for suite in LIBXSLT_SUITES:
        d = LIBXSLT_TESTS / suite
        if not d.is_dir():
            continue
        for xsl in sorted(d.glob("*.xsl")):
            xml = xsl.with_suffix(".xml")
            if xml.exists():
                cases.append(Case(f"{suite}/{xsl.stem}", suite, d, xsl.name, xml.name))
    # Apache xalan-test (independent of libxslt's tests and of ours): conf = features, conferr = errors, exslt.
    # Suite names: xalan/<feature>, e.g. xalan/axes, xalan/axeserr, xalan/exslt-math.
    for group, prefix in (("conf", ""), ("conferr", ""), ("exslt", "exslt-")):
        g = XALAN_TESTS / group
        for d in sorted(p for p in g.iterdir() if p.is_dir()) if g.is_dir() else []:
            suite = f"xalan/{prefix}{d.name}"
            for xsl in sorted(d.glob("*.xsl")):
                xml = xsl.with_suffix(".xml")
                if xml.exists() and f"{suite}/{xsl.stem}" not in XALAN_SKIP:
                    cases.append(Case(f"{suite}/{xsl.stem}", suite, d, xsl.name, xml.name))
    if OWN_CASES.is_dir():
        for d in sorted(p for p in OWN_CASES.iterdir() if p.is_dir()):
            if (d / "style.xsl").exists() and (d / "input.xml").exists():
                params = []
                pj = d / "params.json"
                if pj.exists():
                    params = json.loads(pj.read_text(encoding="utf-8"))
                oj = d / "options.json"
                options = json.loads(oj.read_text(encoding="utf-8")) if oj.exists() else []
                cases.append(Case(f"own/{d.name}", "own", d, "style.xsl", "input.xml", params, options))
    for corpus, name, style, doc, *params in json.loads((CORPUS_CASES / "cases.json").read_text(encoding="utf-8")):
        if (CORPUS / corpus).is_dir():
            if "/" in doc:   # a document of the corpus itself, not one of ours in docs/
                doc = (CORPUS / doc).as_posix()
            # generate-id() is a memory address in libxslt: DocBook's consistent ids keep the output comparable.
            cases.append(Case(f"corpus/{corpus}/{name}", f"corpus/{corpus}", CORPUS_CASES / "docs", (CORPUS / corpus / style).as_posix(), doc,
                              [["stringparam", *p] for p in [("generate.consistent.ids", "1"), *params]], ["--nonet"], 60))
    return cases


ORACLE_SNIPPET = r"""
import sys, json
from lxml import etree
xsl, xml, params = sys.argv[1], sys.argv[2], json.loads(sys.argv[3])
# Same parse options xsltproc uses: NOENT | DTDLOAD | DTDATTR | NOCDATA
p = etree.XMLParser(resolve_entities=True, load_dtd=True, attribute_defaults=True, strip_cdata=True)
t = etree.XSLT(etree.parse(xsl, p))
kw = {}
for kind, name, value in params:
    kw[name] = etree.XSLT.strparam(value) if kind == "stringparam" else value
PREFIX = "Cannot resolve URI "
missing = set()
class Missing(etree.Resolver):
    def resolve(self, url, pubid, context):
        return self.resolve_empty(context) if url in missing else None
while True:
    try:
        res = t(etree.parse(xml, p), **kw)
        break
    except etree.XSLTApplyError as e:
        # lxml's own error, not libxslt's: see the top of harness/difftest.py.
        uri = str(e)[len(PREFIX):] if str(e).startswith(PREFIX) else None
        if uri is None or uri in missing or len(missing) >= 50:
            raise
        if not missing:
            p.resolvers.add(Missing())
        missing.add(uri)
        t = etree.XSLT(etree.parse(xsl, p))
out = bytes(res)
if missing:
    sys.stderr.write("\nORACLE-STAND-IN\n")
sys.stdout.buffer.write(out)
"""


def needs_iconv(c: Case) -> bool:
    files = c.cwd.rglob("*") if c.suite == "own" else (c.cwd / c.xsl, c.cwd / c.xml)
    return any(not BUILTIN_ENCODING.fullmatch(e) for f in files if f.is_file()
               for e in re.findall(rb"""encoding\s*=\s*["']([A-Za-z][\w.:-]*)["']""", f.read_bytes()))


def run_oracle(c: Case, cwd: Path) -> tuple[bool, bytes]:
    if WINDOWS and needs_iconv(c) and not c.options:  # the Linux judge is built with iconv
        return run_lxml(c, cwd)
    code, out, err = run_cli(XSLTPROC, c, cwd)
    # Its stdout is a Windows text stream: every \n became \r\n. This is the exact inverse.
    return code == 0, (out.replace(b"\r\n", b"\n") if WINDOWS else out) if code == 0 else err


def run_cli(exe: Path, c: Case, cwd: Path, more: list[str] = []) -> tuple[int | None, bytes, bytes]:
    args = [str(exe), *more]
    for kind, name, value in c.params:
        args += [f"--{kind}", name, value]
    args += c.options
    try:
        r = subprocess.run([*args, c.xsl, c.xml], cwd=cwd, capture_output=True, timeout=c.timeout or TIMEOUT_S)
        return r.returncode, r.stdout, r.stderr
    except subprocess.TimeoutExpired:
        return None, b"", f"TIMEOUT (>{c.timeout or TIMEOUT_S}s) - probable infinite loop".encode()


def run_lxml(c: Case, cwd: Path) -> tuple[bool, bytes]:
    try:
        r = subprocess.run(
            [sys.executable, "-c", ORACLE_SNIPPET, c.xsl, c.xml, json.dumps(c.params)],
            cwd=cwd, capture_output=True, timeout=TIMEOUT_S * 3,
        )
        if r.returncode != 0:
            return False, r.stderr
        if b"ORACLE-STAND-IN" in r.stderr and c.cwd.is_relative_to(LIBXSLT_TESTS):
            expected = (c.cwd / c.xsl).with_suffix(".out")
            if expected.exists():
                return True, expected.read_bytes().replace(b"\r\n", b"\n")  # git may check it out with CRLF
        return True, r.stdout
    except subprocess.TimeoutExpired:
        return False, b"oracle timeout"


def run_ours(c: Case, cwd: Path) -> tuple[bool, bytes]:
    code, out, err = run_cli(EXE, c, cwd)
    return code == 0, out if code == 0 else err


def run_boxed(run, c: Case) -> tuple[bool, bytes, dict[str, bytes]]:
    """Run one side; for own cases also return every file it wrote (path inside the temporary copy -> bytes)."""
    if c.suite != "own" and not c.suite.startswith("corpus/"):
        return (*run(c, c.cwd), {})
    with tempfile.TemporaryDirectory(prefix="safexslt-", ignore_cleanup_errors=True) as tmp:
        box = Path(tmp).resolve()
        cwd = box / "tests" / "cases" / c.cwd.name
        shutil.copytree(c.cwd, cwd)
        (box / "target").mkdir()
        before = {p: p.read_bytes() for p in box.rglob("*") if p.is_file()}
        ok, out = run(c, cwd)
        after = {p: p.read_bytes() for p in box.rglob("*") if p.is_file()}
        files = {p.relative_to(box).as_posix(): b for p, b in sorted(after.items()) if before.get(p) != b}
        return ok, out, files


def run_fixed(c: Case, cwd: Path) -> tuple[bool, bytes]:
    code, out, err = run_cli(EXE, c, cwd, ["--fixed"])
    return code == 0, out if code == 0 else err


def fixed_name(case_id: str) -> str:
    return case_id.replace("/", "__")


def fixed_problem(c: Case, original: tuple[bool, bytes, dict[str, bytes]]) -> str | None:
    """What is wrong with the answer of --fixed, or None."""
    ok, out, files = run_boxed(run_fixed, c)
    same = (ok, out, files) == original if original[0] else not ok
    folder = FIXED_CASES / fixed_name(c.id)
    if not folder.is_dir():
        if same:
            return None
        want, (o_ok, o_out, o_files) = "the original's answer (no folder in tests/fixed allows another one)", original
    else:
        why = (folder / "why.txt").read_text(encoding="utf-8") if (folder / "why.txt").exists() else ""
        number = why.split("\n", 1)[0].strip()
        if not number.isdigit() or f"\n| {number} |" not in FIXES.read_text(encoding="utf-8"):
            return "why.txt must start with the number of a correction in docs/guide/exact-and-fixed.md"
        if same and not (os.name != "nt" and (folder / "windows").exists()):
            return "tests/fixed has a folder for this case, but the answer is the original's"
        o_ok = not (folder / "fails").exists()
        o_out = (folder / "output").read_bytes() if o_ok else b""
        o_files = {p.relative_to(folder / "files").as_posix(): p.read_bytes() for p in sorted((folder / "files").rglob("*")) if p.is_file()}
        if (ok, out, files) == (o_ok, o_out, o_files) if o_ok else not ok:
            return None
        want = f"tests/fixed/{folder.name}"
    dec = lambda b: b.decode("utf-8", errors="replace")[:6000]
    return (f"===== EXPECTED: {want}; succeeds: {o_ok} =====\n{dec(show_files(o_out, o_files, files) if ok and o_ok else o_out)}\n"
            f"===== ACTUAL with --fixed; succeeds: {ok} =====\n{dec(show_files(out, files, o_files) if ok and o_ok else out)}\n")


def show_files(out: bytes, files: dict[str, bytes], other: dict[str, bytes]) -> bytes:
    """The main output plus the extra files that differ, for the failure report."""
    for name in sorted(files.keys() | other.keys()):
        if files.get(name) != other.get(name):
            body = files.get(name)
            out += f"\n----- extra file {name} -----\n".encode()
            out += b"(not written)" if body is None else body + b"\n(bytes: " + repr(body[:200]).encode() + b")"
    return out


def check(c: Case) -> dict:
    o_ok, o_out, o_files = run_boxed(run_oracle, c)
    s_ok, s_out, s_files = run_boxed(run_ours, c)
    fixed = fixed_problem(c, (o_ok, o_out, o_files))
    passed = (o_ok and s_ok and o_out == s_out and o_files == s_files) or (not o_ok and not s_ok)
    if o_ok and s_ok and o_files != s_files:
        o_out, s_out = show_files(o_out, o_files, s_files), show_files(s_out, s_files, o_files)
    return {"id": c.id, "suite": c.suite, "pass": passed, "oracle_ok": o_ok, "ours_ok": s_ok,
            "oracle": o_out, "ours": s_out, "case": c, "fixed": fixed}


def check_messages(c: Case) -> dict:
    """--messages: exit code and stderr, exactly."""
    def side(exe: Path) -> bytes:
        got = []
        run_boxed(lambda c, cwd: (got.append(run_cli(exe, c, cwd)), (True, b""))[1], c)
        return f"exit {got[0][0]}\n".encode() + got[0][2].replace(b"\r\n", b"\n")
    o, s = side(XSLTPROC), side(EXE)
    return {"id": c.id, "suite": c.suite, "pass": o == s or needs_iconv(c), "oracle_ok": True, "ours_ok": True, "oracle": o, "ours": s, "case": c}


def write_failure(res: dict) -> None:
    fdir = RUN_DIR / "failures"
    fdir.mkdir(parents=True, exist_ok=True)
    name = res["id"].replace("/", "__")
    dec = lambda b: b.decode("utf-8", errors="replace")[:6000]
    if "case" not in res:  # a C library case
        (fdir / f"{name}.txt").write_text(
            f"CASE {res['id']}   (see harness/capi/run.py; programs: harness/capi/tests)\n"
            f"\n===== EXPECTED (real libxslt.dll) =====\n{dec(res['oracle'])}\n"
            f"\n===== ACTUAL (our xslt.dll) =====\n{dec(res['ours'])}\n", encoding="utf-8")
        return
    c: Case = res["case"]
    (fdir / f"{name}.txt").write_text(
        f"CASE {res['id']}\nstylesheet: {c.cwd / c.xsl}\ninput: {c.cwd / c.xml}\nparams: {c.params}  options: {c.options}\n"
        f"oracle succeeded: {res['oracle_ok']}   safexslt succeeded: {res['ours_ok']}\n"
        f"\n===== EXPECTED (libxslt) =====\n{dec(res['oracle'])}\n"
        f"\n===== ACTUAL (safexslt) =====\n{dec(res['ours'])}\n",
        encoding="utf-8",
    )


def main() -> int:
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")  # reports contain any byte; a Windows pipe is cp1252
    ap = argparse.ArgumentParser()
    ap.add_argument("--suite")
    ap.add_argument("--case")
    ap.add_argument("--messages", action="store_true", help="compare exit code and stderr instead (not part of the score)")
    ap.add_argument("--show", type=int, default=0, help="print N failing case reports")
    ap.add_argument("--jobs", type=int, default=0, help="cases at the same time (default: harness/threads.py)")
    a = ap.parse_args()
    a.jobs = a.jobs or threads()

    if not EXE.exists():
        print(f"missing {EXE}; run: cargo build --release -p sxsltproc", file=sys.stderr)
        return 2
    if not XSLTPROC.exists():
        print("missing the real xsltproc; run: python harness/capi/build.py", file=sys.stderr)
        return 2
    if WINDOWS:
        ctypes.windll.kernel32.SetErrorMode(0x8003)  # the real xsltproc crashes on endless recursion: no error windows
    cases = discover()
    if a.suite:
        cases = [c for c in cases if c.suite == a.suite]
    if a.case:
        cases = [c for c in cases if c.id == a.case]
    RUN_DIR.mkdir(parents=True, exist_ok=True)
    if not (a.suite or a.case or a.messages):
        for f in (RUN_DIR / "failures").glob("*.txt"):
            f.unlink()

    # On Linux, threads that start thousands of programs wait for each other inside Python: worker processes took 3 s, not 39.
    # On Windows they are no faster.
    with (cf.ThreadPoolExecutor if WINDOWS else cf.ProcessPoolExecutor)(max_workers=a.jobs) as ex:
        results = list(ex.map(check_messages if a.messages else check, cases, chunksize=4))
    only = a.case or a.suite
    if not a.messages and (not only or only.startswith("capi")):
        if capi.available():
            results += capi.run_all(only, a.jobs)
        else:
            print("capi suites skipped: run harness/capi/build.py", file=sys.stderr)

    by_suite: dict[str, list[int]] = {}
    for r in results:
        s = by_suite.setdefault(r["suite"], [0, 0])
        s[1] += 1
        s[0] += r["pass"]
        if not r["pass"]:
            write_failure(r)
    wrong = {r["id"]: r["fixed"] for r in results if r.get("fixed")}
    for case_id, text in wrong.items():
        (RUN_DIR / "failures").mkdir(parents=True, exist_ok=True)
        (RUN_DIR / "failures" / f"fixed__{fixed_name(case_id)}.txt").write_text(f"CASE {case_id} with --fixed\n\n{text}", encoding="utf-8")
    known = {fixed_name(c.id) for c in discover()} if FIXED_CASES.is_dir() else set()
    unknown = [d.name for d in sorted(FIXED_CASES.glob("*")) if d.name not in known and not d.name.startswith("corpus__")]
    passing = sorted(r["id"] for r in results if r["pass"])
    summary = {
        "total": len(results), "pass": len(passing),
        "by_suite": {k: {"pass": v[0], "total": v[1]} for k, v in sorted(by_suite.items())},
        "passing": passing,
        "fixed_wrong": sorted(wrong) + [f"tests/fixed/{n}: there is no such case" for n in unknown],
    }
    if not (a.suite or a.case or a.messages):
        (RUN_DIR / "difftest.json").write_text(json.dumps(summary, indent=1), encoding="utf-8")
    print(f"difftest: {summary['pass']}/{summary['total']} cases pass")
    for k, v in summary["by_suite"].items():
        print(f"  {k:16} {v['pass']:4}/{v['total']}")
    if not a.messages:
        print(f"with --fixed: {sum('fixed' in r for r in results) - len(wrong)} right, {len(summary['fixed_wrong'])} wrong"
              + "".join(f"\n  {x}" for x in summary["fixed_wrong"][:20]))
    shown = 0
    for case_id in list(wrong)[: a.show]:
        print((RUN_DIR / "failures" / f"fixed__{fixed_name(case_id)}.txt").read_text(encoding="utf-8"))
    for r in results:
        if not r["pass"] and shown < a.show:
            shown += 1
            print((RUN_DIR / "failures" / (r["id"].replace("/", "__") + ".txt")).read_text(encoding="utf-8"))
    return 0


if __name__ == "__main__":
    sys.exit(main())
