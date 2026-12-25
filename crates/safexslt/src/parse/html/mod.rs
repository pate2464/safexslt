//! The HTML reader: how names, attribute values and references are scanned.
//!
//! Ground truth: libxml2 2.11.9 `HTMLparser.c` (the oracle's libxml2 —
//! `third_party/libxml2/` is 2.16 and differs). This module is the pure
//! scanning layer under the parser: the data
//! tables ([`tables`]) plus cursor primitives that mirror the C lexer one by
//! one. [`builder`] makes the tree with them.
//!
//! ERROR MODEL: every `htmlParseErr` / `htmlParseErrInt` in the C sets `ctxt->wellFormed = 0`
//! (HTMLparser.c:97-149) and `htmlParseDocument` returns -1 (:5051) — BUT the document is NOT
//! rejected: `htmlDoRead` (:6945) discards that return and hands back `ctxt->myDoc`, so every html
//! parse error is reported (stderr, unscored) and the tree is still used (probed:
//! unknown tag, misplaced html, empty file — all exit 0). The primitives therefore return their
//! errors BESIDE the value: some errors still yield a usable value (`&#x21g;` raises
//! INVALID_HEX_CHARREF but the C returns U+0021 anyway), and the structural layer RECORDS them
//! ([`builder::HtmlCtx::errors`]) without rejecting.
//!
//! All primitives take a BYTE position into the decoded text and report the
//! position just past what they consumed. The C's line/col bookkeeping and
//! its grow/shrink buffer mechanics are unobservable and dropped; the
//! `HTML_PARSER_BUFFER_SIZE` (100) name cap IS observable (names longer than
//! that are truncated, not rejected) and is kept.

use safexslt_xpath::chvalid::{is_combining, is_digit, is_extender, is_letter};

use super::parser::is_char;
use errors::code;
pub use errors::{HtmlError, Source, Turned, Turns};

pub mod builder;
/// The mid-parse encoding switch's resolution layer.
pub mod encoding;
mod errors;
pub mod tables;

/// `HTML_PARSER_BUFFER_SIZE` (HTMLparser.c:40) — the name buffer cap; a name
/// longer than this is TRUNCATED at 100 chars (the C loop simply stops).
pub const HTML_NAME_LIMIT: usize = 100;

/// `XML_MAX_TEXT_LENGTH` (parserInternals.h:41), which XML_PARSE_HUGE raises.
pub const ATTR_VALUE_MAX: usize = 10_000_000;

thread_local! {
    /// Whether the document being read has XML_PARSE_HUGE. A document can be read by several parsers one after the
    /// other, so it is not a field of one.
    static HUGE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Run `read` with or without the limits that XML_PARSE_HUGE lifts.
fn with_huge<T>(huge: bool, read: impl FnOnce() -> T) -> T {
    let before = HUGE.replace(huge);
    let answer = read();
    HUGE.set(before);
    answer
}

/// How long a text, a comment, a processing instruction or an attribute value may be (parserInternals.h:41-49).
fn max_length() -> usize {
    if HUGE.get() {
        1_000_000_000
    } else {
        ATTR_VALUE_MAX
    }
}

/// `XML_MAX_NAME_LENGTH` (parserInternals.h:60) — the `htmlParseNameComplex`
/// cap (bytes); longer is a fatal XML_ERR_NAME_TOO_LONG.
pub const NAME_MAX: usize = 50_000;

/// IS_BLANK_CH (chvalid.h:88-93, `xmlIsBlank_ch`): space, tab, LF, CR —
/// NO form feed.
pub(crate) fn is_blank_ch(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | b'\r')
}

/// `htmlSkipBlankChars` (HTMLparser.c:584) — the position after the run of
/// IS_BLANK_CH chars starting at `pos`.
pub fn skip_blanks(s: &str, pos: usize) -> usize {
    let b = s.as_bytes();
    let mut p = pos;
    while p < b.len() && is_blank_ch(b[p]) {
        p += 1;
    }
    p
}

fn ascii_string(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).expect("ASCII-only name bytes")
}

/// `htmlParseHTMLName` (HTMLparser.c:2562) — a tag or attribute name,
/// LOWERCASED (HTML names are case-insensitive). First char: ASCII letter,
/// `_`, `:` or `.`; the rest adds digits and `-`. At most [`HTML_NAME_LIMIT`]
/// chars are consumed. `None` = invalid first char (the C raises the FATAL
/// XML_ERR_NAME_REQUIRED at its call sites).
pub fn parse_html_name(s: &str, pos: usize) -> Option<(String, usize)> {
    let b = s.as_bytes();
    let c0 = *b.get(pos)?;
    if !matches!(c0, b'a'..=b'z' | b'A'..=b'Z' | b'_' | b':' | b'.') {
        return None;
    }
    let mut out: Vec<u8> = Vec::new();
    let mut p = pos;
    while p < b.len() && out.len() < HTML_NAME_LIMIT {
        let c = b[p];
        if matches!(c, b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b':' | b'-' | b'_' | b'.') {
            out.push(c.to_ascii_lowercase());
            p += 1;
        } else {
            break;
        }
    }
    Some((ascii_string(&out), p))
}

