//! TSCII, the Tamil charset whose bytes are the shapes in the order they stand on paper: the signs for e, ee and ai come
//! before their consonant, and many bytes are a consonant with its vowel. libxml2 leaves it to the iconv of the system
//! (encoding.c:1776-1810); the rules were found by letting the real program write and read every sequence of two signs
//! and many of three and four.

use crate::parse::decode::push_charref;

/// The characters of the bytes from 0x80. An empty one is a byte without any.
#[rustfmt::skip]
const HIGH: [&str; 128] = [
    "\u{be6}", "\u{be7}", "\u{bb8}\u{bcd}\u{bb0}\u{bc0}", "\u{b9c}", "\u{bb7}", "\u{bb8}", "\u{bb9}", "\u{b95}\u{bcd}\u{bb7}",
    "\u{b9c}\u{bcd}", "\u{bb7}\u{bcd}", "\u{bb8}\u{bcd}", "\u{bb9}\u{bcd}", "\u{b95}\u{bcd}\u{bb7}\u{bcd}", "\u{be8}", "\u{be9}", "\u{bea}",
    "\u{beb}", "\u{2018}", "\u{2019}", "\u{201c}", "\u{201d}", "\u{bec}", "\u{bed}", "\u{bee}",
    "\u{bef}", "\u{b99}\u{bc1}", "\u{b9e}\u{bc1}", "\u{b99}\u{bc2}", "\u{b9e}\u{bc2}", "\u{bf0}", "\u{bf1}", "\u{bf2}",
    "", "\u{bbe}", "\u{bbf}", "\u{bc0}", "\u{bc1}", "\u{bc2}", "\u{bc6}", "\u{bc7}",
    "\u{bc8}", "\u{a9}", "\u{bd7}", "\u{b85}", "\u{b86}", "\u{b87}", "\u{b88}", "\u{b89}",
    "\u{b8a}", "\u{b8e}", "\u{b8f}", "\u{b90}", "\u{b92}", "\u{b93}", "\u{b94}", "\u{b83}",
    "\u{b95}", "\u{b99}", "\u{b9a}", "\u{b9e}", "\u{b9f}", "\u{ba3}", "\u{ba4}", "\u{ba8}",
    "\u{baa}", "\u{bae}", "\u{baf}", "\u{bb0}", "\u{bb2}", "\u{bb5}", "\u{bb4}", "\u{bb3}",
    "\u{bb1}", "\u{ba9}", "\u{b9f}\u{bbf}", "\u{b9f}\u{bc0}", "\u{b95}\u{bc1}", "\u{b9a}\u{bc1}", "\u{b9f}\u{bc1}", "\u{ba3}\u{bc1}",
    "\u{ba4}\u{bc1}", "\u{ba8}\u{bc1}", "\u{baa}\u{bc1}", "\u{bae}\u{bc1}", "\u{baf}\u{bc1}", "\u{bb0}\u{bc1}", "\u{bb2}\u{bc1}", "\u{bb5}\u{bc1}",
    "\u{bb4}\u{bc1}", "\u{bb3}\u{bc1}", "\u{bb1}\u{bc1}", "\u{ba9}\u{bc1}", "\u{b95}\u{bc2}", "\u{b9a}\u{bc2}", "\u{b9f}\u{bc2}", "\u{ba3}\u{bc2}",
    "\u{ba4}\u{bc2}", "\u{ba8}\u{bc2}", "\u{baa}\u{bc2}", "\u{bae}\u{bc2}", "\u{baf}\u{bc2}", "\u{bb0}\u{bc2}", "\u{bb2}\u{bc2}", "\u{bb5}\u{bc2}",
    "\u{bb4}\u{bc2}", "\u{bb3}\u{bc2}", "\u{bb1}\u{bc2}", "\u{ba9}\u{bc2}", "\u{b95}\u{bcd}", "\u{b99}\u{bcd}", "\u{b9a}\u{bcd}", "\u{b9e}\u{bcd}",
    "\u{b9f}\u{bcd}", "\u{ba3}\u{bcd}", "\u{ba4}\u{bcd}", "\u{ba8}\u{bcd}", "\u{baa}\u{bcd}", "\u{bae}\u{bcd}", "\u{baf}\u{bcd}", "\u{bb0}\u{bcd}",
    "\u{bb2}\u{bcd}", "\u{bb5}\u{bcd}", "\u{bb4}\u{bcd}", "\u{bb3}\u{bcd}", "\u{bb1}\u{bcd}", "\u{ba9}\u{bcd}", "", "",
];
/// The byte that is written for the vowel i.
const LETTER_I: u8 = 0xFE;

