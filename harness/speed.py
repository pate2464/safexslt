"""Speed of the two programs: sxsltproc and the real xsltproc.

  uv run --project harness python harness/speed.py [part of a name] [--runs 5] [--write reports/run/speed.md]
  bash harness/linux/run.sh speed [the same arguments]     # Linux

Cases: the corpus stylesheets of harness/corpus/cases.json, libxslt's XSLTMark, tests/cases/soak-table, and a DocBook article
with 100 times as many sections. Each number is the best time of --runs whole processes in milliseconds: start, compile,
transform, write. The programs take turns, so that other work on the computer hits both. "times" is ours divided by the real
one: below 1 ours is faster. Close other programs before you trust the numbers. Build ours first: cargo build --release.
"""

from __future__ import annotations

import argparse
import math
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "harness" / "capi"))
import run  # noqa: E402
import speed as library  # noqa: E402

TARGET = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target"))
PROGRAMS = {"real": library.XSLTPROC, "ours": TARGET / "release" / f"sxsltproc{run.EXE}"}


def long_article(docs: Path) -> list[str]:
    """Write an article with every section of article.xml 100 times, and answer the arguments for it."""
    text = (docs / "article.xml").read_text(encoding="utf-8")
    start, end = text.index("<section"), text.rindex("</section>") + len("</section>")
    copies = [re.sub(r'(id|linkend)="([^"]*)"', rf'\1="\2-{i}"', text[start:end]) for i in range(100)]
    (docs / "long.xml").write_text(text[:start] + "\n".join(copies) + text[end:], encoding="utf-8")
    style = ROOT / "third_party" / "corpus" / "docbook" / "html" / "docbook.xsl"
    return ["--stringparam", "generate.consistent.ids", "1", style.as_posix(), "long.xml"]


def mean(rows: list[tuple[str, float, float]]) -> float:
    """The geometric mean of the ratios."""
    return math.exp(sum(math.log(ours / real) for _, real, ours in rows) / len(rows))


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("part", nargs="?", default="")
    ap.add_argument("--runs", type=int, default=5)
    ap.add_argument("--write", type=Path)
    a = ap.parse_args()
    rows, different = [], []
    with tempfile.TemporaryDirectory() as tmp:
        docs = Path(shutil.copytree(library.CORPUS_DOCS / "docs", Path(tmp) / "docs"))
        cases = [c for c in library.cases(docs) if not c[0].startswith("soak-") or c[0] == "soak-table"]
        cases.append(("docbook/html-long-article", docs, long_article(docs)))
        for name, folder, args in cases:
            if a.part not in name:
                continue
            best, out = dict.fromkeys(PROGRAMS, math.inf), {}
            for turn in range(a.runs):
                for side in sorted(PROGRAMS, reverse=turn % 2 == 0):
                    start = time.perf_counter()
                    r = subprocess.run([str(PROGRAMS[side]), "--nonet", *args], cwd=folder, capture_output=True, env=run.ENV,
                                       stdin=subprocess.DEVNULL, timeout=600)
                    best[side] = min(best[side], (time.perf_counter() - start) * 1000)
                    out[side] = r.stdout
            if out["real"] != out["ours"]:
                different.append(name)
            rows.append((name, best["real"], best["ours"]))
            print(f"{name:32} {best['real']:8.1f} {best['ours']:8.1f}  {best['ours'] / best['real']:.2f}", flush=True)
    if not rows:
        print("no such case")
        return 1
    summary = [f"{len(rows)} cases, geometric mean of the ratios: {mean(rows):.2f}"]
    if real_world := [r for r in rows if not r[0].startswith(("XSLTMark/", "soak-"))]:
        summary.append(f"{len(real_world)} of them with real-world stylesheets: {mean(real_world):.2f}")
    summary += [f"different output: {name}" for name in different]
    print("\n".join(summary))
    if a.write:
        table = [f"| {n} | {real:.1f} | {ours:.1f} | {ours / real:.2f} |" for n, real, ours in rows]
        a.write.write_text(f"# Speed\n\nWritten by `harness/speed.py`: whole runs, milliseconds, best of {a.runs}.\n\n" + "\n".join(f"- {s}" for s in summary)
                           + "\n\n| case | xsltproc | sxsltproc | times |\n|---|---|---|---|\n" + "\n".join(table) + "\n", encoding="utf-8", newline="\n")
    return 1 if different else 0


if __name__ == "__main__":
    sys.exit(main())