/// `htmlParseHTMLName_nonInvasive` (HTMLparser.c:2601) — the LOOK-AHEAD
/// variant `htmlParseContent` uses to test auto-close before consuming
/// anything. `lt_pos` is the position of the `<`; the name starts at
/// `lt_pos + 1`. First char: ASCII letter, `_` or `:` (NO `.`); the rest:
/// letters, digits, `:`, `-`, `_` (NO `.`). Same [`HTML_NAME_LIMIT`].
/// `None` = the first char is not a name start.
pub fn parse_html_name_non_invasive(s: &str, lt_pos: usize) -> Option<String> {
    let b = s.as_bytes();
    let start = lt_pos + 1;
    let c0 = *b.get(start)?;
    if !matches!(c0, b'a'..=b'z' | b'A'..=b'Z' | b'_' | b':') {
        return None;
    }
    let mut out: Vec<u8> = Vec::new();
    let mut p = start;
    while p < b.len() && out.len() < HTML_NAME_LIMIT {
        let c = b[p];
        if matches!(c, b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b':' | b'-' | b'_') {
            out.push(c.to_ascii_lowercase());
            p += 1;
        } else {
            break;
        }
    }
    Some(ascii_string(&out))
}

/// Result of [`parse_name`] — the parsed name and the position just past it.
/// `None` = the C returned NULL (fatal NAME_TOO_LONG, or the buffer-end /
/// first-char rejections below).
///
/// `htmlParseName` (HTMLparser.c:2630) + `htmlParseNameComplex` (:2666) —
/// the entity-name scanner, CASE-SENSITIVE. Two paths as in the C:
/// * the ASCII accelerator: first char `[a-zA-Z_:]`, then `[a-zA-Z0-9_:.-]`;
///   a name running to the END OF INPUT yields `None` (the C's
///   `in == ctxt->input->end` check — no fall-through to the complex path),
///   and a name whose next byte is >= 0x80 falls through to the complex
///   path, which rescans from the start over Unicode classes;
/// * the complex path: first char IS_LETTER | `_` | `:` (space, `>` and `/`
///   are rejected), then IS_LETTER | IS_DIGIT | `.` | `-` | `_` | `:` |
///   IS_COMBINING | IS_EXTENDER until one of space/`>`/`/` or a non-member;
///   more than [`NAME_MAX`] bytes is the fatal XML_ERR_NAME_TOO_LONG.
pub fn parse_name(s: &str, pos: usize) -> Option<(String, usize)> {
    let b = s.as_bytes();
    if let Some(&c0) = b.get(pos) {
        if c0.is_ascii_alphabetic() || c0 == b'_' || c0 == b':' {
            let mut p = pos + 1;
            while p < b.len()
                && (b[p].is_ascii_alphanumeric() || matches!(b[p], b'_' | b'-' | b':' | b'.'))
            {
                p += 1;
            }
            if p == b.len() {
                return None;
            }
            if b[p] != 0 && b[p] < 0x80 {
                return Some((ascii_string(&b[pos..p]), p));
            }
            // A next byte >= 0x80 falls through to the complex path.
        }
    }
    parse_name_complex(s, pos)
}

/// [`parse_name`] with the places where the encoding changes. Reading a character there moves
/// libxml2's buffer, after which it starts the name again from where it is (HTMLparser.c:2697):
/// what it had read of the name is lost. Also answers where the cursor is without a name, and what the
/// bytes that are no UTF-8 have caused.
fn parse_name_at(s: &str, pos: usize, turns: Turns) -> (Option<String>, usize, Turned) {
    let found = parse_name(s, pos);
    let turn = turns.flow.or(turns.not_utf8).filter(|at| *at >= pos);
    let end = found.as_ref().map_or(pos, |(_, end)| *end);
    let Some(at) = turn.filter(|at| *at <= end) else {
        return match found {
            Some((name, end)) => (Some(name), end, Turned::No),
            None => (None, pos, Turned::No),
        };
    };
    if turns.flow.is_none() {
        // The character that was wrong is two bytes now, and what is read first is the first of them
        // alone, which looks like a letter. In front of a name libxml2 starts again behind it, where
        // the second byte is no letter (HTMLparser.c:2690-2702).
        if at == pos {
            return (None, pos, Turned::Half);
        }
        return match parse_name_complex(s, at) {
            Some((name, end)) => (Some(name), end, Turned::Whole),
            None => (None, at, Turned::Whole),
        };
    }
    let mut again = at;
    if at == pos {
        // The place was noted before the first character was read.
        if found.is_none() {
            return (None, pos, Turned::No);
        }
        again += s[at..].chars().next().map_or(0, char::len_utf8);
    }
    match parse_name_complex(s, again) {
        Some((name, end)) => (Some(name), end, Turned::No),
        None => (None, again, Turned::No),
    }
}

fn parse_name_complex(s: &str, pos: usize) -> Option<(String, usize)> {
    // CUR_CHAR at EOF is 0, which the first-char check rejects.
    let (first, _, _) = name_char_at(s, pos)?;
    if first == ' ' || first == '>' || first == '/' {
        return None;
    }
    if !(is_letter(first) || first == '_' || first == ':') {
        return None;
    }
    let mut end = pos;
    let mut len = 0usize;
    let mut marked = false;
    while let Some((c, size, copied)) = name_char_at(s, end) {
        if c == ' ' || c == '>' || c == '/' {
            break;
        }
        if !(is_letter(c)
            || is_digit(c)
            || c == '.'
            || c == '-'
            || c == '_'
            || c == ':'
            || is_combining(c)
            || is_extender(c))
        {
            break;
        }
        len += copied;
        if len > NAME_MAX {
            return None; // fatal XML_ERR_NAME_TOO_LONG
        }
        marked |= size != copied;
        end += size;
    }
    let mut name = s[pos..end].to_string();
    if marked {
        // The name is copied byte by byte, so an attribute value keeps such a byte too.
        name = name.replace(
            crate::serialize::MARKER_PREFIX,
            &crate::serialize::KEEP_PREFIX.to_string(),
        );
    }
    Some((name, end))
}

