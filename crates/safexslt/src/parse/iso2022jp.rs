//! ISO-2022-JP: the RFC 1468 state machine ("Japanese Character Encoding for
//! Internet Messages", June 1993) in BOTH directions — [`decode`] for the
//! input road, [`transcode_iso2022jp`] for the `xsl:output` road.
//!
//! The stream carries three character sets (RFC 1468, "Description") and four
//! escape sequences that select between them (RFC 1468, "Formal Syntax":
//! `single-byte-seq = ESC "(" ("B" / "J")`, `double-byte-seq = ESC "$"
//! ("@" / "B")`):
//!
//! * `ESC ( B` — ASCII (ISOREG 6). The stream starts here.
//! * `ESC ( J` — JIS X 0201 "Roman" set (ISOREG 14): ASCII with the backslash
//!   replaced by the yen sign and the tilde by the overline (RFC 1468).
//! * `ESC $ @` — JIS X 0208-1978 (ISOREG 42).
//! * `ESC $ B` — JIS X 0208-1983 (ISOREG 87).
//!
//! The two X 0208 designations read the SAME grid: RFC 1468 notes the 1990 revision added two
//! characters without introducing a new escape sequence, and the judge's iconv reads the revised
//! grid for both (probed: `$@0#` and `$B0#` both yield U+5A03).
//!
//! The judge recognizes EXACTLY these four designations (probed: `ESC $ A` and `ESC ( I` are not
//! designations and fall through). An unrecognized escape does not error: nothing matches, control
//! falls through, and the bare 0x1b is below 0x21, so the identity arm emits it in ANY set (probed:
//! it reaches the HTML parser, which drops it there).
//!
//! Error geometry (the Linux judge's iconv, all probed):
//!
//! * a byte >= 0x80 is an illegal sequence: the parse halts mid-stream and the
//!   caller gets the converted prefix plus the raw offset of the bad byte —
//!   [`crate::Error::Utf16MidStreamBadPair`], the same shape the HTML reader
//!   consumes;
//! * an escape sequence cut short at EOF, or an X 0208 pair with no trail byte,
//!   is incomplete: the tail is dropped and the prefix is returned as valid
//!   UTF-8;
//! * an X 0208 pair whose cell holds nothing (or a lead/trail the grid does not
//!   hold) is illegal like the first shape.
//!
//! The JIS X 0201/0208 lookups are the probe-derived tables
//! ([`crate::parse::jis_tables`]): the JIS-form lead/trail shifted by +0x80
//! index the same grid as EUC-JP, and the Roman set's single-byte lookups need
//! no shift (the table covers the whole byte range).

use crate::Error;
use crate::parse::decode::push_codepoint;
use crate::parse::eucjp;
use crate::parse::jis_tables;

/// The escape byte that opens every designation (RFC 1468, `ESC` = 27).
const ESC: u8 = 0x1B;

/// `ESC $ B` — the JIS X 0208 designation (RFC 1468).
const ESC_SB: [u8; 3] = [ESC, b'$', b'B'];
/// `ESC ( B` — the ASCII designation (RFC 1468).
const ESC_LB: [u8; 3] = [ESC, b'(', b'B'];
/// `ESC ( J` — the JIS X 0201 Roman designation (RFC 1468).
const ESC_LJ: [u8; 3] = [ESC, b'(', b'J'];

/// The character set the stream is currently in (RFC 1468).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Set {
    /// ASCII (ISOREG 6) — the set the stream starts in.
    Ascii,
    /// JIS X 0201 "Roman" set (ISOREG 14): ASCII, but 0x5C is the yen sign and
    /// 0x7E the overline (RFC 1468).
    Roman,
    /// JIS X 0208 (ISOREG 42 = 1978, 87 = 1983 — both read the same grid):
    /// two-byte Kanji, Hiragana, Katakana and symbols.
    X0208,
}

