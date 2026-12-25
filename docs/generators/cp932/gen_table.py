"""Generate crates/safexslt/src/parse/cp932_ext.rs from the probe legs.

Inputs (all black-box, both judges, one code point per output field):
  win-cp932.json       the Windows oracle's cp932 output over the valid-XML BMP
  judge-cp932.json     the Linux judge's cp932 output over the same range
  ours-SHIFT_JIS.json  our own Shift_JIS base, the same shape

The extension set is what a CP932 charmap maps that the Shift_JIS base does not.
"""

import json
import pathlib

HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parent.parent
OUT = ROOT / "crates" / "safexslt" / "src" / "parse" / "cp932_ext.rs"


def load(name):
    return {int(k): v for k, v in json.load(open(HERE / (name + ".json"))).items()}


win = load("win-cp932")
lin = load("judge-cp932")
base = load("ours-SHIFT_JIS")


def ext(table):
    return {cp: int(v, 16) for cp, v in table.items() if v is not None and base.get(cp) is None}


ew, el = ext(win), ext(lin)
cps = sorted(set(ew) | set(el))

win_drops = sorted(cp for cp, v in base.items() if v is not None and win.get(cp) is None)
lin_drops = sorted(cp for cp, v in base.items() if v is not None and lin.get(cp) is None)
splits = [(cp, ew.get(cp, 0), el.get(cp, 0)) for cp in cps if ew.get(cp, 0) != el.get(cp, 0)]

print("extensions: windows", len(ew), "linux", len(el), "union", len(cps))
print("windows drops the base for:", [hex(c) for c in win_drops])
print("linux   drops the base for:", [hex(c) for c in lin_drops])
print("platform-split rows:", len(splits))
vals = list(ew.values()) + list(el.values())
print("value range: {:04X}..{:04X}".format(min(vals), max(vals)))

rows = "\n".join(
    "    (0x{:04X}, 0x{:04X}, 0x{:04X}),".format(cp, ew.get(cp, 0), el.get(cp, 0)) for cp in cps
)
split_rows = "\n".join(
    "            (0x{:04X}, 0x{:04X}, 0x{:04X}),".format(cp, w, l) for cp, w, l in splits
)
drops = ", ".join("0x{:04X}".format(c) for c in win_drops)

