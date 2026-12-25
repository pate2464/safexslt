"""Try the Windows package: test.py <zip> <folder with the real bin/, include/ and lib/>

Unpacks it into an empty folder, puts the real xsltproc.exe and libxml2.dll next to its DLLs, and
  1. transforms DocBook documents: the output must be what the real libraries give,
  2. compiles C programs with the package's headers and import libraries: same output as with the real DLLs,
  3. asks for two mistakes of the original, which the package named safexslt-fixed corrects.
Needs the test files of this repository (harness/) and the Visual Studio Build Tools.
"""

from __future__ import annotations

import os
import shutil
import subprocess
import sys
import tempfile
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[4]
DOCBOOK = ROOT / "third_party/corpus/docbook"
sys.path.insert(0, str(ROOT / "harness/capi"))
import build as tools  # noqa: E402  (finds the compiler)

PROGRAMS = ("basic", "exslt", "version", "context_fields")
# One question for each of the two libraries.
MISTAKE = """<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:d="http://exslt.org/dates-and-times">
<xsl:output method="text"/><xsl:template match="/"><xsl:value-of select="concat(format-number(1 div 0, '[0]'), ' ', d:add('2000-01-01T00:00:00', 'PT1S'))"/></xsl:template>
</xsl:stylesheet>"""
ANSWERS = {"exact": b"Infinity 2000-01-01T00:00:01Z", "fixed": b"[Infinity] 2000-01-01T00:00:01"}


def run(command: list[object], cwd: Path, **variables: str) -> tuple[int, bytes, bytes]:
    # Windows takes a DLL from PATH when it is not next to the program: only Windows itself is on it here.
    system = os.environ["SystemRoot"]
    env = {"SystemRoot": system, "PATH": rf"{system}\System32", "TEMP": str(cwd), "TMP": str(cwd), **variables}
    r = subprocess.run([str(c) for c in command], cwd=cwd, env=env, capture_output=True, timeout=300)
    return r.returncode, r.stdout, r.stderr


def main() -> int:
    archive, real = Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve()
    problems = []
    with tempfile.TemporaryDirectory() as temporary:
        top = Path(temporary)
        with zipfile.ZipFile(archive) as z:
            z.extractall(top)
        package = next(top.iterdir())
        ours, theirs = package / "bin", top / "real"
        shutil.copytree(real / "bin", theirs, ignore=shutil.ignore_patterns("*.pdb"))
        for file in ("xsltproc.exe", "libxml2.dll"):
            shutil.copy(real / "bin" / file, ours)

        for style in ("html/docbook.xsl", "fo/docbook.xsl", "xhtml/docbook.xsl"):
            for name in ("article", "book", "refentry"):
                document = ROOT / f"harness/corpus/docs/{name}.xml"
                command = ["--nonet", "--novalid", DOCBOOK / style, document]
                a, b = (run([d / "xsltproc.exe", *command], d) for d in (theirs, ours))
                same = a[:2] == b[:2] and a[0] == 0
                print(f"{'same' if same else 'DIFFERENT'}: {style} {document.name}, {len(a[1])} bytes")
                if not same:
                    problems.append(f"{style} {document.name}: exit {a[0]} and {b[0]}, {b[2][-300:]!r}")

        built_for = "fixed" if archive.name.startswith("safexslt-fixed-") else "exact"
        (top / "m.xsl").write_text(MISTAKE)
        for mode in ("", "exact", "fixed"):
            code, out, _ = run([ours / "xsltproc.exe", top / "m.xsl", top / "m.xsl"], ours, SAFEXSLT_MODE=mode)
            right = (code, out.strip()) == (0, ANSWERS[mode or built_for])
            print(f"{'right' if right else 'WRONG'}: SAFEXSLT_MODE={mode}")
            if not right:
                problems.append(f"SAFEXSLT_MODE={mode}: exit {code}, {out!r}")

        env = tools.vs_env()
        for name in PROGRAMS:
            source = ROOT / f"harness/capi/tests/{name}.c"
            tools.run(["cl", "/nologo", "/MD", "/W3", "/D_CRT_SECURE_NO_WARNINGS", "/D_CRT_NONSTDC_NO_WARNINGS", f"/I{package / 'include'}",
                       f"/I{real / 'include/libxml2'}", str(source), f"/Fe:{ours / name}.exe", f"/Fo:{top / name}.obj", "/link",
                       f"/LIBPATH:{package / 'lib'}", "libxslt.lib", "libexslt.lib", str(real / "lib/libxml2.lib")], env, top)
            shutil.copy(ours / f"{name}.exe", theirs)
            a, b = (run([d / f"{name}.exe"], d) for d in (theirs, ours))
            same = a[:2] == b[:2]
            print(f"{'same' if same else 'DIFFERENT'}: {name}.c, {len(a[1])} bytes")
            if not same:
                problems.append(f"{name}.c: exit {a[0]} and {b[0]}")
    print("\n".join(problems) or f"{archive.name} works")
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
