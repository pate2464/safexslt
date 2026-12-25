"""Parse the judge-probe output and cross-check it against the old table.

Reads probes.json (the manifest gen_probe.py wrote) and out-cK.xml (one per
chunk, written by the judge through `run.sh real -o`), rebuilds the mapping
sequence -> code point (None = the judge cannot decode the sequence), and
compares every cell with the decode logic of the CURRENT glibc-derived table
in crates/safexslt/src/parse/eucjp.rs — which was verified end to end, so a
clean cross-check means the probe reproduces the judge exactly and the new
table can be generated from the probe data alone.

Outputs:
    mapping.json    the full mapping (16176 entries) + meta
    crosscheck.txt  old-vs-probe differences and sanity counts

Usage: uv run --project harness python .probe/jis/parse_out.py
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

R_OK = re.compile(r'<r i="(\d+)"><t>(.*?)</t></r>', re.DOTALL)
R_FAIL = re.compile(r'<r i="(\d+)" fail="1"/>')


def hex_array(src: str, name: str, count: int) -> list[int]:
    m = re.search(rf"const {name}: \[u16; {count}\] = \[(.*?)\];", src, re.DOTALL)
    assert m, f"{name} not found in eucjp.rs"
    vals = [int(x, 16) for x in re.findall(r"0x[0-9A-Fa-f]+", m.group(1))]
    assert len(vals) == count, f"{name}: {len(vals)} != {count}"
    return vals


def main() -> int:
    probes = json.loads((HERE / "probes.json").read_text(encoding="utf-8"))

    results: dict[int, int | None] = {}
    n_ok = n_fail = 0
    for path in sorted(HERE.glob("out-c*.xml")):
        text = path.read_text(encoding="utf-8")
        for m in R_FAIL.finditer(text):
            i = int(m.group(1))
            assert i not in results, f"probe {i} answered twice ({path.name})"
            results[i] = None
            n_fail += 1
        for m in R_OK.finditer(text):
            i = int(m.group(1))
            assert i not in results, f"probe {i} answered twice ({path.name})"
            body = unescape(m.group(2))
            if len(body) != 1:
                print(f"ANOMALY probe {i}: text {body!r} is not one character")
                results[i] = None
                continue
            results[i] = ord(body)
            n_ok += 1

    missing = [p["i"] for p in probes if p["i"] not in results]
    print(f"probes={len(probes)} mapped={n_ok} unmapped={n_fail} missing={len(missing)}")
    if missing:
        print(f"MISSING probe ids: {missing[:20]}{'...' if len(missing) > 20 else ''}")

    # ---- old table (for the cross-check ONLY — the new table comes from
    # the probe results, not from this file) ------------------------------
    src = EUCJP_RS.read_text(encoding="utf-8")
    x0208 = hex_array(src, "X0208_TO_UCS", 7808)
    x0212 = hex_array(src, "X0212_TO_UCS", 6082)
    x0201 = hex_array(src, "X0201_TO_UCS", 256)
    ranges = [
        tuple(int(x, 16) for x in t)
        for t in re.findall(
            r"\((0x[0-9A-Fa-f]+), (0x[0-9A-Fa-f]+), (0x[0-9A-Fa-f]+)\)",
            re.search(r"const X0212_TO_UCS_RANGES:.*?\];", src, re.DOTALL).group(0),
        )
    ]

    def old_x0208(lead: int, trail: int) -> int | None:
        if lead < 0xA1 or not 0xA1 <= trail <= 0xFE:
            return None
        idx = (lead - 0xA1) * 94 + (trail - 0xA1)
        if idx >= len(x0208):
            return None
        return x0208[idx] or None

    def old_x0212(l2: int, t3: int) -> int | None:
        if not 0xA2 <= l2 <= 0xED or not 0xA1 <= t3 <= 0xFE:
            return None
        idx = (l2 - 0xA1) * 94 + (t3 - 0xA1)
        for start, end, base in ranges:
            if start <= idx <= end:
                return x0212[base + idx - start] or None
        return None

    def old_x0201(trail: int) -> int | None:
        return x0201[trail] or None

    diffs: list[str] = []
    counts = {"x0208": 0, "x0201": 0, "x0212": 0, "geom": 0}
    bad_chars: list[str] = []
    for p in probes:
        seq = bytes.fromhex(p["seq"])
        kind = p["kind"]
        if kind == "x0208":
            old = old_x0208(seq[0], seq[1])
        elif kind == "x0201":
            old = old_x0201(seq[1])
        elif kind == "x0212":
            old = old_x0212(seq[1], seq[2])
        else:
            old = None  # geometry shapes: the old walk rejects them too
        new = results.get(p["i"])
        if new is None:
            counts[kind] = counts.get(kind, 0)  # unmapped: no count
        else:
            counts[kind] += 1
            if new < 0x20 or (0x7F <= new <= 0x9F) or new in (0x0085, 0x2028, 0x2029):
                bad_chars.append(f"probe {p['i']} {seq.hex()}: U+{new:04X} is not a legal XML char")
        if old != new:
            diffs.append(f"{kind} {seq.hex()}: old={old!r} probe={new!r}")

    out = {
        "meta": {
            "date": "2026-12-21",
            "judge": "/opt/judge/bin/xsltproc (libxslt 1.1.45 + libxml2 2.11.9) "
                     "on Ubuntu-24.04 via harness/linux/run.sh real",
            "probes": len(probes),
            "mapped": n_ok,
            "unmapped": n_fail,
            "scripts": ["gen_probe.py", "parse_out.py"],
            "method": "one tiny EUC-JP resource per sequence (<doc><p>BYTES</p>"
                      "<tail/></doc>, encoding declared EUC-JP), loaded through "
                      "XSLT document(); <tail/> present = the judge decoded the "
                      "sequence, its text = the code point; absent = unmapped/EILSEQ",
        },
        "probes": [
            {"i": p["i"], "kind": p["kind"], "seq": p["seq"], "cp": results.get(p["i"])}
            for p in probes
        ],
    }
    (HERE / "mapping.json").write_text(json.dumps(out, indent=1), newline="\n", encoding="utf-8")

    lines = [
        f"probes={len(probes)} mapped={n_ok} unmapped={n_fail} missing={len(missing)}",
        f"mapped per kind: {counts}",
        f"expected mapped: x0208=6879 x0212=6067 x0201=63 geom=0",
        f"differences old-vs-probe: {len(diffs)}",
        *[f"  {d}" for d in diffs[:50]],
        f"illegal-XML mapped chars: {len(bad_chars)}",
        *[f"  {b}" for b in bad_chars[:20]],
    ]
    (HERE / "crosscheck.txt").write_text("\n".join(lines) + "\n", newline="\n", encoding="utf-8")
    print("\n".join(lines[:4]))
    if diffs or bad_chars or missing:
        print("CROSS-CHECK FAILED — see crosscheck.txt")
        return 1
    print("cross-check clean: probe reproduces the old table exactly")
    return 0


if __name__ == "__main__":
    sys.exit(main())