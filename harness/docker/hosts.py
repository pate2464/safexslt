"""Inside the hosts image: run host programs' own tests twice, on the real libxslt and libexslt and on ours.

  php         PHP's ext/xsl tests
  lxml        lxml's XSLT tests, and what lxml_errors.py prints about error logs (as with the real library)
  xmlstarlet  all of xmlstarlet's example tests (`tr` and `sel` go through libxslt): stdout and exit code as with the real library

  hosts.py [php|lxml|xmlstarlet ...] [--test <part of a name>] [--tool asan|valgrind] [--only-xslt]

/ours holds our libxslt.so.1 and libexslt.so.0; --only-xslt keeps the real libexslt. Results in /out:
  hosts.json              per host: the tests that pass with the real library, and what ours does. The gate compares `passing` with
                          reports/baseline-hosts.json. A run with arguments writes hosts-part.json instead.
  <host>-<side>.txt       the whole log
  failing/<host>/<test>*  each test that fails on ours: for PHP its .diff, .out, .exp and .log, for lxml and xmlstarlet one .txt
"""
import argparse
import concurrent.futures as cf
import json
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path

import memcheck

OUT = Path("/out")
FAILING = OUT / "failing"
JOBS = int(os.environ.get("JOBS", "6"))
PHP_XSL = next(Path("/usr/lib/php").glob("*/xsl.so"))
LXML_HOME = Path(os.environ.get("LXML_HOME", "/src/lxml/src"))  # package.py tests a wheel with this
LXML_PYTHON = os.environ.get("LXML_PYTHON", "/venv/bin/python")
LXML = next((LXML_HOME / "lxml").glob("etree.*.so"))

ap = argparse.ArgumentParser()
ap.add_argument("hosts", nargs="*", default=[], choices=[[], "php", "lxml", "xmlstarlet"])
ap.add_argument("--test", default="")
ap.add_argument("--tool", default="", choices=["", "asan", "valgrind"])
ap.add_argument("--only-xslt", action="store_true")
a = ap.parse_args()
LIBS = dict(memcheck.LIBS)
if a.only_xslt:
    Path("/tmp/only").mkdir()
    Path("/tmp/only/libxslt.so.1").symlink_to("/ours/libxslt.so.1")
    LIBS["ours"] = "/tmp/only:/opt/judge/lib"
SLOW = 20 if a.tool == "valgrind" else 3 if a.tool else 1


def no_deepbind() -> str:
    """A library for LD_PRELOAD: PHP loads its extensions with RTLD_DEEPBIND, and AddressSanitizer ends every program that does."""
    so = Path("/tmp/no_deepbind.so")
    if not so.exists():
        code = ("#define _GNU_SOURCE\n#include <dlfcn.h>\nvoid *dlopen(const char *f, int m) {\n"
                "  void *(*next)(const char *, int) = dlsym(RTLD_NEXT, \"dlopen\");\n  return next(f, m & ~RTLD_DEEPBIND);\n}\n")
        subprocess.run(["gcc", "-shared", "-fPIC", "-xc", "-", "-o", str(so)], input=code, text=True, check=True)
    return str(so)


def env_for(side: str, host: str) -> tuple[dict[str, str], list[str]]:
    extra, prefix = memcheck.setup(a.tool, OUT / "memcheck" / f"hosts-{a.tool}" / side / host) if a.tool else ({}, [])
    if "ASAN_OPTIONS" in extra:
        extra["ASAN_OPTIONS"] += ":detect_leaks=0:verify_asan_link_order=0"
        extra["LD_PRELOAD"] = f"{no_deepbind()}:{extra['LD_PRELOAD']}"
    # PHP's and Python's own allocators would hide mistakes from the checker.
    quiet = {"USE_ZEND_ALLOC": "0", "ZEND_DONT_UNLOAD_MODULES": "1", "PYTHONMALLOC": "malloc"} if a.tool else {}
    return {**os.environ, **extra, **quiet, "LD_LIBRARY_PATH": LIBS[side]}, ["--leak-check=no" if x.startswith("--leak-check") else x for x in prefix]


def check_loaded(binary: Path) -> None:
    """Without this, a library of ours that is missing would be replaced by the real one and every test would pass."""
    r = subprocess.run(["ldd", str(binary)], capture_output=True, text=True, env={**os.environ, "LD_LIBRARY_PATH": LIBS["ours"]})
    for lib in ("libxslt.so.1", "libexslt.so.0"):
        where = LIBS["ours"].split(":")[0] if lib == "libxslt.so.1" or not a.only_xslt else "/opt/judge/lib"
        if f"{lib} => {where}/{lib} " not in r.stdout:
            sys.exit(f"{binary} does not load {where}/{lib}:\n{r.stdout}{r.stderr}")