/// The byte of a shape that is one of the consonants which the signs before a consonant belong to.
fn is_consonant(byte: u8) -> bool {
    (0xB8..=0xC9).contains(&byte)
}

/// Convert `bytes` to UTF-8. The number is where the first byte without a character stands, if there is one.
pub(crate) fn decode(bytes: &[u8]) -> (Vec<u8>, Option<usize>) {
    let mut out = String::with_capacity(bytes.len() * 2);
    let mut i = 0;
    while let Some(&byte) = bytes.get(i) {
        if byte < 0x80 {
            out.push(char::from(byte));
            i += 1;
            continue;
        }
        let shape = HIGH[usize::from(byte) - 0x80];
        if shape.is_empty() {
            return (out.into_bytes(), Some(i));
        }
        i += 1;
        let next = |i: usize| bytes.get(i).copied().unwrap_or(0);
        match byte {
            0xA6..=0xA8 => {
                if is_consonant(next(i)) {
                    out.push_str(HIGH[usize::from(next(i)) - 0x80]);
                    i += 1;
                }
                let whole = match (byte, next(i)) {
                    (0xA6, 0xA1) => "\u{bca}",
                    (0xA7, 0xA1) => "\u{bcb}",
                    (0xA7, 0xAA) => "\u{bcc}",
                    _ => {
                        out.push_str(shape);
                        continue;
                    }
                };
                out.push_str(whole);
                i += 1;
            }
            // sa and ha with u are written as the shape without a vowel and the sign.
            0x8A | 0x8B if matches!(next(i), 0xA4 | 0xA5) => {
                out.push_str(HIGH[usize::from(byte) - 0x85]);
                out.push_str(HIGH[usize::from(next(i)) - 0x80]);
                i += 1;
            }
            _ => out.push_str(shape),
        }
    }
    (out.into_bytes(), None)
}

/// The byte that stands for exactly these characters.
fn byte_of(shape: &str) -> Option<u8> {
    if shape == "\u{b87}" {
        return Some(LETTER_I);
    }
    let at = HIGH.iter().position(|high| *high == shape)?;
    Some(0x80 + at as u8)
}

/// The bytes at the start of `text`, and how many characters they are. `None` when its first one has none.
fn shape(text: &str) -> Option<(Vec<u8>, usize)> {
    let mut chars = text.chars();
    let first = chars.next()?;
    if first.is_ascii() {
        return Some((vec![first as u8], 1));
    }
    let start = |chars: usize| {
        let end = text
            .char_indices()
            .nth(chars)
            .map_or(text.len(), |(i, _)| i);
        &text[..end]
    };
    if text.starts_with("\u{bb8}\u{bcd}\u{bb0}")
        && !text.starts_with("\u{bb8}\u{bcd}\u{bb0}\u{bc0}")
    {
        return Some((vec![0x8A, 0xC3], 3));
    }
    for chars in [4, 3] {
        if let Some(byte) = byte_of(start(chars)).filter(|_| start(chars).chars().count() == chars)
        {
            return Some((vec![byte], chars));
        }
    }
    // These have no byte of their own.
    match first {
        '\u{bca}' => return Some((vec![0xA6, 0xA1], 1)),
        '\u{bcb}' => return Some((vec![0xA7, 0xA1], 1)),
        '\u{bcc}' => return Some((vec![0xA7, 0xAA], 1)),
        _ => {}
    }
    let one = byte_of(start(1))?;
    let second = chars.next();
    if let (0x85 | 0x86, Some('\u{bc1}' | '\u{bc2}')) = (one, second) {
        let sign = if second == Some('\u{bc1}') {
            0xA4
        } else {
            0xA5
        };
        return Some((vec![one + 5, sign], 2));
    }
    if second.is_some() {
        if let Some(byte) = byte_of(start(2)) {
            return Some((vec![byte], 2));
        }
    }
    if is_consonant(one) {
        let around = match second {
            Some('\u{bc6}') => vec![0xA6, one],
            Some('\u{bc7}') => vec![0xA7, one],
            Some('\u{bc8}') => vec![0xA8, one],
            Some('\u{bca}') => vec![0xA6, one, 0xA1],
            Some('\u{bcb}') => vec![0xA7, one, 0xA1],
            Some('\u{bcc}') => vec![0xA7, one, 0xAA],
            _ => return Some((vec![one], 1)),
        };
        return Some((around, 2));
    }
    Some((vec![one], 1))
}