/// The character at `pos`, its length in `s` and its length in the C's buffer. A byte that is no
/// UTF-8 behind an encoder counts as the character with its number ([`crate::serialize::raw_marker`]).
fn name_char_at(s: &str, pos: usize) -> Option<(char, usize, usize)> {
    let mut chars = s.get(pos..)?.chars();
    let c = chars.next()?;
    if c == crate::serialize::MARKER_PREFIX {
        if let Some(byte) = chars.next().filter(|c| ('\u{80}'..='\u{FF}').contains(c)) {
            return Some((byte, c.len_utf8() + byte.len_utf8(), 1));
        }
    }
    Some((c, c.len_utf8(), c.len_utf8()))
}

/// Result of [`parse_char_ref`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CharRefScan {
    /// The character the C emits: the parsed value when IS_CHAR(value) holds,
    /// 0 otherwise ("invalid xmlChar value" / "value too large", both fatal).
    /// A MID-LOOP error still yields this value (`&#x21g;` → 0x21).
    pub value: u32,
    /// Any htmlParseErr* was raised — wellFormed would be 0, so the
    /// structural layer rejects the document.
    pub errors: Vec<HtmlError>,
    /// Byte position just past the consumed text (the ';' when the loop
    /// reached it; a mid-loop break leaves it unconsumed).
    pub end: usize,
}

/// `htmlParseCharRef` (HTMLparser.c:3593) — `pos` points at the `&`.
/// Hex form: `&#x`/`&#X` then [0-9a-fA-F]; decimal form: `&#` then [0-9].
/// The accumulation stops at 0x110000 (the C's `val < 0x110000` guard); a
/// non-digit/non-hex char raises the FATAL INVALID_HEX/DEC_CHARREF and
/// breaks; the trailing ';' is consumed only when present. The final
/// IS_CHAR check maps every rejected value (0, 0xB, 0xC, surrogates,
/// > 0x10FFFF, …) to 0 + fatal.
pub fn parse_char_ref(s: &str, pos: usize) -> CharRefScan {
    let b = s.as_bytes();
    let mut errors = Vec::new();
    let mut val: u32 = 0;
    let mut p = pos;
    if s[p..].starts_with("&#x") || s[p..].starts_with("&#X") {
        p += 3;
        loop {
            match b.get(p) {
                Some(&c) if c.is_ascii_hexdigit() => {
                    if val < 0x110000 {
                        val = val * 16 + hex_val(c);
                    }
                    p += 1;
                }
                Some(b';') => break,
                // EOF or any non-hex char: fatal, break, ';' NOT consumed.
                _ => {
                    let msg = "htmlParseCharRef: missing semicolon";
                    errors.push(HtmlError::new(code::INVALID_HEX_CHARREF, p, msg));
                    break;
                }
            }
        }
    } else if s[p..].starts_with("&#") {
        p += 2;
        loop {
            match b.get(p) {
                Some(&c) if c.is_ascii_digit() => {
                    if val < 0x110000 {
                        val = val * 10 + u32::from(c - b'0');
                    }
                    p += 1;
                }
                Some(b';') => break,
                _ => {
                    let msg = "htmlParseCharRef: missing semicolon";
                    errors.push(HtmlError::new(code::INVALID_DEC_CHARREF, p, msg));
                    break;
                }
            }
        }
    } else {
        // INVALID_CHARREF — nothing consumed. Unreachable from the C's
        // callers, which check `NXT(1) == '#'` first (htmlParseReference).
        return CharRefScan {
            value: 0,
            errors: vec![HtmlError::new(
                code::INVALID_CHARREF,
                pos,
                "htmlParseCharRef: invalid value",
            )],
            end: pos,
        };
    }
    if b.get(p) == Some(&b';') {
        p += 1;
    }
    if is_char(val) {
        CharRefScan {
            value: val,
            errors,
            end: p,
        }
    } else {
        // val >= 0x110000 → "value too large"; else → "invalid xmlChar value"
        let mut error = HtmlError::new(code::INVALID_CHAR, p, "");
        if val >= 0x110000 {
            error.message = "htmlParseCharRef: value too large".into();
        } else {
            error.message = format!("htmlParseCharRef: invalid xmlChar value {val}");
            error.number = val;
        }
        errors.push(error);
        CharRefScan {
            value: 0,
            errors,
            end: p,
        }
    }
}

fn hex_val(c: u8) -> u32 {
    match c {
        b'0'..=b'9' => u32::from(c - b'0'),
        b'a'..=b'f' => u32::from(c - b'a') + 10,
        _ => u32::from(c - b'A') + 10,
    }
}

/// Result of [`parse_entity_ref`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntityRefScan {
    /// `Some(value)` ONLY when the name is in [`tables::ENTITIES`] AND a ';'
    /// followed it — the C looks up and consumes the ';' only behind one.
    pub value: Option<u32>,
    /// The parsed name; `None` = the fatal XML_ERR_NAME_REQUIRED "no name".
    pub name: Option<String>,
    /// NAME_REQUIRED or ENTITYREF_SEMICOL_MISSING was raised (both fatal).
    pub errors: Vec<HtmlError>,
    /// Byte position past the consumed text: '&' + name, plus the ';' ONLY
    /// when the entity was found (`if (ent != NULL) NEXT`, :2913-2914).
    pub end: usize,
    /// What bytes that are no UTF-8 have caused.
    pub(super) turned: Turned,
}

