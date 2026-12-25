"""Generate crates/safexslt/src/parse/iso_tables.rs from libxml2 2.11.9.

Extracts the 14 `xmlunicodetable_ISO8859_N[128]` arrays (byte 0x80+i -> code
point, 0 = undefined) from third_party/release-src/libxml2-2.11.9/encoding.c
(:2970-3694) and asserts their shape. The judge compiles them in exactly when
iconv is OFF (encoding.c:1373-1389) — probes c03/e08 prove it.

Usage: uv run --project harness python .probe/iso8859/gen_iso_tables.py
"""
import pathlib
import re
import sys

HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parent.parent
SRC = ROOT / "third_party" / "release-src" / "libxml2-2.11.9" / "encoding.c"
OUT = ROOT / "crates" / "safexslt" / "src" / "parse" / "iso_tables.rs"

# defaultHandlers (encoding.c:1375-1388): 2..=11 and 13..=16 — NO 12.
CHARSETS = [2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 14, 15, 16]

text = SRC.read_text(encoding="utf-8", errors="strict")

tables = {}
for n in CHARSETS:
    m = re.search(r"xmlunicodetable_ISO8859_%d\s*\[128\]\s*=\s*\{(.*?)\};" % n, text, re.S)
    if not m:
        sys.exit(f"FATAL: table xmlunicodetable_ISO8859_{n} not found")
    vals = [int(v, 16) for v in re.findall(r"0[xX][0-9a-fA-F]+", m.group(1))]
    if len(vals) != 128:
        sys.exit(f"FATAL: ISO-8859-{n} has {len(vals)} entries, expected 128")
    for i, v in enumerate(vals):
        if v == 0:
            continue  # undefined byte — reported below
        if 0xD800 <= v <= 0xDFFF or v >= 0x110000:
            sys.exit(f"FATAL: ISO-8859-{n} byte {0x80 + i:#04x} -> U+{v:04X} is not a scalar")
    tables[n] = vals

zeros = {n: [0x80 + i for i, v in enumerate(vals) if v == 0] for n, vals in tables.items()}
zeros = {n: z for n, z in zeros.items() if z}
mx = max(v for vals in tables.values() for v in vals)

lines = []
lines.append("//! GENERATED FILE — do not edit by hand.")
lines.append("//!")
lines.append("//! The ISO-8859-2..16 byte -> code point tables of libxml2 2.11.9's")
lines.append("//! `encoding.c` (`xmlunicodetable_ISO8859_N`, :2970-3694), extracted by")
lines.append("//! `.probe/iso8859/gen_iso_tables.py`. The judge's build compiles them")
lines.append("//! in exactly when iconv is OFF (encoding.c:1373-1389), which the probes")
lines.append("//! prove: c03 decodes ISO-8859-2 and c04 rejects windows-1252.")
lines.append("//!")
lines.append("//! Index `i` is the byte `0x80 + i`; `0` means the byte has NO code point")
lines.append("//! in that charset — `ISO8859xToUTF8` (encoding.c:2933-2937) fails there.")
lines.append("")
lines.append("/// The `xmlunicodetable_ISO8859_N` of one charset, or `None` when libxml2")
lines.append("/// has no table for it (N = 1, N = 12, or anything else).")
lines.append("pub fn unicodetable(n: u8) -> Option<&'static [u16; 128]> {")
lines.append("    match n {")
for n in CHARSETS:
    lines.append(f"        {n} => Some(&ISO8859_{n}),")
lines.append("        _ => None,")
lines.append("    }")
lines.append("}")
lines.append("")
for n in CHARSETS:
    lines.append(f"/// `xmlunicodetable_ISO8859_{n}` (encoding.c).")
    lines.append(f"const ISO8859_{n}: [u16; 128] = [")
    vals = tables[n]
    for start in range(0, 128, 12):
        row = ", ".join(f"0x{v:04X}" for v in vals[start:start + 12])
        lines.append(f"    {row},")
    lines.append("];")
    lines.append("")

OUT.write_text("\n".join(lines), encoding="utf-8", newline="\n")
print(f"wrote {OUT} ({len(lines)} lines)")
print(f"max code point: U+{mx:04X}")
if zeros:
    for n, z in zeros.items():
        print(f"UNDEFINED bytes in ISO-8859-{n}: " + ", ".join(f"{b:#04x}" for b in z))
else:
    print("no undefined (0) entries in any table — ISO8859xToUTF8's -1 road is unreachable")