/// Whether this is a consonant, or the first part of one of the two ligatures.
fn waits(rest: &str) -> bool {
    let mut chars = rest.chars();
    let consonant = matches!(chars.next(), Some('\u{b95}'..='\u{bb9}')) && chars.next().is_none();
    let ligatures = [
        "\u{b95}\u{bcd}",
        "\u{b95}\u{bcd}\u{bb7}",
        "\u{bb8}\u{bcd}",
        "\u{bb8}\u{bcd}\u{bb0}",
    ];
    consonant || ligatures.contains(&rest)
}

/// Convert finished output; a character without a shape becomes a reference.
pub(crate) fn transcode(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    let mut rest = text.chars();
    while let Some(first) = rest.clone().next() {
        // What could still join with a next character waits for it, and nobody asks for it at the end.
        if waits(rest.as_str()) {
            break;
        }
        let count = match shape(rest.as_str()) {
            Some((bytes, count)) => {
                out.extend(bytes);
                count
            }
            None => {
                push_charref(&mut out, first.into());
                1
            }
        };
        rest.nth(count - 1);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(bytes: &[u8]) -> String {
        let (text, end) = decode(bytes);
        assert_eq!(end, None);
        String::from_utf8(text).unwrap()
    }

    #[test]
    fn signs_before_the_consonant_are_read_after_it() {
        assert_eq!(text(b"\xa6\xb8"), "\u{b95}\u{bc6}");
        assert_eq!(text(b"\xa6\xb8\xa1"), "\u{b95}\u{bca}");
        assert_eq!(text(b"\xa7\xb8\xaa"), "\u{b95}\u{bcc}");
        assert_eq!(text(b"\xa6\xa7\xa1"), "\u{bc6}\u{bcb}");
        assert_eq!(text(b"\xa8a"), "\u{bc8}a");
        assert_eq!(text(b"\x8a\xa4"), "\u{bb8}\u{bc1}");
        assert_eq!(decode(b"a\xff"), (b"a".to_vec(), Some(1)));
    }

    #[test]
    fn and_written_before_it() {
        assert_eq!(transcode("\u{b95}\u{bc6}"), b"\xa6\xb8");
        assert_eq!(transcode("\u{b95}\u{bcc}a"), b"\xa7\xb8\xaaa");
        assert_eq!(transcode("\u{bca}"), b"\xa6\xa1");
        assert_eq!(transcode("\u{b9c}\u{bc6}"), b"\x83\xa6");
    }

    #[test]
    fn shapes_of_several_characters() {
        assert_eq!(transcode("\u{b95}\u{bcd}\u{bb7}\u{bcd}"), b"\x8c");
        assert_eq!(transcode("\u{b95}\u{bcd}\u{bb7}\u{bbe}"), b"\x87\xa1");
        assert_eq!(transcode("\u{bb8}\u{bcd}\u{bb0}\u{bc0}"), b"\x82");
        assert_eq!(transcode("\u{bb8}\u{bcd}\u{bb0}\u{bc1}"), b"\x8a\xc3\xa4");
        assert_eq!(transcode("\u{bb8}\u{bc2}\u{b87}"), b"\x8a\xa5\xfe");
        assert_eq!(transcode("\u{bcd}\u{e9}"), b"&#3021;&#233;");
    }
}