/// `htmlParseEntityRef` (HTMLparser.c:2887) — `pos` points at the `&`.
/// The name goes through [`parse_name`] (case-SENSITIVE); a ';' that is
/// present triggers the [`entity_value`] lookup, and the ';' is consumed
/// ONLY for a known entity. A missing ';' is the fatal
/// ENTITYREF_SEMICOL_MISSING; an unknown name is NOT an error — the C emits
/// "&" + name verbatim (htmlParseReference :4291-4305).
pub fn parse_entity_ref(s: &str, pos: usize, turns: Turns) -> EntityRefScan {
    let b = s.as_bytes();
    if b.get(pos) != Some(&b'&') {
        // The C only fires on '&'; nothing consumed, no error raised.
        return EntityRefScan {
            value: None,
            name: None,
            errors: Vec::new(),
            end: pos,
            turned: Turned::No,
        };
    }
    let (name, p, turned) = parse_name_at(s, pos + 1, turns);
    let mut errors = turned.errors(turns);
    errors.extend(errors::marked(s, pos + 1, p));
    match name {
        None => {
            let mut error = HtmlError::new(code::NAME_REQUIRED, p, "htmlParseEntityRef: no name");
            error.behind = (turned == Turned::Half).then_some(1);
            errors.push(error);
            EntityRefScan {
                value: None,
                name: None,
                errors,
                end: p,
                turned,
            }
        }
        Some(name) => {
            if b.get(p) == Some(&b';') {
                match entity_value(&name) {
                    Some(v) => EntityRefScan {
                        value: Some(v),
                        name: Some(name),
                        errors,
                        end: p + 1,
                        turned,
                    },
                    None => EntityRefScan {
                        value: None,
                        name: Some(name),
                        errors,
                        end: p,
                        turned,
                    },
                }
            } else {
                errors.push(HtmlError::new(
                    code::ENTITYREF_SEMICOL_MISSING,
                    p,
                    "htmlParseEntityRef: expecting ';'",
                ));
                EntityRefScan {
                    value: None,
                    name: Some(name),
                    errors,
                    end: p,
                    turned,
                }
            }
        }
    }
}

/// The number at `pos` that is no character, so that a `String` can't hold it: a lone surrogate or a number over
/// U+10FFFF. Its bytes are there as marked bytes (see [`crate::serialize::raw_marker_keep`]).
fn no_char_at(s: &str, pos: usize) -> Option<u32> {
    let mut chars = s.get(pos..)?.chars();
    let mut byte = || {
        let marked = chars.next() == Some(crate::serialize::KEEP_PREFIX);
        chars
            .next()
            .filter(|_| marked)
            .and_then(|c| u8::try_from(c).ok())
    };
    let lead = byte()?;
    let mut bytes = vec![lead, byte()?, byte()?];
    if lead >= 0xF0 {
        bytes.push(byte()?);
    }
    no_char(&bytes)
}

/// The number that starts `bytes` when it is a lone surrogate or over U+10FFFF.
fn no_char(bytes: &[u8]) -> Option<u32> {
    match bytes {
        [0xED, a @ 0xA0..=0xBF, b @ 0x80..=0xBF, ..] => {
            Some(0xD000 | u32::from(a & 0x3F) << 6 | u32::from(b & 0x3F))
        }
        [
            lead @ 0xF4..=0xF7,
            a @ 0x80..=0xBF,
            b @ 0x80..=0xBF,
            c @ 0x80..=0xBF,
            ..,
        ] => {
            let number = u32::from(lead & 7) << 18
                | u32::from(a & 0x3F) << 12
                | u32::from(b & 0x3F) << 6
                | u32::from(c & 0x3F);
            (number > 0x10_FFFF).then_some(number)
        }
        _ => None,
    }
}

/// The number of bytes of such a number in UTF-8.
fn no_char_bytes(number: u32) -> usize {
    if number > 0xFFFF { 4 } else { 3 }
}

/// The length of such a number in a `String`: every byte is a prefix and a character.
fn no_char_length(number: u32) -> usize {
    no_char_bytes(number) * 6
}

/// Result of [`parse_att_value`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttValueScan {
    /// The decoded value with entities expanded. `None` = the fatal
    /// "attribute value too long" (the C returns NULL). A failed char ref
    /// wrote a NUL into the C buffer: the value is TRUNCATED at that point
    /// and the prefix collected so far is returned.
    pub value: Option<String>,
    /// ATTRIBUTE_NOT_FINISHED (unclosed quote / too long) was raised.
    pub errors: Vec<HtmlError>,
    /// Byte position past the value AND its closing quote (quoted form);
    /// past the value for the unquoted form (the caller skips blanks).
    pub end: usize,
}

fn char_of(v: u32) -> char {
    char::from_u32(v).expect("IS_CHAR-validated value")
}

