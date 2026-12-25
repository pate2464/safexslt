"""CP932-family OUTPUT probe through a command-line xsltproc.

    uv run --project harness python .probe/cp932/p_cli.py <judge|ours> <enc> <chunk>

`judge` runs the real xsltproc on Linux (harness/linux/run.sh real, which syncs
the tree first); `ours` runs target/release/sxsltproc.

Shape: one stylesheet per chunk whose body is a run of code points as character
references separated by single SP bytes. SP is never a CP932/Shift_JIS trail
byte and never appears inside the `&#n;` the serializer writes for a code point
the charmap lacks, so splitting on SP recovers one field per code point.
"""

import json
import pathlib
import subprocess
import sys

HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parent.parent

TMPL = (
    '<?xml version="1.0"?>\n'
    '<xsl:stylesheet xmlns:xsl="http://www.w3.org/1999/XSL/Transform" version="1.0">\n'
    '  <xsl:output method="xml" encoding="%(enc)s" omit-xml-declaration="yes" indent="no"/>\n'
    '  <xsl:template match="/"><out>%(body)s</out></xsl:template>\n'
    "</xsl:stylesheet>\n"
)

SKIP = {0x09, 0x0A, 0x0D, 0x20, 0x26, 0x3C, 0x3E}


def valid_xml_bmp():
    return [
        cp
        for cp in range(0x20, 0x10000)
        if cp not in SKIP
        and not (0xD800 <= cp <= 0xDFFF)
        and cp not in (0xFFFE, 0xFFFF)
    ]


# Repo-relative: harness/linux/run.sh runs the judge with the repo as its cwd.
STYLE_REL = ".probe/cp932/chunk.xsl"
INPUT_REL = ".probe/cp932/chunk.xml"


def write_style(enc, cps):
    body = " ".join("&#x{:X};".format(cp) for cp in cps)
    (HERE / "chunk.xsl").write_text(TMPL % {"enc": enc, "body": body}, encoding="utf-8", newline="\n")
    (HERE / "chunk.xml").write_text("<r/>\n", encoding="utf-8", newline="\n")


def run(kind, enc):
    if kind == "judge":
        cmd = [
            "wsl", "-d", "Ubuntu-24.04", "--", "bash", "harness/linux/run.sh", "real",
            STYLE_REL, INPUT_REL,
        ]
    else:
        exe = ROOT / "target/release/sxsltproc.exe"
        cmd = [str(exe), STYLE_REL, INPUT_REL]
    r = subprocess.run(cmd, capture_output=True, timeout=900, cwd=str(ROOT))
    return r


def fields(out, n):
    if out.startswith(b"--- stdout"):
        end = out.find(b"\n--- stderr")
        if end < 0:
            return None
        out = out[len(b"--- stdout\n") : end]
    out = out.rstrip(b"\n")
    if not out.startswith(b"<out>") or not out.endswith(b"</out>"):
        return None
    f = out[len(b"<out>") : -len(b"</out>")].split(b" ")
    return f if len(f) == n else None


def main():
    kind = sys.argv[1]
    enc = sys.argv[2]
    chunk = int(sys.argv[3]) if len(sys.argv) > 3 else 16000
    cps = valid_xml_bmp()
    result = {}
    bad = 0
    for start in range(0, len(cps), chunk):
        part = cps[start : start + chunk]
        write_style(enc, part)
        r = run(kind, enc)
        f = fields(r.stdout, len(part))
        if f is None:
            bad += 1
            print("CHUNK FAIL", start, r.returncode, r.stderr[:200], file=sys.stderr)
            continue
        for cp, field in zip(part, f):
            result[cp] = (
                None if (field.startswith(b"&#") and field.endswith(b";")) else field.hex()
            )
        print("chunk", start, "ok", file=sys.stderr)
    slug = "{}-{}".format(kind, enc)
    (HERE / (slug + ".json")).write_text(
        json.dumps({str(k): v for k, v in sorted(result.items())}, sort_keys=True),
        encoding="utf-8",
    )
    mapped = sum(1 for v in result.values() if v is not None)
    print("{}: probed {} mapped {} bad-chunks {}".format(slug, len(result), mapped, bad))


if __name__ == "__main__":
    main()