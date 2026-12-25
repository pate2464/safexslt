"""The Linux leg of the gate (harness/gate.py starts it through run.sh gate-linux; it runs inside Linux).

Unit tests and the difftest against the Linux judge, ratcheted against reports/baseline-linux.json: a unit test or case that
passed there may not fail now, and the number of passing unit tests may not drop. Unit tests that never passed on Linux are
listed, not fatal. Writes reports/run/baseline-linux.candidate.json, which becomes
reports/baseline-linux.json with the commit.

The C library is part of it: its unit tests, the capi suites of the difftest (harness/capi/run.py, on the .so files from
harness/linux/build-capi.sh), and the hosts suite: PHP, lxml and xmlstarlet on our libraries (harness/docker/hosts.py),
ratcheted against reports/baseline-hosts.json the same way.

`gate_linux.py --record` writes the candidate without comparing: that is how the first baseline was made.
"""
from __future__ import annotations

import concurrent.futures as cf
import json
import os
import re
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent.parent
RUN = ROOT / "reports" / "run"
BASELINE = ROOT / "reports" / "baseline-linux.json"
HOSTS = ROOT / "reports" / "baseline-hosts.json"
CRATES = ["safexslt-xpath", "safexslt", "sxsltproc", "safexslt-capi", "safexslt-exslt-capi"]
JUDGE_LIB = os.environ.get("JUDGE_PREFIX", "/opt/judge") + "/lib"  # the C library's tests link and load the real libxml2


TIMES = {"sync": float(os.environ.get("SYNC_SECONDS", 0))}


def run(name: str, cmd: list[str], **env: str) -> subprocess.CompletedProcess:
    start = time.monotonic()
    r = subprocess.run(cmd, cwd=ROOT, capture_output=True, text=True, errors="replace", env={**os.environ, **env})
    TIMES[name] = round(time.monotonic() - start, 1)
    return r


def fail(step: str, detail: str) -> int:
    print(f"LINUX GATE FAILED at step: {step}\n\n{detail[-8000:]}")
    return 1


def hosts_problem(base: dict, record: bool) -> str | None:
    """Compare the hosts run with its baseline and write the next one; returns what got worse."""
    res = json.loads((RUN / "hosts" / "hosts.json").read_text(encoding="utf-8"))
    lost = [f"{host}: {t} ({res.get(host, {}).get('failing', {}).get(t, 'MISSING')})"
            for host, b in base.items() for t in b["passing"] if t not in res.get(host, {}).get("passing", [])]
    if lost and not record:
        return ("These tests of host programs passed on our C library before and now fail (reports/run/linux/hosts/failing/ has "
                "their output):\n" + "\n".join(lost[:100]))
    cand = {host: {k: r[k] for k in ("real_pass", "ours_pass", "passing")} for host, r in res.items()}
    (RUN / "baseline-hosts.candidate.json").write_text(json.dumps(cand, indent=1), encoding="utf-8")
    return None


