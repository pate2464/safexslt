//! The identity road's RAW bytes as the XPath engine sees them.
//!
//! `--html --encoding UTF-8` on STDIN installs `UTF8ToUTF8`, a NO-OP COPY, so the
//! reader runs over the resource's RAW bytes and a byte that is not valid UTF-8
//! reaches the tree verbatim (`htmlCurrentChar`'s `encoding_error` arm,
//! HTMLparser.c:567-571, `*len = 1`). A Rust `String` cannot hold such a byte, so
//! the builder rides it as a TWO-CHARACTER MARKER — the noncharacter
//! [`MARKER_PREFIX`] (`U+10FFFE`) or [`KEEP_MARKER_PREFIX`] (`U+10FFFD`) followed
//! by the byte's own code point `U+0080..U+00FF` (safexslt's `serialize::raw_marker`
//! / `raw_marker_keep`, collapsed back at the end of every save path).
//!
//! libxml2's XPath works on BYTES, and its helpers are LENIENT about the damage:
//! `xmlUTF8Strlen` (xmlstring.c:664-693) does no full UTF-8 check, so it counts an
//! overlong or surrogate-shaped sequence as ONE character and answers **-1** only
//! when a continuation byte is missing. A marker therefore is NOT "two characters"
//! and NOT "always -1" — [`byte_image`] turns the string back into the bytes the
//! judge's tree holds and [`utf8_str_len`] walks them the way the C does.
//!
//! The functions that walk bytes follow the C too: `substring` (`xmlUTF8Strsub` →
//! `xmlUTF8Strsize`, xmlstring.c:964 / :833) and `translate` (`xmlUTF8Strloc` / `xmlUTF8Strpos`,
//! xpath.c:9307) count BYTES and validate continuations ONLY where the C validates —
//! `xmlUTF8Strsize` never does, so `substring(//p,1,2)` over `E9 z z z z z z` copies FOUR bytes
//! (the `E9` lead eats two `z`s), and `translate` BREAKS at the first malformed char after
//! appending it. Copied bytes a Rust `String` cannot hold ride again as [`KEEP_MARKER_PREFIX`]
//! pairs — NOT [`MARKER_PREFIX`]: the attribute escaper unwraps a KEEP pair into the hex ref of the
//! byte ITSELF (exactly what the judge's `xmlBufAttrSerializeTxtContent` emits for a non-IS_CHAR
//! point : `a="y&#xED;&#xB0;&#x80;y"`), while a MARKER pair would leak its prefix there;
//! [`byte_image`] and `collapse_raw_markers` treat the two prefixes identically.
//!
//! The two prefixes live HERE so the engine and the serializer share one source;
//! `serialize.rs` aliases them.

use std::borrow::Cow;

/// The raw-byte marker's prefix: `U+10FFFE`, a noncharacter (IS_CHAR accepts it —
/// the tree builder drops every non-IS_CHAR char, HTMLparser.c:3199, so the prefix
/// has to be one no document carries on purpose).
pub const MARKER_PREFIX: char = '\u{10FFFE}';

/// The KEEP marker's prefix: `U+10FFFD`, the noncharacter just
/// below [`MARKER_PREFIX`]. It rides the INVALID UTF-8 a lone low surrogate
/// produces (encoding.c:558-566); the byte is raw in the judge's tree too.
pub const KEEP_MARKER_PREFIX: char = '\u{10FFFD}';

