"""Generate the judge probe for the EUC-JP decode mapping (licence rebuild).

WHY: the JIS X 0201/0208/0212 tables in `crates/safexslt/src/parse/eucjp.rs`
were generated from glibc iconvdata and may not stay in the repository. This
script rebuilds the SAME information by black-box probing the Linux judge
(/opt/judge/bin/xsltproc, libxslt 1.1.45 + libxml2 2.11.9 + glibc iconv):
every syntactically reachable EUC-JP sequence, one tiny resource per
sequence, loaded through XSLT document().

Probe shape (per sequence B):
    files/pNNNNNN.xml  =  '<?xml version="1.0" encoding="EUC-JP"?>\n<doc><p>B</p><tail/></doc>'
One root element only (two roots = "Extra content at the end", probed). The
judge decodes B through its iconv. If B maps, <p> holds the decoded code point
and <tail/> parses; the stylesheet copies the text into <r i="N"><t>. If B is
an unmapped cell or otherwise EILSEQ, the parse halts before <tail/>:
document() then yields NULL (empty node-set) or a prefix document — either way
the stylesheet emits <r i="N" fail="1"/> (functions.c:118-188 out_fragment
pushes an empty node-set when the load fails).

Sequences probed — the reachable space pinned by the decode geometry:
    X0208: lead 0xA1..0xFE × trail 0xA1..0xFE                    8836
    X0201: 0x8E + trail 0xA1..0xFF                                 95
    X0212: 0x8F + L2 0xA2..0xED + T3 0xA1..0xFE                  7144
    geom:  7 known-fail shapes (leads/trails outside the arms)      7
Total 16082 resources, chunked (default 4000 per chunk) so one judge
invocation per chunk via:
    wsl -d Ubuntu-24.04 -- bash harness/linux/run.sh real \
        --nowarning --output .probe/jis/out-cK.xml \
        .probe/jis/style.xsl .probe/jis/input-cK.xml

Usage:
    uv run --project harness python .probe/jis/gen_probe.py pilot
    uv run --project harness python .probe/jis/gen_probe.py full [--chunk 4000]
"""
from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent          # <repo>/.probe/jis
REPO = HERE.parent.parent                       # <repo>
FILES = HERE / "files"

# The judge runs with cwd=$src (the repo on the Windows tree, mounted at
# /mnt/c/...); document() URIs are absolute so nothing depends on cwd.
def linux_uri(rel: str) -> str:
    p = str(REPO).replace("\\", "/")
    drive, rest = p[0], p[2:]                   # C:/Users/... -> /mnt/c/Users/...
    return f"file:///mnt/{drive.lower()}{rest}/{rel}"


DECL = b'<?xml version="1.0" encoding="EUC-JP"?>\n'


def probe_resources(probes: list[dict]) -> None:
    """Write one tiny EUC-JP resource per probe sequence."""
    FILES.mkdir(exist_ok=True)
    for p in probes:
        seq = bytes.fromhex(p["seq"])
        body = DECL + b"<doc><p>" + seq + b"</p><tail/></doc>"
        (FILES / f"p{p['i']:06d}.xml").write_bytes(body)


STYLE = """<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:output method="xml" encoding="UTF-8" indent="no" omit-xml-declaration="yes"/>
  <xsl:template match="/">
    <results>
      <xsl:for-each select="//probe">
        <xsl:variable name="d" select="document(@uri)"/>
        <xsl:choose>
          <xsl:when test="$d//tail">
            <r i="{@i}"><t><xsl:copy-of select="$d//p/text()"/></t></r>
          </xsl:when>
          <xsl:otherwise><r i="{@i}" fail="1"/></xsl:otherwise>
        </xsl:choose>
      </xsl:for-each>
    </results>
  </xsl:template>
</xsl:stylesheet>
"""


