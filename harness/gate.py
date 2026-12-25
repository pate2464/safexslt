"""The full check of a change: harness/gate.py. It exits with 0 when everything passes.

  1. New Rust files stay small (style_problem).
  2. No calling out to libxslt, lxml, Python or xsltproc, no embedded test outputs. Only the two crates of the C library may
     import C functions, and only libxml2's data-exchange ones. Every C export turns panics into errors.
  3. cargo fmt, cargo clippy -D warnings, cargo test (the number of passing tests must not shrink).
  4. Release build of sxsltproc, then the differential test against the real libxslt.
  5. Every case that passes in reports/baseline.json must still pass.
     Every case also runs with --fixed; an answer that isn't the original's must be in tests/fixed.
  6. The Linux half (harness/linux/gate_linux.py, through WSL): unit tests and difftest against the real program on Linux,
     compared with reports/baseline-linux.json. It also runs PHP, lxml and xmlstarlet on our C library
     (reports/baseline-hosts.json). No WSL = the gate fails; it is never skipped silently.
     It runs at the same time as steps 3 to 5, on a copy of the files made after cargo fmt.

The time of each step is printed at the end and kept in reports/run/gate-times.json. On success it writes
reports/run/baseline.candidate.json, which becomes reports/baseline.json with the commit.
"""

from __future__ import annotations

import json
import os
import re
import subprocess
import sys
import threading
import time
from pathlib import Path

from threads import threads

ROOT = Path(__file__).resolve().parent.parent
BASELINE = ROOT / "reports" / "baseline.json"
RUN = ROOT / "reports" / "run"

FORBIDDEN_SRC = [
    (re.compile(r"std::process::Command|Command::new"), "spawning processes is not allowed in library/CLI code"),
    (re.compile(r"\blxml\b|\bpyo3\b", re.I), "must not delegate to lxml/python"),
    (re.compile(r"include_(bytes|str)!\s*\(\s*\"[^\"]*(third_party|tests/)"), "must not embed test-suite files"),
    (re.compile(r"LoadLibrary|GetProcAddress|\bdlopen\b|\bdlsym\b|libloading|rustc-link|global_asm!"), "must not load or forward to other libraries"),
    (FFI_IMPORT := re.compile(r"#\[link\s*\(|extern\s+\"C\"\s*\{"), "must not link C libraries (FFI imports)"),
]
# The drop-in C library must exchange xmlDoc/xmlNode data with the host program's libxml2, so this one
# crate may import libxml2 functions. It may not import libxslt, nor the libxml2 functions that would
# do safexslt's own job (XPath evaluation, parsing, serializing).
CAPI_DIR = "crates/safexslt-capi/"
EXSLT_DIR = "crates/safexslt-exslt-capi/"  # libexslt.dll: talks to OUR libxslt.dll, so it may import xslt* names too
CAPI_IMPORT_OK = re.compile(r"_{0,2}(xml|html)[A-Z]\w*")
CAPI_IMPORT_BANNED = re.compile(
    r"xmlXPath\w*(Eval|Compile)\w*|(xml|html)(Ctxt)?(Parse|SAXParse|Read|Recover)\w*"
    r"|xmlSave\w*|(xml|html)\w*Dump\w*"
)
WSL_DISTRO = "Ubuntu-24.04"
FORBIDDEN_CRATES = re.compile(r'name = "[^"]*(libxml|libxslt|xslt-sys|xml2-sys)[^"]*"')


def sh(cmd: list[str], **kw) -> subprocess.CompletedProcess:
    # Own stdin: while wsl.exe reads the shared one, a Python started next to it hangs until wsl.exe ends.
    return subprocess.run(cmd, cwd=ROOT, stdin=subprocess.DEVNULL, capture_output=True, text=True, encoding="utf-8", errors="replace", **kw)


TIMES: dict[str, float] = {}


def timed(name: str, cmd: list[str], **kw) -> subprocess.CompletedProcess:
    start = time.monotonic()
    try:
        return sh(cmd, **kw)
    finally:
        TIMES[name] = round(time.monotonic() - start, 1)


def fail(step: str, detail: str) -> int:
    RUN.mkdir(parents=True, exist_ok=True)
    msg = f"GATE FAILED at step: {step}\n\n{detail[-12000:]}\n"
    (RUN / "gate.txt").write_text(msg, encoding="utf-8")
    print(msg)
    return 1


