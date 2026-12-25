"""Emit the Rust Shift_JIS table from the probe-derived map.

Usage: `python gen_map.py` first (it writes map.json, ~1 MB, not committed),
then `python gen_table.py <out.rs> [--all | --step1]`.

`--step1` keeps single-byte entries and double-byte entries whose LEAD byte is
0x81..=0x84 — the JIS X 0201 / X 0208 rows 1-4 region (symbols, hiragana,
katakana, fullwidth forms). The kanji and X 0213 extension leads (0x88..0x9F,
0xE0..0xFA) come with `--all`.

Code points below 0x80 are ASCII identity and are not stored.
"""

import json
import pathlib
import sys

HERE = pathlib.Path(__file__).resolve().parent


def load():
    data = json.loads((HERE / "map.json").read_text(encoding="utf-8"))
    return {int(k): bytes.fromhex(v) for k, v in data.items() if v}


def keep_step1(b):
    return len(b) == 1 or 0x81 <= b[0] <= 0x84


def main():
    out_path = pathlib.Path(sys.argv[1])
    all_mode = "--all" in sys.argv[2:]
    mapped = load()
    entries = []
    for cp in sorted(mapped):
        if cp < 0x80:
            continue
        b = mapped[cp]
        if len(b) == 1:
            val = b[0]
        elif len(b) == 2:
            val = (b[0] << 8) | b[1]
        else:
            raise SystemExit(f"unexpected length {len(b)} for U+{cp:04X}")
        if not all_mode and not keep_step1(b):
            continue
        entries.append((cp, val))

    lines = [
        "//! Shift_JIS code point <-> byte table (GENERATED — do not edit by hand).",
        "//!",
        "//! Regenerate with `.probe/sjis/gen_table.py` from the probe-derived mapping",
        "//! in `.probe/sjis/map.json`, which was read off the real libxslt (`.probe/sjis/gen_map.py`):",
        "//! a stylesheet whose body is one SP-separated run of code points, saved with",
        "//! `encoding=\"SHIFT_JIS\"`. SP (0x20) is never a Shift_JIS trail byte (trails are",
        "//! 0x40-0x7E and 0x80-0xFC), so splitting the output on SP recovers one field per",
        "//! character, and code points iconv cannot represent come back as `&#<cp>;`.",
        "",
        "/// `(code point, Shift_JIS bytes as a big-endian u16)`; a single-byte entry has",
        "/// its byte in the low half. Sorted by code point.",
        "#[rustfmt::skip]",
        "pub static SJIS_MAP: &[(u32, u16)] = &[",
    ]
    for i in range(0, len(entries), 6):
        chunk = entries[i : i + 6]
        body = ", ".join(f"(0x{cp:04X}, 0x{val:04X})" for cp, val in chunk)
        lines.append(f"    {body},")
    lines.append("];")
    out_path.write_text("\n".join(lines) + "\n", encoding="utf-8")
    print(f"{len(entries)} entries -> {out_path}")


if __name__ == "__main__":
    main()