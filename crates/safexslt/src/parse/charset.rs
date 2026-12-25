//! The charsets with one byte for each character that libxml2 leaves to the iconv of the system
//! (encoding.c:1776-1810). The real program on Windows has no iconv, so only the names of
//! [`super::iso_tables`] mean something there.

use crate::parse::charset_tables::{CHARSETS, Charset};
use crate::parse::decode::Encoding;

/// The encoding with this name, in any case.
pub(crate) fn by_name(name: &str) -> Option<Encoding> {
    let lower = name.to_ascii_lowercase();
    let at = CHARSETS
        .iter()
        .position(|set| set.names.contains(&lower.as_str()))?;
    let label = CHARSETS[at].names[0];
    let part = label.strip_prefix("iso-8859-");
    Some(match part.and_then(|n| n.parse().ok()) {
        Some(n) => Encoding::Iso8859x(n),
        None => Encoding::Charset(at as u8),
    })
}

/// The charset behind an [`Encoding::Charset`].
fn set(at: u8) -> &'static Charset {
    &CHARSETS[usize::from(at)]
}

/// The name to show in messages.
pub(crate) fn label(at: u8) -> &'static str {
    set(at).names[0]
}

/// The characters of the bytes from 0x80 of the charset whose first name is `label`.
pub(crate) fn high(label: &str) -> Option<&'static [u16; 128]> {
    let set = CHARSETS.iter().find(|set| set.names[0] == label)?;
    Some(&set.high)
}

/// Convert `bytes` to UTF-8. The number is where the first byte without a character stands, if there is one;
/// the text ends before it.
pub(crate) fn decode(at: u8, bytes: &[u8]) -> (Vec<u8>, Option<usize>) {
    let set = set(at);
    let mut out = String::with_capacity(bytes.len());
    for (i, &byte) in bytes.iter().enumerate() {
        let code = match byte {
            0..0x80 => u16::from(byte),
            _ => set.high[usize::from(byte) - 0x80],
        };
        let Some(c) = char::from_u32(code.into()).filter(|_| code != 0 || byte == 0) else {
            return (out.into_bytes(), Some(i));
        };
        match joined(set, out.chars().next_back(), code) {
            Some(one) => {
                out.pop();
                out.push(one);
            }
            None => out.push(c),
        }
    }
    (out.into_bytes(), None)
}

/// The one character that `before` and the mark `code` are read as.
fn joined(set: &Charset, before: Option<char>, code: u16) -> Option<char> {
    if set.joined.is_empty() {
        return None;
    }
    let before = u16::try_from(u32::from(before?)).ok()?;
    let one = set.joined.iter().find(|j| (j.0, j.1) == (before, code))?;
    char::from_u32(one.2.into())
}

/// Append `c` in the charset. `false` when it has no bytes for it.
pub(crate) fn push(at: u8, c: char, out: &mut Vec<u8>) -> bool {
    if c.is_ascii() {
        out.push(c as u8);
        return true;
    }
    let set = set(at);
    let Ok(code) = u16::try_from(u32::from(c)) else {
        return false;
    };
    if let Some(i) = set.high.iter().position(|high| *high == code) {
        out.push(0x80 + i as u8);
        return true;
    }
    match set.split.iter().find(|(one, _)| *one == code) {
        Some((_, bytes)) => out.extend_from_slice(bytes),
        None => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn charset(name: &str) -> u8 {
        match by_name(name) {
            Some(Encoding::Charset(at)) => at,
            other => panic!("{name}: {other:?}"),
        }
    }

    fn text(name: &str, bytes: &[u8]) -> (String, Option<usize>) {
        let (text, end) = decode(charset(name), bytes);
        (String::from_utf8(text).unwrap(), end)
    }

    #[test]
    fn names_are_found_in_any_case() {
        assert_eq!(charset("KOI8-R"), charset("cskoi8r"));
        assert_eq!(by_name("Latin2"), Some(Encoding::Iso8859x(2)));
        assert_eq!(by_name("cp864"), None);
        assert_eq!(by_name("macroman"), None);
    }

    #[test]
    fn no_name_belongs_to_two_charsets() {
        let mut names: Vec<_> = CHARSETS.iter().flat_map(|set| set.names).collect();
        let all = names.len();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), all);
    }

    #[test]
    fn bytes_become_characters_up_to_the_first_unknown_one() {
        assert_eq!(
            text("koi8-r", b"a\xc1\xc2"),
            ("a\u{430}\u{431}".into(), None)
        );
        assert_eq!(
            text("windows-1253", b"\xe1\xaab"),
            ("\u{3b1}".into(), Some(1))
        );
        assert_eq!(text("cp437", b"\0\x80"), ("\0\u{c7}".into(), None));
    }

    #[test]
    fn marks_join_the_letter_before_them() {
        assert_eq!(
            text("windows-1258", b"a\xecb\xec"),
            ("\u{e1}b\u{301}".into(), None)
        );
        assert_eq!(
            text("windows-1255", b"\xf9\xcc\xd1"),
            ("\u{fb2c}".into(), None)
        );
    }

    #[test]
    fn every_character_goes_back_to_its_byte() {
        for (at, set) in CHARSETS.iter().enumerate() {
            for (i, code) in set
                .high
                .iter()
                .enumerate()
                .filter(|(_, code)| **code >= 0x80)
            {
                let mut out = Vec::new();
                let c = char::from_u32(u32::from(*code)).unwrap();
                assert!(push(at as u8, c, &mut out));
                assert_eq!(out, [0x80 + i as u8], "{} {c:?}", set.names[0]);
            }
        }
    }

    #[test]
    fn a_letter_with_a_mark_is_split_when_it_has_no_byte() {
        let mut out = Vec::new();
        assert!(push(charset("windows-1258"), '\u{e3}', &mut out));
        assert_eq!(out, b"a\xde");
        assert!(!push(charset("windows-1258"), '\u{65e5}', &mut out));
        assert!(!push(charset("koi8-r"), '\u{1f600}', &mut out));
    }
}
