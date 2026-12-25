//! The rarer charsets with several bytes per character that libxml2 leaves to the iconv of the system
//! (encoding.c:1776-1810): Hong Kong's Big5, EUC-TW, Johab, the newer Japanese ones and those of IBM.
//! The real program on Windows has no iconv and knows none of them.

use std::collections::HashMap;
use std::sync::OnceLock;

use crate::parse::decode::{Encoding, push_charref};
use crate::parse::multi_tables::{MULTI, Multi, NONE};

/// The byte before codes with two bytes in the IBM charsets with shifts, and the one after them.
const SHIFT_OUT: u8 = 0x0E;
const SHIFT_IN: u8 = 0x0F;

/// Both directions of a charset.
struct Maps {
    set: &'static Multi,
    chars: HashMap<u32, char>,
    codes: HashMap<char, u32>,
    /// The length of the longer codes by their first byte.
    lengths: HashMap<u8, usize>,
}

/// The encoding with this name, in any case.
pub(crate) fn by_name(name: &str) -> Option<Encoding> {
    let lower = name.to_ascii_lowercase();
    // This one is only a part of ISO-2022-CN-EXT.
    let known = |set: &Multi| set.names.contains(&lower.as_str()) && lower != "iso-ir-165";
    Some(Encoding::Multi(MULTI.iter().position(known)? as u8))
}

/// The name to show in messages.
pub(crate) fn label(at: u8) -> &'static str {
    MULTI[usize::from(at)].names[0]
}

/// The tables of a charset, made when it is first used.
fn maps(at: u8) -> &'static Maps {
    static MADE: [OnceLock<Maps>; MULTI.len()] = [const { OnceLock::new() }; MULTI.len()];
    MADE[usize::from(at)].get_or_init(|| expand(&MULTI[usize::from(at)]))
}

fn expand(set: &'static Multi) -> Maps {
    let mut maps = Maps {
        set,
        chars: HashMap::new(),
        codes: HashMap::new(),
        lengths: HashMap::new(),
    };
    if !set.shifts {
        maps.chars.extend((0..0x80).map(|b| (b, b as u8 as char)));
        maps.codes.extend((0..0x80).map(|b| (b as u8 as char, b)));
    }
    for &(first, text) in set.layers.iter().copied().flatten() {
        for (code, c) in (first..)
            .zip(text.chars())
            .filter(|(_, c)| *c != '\u{fffd}')
        {
            maps.chars.insert(code, c);
            maps.codes.insert(c, code);
        }
    }
    for code in set.unread {
        maps.chars.remove(code);
    }
    for &(c, code) in set.writes {
        let Some(c) = char::from_u32(c) else { continue };
        if code == NONE {
            maps.codes.remove(&c);
        } else {
            maps.codes.insert(c, code);
        }
    }
    if set.names[0] == "euc-tw" {
        // The first plane can also be read in the long form of the others.
        let short: Vec<_> = maps.chars.iter().map(|(code, c)| (*code, *c)).collect();
        let long = short
            .into_iter()
            .filter(|(code, _)| *code > 0xFF && *code < 0x1_0000);
        maps.chars
            .extend(long.map(|(code, c)| (0x8EA1_0000 | code, c)));
    }
    for code in maps.chars.keys().filter(|code| **code > 0xFFFF) {
        let bytes = bytes_of(*code);
        maps.lengths.insert(bytes[0], bytes.len());
    }
    maps
}

/// The bytes of a code.
fn bytes_of(code: u32) -> Vec<u8> {
    let zeros = (code.leading_zeros() / 8).min(3) as usize;
    code.to_be_bytes()[zeros..].to_vec()
}

fn number(bytes: &[u8]) -> u32 {
    bytes.iter().fold(0, |n, b| n << 8 | u32::from(*b))
}

/// The character with this code in the charset of this name.
pub(crate) fn char_of(name: &str, code: u32) -> Option<char> {
    let Some(Encoding::Multi(at)) = position(name) else {
        return None;
    };
    maps(at).chars.get(&code).copied()
}

