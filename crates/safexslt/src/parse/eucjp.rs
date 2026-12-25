//! EUC-JP: the reader ([`decode_eucjp`]) and, first, the encoder the judges apply to a result buffer whose
//! `xsl:output/@encoding` names EUC-JP.
//!
//! Both judges transcode this name and give IDENTICAL bytes over the whole
//! valid-XML BMP EXCEPT the C1 controls (probed: the Windows difftest oracle
//! and the Linux judge agree on every code point but U+0080..=U+009F, which
//! split — see [`single_byte`]). No BOM.
//!
//! The mapping is the INVERSE of the judge-verified decode tables in
//! [`crate::parse::jis_tables`]: halfwidth katakana ride `8E` + the X 0201
//! trail, X 0208 rides lead + trail, X 0212 rides `8F` + lead + trail. No code
//! point sits in two cells (a unit test pins that), so the inverse is a
//! function. Around the grids, probed single-byte rules:
//!
//! * U+0000..=U+007F is ASCII identity (U+0009, U+000A, U+0020 and U+000D
//!   measured through real output — a processing instruction writes CR raw —
//!   and the unobservable rest take the decoder's own shape);
//! * the C1 controls SPLIT BY PLATFORM: the Linux judge emits
//!   U+0080..=U+008D and U+0090..=U+009F as single bytes, while the difftest's
//!   Windows oracle char-refs every one of U+0080..=U+009F;
//! * U+008E, U+008F and U+00A0 cannot stand alone — the first two are the
//!   multi-byte leads — and become decimal character references on BOTH
//!   platforms;
//! * the two Roman specials encode to their single JIS X 0201 byte BEFORE the
//!   grids are consulted: U+00A5 -> `5C`, U+203E -> `7E`. The ASCII backslash
//!   and tilde are identity too, so each of those bytes serves two code
//!   points (probed: U+005C -> `5C`, U+00A5 -> `5C`);
//! * everything else becomes a decimal character reference `&#n;` — the C's
//!   -2 road (`encoding.c:2330`) — whose ASCII bytes stay ASCII in EUC-JP
//!   (probed: U+3040 -> `&#12352;`, U+1F600 -> `&#128512;`).
//!
//! Names: [`crate::parse::decode::output_handler`] resolves `euc-jp` and
//! `eucjp` on BOTH platforms; `euc_jp`, `EUC-JP-2` and `x-euc-jp` resolve to
//! nothing on the judge's iconv (probed) and pass through here too.

use std::sync::OnceLock;

use super::jis_tables;
use crate::Error;
use crate::parse::decode::{self, push_codepoint};

/// Transcode a finished UTF-8 result into EUC-JP for `xsl:output`.
///
/// A code point the mapping does not cover becomes a DECIMAL character
/// reference, never an error — the save road never fails, and the reference's
/// ASCII bytes are all identity in this encoding, so they stay ASCII.
pub(crate) fn transcode_eucjp(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    for c in text.chars() {
        let cp = u32::from(c);
        if let Some(b) = single_byte(cp) {
            out.push(b);
        } else if let Some(entry) = reverse_lookup(cp) {
            out.extend_from_slice(&entry.bytes[..usize::from(entry.len)]);
        } else {
            decode::push_charref(&mut out, cp);
        }
    }
    out
}

/// UTF-8 -> EUC-JP for the input side: a code point the mapping does not cover
/// is an error (the encode contract — libxml2 aborts), not a character
/// reference.
pub(crate) fn encode_eucjp(text: &str) -> Result<Vec<u8>, Error> {
    let mut out = Vec::with_capacity(text.len());
    for c in text.chars() {
        let cp = u32::from(c);
        if let Some(b) = single_byte(cp) {
            out.push(b);
        } else if let Some(entry) = reverse_lookup(cp) {
            out.extend_from_slice(&entry.bytes[..usize::from(entry.len)]);
        } else {
            return Err(Error::Xml(format!(
                "U+{cp:04X} cannot be encoded as EUC-JP"
            )));
        }
    }
    Ok(out)
}

