"""Differential fuzzing: random XPath expressions and small stylesheets, sxsltproc vs the real xsltproc.

  python harness/fuzzdiff.py --seed 1 --count 400 [--jobs 6]

Deterministic: the same seed and count give the same cases. Each case bundles many XPath expressions in one stylesheet.
A difference (stdout, success/failure, crash or timeout on our side) is written to reports/run/fuzzdiff/<seed>-<n>/ as
style.xsl, input.xml and diff.txt, ready to copy into tests/cases. Exit code 1 when there are differences.
"""
from __future__ import annotations

import argparse
import concurrent.futures as cf
import os
import random
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import difftest as dt  # noqa: E402

OUT = dt.RUN_DIR / "fuzzdiff"
NAMES = ["a", "b", "c", "p:a", "p:d", "*", "p:*", "node()", "text()", "comment()", "processing-instruction()"]
AXES = ["child", "descendant", "descendant-or-self", "parent", "ancestor", "ancestor-or-self", "following", "preceding",
        "following-sibling", "preceding-sibling", "self"]
STRINGS = ["''", "'a'", "'abc'", "' x  y '", "'-1.5'", "'\u00e9\u4e2d'", "'1e3'", "'NaN'", "'0012'"]
NUMBERS = ["0", "1", "2", "-1", "0.5", "-0.5", "1.5", "2.5", "1000000", "123456789012", "0.000001", "1 div 0", "-1 div 0",
           "0 div 0", "-0", "3.14159265358979"]
PATTERNS = ["'0'", "'#,##0.00'", "'0.###'", "'00.0'", "'#'", "'0%'", "'#,##0;(#)'"]


class Gen:
    def __init__(self, r: random.Random):
        self.r = r

    def path(self, d: int) -> str:
        r = self.r
        steps = []
        for _ in range(r.randint(1, 3)):
            k = r.random()
            if k < 0.15:
                s = "@" + r.choice(["id", "n", "*", "p:q"])
            elif k < 0.25:
                s = r.choice([".", ".."])
            else:
                s = (r.choice(AXES) + "::" if r.random() < 0.5 else "") + r.choice(NAMES)
                if d > 0 and r.random() < 0.4:
                    s += f"[{r.choice([self.num, self.boolean])(d - 1)}]"
            steps.append(s)
        return r.choice(["", "", "/", "//", "/r/"]) + r.choice(["/", "/", "//"]).join(steps)

    def nodes(self, d: int) -> str:
        r = self.r
        if d > 0 and r.random() < 0.2:
            return f"({self.nodes(d - 1)} | {self.nodes(d - 1)})" + (f"[{self.num(d - 1)}]" if r.random() < 0.4 else "")
        return self.path(d)

    def num(self, d: int) -> str:
        r = self.r
        if d <= 0 or r.random() < 0.3:
            return r.choice([*NUMBERS, "position()", "last()"])
        return r.choice([
            lambda: f"({self.num(d - 1)} {r.choice(['+', '-', '*', 'div', 'mod'])} {self.num(d - 1)})",
            lambda: f"count({self.nodes(d - 1)})", lambda: f"sum({self.nodes(d - 1)})",
            lambda: f"{r.choice(['floor', 'ceiling', 'round', 'number'])}({self.num(d - 1)})",
            lambda: f"number({self.string(d - 1)})", lambda: f"string-length({self.string(d - 1)})",
            lambda: f"-{self.num(d - 1)}"])()

    def string(self, d: int) -> str:
        r = self.r
        if d <= 0 or r.random() < 0.25:
            return r.choice(STRINGS)
        s = lambda: self.string(d - 1)  # noqa: E731
        n = lambda: self.num(d - 1)  # noqa: E731
        return r.choice([
            lambda: f"concat({s()}, {s()})", lambda: f"string({r.choice([s, n, lambda: self.nodes(d - 1)])()})",
            lambda: f"substring({s()}, {n()})", lambda: f"substring({s()}, {n()}, {n()})",
            lambda: f"substring-before({s()}, {s()})", lambda: f"substring-after({s()}, {s()})",
            lambda: f"translate({s()}, {s()}, {s()})", lambda: f"normalize-space({s()})",
            lambda: f"{r.choice(['name', 'local-name', 'namespace-uri'])}({self.nodes(d - 1)})",
            lambda: f"format-number({n()}, {r.choice(PATTERNS)})"])()

    def boolean(self, d: int) -> str:
        r = self.r
        any_ = lambda: r.choice([self.num, self.string, self.nodes])(d - 1)  # noqa: E731
        if d <= 0:
            return r.choice(["true()", "false()"])
        return r.choice([
            lambda: f"({any_()} {r.choice(['=', '!=', '<', '<=', '>', '>='])} {any_()})",
            lambda: f"({self.boolean(d - 1)} {r.choice(['and', 'or'])} {self.boolean(d - 1)})",
            lambda: f"not({self.boolean(d - 1)})", lambda: f"boolean({any_()})",
            lambda: f"{r.choice(['starts-with', 'contains'])}({self.string(d - 1)}, {self.string(d - 1)})"])()

    def any(self, d: int) -> str:
        return self.r.choice([self.num, self.string, self.boolean, self.nodes])(d)

    def xml(self, d: int) -> str:
        r = self.r
        name = r.choice(["a", "b", "c", "p:a", "p:d"])
        attrs = "".join(f' {k}="{v}"' for k, v in (("id", r.randint(0, 9)), ("n", r.choice(["x", "", " 1 "])), ("p:q", "z")) if r.random() < 0.3)
        kids = [r.choice(["t", " 7 ", "-2.5", "\n", "<!--c-->", "<?pi d?>", "\u00e9&amp;"]) if d <= 0 or r.random() < 0.5
                else self.xml(d - 1) for _ in range(r.randint(0, 4))]
        return f"<{name}{attrs}>{''.join(kids)}</{name}>" if kids else f"<{name}{attrs}/>"

    def instr(self, d: int) -> str:
        r, e = self.r, esc
        body = lambda: self.instr(d - 1) if d > 0 else f"<xsl:value-of select=\"{e(self.string(1))}\"/>"  # noqa: E731
        return r.choice([
            lambda: f'<xsl:for-each select="{e(self.nodes(1))}"><xsl:sort select="{e(self.string(2))}"{r.choice(["", " order=" + chr(34) + "descending" + chr(34)])}/>{body()}</xsl:for-each>',
            lambda: f'<xsl:if test="{e(self.boolean(2))}">{body()}</xsl:if>',
            lambda: f'<xsl:choose><xsl:when test="{e(self.boolean(2))}">{body()}</xsl:when><xsl:otherwise>{body()}</xsl:otherwise></xsl:choose>',
            lambda: f'<xsl:copy-of select="{e(self.nodes(2))}"/>',
            lambda: f'<e x="{{{e(self.string(2))}}}">{body()}</e>',
            lambda: f'<xsl:number value="{e(self.num(1))}" format="{r.choice(["1", "01", "a", "A", "i", "I", "1.a"])}"/>',
            lambda: f'<xsl:apply-templates select="{e(self.nodes(1))}" mode="{r.choice(["m", "n"])}"/>'])()