HEADER = r'''//! The CP932-family EXTENSION characters of the `cp932`/`ms932`/`windows-31j`
//! output encoding (GENERATED - do not edit by hand).
//!
//! The judges' CP932 charmap is the Shift_JIS table ([`super::sjis`]) PLUS a set
//! of characters that table does not carry: the circled numbers, the Roman
//! numerals, the JIS X 0212 and NEC symbols and the halfwidth forms. The two
//! platforms' charmaps are NOT the same table, so the bytes differ for
//! @NSPLIT@ of them and one character exists on only one side.
//!
//! Provenance: black-box probing of BOTH judges over the whole valid-XML BMP,
//! one code point per output field. The shape is a stylesheet whose body is a
//! run of character references separated by single SP bytes, saved with
//! `encoding="cp932"`: SP is never a CP932 trail byte and never appears inside
//! the `&#n;` a character the charmap cannot encode comes back as, so splitting
//! the output on SP recovers exactly one field per code point. The Windows leg
//! runs the oracle the differential test uses for these names; the Linux leg
//! runs the real xsltproc under glibc's iconv. Both legs were checked field for
//! field against one-code-point-per-run probes. Generator:
//! `.probe/cp932/gen_table.py`.
//!
//! `ms932` and `windows-31j` resolve to the SAME charmap as `cp932` on Linux
//! (probed: all three agree on every code point), and neither resolves at all on
//! Windows, so this table only ever serves `cp932`.

/// `(code point, Windows CP932 bytes, Linux CP932 bytes)` as a big-endian u16.
/// A platform with no entry for the code point carries 0, which reads as "the
/// charmap cannot encode it" and the serializer writes a character reference.
/// Sorted by code point; every entry is two bytes.
#[rustfmt::skip]
static CP932_EXT: &[(u32, u16, u16)] = &[
@ROWS@
];

/// Code points the Shift_JIS base maps but the WINDOWS CP932 charmap does not.
///
/// In CP932 the single bytes 0x5C and 0x7E are the ASCII backslash and tilde,
/// so the two JIS X 0201 symbols that reach those same bytes have no entry and
/// come back as character references. Linux's charmap keeps them, so the set is
/// empty there.
static CP932_WIN_DROPS: &[u32] = &[@DROPS@];

/// The CP932 bytes for `cp` that the Shift_JIS base does not carry, or `None`
/// when this platform's charmap has no entry either.
pub fn extension(cp: u32) -> Option<u16> {
    CP932_EXT
        .binary_search_by(|&(c, _, _)| c.cmp(&cp))
        .ok()
        .map(|i| if cfg!(windows) { CP932_EXT[i].1 } else { CP932_EXT[i].2 })
        .filter(|&v| v != 0)
}

/// Does this platform's CP932 charmap DROP a character the Shift_JIS base maps?
///
/// Only Windows does, and only for the two JIS X 0201 symbols whose bytes the
/// charmap gives to the ASCII backslash and tilde instead.
pub fn drops_base(cp: u32) -> bool {
    cfg!(windows) && CP932_WIN_DROPS.binary_search(&cp).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_is_sorted_and_two_bytes_everywhere() {
        assert!(CP932_EXT.windows(2).all(|w| w[0].0 < w[1].0));
        // Every extension lives in a two-byte band; a single byte would mean the
        // Shift_JIS base already carried the character.
        for &(cp, w, l) in CP932_EXT {
            assert!(w == 0 || w >= 0x8140, "U+{:04X}", cp);
            assert!(l == 0 || l >= 0x8140, "U+{:04X}", cp);
        }
    }

    #[test]
    fn the_counts_are_the_probed_ones() {
        // 454 code points, 453 of them on Windows: U+2014 is the Linux charmap's own.
        assert_eq!(CP932_EXT.len(), 454);
        assert_eq!(CP932_EXT.iter().filter(|&&(_, w, _)| w != 0).count(), 453);
        assert_eq!(CP932_EXT.iter().filter(|&&(_, _, l)| l != 0).count(), 454);
        assert_eq!(CP932_WIN_DROPS.len(), @NDROPS@);
    }

    #[test]
    fn the_platform_split_rows_are_exactly_these() {
        // Every code point whose two charmaps disagree, probed on both judges.
        let expected = [
@SPLIT_ROWS@
        ];
        let actual: Vec<(u32, u16, u16)> = CP932_EXT
            .iter()
            .filter(|&&(_, w, l)| w != l)
            .map(|&(c, w, l)| (c, w, l))
            .collect();
        assert_eq!(actual, expected);
    }

    #[test]
    fn the_known_extension_characters() {
        // One per band the probe found, plus the two platform-split shapes.
        for (cp, w, l) in [
            (0x2460u32, 0x8740u16, 0x8740u16), // circled digit one
            (0x2160, 0xFA4A, 0x8754),          // Roman numeral one: the platforms differ
            (0x2014, 0, 0x815C),               // em dash: the Linux charmap's own
            (0xFF5E, 0x8160, 0x8160),          // fullwidth tilde
            (0x4E28, 0xFA68, 0xFA68),          // a JIS X 0212 symbol
        ] {
            let row = CP932_EXT
                .binary_search_by(|&(c, _, _)| c.cmp(&cp))
                .expect("probed code point");
            assert_eq!(CP932_EXT[row].1, w, "U+{:04X}", cp);
            assert_eq!(CP932_EXT[row].2, l, "U+{:04X}", cp);
        }
    }

    #[test]
    fn extension_follows_the_platform() {
        assert_eq!(extension(0x2460), Some(0x8740));
        assert_eq!(extension(0x4E02), None);
        if cfg!(windows) {
            assert_eq!(extension(0x2014), None);
            assert_eq!(extension(0x2160), Some(0xFA4A));
            assert!(drops_base(0x00A5));
            assert!(drops_base(0x203E));
        } else {
            assert_eq!(extension(0x2014), Some(0x815C));
            assert_eq!(extension(0x2160), Some(0x8754));
            assert!(!drops_base(0x00A5));
            assert!(!drops_base(0x203E));
        }
    }
}
'''

text = (
    HEADER.replace("@ROWS@", rows)
    .replace("@SPLIT_ROWS@", split_rows)
    .replace("@NSPLIT@", str(len(splits)))
    .replace("@NDROPS@", str(len(win_drops)))
    .replace("@DROPS@", drops)
)

OUT.write_text(text, encoding="utf-8", newline="\n")
print("wrote", OUT, len(text.splitlines()), "lines")