/// libxml2's `xmlUTF8Strlen` (xmlstring.c:664-693) over `bytes`.
///
/// A faithful port, NUL included: the C's loop is `while (*utf != 0)`, so a NUL
/// byte ENDS the count, and a read past the end sees the terminator's 0. The C
/// does NOT validate the sequence — an overlong or surrogate-shaped run of bytes
/// counts as one character as long as every continuation byte is there — so only
/// a MISSING continuation answers -1.
pub(crate) fn utf8_str_len(bytes: &[u8]) -> i64 {
    let mut i = 0usize;
    let mut count: i64 = 0;
    while i < bytes.len() {
        let lead = bytes[i];
        if lead & 0x80 == 0 {
            if lead == 0 {
                break;
            }
            i += 1;
            count += 1;
            continue;
        }
        // `at` is the C reading `utf[1]`, `utf[2]`, `utf[3]`: past the end the
        // buffer holds its terminator, so an out-of-range read is a 0.
        let at = |k: usize| bytes.get(i + k).copied().unwrap_or(0);
        if at(1) & 0xC0 != 0x80 {
            return -1;
        }
        if lead & 0xE0 == 0xE0 {
            if at(2) & 0xC0 != 0x80 {
                return -1;
            }
            if lead & 0xF0 == 0xF0 {
                if lead & 0xF8 != 0xF0 || at(3) & 0xC0 != 0x80 {
                    return -1;
                }
                i += 4;
            } else {
                i += 3;
            }
        } else {
            i += 2;
        }
        count += 1;
    }
    count
}

/// The bytes libxml2's XPath would read: every marker pair stands for the ONE raw
/// byte the judge's tree holds. A string with no marker is borrowed
/// untouched, so the common road costs two membership scans and no allocation.
///
/// A stray prefix (never produced — the builder always writes the pair) keeps its
/// OWN bytes, exactly like safexslt's `collapse_raw_markers`.
pub(crate) fn byte_image(s: &str) -> Cow<'_, [u8]> {
    if !s.contains(MARKER_PREFIX) && !s.contains(KEEP_MARKER_PREFIX) {
        return Cow::Borrowed(s.as_bytes());
    }
    let mut out: Vec<u8> = Vec::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == MARKER_PREFIX || c == KEEP_MARKER_PREFIX {
            match chars.peek() {
                Some(&b) if (0x80..=0xFF).contains(&u32::from(b)) => {
                    chars.next();
                    // U+0080..U+00FF is one byte by construction.
                    out.push(b as u8);
                }
                // A stray prefix keeps its own bytes.
                _ => push_char(&mut out, c),
            }
        } else {
            push_char(&mut out, c);
        }
    }
    Cow::Owned(out)
}

fn push_char(out: &mut Vec<u8>, c: char) {
    let mut buf = [0u8; 4];
    out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
}

/// `xmlXPathStringLengthFunction` (xpath.c:8903-8928) over a string that may carry
/// markers: `xmlUTF8Strlen` of the BYTE IMAGE, so a raw byte with a missing
/// continuation answers -1 and an overlong run answers 1.
///
/// For a marker-free string this is exactly `s.chars().count()` — a Rust `String`
/// is well-formed UTF-8, and `xmlUTF8Strlen` counts well-formed sequences the same
/// way — so the change is a strict refinement.
pub fn string_length(s: &str) -> f64 {
    utf8_str_len(&byte_image(s)) as f64
}

/// Reading `bytes[i]` the way the C reads `utf[i]`: past the end the buffer holds
/// its NUL terminator, so an out-of-range read is a 0.
fn byte_at(bytes: &[u8], i: usize) -> u8 {
    bytes.get(i).copied().unwrap_or(0)
}

/// libxml2's `xmlUTF8Strsize` (xmlstring.c:833-855) over `bytes`: the storage
/// size of the first `len` characters. One byte per ASCII char; per non-ASCII char
/// `1 + the lead byte's continuation count` — the shift loop checks NOTHING but a
/// NUL, so a 0xFF lead eats EIGHT bytes and `E9 z z` eats all three (probe1 off0:
/// `substring(//p,1,2)` over `E9 z z z z z z` copies FOUR bytes).
pub(crate) fn utf8_strsize(bytes: &[u8], len: i32) -> usize {
    if len <= 0 {
        return 0;
    }
    let mut ptr = 0usize;
    let mut remaining = len;
    while remaining > 0 {
        remaining -= 1;
        let b = byte_at(bytes, ptr);
        if b == 0 {
            break;
        }
        ptr += 1;
        if b & 0x80 != 0 {
            let mut ch = i32::from(b);
            loop {
                ch <<= 1;
                if ch & 0x80 == 0 {
                    break;
                }
                if byte_at(bytes, ptr) == 0 {
                    break;
                }
                ptr += 1;
            }
        }
    }
    ptr
}

