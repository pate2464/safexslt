//! The Chinese and Korean charsets that libxml2 leaves to the iconv of the system (encoding.c:1776-1810).
//! The real program on Windows has no iconv and knows none of them.

use std::sync::OnceLock;

use crate::parse::decode::Encoding;
use crate::parse::wide_tables::{WIDE, Wide};

/// The last charset with codes of four bytes for every character: GB18030.
const PLANES: u32 = 189_000;

/// Both directions of a charset, for codes of one and two bytes. 0 is nothing.
struct Maps {
    /// The character of each code. [`NOTHING`] is a code that is read as no character.
    chars: Vec<u16>,
    /// The code of each character.
    codes: Vec<u16>,
}

/// No character, but no error either. A document can't have this one.
const NOTHING: u16 = 0xFFFF;

/// The encoding with this name, in any case.
pub(crate) fn by_name(name: &str) -> Option<Encoding> {
    let lower = name.to_ascii_lowercase();
    let at = WIDE
        .iter()
        .position(|set| set.names.contains(&lower.as_str()))?;
    Some(Encoding::Wide(at as u8))
}

/// The name to show in messages.
pub(crate) fn label(at: u8) -> &'static str {
    WIDE[usize::from(at)].names[0]
}

/// The tables of a charset, made when it is first used.
fn maps(at: u8) -> &'static Maps {
    static MADE: [OnceLock<Maps>; WIDE.len()] = [const { OnceLock::new() }; WIDE.len()];
    MADE[usize::from(at)].get_or_init(|| expand(&WIDE[usize::from(at)]))
}

fn expand(set: &Wide) -> Maps {
    let mut maps = Maps {
        chars: vec![0; 0x1_0000],
        codes: vec![0; 0x1_0000],
    };
    for &(first, text) in set.runs {
        for (code, c) in (first..).zip(text.chars()) {
            // The tables only hold characters of two bytes in UTF-16.
            if c != '\u{fffd}' {
                maps.chars[usize::from(code)] = c as u16;
                maps.codes[c as usize] = code;
            }
        }
    }
    for &(code, c) in set.reads {
        maps.chars[usize::from(code)] = if c == 0 { NOTHING } else { c };
    }
    for &(c, code) in set.writes {
        maps.codes[usize::from(c)] = code;
    }
    maps
}

/// What stands at the start of `bytes`, which don't start with ASCII.
enum Step {
    /// A character and its length.
    Read(Option<char>, usize),
    /// The bytes end within a character.
    Short,
    Wrong,
}

fn step(set: &Wide, maps: &Maps, bytes: &[u8]) -> Step {
    let code = |code: usize, len| match maps.chars[code] {
        0 => Step::Wrong,
        NOTHING => Step::Read(None, len),
        c => char::from_u32(c.into()).map_or(Step::Wrong, |c| Step::Read(Some(c), len)),
    };
    let lead = usize::from(bytes[0]);
    if maps.chars[lead] != 0 {
        return code(lead, 1);
    }
    if lead == 0x80 || lead == 0xFF {
        return Step::Wrong;
    }
    let Some(&second) = bytes.get(1) else {
        return Step::Short;
    };
    if set.four.is_empty() || !second.is_ascii_digit() {
        return code(lead << 8 | usize::from(second), 2);
    }
    let &[a, b, c, d, ..] = bytes else {
        return Step::Short;
    };
    if !(0x81..=0xFE).contains(&c) || !d.is_ascii_digit() {
        return Step::Wrong;
    }
    let [a, b, c, d] = [a - 0x81, b - b'0', c - 0x81, d - b'0'].map(u32::from);
    let number = ((a * 10 + b) * 126 + c) * 10 + d;
    let found = match number.checked_sub(PLANES) {
        Some(above) => char::from_u32(0x1_0000 + above),
        None => set.four.iter().find_map(|&(first, start, count)| {
            let i = number
                .checked_sub(start.into())
                .filter(|i| *i < count.into())?;
            char::from_u32(u32::from(first) + i)
        }),
    };
    found.map_or(Step::Wrong, |c| Step::Read(Some(c), 4))
}

/// Convert `bytes` to UTF-8. The number is where the first bytes without a character stand, if there are any; the
/// text ends before them. A character that is cut off at the end is left out.
pub(crate) fn decode(at: u8, bytes: &[u8]) -> (Vec<u8>, Option<usize>) {
    let (set, maps) = (&WIDE[usize::from(at)], maps(at));
    let mut out = String::with_capacity(bytes.len() * 3 / 2);
    let mut i = 0;
    while let Some(&byte) = bytes.get(i) {
        if byte.is_ascii() {
            out.push(char::from(byte));
            i += 1;
            continue;
        }
        match step(set, maps, &bytes[i..]) {
            Step::Read(c, len) => {
                out.extend(c);
                i += len;
            }
            Step::Short => break,
            Step::Wrong => return (out.into_bytes(), Some(i)),
        }
    }
    (out.into_bytes(), None)
}

/// The character with this code of one or two bytes in the charset of this name.
pub(crate) fn char_of(name: &str, code: u16) -> Option<char> {
    let Some(Encoding::Wide(at)) = by_name(name) else {
        return None;
    };
    match maps(at).chars[usize::from(code)] {
        0 | NOTHING => None,
        c => char::from_u32(c.into()),
    }
}

