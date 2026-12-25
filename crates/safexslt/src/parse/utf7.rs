//! The other forms of Unicode that libxml2 leaves to the iconv of the system (encoding.c:1776-1810): UTF-7, its
//! variant for the names of mailboxes, and four bytes for each character. The real program on Windows knows none.

use crate::parse::decode::{Encoding, push_charref};

/// Which one of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Form {
    Seven,
    /// The variant of IMAP.
    Mailbox,
    /// Two bytes for each character, the high one first.
    TwoBig,
    /// Two bytes for each character after a byte order mark.
    TwoMarked,
    FourLittle,
    FourBig,
    /// Four bytes for each character after a byte order mark.
    FourMarked,
}

impl Form {
    /// The name to show in messages.
    pub(crate) fn label(self) -> &'static str {
        match self {
            Form::Seven => "UTF-7",
            Form::Mailbox => "UTF-7-IMAP",
            Form::TwoBig => "UCS-2BE",
            Form::TwoMarked => "UNICODE",
            Form::FourLittle => "UCS-4LE",
            Form::FourBig => "UCS-4BE",
            Form::FourMarked => "UTF-32",
        }
    }
}

/// The encoding with this name, in any case.
pub(crate) fn by_name(name: &str) -> Option<Encoding> {
    let form = match name.to_ascii_lowercase().as_str() {
        "utf-7" | "utf7" => Form::Seven,
        "utf-7-imap" => Form::Mailbox,
        "ucs-2be" | "unicodebig" => Form::TwoBig,
        "unicode" | "csunicode" => Form::TwoMarked,
        "utf-32" | "utf32" => Form::FourMarked,
        "utf-32le" | "utf32le" | "ucs-4le" | "wchar_t" => Form::FourLittle,
        "utf-32be" | "utf32be" | "ucs-4" | "ucs4" | "ucs-4be" | "csucs4" | "iso-10646"
        | "iso-10646/ucs4" | "10646-1:1993" | "10646-1:1993/ucs4" | "osf00010104"
        | "osf00010105" | "osf00010106" => Form::FourBig,
        "ucs-2le" | "unicodelittle" | "iso-10646/ucs2" => return Some(Encoding::Ucs2),
        "utf16le" => return Some(Encoding::Utf16Le),
        "utf16be" => return Some(Encoding::Utf16Be),
        _ => return None,
    };
    Some(Encoding::Unicode(form))
}

const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// The byte that starts digits, the last digit, and whether a character may stand for itself.
fn rules(form: Form) -> (char, u8, fn(char) -> bool) {
    match form {
        Form::Mailbox => ('&', b',', |c| (' '..='~').contains(&c)),
        _ => ('+', b'/', |c| {
            c.is_ascii_alphanumeric() || "\t\n\r '(),-./:?".contains(c)
        }),
    }
}

/// Convert finished output; a character that the form lacks becomes a reference. The original never asks its iconv to
/// finish: the last digit is lost when it isn't complete.
pub(crate) fn transcode(form: Form, text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    match form {
        Form::Seven | Form::Mailbox => return digits(form, text),
        // The mark comes with the first character.
        _ if text.is_empty() => {}
        Form::TwoMarked => out.extend([0xFF, 0xFE]),
        Form::FourMarked => out.extend([0xFF, 0xFE, 0, 0]),
        _ => {}
    }
    for c in text.chars() {
        match (form, u16::try_from(u32::from(c))) {
            (Form::TwoBig, Ok(unit)) => out.extend(unit.to_be_bytes()),
            (Form::TwoMarked, Ok(unit)) => out.extend(unit.to_le_bytes()),
            (Form::TwoBig | Form::TwoMarked, Err(_)) => {
                let mut reference = Vec::new();
                push_charref(&mut reference, c.into());
                for byte in reference {
                    out.extend(match form {
                        Form::TwoBig => [0, byte],
                        _ => [byte, 0],
                    });
                }
            }
            (Form::FourBig, _) => out.extend(u32::from(c).to_be_bytes()),
            _ => out.extend(u32::from(c).to_le_bytes()),
        }
    }
    out
}

fn digits(form: Form, text: &str) -> Vec<u8> {
    let (start, last, direct) = rules(form);
    let digit = |n: u32| match DIGITS[(n & 63) as usize] {
        b'/' => last,
        digit => digit,
    };
    let mut out = Vec::with_capacity(text.len());
    let mut inside = false;
    // Bits that wait for more, and how many.
    let (mut bits, mut count) = (0_u32, 0);
    for c in text.chars() {
        if inside && direct(c) && (form != Form::Mailbox || c != start)
            || inside && form == Form::Mailbox && c == start
        {
            if count > 0 {
                out.push(digit(bits << (6 - count)));
            }
            let looks_like_digit = c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '-');
            if form == Form::Mailbox || looks_like_digit {
                out.push(b'-');
            }
            (inside, bits, count) = (false, 0, 0);
        }
        if !inside && c == start {
            out.extend([c as u8, b'-']);
            continue;
        }
        if !inside && direct(c) {
            out.push(c as u8);
            continue;
        }
        if !inside {
            out.push(start as u8);
            inside = true;
        }
        for unit in c.encode_utf16(&mut [0; 2]) {
            bits = bits << 16 | u32::from(*unit);
            count += 16;
            while count >= 6 {
                count -= 6;
                out.push(digit(bits >> count));
            }
            bits &= (1 << count) - 1;
        }
    }
    out
}

