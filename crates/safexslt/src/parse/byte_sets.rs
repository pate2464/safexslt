//! The rarer charsets with one byte for each character: EBCDIC, the national variants of ASCII, old charsets of
//! makers. libxml2 leaves them to the iconv of the system (encoding.c:1776-1810). The real program on Windows has no
//! iconv and knows none of them.

use std::collections::HashMap;
use std::sync::OnceLock;

use crate::parse::byte_tables::{BYTES, Bytes, MORE_NAMES};
use crate::parse::conversion::shown_bytes;
use crate::parse::decode::{Encoding, push_charref};

/// Both directions of a charset.
struct Maps {
    read: Vec<Option<char>>,
    /// The bytes of a character: one, or two of which the second isn't 0.
    write: HashMap<char, [u8; 2]>,
    /// What the pairs mean whose first byte is no character.
    pairs: HashMap<[u8; 2], char>,
}

/// The encoding with this name, in any case.
pub(crate) fn by_name(name: &str) -> Option<Encoding> {
    let lower = name.to_ascii_lowercase();
    let at = BYTES
        .iter()
        .position(|set| set.names.contains(&lower.as_str()))?;
    Some(Encoding::Bytes(at as u8))
}

/// The usual name of a charset that has its table elsewhere.
pub(crate) fn usual_name(name: &str) -> Option<&'static str> {
    let lower = name.to_ascii_lowercase();
    let found = MORE_NAMES
        .iter()
        .find(|(_, more)| more.contains(&lower.as_str()))?;
    Some(found.0)
}

/// The name to show in messages.
pub(crate) fn label(at: u8) -> &'static str {
    BYTES[usize::from(at)].names[0]
}

/// The tables of a charset, made when it is first used.
fn maps(at: u8) -> &'static Maps {
    static MADE: [OnceLock<Maps>; BYTES.len()] = [const { OnceLock::new() }; BYTES.len()];
    MADE[usize::from(at)].get_or_init(|| expand(&BYTES[usize::from(at)]))
}

fn expand(set: &Bytes) -> Maps {
    let read: Vec<Option<char>> = set
        .read
        .iter()
        .flat_map(|part| part.chars())
        .map(|c| (c != '\u{fffd}').then_some(c))
        .collect();
    let mut write = HashMap::new();
    // The first of two bytes with the same character is the one that is written.
    for (byte, c) in (0u8..=255).zip(&read).rev() {
        write.extend(c.map(|c| (c, [byte, 0])));
    }
    let mut pairs = HashMap::new();
    for &(c, bytes) in set.write {
        let Some(c) = char::from_u32(c.into()) else {
            continue;
        };
        match *bytes {
            [one] => _ = write.insert(c, [one, 0]),
            [a, b] => {
                write.insert(c, [a, b]);
                if read[usize::from(a)].is_none() {
                    pairs.insert([a, b], c);
                }
            }
            _ => {}
        }
    }
    Maps { read, write, pairs }
}

/// Convert `bytes` to UTF-8. The number is where the first byte without a character stands, if there is one;
/// the text ends before it. A pair that is cut off at the end is left out.
pub(crate) fn decode(at: u8, bytes: &[u8]) -> (Vec<u8>, Option<usize>) {
    let (set, maps) = (&BYTES[usize::from(at)], maps(at));
    let mut out = String::with_capacity(bytes.len());
    let mut i = 0;
    while let Some(&byte) = bytes.get(i) {
        if let Some(c) = maps.read[usize::from(byte)] {
            match joined(set, out.chars().next_back(), c) {
                Some(one) => {
                    out.pop();
                    out.push(one);
                }
                None => out.push(c),
            }
            i += 1;
            continue;
        }
        let leads = maps.pairs.keys().any(|pair| pair[0] == byte);
        match bytes.get(i + 1) {
            None if leads => break,
            Some(&second) if maps.pairs.contains_key(&[byte, second]) => {
                out.push(maps.pairs[&[byte, second]]);
                i += 2;
            }
            _ => return (out.into_bytes(), Some(i)),
        }
    }
    (out.into_bytes(), None)
}

/// The one character that `before` and the mark `c` are read as.
fn joined(set: &Bytes, before: Option<char>, c: char) -> Option<char> {
    if set.joined.is_empty() {
        return None;
    }
    let short = |c: char| u16::try_from(u32::from(c)).ok();
    let (before, mark) = (short(before?)?, short(c)?);
    let one = set.joined.iter().find(|j| (j.0, j.1) == (before, mark))?;
    char::from_u32(one.2.into())
}

/// Append `c` in the charset. `false` when it has no byte for it.
pub(crate) fn push(at: u8, c: char, out: &mut Vec<u8>) -> bool {
    match maps(at).write.get(&c) {
        Some(&[one, 0]) => out.push(one),
        Some(pair) => out.extend(pair),
        None => return false,
    }
    true
}