/// `htmlParseAttValue` (HTMLparser.c:2937) + `htmlParseHTMLAttribute`
/// (:2732) — `pos` points at the value's first char. The quote is picked
/// from that char (`"` or `'`); without one the value is UNQUOTED and stops
/// at `>`, an IS_BLANK_CH char or EOF (an HTMLism). Entities expand:
/// `&#..;` through [`parse_char_ref`], `&name;` through [`parse_entity_ref`]
/// (a failed char ref truncates — the C's NUL byte; an unknown entity emits
/// "&" + name and its ';' stays in the stream, so the loop copies it
/// literally). Over [`max_length`] bytes: fatal, `None`.
///
/// A MIDDLE NUL byte in the raw input ends the scan WITHOUT being consumed — the C's loop condition
/// is `while ((CUR != 0) && (CUR != stop))` (:2757), and a raw NUL reads as 0 there just like at
/// the real end. The value is the prefix before it and the cursor stays ON the NUL: for a QUOTED
/// value the closing-quote check fails → ATTRIBUTE_NOT_FINISHED (fatal), for an UNQUOTED one there
/// is no error (the buffer is non-NULL). The content loop then ends the parse at the NUL (probed:
/// `<p a="x\0y">z</p>` → a="x", no text node).
pub fn parse_att_value(s: &str, pos: usize, mut turns: Turns) -> AttValueScan {
    let b = s.as_bytes();
    let mut p = pos;
    let mut errors = Vec::new();
    let quote = match b.get(p) {
        Some(b'"') => Some('"'),
        Some(b'\'') => Some('\''),
        _ => None,
    };
    if quote.is_some() {
        p += 1;
    }
    let mut out = String::new();
    // The C's buffer usage (out - buffer) keeps growing past a NUL
    // truncation, so the length check counts every byte appended.
    let mut buf_len = 0usize;
    let mut truncated = false;
    while p < b.len() {
        if b[p] == 0 {
            // CUR == 0 (:2757) — a middle NUL ends the scan, NOT consumed.
            break;
        }
        let c = s[p..].chars().next().expect("p < s.len()");
        if Some(c) == quote {
            break;
        }
        // xmlIsBlankQ answers 0 for c >= 0x100 (chvalid.h:96-99) — the
        // `c as u8` truncation must NOT happen there.
        if quote.is_none() && (c == '>' || matches!(c, ' ' | '\t' | '\n' | '\r')) {
            break;
        }
        if c == '&' {
            if s[p + 1..].starts_with('#') {
                let scan = parse_char_ref(s, p);
                p = scan.end;
                errors.extend(scan.errors);
                if scan.value == 0 {
                    // The C wrote a NUL byte: the string ends there.
                    truncated = true;
                    buf_len += 1;
                } else {
                    let ch = char_of(scan.value);
                    if !truncated {
                        out.push(ch);
                    }
                    buf_len += ch.len_utf8();
                }
            } else {
                let scan = parse_entity_ref(s, p, turns);
                p = scan.end;
                errors.extend(scan.errors);
                if scan.turned != Turned::No {
                    turns.not_utf8 = None;
                }
                match &scan.name {
                    None => {
                        let half = scan.turned == Turned::Half;
                        // The other half counts as a character (HTMLparser.c:570-573).
                        let rest = half.then(|| char::from(b[p + 1]));
                        if half {
                            errors.push(HtmlError::turned(p, true));
                            p += s[p..].chars().next().map_or(1, char::len_utf8);
                        }
                        if !truncated {
                            out.push('&');
                            out.extend(rest);
                        }
                        buf_len += 1 + rest.map_or(0, char::len_utf8);
                    }
                    Some(name) => match scan.value {
                        Some(v) => {
                            let ch = char_of(v);
                            if !truncated {
                                out.push(ch);
                            }
                            buf_len += ch.len_utf8();
                        }
                        None => {
                            if !truncated {
                                out.push('&');
                                out.push_str(name);
                            }
                            buf_len += 1 + name.len();
                        }
                    },
                }
            }
        } else if turns.not_utf8 == Some(p) {
            // The bytes from here on are Latin-1 all of a sudden, and libxml2 goes on with the
            // first byte of what this one became (HTMLparser.c:570-573): both count as
            // characters.
            for &byte in &b[p..p + c.len_utf8()] {
                if !truncated {
                    out.push(char::from(byte));
                }
                buf_len += 2;
            }
            p += c.len_utf8();
        } else {
            let wrong = no_char_at(s, p);
            let wrong = wrong.or((c > '\x7f' && !is_char(c as u32)).then_some(c as u32));
            if let Some(char) = wrong {
                let msg = format!("Char 0x{char:X} out of allowed range");
                let mut error = HtmlError::new(code::INVALID_CHAR, p, msg);
                error.number = char;
                errors.push(error);
            }
            if c == crate::serialize::MARKER_PREFIX {
                errors.extend(errors::marked(s, p, p));
            }
            if !truncated {
                out.push(c);
            }
            buf_len += c.len_utf8();
            p += c.len_utf8();
        }
        if buf_len > max_length() {
            let at = |code, msg| HtmlError::new(code, p, msg);
            errors.push(at(code::ATTRIBUTE_NOT_FINISHED, "attribute value too long"));
            // The cursor may stand at the end of the value (HTMLparser.c:2895-2910).
            let closed = quote.is_some_and(|q| b.get(p) == Some(&(q as u8)));
            if !closed {
                errors.push(match quote {
                    Some('"') => at(code::ATTRIBUTE_NOT_FINISHED, "AttValue: \" expected"),
                    Some(_) => at(code::ATTRIBUTE_NOT_FINISHED, "AttValue: ' expected"),
                    None => at(code::ATTRIBUTE_WITHOUT_VALUE, "AttValue: no value found"),
                });
            }
            p += usize::from(closed);
            return AttValueScan {
                value: None,
                errors,
                end: p,
            };
        }
    }
    if let Some(q) = quote {
        if b.get(p) == Some(&(q as u8)) {
            p += 1;
        } else {
            // EOF before the closing quote: fatal ATTRIBUTE_NOT_FINISHED,
            // but the C still returns the collected value.
            let msg = format!("AttValue: {q} expected");
            errors.push(HtmlError::new(code::ATTRIBUTE_NOT_FINISHED, p, msg));
        }
    }
    // Unquoted: the C's ATTRIBUTE_WITHOUT_VALUE fires only when the value
    // scan returned NULL — that happens on "too long" only, already handled.
    AttValueScan {
        value: Some(out),
        errors,
        end: p,
    }
}

/// `htmlCheckAutoClose` (HTMLparser.c:1463) — is the `new_tag`'s start one
/// of the registered implicit closers of `old_tag`? The C `bsearch`es the
/// sorted [`tables::START_CLOSE`]; the pairs are unique, so the linear scan
/// answers identically.
pub fn is_auto_close(new_tag: &str, old_tag: &str) -> bool {
    tables::START_CLOSE
        .iter()
        .any(|(o, n)| *o == old_tag && *n == new_tag)
}