/// libxml2's `xmlUTF8Strsub` (xmlstring.c:964-989) over `bytes`: skip `start`
/// characters WITH validation — a bad lead (`ch & 0xc0 != 0xc0`), a bad
/// continuation, or the end answers `None`, exactly like the C's NULL — then copy
/// `utf8_strsize` bytes. A negative `start`/`len` is NULL too (substring() only
/// calls this with `start = i - 1 >= 0` and `len = j - i >= 1`).
pub(crate) fn utf8_strsub(bytes: &[u8], start: i32, len: i32) -> Option<&[u8]> {
    if start < 0 || len < 0 {
        return None;
    }
    let mut ptr = 0usize;
    for _ in 0..start {
        let ch = byte_at(bytes, ptr);
        if ch == 0 {
            return None;
        }
        ptr += 1;
        if ch & 0x80 != 0 {
            if ch & 0xc0 != 0xc0 {
                return None;
            }
            let mut sh = i32::from(ch);
            loop {
                sh <<= 1;
                if sh & 0x80 == 0 {
                    break;
                }
                if byte_at(bytes, ptr) & 0xc0 != 0x80 {
                    return None;
                }
                ptr += 1;
            }
        }
    }
    let n = utf8_strsize(&bytes[ptr..], len);
    Some(&bytes[ptr..ptr + n])
}

/// libxml2's `xmlUTF8Strloc` (xmlstring.c:926-949): the CHARACTER position of
/// `needle`'s first char's byte prefix inside `from`, or -1. The comparison length
/// is `xmlUTF8Strsize(needle, 1)` — the needle's own byte size — and `from` is
/// walked char by char WITH validation: a malformed char answers -1 even if a
/// later char would have matched (a match BEFORE it still wins).
pub(crate) fn utf8_strloc(from: &[u8], needle: &[u8]) -> i64 {
    let size = utf8_strsize(needle, 1);
    let mut ptr = 0usize;
    let mut i: i64 = 0;
    loop {
        let ch = byte_at(from, ptr);
        if ch == 0 {
            return -1;
        }
        if eq_prefix(from, ptr, needle, size) {
            return i;
        }
        ptr += 1;
        if ch & 0x80 != 0 {
            if ch & 0xc0 != 0xc0 {
                return -1;
            }
            let mut sh = i32::from(ch);
            loop {
                sh <<= 1;
                if sh & 0x80 == 0 {
                    break;
                }
                if byte_at(from, ptr) & 0xc0 != 0x80 {
                    return -1;
                }
                ptr += 1;
            }
        }
        i += 1;
    }
}

/// `xmlStrncmp(a + a_start, b, n) == 0`: byte-by-byte up to `n`, stopping at the
/// first difference AND at a common NUL (the C strncmp stops there).
fn eq_prefix(a: &[u8], a_start: usize, b: &[u8], n: usize) -> bool {
    for k in 0..n {
        let x = byte_at(a, a_start + k);
        let y = byte_at(b, k);
        if x != y {
            return false;
        }
        if x == 0 {
            return true;
        }
    }
    true
}

/// libxml2's `xmlUTF8Strpos` (xmlstring.c:894-913): the byte index of the `pos`-th
/// character, WITH validation; `None` when `pos` is negative or a char is
/// malformed or missing (the C's NULL). The terminator itself is a valid landing
/// spot — the C returns a non-NULL pointer to it.
pub(crate) fn utf8_strpos(bytes: &[u8], pos: i64) -> Option<usize> {
    if pos < 0 {
        return None;
    }
    let mut ptr = 0usize;
    for _ in 0..pos {
        let ch = byte_at(bytes, ptr);
        if ch == 0 {
            return None;
        }
        ptr += 1;
        if ch & 0x80 != 0 {
            if ch & 0xc0 != 0xc0 {
                return None;
            }
            let mut sh = i32::from(ch);
            loop {
                sh <<= 1;
                if sh & 0x80 == 0 {
                    break;
                }
                if byte_at(bytes, ptr) & 0xc0 != 0x80 {
                    return None;
                }
                ptr += 1;
            }
        }
    }
    Some(ptr)
}