/// The code of a character in the charset of this name, when it has one or two bytes.
pub(crate) fn code_of(name: &str, c: char) -> Option<u16> {
    let Some(Encoding::Wide(at)) = by_name(name) else {
        return None;
    };
    let code = maps(at).codes[usize::try_from(u32::from(c))
        .ok()
        .filter(|c| *c <= 0xFFFF)?];
    (code != 0).then_some(code)
}

/// Append `c` in the charset. `false` when it has no bytes for it.
pub(crate) fn push(at: u8, c: char, out: &mut Vec<u8>) -> bool {
    if c.is_ascii() {
        out.push(c as u8);
        return true;
    }
    let set = &WIDE[usize::from(at)];
    let char = u32::from(c);
    let code = match u16::try_from(char) {
        Ok(char) => maps(at).codes[usize::from(char)],
        Err(_) => 0,
    };
    if code != 0 {
        let [lead, second] = code.to_be_bytes();
        out.extend((lead != 0).then_some(lead));
        out.push(second);
        return true;
    }
    let number = match char.checked_sub(0x1_0000) {
        Some(above) if !set.four.is_empty() => Some(PLANES + above),
        Some(_) => None,
        None => set.four.iter().find_map(|&(first, start, count)| {
            let i = char.checked_sub(first.into())?;
            (i < count.into()).then_some(u32::from(start) + i)
        }),
    };
    let Some(n) = number else {
        return false;
    };
    let digits = [
        0x81 + n / 12600,
        0x30 + n / 1260 % 10,
        0x81 + n / 10 % 126,
        0x30 + n % 10,
    ];
    out.extend(digits.map(|byte| byte as u8));
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wide(name: &str) -> u8 {
        match by_name(name) {
            Some(Encoding::Wide(at)) => at,
            other => panic!("{name}: {other:?}"),
        }
    }

    fn text(name: &str, bytes: &[u8]) -> (String, Option<usize>) {
        let (text, end) = decode(wide(name), bytes);
        (String::from_utf8(text).unwrap(), end)
    }

    fn bytes(name: &str, c: char) -> Option<Vec<u8>> {
        let mut out = Vec::new();
        push(wide(name), c, &mut out).then_some(out)
    }

    #[test]
    fn the_same_word_in_each_charset() {
        let word = "\u{4e2d}\u{6587}a";
        assert_eq!(text("GB2312", b"\xd6\xd0\xce\xc4a"), (word.into(), None));
        assert_eq!(text("cp936", b"\xd6\xd0\xce\xc4a"), (word.into(), None));
        assert_eq!(text("gb18030", b"\xd6\xd0\xce\xc4a"), (word.into(), None));
        assert_eq!(text("Big5", b"\xa4\xa4\xa4\xe5a"), (word.into(), None));
        assert_eq!(text("euc-kr", b"\xf1\xe9\xd9\xfea"), (word.into(), None));
        assert_eq!(text("cp949", b"\xf1\xe9\xd9\xfea"), (word.into(), None));
    }

    #[test]
    fn four_bytes_reach_every_character() {
        assert_eq!(bytes("gb18030", '\u{10ffff}').unwrap(), b"\xe3\x32\x9a\x35");
        assert_eq!(bytes("gb18030", '\u{3400}').unwrap(), b"\x81\x39\xee\x39");
        assert_eq!(
            text("gb18030", b"\x90\x30\x81\x30"),
            ("\u{10000}".into(), None)
        );
        assert_eq!(
            text("gb18030", b"\xe3\x32\x9a\x36"),
            (String::new(), Some(0))
        );
        assert_eq!(text("gb18030", b"a\x81\x30\x7f\x30"), ("a".into(), Some(1)));
        assert_eq!(bytes("gbk", '\u{10000}'), None);
    }

    #[test]
    fn a_wrong_pair_stops_and_a_cut_one_is_left_out() {
        assert_eq!(text("gb2312", b"a\xd6\x20b"), ("a".into(), Some(1)));
        assert_eq!(text("gb2312", b"a\xff\xffb"), ("a".into(), Some(1)));
        assert_eq!(text("gb2312", b"a\xd6"), ("a".into(), None));
        assert_eq!(text("gb18030", b"a\x81\x30\x81"), ("a".into(), None));
    }

    #[test]
    fn two_characters_can_share_a_code() {
        assert_eq!(bytes("euc-kr", '\u{20a9}'), bytes("euc-kr", '\u{ffe6}'));
        assert_eq!(text("euc-kr", b"\xa3\xdc"), ("\u{ffe6}".into(), None));
    }

    #[test]
    fn every_character_comes_back() {
        for (at, set) in WIDE.iter().enumerate() {
            for c in ('\u{80}'..='\u{ffff}')
                .filter(|c| !set.writes.iter().any(|w| u32::from(w.0) == u32::from(*c)))
            {
                let mut out = Vec::new();
                if push(at as u8, c, &mut out) {
                    let back = decode(at as u8, &out);
                    assert_eq!(
                        back,
                        (c.to_string().into_bytes(), None),
                        "{} {c:?}",
                        set.names[0]
                    );
                }
            }
        }
    }
}