def main() -> int:
    record = "--record" in sys.argv
    if not record and not BASELINE.exists():
        return fail("baseline", "reports/baseline-linux.json is missing")
    if not record and not HOSTS.exists():
        return fail("baseline", "reports/baseline-hosts.json is missing")
    base = {"unit_failing": [], "unit_tests": 0, "passing": []} if record else json.loads(BASELINE.read_text(encoding="utf-8"))
    # Windows can't end a hung test inside Linux, so `timeout` does.
    # The release build has a cargo folder of its own, so it runs next to them. Leaving main() early still waits for it.
    side = cf.ThreadPoolExecutor(2)
    release = side.submit(run, "release build", ["timeout", "-k", "5", "1800", "cargo", "build", "--release", "-p", "sxsltproc"])
    # The C library and then the hosts tests on it, also in folders of their own.
    hosts = side.submit(lambda: (c := run("C library", ["bash", "harness/linux/build-capi.sh", "third_party/capi/ours"]),
                                 None if c.returncode else run("hosts", ["timeout", "-k", "5", "1500", "bash", "harness/docker/run.sh"])))
    r = run("unit tests", ["timeout", "-k", "5", "900", "cargo", "test", "--no-fail-fast", *(x for c in CRATES for x in ("-p", c))],
            LIBRARY_PATH=JUDGE_LIB, LD_LIBRARY_PATH=JUDGE_LIB)
    out = r.stdout + r.stderr
    if r.returncode in (124, 137):
        return fail("cargo test", "no end after 15 minutes: a test has an endless loop on Linux\n" + out)
    if "could not compile" in out or "test result:" not in out:
        return fail("cargo test", out)
    passed = sum(int(n) for n in re.findall(r"^test result: .*? (\d+) passed", out, re.M))
    failed = sorted(set(re.findall(r"^test (\S+) \.\.\. FAILED", out, re.M)))
    if r.returncode and not failed:
        return fail("cargo test (a test program crashed)", out)
    # Only the test's own name counts: its module path changes when a file is split.
    known = {t.rsplit("::", 1)[-1] for t in base["unit_failing"]}
    new = [t for t in failed if t.rsplit("::", 1)[-1] not in known]
    if new and not record:
        # What the failed tests printed comes last: `fail` cuts off the beginning.
        said = re.findall(r"^---- \S+ stdout ----\n.*?(?=^---- |^failures:$)", r.stdout, re.M | re.S)
        return fail("unit tests that fail only on Linux", "\n".join(new) + "\n\n" + "\n".join(s[-3000:] for s in said))
    if passed < base["unit_tests"]:
        return fail("unit-test count", f"passed unit tests on Linux dropped from {base['unit_tests']} to {passed}")
    b = release.result()
    if b.returncode:
        return fail("cargo build --release", b.stdout + b.stderr)
    c, h = hosts.result()
    if c.returncode:
        return fail("C library", c.stdout + c.stderr)
    c = run("C programs", [sys.executable, "harness/capi/build.py"])
    if c.returncode:
        return fail("C API test programs (a problem of the harness, not of your change)", c.stdout + c.stderr)
    d = run("difftest", [sys.executable, "harness/difftest.py", "--jobs", os.environ["JOBS"]])
    if d.returncode:
        return fail("difftest", d.stdout + d.stderr)
    res = json.loads((RUN / "difftest.json").read_text(encoding="utf-8"))
    now = set(res["passing"])
    lost = sorted(set(base["passing"]) - now)
    if lost:
        return fail("regression", "These cases passed on Linux before and now fail (see reports/run/linux/failures/):\n" + "\n".join(lost[:100]))
    if res["fixed_wrong"]:
        return fail("fixed mode", "These cases give a wrong answer with --fixed (see reports/run/linux/failures/fixed__*.txt; the rules are at the top of harness/difftest.py):\n" + "\n".join(res["fixed_wrong"][:100]))
    if h.returncode:
        return fail("hosts (a problem of Docker or of the harness, or a library that does not load)", h.stdout + h.stderr)
    if (problem := hosts_problem({} if record else json.loads(HOSTS.read_text(encoding="utf-8")), record)) is not None:
        return fail("hosts regression", problem)
    cand = {"pass": res["pass"], "total": res["total"], "unit_tests": passed, "unit_failing": failed,
            "by_suite": res["by_suite"], "passing": res["passing"]}
    (RUN / "baseline-linux.candidate.json").write_text(json.dumps(cand, indent=1), encoding="utf-8")
    print(f"LINUX GATE PASSED. difftest {res['pass']}/{res['total']} (+{len(now - set(base['passing']))} new), "
          f"unit tests {passed} passed, {len(failed)} known failures")
    print(h.stdout.strip())
    print("Linux seconds: " + ", ".join(f"{k} {v:g}" for k, v in TIMES.items()))
    return 0


if __name__ == "__main__":
    sys.exit(main())