def php(side: str) -> dict[str, str]:
    check_loaded(PHP_XSL)
    env, prefix = env_for(side, "php")
    exe = "/usr/bin/php8.3"
    if prefix:
        exe = f"/tmp/php-{side}.sh"
        Path(exe).write_text("#!/bin/sh\nexec " + " ".join(prefix) + ' /usr/bin/php8.3 "$@"\n')
        os.chmod(exe, 0o755)
    env.update(TEST_PHP_EXECUTABLE=exe, NO_INTERACTION="1", SKIP_ONLINE_TESTS="1")
    work = Path(shutil.copytree("/src/php", f"/tmp/php-{side}"))  # run-tests.php writes next to the tests
    tests = sorted(p.relative_to(work).as_posix() for p in (work / "ext/xsl/tests").glob("*.phpt") if a.test in p.name)
    if not tests:
        return {}
    # The runner itself is never checked, only the PHP processes it starts for the tests.
    runner = {**env, "LD_PRELOAD": ""}
    if a.tool == "asan":
        exe = f"/tmp/php-{side}.sh"
        Path(exe).write_text(f'#!/bin/sh\nexport LD_PRELOAD={env["LD_PRELOAD"]}\nexec /usr/bin/php8.3 "$@"\n')
        os.chmod(exe, 0o755)
        runner["TEST_PHP_EXECUTABLE"] = exe
    r = subprocess.run(["php8.3", "run-tests.php", "-q", f"-j{JOBS}", "--set-timeout", str(20 * SLOW), *tests], cwd=work, env=runner,
                       capture_output=True, text=True, errors="replace", timeout=600 * SLOW)
    text = re.sub(r"\x1b\[[0-9;]*m", "", r.stdout)  # colours
    (OUT / f"php-{side}.txt").write_text(text + r.stderr)
    res = {m[2]: m[1] for m in re.finditer(r"^(PASS|FAIL|SKIP|BORK|XFAIL|WARN|LEAK)\b.*\[(ext/xsl/tests/\S+?)\]", text, re.M)}
    if side == "ours":
        for t in (t for t, v in res.items() if v not in ("PASS", "SKIP")):
            for ext in ("diff", "out", "exp", "log"):
                if (f := (work / t).with_suffix(f".{ext}")).exists():
                    shutil.copy(f, FAILING / "php")
    return res


def lxml(side: str) -> dict[str, str]:
    check_loaded(LXML)
    env, prefix = env_for(side, "lxml")
    env["PYTHONPATH"] = str(LXML_HOME)
    ids = subprocess.run([LXML_PYTHON, "-c", "import unittest\nfrom lxml.tests import test_xslt\ndef w(s):\n for t in s:\n"
                          "  yield from w(t) if isinstance(t, unittest.TestSuite) else [t.id()]\n"
                          "print(*sorted(set(w(test_xslt.test_suite()))), sep='\\n')"],
                         cwd="/src/lxml", env={**os.environ, "PYTHONPATH": str(LXML_HOME), "LD_LIBRARY_PATH": LIBS["real"]}, capture_output=True, text=True)

    def one(t: str) -> tuple[str, str, str]:  # one process each: a crash costs one test
        try:
            r = subprocess.run([*prefix, LXML_PYTHON, "-m", "unittest", t], cwd="/src/lxml", env=env, capture_output=True, text=True,
                               errors="replace", timeout=30 * SLOW)
        except subprocess.TimeoutExpired:
            return t, "TIMEOUT", ""
        res = "CRASH" if r.returncode < 0 else "SKIP" if "skipped" in r.stderr else "PASS" if r.returncode == 0 else "FAIL"
        return t, res, f"##### {t} exit {r.returncode}\n{r.stdout}{r.stderr}" if res in ("FAIL", "CRASH") else ""

    res, log = {}, []
    with cf.ThreadPoolExecutor(JOBS) as ex:
        for t, v, text in ex.map(one, [i for i in ids.stdout.split() if i.startswith("lxml.tests.test_xslt.") and a.test in i]):
            res[t] = v
            log.append(text[-3500:])
            if text and side == "ours":
                (FAILING / "lxml" / f"{t.removeprefix('lxml.tests.test_xslt.')}.txt").write_text(text)
    (OUT / f"lxml-{side}.txt").write_text("\n".join(x for x in log if x) + ids.stderr)
    return res | lxml_errors(side, env, prefix)


errors_real: dict[str, tuple[int, str]] = {}


def lxml_errors(side: str, env: dict[str, str], prefix: list[str]) -> dict[str, str]:
    """The cases of lxml_errors.py: exit code and output as with the real library."""
    script = str(Path(__file__).with_name("lxml_errors.py"))
    cases = subprocess.run([LXML_PYTHON, script], env={**os.environ, "PYTHONPATH": str(LXML_HOME), "LD_LIBRARY_PATH": LIBS["real"]}, capture_output=True, text=True, check=True)

    def one(t: str) -> tuple[str, int, str, str]:
        try:
            r = subprocess.run([*prefix, LXML_PYTHON, script, t], env=env, capture_output=True, text=True, errors="replace", timeout=30 * SLOW)
            return t, r.returncode, r.stdout, r.stderr
        except subprocess.TimeoutExpired:
            return t, 1000, "", ""

    res = {}
    with cf.ThreadPoolExecutor(JOBS) as ex:
        for t, code, out, err in ex.map(one, [t for t in cases.stdout.split() if a.test in f"errors/{t}"]):
            name = f"errors/{t}"
            if side == "real":
                errors_real[t] = (code, out)
                res[name] = "PASS" if code == 0 else "SKIP"
                continue
            want = errors_real[t]
            res[name] = "PASS" if (code, out) == want else "TIMEOUT" if code == 1000 else "CRASH" if code < 0 else "FAIL"
            if res[name] != "PASS" and want[0] == 0:
                (FAILING / "lxml" / f"errors-{t}.txt").write_text(f"===== real\n{want[1]}\n===== ours, exit {code}\n{out}\n===== stderr\n{err}")
    return res