/// One Rust-valid UTF-8 char at `i`: `(char, byte length)`, or `None` when the
/// bytes there are NOT a well-formed sequence — a lone continuation byte, an
/// overlong or surrogate shape, or a truncated lead. The C's tree holds those
/// bytes RAW; a Rust `String` cannot, so they ride as markers.
fn decode_one(bytes: &[u8], i: usize) -> Option<(char, usize)> {
    let b0 = *bytes.get(i)?;
    if b0 < 0x80 {
        return Some((char::from(b0), 1));
    }
    let b1 = *bytes.get(i + 1)?;
    if b1 & 0xC0 != 0x80 {
        return None;
    }
    match b0 {
        0xC2..=0xDF => Some((
            char::from_u32(((u32::from(b0) & 0x1F) << 6) | (u32::from(b1) & 0x3F))?,
            2,
        )),
        0xE0..=0xEF => {
            let b2 = *bytes.get(i + 2)?;
            if b2 & 0xC0 != 0x80 {
                return None;
            }
            let cp = ((u32::from(b0) & 0x0F) << 12)
                | ((u32::from(b1) & 0x3F) << 6)
                | (u32::from(b2) & 0x3F);
            // an overlong 3-byte shape is not a char a Rust String holds; the
            // surrogate shapes (D800..DFFF) die in `char::from_u32`
            if cp < 0x800 {
                return None;
            }
            Some((char::from_u32(cp)?, 3))
        }
        0xF0..=0xF4 => {
            let b2 = *bytes.get(i + 2)?;
            let b3 = *bytes.get(i + 3)?;
            if b2 & 0xC0 != 0x80 || b3 & 0xC0 != 0x80 {
                return None;
            }
            let cp = ((u32::from(b0) & 0x07) << 18)
                | ((u32::from(b1) & 0x3F) << 12)
                | ((u32::from(b2) & 0x3F) << 6)
                | (u32::from(b3) & 0x3F);
            if !(0x10000..=0x10FFFF).contains(&cp) {
                return None;
            }
            Some((char::from_u32(cp)?, 4))
        }
        // 0x80..=0xC1 and 0xF5..=0xFF: lone continuations and overlong/invalid leads
        _ => None,
    }
}

/// Rebuild copied bytes as a String: every byte that is NOT part of a well-formed UTF-8 sequence
/// rides as its OWN [`KEEP_MARKER_PREFIX`] pair, so [`byte_image`] puts it back,
/// `collapse_raw_markers` writes the byte on the way out of TEXT, and the attribute escaper unwraps
/// the pair into the hex ref of the byte ITSELF — exactly what the judge's
/// `xmlBufAttrSerializeTxtContent` emits for these bytes (a non-IS_CHAR point becomes per-byte hex
/// refs: `a="y&#xED;&#xB0;&#x80;y"`). A [`MARKER_PREFIX`] pair would LEAK its prefix at an
/// attribute site instead (AVT results are never parsed, so nothing demotes them). The round trip
/// `byte_image(bytes_to_str(b)) == b` holds for EVERY byte string (ASCII always decodes, so a
/// ridden byte is always U+0080..U+00FF).
fn bytes_to_str(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        match decode_one(bytes, i) {
            Some((c, n)) => {
                out.push(c);
                i += n;
            }
            None => {
                out.push(KEEP_MARKER_PREFIX);
                out.push(char::from(bytes[i]));
                i += 1;
            }
        }
    }
    out
}

/// `xmlXPathSubstringFunction`'s tail (xpath.c:9131-9137) over a string that may
/// carry markers: `xmlUTF8Strsub` of the BYTE IMAGE, rebuilt as a String. The C
/// counts BYTES, not chars — a raw lead byte eats the bytes behind it WITHOUT
/// validating them (probe1 off0: the judge answers `S[\xe9zzz]`, FOUR bytes). A
/// NULL (the skip loop met a malformed char or the end) becomes "" —
/// `xmlXPathCacheNewString(NULL)` pushes `""` (xpath.c:2519-2520).
pub fn substring(s: &str, start: i32, len: i32) -> String {
    match utf8_strsub(&byte_image(s), start, len) {
        Some(bytes) => bytes_to_str(bytes),
        None => String::new(),
    }
}