/// The code of a character in the charset of this name.
pub(crate) fn code_of(name: &str, c: char) -> Option<u32> {
    let Some(Encoding::Multi(at)) = position(name) else {
        return None;
    };
    maps(at).codes.get(&c).copied()
}

/// Two characters that have one code in the charset of this name.
pub(crate) fn pairs(name: &str) -> &'static [(&'static str, u32)] {
    match position(name) {
        Some(Encoding::Multi(at)) => MULTI[usize::from(at)].pairs,
        _ => &[],
    }
}

fn position(name: &str) -> Option<Encoding> {
    let at = MULTI.iter().position(|set| set.names[0] == name)?;
    Some(Encoding::Multi(at as u8))
}

/// Convert `bytes` to UTF-8. The number is where the first bytes without a character stand, if there are any; the
/// text ends before them. A character that is cut off at the end is left out.
pub(crate) fn decode(at: u8, bytes: &[u8]) -> (Vec<u8>, Option<usize>) {
    let maps = maps(at);
    let mut out = String::with_capacity(bytes.len() * 3 / 2);
    let mut shifted = false;
    let mut i = 0;
    while let Some(&byte) = bytes.get(i) {
        if maps.set.shifts && matches!(byte, SHIFT_OUT | SHIFT_IN) {
            shifted = byte == SHIFT_OUT;
            i += 1;
            continue;
        }
        let len = if shifted {
            2
        } else if maps.set.shifts || maps.chars.contains_key(&byte.into()) {
            1
        } else {
            maps.lengths.get(&byte).copied().unwrap_or(2)
        };
        let Some(code) = bytes.get(i..i + len).map(number) else {
            break;
        };
        if let Some(c) = maps.chars.get(&code) {
            out.push(*c);
        } else if let Some((two, _)) = maps.set.pairs.iter().find(|pair| pair.1 == code) {
            out.push_str(two);
        } else {
            return (out.into_bytes(), Some(i));
        }
        i += len;
    }
    (out.into_bytes(), None)
}

/// Writes characters one after the other.
struct Writer {
    maps: &'static Maps,
    shifted: bool,
    /// A character that may have one code with the next one.
    waiting: Option<char>,
    out: Vec<u8>,
}

impl Writer {
    fn new(at: u8) -> Self {
        Writer {
            maps: maps(at),
            shifted: false,
            waiting: None,
            out: Vec::new(),
        }
    }

    /// Append a character. `false` when the charset lacks it.
    fn push(&mut self, c: char) -> bool {
        if let Some(first) = self.waiting.take() {
            let both = |pair: &&(&str, u32)| pair.0.chars().eq([first, c]);
            if let Some((_, code)) = self.maps.set.pairs.iter().find(both) {
                self.code(*code);
                return true;
            }
            self.code(self.maps.codes[&first]);
        }
        let Some(&code) = self.maps.codes.get(&c) else {
            return false;
        };
        if self
            .maps
            .set
            .pairs
            .iter()
            .any(|(two, _)| two.starts_with(c))
        {
            self.waiting = Some(c);
        } else {
            self.code(code);
        }
        true
    }

    fn code(&mut self, code: u32) {
        if self.maps.set.shifts && self.shifted != (code > 0xFF) {
            self.shifted = !self.shifted;
            self.out
                .push(if self.shifted { SHIFT_OUT } else { SHIFT_IN });
        }
        self.out.extend(bytes_of(code));
    }
}