xmlstarlet_real: dict[str, tuple[int, bytes]] = {}


def xmlstarlet(side: str) -> dict[str, str]:
    check_loaded(Path("/usr/bin/xmlstarlet"))
    env, prefix = env_for(side, "xmlstarlet")
    work = Path(shutil.copytree("/src/xmlstarlet", f"/tmp/xmlstarlet-{side}"))
    link = work / "examples" / "xmlstarlet"
    link.unlink(missing_ok=True)
    link.write_text("#!/bin/sh\nexec " + " ".join(prefix) + ' /usr/bin/xmlstarlet "$@"\n')
    link.chmod(0o755)
    names = re.search(r"TESTS='(.*?)'", (work / "tests/runAllTests.sh").read_text(), re.S)[1].split()

    def one(t: str) -> tuple[str, int | str, bytes, bytes]:
        try:
            r = subprocess.run(["sh", f"./{t}"], cwd=work / "examples", env=env, capture_output=True, stdin=subprocess.DEVNULL, timeout=60 * SLOW)
            return t, r.returncode, r.stdout, r.stderr
        except subprocess.TimeoutExpired:
            return t, "timeout", b"", b""

    res, log = {}, []
    with cf.ThreadPoolExecutor(JOBS) as ex:
        for t, code, out, err in ex.map(one, [t for t in names if a.test in t and (work / "examples" / t).exists()]):
            if side == "real":
                xmlstarlet_real[t] = (code, out)
                res[t] = "PASS" if isinstance(code, int) and code < 128 and out else "SKIP"  # no output: nothing to compare
            else:
                res[t] = "PASS" if (code, out) == xmlstarlet_real[t] else "TIMEOUT" if code == "timeout" else "CRASH" if code >= 128 else "FAIL"
            if res[t] in ("FAIL", "CRASH", "TIMEOUT"):
                want = xmlstarlet_real[t]
                text = b"===== real, exit %s\n%s\n===== ours, exit %s\n%s\n===== stderr\n%s\n" % (str(want[0]).encode(), want[1], str(code).encode(), out, err)
                (FAILING / "xmlstarlet" / f"{t}.txt").write_bytes(text)
                log.append(f"##### {t}: {res[t]}\n{text.decode(errors='replace')[-3500:]}")
    (OUT / f"xmlstarlet-{side}.txt").write_text("\n".join(log))
    return res


ALL = {"php": php, "lxml": lxml, "xmlstarlet": xmlstarlet}
part = bool(a.hosts or a.test or a.tool or a.only_xslt)
summary = {}
for name in a.hosts or ALL:
    shutil.rmtree(FAILING / name, ignore_errors=True)
    (FAILING / name).mkdir(parents=True)
    if a.tool:
        for side in LIBS:
            shutil.rmtree(OUT / "memcheck" / f"hosts-{a.tool}" / side / name, ignore_errors=True)
    real, ours = ALL[name]("real"), ALL[name]("ours")
    if not any(v == "PASS" for v in real.values()):
        if a.test:
            print(f"{name}: no test with '{a.test}' in its name passes with the real library")
            continue
        sys.exit(f"{name}: no test passes with the real libxslt; the harness is broken (see {name}-real.txt)")
    good = sorted(t for t, v in real.items() if v == "PASS")
    bad = {t: ours.get(t, "MISSING") for t in good if ours.get(t) != "PASS"}
    summary[name] = {"real_pass": len(good), "ours_pass": len(good) - len(bad), "failing": bad, "passing": [t for t in good if t not in bad]}
    print(f"{name}: {len(good) - len(bad)}/{len(good)} of the tests the real libxslt passes")
    if a.test:
        print("\n".join(f"  {t}: {bad.get(t, 'PASS')}" for t in good))
    if a.tool:
        logs = OUT / "memcheck" / f"hosts-{a.tool}"
        found = {side: memcheck.reports(a.tool, logs / side / name) for side in LIBS}
        summary[name]["only_ours"] = sorted(found["ours"] - found["real"])
        print(f"  {a.tool}: {len(summary[name]['only_ours'])} kinds of report that the real library does not have", *summary[name]["only_ours"], sep="\n    ")
(OUT / ("hosts-part.json" if part else "hosts.json")).write_text(json.dumps(summary, indent=1))