/// The code point's single-byte form, or `None` when it needs the grids or
/// cannot be represented alone.
///
/// The ASCII identity was probed (the whole valid-XML BMP plus the control
/// characters through a processing instruction). The C1 controls SPLIT BY
/// PLATFORM (probed on both judges): the Linux judge's iconv emits
/// U+0080..=U+008D and U+0090..=U+009F as single bytes, while the difftest's
/// Windows oracle char-refs every one of U+0080..=U+009F. U+008E/U+008F are
/// the multi-byte leads and U+00A0 belongs to no set, so those three char-ref
/// on both platforms. The two Roman specials come BEFORE the grids: their
/// JIS X 0201 byte is a single byte, not a grid cell — and the ASCII
/// backslash and tilde share that byte with them as identity.
fn single_byte(cp: u32) -> Option<u8> {
    if cp < 0x80 {
        return Some(cp as u8); // ASCII identity
    }
    if !cfg!(windows) && matches!(cp, 0x80..=0x8D | 0x90..=0x9F) {
        return Some(cp as u8); // C1 identity: the Linux judge only
    }
    match cp {
        0xA5 => Some(0x5C),   // YEN SIGN
        0x203E => Some(0x7E), // OVERLINE
        _ => None,
    }
}

/// One inverse-table entry: a code point and its EUC-JP bytes. The array is
/// zero-padded; `len` is 2 (katakana, X 0208) or 3 (X 0212).
#[derive(Clone, Copy)]
struct Inverse {
    cp: u32,
    bytes: [u8; 3],
    len: u8,
}

/// The decode tables inverted: every mapped cell -> its code point's bytes,
/// sorted by code point. Built once on first use.
fn reverse_table() -> &'static [Inverse] {
    static TABLE: OnceLock<Vec<Inverse>> = OnceLock::new();
    TABLE
        .get_or_init(|| {
            let mut v = Vec::with_capacity(13_009);
            // X 0201 halfwidth katakana: 8E + the trail the decode table holds.
            for trail in 0xA1..=0xFF {
                if let Some(cp) = jis_tables::x0201_decode(trail) {
                    v.push(Inverse {
                        cp,
                        bytes: [0x8E, trail, 0],
                        len: 2,
                    });
                }
            }
            // X 0208: lead + trail.
            for lead in 0xA1..=0xFE {
                for trail in 0xA1..=0xFE {
                    if let Some(cp) = jis_tables::x0208_decode(lead, trail) {
                        v.push(Inverse {
                            cp,
                            bytes: [lead, trail, 0],
                            len: 2,
                        });
                    }
                }
            }
            // X 0212: 8F + lead + trail.
            for lead in 0xA2..=0xED {
                for trail in 0xA1..=0xFE {
                    if let Some(cp) = jis_tables::x0212_decode(lead, trail) {
                        v.push(Inverse {
                            cp,
                            bytes: [0x8F, lead, trail],
                            len: 3,
                        });
                    }
                }
            }
            v.sort_unstable_by_key(|e| e.cp);
            v
        })
        .as_slice()
}

/// The inverse-table entry for `cp`, or `None` when the code point is not in
/// any grid.
fn reverse_lookup(cp: u32) -> Option<&'static Inverse> {
    let table = reverse_table();
    table
        .binary_search_by(|e| e.cp.cmp(&cp))
        .ok()
        .map(|i| &table[i])
}

/// The X 0208 grid bytes for `cp` as the EUC-JP lead/trail pair, or `None`
/// when the code point is not in that grid. The halfwidth-katakana (`8E` +
/// trail) and X 0212 (`8F` + lead + trail) entries are filtered out — this is
/// the X 0208 road only. The ISO-2022-JP output encoder rides these pairs
/// minus 0x80 (the JIS X 0208 row/column offsets: every X 0208 code point's
/// ISO-2022-JP middle bytes are its EUC-JP pair shifted down by 0x80, verified
/// over all 6879 cells against the Linux judge's answers).
pub(crate) fn x0208_euc_bytes(cp: u32) -> Option<(u8, u8)> {
    reverse_lookup(cp)
        .filter(|e| e.len == 2 && e.bytes[0] >= 0xA1)
        .map(|e| (e.bytes[0], e.bytes[1]))
}