/// Convert finished output; a character that the charset lacks becomes a reference. The original never asks its iconv to
/// finish: a last character that waits for the next one is lost, and so is the last shift.
pub(crate) fn transcode(at: u8, text: &str) -> Vec<u8> {
    let mut writer = Writer::new(at);
    for c in text.chars() {
        if !writer.push(c) {
            let mut reference = Vec::new();
            push_charref(&mut reference, c.into());
            for byte in reference {
                writer.push(byte.into());
            }
        }
    }
    writer.out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(name: &str) -> u8 {
        match by_name(name) {
            Some(Encoding::Multi(at)) => at,
            other => panic!("{name}: {other:?}"),
        }
    }

    fn text(name: &str, bytes: &[u8]) -> (String, Option<usize>) {
        let (text, end) = decode(at(name), bytes);
        (String::from_utf8(text).unwrap(), end)
    }

    #[test]
    fn the_same_character_in_each_charset() {
        for (name, bytes) in [
            ("big5-hkscs", &b"\xa4\xa4"[..]),
            ("EUC-TW", b"\xc4\xe3"),
            ("johab", b"\xf3\xe9"),
            ("eucjp-win", b"\xc3\xe6"),
            ("shift_jisx0213", b"\x92\x86"),
            ("ibm943", b"\x92\x86"),
            ("cp1390", b"\x0e\x45\x5c"),
            ("csibm935", b"\x0e\x5b\xcf"),
        ] {
            assert_eq!(transcode(at(name), "\u{4e2d}"), bytes, "{name}");
            assert_eq!(text(name, bytes), ("\u{4e2d}".into(), None), "{name}");
        }
        assert_eq!(by_name("iso-ir-165"), None);
        assert_eq!(by_name("cp943"), None);
        assert_eq!(label(at("cp1361")), "johab");
    }

    #[test]
    fn long_codes_and_characters_beyond_the_first_plane() {
        assert_eq!(transcode(at("euc-tw"), "\u{4e42}"), b"\x8e\xa2\xa1\xa1");
        assert_eq!(
            text("euc-tw", b"\x8e\xa1\xc4\xa1"),
            ("\u{4e00}".into(), None)
        );
        assert_eq!(text("euc-tw", b"a\x8e\xb0\xa1\xa1"), ("a".into(), Some(1)));
        assert_eq!(transcode(at("euc-jisx0213"), "\u{20089}"), b"\x8f\xa1\xa1");
        assert_eq!(text("euc-jisx0213", b"a\x8f\xa1"), ("a".into(), None));
    }

    #[test]
    fn two_characters_with_one_code() {
        let jis = at("shift_jisx0213");
        assert_eq!(transcode(jis, "\u{304b}\u{309a}."), b"\x82\xf5.");
        assert_eq!(transcode(jis, "\u{304b}a"), b"\x82\xa9a");
        // Nobody asks for the one that waits.
        assert_eq!(transcode(jis, "\u{304b}"), b"");
        assert_eq!(
            text("shift_jisx0213", b"\x82\xf5"),
            ("\u{304b}\u{309a}".into(), None)
        );
    }

    #[test]
    fn shifts_stand_around_double_bytes() {
        let set = at("ibm1390");
        assert_eq!(
            transcode(set, "x\u{4e2d}\u{6587}x"),
            b"\xb7\x0e\x45\x5c\x45\xca\x0f\xb7"
        );
        // The reference is written with the bytes of the charset too.
        assert_eq!(
            transcode(set, "\u{4e2d}\u{e01}")[..5],
            *b"\x0e\x45\x5c\x0f\x50"
        );
        assert_eq!(
            text("ibm1390", b"\x0e\x0e\x45\x5c\x0f\x0f\xb7"),
            ("\u{4e2d}x".into(), None)
        );
        assert_eq!(
            text("ibm1390", b"\x0e\x45\x5c\x25\x45"),
            ("\u{4e2d}".into(), Some(3))
        );
    }

    #[test]
    fn every_code_comes_back() {
        for (at, set) in MULTI
            .iter()
            .enumerate()
            .filter(|(_, set)| set.names[0] != "iso-ir-165")
        {
            let maps = maps(at as u8);
            let mut same = 0;
            for (c, code) in &maps.codes {
                let shift = if set.shifts && *code > 0xFF {
                    &[SHIFT_OUT][..]
                } else {
                    &[]
                };
                let (text, wrong) = decode(at as u8, &[shift, &bytes_of(*code)].concat());
                if wrong.is_none() && text == c.to_string().as_bytes() {
                    same += 1;
                }
            }
            // A few characters are written as others are.
            assert!(maps.codes.len() - same < 220, "{} {same}", set.names[0]);
        }
    }
}
