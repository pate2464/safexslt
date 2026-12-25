"""Probe the judge's JIS X 0201 ROMAN set (the ISO-2022-JP `ESC ( J` road).

The X 0201 table serves TWO callers: EUC-JP (`0x8E` + trail, covered by
gen_probe.py for trails 0xA1-0xFF) and the ISO-2022-JP Roman set, which calls
the same lookup with the bare bytes 0x21-0x7E (iso2022jp.rs). RFC 1468 says
the Roman set "is identical to ASCII except for backslash ... replaced by the
Yen sign, and the tilde is replaced by overline" — this probe confirms the
judge maps ALL 94 bytes that way, so the new table needs no glibc-derived
values for the range.

One resource: `<?xml encoding="ISO-2022-JP"?>` + `<doc><p><![CDATA[` +
ESC ( J + the 94 bytes 0x21-0x7E + `]]></p><tail/></doc>`. CDATA is REQUIRED:
the decoded text contains '<' (byte 0x3C) and '&' (byte 0x26), which are
illegal raw in XML text — inside CDATA they are legal, and the CDATA content
is still a text node the stylesheet copies. Every byte decodes to exactly one
character (the 94 bytes are ascending, so no accidental `]]>` inside), the
output text is 94 characters in order (XML-escaped on output, unescaped here).
document() loads it; the tail sentinel proves the whole resource parsed.

Usage:
    uv run --project harness python .probe/jis/roman.py gen
    wsl -d Ubuntu-24.04 -- bash harness/linux/run.sh real -o .probe/jis/roman-out.xml .probe/jis/style.xsl .probe/jis/roman-input.xml
    uv run --project harness python .probe/jis/roman.py parse
"""
from __future__ import annotations

import json
import re
import sys
from pathlib import Path
from xml.sax.saxutils import unescape

HERE = Path(__file__).resolve().parent
REPO = HERE.parent.parent
EUCJP_RS = REPO / "crates" / "safexslt" / "src" / "parse" / "eucjp.rs"

BYTES = list(range(0x21, 0x7F))  # 0x21..=0x7E, the Roman-set range


def gen() -> int:
    uri = "file:///mnt/c/path/to/safexslt/.probe/jis/roman.xml"
    body = (
        b'<?xml version="1.0" encoding="ISO-2022-JP"?>\n<doc><p><![CDATA['
        b"\x1b(J" + bytes(BYTES) + b"]]></p><tail/></doc>"
    )
    (HERE / "roman.xml").write_bytes(body)
    (HERE / "roman-input.xml").write_text(
        f'<?xml version="1.0"?>\n<probes><probe i="0" uri="{uri}"/></probes>\n',
        newline="\n", encoding="utf-8",
    )
    print(f"roman probe: {len(BYTES)} bytes in one resource")
    return 0


def parse() -> int:
    text = (HERE / "roman-out.xml").read_text(encoding="utf-8")
    m = re.search(r'<r i="0"><t>(.*?)</t></r>', text, re.DOTALL)
    if not m:
        print("FAIL: no decoded text — the resource did not parse (fail marker?)")
        print(text[:200])
        return 1
    body = unescape(m.group(1))
    if len(body) != len(BYTES):
        print(f"ANOMALY: {len(body)} characters, expected {len(BYTES)}")
        return 1
    mapping = {b: ord(c) for b, c in zip(BYTES, body)}

    # Cross-check against the OLD table (for the check ONLY).
    src = EUCJP_RS.read_text(encoding="utf-8")
    mm = re.search(r"const X0201_TO_UCS: \[u16; 256\] = \[(.*?)\];", src, re.DOTALL)
    old = [int(x, 16) for x in re.findall(r"0x[0-9A-Fa-f]+", mm.group(1))]
    diffs = []
    for b in BYTES:
        want = old[b] or None
        got = mapping[b] or None
        if want != got:
            diffs.append(f"0x{b:02X}: old={want!r} probe={got!r}")
    # RFC 1468 expectation: identity except 0x5C -> U+00A5, 0x7E -> U+203E.
    rfc = {b: b for b in BYTES}
    rfc[0x5C] = 0x00A5
    rfc[0x7E] = 0x203E
    rfc_diffs = [f"0x{b:02X}: rfc1468={v:#06x} probe={mapping[b]:#06x}"
                 for b, v in rfc.items() if v != mapping[b]]

    out = {
        "meta": {
            "date": "2026-12-21",
            "judge": "/opt/judge/bin/xsltproc via harness/linux/run.sh real",
            "road": "ISO-2022-JP resource, ESC ( J (Roman set), bytes 0x21-0x7E",
            "rfc": "RFC 1468: Roman set = ASCII except 5C->Yen sign, 7E->overline",
        },
        "mapping": {f"{b:02x}": cp for b, cp in mapping.items()},
    }
    (HERE / "roman.json").write_text(json.dumps(out, indent=1), newline="\n", encoding="utf-8")
    lines = [
        f"roman probe: {len(mapping)} bytes mapped",
        f"differences old-vs-probe: {len(diffs)}",
        *[f"  {d}" for d in diffs[:20]],
        f"differences RFC1468-vs-probe: {len(rfc_diffs)}",
        *[f"  {d}" for d in rfc_diffs[:20]],
    ]
    (HERE / "roman-crosscheck.txt").write_text("\n".join(lines) + "\n", newline="\n", encoding="utf-8")
    print("\n".join(lines))
    if diffs or rfc_diffs:
        print("ROMAN CROSS-CHECK FAILED")
        return 1
    print("roman cross-check clean: judge == old table == RFC 1468")
    return 0


if __name__ == "__main__":
    sys.exit({"gen": gen, "parse": parse}[sys.argv[1]]())