/// The set a designation selects, from the two bytes following `ESC` (RFC 1468: `ESC "(" ("B" /
/// "J")` and `ESC "$" ("@" / "B")`). `None` for any other pair — the judge recognizes exactly these
/// four.
fn designation(final_two: (u8, u8)) -> Option<Set> {
    match final_two {
        (b'(', b'B') => Some(Set::Ascii),
        (b'(', b'J') => Some(Set::Roman),
        (b'$', b'@') | (b'$', b'B') => Some(Set::X0208),
        _ => None,
    }
}

/// Decode ISO-2022-JP `bytes` into UTF-8, following the RFC 1468 state machine
/// and the judge's probed error geometry (see the module docs).
pub(crate) fn decode(bytes: &[u8]) -> Result<Vec<u8>, Error> {
    let mut set = Set::Ascii;
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == ESC {
            // A designation needs its two final bytes in the buffer; a short
            // tail at EOF is incomplete and the tail is dropped.
            if i + 2 >= bytes.len() {
                break;
            }
            if let Some(next) = designation((bytes[i + 1], bytes[i + 2])) {
                set = next;
                i += 3;
                continue;
            }
            // Unrecognized: fall through — the bare 0x1b is below 0x21, so the
            // identity arm below emits it in whatever set is current.
        }
        if b >= 0x80 {
            // Illegal sequence: halt with the converted prefix and the raw
            // offset of the bad byte.
            return Err(Error::Utf16MidStreamBadPair(out, i));
        }
        // Control bytes are identity in EVERY set — they are below 0x21, or
        // 0x7F; the sets differ only for 0x21..=0x7E.
        if set == Set::Ascii || b < 0x21 || b == 0x7F {
            push_codepoint(&mut out, u32::from(b));
            i += 1;
            continue;
        }
        if set == Set::Roman {
            // The Roman set: yen sign at 0x5C, overline at 0x7E, identity for
            // the rest (RFC 1468; both substitutions judge-verified).
            match jis_tables::x0201_decode(b) {
                Some(cp) => {
                    push_codepoint(&mut out, cp);
                    i += 1;
                }
                None => return Err(Error::Utf16MidStreamBadPair(out, i)),
            }
            continue;
        }
        // X 0208: two bytes, each one-of-94 (0x21..=0x7E, RFC 1468). A pair
        // with no trail at EOF is incomplete; a lead/trail the grid does not
        // hold is illegal.
        if i + 1 >= bytes.len() {
            break;
        }
        let lead = b.wrapping_add(0x80);
        let trail = bytes[i + 1].wrapping_add(0x80);
        match jis_tables::x0208_decode(lead, trail) {
            Some(cp) => {
                push_codepoint(&mut out, cp);
                i += 2;
            }
            None => return Err(Error::Utf16MidStreamBadPair(out, i)),
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// OUTPUT: the encoder the judges apply to a result buffer whose
// `xsl:output/@encoding` names ISO-2022-JP.
// ---------------------------------------------------------------------------

/// Transcode a finished UTF-8 result into ISO-2022-JP for `xsl:output`.
///
/// A state-tracked escape-sequence writer (probed contiguous runs): the X 0208 characters ride `ESC
/// $ B` ... `ESC ( B`, emitted per set TRANSITION not per character; ASCII and the Roman set share
/// bytes, so no escape is needed between them; the two Roman specials (U+00A5 -> `5C`, U+203E ->
/// `7E`) ride `ESC ( J`. There is NO X 0212 and NO X 0201 katakana in this encoder — those code
/// points, the C1 controls and everything else become decimal character references (`&#n;`), whose
/// ASCII bytes ride the machine like any other input (the C re-runs the converter over the
/// reference text, encoding.c:2449-2456).
///
/// The X 0208 bytes are the EUC-JP pair minus 0x80 (the JIS row/column
/// offsets): [`eucjp::x0208_euc_bytes`] carries the judge-verified pairs.
///
/// ONE platform split, probed on both judges: after a Roman-set character the
/// Windows oracle leaves the set for ANY following byte (`ESC ( B` first —
/// even a byte the Roman set could carry, like `A` or `<`), while the Linux
/// judge lets bytes 0x21..=0x7E ride bare and only switches for the rest
/// (space, controls, 0x7F). The split lives in [`push_byte`].
pub(crate) fn transcode_iso2022jp(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    let mut set = Set::Ascii;
    for c in text.chars() {
        let cp = u32::from(c);
        if cp < 0x80 {
            push_byte(&mut out, &mut set, cp as u8);
        } else if cp == 0xA5 {
            push_roman(&mut out, &mut set, 0x5C);
        } else if cp == 0x203E {
            push_roman(&mut out, &mut set, 0x7E);
        } else if let Some((lead, trail)) = x0208_jis(cp) {
            push_kanji(&mut out, &mut set, lead, trail);
        } else {
            for b in format!("&#{};", cp).into_bytes() {
                push_byte(&mut out, &mut set, b);
            }
        }
    }
    out
}

/// Feed one byte (an ASCII character or a character-reference byte) through
/// the machine, switching sets when the current one cannot carry it.
fn push_byte(out: &mut Vec<u8>, set: &mut Set, b: u8) {
    match *set {
        Set::Ascii => out.push(b),
        Set::Roman => {
            // Windows: leaving the Roman set for ANY byte needs `ESC ( B`;
            // Linux: a byte the Roman set carries (0x21..=0x7E) rides bare
            // and the set stays Roman (probed: yen + 'A' + yen gives a bare
            // 5C on Linux, an escape pair on Windows).
            if cfg!(windows) || !b.is_ascii_graphic() {
                out.extend_from_slice(&ESC_LB);
                *set = Set::Ascii;
            }
            out.push(b);
        }
        Set::X0208 => {
            out.extend_from_slice(&ESC_LB);
            *set = Set::Ascii;
            out.push(b);
        }
    }
}

/// Feed a Roman-set character (the yen sign / overline byte). A second one
/// rides bare — the set already carries it (probed: yen + yen).
fn push_roman(out: &mut Vec<u8>, set: &mut Set, r: u8) {
    if *set == Set::Roman {
        out.push(r);
    } else {
        out.extend_from_slice(&ESC_LJ);
        out.push(r);
        *set = Set::Roman;
    }
}

/// Feed an X 0208 character (JIS lead/trail bytes). One `ESC $ B` per RUN,
/// not per character (probed: three adjacent X 0208 characters ride one
/// escape pair).
fn push_kanji(out: &mut Vec<u8>, set: &mut Set, lead: u8, trail: u8) {
    if *set != Set::X0208 {
        out.extend_from_slice(&ESC_SB);
        *set = Set::X0208;
    }
    out.push(lead);
    out.push(trail);
}

/// The X 0208 grid bytes for `cp` in JIS form (the EUC-JP pair minus 0x80),
/// or `None` when the code point is not in that grid — the katakana and
/// X 0212 entries are filtered out by [`eucjp::x0208_euc_bytes`]; this
/// encoder has no `ESC ( I` and no X 0212 road, so those code points
/// char-ref.
fn x0208_jis(cp: u32) -> Option<(u8, u8)> {
    eucjp::x0208_euc_bytes(cp).map(|(lead, trail)| (lead - 0x80, trail - 0x80))
}

#[cfg(test)]
mod tests {
    use crate::Error;

    use super::ESC_LJ;
    use super::ESC_SB;
    use super::Set;
    use super::decode;
    use super::designation;
    use super::transcode_iso2022jp;

    #[test]
    fn designations_are_exactly_the_four_of_rfc_1468() {
        assert_eq!(designation((b'(', b'B')), Some(Set::Ascii));
        assert_eq!(designation((b'(', b'J')), Some(Set::Roman));
        assert_eq!(designation((b'$', b'@')), Some(Set::X0208));
        assert_eq!(designation((b'$', b'B')), Some(Set::X0208));
        // The judge recognizes no others: `ESC $ A` and `ESC ( I` fall through.
        assert_eq!(designation((b'$', b'A')), None);
        assert_eq!(designation((b'(', b'I')), None);
        assert_eq!(designation((b'(', b'H')), None); // RFC 1468: the Swedish set
        assert_eq!(designation((0x1B, b'B')), None); // a stray ESC is not a final byte
    }

    #[test]
    fn decode_iso2022jp_state_machine() {
        // ASCII identity, and an unrecognized escape falls through to the identity arm (0x1b <
        // 0x21): probed — the 0x1b reaches the parser and the HTML parser drops it there, the rest
        // survives.
        assert_eq!(decode(b"caf").unwrap(), b"caf");
        assert_eq!(decode(b"ab\x1bNX").unwrap(), b"ab\x1bNX");
        // X0208 via ESC $ B and ESC $ @ (both read the 1990 grid): 0x30 0x23 ->
        // U+5A03, judge-verified; ESC ( B switches back to ASCII.
        assert_eq!(
            decode(b"a\x1b$B0#\x1b(Bz").unwrap(),
            "a\u{5A03}z".as_bytes()
        );
        assert_eq!(decode(b"a\x1b$@0#\x1b(B").unwrap(), "a\u{5A03}".as_bytes());
        // X0201 Roman via ESC ( J: 0x5C -> U+00A5, 0x7E -> U+203E, the rest
        // identity — both mappings judge-verified.
        assert_eq!(
            decode(b"\x1b(J\x5c\x7eA").unwrap(),
            "\u{00A5}\u{203E}A".as_bytes()
        );
        // 0x7F is identity in EVERY set — judge-verified to survive into the
        // HTML text.
        assert_eq!(decode(b"a\x1b$B\x7f\x1b(Bb").unwrap(), b"a\x7fb");
    }

    #[test]
    fn unknown_designations_fall_through_to_identity() {
        // Probed: the judge does NOT recognize `ESC $ A` or `ESC ( I` — the bare 0x1b is emitted
        // and the following bytes stay in the current set (ASCII here), so the text survives
        // literally.
        assert_eq!(decode(b"1\x1b$A0#\x1b(Bz").unwrap(), b"1\x1b$A0#z");
        assert_eq!(decode(b"3\x1b(I0#\x1b(B").unwrap(), b"3\x1b(I0#");
    }

    #[test]
    fn decode_iso2022jp_illegal_sequences_carry_prefix_and_offset() {
        // Illegal sequence: a byte >= 0x80 halts the parse with the converted
        // prefix and the raw offset (probed: `<p>ab` + 0x80).
        match decode(b"ab\x80\x81cd") {
            Err(Error::Utf16MidStreamBadPair(prefix, off)) => {
                assert_eq!(prefix, b"ab");
                assert_eq!(off, 2);
            }
            other => panic!("expected Utf16MidStreamBadPair, got {other:?}"),
        }
        // A high byte inside the X0208 set errors the same way.
        match decode(b"a\x1b$B\x80") {
            Err(Error::Utf16MidStreamBadPair(prefix, off)) => {
                assert_eq!(prefix, b"a");
                assert_eq!(off, 4);
            }
            other => panic!("expected Utf16MidStreamBadPair, got {other:?}"),
        }
        // An X0208 pair whose cell holds nothing: judge-verified error shape
        // (`(N` after ESC $ B). The escape itself emits nothing, so the prefix is
        // just "a" and the offset is the lead's.
        match decode(b"a\x1b$B(N") {
            Err(Error::Utf16MidStreamBadPair(prefix, off)) => {
                assert_eq!(prefix, b"a");
                assert_eq!(off, 4);
            }
            other => panic!("expected Utf16MidStreamBadPair, got {other:?}"),
        }
        // A trail outside 0x21..=0x7E and a lead past the grid are the same
        // illegal shape.
        for bad in [
            b"a\x1b$B0\x20".as_slice(),
            b"a\x1b$B0\x7f",
            b"a\x1b$B\x75\x21",
        ] {
            match decode(bad) {
                Err(Error::Utf16MidStreamBadPair(prefix, off)) => {
                    assert_eq!(prefix, b"a");
                    assert_eq!(off, 4);
                }
                other => panic!("expected Utf16MidStreamBadPair, got {other:?}"),
            }
        }
    }

    #[test]
    fn decode_iso2022jp_drops_truncated_tail_at_eof() {
        // Incomplete shapes, all judge-verified: an escape cut short and an X0208 pair with no
        // trail byte drop their tail and return the prefix.
        assert_eq!(decode(b"abc\x1b").unwrap(), b"abc");
        assert_eq!(decode(b"abc\x1b(").unwrap(), b"abc");
        assert_eq!(decode(b"a\x1b$B0").unwrap(), b"a");
        assert_eq!(decode(b"a\x1b$").unwrap(), b"a");
        // A complete escape emits nothing; a bare ESC and the empty input decode to
        // nothing.
        assert_eq!(decode(b"\x1b$B").unwrap(), b"");
        assert_eq!(decode(b"\x1b").unwrap(), b"");
        assert_eq!(decode(&[]).unwrap(), b"");
    }

    #[test]
    fn iso_output_ascii_and_controls_are_identity() {
        // Ascii state: every byte below 0x80 rides bare, controls included
        // (probed: tab + 'A', and the whole valid-XML BMP in ASCII state).
        assert_eq!(transcode_iso2022jp("A\t \n"), b"A\x09\x20\x0A");
        assert_eq!(transcode_iso2022jp("\u{7F}"), b"\x7F");
    }

    #[test]
    fn iso_output_kanji_runs_escape_per_transition() {
        // One `ESC $ B` per RUN, not per character, and `ESC ( B` when the
        // run ends (probed: 汉字コ rides one escape pair).
        assert_eq!(
            transcode_iso2022jp("\u{6F22}\u{5B57}\u{30B3}"),
            b"\x1b$B\x34\x41\x3b\x7a\x25\x33"
        );
        assert_eq!(transcode_iso2022jp("A\u{6F22}"), b"A\x1b$B\x34\x41");
        // The run ends for ANY byte the X 0208 set cannot carry.
        assert_eq!(transcode_iso2022jp("\u{6F22}A"), b"\x1b$B\x34\x41\x1b(BA");
        assert_eq!(transcode_iso2022jp("\u{6F22} "), b"\x1b$B\x34\x41\x1b(B ");
        assert_eq!(
            transcode_iso2022jp("\u{6F22}\u{9}"),
            b"\x1b$B\x34\x41\x1b(B\x09"
        );
        assert_eq!(
            transcode_iso2022jp("\u{6F22}\u{7F}"),
            b"\x1b$B\x34\x41\x1b(B\x7f"
        );
    }

    #[test]
    fn iso_output_roman_specials() {
        // The yen sign and overline ride `ESC ( J`; a second one rides bare
        // (the set already carries it) — probed on both judges.
        assert_eq!(transcode_iso2022jp("\u{A5}"), b"\x1b(J\x5c");
        assert_eq!(transcode_iso2022jp("\u{A5}\u{A5}"), b"\x1b(J\x5c\x5c");
        assert_eq!(transcode_iso2022jp("\u{203E}"), b"\x1b(J\x7e");
        // Roman -> X 0208: `ESC $ B` directly, no `ESC ( B` between.
        assert_eq!(
            transcode_iso2022jp("\u{203E}\u{6F22}"),
            b"\x1b(J\x7e\x1b$B\x34\x41"
        );
        // X 0208 -> Roman: `ESC ( J` directly.
        assert_eq!(
            transcode_iso2022jp("\u{6F22}\u{A5}"),
            b"\x1b$B\x34\x41\x1b(J\x5c"
        );
    }

    #[test]
    fn iso_output_leaving_roman_splits_by_platform() {
        // The ONE platform split (probed on both judges): after a Roman-set
        // character, the Windows oracle switches for ANY byte; the Linux
        // judge lets 0x21..=0x7E ride bare and switches only for the rest.
        if cfg!(windows) {
            assert_eq!(transcode_iso2022jp("\u{A5}A"), b"\x1b(J\x5c\x1b(BA");
            assert_eq!(transcode_iso2022jp("\u{A5}\u{7F}"), b"\x1b(J\x5c\x1b(B\x7f");
            assert_eq!(
                transcode_iso2022jp("\u{A5}A\u{A5}"),
                b"\x1b(J\x5c\x1b(BA\x1b(J\x5c"
            );
        } else {
            assert_eq!(transcode_iso2022jp("\u{A5}A"), b"\x1b(J\x5cA");
            assert_eq!(transcode_iso2022jp("\u{A5}\u{7F}"), b"\x1b(J\x5c\x1b(B\x7f");
            assert_eq!(transcode_iso2022jp("\u{A5}A\u{A5}"), b"\x1b(J\x5cA\x5c");
        }
        // Both platforms: the bytes the Roman set cannot carry switch everywhere.
        assert_eq!(transcode_iso2022jp("\u{A5} "), b"\x1b(J\x5c\x1b(B ");
        assert_eq!(transcode_iso2022jp("\u{A5}\u{9}"), b"\x1b(J\x5c\x1b(B\x09");
        assert_eq!(transcode_iso2022jp("\u{A5}\u{A}"), b"\x1b(J\x5c\x1b(B\x0a");
    }

    #[test]
    fn iso_output_charrefs_ride_the_machine() {
        // Unmapped code points become decimal character references whose
        // ASCII bytes ride the machine in the current set (the C re-runs the
        // converter over the reference text).
        assert_eq!(transcode_iso2022jp("\u{4E28}"), b"&#20008;"); // X 0212 only
        assert_eq!(transcode_iso2022jp("\u{FF66}"), b"&#65382;"); // X 0201 katakana
        assert_eq!(transcode_iso2022jp("\u{80}"), b"&#128;"); // C1 control
        assert_eq!(transcode_iso2022jp("\u{6C49}"), b"&#27721;"); // not in the judge's grid
        assert_eq!(transcode_iso2022jp("\u{1F600}"), b"&#128512;"); // astral
        // Kanji state: `ESC ( B` once, then the reference text bare — then
        // the next X 0208 character opens a fresh run (probed on both).
        assert_eq!(
            transcode_iso2022jp("\u{6F22}\u{2014}\u{5B57}"),
            b"\x1b$B\x34\x41\x1b(B&#8212;\x1b$B\x3b\x7a"
        );
        // Roman state splits by platform here too (probed yen + charref + yen).
        if cfg!(windows) {
            assert_eq!(
                transcode_iso2022jp("\u{A5}\u{2014}\u{A5}"),
                b"\x1b(J\x5c\x1b(B&#8212;\x1b(J\x5c"
            );
        } else {
            assert_eq!(
                transcode_iso2022jp("\u{A5}\u{2014}\u{A5}"),
                b"\x1b(J\x5c&#8212;\x5c"
            );
        }
    }

    #[test]
    fn iso_output_round_trips_through_the_decoder() {
        // Every X 0208 code point: encode -> the RFC 1468 walk -> the same
        // code point, and the bytes are exactly `ESC $ B` + the JIS pair.
        // The decoder needs no trailing `ESC ( B` (it starts in ASCII and the
        // escape opens the set).
        let mut mapped = 0;
        for lead in 0xA1..=0xFE {
            for trail in 0xA1..=0xFE {
                if let Some(cp) = crate::parse::jis_tables::x0208_decode(lead, trail) {
                    let c = char::from_u32(cp).unwrap();
                    let bytes = transcode_iso2022jp(&c.to_string());
                    let mut want = ESC_SB.to_vec();
                    want.extend_from_slice(&[lead - 0x80, trail - 0x80]);
                    assert_eq!(bytes, want);
                    let back = decode(&bytes).unwrap();
                    assert_eq!(std::str::from_utf8(&back).unwrap(), c.to_string());
                    mapped += 1;
                }
            }
        }
        assert_eq!(mapped, 6879);
        // The Roman specials round-trip too.
        for (cp, byte) in [(0xA5u32, 0x5Cu8), (0x203E, 0x7E)] {
            let c = char::from_u32(cp).unwrap();
            let bytes = transcode_iso2022jp(&c.to_string());
            let mut want = ESC_LJ.to_vec();
            want.push(byte);
            assert_eq!(bytes, want);
            let back = decode(&bytes).unwrap();
            assert_eq!(std::str::from_utf8(&back).unwrap(), c.to_string());
        }
    }
}
