"""Memory checkers on the C test programs and the real xsltproc: memcheck.py <asan|valgrind> <repo> [part of a name ...]

Runs inside the hosts image (harness/linux/run.sh asan | valgrind). Every program runs with the real libraries and with ours;
only what is reported for ours and not for the real one counts. Reports: /out/memcheck/<tool>/<side>/<case>/, summary in
/out/memcheck/<tool>.json. Exits 1 when ours has reports of its own.

asan: our libraries are built with AddressSanitizer (harness/linux/build-capi.sh <folder> asan) and gcc's runtime is preloaded.
hosts.py uses the same functions for `hosts --tool`.
"""
import concurrent.futures as cf
import json
import os
import re
import shutil
import subprocess
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

LIBS = {"real": "/opt/judge/lib", "ours": "/ours:/opt/judge/lib"}
# Frames that say nothing about where a problem comes from.
DULL = re.compile(r"^(__interceptor_|_*asan|_*lsan|operator |malloc$|calloc$|realloc$|free$|mem(cpy|move|set|cmp)|str\w+$|t_(malloc|free|realloc|strdup)$|__rust|__rdl|alloc::|core::)")
VALGRIND = ["valgrind", "-q", "--xml=yes", "--leak-check=full", "--show-leak-kinds=definite", "--errors-for-leak-kinds=definite", "--num-callers=30",
            "--child-silent-after-fork=yes"]


def setup(tool: str, logs: Path) -> tuple[dict[str, str], list[str]]:
    """Extra environment and a command prefix that make a program write its reports to `logs`."""
    logs.mkdir(parents=True, exist_ok=True)
    if tool == "asan":
        runtime = subprocess.run(["gcc", "-print-file-name=libasan.so"], capture_output=True, text=True, check=True).stdout.strip()
        # Leaks: PHP and Python keep memory until they end, so hosts.py switches leak reports off.
        return {"LD_PRELOAD": os.path.realpath(runtime), "ASAN_OPTIONS": f"log_path={logs}/r:detect_leaks=1:detect_odr_violation=0:allocator_may_return_null=1"}, []
    if tool == "valgrind":
        return {}, [*VALGRIND, f"--xml-file={logs}/r.%p"]
    return {}, []


def reports(tool: str, logs: Path) -> set[str]:
    """The different problems in a log folder, as "kind in function"."""
    found = set()
    for f in sorted(logs.glob("r.*")):
        text = f.read_text(errors="replace")
        if tool == "asan":
            for block in re.split(r"\n(?==+\d+==ERROR|(?:Direct|Indirect) leak of)", "\n" + text):
                m = re.search(r"ERROR: (?:Address|Leak)Sanitizer: ([\w-]+)|(Direct) leak of", block)
                if m and m[1] != "detected":  # "detected memory leaks" is only the headline
                    names = re.findall(r"^\s+#\d+ \S+ in (\S+)", block, re.M)
                    found.add(f"{m[1] or 'leak'} in {next((n for n in names if not DULL.match(n)), '?')}")
            continue
        try:
            errors = ET.fromstring(text).iter("error")
        except ET.ParseError:  # the program was killed: Valgrind did not finish its file
            errors = [ET.fromstring(e) for e in re.findall(r"<error>.*?</error>", text, re.S)]
        for e in errors:
            names = [x.findtext("fn") or "?" for x in e.iter("frame")]
            found.add(f"{e.findtext('kind')} in {next((n for n in names if not DULL.match(n)), '?')}")
    return found


def cases(repo: Path, tool: str) -> list[tuple[str, list[str], Path]]:
    """(name, command, folder) of every program run."""
    programs = repo / "third_party" / "capi" / "tests"
    modules = {"exslt_reg": ["none", "common", "crypto", "math", "sets", "func", "str", "date", "saxon", "dyn"], "exslt_xpctxt": ["math", "sets", "str", "date"]}
    res = []
    for c in sorted((repo / "harness" / "capi" / "tests").glob("*.c")):
        for args in [[m] for m in modules.get(c.stem, [])] or [[]]:
            res.append(("-".join([c.stem, *args]), [str(programs / c.stem), *args], Path()))
    corpus = repo / "third_party" / "libxslt" / "tests"
    for suite in ("general", "keys", "documents", "exslt/common", "exslt/strings"):
        files = [x for x in sorted((corpus / suite).glob("*.xsl")) if x.with_suffix(".xml").exists()]
        # Valgrind is 30 times slower, so it gets every sixth file.
        for x in files[:: 6 if tool == "valgrind" else 1]:
            res.append((f"xsltproc-{suite.replace('/', '-')}-{x.stem}", ["/opt/judge/bin/xsltproc", x.name, x.with_suffix('.xml').name], x.parent))
    return res


def main() -> int:
    tool, repo, wanted = sys.argv[1], Path(sys.argv[2]), sys.argv[3:]
    base = Path("/out/memcheck") / tool
    shutil.rmtree(base, ignore_errors=True)

    def one(side: str, name: str, cmd: list[str], cwd: Path) -> tuple[str, str, set[str], str]:
        logs = base / side / name
        env, prefix = setup(tool, logs)
        if name == "host_corners" and "ASAN_OPTIONS" in env:
            # It has a recursion without end. Our guard against it measures the stack with the address of a variable, which
            # this check moves to the heap.
            env["ASAN_OPTIONS"] += ":detect_stack_use_after_return=0"
        if cwd == Path():
            cwd = Path("/tmp/work") / side / name
            cwd.mkdir(parents=True, exist_ok=True)
        try:
            r = subprocess.run([*prefix, *cmd], cwd=cwd, env={**os.environ, **env, "LD_LIBRARY_PATH": LIBS[side]}, capture_output=True, timeout=240)
            end = f"exit {r.returncode}"
            if r.returncode == 127:
                sys.exit(f"{name} ({side}) did not start:\n{r.stderr.decode(errors='replace')}")
        except subprocess.TimeoutExpired:
            end = "timeout"
        return side, name, reports(tool, logs), end

    todo = [c for c in cases(repo, tool) if not wanted or any(w in c[0] for w in wanted)]
    if not todo:
        sys.exit("no program has such a name")
    got: dict[str, dict[str, tuple[set[str], str]]] = {}
    with cf.ThreadPoolExecutor(int(os.environ.get("JOBS", "6"))) as ex:
        for f in [ex.submit(one, side, *c) for c in todo for side in LIBS]:
            side, name, found, end = f.result()
            got.setdefault(name, {})[side] = (found, end)
    summary, bad = {}, 0
    for name, sides in got.items():
        new = sorted(sides["ours"][0] - sides["real"][0])
        ends = {s: v[1] for s, v in sides.items()}
        summary[name] = {"only_ours": new, "both_or_real": sorted(sides["real"][0]), "end": ends}
        timeout = ends["ours"] == "timeout" and ends["real"] != "timeout"
        if new or timeout:
            bad += 1
            print(f"{name}: {'; '.join(new) or 'TIMEOUT'}")
    base.with_suffix(".json").write_text(json.dumps(summary, indent=1))
    print(f"{tool}: {len(got) - bad}/{len(got)} programs without a report of our own; details in memcheck/{tool}/ours/<program>/")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
