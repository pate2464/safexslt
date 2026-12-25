"""Generate crates/safexslt/src/parse/jis_tables.rs from the judge probe data.

WHY: the JIS X 0201/0208/0212 tables in `crates/safexslt/src/parse/eucjp.rs`
were generated from glibc iconvdata and may not stay in the repository (the
licence rebuild). This script rebuilds them from the BLACK-BOX judge probe
recorded in `.probe/jis/mapping.json` (16176 EUC-JP sequences) and
`.probe/jis/roman.json` (the 94 Roman-set bytes) — no glibc source is read and
no permissive table is used.

The script also re-runs the round-trip proof at generation time: every probe
sequence is looked up in the NEW tables and compared with the judge's recorded
answer AND with the old glibc-derived table (parsed out of eucjp.rs before it
is deleted). Zero differences on all 16176 + 94 entries means the new tables
reproduce the judge exactly.

Usage: uv run --project harness python .probe/jis/gen_table.py
"""
from __future__ import annotations

import json
import re
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent          # <repo>/.probe/jis
REPO = HERE.parent.parent                       # <repo>
OLD_RS = REPO / "crates" / "safexslt" / "src" / "parse" / "eucjp.rs"
NEW_RS = REPO / "crates" / "safexslt" / "src" / "parse" / "jis_tables.rs"

X0208_N = 94 * 94        # leads 0xA1..=0xFE x trails 0xA1..=0xFE
X0212_N = 76 * 94        # leads 0xA2..=0xED x trails 0xA1..=0xFE


def hex_array(src: str, name: str, count: int) -> list[int]:
    m = re.search(rf"const {name}: \[u16; {count}\] = \[(.*?)\];", src, re.DOTALL)
    assert m, f"{name} not found in {OLD_RS.name}"
    vals = [int(x, 16) for x in re.findall(r"0x[0-9A-Fa-f]+", m.group(1))]
    assert len(vals) == count, f"{name}: {len(vals)} != {count}"
    return vals


def load_old_tables() -> tuple[list[int], list[tuple[int, int, int]], list[int], list[int]] | None:
    if not OLD_RS.exists():
        # The old glibc-derived table is deleted once the rebuild lands; its
        # cross-check already ran clean (gen-crosscheck.txt, 0 differences).
        return None
    src = OLD_RS.read_text(encoding="utf-8")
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
    return x0208, ranges, x0201, x0212


def old_x0208(x0208: list[int], lead: int, trail: int) -> int | None:
    if lead < 0xA1 or not 0xA1 <= trail <= 0xFE:
        return None
    idx = (lead - 0xA1) * 94 + (trail - 0xA1)
    if idx >= len(x0208):
        return None
    return x0208[idx] or None


def old_x0212(ranges: list[tuple[int, int, int]], x0212: list[int], l2: int, t3: int) -> int | None:
    if not 0xA2 <= l2 <= 0xED or not 0xA1 <= t3 <= 0xFE:
        return None
    idx = (l2 - 0xA1) * 94 + (t3 - 0xA1)
    for start, end, base in ranges:
        if start <= idx <= end:
            return x0212[base + idx - start] or None
    return None


def old_x0201(x0201: list[int], trail: int) -> int | None:
    return x0201[trail] or None


def is_legal_xml_char(cp: int) -> bool:
    if cp < 0x20 or 0x7F <= cp <= 0x9F or cp in (0x0085, 0x2028, 0x2029):
        return False
    if 0xD800 <= cp <= 0xDFFF or cp > 0x10FFFF:
        return False
    return True


def fmt_array(name: str, typ: str, count: str, vals: list[int], per_line: int = 12) -> str:
    # static, not const: clippy's large_const_arrays rejects a const this size
    # (the same choice the EBCDIC tables makes).
    lines = [f"static {name}: [{typ}; {count}] = ["]
    for i in range(0, len(vals), per_line):
        chunk = ", ".join(f"0x{v:04X}" for v in vals[i : i + per_line])
        lines.append(f"    {chunk},")
    lines.append("];")
    return "\n".join(lines)


