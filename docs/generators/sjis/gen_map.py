"""Derive the Unicode -> Shift_JIS byte mapping the oracle actually produces.

The oracle (libxslt via lxml) transcodes the result through iconv. We feed it a
stylesheet whose body is a long run of characters separated by SP (0x20), with
`encoding="SHIFT_JIS"`. SP can never appear inside a multi-byte Shift_JIS
sequence (trail bytes are 0x40-0x7E and 0x80-0xFC), so splitting the output on
b" " recovers one field per character.

Characters that iconv cannot represent come back as `&#<cp>;` (libxml2's
transcode fallback), which is unambiguous: '&' (0x26) is below every trail byte.

Writes `.probe/sjis/map.json`: {codepoint: "hex bytes" or null}.
"""

import json
import pathlib
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parents[2]
HERE = ROOT / ".probe" / "sjis"

SNIPPET = r'''
import sys, json
from lxml import etree
xsl, xml, params = sys.argv[1], sys.argv[2], json.loads(sys.argv[3])
p = etree.XMLParser(resolve_entities=True, load_dtd=True, attribute_defaults=True, strip_cdata=True)
t = etree.XSLT(etree.parse(xsl, p))
res = t(etree.parse(xml, p))
sys.stdout.buffer.write(bytes(res))
'''

# Characters the serializer escapes (&, <, >) or that XML/text handling would
# mangle: their Shift_JIS form is the ASCII identity, so we do not need to probe.
SKIP = {0x26, 0x3C, 0x3E, 0x09, 0x0A, 0x0D, 0x20}

BATCH = 4000


def ranges():
    out = []
    for cp in range(0x20, 0x10000):
        if cp in SKIP or 0xD800 <= cp <= 0xDFFF or cp in (0xFFFE, 0xFFFF):
            continue
        out.append(cp)
    return out


def run_batch(cps):
    body = "&#x{:X};".join("") # placeholder replaced below
    refs = " ".join(f"&#x{cp:X};" for cp in cps)
    xsl = (
        '<?xml version="1.0"?>\n'
        '<xsl:stylesheet xmlns:xsl="http://www.w3.org/1999/XSL/Transform" version="1.0">\n'
        '  <xsl:output method="xml" encoding="SHIFT_JIS" omit-xml-declaration="yes" indent="no"/>\n'
        "  <xsl:template match=\"/\">\n"
        f"    <out>{refs}</out>\n"
        "  </xsl:template>\n"
        "</xsl:stylesheet>\n"
    )
    xsl_path = HERE / "batch.xsl"
    xml_path = HERE / "batch.xml"
    xsl_path.write_text(xsl, encoding="utf-8")
    xml_path.write_text("<r/>", encoding="utf-8")
    r = subprocess.run(
        [sys.executable, "-I", "-c", SNIPPET, str(xsl_path), str(xml_path), "[]"],
        capture_output=True,
    )
    if r.returncode != 0:
        print("FAIL", r.stderr.decode("utf-8", "replace")[:500], file=sys.stderr)
        return None
    return r.stdout


def main():
    cps = ranges()
    result = {}
    for start in range(0, len(cps), BATCH):
        chunk = cps[start : start + BATCH]
        out = run_batch(chunk)
        if out is None:
            continue
        fields = out.split(b" ")
        # The wrapper glues onto the first and last character; strip it.
        assert fields[0].startswith(b"<out>"), fields[:2]
        assert fields[-1].endswith(b"</out>"), fields[-3:]
        fields[0] = fields[0][len(b"<out>") :]
        fields[-1] = fields[-1][: -len(b"</out>")]
        mid = fields
        if len(mid) != len(chunk):
            print(
                f"batch {start}: {len(mid)} fields for {len(chunk)} chars", file=sys.stderr
            )
            continue
        for cp, field in zip(chunk, mid):
            if field.startswith(b"&#") and field.endswith(b";"):
                result[cp] = None
            else:
                result[cp] = field.hex()
        print(f"batch {start} done ({len(result)} mapped so far)", file=sys.stderr)
    (HERE / "map.json").write_text(json.dumps(result, sort_keys=True), encoding="utf-8")
    mapped = {k: v for k, v in result.items() if v}
    print(f"total {len(result)} probed, {len(mapped)} mapped")


if __name__ == "__main__":
    main()