def all_probes() -> list[dict]:
    """The full reachable probe list, in a fixed order (index = list pos)."""
    probes: list[dict] = []

    def add(kind: str, seq: bytes) -> None:
        probes.append({"i": len(probes), "kind": kind, "seq": seq.hex()})

    for lead in range(0xA1, 0xFF + 1):
        for trail in range(0xA1, 0xFE + 1):
            add("x0208", bytes([lead, trail]))
    for trail in range(0xA1, 0xFF + 1):
        add("x0201", bytes([0x8E, trail]))
    for l2 in range(0xA2, 0xED + 1):
        for t3 in range(0xA1, 0xFE + 1):
            add("x0212", bytes([0x8F, l2, t3]))
    # Geometry: shapes the decode walk rejects before any table lookup.
    for seq in (
        bytes([0xA0, 0xA1]),   # lead below 0xA1
        bytes([0xA1, 0xA0]),   # trail below 0xA1
        bytes([0x8E, 0xA0]),   # X0201 trail below 0xA1
        bytes([0x8F, 0xA1, 0xA1]),  # X0212 L2 below 0xA2
        bytes([0x8F, 0xEE, 0xA1]),  # X0212 L2 above 0xED
        bytes([0x8F, 0xB0, 0xFF]),  # X0212 T3 above 0xFE
        bytes([0xFF, 0xA1]),   # 0xFF lead
    ):
        add("geom", seq)
    return probes


PILOT = [
    ("x0208", bytes([0xA1, 0xA1]), 0x3000),  # U+3000 ideographic space (whitespace!)
    ("x0208", bytes([0xB4, 0xC1]), 0x6F22),  # kanji
    ("x0208", bytes([0xE9, 0xC9]), 0x4E55),  # U+4E55 (the old test's 0x4E55)
    ("x0208", bytes([0xA2, 0xAF]), None),    # empty cell
    ("x0201", bytes([0x8E, 0xA1]), 0xFF61),
    ("x0201", bytes([0x8E, 0xDF]), 0xFF9F),
    ("x0201", bytes([0x8E, 0xE0]), None),
    ("x0212", bytes([0x8F, 0xB0, 0xA1]), 0x4E02),
    ("x0212", bytes([0x8F, 0xA2, 0xC2]), 0x00A1),
    ("x0212", bytes([0x8F, 0xA1, 0xA1]), None),
    ("x0208", bytes([0xF5, 0xA1]), None),    # lead past the grid
    ("geom", bytes([0xA0, 0xA1]), None),
    ("geom", bytes([0xA1, 0xA0]), None),
    ("geom", bytes([0xFF, 0xA1]), None),
]


def write_inputs(probes: list[dict], chunk: int, prefix: str) -> list[Path]:
    """Write style.xsl + one input per chunk; return the input paths."""
    (HERE / "style.xsl").write_text(STYLE, newline="\n", encoding="utf-8")
    inputs = []
    for k in range((len(probes) + chunk - 1) // chunk):
        part = probes[k * chunk:(k + 1) * chunk]
        rows = "".join(
            '<probe i="{}" uri="{}"/>'.format(
                p["i"], linux_uri(f".probe/jis/files/p{p['i']:06d}.xml")
            )
            for p in part
        )
        path = HERE / f"{prefix}-c{k}.xml"
        path.write_text(
            '<?xml version="1.0"?>\n<probes>' + rows + "</probes>\n",
            newline="\n", encoding="utf-8",
        )
        inputs.append(path)
    return inputs


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("mode", choices=["pilot", "full"])
    ap.add_argument("--chunk", type=int, default=4000)
    args = ap.parse_args()

    if args.mode == "pilot":
        probes = [
            {"i": n, "kind": kind, "seq": seq.hex(), "expect": expect}
            for n, (kind, seq, expect) in enumerate(PILOT)
        ]
        probe_resources(probes)
        inputs = write_inputs(probes, 1000, "pilot-input")
        (HERE / "pilot-probes.json").write_text(
            json.dumps(probes, indent=1), newline="\n", encoding="utf-8"
        )
        print(f"pilot: {len(probes)} probes, {len(inputs)} input(s)")
        return 0

    probes = all_probes()
    probe_resources(probes)
    inputs = write_inputs(probes, args.chunk, "input")
    (HERE / "probes.json").write_text(
        json.dumps(probes), newline="\n", encoding="utf-8"
    )
    print(f"full: {len(probes)} probes, {len(inputs)} input(s) of <= {args.chunk}")
    return 0


if __name__ == "__main__":
    sys.exit(main())