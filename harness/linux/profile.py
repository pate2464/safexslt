"""Where a run of sxsltproc spends its time, next to the real xsltproc (Linux): run.sh profile [xsltproc args].

Without arguments: a DocBook article. Prints wall, user and system time, page faults and context switches of both programs, then,
if the tools are installed, the system calls of ours (strace) and its busiest functions (perf, else valgrind's callgrind).
"""

from __future__ import annotations

import os
import resource
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent.parent
REAL = Path(os.environ.get("JUDGE_PREFIX", "/opt/judge")) / "bin" / "xsltproc"
OURS = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target")) / "release" / "sxsltproc"
ARTICLE = ["--stringparam", "generate.consistent.ids", "1", str(ROOT / "third_party/corpus/docbook/html/docbook.xsl"),
           str(ROOT / "harness/corpus/docs/article.xml")]


def usage(program: Path, args: list[str], runs: int = 20) -> str:
    before, start = resource.getrusage(resource.RUSAGE_CHILDREN), time.perf_counter()
    for _ in range(runs):
        subprocess.run([str(program), *args], stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    wall, after = time.perf_counter() - start, resource.getrusage(resource.RUSAGE_CHILDREN)

    def per_run(name: str) -> float:
        return (getattr(after, name) - getattr(before, name)) / runs
    return (f"{program.name:10} wall {wall / runs * 1000:6.1f} ms  user {per_run('ru_utime') * 1000:6.1f}  system {per_run('ru_stime') * 1000:6.1f}  "
            f"page faults {per_run('ru_minflt'):7.0f}  switches {per_run('ru_nvcsw') + per_run('ru_nivcsw'):5.0f}  "
            f"memory {after.ru_maxrss // 1024} MB")


def main() -> int:
    args = sys.argv[1:] or ARTICLE
    for program in (OURS, REAL):  # the memory is the largest of all runs so far, and ours needs less
        print(usage(program, args))
    for program in (REAL, OURS):
        r = subprocess.run([str(program), "--timing", *args], stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True)
        print(program.name, "; ".join(line for line in r.stderr.splitlines() if " took " in line))
    quiet = {"stdin": subprocess.DEVNULL, "stdout": subprocess.DEVNULL, "timeout": 300}
    with tempfile.TemporaryDirectory() as tmp:
        out = Path(tmp) / "out"
        if shutil.which("strace"):
            subprocess.run(["strace", "-f", "-c", "-o", str(out), str(OURS), *args], stderr=subprocess.DEVNULL, **quiet)
            print("\n".join(out.read_text().splitlines()[:14]))
        if shutil.which("perf"):
            subprocess.run(["perf", "record", "-q", "-F", "5000", "-o", str(out), str(OURS), *args], stderr=subprocess.DEVNULL, **quiet)
            r = subprocess.run(["perf", "report", "--stdio", "--percent-limit", "0.7", "-i", str(out)], capture_output=True, text=True)
            print(r.stdout)
        elif shutil.which("valgrind"):
            subprocess.run(["valgrind", "--tool=callgrind", f"--callgrind-out-file={out}", str(OURS), *args], stderr=subprocess.DEVNULL, **quiet)
            r = subprocess.run(["callgrind_annotate", str(out)], capture_output=True, text=True)
            print("\n".join(line[:170] for line in r.stdout.splitlines()[:60]))
    return 0


if __name__ == "__main__":
    sys.exit(main())
