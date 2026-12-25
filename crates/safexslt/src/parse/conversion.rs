//! Input whose conversion to UTF-8 fails half way. libxml2 reads 4000 bytes at a time, converts them, and asks for more
//! as soon as fewer than 250 bytes of text are left. The first conversion with a wrong byte in it still gives the text
//! before, so the parser goes on; the next one gives nothing and ends the parse.

use crate::Error;
use crate::parse::charset;
use crate::parse::decode::{self, Encoding};

/// How much of a file libxml2 reads at once (`MINLEN`, xmlIO.c:3178).
pub(super) const READ: usize = 4000;
/// More text is asked for when less than this is left (parserInternals.h `INPUT_CHUNK`).
pub(super) const CHUNK: usize = 250;

/// A conversion that failed.
pub(super) struct Broken {
    /// The text before the wrong byte.
    pub(super) converted: Vec<u8>,
    /// Where the wrong byte stands.
    pub(super) at: usize,
}

/// Convert `raw`. `None` when all of it is text.
pub(super) fn convert(enc: Encoding, raw: &[u8]) -> Option<Broken> {
    if let (Encoding::Iso8859x(n), false) = (enc, cfg!(windows)) {
        let (converted, partial) = decode::decode_iso8859x_partial(n, raw).ok()?;
        let at = String::from_utf8_lossy(&converted).chars().count();
        return partial.then_some(Broken { converted, at });
    }
    if let (Encoding::ShiftJis, false) = (enc, cfg!(windows)) {
        let (converted, at) = decode::wrong_sjis(raw)?;
        return Some(Broken { converted, at });
    }
    // Windows reads these two only for files that the real program there refuses.
    let high = match enc {
        Encoding::Windows1251 => charset::high("windows-1251"),
        Encoding::Windows1252 => charset::high("windows-1252"),
        _ => None,
    };
    if let (Some(high), false) = (high, cfg!(windows)) {
        let at = raw
            .iter()
            .position(|b| *b >= 0x80 && high[usize::from(*b) - 0x80] == 0)?;
        let converted = decode::decode(enc, &raw[..at]).ok()?;
        return Some(Broken { converted, at });
    }
    match decode::decode(enc, raw) {
        Err(Error::Utf16MidStreamBadPair(converted, at)) => Some(Broken { converted, at }),
        Err(_) if matches!(enc, Encoding::Ascii) => {
            let at = raw.iter().position(|b| *b >= 0x80)?;
            let converted = raw[..at].to_vec();
            Some(Broken { converted, at })
        }
        _ => None,
    }
}

/// The first byte of `text` from which on fewer than [`CHUNK`] bytes are left. It starts a character.
pub(super) fn runs_out(text: &[u8]) -> usize {
    let mut at = (text.len() + 1).saturating_sub(CHUNK);
    while text.get(at).is_some_and(|byte| byte & 0xC0 == 0x80) {
        at += 1;
    }
    at
}

/// The bytes that a message about a failed conversion shows.
pub(super) fn shown_bytes(rest: &[u8]) -> String {
    let byte = |i| rest.get(i).copied().unwrap_or(0);
    let bytes: Vec<String> = (0..4).map(|i| format!("0x{:02X}", byte(i))).collect();
    bytes.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_text_can_be_read_for_the_most_part() {
        assert_eq!(runs_out(&[b'a'; 249]), 0);
        assert_eq!(runs_out(&[b'a'; 300]), 51);
        assert_eq!(runs_out("\u{e9}".repeat(125).as_bytes()), 2);
    }

    #[test]
    fn missing_bytes_are_shown_as_zero() {
        assert_eq!(shown_bytes(b"\xe9A"), "0xE9 0x41 0x00 0x00");
    }

    #[test]
    fn ascii_ends_at_the_first_other_byte() {
        let broken = convert(Encoding::Ascii, b"ab\xe9c").unwrap();
        assert_eq!((broken.converted, broken.at), (b"ab".to_vec(), 2));
        assert!(convert(Encoding::Ascii, b"abc").is_none());
    }
}