def changed_paths() -> list[str]:
    out = sh(["git", "status", "--porcelain", "-uall"]).stdout
    paths = []
    for line in out.splitlines():
        p = line[3:].strip().strip('"')
        if " -> " in p:
            paths += p.split(" -> ")
        else:
            paths.append(p)
    return [p.replace("\\", "/") for p in paths]


MAX_FILE, MAX_GROWTH = 2000, 200


def code_lines(text: str) -> int:
    """Lines before the unit tests at the end of the file."""
    m = re.search(r"^#\[cfg\(test\)\]\s*(?:#\[[^\]]*\]\s*)*(?:pub(?:\([^)]*\))? )?mod \w+", text, re.M)
    return text[: m.start() if m else len(text)].count("\n")


def style_problem(paths: list[str]) -> str | None:
    """The size of changed Rust files; what was too large before may grow a little."""
    sizes = []
    for p in (p for p in paths if p.startswith("crates/") and p.endswith(".rs") and (ROOT / p).exists()):
        old = sh(["git", "show", f"HEAD:{p}"])
        before = code_lines(old.stdout) if old.returncode == 0 else 0
        now = code_lines((ROOT / p).read_text(encoding="utf-8", errors="replace"))
        if now > MAX_FILE and before <= MAX_FILE:
            sizes.append(f"{p}: {now:,} lines without tests (it had {before:,}); the limit is {MAX_FILE:,}")
        elif now > MAX_FILE and now - before > MAX_GROWTH:
            sizes.append(f"{p}: grew by {now - before} lines without tests; a file over {MAX_FILE:,} lines may grow by {MAX_GROWTH}")
    if sizes:
        return ("Files that are too large:\n" + "\n".join(sizes) + "\nPut the new code in a new module next to it (a second `impl` block of "
                "the same type can live in another file) and add the module to ARCHITECTURE.md.\n")
    return None


def unguarded_exports() -> list[str]:
    """C exports whose body does not go through ffi_guard!."""
    out = []
    for rs in (ROOT / CAPI_DIR).rglob("*.rs"):
        text = rs.read_text(encoding="utf-8", errors="replace")
        parts = re.split(r"#\[(?:unsafe\()?no_mangle\)?\]", text)[1:]
        for part in parts:
            m = re.match(r"\s*(?:#\[[^\]]*\]\s*)*pub\s+(?:unsafe\s+)?extern\s+\"C\"\s+fn\s+(\w+)[^{]*\{(?:\s|//[^\n]*)*(ffi_guard!)?", part)
            if m and not m.group(2):
                out.append(f"{rs.relative_to(ROOT).as_posix()}: {m.group(1)}")
    return out


def capi_import_problem(text: str, exslt: bool = False) -> str | None:
    """Why the C imports in a safexslt-capi source file are not allowed, or None if they are fine."""
    text = re.sub(r"/\*.*?\*/|//[^\n]*", " ", text, flags=re.S)
    names = re.findall(r"link_name\s*=\s*\"([^\"]*)\"", text)
    for m in re.finditer(r"\bextern\s*(?:\"[^\"]*\"\s*)?\{", text):
        depth, end = 1, m.end()
        while end < len(text) and depth:
            depth += {"{": 1, "}": -1}.get(text[end], 0)
            end += 1
        block = text[m.end() : end]
        if "$" in block or re.search(r"\w!\s*[({\[]", block):
            return "C imports must be written out, not generated by a macro"
        names += re.findall(r"\b(?:fn|static(?:\s+mut)?)\s+(?:r#)?(\w+)", block)
    for n in names:
        if exslt and re.fullmatch(r"_{0,2}(xslt|safexslt)\w*", n):
            continue
        if not CAPI_IMPORT_OK.fullmatch(n):
            return f"'{n}' -> safexslt-capi may import libxml2 functions only (xml*/html*)"
        if CAPI_IMPORT_BANNED.fullmatch(n):
            return f"'{n}' -> safexslt must do this itself (XPath, parsing and serializing), not call libxml2 for it"
    return None


def count_passed_tests(output: str) -> int:
    return sum(int(m) for m in re.findall(r"test result: ok\. (\d+) passed", output))