def main() -> int:
    mapping = json.loads((HERE / "mapping.json").read_text(encoding="utf-8"))
    roman = json.loads((HERE / "roman.json").read_text(encoding="utf-8"))
    old_tables = load_old_tables()
    have_old = old_tables is not None
    old08, old12r, old01, old12 = old_tables if have_old else ([], [], [], [])

    # ---- build the new tables from the judge data alone --------------------
    x0208 = [0] * X0208_N
    x0212 = [0] * X0212_N
    x0201 = [0] * 256

    # Pass 1: fill the tables from the judge data alone.
    counts = {"x0208": 0, "x0201": 0, "x0212": 0, "geom": 0}
    for p in mapping["probes"]:
        seq = bytes.fromhex(p["seq"])
        kind = p["kind"]
        cp = p["cp"]  # None = the judge cannot decode the sequence
        if cp is None:
            continue
        counts[kind] += 1
        if kind == "x0208":
            x0208[(seq[0] - 0xA1) * 94 + (seq[1] - 0xA1)] = cp
        elif kind == "x0201":
            x0201[seq[1]] = cp
        elif kind == "x0212":
            x0212[(seq[1] - 0xA2) * 94 + (seq[2] - 0xA1)] = cp

    # Pass 2: verify — new tables vs the judge's answer vs the old table.
    diffs: list[str] = []
    for p in mapping["probes"]:
        seq = bytes.fromhex(p["seq"])
        kind = p["kind"]
        cp = p["cp"]
        if kind == "x0208":
            lead, trail = seq[0], seq[1]
            if not (0xA1 <= lead <= 0xFE and 0xA1 <= trail <= 0xFE):
                new = None  # the decode walk's boundary, as the old code had it
            else:
                new = x0208[(lead - 0xA1) * 94 + (trail - 0xA1)] or None
            old = old_x0208(old08, lead, trail) if have_old else None
        elif kind == "x0201":
            trail = seq[1]
            new = x0201[trail] or None
            old = old_x0201(old01, trail) if have_old else None
        elif kind == "x0212":
            l2, t3 = seq[1], seq[2]
            if not (0xA2 <= l2 <= 0xED and 0xA1 <= t3 <= 0xFE):
                new = None
            else:
                new = x0212[(l2 - 0xA2) * 94 + (t3 - 0xA1)] or None
            old = old_x0212(old12r, old12, l2, t3) if have_old else None
        else:
            new = None  # geometry shapes: the decode walk rejects them too
            old = None
        if cp is not None and not is_legal_xml_char(cp):
            diffs.append(f"probe {p['i']} {seq.hex()}: U+{cp:04X} is not a legal XML char")
        if have_old and old != cp:
            diffs.append(f"{kind} {seq.hex()}: old={old!r} judge={cp!r}")
        if new != cp:
            diffs.append(f"{kind} {seq.hex()}: new={new!r} judge={cp!r}")

    # ---- the Roman set: judge, old table and RFC 1468 must all agree -------
    rfc_ok = True
    for b_hex, cp in roman["mapping"].items():
        b = int(b_hex, 16)
        assert 0x21 <= b <= 0x7E, f"roman byte {b_hex} outside 0x21-0x7E"
        rfc = 0x00A5 if b == 0x5C else 0x203E if b == 0x7E else b
        if rfc != cp:
            rfc_ok = False
            diffs.append(f"roman {b_hex}: RFC1468={rfc!r} judge={cp!r}")
        if have_old:
            old = old_x0201(old01, b)
            if old != cp:
                diffs.append(f"roman {b_hex}: old={old!r} judge={cp!r}")
        x0201[b] = cp  # fill from the judge data (pass 1 never sees these bytes)
        new = x0201[b] or None
        if new != cp:
            diffs.append(f"roman {b_hex}: new={new!r} judge={cp!r}")

    # ---- sanity: the claims the module header makes -------------------------
    mapped08 = sum(1 for v in x0208 if v)
    mapped12 = sum(1 for v in x0212 if v)
    mapped01 = sum(1 for v in x0201 if v)
    assert 0x4E02 not in x0208, "U+4E02 unexpectedly present in the X 0208 grid"
    assert all(0xA1 <= t <= 0xDF and 0xFF61 <= v <= 0xFF9F for t, v in
               ((i, x0201[i]) for i in range(0xA1, 0xE0) if x0201[i]))
    expected = {"x0208": 6879, "x0201": 63, "x0212": 6067, "geom": 0}
    assert counts == expected, f"mapped counts {counts} != {expected}"
    assert mapped01 == 94 + 63, f"X0201 nonzero cells {mapped01} != 94 roman + 63 katakana"

    lines = [
        f"probes={len(mapping['probes'])} mapped={sum(counts.values())} rfc_ok={rfc_ok}",
        f"mapped per kind: {counts}",
        f"new table nonzero cells: x0208={mapped08} x0212={mapped12} x0201={mapped01}",
        f"differences old/judge/new: {len(diffs)} (old table present: {have_old})",
        *[f"  {d}" for d in diffs[:50]],
    ]
    (HERE / "gen-crosscheck.txt").write_text("\n".join(lines) + "\n", newline="\n", encoding="utf-8")
    print("\n".join(lines[:4]))
    if diffs:
        print("GENERATION FAILED — see gen-crosscheck.txt")
        return 1

    # ---- emit the Rust file -------------------------------------------------
    doc08 = (
        "/// JIS X 0208 grid: index `(lead - 0xA1) * 94 + (trail - 0xA1)` -> code\n"
        "/// point, 0 = the cell holds no character (6879 of the 8836 cells mapped;\n"
        "/// the judge confirmed every unmapped cell fails the parse). The grid holds\n"
        "/// no U+4E02: 二 decodes only through the JIS X 0212 road.\n"
    )
    doc12 = (
        "/// JIS X 0212 grid: index `(lead - 0xA2) * 94 + (trail - 0xA1)` -> code\n"
        "/// point, 0 = the cell holds no character (6067 of the 7144 cells mapped;\n"
        "/// the judge confirmed every unmapped cell fails the parse).\n"
    )
    doc01 = (
        "/// JIS X 0201 table by byte: 0 = unmapped. Two roads fill it — the EUC-JP\n"
        "/// `0x8E` road (trail 0xA1-0xDF -> halfwidth katakana U+FF61-U+FF9F; 0xE0-0xFF\n"
        "/// unmapped, judge-probed) and the ISO-2022-JP Roman set (bytes 0x21-0x7E:\n"
        "/// identity except 0x5C -> U+00A5 and 0x7E -> U+203E, RFC 1468). The bytes no\n"
        "/// call site can pass (0x00-0x20, 0x7F-0xA0) hold zero placeholders.\n"
    )
    rs = HEADER + "\n" + doc08 + fmt_array("X0208_TO_UCS", "u16", str(X0208_N), x0208)
    rs += "\n\n" + doc12 + fmt_array("X0212_TO_UCS", "u16", str(X0212_N), x0212)
    rs += "\n\n" + doc01 + fmt_array("X0201_TO_UCS", "u16", "256", x0201)
    rs += "\n" + FUNCTIONS + TESTS
    NEW_RS.write_text(rs, newline="\n", encoding="utf-8")
    print(f"wrote {NEW_RS} ({len(rs.splitlines())} lines)")
    return 0