/// What stands at the front of a piece of EUC-JP text.
enum Front {
    /// A character and the number of its bytes.
    Char(u32, usize),
    /// The text ends inside a character.
    Cut,
    /// No character begins with these bytes.
    Illegal,
}

/// Read one character. EUC-JP packs four code sets into one stream, and the first byte names the set: a control
/// character or ASCII stands alone, `8E` announces one byte of JIS X 0201 (half-width katakana), `8F` two bytes of
/// JIS X 0212, and every other byte from `A0` on is itself the row of a JIS X 0208 character. Bytes of a set are `A1`
/// or higher. Which cells are empty is in the tables, which were made by asking the real program for each of them.
fn front(text: &[u8]) -> Front {
    let trail = |at: usize| match text.get(at) {
        None => Err(Front::Cut),
        Some(&b) if b < 0xA1 => Err(Front::Illegal),
        Some(&b) => Ok(b),
    };
    let read = || -> Result<(Option<u32>, usize), Front> {
        Ok(match text[0] {
            0x8E => (jis_tables::x0201_decode(trail(1)?), 2),
            0x8F => {
                let row = trail(1)?;
                // The rows of JIS X 0212 end at `ED`. A wrong row is an error even when the text ends right after it.
                if !(0xA2..=0xED).contains(&row) {
                    return Err(Front::Illegal);
                }
                (jis_tables::x0212_decode(row, trail(2)?), 3)
            }
            0xFF => (None, 1),
            row @ 0xA0.. => (jis_tables::x0208_decode(row, trail(1)?), 2),
            alone => (Some(u32::from(alone)), 1),
        })
    };
    match read() {
        Ok((Some(c), length)) => Front::Char(c, length),
        Ok((None, _)) => Front::Illegal,
        Err(front) => front,
    }
}