class Behind(threading.Thread):
    """A part of the gate that runs next to the steps after it. result() waits for it; a crash in it fails the gate."""

    def __init__(self, work) -> None:
        super().__init__(daemon=True)
        self.work, self.value, self.error = work, None, None
        self.start()

    def run(self) -> None:
        try:
            self.value = self.work()
        except BaseException as e:
            self.error = e

    def result(self):
        self.join()
        if self.error:
            raise self.error
        return self.value


def linux_leg() -> str | None:
    """Run the Linux half of the gate. Returns the failure text, or None when it passed."""
    cand = RUN / "linux" / "baseline-linux.candidate.json"
    hosts = RUN / "linux" / "baseline-hosts.candidate.json"
    cand.unlink(missing_ok=True)
    hosts.unlink(missing_ok=True)
    try:
        r = timed("linux (all)", ["wsl", "-d", WSL_DISTRO, "--", "bash", "harness/linux/run.sh", "gate-linux"], timeout=2400,
               env={**os.environ, "WSL_UTF8": "1"})
    except FileNotFoundError:
        return "wsl.exe not found. The Linux leg needs WSL with Ubuntu-24.04 (harness/linux/setup.sh)."
    except subprocess.TimeoutExpired:
        return "the Linux leg did not finish in 40 minutes (probably an endless loop)"
    if r.returncode:
        return r.stdout + r.stderr
    if not cand.exists() or not hosts.exists():
        return "the Linux leg wrote no baseline candidate\n" + r.stdout + r.stderr
    print(r.stdout.strip())
    return None


def main() -> int:
    start = time.monotonic()
    behind: dict[str, Behind] = {}
    try:
        code = checks(behind)
    finally:
        for b in behind.values():  # nothing may still build or write reports when the next gate starts
            b.join()
    if code and "linux" in behind and (problem := behind["linux"].value) and "at step: linux\n" not in (RUN / "gate.txt").read_text(encoding="utf-8"):
        text = f"\nThe Linux half failed as well:\n{problem[-4000:]}\n"
        with (RUN / "gate.txt").open("a", encoding="utf-8") as f:
            f.write(text)
        print(text)
    TIMES["total"] = round(time.monotonic() - start, 1)
    RUN.mkdir(parents=True, exist_ok=True)
    (RUN / "gate-times.json").write_text(json.dumps(TIMES, indent=1), encoding="utf-8")
    print("seconds: " + ", ".join(f"{k} {v:g}" for k, v in TIMES.items()))
    return code