HEADER = '''//! JIS X 0201/0208/0212 decode tables (GENERATED — do not edit by hand).
//!
//! Regenerate with `.probe/jis/gen_table.py` from the probe-derived mappings in
//! `.probe/jis/mapping.json` and `.probe/jis/roman.json`, read off the real
//! libxslt by `.probe/jis/gen_probe.py` + `.probe/jis/parse_out.py` (the
//! EUC-JP sequences) and `.probe/jis/roman.py` (the Roman set): one tiny
//! EUC-JP resource per sequence (`<doc><p>BYTES</p><tail/></doc>`, encoding
//! declared EUC-JP) loaded through XSLT `document()` — `<tail/>` present means
//! the judge decoded the sequence and its text is the code point, absent means
//! an unmapped cell or EILSEQ. The Roman set rides an ISO-2022-JP resource in
//! the `ESC ( J` set: one CDATA carries all 94 bytes 0x21-0x7E and the decoded
//! text is read in order.
//!
//! Why these tables exist: the Linux judge's iconv decodes EUC-JP — and the JIS
//! character sets inside ISO-2022-JP — through the JIS X 0201/0208/0212
//! mappings; [`crate::parse::decode`]'s EUC-JP walk and the ISO-2022-JP state
//! machine in [`crate::parse::iso2022jp`] look up these tables. Every mapped
//! cell matches the judge: 13009 of the 16176 probed sequences map (X 0208
//! 6879, X 0212 6067, X 0201 63), the rest are cells the judge leaves unmapped
//! (its parse halts there), and all 7 out-of-range geometry shapes fail.
//!
//! Coverage: the X 0208 grid is the full 94x94 lead 0xA1-0xFE space and the
//! X 0212 grid the full 76x94 lead 0xA2-0xED space, every cell judge-probed.
//! The X 0201 table's reachable cells are the EUC-JP trail 0xA1-0xDF
//! (halfwidth katakana U+FF61-U+FF9F; 0xE0-0xFF unmapped, judge-probed) and the
//! Roman set 0x21-0x7E (identity except 0x5C -> U+00A5 and 0x7E -> U+203E,
//! RFC 1468, judge-probed). The bytes no call site can pass (0x00-0x20,
//! 0x7F-0xA0) hold zero placeholders: no behaviour depends on them. If a road
//! ever reaches one, re-probe.

'''