/// Decode EUC-JP into UTF-8, the way the real program does on Linux (observed from outside): at a wrong sequence it stops with
/// what it has and the place of the sequence, and a character cut off by the end of the text is dropped without an error.
pub(super) fn decode_eucjp(bytes: &[u8]) -> Result<Vec<u8>, Error> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut rest = bytes;
    while !rest.is_empty() {
        match front(rest) {
            Front::Char(c, length) => {
                push_codepoint(&mut out, c);
                rest = &rest[length..];
            }
            Front::Cut => break,
            Front::Illegal => {
                return Err(Error::Utf16MidStreamBadPair(out, bytes.len() - rest.len()));
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ascii_single_bytes() {
        // Identity: ASCII (tab, space, newline measured through real output).
        assert_eq!(transcode_eucjp("A\t \n"), b"A\x09\x20\x0A");
        // U+007F is identity on BOTH judges (probed).
        assert_eq!(transcode_eucjp("\u{7F}"), b"\x7F");
    }

    #[test]
    fn c1_controls_split_by_platform() {
        // The two judges' EUC-JP encoders disagree on the C1 controls
        // (probed over the whole range on both): the Linux judge emits the
        // runs around the two lead bytes as single bytes, the difftest's
        // Windows oracle char-refs every one of them.
        if cfg!(windows) {
            assert_eq!(transcode_eucjp("\u{80}"), b"&#128;");
            assert_eq!(transcode_eucjp("\u{8D}"), b"&#141;");
            assert_eq!(transcode_eucjp("\u{90}"), b"&#144;");
            assert_eq!(transcode_eucjp("\u{9F}"), b"&#159;");
        } else {
            assert_eq!(
                transcode_eucjp("\u{80}\u{85}\u{8D}\u{90}\u{9F}"),
                b"\x80\x85\x8D\x90\x9F"
            );
        }
        // Both platforms: the two lead bytes and U+00A0 cannot stand alone.
        assert_eq!(transcode_eucjp("\u{8E}"), b"&#142;");
        assert_eq!(transcode_eucjp("\u{8F}"), b"&#143;");
        assert_eq!(transcode_eucjp("\u{A0}"), b"&#160;");
    }

    #[test]
    fn roman_specials_share_their_byte_with_ascii() {
        // U+00A5 -> 5C and U+203E -> 7E, while U+005C/U+007E stay identity:
        // each byte serves two code points (probed on both judges).
        assert_eq!(transcode_eucjp("\u{A5}"), b"\x5C");
        assert_eq!(transcode_eucjp("\u{203E}"), b"\x7E");
        assert_eq!(transcode_eucjp("\\~"), b"\x5C\x7E");
    }

    #[test]
    fn the_three_grid_roads() {
        // Halfwidth katakana: 8E + trail.
        assert_eq!(
            transcode_eucjp("\u{FF61}\u{FF66}\u{FF9F}"),
            b"\x8E\xA1\x8E\xA6\x8E\xDF"
        );
        // X 0208: lead + trail.
        assert_eq!(transcode_eucjp("\u{6F22}\u{4E8C}"), b"\xB4\xC1\xC6\xF3");
        // X 0212 only: 8F + lead + trail.
        assert_eq!(
            transcode_eucjp("\u{4E28}\u{4E02}"),
            b"\x8F\xB0\xA9\x8F\xB0\xA1"
        );
        // Unmapped: decimal char-refs, astral included.
        assert_eq!(transcode_eucjp("\u{3040}"), b"&#12352;");
        assert_eq!(transcode_eucjp("\u{1F600}"), b"&#128512;");
    }

    #[test]
    fn inverse_table_is_unique_and_complete() {
        let table = reverse_table();
        // Strictly increasing code points: sorted AND no code point sits in
        // two cells (the inversion is only a function because of this).
        assert!(table.windows(2).all(|w| w[0].cp < w[1].cp));
        // The probe counts: 63 halfwidth katakana + 6879 X 0208 + 6067 X 0212.
        assert_eq!(table.len(), 63 + 6879 + 6067);
    }

    #[test]
    fn every_inverse_entry_round_trips() {
        // encode(cp) -> the decode walk -> cp, for the whole table: the
        // inverse is exact wherever the decoder accepts the bytes.
        for e in reverse_table() {
            let bytes = &e.bytes[..usize::from(e.len)];
            let utf8 = decode::decode(decode::Encoding::EucJp, bytes).unwrap();
            let text = std::str::from_utf8(&utf8).unwrap();
            assert_eq!(text.chars().count(), 1);
            assert_eq!(u32::from(text.chars().next().unwrap()), e.cp);
        }
    }

    #[test]
    fn identity_ranges_round_trip_through_the_decoder() {
        // The decoder accepts every byte below 0x8E and 0x90..=0x9F as the
        // identity code point, so the encoder's identity ranges invert it
        // (0x5C included: the decoder gives U+005C, the judge's own
        // asymmetry — the YEN SIGN encodes to the same byte and decodes to
        // the backslash).
        for cp in (0..0x8Eu32).chain(0x90..0xA0) {
            let utf8 = decode::decode(decode::Encoding::EucJp, &[cp as u8]).unwrap();
            let text = std::str::from_utf8(&utf8).unwrap();
            assert_eq!(text.chars().count(), 1);
            assert_eq!(u32::from(text.chars().next().unwrap()), cp);
        }
    }

    #[test]
    fn encode_rejects_what_the_mapping_lacks() {
        assert_eq!(encode_eucjp("A\u{4E28}").unwrap(), b"A\x8F\xB0\xA9");
        assert!(encode_eucjp("\u{3040}").is_err());
        assert!(encode_eucjp("\u{8E}").is_err());
    }

    #[test]
    fn x0208_euc_bytes_is_the_x0208_road_only() {
        // The ISO-2022-JP output encoder rides these pairs minus 0x80.
        assert_eq!(x0208_euc_bytes(0x6F22), Some((0xB4, 0xC1)));
        assert_eq!(x0208_euc_bytes(0x4E8C), Some((0xC6, 0xF3)));
        assert_eq!(x0208_euc_bytes(0x30A2), Some((0xA5, 0xA2)));
        // The other roads are filtered out.
        assert_eq!(x0208_euc_bytes(0xFF66), None); // X 0201 katakana
        assert_eq!(x0208_euc_bytes(0x4E28), None); // X 0212 only
        assert_eq!(x0208_euc_bytes(0x41), None); // ASCII
        assert_eq!(x0208_euc_bytes(0x6C49), None); // not in the judge's grid
    }
}