def checks(behind: dict[str, Behind]) -> int:
    if (n := threads()) < (os.cpu_count() or 1):  # a game is running
        os.environ.update(CARGO_BUILD_JOBS=str(n), RUST_TEST_THREADS=str(n))
    base = json.loads(BASELINE.read_text(encoding="utf-8")) if BASELINE.exists() else {"passing": [], "unit_tests": 0}

    # 1. size of the files
    if (problem := style_problem(changed_paths())) is not None:
        return fail("code style", problem)

    # 2. anti-cheat scan
    for rs in (ROOT / "crates").rglob("*.rs"):
        text = rs.read_text(encoding="utf-8", errors="replace")
        rel = rs.relative_to(ROOT).as_posix()
        in_capi = rel.startswith((CAPI_DIR, EXSLT_DIR))
        if in_capi and (problem := capi_import_problem(text, rel.startswith(EXSLT_DIR))):
            return fail("anti-cheat", f"{rs.relative_to(ROOT)}: {problem}")
        for rx, why in FORBIDDEN_SRC:
            if in_capi and rx is FFI_IMPORT:
                continue
            m = rx.search(text)
            if m:
                return fail("anti-cheat", f"{rs.relative_to(ROOT)}: '{m.group(0)}' -> {why}")
    for toml in [ROOT / "Cargo.toml", *(ROOT / "crates").rglob("Cargo.toml")]:
        name = toml.relative_to(ROOT).as_posix()
        if not name.startswith(CAPI_DIR) and re.search(r"dependencies\.\"?safexslt-capi|safexslt-capi\"?\s*[.=]|package\s*=\s*\"safexslt-capi\"", toml.read_text(encoding="utf-8")):
            return fail("anti-cheat", f"{name}: no other crate may depend on safexslt-capi (it is the only one that may call C)")
    # Every C export must turn panics into errors.
    if bare := unguarded_exports():
        return fail("panic guard", f"{len(bare)} C exports don't start with ffi_guard!:\n" + "\n".join(bare[:60]))
    lock = ROOT / "Cargo.lock"
    if lock.exists() and (m := FORBIDDEN_CRATES.search(lock.read_text(encoding="utf-8"))):
        return fail("anti-cheat", f"Cargo.lock: {m.group(0)} -> binding to C libxml2/libxslt is not allowed")

    # 3. rust hygiene + tests
    r = timed("fmt", ["cargo", "fmt", "--all"])
    if r.returncode:
        return fail("cargo fmt", r.stdout + r.stderr)
    # From here on nothing changes the source files any more, so what doesn't need the other steps runs next to them.
    # (Cargo locks the debug and the release folder separately.)
    behind["linux"] = Behind(linux_leg)
    exslt = ["-p", "safexslt-exslt-capi"] if (ROOT / EXSLT_DIR).is_dir() else []
    behind["release"] = Behind(lambda: timed("release build", ["cargo", "build", "--release", "-p", "sxsltproc", "-p", "safexslt-capi", *exslt], timeout=1800))
    r = timed("clippy", ["cargo", "clippy", "--workspace", "--all-targets", "--", "-D", "warnings"])
    if r.returncode:
        return fail("cargo clippy (warnings are errors)", r.stdout + r.stderr)
    # The C library's tests need the real libxml2.dll at run time.
    env = {**os.environ, "PATH": f"{ROOT / 'third_party' / 'capi' / 'bin'}{os.pathsep}{os.environ['PATH']}"}
    r = timed("unit tests", ["cargo", "test", "--workspace"], timeout=1800, env=env)
    if r.returncode:
        return fail("cargo test", r.stdout + r.stderr)
    unit = count_passed_tests(r.stdout + r.stderr)
    if unit < base.get("unit_tests", 0):
        return fail("unit-test count", f"passed unit tests dropped from {base['unit_tests']} to {unit}. Deleting or disabling tests is not allowed.")

    # 4. build + differential test
    r = behind["release"].result()
    if r.returncode:
        return fail("cargo build --release", r.stdout + r.stderr)
    r = timed("C programs", [sys.executable, str(ROOT / "harness" / "capi" / "build.py")], timeout=3600)
    if r.returncode:
        return fail("C API test programs (a problem of the harness, not of your change)", r.stdout + r.stderr)
    r = timed("difftest", [sys.executable, str(ROOT / "harness" / "difftest.py")], timeout=3600)
    if r.returncode:
        return fail("difftest", r.stdout + r.stderr)
    res = json.loads((RUN / "difftest.json").read_text(encoding="utf-8"))

    # 5. ratchet
    now = set(res["passing"])
    regressions = sorted(set(base.get("passing", [])) - now)
    if regressions:
        return fail("regression", "These cases passed before and now fail (see reports/run/failures/):\n" + "\n".join(regressions[:100]))

    # 5a. the fixed mode: the original's answers, except where tests/fixed says otherwise
    if res["fixed_wrong"]:
        return fail("fixed mode", "These cases give a wrong answer with --fixed (see reports/run/failures/fixed__*.txt; the rules are at the top of harness/difftest.py):\n" + "\n".join(res["fixed_wrong"][:100]))

    # 6. the same on Linux
    if (problem := behind["linux"].result()) is not None:
        return fail("linux", problem)

    gained = sorted(now - set(base.get("passing", [])))
    summary = f"GATE PASSED. difftest {res['pass']}/{res['total']} (+{len(gained)} new), unit tests {unit}\n"
    if gained:
        summary += "newly passing: " + ", ".join(gained[:50]) + "\n"
    RUN.mkdir(parents=True, exist_ok=True)
    (RUN / "gate.txt").write_text(summary + r.stdout, encoding="utf-8")
    print(summary + r.stdout)
    if True:
        (RUN / "baseline.candidate.json").write_text(json.dumps({"pass": res["pass"], "total": res["total"], "unit_tests": unit,
                                        "by_suite": res["by_suite"], "passing": res["passing"]}, indent=1),
                            encoding="utf-8")
    return 0


if __name__ == "__main__":
    sys.exit(main())