/// Convert finished output. A character that the charset lacks becomes a reference, written in the charset. Where the
/// charset lacks `&`, `#` or `;` too, the character is lost with a message, and when nothing at all was converted since
/// the last lost one, the output fails, which is `None` (`xmlCharEncOutput`, encoding.c:2330).
pub(crate) fn transcode(at: u8, text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len());
    let mut converted = false;
    for (i, c) in text.char_indices() {
        if push(at, c, &mut out) {
            converted = true;
            continue;
        }
        let mut reference = Vec::new();
        push_charref(&mut reference, c.into());
        let before = out.len();
        if reference.iter().all(|b| push(at, char::from(*b), &mut out)) {
            converted = true;
            continue;
        }
        out.truncate(before);
        let shown = shown_bytes(&text.as_bytes()[i..]);
        crate::stderr::line(format_args!(
            "encoding error : output conversion failed due to conv error, bytes {shown}"
        ));
        if !converted {
            crate::stderr::line(format_args!("I/O error : encoder error"));
            return None;
        }
        converted = false;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(name: &str) -> u8 {
        match by_name(name) {
            Some(Encoding::Bytes(at)) => at,
            other => panic!("{name}: {other:?}"),
        }
    }

    fn text(name: &str, bytes: &[u8]) -> (String, Option<usize>) {
        let (text, end) = decode(set(name), bytes);
        (String::from_utf8(text).unwrap(), end)
    }

    #[test]
    fn no_name_belongs_to_two_charsets() {
        let mut names: Vec<_> = BYTES.iter().flat_map(|set| set.names).collect();
        let all = names.len();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), all);
        for name in names {
            let other = crate::parse::charset::by_name(name);
            assert_eq!(other.or(crate::parse::wide::by_name(name)), None, "{name}");
        }
    }

    #[test]
    fn further_names_lead_to_a_charset() {
        for (usual, more) in MORE_NAMES {
            assert!(crate::parse::charset::by_name(usual).is_some(), "{usual}");
            assert_eq!(usual_name(more[0]), Some(*usual));
        }
        assert_eq!(usual_name("cp850"), None);
    }

    #[test]
    fn every_table_has_256_bytes() {
        for at in 0..BYTES.len() {
            assert_eq!(maps(at as u8).read.len(), 256, "{}", label(at as u8));
        }
    }

    #[test]
    fn ebcdic_goes_both_ways() {
        assert_eq!(text("CP037", b"\x4c\x81\x6e\x25"), ("<a>\n".into(), None));
        assert_eq!(
            transcode(set("ibm1047"), "<a>\n").unwrap(),
            b"\x4c\x81\x6e\x25"
        );
        // The reference is EBCDIC too.
        assert_eq!(
            transcode(set("ibm037"), "\u{4e00}").unwrap(),
            b"\x50\x7b\xf1\xf9\xf9\xf6\xf8\x5e"
        );
    }

    #[test]
    fn a_prefix_and_a_letter_are_one_character() {
        assert_eq!(text("iso_6937", b"x\xc2ey"), ("x\u{e9}y".into(), None));
        assert_eq!(transcode(set("iso_6937"), "\u{e9}").unwrap(), b"\xc2e");
        assert_eq!(text("iso_6937", b"x\xc2"), ("x".into(), None));
        assert_eq!(text("iso_6937", b"x\xc2x"), ("x".into(), Some(1)));
    }

    #[test]
    fn a_vietnamese_mark_joins_the_letter_before_it() {
        assert_eq!(text("tcvn", b"a\xb3b"), ("\u{e1}b".into(), None));
        assert_eq!(text("tcvn", b"b\xb3"), ("b\u{301}".into(), None));
    }

    #[test]
    fn without_a_reference_the_character_is_lost() {
        let written = |t: &str| crate::stderr::capture(|| transcode(set("es"), t));
        assert_eq!(written("abc").0.unwrap(), b"abc");
        let (out, message) = written("a[b");
        assert_eq!(out.unwrap(), b"ab");
        assert_eq!(
            message,
            "encoding error : output conversion failed due to conv error, bytes 0x5B 0x62 0x00 0x00\n"
        );
        let (out, message) = written("a[]b");
        assert_eq!(out, None);
        assert!(
            message.ends_with("\nI/O error : encoder error\n"),
            "{message}"
        );
        assert_eq!(written("[a").0, None);
    }

    #[test]
    fn every_byte_with_a_character_can_be_written_again() {
        for (at, set) in BYTES.iter().enumerate() {
            let maps = maps(at as u8);
            for c in maps.read.iter().flatten() {
                assert!(maps.write.contains_key(c), "{} {c:?}", set.names[0]);
            }
        }
    }
}