FUNCTIONS = '''
/// One JIS X 0208 pair -> code point. `None` for a lead outside 0xA1..=0xFE, a
/// trail outside 0xA1..=0xFE or an empty cell — the judge's parse fails on all
/// three shapes (probed: leads 0xA0/0xFF and trail 0xA0 are EILSEQ,
/// `.probe/jis/`). The grid holds no U+4E02: 二 decodes only through the
/// JIS X 0212 road.
pub(crate) fn x0208_decode(lead: u8, trail: u8) -> Option<u32> {
    if !(0xA1..=0xFE).contains(&lead) || !(0xA1..=0xFE).contains(&trail) {
        return None;
    }
    let idx = usize::from(lead - 0xA1) * 94 + usize::from(trail - 0xA1);
    let v = X0208_TO_UCS[idx];
    if v == 0 {
        return None; // an empty cell: the judge's parse halts here
    }
    Some(u32::from(v))
}

/// One JIS X 0212 pair -> code point. `None` for a lead outside 0xA2..=0xED, a
/// trail outside 0xA1..=0xFE or an empty value — the judge's parse fails on all
/// three shapes (probed: `.probe/jis/`).
pub(crate) fn x0212_decode(lead: u8, trail: u8) -> Option<u32> {
    if !(0xA2..=0xED).contains(&lead) || !(0xA1..=0xFE).contains(&trail) {
        return None;
    }
    let idx = usize::from(lead - 0xA2) * 94 + usize::from(trail - 0xA1);
    let v = X0212_TO_UCS[idx];
    if v == 0 {
        return None;
    }
    Some(u32::from(v))
}

/// One JIS X 0201 byte -> code point; a 0 table entry is unmapped. The reachable
/// bytes are the EUC-JP trail 0xA1..=0xFF and the Roman set 0x21..=0x7E (the
/// table docs describe what each road probes); the other bytes are unreachable
/// placeholders.
pub(crate) fn x0201_decode(trail: u8) -> Option<u32> {
    let v = X0201_TO_UCS[usize::from(trail)];
    if v == 0 {
        return None;
    }
    Some(u32::from(v))
}
'''

TESTS = '''

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probe_verified_points() {
        assert_eq!(X0208_TO_UCS.len(), 94 * 94);
        assert_eq!(X0212_TO_UCS.len(), 76 * 94);
        assert_eq!(x0208_decode(0xB4, 0xC1), Some(0x6F22)); // 漢
        assert_eq!(x0208_decode(0xE9, 0xC9), Some(0x4E55)); // 五
        assert_eq!(x0208_decode(0xA2, 0xAF), None); // empty cell, judge-confirmed
        assert_eq!(x0208_decode(0xF5, 0xA1), None); // cell the judge leaves unmapped
        assert_eq!(x0208_decode(0xFF, 0xA1), None); // lead above the grid
        assert_eq!(x0208_decode(0xA0, 0xA1), None); // lead below 0xA1
        assert_eq!(x0208_decode(0xB4, 0xA0), None); // trail below 0xA1
        assert_eq!(x0208_decode(0xB4, 0xFF), None); // trail above 0xFE
        assert_eq!(x0212_decode(0xB0, 0xA1), Some(0x4E02)); // 二
        assert_eq!(x0212_decode(0xA2, 0xC2), Some(0x00A1)); // the U+00A1 cell
        assert_eq!(x0212_decode(0xA1, 0xA1), None); // lead below 0xA2
        assert_eq!(x0212_decode(0xED, 0xEE), None); // trail above 0xFE
        assert_eq!(x0201_decode(0xA1), Some(0xFF61)); // ァ
        assert_eq!(x0201_decode(0xB1), Some(0xFF71)); // ﾱ
        assert_eq!(x0201_decode(0xDF), Some(0xFF9F)); // ﾟ
        assert_eq!(x0201_decode(0xE0), None); // past the katakana block, judge-confirmed
    }

    #[test]
    fn mapped_cell_counts_match_the_probe() {
        // The judge's mapped-sequence counts (`.probe/jis/gen-crosscheck.txt`):
        // X 0208 6879 of 8836 cells, X 0212 6067 of 7144, and the X 0201 table's
        // 94 Roman bytes + 63 halfwidth katakana.
        assert_eq!(X0208_TO_UCS.iter().filter(|&&v| v != 0).count(), 6879);
        assert_eq!(X0212_TO_UCS.iter().filter(|&&v| v != 0).count(), 6067);
        assert_eq!(X0201_TO_UCS.iter().filter(|&&v| v != 0).count(), 94 + 63);
    }

    #[test]
    fn roman_set_is_ascii_except_yen_and_overline() {
        // RFC 1468's Roman set, judge-confirmed (`.probe/jis/roman.json`):
        // 0x5C -> U+00A5, 0x7E -> U+203E, the other 0x21-0x7E bytes identity.
        assert_eq!(x0201_decode(0x5C), Some(0x00A5));
        assert_eq!(x0201_decode(0x7E), Some(0x203E));
        assert_eq!(x0201_decode(0x41), Some(0x0041));
        assert_eq!(x0201_decode(0x21), Some(0x0021));
        // Unreachable placeholder bytes are unmapped.
        assert_eq!(x0201_decode(0x20), None);
        assert_eq!(x0201_decode(0x7F), None);
        assert_eq!(x0201_decode(0xA0), None);
    }
}
'''

if __name__ == "__main__":
    sys.exit(main())