def esc(s: str) -> str:
    return s.replace("&", "&amp;").replace("<", "&lt;").replace('"', "&quot;")


def build(seed: int, n: int) -> tuple[str, str]:
    g = Gen(random.Random(f"{seed}/{n}"))
    lines = [f'<v i="{i}"><xsl:value-of select="{esc(g.any(3))}"/></v>' for i in range(12)]
    if n % 2:
        lines = [f'<v i="{i}">{g.instr(2)}</v>' for i in range(5)]
    out = g.r.choice(["", '<xsl:output indent="yes"/>', '<xsl:output method="html"/>', '<xsl:output encoding="US-ASCII"/>'])
    style = ('<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:p="urn:p">' + out +
             '\n<xsl:template match="/"><out>\n<xsl:for-each select="r/*[1]">\n' + "\n".join(lines) + "\n</xsl:for-each></out></xsl:template>\n"
             f'<xsl:template match="{g.r.choice(["a", "b", "p:a", "*", "a/b", "*[2]"])}" mode="m"><m><xsl:apply-templates mode="n"/></m></xsl:template>\n'
             "</xsl:stylesheet>\n")
    xml = '<r xmlns:p="urn:p">' + "".join(g.xml(3) for _ in range(3)) + "</r>\n"
    return style, xml


def one(seed: int, n: int) -> tuple[int, str]:
    style, xml = build(seed, n)
    with tempfile.TemporaryDirectory(prefix="fuzzdiff-", ignore_cleanup_errors=True) as tmp:
        cwd = Path(tmp)
        (cwd / "style.xsl").write_text(style, encoding="utf-8", newline="\n")
        (cwd / "input.xml").write_text(xml, encoding="utf-8", newline="\n")
        c = dt.Case(f"fuzz/{seed}-{n}", "fuzz", cwd, "style.xsl", "input.xml")
        jc, jo, je = dt.run_cli(dt.XSLTPROC, c, cwd)
        oc, oo, oe = dt.run_cli(dt.EXE, c, cwd)
    if dt.WINDOWS:
        jo = jo.replace(b"\r\n", b"\n")
    if jc is None or jc < 0 or jc > 255:
        return n, "judge"  # the real one crashed or hung: nothing to compare with
    crashed = oc is None or oc < 0 or oc > 100
    if not crashed and (jc == 0) == (oc == 0) and (jc != 0 or jo == oo):
        return n, "same" if jc == 0 else "both-fail"
    d = OUT / f"{seed}-{n}"
    d.mkdir(parents=True, exist_ok=True)
    (d / "style.xsl").write_text(style, encoding="utf-8", newline="\n")
    (d / "input.xml").write_text(xml, encoding="utf-8", newline="\n")
    (d / "diff.txt").write_bytes(b"===== EXPECTED exit %s\n" % str(jc).encode() + jo + je[:2000] + b"\n===== ACTUAL exit %s\n" % str(oc).encode() + oo + oe[:2000])
    return n, "crash" if crashed else "diff"


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--seed", type=int, default=1)
    ap.add_argument("--count", type=int, default=400)
    ap.add_argument("--jobs", type=int, default=min(6, os.cpu_count() or 6))
    a = ap.parse_args()
    for old in OUT.glob(f"{a.seed}-*"):
        shutil.rmtree(old)
    with cf.ThreadPoolExecutor(a.jobs) as ex:
        res = list(ex.map(lambda n: one(a.seed, n), range(a.count)))
    tally: dict[str, int] = {}
    for _, k in res:
        tally[k] = tally.get(k, 0) + 1
    print(f"fuzzdiff seed {a.seed}: {tally}")
    bad = [n for n, k in res if k in ("diff", "crash")]
    if bad:
        print("differences in reports/run/fuzzdiff: " + " ".join(f"{a.seed}-{n}" for n in bad[:60]))
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
