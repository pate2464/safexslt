"""Windows-oracle CP932-family OUTPUT probe.

The difftest sends every case whose encoding is not built into the Windows
judge's libxml2 to lxml (harness/difftest.py:174), so lxml IS the Windows
oracle for cp932/ms932/windows-31j — and it carries iconv (libxml2 2.11.9).

Shape: one stylesheet per chunk whose body is a run of code points as character
references separated by single SP bytes. SP is never a CP932/Shift_JIS trail
byte and never appears inside the `&#n;` fallback the serializer writes for a
code point the charmap lacks, so splitting the output on SP recovers exactly
one field per code point.
"""

import json
import pathlib
import sys

HERE = pathlib.Path(__file__).resolve().parent

TMPL = (
    '<?xml version="1.0"?>\n'
    '<xsl:stylesheet xmlns:xsl="http://www.w3.org/1999/XSL/Transform" version="1.0">\n'
    '  <xsl:output method="xml" encoding="%(enc)s" omit-xml-declaration="yes" indent="no"/>\n'
    '  <xsl:template match="/"><out>%(body)s</out></xsl:template>\n'
    "</xsl:stylesheet>\n"
)

# The serializer writes these as entities/charrefs of their own, and SP is the
# field separator, so they carry no information to read back.
SKIP = {0x09, 0x0A, 0x0D, 0x20, 0x26, 0x3C, 0x3E}


def valid_xml_bmp():
    out = []
    for cp in range(0x20, 0x10000):
        if cp in SKIP:
            continue
        if 0xD800 <= cp <= 0xDFFF or cp in (0xFFFE, 0xFFFF):
            continue
        out.append(cp)
    return out


def run_chunk(enc, cps):
    from lxml import etree

    body = " ".join("&#x{:X};".format(cp) for cp in cps)
    p = etree.XMLParser(
        resolve_entities=True, load_dtd=True, attribute_defaults=True, strip_cdata=True
    )
    xsl = etree.fromstring((TMPL % {"enc": enc, "body": body}).encode("utf-8"), p)
    t = etree.XSLT(xsl)
    out = bytes(t(etree.fromstring(b"<r/>", p)))
    if not out.startswith(b"<out>") or not out.endswith(b"</out>"):
        raise SystemExit("unexpected shape: " + out[:80].hex())
    fields = out[len(b"<out>") : -len(b"</out>")].split(b" ")
    if len(fields) != len(cps):
        raise SystemExit("field count {} != {}".format(len(fields), len(cps)))
    return {
        cp: (None if (f.startswith(b"&#") and f.endswith(b";")) else f.hex())
        for cp, f in zip(cps, fields)
    }


def main():
    enc = sys.argv[1]
    chunk = int(sys.argv[2]) if len(sys.argv) > 2 else 4000
    cps = valid_xml_bmp()
    result = {}
    for start in range(0, len(cps), chunk):
        result.update(run_chunk(enc, cps[start : start + chunk]))
    slug = "win-" + enc
    (HERE / (slug + ".json")).write_text(
        json.dumps({str(k): v for k, v in sorted(result.items())}, sort_keys=True),
        encoding="utf-8",
    )
    mapped = sum(1 for v in result.values() if v is not None)
    print("{}: probed {} mapped {}".format(slug, len(result), mapped))


if __name__ == "__main__":
    main()