/// Convert `bytes` to UTF-8. The number is where the first bytes without a character stand, if there are any; the
/// text ends before them. A character that is cut off at the end is left out.
pub(crate) fn decode(form: Form, bytes: &[u8]) -> (Vec<u8>, Option<usize>) {
    let (big, size) = match form {
        Form::Seven | Form::Mailbox => return from_digits(form, bytes),
        Form::TwoBig => (true, 2),
        Form::TwoMarked => (bytes.starts_with(&[0xFE, 0xFF]), 2),
        Form::FourLittle => (false, 4),
        Form::FourBig => (true, 4),
        Form::FourMarked => (bytes.starts_with(&[0, 0, 0xFE, 0xFF]), 4),
    };
    let marked = matches!(form, Form::TwoMarked | Form::FourMarked);
    let mut out = String::new();
    for (i, unit) in bytes.chunks_exact(size).enumerate() {
        let add = |n: u32, b: &u8| n << 8 | u32::from(*b);
        let code = if big {
            unit.iter().fold(0, add)
        } else {
            unit.iter().rev().fold(0, add)
        };
        match char::from_u32(code) {
            Some('\u{feff}') if i == 0 && marked => {}
            Some(c) => out.push(c),
            None => return (out.into_bytes(), Some(i * size)),
        }
    }
    (out.into_bytes(), None)
}

fn from_digits(form: Form, bytes: &[u8]) -> (Vec<u8>, Option<usize>) {
    let (start, last, _) = rules(form);
    let direct = |byte: u8| match form {
        Form::Mailbox => (b' '..=b'~').contains(&byte),
        _ => matches!(byte, b'\t' | b'\n' | b'\r' | b' '..=b'}') && byte != b'\\',
    };
    let value = |byte: u8| match byte {
        b'/' if last == b',' => None,
        b',' if last == b',' => Some(63),
        _ => DIGITS.iter().position(|digit| *digit == byte),
    };
    let mut out = String::with_capacity(bytes.len());
    let mut i = 0;
    while let Some(&byte) = bytes.get(i) {
        if char::from(byte) != start {
            if !direct(byte) {
                return (out.into_bytes(), Some(i));
            }
            out.push(byte.into());
            i += 1;
            continue;
        }
        let first = i;
        i += 1;
        if bytes.get(i) == Some(&b'-') {
            out.push(start);
            i += 1;
            continue;
        }
        let (mut bits, mut count, mut units) = (0_u32, 0, Vec::new());
        while let Some(digit) = bytes.get(i).and_then(|byte| value(*byte)) {
            bits = bits << 6 | digit as u32;
            count += 6;
            if count >= 16 {
                count -= 16;
                units.push((bits >> count) as u16);
                bits &= (1 << count) - 1;
            }
            i += 1;
        }
        let text = String::from_utf16(&units);
        let Some(&end) = bytes.get(i) else {
            out.push_str(&text.unwrap_or_default());
            break;
        };
        // What is left over must be less than a digit, and nothing.
        let clean = bits == 0 && count < 6;
        let closed = end == b'-' || form == Form::Seven && direct(end);
        match text {
            Ok(text) if clean && closed => out.push_str(&text),
            _ => return (out.into_bytes(), Some(first)),
        }
        if end == b'-' {
            i += 1;
        }
    }
    (out.into_bytes(), None)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(form: Form, bytes: &[u8]) -> (String, Option<usize>) {
        let (text, end) = decode(form, bytes);
        (String::from_utf8(text).unwrap(), end)
    }

    #[test]
    fn digits_stand_for_what_is_not_plain() {
        assert_eq!(
            transcode(Form::Seven, "a+\u{e9}b \u{e9}!."),
            b"a+-+AOk-b +AOkAIQ."
        );
        assert_eq!(transcode(Form::Seven, "\u{1f600}\u{e9}\n"), b"+2D3eAADp\n");
        assert_eq!(
            transcode(Form::Mailbox, "a&\u{e9}&\n\u{e9}."),
            b"a&-&AOk-&-&AAoA6Q-."
        );
        // The last bits are lost.
        assert_eq!(transcode(Form::Seven, "\u{4e2d}"), b"+Ti");
    }

    #[test]
    fn digits_are_read() {
        assert_eq!(
            text(Form::Seven, b"x+AOk-y+AOk.+-+2D3eAA"),
            ("x\u{e9}y\u{e9}.+\u{1f600}".into(), None)
        );
        assert_eq!(
            text(Form::Mailbox, b"x&AOk-y&-"),
            ("x\u{e9}y&".into(), None)
        );
        // Bits that are left over, half of a character, a character that needs digits.
        assert_eq!(text(Form::Seven, b"x+AOl."), ("x".into(), Some(1)));
        assert_eq!(text(Form::Seven, b"x+2D0."), ("x".into(), Some(1)));
        assert_eq!(text(Form::Seven, b"x~"), ("x".into(), Some(1)));
        assert_eq!(text(Form::Mailbox, b"x&AOk."), ("x".into(), Some(1)));
    }

    #[test]
    fn four_bytes_and_two() {
        let c = "\u{1f600}";
        assert_eq!(transcode(Form::FourBig, c), b"\0\x01\xf6\0");
        assert_eq!(transcode(Form::FourMarked, c), b"\xff\xfe\0\0\0\xf6\x01\0");
        assert_eq!(
            transcode(Form::TwoBig, c),
            b"\0&\0#\x001\x002\08\x005\x001\x002\0;"
        );
        assert_eq!(
            text(Form::FourBig, b"\0\0\0<\0\x01\xf6\0"),
            ("<\u{1f600}".into(), None)
        );
        assert_eq!(text(Form::FourBig, b"<\0\0\0"), (String::new(), Some(0)));
        assert_eq!(
            text(Form::FourMarked, b"\0\0\xfe\xff\0\0\0<"),
            ("<".into(), None)
        );
        assert_eq!(by_name("UTF-16LE"), None);
        assert_eq!(by_name("utf16le"), Some(Encoding::Utf16Le));
    }
}