/// `htmlGetEndPriority` (HTMLparser.c:1428) — the end-tag priority; an
/// unknown name gets the table's NULL-entry priority, 100. Case-SENSITIVE
/// (`xmlStrEqual`); callers pass lowercased names.
pub fn end_priority(name: &str) -> i32 {
    tables::END_PRIORITY
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, p)| *p)
        .unwrap_or(100)
}

/// `htmlEntityLookup` (HTMLparser.c:2086) — CASE-SENSITIVE linear scan,
/// first match wins.
pub fn entity_value(name: &str) -> Option<u32> {
    tables::ENTITIES
        .iter()
        .find(|(_, n)| *n == name)
        .map(|(v, _)| *v)
}

/// The `empty` flag of `htmlTagLookup` (HTMLparser.c:1416) over the
/// html40ElementTable copy in serialize.rs. The C bsearches
/// case-insensitively; callers pass the lowercased name `htmlParseHTMLName`
/// produces, so the exact match answers identically.
pub fn html_tag_is_empty(name: &str) -> bool {
    crate::serialize::html_tag_is_empty(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_entity_ref(s: &str, pos: usize) -> EntityRefScan {
        super::parse_entity_ref(s, pos, Turns::default())
    }

    fn parse_att_value(s: &str, pos: usize) -> AttValueScan {
        super::parse_att_value(s, pos, Turns::default())
    }

    impl CharRefScan {
        fn fatal(&self) -> bool {
            !self.errors.is_empty()
        }
    }

    impl EntityRefScan {
        fn fatal(&self) -> bool {
            !self.errors.is_empty()
        }
    }

    impl AttValueScan {
        fn fatal(&self) -> bool {
            !self.errors.is_empty()
        }
    }

    // ---- tables ----------------------------------------------------------

    #[test]
    fn start_close_table() {
        assert_eq!(tables::START_CLOSE.len(), 249);
        // Verified pairs from HTMLparser.c:1061-1311.
        assert!(is_auto_close("a", "a")); // :1062
        assert!(is_auto_close("td", "a")); // :1065 {"a","td"} — new "td" closes old "a"
        assert!(is_auto_close("li", "li")); // :1202
        assert!(is_auto_close("p", "p")); // :1248
        assert!(is_auto_close("td", "td")); // :1278
        assert!(is_auto_close("tr", "tr")); // :1294
        assert!(is_auto_close("div", "p")); // :1230 {"p","div"}
        assert!(is_auto_close("a", "head")); // :1139 {"head","a"}
        // NOT in the table.
        assert!(!is_auto_close("div", "div"));
        assert!(!is_auto_close("p", "div")); // {"div","p"} is absent
        assert!(!is_auto_close("script", "script"));
    }

    #[test]
    fn end_priority_table() {
        assert_eq!(tables::END_PRIORITY.len(), 11);
        assert_eq!(end_priority("div"), 150);
        assert_eq!(end_priority("td"), 160);
        assert_eq!(end_priority("th"), 160);
        assert_eq!(end_priority("tr"), 170);
        assert_eq!(end_priority("thead"), 180);
        assert_eq!(end_priority("table"), 190);
        assert_eq!(end_priority("head"), 200);
        assert_eq!(end_priority("body"), 200);
        assert_eq!(end_priority("html"), 220);
        // The NULL entry's priority is the default for unknown names.
        assert_eq!(end_priority("p"), 100);
        assert_eq!(end_priority("nosuch"), 100);
        assert_eq!(tables::NO_CONTENT_ELEMENTS, vec!["html", "head"]);
    }

    #[test]
    fn entity_table() {
        assert_eq!(tables::ENTITIES.len(), 253);
        assert_eq!(entity_value("quot"), Some(34));
        assert_eq!(entity_value("amp"), Some(38));
        assert_eq!(entity_value("apos"), Some(39));
        assert_eq!(entity_value("lt"), Some(60));
        assert_eq!(entity_value("gt"), Some(62));
        assert_eq!(entity_value("nbsp"), Some(160));
        assert_eq!(entity_value("copy"), Some(169));
        assert_eq!(entity_value("diams"), Some(9830));
        // Case-SENSITIVE lookup.
        assert_eq!(entity_value("AMP"), None);
        assert_eq!(entity_value("NBSP"), None);
        assert_eq!(entity_value("foo"), None);
    }

    #[test]
    fn empty_element_table() {
        // The 13 empty elements of html40ElementTable (the copy).
        for n in [
            "area", "base", "basefont", "br", "col", "frame", "hr", "img", "input", "isindex",
            "link", "meta", "param",
        ] {
            assert!(html_tag_is_empty(n), "{n} is empty");
        }
        for n in ["p", "div", "span", "script", "style", "td", "li", "a"] {
            assert!(!html_tag_is_empty(n), "{n} is not empty");
        }
        assert!(!html_tag_is_empty("nosuch"));
    }

    // ---- primitives ------------------------------------------------------

    #[test]
    fn skip_blanks_is_blank_ch() {
        assert_eq!(skip_blanks(" \t\r\nx", 0), 4);
        // NO form feed.
        assert_eq!(skip_blanks("\u{000C} x", 0), 0);
        assert_eq!(skip_blanks("abc", 0), 0);
        assert_eq!(skip_blanks("  ", 0), 2);
        assert_eq!(skip_blanks("ab cd", 2), 3);
    }

    #[test]
    fn html_name_lowercases_and_caps_at_100() {
        assert_eq!(parse_html_name("<DIV>", 1), Some(("div".to_string(), 4)));
        assert_eq!(
            parse_html_name("<a-b_c:d.e>", 1),
            Some(("a-b_c:d.e".to_string(), 10))
        );
        // '.' IS a valid first char here (unlike the look-ahead variant).
        assert_eq!(parse_html_name("<.x>", 1), Some((".x".to_string(), 3)));
        // A digit first char is invalid (the C raises NAME_REQUIRED).
        assert_eq!(parse_html_name("<0x>", 1), None);
        assert_eq!(parse_html_name("< x>", 1), None);
        // The 100-char cap TRUNCATES; the rest stays in the input.
        let long = "a".repeat(150);
        let (name, end) = parse_html_name(&long, 0).unwrap();
        assert_eq!(name.len(), HTML_NAME_LIMIT);
        assert_eq!(end, HTML_NAME_LIMIT);
    }

    #[test]
    fn html_name_non_invasive_lookahead() {
        assert_eq!(parse_html_name_non_invasive("<p", 0).as_deref(), Some("p"));
        assert_eq!(
            parse_html_name_non_invasive("<DIV>", 0).as_deref(),
            Some("div")
        );
        // No '.' as first char...
        assert_eq!(parse_html_name_non_invasive("<.x>", 0), None);
        // ...and none in the body: the scan stops AT the '.'.
        assert_eq!(
            parse_html_name_non_invasive("<a.b>", 0).as_deref(),
            Some("a")
        );
        assert_eq!(parse_html_name_non_invasive("<0>", 0), None);
        assert_eq!(parse_html_name_non_invasive("<", 0), None);
    }

    #[test]
    fn name_scanner_accelerator() {
        // Case-SENSITIVE.
        assert_eq!(parse_name("amp;", 0), Some(("amp".to_string(), 3)));
        assert_eq!(parse_name("AMP;", 0), Some(("AMP".to_string(), 3)));
        assert_eq!(
            parse_name("a-b.c:d_e;", 0),
            Some(("a-b.c:d_e".to_string(), 9))
        );
        // A name at the very END of input is None (the C's in == end check).
        assert_eq!(parse_name("amp", 0), None);
        assert_eq!(parse_name("amp ", 0), Some(("amp".to_string(), 3)));
        // A digit first char: the accelerator skips, the complex path rejects.
        assert_eq!(parse_name("0x", 0), None);
        // Rejected first chars.
        assert_eq!(parse_name("  x", 0), None);
        assert_eq!(parse_name(">x", 0), None);
        assert_eq!(parse_name("/x", 0), None);
        assert_eq!(parse_name(";", 0), None);
    }

    #[test]
    fn name_scanner_complex_unicode() {
        // Next byte >= 0x80 → the complex path rescans from the start.
        // U+00E9 (é) is IS_BASECHAR → IS_LETTER.
        assert_eq!(
            parse_name("amp\u{e9};", 0),
            Some(("amp\u{e9}".to_string(), 5))
        );
        // Unicode first char directly.
        assert_eq!(parse_name("\u{e9};", 0), Some(("\u{e9}".to_string(), 2)));
        // A combining mark extends the name ('a' 1 byte + U+0301 2 bytes).
        assert_eq!(
            parse_name("a\u{0301};", 0),
            Some(("a\u{0301}".to_string(), 3))
        );
    }

    #[test]
    fn char_ref_ok() {
        let dec = parse_char_ref("&#38;", 0);
        assert_eq!((dec.value, dec.fatal(), dec.end), (38, false, 5));
        let hex = parse_char_ref("&#x26;", 0);
        assert_eq!((hex.value, hex.fatal(), hex.end), (38, false, 6));
        let hexu = parse_char_ref("&#X26;", 0);
        assert_eq!((hexu.value, hexu.fatal(), hexu.end), (38, false, 6));
        // The maximum valid code point (a noncharacter IS_CHAR accepts).
        let max = parse_char_ref("&#1114111;", 0);
        assert_eq!((max.value, max.fatal()), (1114111, false));
    }

    #[test]
    fn char_ref_errors() {
        // No ';' at EOF: fatal, but the value survives when IS_CHAR.
        let eof = parse_char_ref("&#38", 0);
        assert_eq!((eof.value, eof.fatal(), eof.end), (38, true, 4));
        // Mid-loop invalid hex char: fatal AND the partial value survives;
        // the offending char is NOT consumed (no ';' followed it).
        let mixed = parse_char_ref("&#x21g;", 0);
        assert_eq!((mixed.value, mixed.fatal(), mixed.end), (0x21, true, 5));
        // Non-IS_CHAR values: fatal, value 0.
        let nul = parse_char_ref("&#0;", 0);
        assert_eq!((nul.value, nul.fatal()), (0, true));
        let vtab = parse_char_ref("&#11;", 0); // 0xB
        assert_eq!((vtab.value, vtab.fatal()), (0, true));
        let surrogate = parse_char_ref("&#xD800;", 0);
        assert_eq!((surrogate.value, surrogate.fatal()), (0, true));
        // Too large (0x110000).
        let big = parse_char_ref("&#1114112;", 0);
        assert_eq!((big.value, big.fatal()), (0, true));
        // Empty: '&#;' → val 0 → fatal.
        let empty = parse_char_ref("&#;", 0);
        assert_eq!((empty.value, empty.fatal(), empty.end), (0, true, 3));
        // Not '&#...' at all: fatal, nothing consumed.
        let bad = parse_char_ref("&amp;", 0);
        assert_eq!((bad.value, bad.fatal(), bad.end), (0, true, 0));
    }

    #[test]
    fn entity_ref_known() {
        let amp = parse_entity_ref("&amp;", 0);
        assert_eq!(amp.value, Some(38));
        assert_eq!(amp.name.as_deref(), Some("amp"));
        assert!(!amp.fatal());
        assert_eq!(amp.end, 5); // the ';' IS consumed
        let nbsp = parse_entity_ref("&nbsp;", 0);
        assert_eq!((nbsp.value, nbsp.fatal(), nbsp.end), (Some(160), false, 6));
        // Embedded: '<p>&nbsp;</p>' — the ';' at index 8 is consumed.
        let mid = parse_entity_ref("<p>&nbsp;</p>", 3);
        assert_eq!((mid.value, mid.end), (Some(160), 9));
    }

    #[test]
    fn entity_ref_unknown_and_broken() {
        // Unknown entity: NOT fatal, the ';' is NOT consumed, name kept.
        let unk = parse_entity_ref("&foo;", 0);
        assert_eq!(
            (unk.value, unk.name.as_deref(), unk.fatal(), unk.end),
            (None, Some("foo"), false, 4)
        );
        // Case-sensitive: &AMP; is unknown too.
        let up = parse_entity_ref("&AMP;", 0);
        assert_eq!((up.value, up.fatal(), up.end), (None, false, 4));
        // Missing ';': fatal, name kept, ';' position not consumed.
        let nosc = parse_entity_ref("&amp x", 0);
        assert_eq!(
            (nosc.value, nosc.name.as_deref(), nosc.fatal(), nosc.end),
            (None, Some("amp"), true, 4)
        );
        // No name at all: fatal.
        let bare = parse_entity_ref("&", 0);
        assert_eq!(
            (bare.value, bare.name.clone(), bare.fatal(), bare.end),
            (None, None, true, 1)
        );
        let space = parse_entity_ref("& x", 0);
        assert_eq!(
            (space.value, space.name.clone(), space.fatal(), space.end),
            (None, None, true, 1)
        );
    }

    #[test]
    fn att_value_quoted() {
        let q = parse_att_value("\"x y\"", 0);
        assert_eq!(
            (q.value.as_deref(), q.fatal(), q.end),
            (Some("x y"), false, 5)
        );
        let s = parse_att_value("'q'", 0);
        assert_eq!(
            (s.value.as_deref(), s.fatal(), s.end),
            (Some("q"), false, 3)
        );
        // '>' and blanks do NOT stop a quoted value.
        let g = parse_att_value("\"a>b\"", 0);
        assert_eq!((g.value.as_deref(), g.fatal()), (Some("a>b"), false));
        // Unterminated quote at EOF: fatal, but the value is kept.
        let un = parse_att_value("\"x", 0);
        assert_eq!((un.value.as_deref(), un.fatal()), (Some("x"), true));
    }

    #[test]
    fn att_value_unquoted() {
        // Stops at '>' and at blanks (an HTMLism).
        let u = parse_att_value("x y>", 0);
        assert_eq!(
            (u.value.as_deref(), u.fatal(), u.end),
            (Some("x"), false, 1)
        );
        let all = parse_att_value("x>", 0);
        assert_eq!((all.value.as_deref(), all.end), (Some("x"), 1));
        // Empty unquoted value (a boolean attribute): Some(""), no error.
        let b = parse_att_value(">", 0);
        assert_eq!((b.value.as_deref(), b.fatal(), b.end), (Some(""), false, 0));
        let eq = parse_att_value(" >x", 1);
        assert_eq!((eq.value.as_deref(), eq.fatal()), (Some(""), false));
        // EOF right after '=': empty, not an error (ret != NULL).
        let eof = parse_att_value("", 0);
        assert_eq!(
            (eof.value.as_deref(), eof.fatal(), eof.end),
            (Some(""), false, 0)
        );
    }

    #[test]
    fn att_value_stops_at_a_middle_nul() {
        // htmlParseHTMLAttribute's loop condition is `while ((CUR != 0) && (CUR != stop))` (:2757)
        // — a MIDDLE NUL byte in the raw input reads as 0 there, so the scan stops WITHOUT
        // consuming it. Probed, real xsltproc --html. QUOTED: the value is the prefix, the closing
        // quote is never reached → ATTRIBUTE_NOT_FINISHED (fatal), the cursor stays ON the NUL.
        let q = parse_att_value("\"x\0y\"", 0);
        assert_eq!((q.value.as_deref(), q.fatal(), q.end), (Some("x"), true, 2));
        // A NUL as the very first byte: an EMPTY value, still fatal.
        let q0 = parse_att_value("\"\0\"", 0);
        assert_eq!(
            (q0.value.as_deref(), q0.fatal(), q0.end),
            (Some(""), true, 1)
        );
        // UNQUOTED: the C returns a non-NULL buffer → NO error, cursor on the
        // NUL ('>' and blanks after it are never seen).
        let u = parse_att_value("x\0y>", 0);
        assert_eq!(
            (u.value.as_deref(), u.fatal(), u.end),
            (Some("x"), false, 1)
        );
        // The check sits at the TOP of the loop: an entity ahead of the NUL is
        // expanded first, then the raw byte stops the scan — and the NUL still
        // blocks the closing quote, so the QUOTED form stays fatal.
        let r = parse_att_value("\"&amp;\0x\"", 0);
        assert_eq!((r.value.as_deref(), r.fatal(), r.end), (Some("&"), true, 6));
    }

    #[test]
    fn att_value_entities() {
        // &amp; expands; an UNKNOWN entity emits "&"+name and its ';' stays
        // in the stream — the loop then copies the ';' literally; &#65; → A.
        let e = parse_att_value("\"&amp;&foo;&#65;\"", 0);
        assert_eq!(e.value.as_deref(), Some("&&foo;A"));
        assert!(!e.fatal());
        // A failed char ref truncates the value at that point (the C's NUL).
        let t = parse_att_value("\"ab&#x;\"", 0);
        assert_eq!((t.value.as_deref(), t.fatal()), (Some("ab"), true));
        // A mid-loop fatal char ref keeps its partial value (U+0021), and
        // the scan continues: 'g' and ';' are copied literally.
        let m = parse_att_value("\"&#x21g;\"", 0);
        assert_eq!((m.value.as_deref(), m.fatal()), (Some("!g;"), true));
    }
}
