"""Speed through the C library: the real xsltproc on the real libxslt and on ours.

  uv run --project harness python harness/capi/speed.py [part of a name] [--runs 5] [--write reports/run/capi-speed.md]
  bash harness/linux/run.sh speed-capi [the same arguments]     # Linux

Cases: tests/cases/soak-*, the corpus stylesheets of harness/corpus/cases.json, and libxslt's XSLTMark. "whole run" is one
process: start, compile, transform, save. "transform" is xsltproc's own time for one of 20 or 100 transforms with one
compiled stylesheet (--timing --repeat). Each number is the best of --runs. Build ours first: cargo build --release --workspace.
"""

from __future__ import annotations

import argparse
import json
import re
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

import run

XSLTPROC = run.LIBS / "xsltproc.exe" if run.WINDOWS else run.REAL / "bin" / "xsltproc"
CORPUS_DOCS = run.ROOT / "harness" / "corpus"
MARK = run.CORPUS / "XSLTMark"


def cases(docs: Path) -> list[tuple[str, Path, list[str]]]:
    """Name, folder to run in, and the arguments. `docs` is a copy of our DocBook documents: some stylesheets write files there."""
    out = [(p.name, p, ["style.xsl", "input.xml"]) for p in sorted((run.ROOT / "tests" / "cases").glob("soak-*"))]
    for corpus, name, style, doc, *params in json.loads((CORPUS_DOCS / "cases.json").read_text(encoding="utf-8")):
        folder = run.ROOT / "third_party" / "corpus" / corpus
        if folder.is_dir():
            doc = (folder.parent / doc).as_posix() if "/" in doc else doc
            given = [x for k, v in [("generate.consistent.ids", "1"), *params] for x in ("--stringparam", k, v)]
            out.append((f"{corpus}/{name}", docs, [*given, (folder / style).as_posix(), doc]))
    for style in sorted(MARK.glob("*.xsl")):
        if (doc := style.with_suffix(".xml")).exists():
            out.append((f"XSLTMark/{style.stem}", MARK, [style.name, doc.name]))
    return out


def once(box: Path, folder: Path, args: list[str], *options: str) -> tuple[float, bytes, str]:
    # Windows finds the libraries next to the program, Linux and macOS by a variable.
    program, env = (box / XSLTPROC.name, run.ENV) if run.WINDOWS else (XSLTPROC, {**run.ENV, run.LIBRARY_PATH: str(box)})
    start = time.perf_counter()
    r = subprocess.run([str(program), "--nonet", *options, *args], cwd=folder, capture_output=True, env=env, stdin=subprocess.DEVNULL, timeout=600)
    return (time.perf_counter() - start) * 1000, r.stdout, r.stderr.decode("utf-8", "replace")


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("part", nargs="?", default="")
    ap.add_argument("--runs", type=int, default=5)
    ap.add_argument("--write", type=Path)
    a = ap.parse_args()
    rows = []
    with tempfile.TemporaryDirectory() as tmp:
        docs = Path(shutil.copytree(CORPUS_DOCS / "docs", Path(tmp) / "docs"))
        boxes = {}
        for side, xslt, exslt in (("real", run.LIBS / run.XSLT, run.LIBS / run.EXSLT), ("ours", run.OURS, run.OURS_EXSLT)):
            boxes[side] = box = Path(tmp) / side
            box.mkdir()
            if run.WINDOWS:
                shutil.copy(XSLTPROC, box)
            shutil.copy(run.LIBS / run.XML2, box)
            shutil.copy(xslt, box / run.XSLT)
            shutil.copy(exslt, box / run.EXSLT)
        for name, folder, args in cases(docs):
            if a.part not in name:
                continue
            whole, apply, out = {}, {}, {}
            # The total is in whole milliseconds: a second --repeat makes 100 transforms, which a quick one needs.
            many = [] if "/" in name and not name.startswith("XSLTMark/") else ["--repeat"]
            for _ in range(a.runs):
                for side, box in boxes.items():  # in turns, so that other work on the computer hits both
                    ms, out[side], _err = once(box, folder, args)
                    whole[side] = min(ms, whole.get(side, ms))
                    _, _, err = once(box, folder, args, "--timing", "--repeat", *many)
                    if m := re.search(r"Applying stylesheet (\d+) times took (\d+) ms", err):
                        apply[side] = min(int(m[2]) / int(m[1]), apply.get(side, 1e9))
            note = "" if out["real"] == out["ours"] else "output differs"
            rows.append((name, whole["real"], whole["ours"], apply.get("real"), apply.get("ours"), note))
            print(f"{name:42} whole {whole['real']:8.1f} {whole['ours']:8.1f}  transform {apply.get('real', 0):8.2f} {apply.get('ours', 0):8.2f}  {note}", flush=True)
    if a.write:
        def times(x: float | None, y: float | None) -> str:
            return f"{y / x:.1f}" if x and y else "-"

        def ms(x: float | None) -> str:
            return "-" if x is None else f"{x:.2f}" if x < 10 else f"{x:.0f}"
        table = [f"| {n} | {ms(wr)} | {ms(wo)} | {times(wr, wo)} | {ms(ar)} | {ms(ao)} | {times(ar, ao)} | {x} |" for n, wr, wo, ar, ao, x in rows]
        a.write.write_text("# Speed through the C library\n\nWritten by `harness/capi/speed.py`: xsltproc with the real libxslt and with ours, milliseconds, "
                           f"best of {a.runs}.\n\n| case | whole run, real | ours | times | one transform, real | ours | times | |\n|---|---|---|---|---|---|---|---|\n"
                           + "\n".join(table) + "\n", encoding="utf-8", newline="\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