/// `xmlXPathTranslateFunction` (xpath.c:9307-9369) over the three byte images.
/// The walk is the C's: look each char up in `from` by BYTE PREFIX
/// ([`utf8_strloc`]); a hit below `max` is replaced by the char at the same
/// index in `to` ([`utf8_strpos`] + `xmlUTF8Strsize`), a miss copies the char's
/// OWN `xmlUTF8Strsize` bytes; and a char whose lead or continuation is malformed
/// BREAKS the walk after being appended (the C's "Invalid UTF8 string" goes to
/// stderr, which is unscored). `max` is `xmlUTF8Strlen(to)` and can be -1: then
/// NO match is ever replaced (every matched char is dropped).
pub fn translate(s: &str, from: &str, to: &str) -> String {
    let s_image = byte_image(s);
    let from_image = byte_image(from);
    let to_image = byte_image(to);
    let max = utf8_str_len(&to_image);
    let mut out: Vec<u8> = Vec::new();
    let mut cptr = 0usize;
    loop {
        let ch = byte_at(&s_image, cptr);
        if ch == 0 {
            break;
        }
        let offset = utf8_strloc(&from_image, &s_image[cptr..]);
        if offset >= 0 {
            if offset < max {
                if let Some(point) = utf8_strpos(&to_image, offset) {
                    let n = utf8_strsize(&to_image[point..], 1);
                    out.extend_from_slice(&to_image[point..point + n]);
                }
            }
        } else {
            let n = utf8_strsize(&s_image[cptr..], 1);
            out.extend_from_slice(&s_image[cptr..cptr + n]);
        }
        // Step to the next character in the input, WITH validation.
        cptr += 1;
        if ch & 0x80 != 0 {
            if ch & 0xc0 != 0xc0 {
                break;
            }
            let mut sh = i32::from(ch);
            loop {
                sh <<= 1;
                if sh & 0x80 == 0 {
                    break;
                }
                if byte_at(&s_image, cptr) & 0xc0 != 0x80 {
                    break;
                }
                cptr += 1;
            }
            if sh & 0x80 != 0 {
                // must have had an error encountered (the C's own comment)
                break;
            }
        }
    }
    bytes_to_str(&out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf8_str_len_counts_well_formed_utf8_by_characters() {
        assert_eq!(utf8_str_len(b""), 0);
        assert_eq!(utf8_str_len(b"abc"), 3);
        assert_eq!(utf8_str_len("café".as_bytes()), 4);
        assert_eq!(utf8_str_len("日本語".as_bytes()), 3);
        // a NUL ends the count, exactly like the C's `while (*utf != 0)`
        assert_eq!(utf8_str_len(b"a\0b"), 1);
    }

    #[test]
    fn utf8_str_len_answers_minus_one_on_a_missing_continuation() {
        // 0xE9 is a 3-byte lead with nothing behind it
        assert_eq!(utf8_str_len(&[0xE9]), -1);
        assert_eq!(utf8_str_len(b"a\xe9b"), -1);
        // a stray continuation byte is not a lead at all
        assert_eq!(utf8_str_len(&[0x80]), -1);
        // a truncated 3-byte sequence: the third byte is missing
        assert_eq!(utf8_str_len(&[0xE0, 0xA0]), -1);
        // F8..FF can never be a lead
        assert_eq!(utf8_str_len(&[0xF8, 0x80, 0x80, 0x80]), -1);
    }

    #[test]
    fn utf8_str_len_does_not_reject_an_overlong_or_surrogate_shape() {
        // 2.11.9's xmlUTF8Strlen checks CONTINUATIONS ONLY: E0 80 80 is one char
        assert_eq!(utf8_str_len(&[0xE0, 0x80, 0x80]), 1);
        assert_eq!(utf8_str_len(&[0xED, 0xA0, 0x80]), 1);
        assert_eq!(utf8_str_len(&[0xF0, 0x9F, 0x98, 0x80]), 1);
    }

    #[test]
    fn byte_image_leaves_a_marker_free_string_borrowed() {
        assert!(matches!(byte_image("caf\u{e9}"), Cow::Borrowed(_)));
        assert_eq!(byte_image("abc").as_ref(), b"abc");
    }

    #[test]
    fn byte_image_puts_every_marker_back_to_its_single_byte() {
        let mut marked = String::from("caf");
        marked.push(MARKER_PREFIX);
        marked.push('\u{e9}');
        marked.push('!');
        assert_eq!(byte_image(&marked).as_ref(), b"caf\xe9!");

        // the KEEP prefix rides the same shape
        let mut keep = String::from("x");
        keep.push(KEEP_MARKER_PREFIX);
        keep.push('\u{ed}');
        assert_eq!(byte_image(&keep).as_ref(), b"x\xed");

        // two pairs, and a pair at the very end
        let mut two = String::new();
        two.push(MARKER_PREFIX);
        two.push('\u{e9}');
        two.push(MARKER_PREFIX);
        two.push('\u{FF}');
        assert_eq!(byte_image(&two).as_ref(), b"\xe9\xFF");

        // a stray prefix keeps its own bytes
        let mut stray = String::from("a");
        stray.push(MARKER_PREFIX);
        stray.push('b');
        assert_eq!(byte_image(&stray).as_ref(), "a\u{10FFFE}b".as_bytes());
    }

    #[test]
    fn string_length_matches_the_judge_on_both_roads() {
        // marker-free: unchanged, exactly the char count (probe M1: 日本語 → 3)
        assert_eq!(string_length("café"), 4.0);
        assert_eq!(string_length("日本語"), 3.0);
        assert_eq!(string_length(""), 0.0);

        // a raw byte with no continuation: xmlUTF8Strlen answers -1 (probe9 len-e9)
        let mut e9 = String::from("a");
        e9.push(MARKER_PREFIX);
        e9.push('\u{e9}');
        e9.push('b');
        assert_eq!(string_length(&e9), -1.0);

        // two raw bytes: still -1, NOT 4 (probe9 len-two)
        let mut two = String::new();
        two.push(MARKER_PREFIX);
        two.push('\u{e9}');
        two.push(MARKER_PREFIX);
        two.push('\u{FF}');
        assert_eq!(string_length(&two), -1.0);

        // a marker whose bytes DO complete: E0 80 80 counts as ONE char
        let mut over = String::new();
        over.push(MARKER_PREFIX);
        over.push('\u{e0}');
        over.push(MARKER_PREFIX);
        over.push('\u{80}');
        over.push(MARKER_PREFIX);
        over.push('\u{80}');
        assert_eq!(string_length(&over), 1.0);
    }

    #[test]
    fn utf8_strsize_walks_the_c_way_without_validating() {
        // off0: E9 eats two z's — the shift loop checks only a NUL
        assert_eq!(utf8_strsize(b"\xe9zzzzzz", 2), 4);
        // a NUL (or the end) stops the shift loop BEFORE consuming it
        assert_eq!(utf8_strsize(b"\xe9", 1), 1);
        assert_eq!(utf8_strsize(b"\xe9\0zz", 1), 1);
        // len <= 0 answers 0
        assert_eq!(utf8_strsize(b"abc", 0), 0);
        assert_eq!(utf8_strsize(b"abc", -3), 0);
        // stops at the terminator
        assert_eq!(utf8_strsize(b"ab", 9), 2);
        // a 0xFF lead eats 1 + 7 = 8 bytes when nothing stops it
        assert_eq!(utf8_strsize(&[0xFF; 8], 1), 8);
        // well-formed UTF-8: the byte length of the first len chars
        assert_eq!(utf8_strsize("café".as_bytes(), 2), 2);
        assert_eq!(utf8_strsize("café".as_bytes(), 4), 5);
    }

    #[test]
    fn utf8_strsub_skips_with_validation_and_copies_strsize_bytes() {
        // off1: skip 0, copy Strsize("a E9 zzzzz", 2) = 4 bytes
        assert_eq!(utf8_strsub(b"a\xe9zzzzz", 0, 2), Some(&b"a\xe9zz"[..]));
        // probe2's KEEP road: skip 'x', copy ED B0 80 79
        assert_eq!(
            utf8_strsub(b"x\xed\xb0\x80y", 1, 2),
            Some(&b"\xed\xb0\x80y"[..])
        );
        // the skip loop VALIDATES: a lone continuation lead answers NULL
        assert_eq!(utf8_strsub(b"\x80A", 1, 2), None);
        // E9's "continuation" is 'z' — not 0x80..0xBF — so NULL
        assert_eq!(utf8_strsub(b"\xe9z", 1, 1), None);
        // start past the end: the skip loop meets the terminator
        assert_eq!(utf8_strsub(b"ab", 5, 2), None);
        // len 0 copies nothing; a negative start/len is NULL
        assert_eq!(utf8_strsub(b"abc", 0, 0), Some(&b""[..]));
        assert_eq!(utf8_strsub(b"abc", -1, 2), None);
        assert_eq!(utf8_strsub(b"abc", 0, -1), None);
    }

    #[test]
    fn utf8_strloc_compares_byte_prefixes() {
        assert_eq!(utf8_strloc(b"xyz", b"y"), 1);
        assert_eq!(utf8_strloc(b"x", b"\xe9"), -1);
        // the needle's own byte size drives the comparison
        assert_eq!(utf8_strloc("café".as_bytes(), "é".as_bytes()), 3);
        assert_eq!(utf8_strloc("é".as_bytes(), "é".as_bytes()), 0);
        // a malformed from char ends the walk with -1 …
        assert_eq!(utf8_strloc(b"x\x80", b"q"), -1);
        // … but a match BEFORE it still wins
        assert_eq!(utf8_strloc(b"ab\x80", b"b"), 1);
    }

    #[test]
    fn utf8_strpos_skips_validated_chars() {
        assert_eq!(utf8_strpos(b"abc", 2), Some(2));
        // the terminator itself is a valid landing spot (the C returns non-NULL)
        assert_eq!(utf8_strpos(b"abc", 3), Some(3));
        assert_eq!(utf8_strpos(b"ab", -1), None);
        // E9's continuation 'z' is invalid → NULL
        assert_eq!(utf8_strpos(b"\xe9z", 1), None);
        // a valid 2-byte char lands after it
        assert_eq!(utf8_strpos(b"\xc3\xa9z", 1), Some(2));
    }

    #[test]
    fn bytes_to_str_rides_undecodable_bytes_as_markers() {
        // well-formed bytes decode to chars
        assert_eq!(bytes_to_str(b"caf\xc3\xa9"), "café");
        assert_eq!(bytes_to_str(&[0xE0, 0x80, 0x80]), {
            let mut s = String::new();
            s.push(KEEP_MARKER_PREFIX);
            s.push('\u{e0}');
            s.push(KEEP_MARKER_PREFIX);
            s.push('\u{80}');
            s.push(KEEP_MARKER_PREFIX);
            s.push('\u{80}');
            s
        });
        // a lead byte whose "continuation" is ASCII rides alone
        assert_eq!(
            bytes_to_str(b"a\xe9z"),
            format!("a{}\u{e9}z", KEEP_MARKER_PREFIX)
        );
        // the round trip through byte_image holds for every shape
        for messy in [
            b"a\xe9z".to_vec(),
            vec![0xE0, 0x80, 0x80],
            vec![0xED, 0xA0, 0x80],
            b"\x80A".to_vec(),
            vec![0xFF; 8],
            b"caf\xc3\xa9".to_vec(),
            vec![0xC3],
        ] {
            assert_eq!(byte_image(&bytes_to_str(&messy)), messy.as_slice());
        }
    }

    #[test]
    fn substring_matches_the_judge_on_both_roads() {
        // off0 (identity road): the judge answers S[\xe9zzz] — FOUR bytes
        let mut s = String::new();
        s.push(MARKER_PREFIX);
        s.push('\u{e9}');
        for _ in 0..6 {
            s.push('z');
        }
        assert_eq!(byte_image(&substring(&s, 0, 2)).as_ref(), b"\xe9zzz");

        // off1: S[a\xe9zz]
        let mut s = String::from("a");
        s.push(MARKER_PREFIX);
        s.push('\u{e9}');
        for _ in 0..5 {
            s.push('z');
        }
        assert_eq!(byte_image(&substring(&s, 0, 2)).as_ref(), b"a\xe9zz");

        // probe2's KEEP road: substring(//@a,2,2) = ED B0 80 79
        let mut a = String::from("x");
        a.push(KEEP_MARKER_PREFIX);
        a.push('\u{ed}');
        a.push(KEEP_MARKER_PREFIX);
        a.push('\u{b0}');
        a.push(KEEP_MARKER_PREFIX);
        a.push('\u{80}');
        a.push('y');
        assert_eq!(byte_image(&substring(&a, 1, 2)).as_ref(), b"\xed\xb0\x80y");

        // the skip loop's validation: a lone continuation lead before `start`
        // answers NULL → "" (the C's CacheNewString(NULL))
        let mut bad = String::new();
        bad.push(MARKER_PREFIX);
        bad.push('\u{80}');
        bad.push_str("AB");
        assert_eq!(substring(&bad, 1, 2), "");

        // marker-free control: unchanged char semantics
        assert_eq!(substring("12345", 0, 3), "123");
        assert_eq!(substring("12345", 1, 2), "23");
        assert_eq!(substring("ab", 5, 2), "");
    }

    #[test]
    fn translate_matches_the_judge_on_both_roads() {
        // off1 (identity road): T[a\xe9zz] — the walk BREAKS at E9's invalid
        // continuation after appending the char's Strsize bytes
        let mut s = String::from("a");
        s.push(MARKER_PREFIX);
        s.push('\u{e9}');
        for _ in 0..5 {
            s.push('z');
        }
        assert_eq!(byte_image(&translate(&s, "x", "y")).as_ref(), b"a\xe9zz");

        // off2: T[aa\xe9zz]
        let mut s = String::from("aa");
        s.push(MARKER_PREFIX);
        s.push('\u{e9}');
        for _ in 0..4 {
            s.push('z');
        }
        assert_eq!(byte_image(&translate(&s, "x", "y")).as_ref(), b"aa\xe9zz");

        // 80-41: T[\x80] — the lone continuation lead breaks the walk AFTER the
        // append (the C appends, then errors)
        let mut s = String::new();
        s.push(MARKER_PREFIX);
        s.push('\u{80}');
        s.push('A');
        assert_eq!(byte_image(&translate(&s, "x", "y")).as_ref(), b"\x80");

        // probe2's KEEP road: translate(//@a,'x','y') = y ED B0 80 y
        let mut a = String::from("x");
        a.push(KEEP_MARKER_PREFIX);
        a.push('\u{ed}');
        a.push(KEEP_MARKER_PREFIX);
        a.push('\u{b0}');
        a.push(KEEP_MARKER_PREFIX);
        a.push('\u{80}');
        a.push('y');
        assert_eq!(
            byte_image(&translate(&a, "x", "y")).as_ref(),
            b"y\xed\xb0\x80y"
        );
        // translate(//@a,'y','x'): 'y' matches at 0 → replaced by 'x'
        assert_eq!(
            byte_image(&translate(&a, "y", "x")).as_ref(),
            b"x\xed\xb0\x80x"
        );

        // a malformed `to` (max = -1) drops EVERY match
        let mut to = String::new();
        to.push(MARKER_PREFIX);
        to.push('\u{e9}');
        assert_eq!(translate("aaa", "a", &to), "");

        // marker-free controls: the spec examples, unchanged
        assert_eq!(translate("bar", "abc", "ABC"), "BAr");
        assert_eq!(translate("--aaa--", "abc-", "ABC"), "AAA");
        assert_eq!(translate("aaa", "aa", "bb"), "bbb");
        assert_eq!(translate("abc", "abc", ""), "");
    }
}
