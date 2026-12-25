//! Character-encoding detection and transcoding.
//!
//! Mirrors libxml2's built-in encoding handlers
//! (`third_party/libxml2/encoding.c`) for the set of encodings safexslt
//! supports: UTF-8, UTF-16LE/BE, US-ASCII, ISO-8859-1, ISO-8859-N,
//! windows-1251, windows-1252, Shift_JIS, UCS-2, EUC-JP and ISO-2022-JP. Names
//! we carry no tables for stay a hard error; the iconv-resolved UCS-2/EUC-JP/
//! ISO-2022-JP names are decoded through the hand-rolled tables where a judge
//! resolves them (the declaration road [`from_name`] and the hint road
//! [`iconv_input_encoding`]).
//!
//! Shift_JIS is the one entry with no libxml2 built-in handler —
//! `defaultHandlers[XML_CHAR_ENCODING_SHIFT_JIS]` is `{ NULL, NULL }` (encoding.c:340), so libxml2
//! hands it to iconv. Its byte table ([`crate::parse::sjis`]) was read off the oracle rather than
//! written by hand, because iconv's Shift_JIS is not a table we can derive. The names an input may
//! declare differ from those for output, and both sets were probed.
//!
//! The parser needs two things:
//!
//! * [`detect`] — BOM / leading-bytes sniffing, the equivalent of libxml2's
//!   `xmlDetectEncoding` (`parserInternals.c:1498`) and `xmlDetectCharEncoding`
//!   (`encoding.c:390`);
//! * [`from_name`] + [`resolve_encoding`] — the `encoding="..."` declaration of
//!   the XML declaration, the equivalent of `xmlSetDeclaredEncoding`
//!   (`parserInternals.c:1632`).
//!
//! [`decode`] turns bytes in any supported encoding into UTF-8 (the tree's
//! internal representation); [`encode`] is the inverse, used by the serializer
//! when `xsl:output` names a non-UTF-8 encoding.
//!
//! BOMs are *not* stripped by [`decode`]: [`detect`]/[`resolve_encoding`] report
//! how many leading bytes to skip and the caller advances past them first.

use std::sync::OnceLock;

use crate::Error;
use crate::parse::charset;
use crate::parse::cp932_ext;
use crate::parse::eucjp;
use crate::parse::wide;
use crate::parse::{byte_sets, escapes, multi, tscii, utf7};

/// An encoding safexslt can transcode (D1: hand-rolled tables, no dependency).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Encoding {
    Utf8,
    Utf16Le,
    Utf16Be,
    Ascii,
    Iso88591,
    /// ISO-8859-N for N in 2..=16, WITHOUT 12 —
    /// libxml2's static byte tables ([`crate::parse::iso_tables`]), compiled
    /// into the judge's build exactly when iconv is OFF (encoding.c:1373-1389;
    /// probes c03/e08 prove the judge resolves them, c04 rejects windows-1252).
    /// TWO producers: the HTML reader's mid-parse switch (the INPUT side,
    /// [`decode_iso8859x`]) and `xsl:output/@encoding` (the OUTPUT side, task
    /// [`output_handler`] resolves the names, and the
    /// judge's static table carries the OUTPUT direction UTF8ToISO8859x too,
    /// OUTSIDE the LIBXML_OUTPUT_ENABLED ifdef, so every save entry point
    /// transcodes them).
    Iso8859x(u8),
    Windows1251,
    Windows1252,
    /// One of the other charsets with one byte for each character ([`crate::parse::charset`]). Only on Linux.
    Charset(u8),
    /// One of the charsets that aren't ASCII below 0x80 or very rare ([`crate::parse::byte_sets`]). Only on Linux.
    Bytes(u8),
    /// The Tamil charset ([`crate::parse::tscii`]). Only on Linux.
    Tscii,
    /// One of the Chinese and Korean charsets ([`crate::parse::wide`]). Only on Linux.
    Wide(u8),
    /// One of the rarer charsets with several bytes per character ([`crate::parse::multi`]). Only on Linux.
    Multi(u8),
    /// One of the rarer charsets with escape sequences ([`crate::parse::escapes`]). Only on Linux.
    Escaped(escapes::Kind),
    /// UTF-7 and the forms with four bytes ([`crate::parse::utf7`]). Only on Linux.
    Unicode(utf7::Form),
    /// A variable-width Japanese encoding. The mapping is the
    /// probe-derived table in [`crate::parse::sjis`]; code points outside it
    /// cannot be represented and become character references on the save path.
    ShiftJis,
    /// ISO-10646-UCS-2: fixed-width 16-bit BMP units, LITTLE-endian on the Linux judge's iconv
    /// (probed: `[41 00]` → 'A', `[00 41]` → U+4100, an odd trailing byte is dropped). A unit in
    /// 0xD800..=0xDFFF is a surrogate the UCS-2 → UTF-8 conversion rejects (iconv EILSEQ → the
    /// parser halts, rc 6). The Windows judge has no iconv, so the name reaches no handler there —
    /// only the Linux resolvers produce this variant.
    Ucs2,
    /// EUC-JP: variable-width Japanese, decoded with the JIS X 0201/0208/0212 tables
    /// ([`crate::parse::jis_tables`]) — the exact mappings the Linux judge's iconv applies (probed:
    /// every reachable sequence, 13009 mapped code points). BOTH directions: [`output_handler`]
    /// resolves `euc-jp`/`eucjp` for output on both platforms ([`crate::parse::eucjp`] encodes),
    /// and the Linux input resolvers produce the variant for decoding.
    EucJp,
    /// ISO-2022-JP: variable-width Japanese whose code sets are selected by
    /// escape sequences in the stream itself — the state machine of RFC 1468
    /// ([`crate::parse::iso2022jp`]). Its JIS X 0201/0208 tables are the EUC-JP
    /// ones — the JIS-form bytes index the same grid. BOTH directions:
    /// [`output_handler`] resolves `iso-2022-jp`/`csiso2022jp` for output on
    /// both platforms (and `iso2022jp` on Linux only — the Windows oracle
    /// passes it through, probed), and the Linux input resolvers produce the
    /// variant for decoding.
    Iso2022jp,
}

fn encoding_label(enc: Encoding) -> &'static str {
    match enc {
        Encoding::Utf8 => "UTF-8",
        Encoding::Utf16Le => "UTF-16LE",
        Encoding::Utf16Be => "UTF-16BE",
        Encoding::Ascii => "US-ASCII",
        Encoding::Iso88591 => "ISO-8859-1",
        Encoding::Iso8859x(n) => iso8859x_label(n),
        Encoding::Windows1251 => "windows-1251",
        Encoding::Windows1252 => "windows-1252",
        Encoding::Charset(at) => charset::label(at),
        Encoding::Bytes(at) => byte_sets::label(at),
        Encoding::Tscii => "TSCII",
        Encoding::Wide(at) => wide::label(at),
        Encoding::Multi(at) => multi::label(at),
        Encoding::Escaped(kind) => kind.label(),
        Encoding::Unicode(form) => form.label(),
        Encoding::ShiftJis => "Shift_JIS",
        Encoding::Ucs2 => "ISO-10646-UCS-2",
        // xmlGetCharEncodingName's spellings (encoding.c:1291-1296).
        Encoding::EucJp => "EUC-JP",
        Encoding::Iso2022jp => "ISO-2022-JP",
    }
}

/// The canonical name of an [`Encoding::Iso8859x`] (xmlGetCharEncodingName,
/// encoding.c:1276-1290). N = 1 and N = 12 are not table charsets; the
/// fallback name is unreachable in practice.
fn iso8859x_label(n: u8) -> &'static str {
    match n {
        2 => "ISO-8859-2",
        3 => "ISO-8859-3",
        4 => "ISO-8859-4",
        5 => "ISO-8859-5",
        6 => "ISO-8859-6",
        7 => "ISO-8859-7",
        8 => "ISO-8859-8",
        9 => "ISO-8859-9",
        10 => "ISO-8859-10",
        11 => "ISO-8859-11",
        13 => "ISO-8859-13",
        14 => "ISO-8859-14",
        15 => "ISO-8859-15",
        16 => "ISO-8859-16",
        _ => "ISO-8859",
    }
}

fn unsupported(what: &str) -> Error {
    Error::Xml(format!("unsupported encoding: {what}"))
}

// ---------------------------------------------------------------------------
// Tables
// ---------------------------------------------------------------------------

/// windows-1251 bytes `0x80..=0xFF` -> code point, from the official Unicode
/// mapping (unicode.org/Public/MAPPINGS/VENDORS/MICSFT/WINDOWS/CP1251.TXT).
/// `0x00..=0x7F` is ASCII identity and handled in [`cp1251_byte`]. Byte `0x98`
/// is *undefined* in windows-1251; the slot below is a don't-care and
/// [`cp1251_byte`] rejects it.
const CP1251_HIGH: [u32; 128] = [
    // 0x80..=0x8F
    0x0402, 0x0403, 0x201A, 0x0453, 0x201E, 0x2026, 0x2020, 0x2021, 0x20AC, 0x2030, 0x0409, 0x2039,
    0x040A, 0x040C, 0x040B, 0x040F,
    // 0x90..=0x9F (index 0x18 == byte 0x98 is undefined)
    0x0452, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013, 0x2014, 0x0000, 0x2122, 0x0459, 0x203A,
    0x045A, 0x045C, 0x045B, 0x045F, // 0xA0..=0xAF
    0x00A0, 0x040E, 0x045E, 0x0408, 0x00A4, 0x0490, 0x00A6, 0x00A7, 0x0401, 0x00A9, 0x0404, 0x00AB,
    0x00AC, 0x00AD, 0x00AE, 0x0407, // 0xB0..=0xBF
    0x00B0, 0x00B1, 0x0406, 0x0456, 0x0491, 0x00B5, 0x00B6, 0x00B7, 0x0451, 0x2116, 0x0454, 0x00BB,
    0x0458, 0x0405, 0x0455, 0x0457, // 0xC0..=0xCF: Cyrillic capital A..Pe
    0x0410, 0x0411, 0x0412, 0x0413, 0x0414, 0x0415, 0x0416, 0x0417, 0x0418, 0x0419, 0x041A, 0x041B,
    0x041C, 0x041D, 0x041E, 0x041F, // 0xD0..=0xDF: Cyrillic capital Er..Ya
    0x0420, 0x0421, 0x0422, 0x0423, 0x0424, 0x0425, 0x0426, 0x0427, 0x0428, 0x0429, 0x042A, 0x042B,
    0x042C, 0x042D, 0x042E, 0x042F, // 0xE0..=0xEF: Cyrillic small a..pe
    0x0430, 0x0431, 0x0432, 0x0433, 0x0434, 0x0435, 0x0436, 0x0437, 0x0438, 0x0439, 0x043A, 0x043B,
    0x043C, 0x043D, 0x043E, 0x043F, // 0xF0..=0xFF: Cyrillic small er..ya
    0x0440, 0x0441, 0x0442, 0x0443, 0x0444, 0x0445, 0x0446, 0x0447, 0x0448, 0x0449, 0x044A, 0x044B,
    0x044C, 0x044D, 0x044E, 0x044F,
];

/// windows-1252 bytes `0x80..=0x9F` -> code point, from libxml2's own built-in
/// table (`third_party/libxml2/codegen/charset.inc`, `xmlunicodetable_windows_1252`).
/// `0x00..=0x7F` and `0xA0..=0xFF` are identity (see [`cp1252_byte`]).
const CP1252_SPECIAL: [u32; 32] = [
    0x20AC, 0x0081, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, 0x02C6, 0x2030, 0x0160, 0x2039,
    0x0152, 0x008D, 0x017D, 0x008F, 0x0090, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013, 0x2014,
    0x02DC, 0x2122, 0x0161, 0x203A, 0x0153, 0x009D, 0x017E, 0x0178,
];

// ---------------------------------------------------------------------------
// Byte <-> code point mappings for the 8-bit encodings
// ---------------------------------------------------------------------------

fn cp_ascii(b: u8) -> Option<u32> {
    if b < 0x80 { Some(u32::from(b)) } else { None }
}

fn cp_iso88591(b: u8) -> Option<u32> {
    Some(u32::from(b))
}

fn cp1251_byte(b: u8) -> Option<u32> {
    if b < 0x80 {
        Some(u32::from(b))
    } else if b == 0x98 {
        None // undefined in windows-1251
    } else {
        Some(CP1251_HIGH[usize::from(b) - 0x80])
    }
}

fn cp1252_byte(b: u8) -> Option<u32> {
    if b < 0x80 {
        Some(u32::from(b))
    } else if b < 0xA0 {
        Some(CP1252_SPECIAL[usize::from(b) - 0x80])
    } else {
        Some(u32::from(b))
    }
}

/// Code point -> byte for US-ASCII output.
fn cp_ascii_byte(cp: u32) -> Option<u8> {
    if cp < 0x80 { Some(cp as u8) } else { None }
}

/// Code point -> byte for ISO-8859-1 output.
fn cp_iso88591_byte(cp: u32) -> Option<u8> {
    if cp <= 0xFF { Some(cp as u8) } else { None }
}

/// Code point -> byte for windows-1251 output (inverse of [`cp1251_byte`]).
fn cp1251_cp_to_byte(cp: u32) -> Option<u8> {
    if cp < 0x80 {
        return Some(cp as u8);
    }
    for b in 0x80u16..=0xFFu16 {
        if b == 0x98 {
            continue;
        }
        if CP1251_HIGH[usize::from(b) - 0x80] == cp {
            return Some(b as u8);
        }
    }
    None
}

/// Code point -> byte for windows-1252 output (inverse of [`cp1252_byte`]).
fn cp1252_cp_to_byte(cp: u32) -> Option<u8> {
    if cp < 0x80 {
        return Some(cp as u8);
    }
    if (0xA0..=0xFF).contains(&cp) {
        return Some(cp as u8);
    }
    for b in 0x80u16..=0x9Fu16 {
        if CP1252_SPECIAL[usize::from(b) - 0x80] == cp {
            return Some(b as u8);
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Detection
// ---------------------------------------------------------------------------

/// Sniff the encoding from the leading bytes, mirroring libxml2's
/// `xmlDetectEncoding`/`xmlDetectCharEncoding`.
///
/// Returns `Ok(Some((encoding, skip)))` where `skip` is the number of leading
/// bytes (a BOM) the caller must advance past before decoding. `Ok(None)` means
/// nothing was detected — the caller should default to UTF-8 (XML's default).
/// `Err` for leading bytes that indicate an encoding we do not support
/// (UCS-4, EBCDIC); libxml2 would hand those to iconv, but D1 makes them errors.
pub fn detect(bytes: &[u8]) -> Result<Option<(Encoding, usize)>, Error> {
    let n = bytes.len();
    if n >= 4 {
        match (bytes[0], bytes[1], bytes[2], bytes[3]) {
            // Only an iconv knows this one, and the real program on Windows has none.
            (0x00, 0x00, 0x00, 0x3C) if cfg!(not(windows)) => {
                return Ok(Some((Encoding::Unicode(utf7::Form::FourBig), 0)));
            }
            (0x00, 0x00, 0x00, 0x3C) => return Err(unsupported("UCS-4BE")),
            (0x00, 0x3C, 0x00, 0x3F) => return Ok(Some((Encoding::Utf16Be, 0))),
            (0x3C, 0x00, 0x00, 0x00) => return Err(unsupported("UCS-4LE")),
            (0x3C, 0x00, 0x3F, 0x00) => return Ok(Some((Encoding::Utf16Le, 0))),
            (0x4C, 0x6F, 0xA7, 0x94) => {
                let found = detect_ebcdic(bytes).ok_or_else(|| unsupported("EBCDIC"))?;
                return Ok(Some((found, 0)));
            }
            (0xEF, 0xBB, 0xBF, _) => return Ok(Some((Encoding::Utf8, 3))),
            (0xFE, 0xFF, _, _) => return Ok(Some((Encoding::Utf16Be, 2))),
            (0xFF, 0xFE, _, _) => return Ok(Some((Encoding::Utf16Le, 2))),
            _ => {}
        }
    }
    if n >= 2 && bytes[0] == 0xFE && bytes[1] == 0xFF {
        return Ok(Some((Encoding::Utf16Be, 2)));
    }
    if n >= 2 && bytes[0] == 0xFF && bytes[1] == 0xFE {
        return Ok(Some((Encoding::Utf16Le, 2)));
    }
    Ok(None)
}

/// What [`detect_char_encoding`] answers: the `xmlCharEncoding` values
/// `xmlDetectCharEncoding` can return besides NONE and ERROR.
///
/// These are deliberately NOT [`Encoding`] values. Four of them (the UCS-4 shapes and EBCDIC) have
/// no handler in the oracle's build, so libxml2 reports `encoding not supported: %s` and STOPS the
/// parser (parserInternals.c:1160-1170 `__xmlErrEncoding` + `xmlStopParser`) — for xsltproc the
/// input is then not read at all: probed (UCS-4BE), `a07.html` (UCS-4LE), `a09.html` (EBCDIC),
/// `b02.html`/`b03.html` (UCS4_2143/3412), all rc 6 with `unable to parse` and NO output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CharEncoding {
    /// `<?xm` — the XML prolog shape, and the UTF-8 BOM.
    Utf8,
    Utf16Le,
    Utf16Be,
    Ucs4Be,
    Ucs4Le,
    /// `00 00 3C 00` — UCS-4, byte order 2143.
    Ucs4_2143,
    /// `00 3C 00 00` — UCS-4, byte order 3412.
    Ucs4_3412,
    Ebcdic,
}

impl CharEncoding {
    /// `xmlGetCharEncodingName` (encoding.c:1249) — the canonical name, which is
    /// the text libxml2 puts in `encoding not supported: %s`. The probe agrees:
    /// a14-family UCS-4 inputs print `ISO-10646-UCS-4`, a09 prints `EBCDIC`.
    pub fn label(&self) -> &'static str {
        match self {
            CharEncoding::Utf8 => "UTF-8",
            CharEncoding::Utf16Le | CharEncoding::Utf16Be => "UTF-16",
            CharEncoding::Ucs4Be
            | CharEncoding::Ucs4Le
            | CharEncoding::Ucs4_2143
            | CharEncoding::Ucs4_3412 => "ISO-10646-UCS-4",
            CharEncoding::Ebcdic => "EBCDIC",
        }
    }

    /// The encoding the resource is decoded with once the switch happened, or
    /// `None` when libxml2 has no handler — most UCS-4 shapes, and EBCDIC on Windows, which
    /// stop the parser instead (see [`CharEncoding`]).
    pub fn decode_with(&self, bytes: &[u8]) -> Option<Encoding> {
        match self {
            CharEncoding::Utf8 => Some(Encoding::Utf8),
            CharEncoding::Utf16Le => Some(Encoding::Utf16Le),
            CharEncoding::Utf16Be => Some(Encoding::Utf16Be),
            // Only iconv has the name, and with it the order of the bytes is always this one.
            CharEncoding::Ucs4Be if cfg!(not(windows)) => {
                Some(Encoding::Unicode(utf7::Form::FourBig))
            }
            CharEncoding::Ucs4Be
            | CharEncoding::Ucs4Le
            | CharEncoding::Ucs4_2143
            | CharEncoding::Ucs4_3412 => None,
            CharEncoding::Ebcdic => detect_ebcdic(bytes),
        }
    }
}

/// The charset of a document that starts with `<?xm` in EBCDIC. Its first 199 characters are read as EBCDIC-US to find
/// the declaration (`xmlDetectEBCDIC`, parserInternals.c:1015). When that can't be done, because the document is longer
/// or has a byte which EBCDIC-US lacks, EBCDIC-US stays. `None` when nothing is known for the declared name, and always
/// on Windows, where the real program has no iconv.
fn detect_ebcdic(bytes: &[u8]) -> Option<Encoding> {
    let us = iconv_input_encoding("ebcdic-us").filter(|_| cfg!(not(windows)))?;
    // Without room for everything the conversion counts as failed too.
    let Some(text) = decode(us, bytes).ok().filter(|text| text.len() < 200) else {
        return Some(us);
    };
    let text = String::from_utf8_lossy(&text);
    let Some(name) = ebcdic_declaration(&text) else {
        return Some(us);
    };
    match input_handler(name)? {
        InputHandler::Encode(enc) => Some(enc),
        InputHandler::Broken => None,
    }
}

/// The value of the first `encoding=` before a `>`.
fn ebcdic_declaration(text: &str) -> Option<&str> {
    let head = &text[..text.find('>').unwrap_or(text.len())];
    let blank = |c: char| matches!(c, ' ' | '\t' | '\n' | '\r');
    let (_, after) = head.split_once("encoding")?;
    let value = after.trim_start_matches(blank).strip_prefix('=')?;
    let value = value.trim_start_matches(blank);
    let quote = value.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    let name = value[1..].split(quote).next()?;
    let part = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-');
    let closed = value[1..].len() > name.len();
    (closed && name.chars().all(part)).then_some(name)
}

/// Sniff the encoding from the leading bytes exactly the way libxml2's
/// `xmlDetectCharEncoding` (encoding.c:947) does. BOTH readers call this same
/// function at the top of their document parse — the XML one at parser.c:7006,
/// the HTML one at HTMLparser.c:4982 — each guarded by "no `--encoding` given"
/// and "at least 4 bytes left".
///
/// `None` is XML_CHAR_ENCODING_NONE, "nothing detected": no switch happens and
/// the reader keeps reading the RAW bytes until it meets a non-ASCII one
/// (`htmlCurrentChar`'s flow conversion, HTMLparser.c:418-460).
///
/// This is NOT [`detect`]: that one folds the document's declaration in and
/// turns the UCS-4 shapes into an error, while this returns libxml2's raw
/// answer. The ladder is the C's — the four-byte shapes first, then the three-byte
/// UTF-8 BOM, then the two-byte UTF-16 BOMs.
pub fn detect_char_encoding(bytes: &[u8]) -> Option<CharEncoding> {
    if bytes.len() >= 4 {
        let (a, b, c, d) = (bytes[0], bytes[1], bytes[2], bytes[3]);
        if (a, b, c, d) == (0x00, 0x00, 0x00, 0x3C) {
            return Some(CharEncoding::Ucs4Be);
        }
        if (a, b, c, d) == (0x3C, 0x00, 0x00, 0x00) {
            return Some(CharEncoding::Ucs4Le);
        }
        if (a, b, c, d) == (0x00, 0x00, 0x3C, 0x00) {
            return Some(CharEncoding::Ucs4_2143);
        }
        if (a, b, c, d) == (0x00, 0x3C, 0x00, 0x00) {
            return Some(CharEncoding::Ucs4_3412);
        }
        if (a, b, c, d) == (0x4C, 0x6F, 0xA7, 0x94) {
            return Some(CharEncoding::Ebcdic);
        }
        if (a, b, c, d) == (0x3C, 0x3F, 0x78, 0x6D) {
            return Some(CharEncoding::Utf8);
        }
        if (a, b, c, d) == (0x3C, 0x00, 0x3F, 0x00) {
            return Some(CharEncoding::Utf16Le);
        }
        if (a, b, c, d) == (0x00, 0x3C, 0x00, 0x3F) {
            return Some(CharEncoding::Utf16Be);
        }
    }
    if bytes.len() >= 3 && bytes[0] == 0xEF && bytes[1] == 0xBB && bytes[2] == 0xBF {
        return Some(CharEncoding::Utf8);
    }
    if bytes.len() >= 2 {
        if (bytes[0], bytes[1]) == (0xFE, 0xFF) {
            return Some(CharEncoding::Utf16Be);
        }
        if (bytes[0], bytes[1]) == (0xFF, 0xFE) {
            return Some(CharEncoding::Utf16Le);
        }
    }
    None
}

/// Decode UTF-8 the way the readers' character scanner does
/// (HTMLparser.c:470-560 `htmlCurrentChar`'s UTF-8 branch) — LENIENT, where
/// [`decode`] is strict.
///
/// A well-formed 2/3/4-byte sequence decodes normally. Anything else — a bare
/// continuation byte, a truncated tail, an overlong form, a 4-byte value below
/// U+10000 — records `Input is not proper UTF-8, indicate encoding !` and then
/// (HTMLparser.c:533-563) installs ISO-8859-1 **for the REST of the resource**:
/// `xmlSwitchEncoding` → `xmlSwitchInputEncoding` shrinks the buffer at the
/// cursor and `xmlCharEncInput` re-decodes everything from there as latin-1. So
/// the bad byte is not decoded on its own and parsing carries on — the whole
/// tail comes out as latin-1.
///
/// Probed: `e01.html` (a UTF-8 BOM + `AB\xe9\xc3\xa9CD`) gives `AB` é Ã © `CD` — the `\xc3\xa9`
/// AFTER the bad byte is latin-1, not é; `f05.html` (`AB\x80\xc3\xa9CD`) gives U+0080 Ã ©;
/// `f06.html` (a truncated `\xe2\x82`) gives U+00E2 U+0082. our probes (`\xe9\xe8`) agrees either
/// way, which is why the per-byte model survived that probe.
///
/// Surrogates and numbers over U+10FFFF are NOT rejected — the C checks no such range — so their
/// bytes stay in the answer, which is no UTF-8 then.
pub fn decode_utf8_lenient(bytes: &[u8]) -> Vec<u8> {
    decode_utf8_lenient_at(bytes).0
}

/// [`decode_utf8_lenient`], plus WHERE the latin-1 tail starts: the `None` arm's
/// index — the first byte of the invalid sequence, in `bytes`' own coordinates.
///
/// That offset is not just bookkeeping. The C's `encoding_error` road calls
/// `xmlSwitchEncoding(8859_1)`, which finds the static ISO-8859-1 handler and INSTALLS it
/// (parserInternals.c:1166 → :1189-1309) — and an installed encoder is what makes
/// `xmlSwitchInputEncoding` return EARLY for every later switch (:1212-1228). The driver needs the
/// offset to tell a `<meta>` that sits AHEAD of the fallback (a real switch) from one that sits
/// BEHIND it (frozen.
pub fn decode_utf8_lenient_at(bytes: &[u8]) -> (Vec<u8>, Option<usize>) {
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        if c & 0x80 == 0 {
            out.push(c);
            i += 1;
            continue;
        }
        match utf8_sequence(bytes, i) {
            Some((val @ 0xD800..=0xDFFF, len)) => {
                push_surrogate_bytes(&mut out, val);
                i += len;
            }
            Some((0x11_0000.., len)) => {
                out.extend_from_slice(&bytes[i..i + len]);
                i += len;
            }
            Some((val, len)) => {
                push_codepoint(&mut out, val);
                i += len;
            }
            None => {
                // `encoding_error`: ISO-8859-1 takes over from here on.
                latin1_tail(&bytes[i..], &mut out);
                return (out, Some(i));
            }
        }
    }
    (out, None)
}

/// The tail of [`decode_utf8_lenient`]: `isolat1ToUTF8` (encoding.c:311-341) —
/// every byte below 0x80 is itself, every byte above becomes its two-byte UTF-8.
fn latin1_tail(bytes: &[u8], out: &mut Vec<u8>) {
    for &b in bytes {
        if b < 0x80 {
            out.push(b);
        } else {
            out.push((b >> 6) | 0xC0);
            out.push((b & 0x3F) | 0x80);
        }
    }
}

/// One UTF-8 sequence starting at `i`, decided by the C's OWN checks
/// (HTMLparser.c:476-527): `None` is its `goto encoding_error`. Note the C never
/// tests `cur[3]`'s lead bits against `cur[2]`'s — only the value range matters.
pub(super) fn utf8_sequence(bytes: &[u8], i: usize) -> Option<(u32, usize)> {
    let c = bytes[i];
    let avail = bytes.len() - i;
    if c & 0x40 == 0 {
        return None;
    }
    if avail < 2 || (bytes[i + 1] & 0xC0) != 0x80 {
        return None;
    }
    if c & 0xE0 == 0xE0 {
        if avail < 3 || (bytes[i + 2] & 0xC0) != 0x80 {
            return None;
        }
        if c & 0xF0 == 0xF0 {
            if (c & 0xF8) != 0xF0 || avail < 4 || (bytes[i + 3] & 0xC0) != 0x80 {
                return None;
            }
            let val = (u32::from(c & 0x07) << 18)
                | (u32::from(bytes[i + 1] & 0x3F) << 12)
                | (u32::from(bytes[i + 2] & 0x3F) << 6)
                | u32::from(bytes[i + 3] & 0x3F);
            if val < 0x10000 {
                return None;
            }
            return Some((val, 4));
        }
        let val = (u32::from(c & 0x0F) << 12)
            | (u32::from(bytes[i + 1] & 0x3F) << 6)
            | u32::from(bytes[i + 2] & 0x3F);
        if val < 0x800 {
            return None;
        }
        return Some((val, 3));
    }
    let val = (u32::from(c & 0x1F) << 6) | u32::from(bytes[i + 1] & 0x3F);
    if val < 0x80 {
        return None;
    }
    Some((val, 2))
}

/// Look up an encoding by the name used in an XML declaration, matching
/// libxml2's `xmlEncTable` case-insensitively (`xmlStrcasecmp`, encoding.c:609).
///
/// Returns `None` for names safexslt does not support. Note `windows-1251` is
/// absent from libxml2's static table (it resolves there via iconv); we accept
/// it explicitly because D1 hand-rolls it and the corpus needs it. Plain
/// `UTF-16` maps to UTF-16LE for input, matching libxml2's backward-compatible
/// mapping (encoding.c:648).
///
/// The Shift_JIS arm is the PROBED input set, not libxml2's static table: iconv resolves
/// `shift_jis`/`shift-jis`/`sjis`/`ms_kanji`/`csshiftjis`/ `cp932` and rejects
/// `ms932`/`windows-31j`/`x-sjis` (which error here, as the oracle does). Is the source.
///
/// The UCS-2/EUC-JP/ISO-2022-JP arms are the iconv-resolved names too (the
/// same set [`iconv_input_encoding`] carries), split by which judge can
/// resolve them. A UCS-2 document is UTF-16, so its declaration is invisible
/// to the difftest's byte scan and the Windows judge is the no-iconv xsltproc,
/// which rejects `ucs-2` — that name stays Linux-only. EUC-JP and ISO-2022-JP
/// are ASCII-compatible, their declarations ARE visible, and the Windows
/// oracle resolves `euc-jp`/`eucjp` and `iso-2022-jp`/`csiso2022jp`, so those
/// resolve on BOTH platforms. `iso2022jp` (no hyphens) is a glibc alias the
/// Linux judge accepts but the Windows oracle rejects, so it stays Linux-only.
pub fn from_name(name: &str) -> Option<Encoding> {
    match name.to_ascii_lowercase().as_str() {
        "utf-8" | "utf8" => Some(Encoding::Utf8),
        "utf-16le" => Some(Encoding::Utf16Le),
        "utf-16be" => Some(Encoding::Utf16Be),
        "utf-16" | "utf16" => Some(Encoding::Utf16Le),
        "us-ascii" | "ascii" | "ansi_x3.4-1968" => Some(Encoding::Ascii),
        "iso-8859-1" | "iso8859-1" | "iso88591" | "iso_8859-1" | "iso-ir-100" | "csisolatin1"
        | "cp819" | "ibm819" | "l1" | "latin1" | "iso latin 1" | "iso-latin-1" => {
            Some(Encoding::Iso88591)
        }
        "windows-1251" | "cp1251" => Some(Encoding::Windows1251),
        "windows-1252" | "cp1252" => Some(Encoding::Windows1252),
        // Shift_JIS input names. This is the INPUT-declaration set, NOT the OUTPUT alias set
        // ([`shift_jis_name`]): shows iconv resolves these six and rejects ms932/windows-31j/x-sjis
        // (they error on an input declaration, as the oracle does). `cp932` belongs here — the
        // input probe settles it as resolved.
        "shift_jis" | "shift-jis" | "sjis" | "ms_kanji" | "csshiftjis" | "cp932" => {
            Some(Encoding::ShiftJis)
        }
        // UCS-2: Linux-only. The Linux judge's iconv resolves `ucs-2`/`ucs2` in any casing; the
        // Windows judge has no iconv and rejects the name. `ucs_2` and the canonical
        // `ISO-10646-UCS-2` are rejected too (glibc carries no module under those names).
        #[cfg(not(windows))]
        "ucs-2" | "ucs2" => Some(Encoding::Ucs2),
        // EUC-JP and ISO-2022-JP: BOTH platforms. Their declarations are ASCII-visible, so the
        // Windows oracle (libxml2 built with iconv) judges these cases and resolves
        // `euc-jp`/`eucjp` and `iso-2022-jp`/ `csiso2022jp`; the Linux judge's glibc iconv resolves
        // the same names. `iso2022jp` (no hyphens) is a glibc alias only the Linux judge accepts,
        // so it stays Linux-only. `euc_jp`/`x-euc-jp`/`EUC-JP-2`/`JIS`/`CSJIS` are rejected by
        // both; `ISO-2022-JP-2` resolves but is the iso2022jp2 variant we do not carry.
        "euc-jp" | "eucjp" => Some(Encoding::EucJp),
        "iso-2022-jp" | "csiso2022jp" => Some(Encoding::Iso2022jp),
        #[cfg(not(windows))]
        "iso2022jp" => Some(Encoding::Iso2022jp),
        _ => iso8859x_encoding(name).or_else(|| system_charset(name)),
    }
}

/// The charsets that only an iconv knows: the real program on Windows has none.
fn system_charset(name: &str) -> Option<Encoding> {
    if cfg!(windows) {
        return None;
    }
    iconv_input_encoding(name)
}

/// The charsets that are read from tables made for them.
fn iconv_charset(name: &str) -> Option<Encoding> {
    if name.eq_ignore_ascii_case("tscii") {
        return Some(Encoding::Tscii);
    }
    let name = byte_sets::usual_name(name).unwrap_or(name);
    charset::by_name(name)
        .or_else(|| wide::by_name(name))
        .or_else(|| byte_sets::by_name(name))
        .or_else(|| multi::by_name(name))
        .or_else(|| escapes::by_name(name))
        .or_else(|| utf7::by_name(name))
}

/// The Shift_JIS names libxslt resolves for `xsl:output/@encoding`.
///
/// libxml2's alias table maps them to `XML_CHAR_ENCODING_SHIFT_JIS` (encoding.c:98/203-206), whose
/// static handler is `{ NULL, NULL }` (encoding.c:340), so iconv resolves them by the ORIGINAL
/// name. The real one shows that iconv accepts these five and leaves `ms932`, `windows-31j`, `x-sjis`,
/// `50220`, `50221`, `SJS` and `ujis` as plain UTF-8. `cp932` ALSO resolves for output, but it is
/// not listed here: [`output_handler`] reaches it through the [`from_name`] fallback instead, so
/// this predicate stays the five alias-table names.
fn shift_jis_name(lower: &str) -> bool {
    matches!(
        lower,
        "shift_jis" | "shift-jis" | "sjis" | "ms_kanji" | "csshiftjis"
    )
}

/// The encoder libxslt installs in the OUTPUT buffer for
/// `xsl:output/@encoding`, i.e. what `xmlFindCharEncodingHandler`
/// resolves for that name — restricted to what D1 hand-rolls (no iconv).
///
/// This is NOT [`from_name`]: that resolves the encoding a document declares for *itself*, and the
/// two name sets differ on the output side. The probes show `UTF16LE`, `unicode` and `csunicode`
/// reaching no handler at all, so libxslt writes those buffers as plain UTF-8; transcoding them
/// here would be a divergence we do not have today. Everything else resolves (the ISO-8859-1
/// aliases via iconv — probes r1/r3-r6 — and `ANSI_X3.4-1968` to ASCII).
///
/// Returns `None` for a name with no handler: the bytes go out untouched.
/// The `bool` is "write an `FF FE` BOM first" — only `UTF8ToUTF16`
/// (encoding.c:701-725) does that, reached through the canonical name
/// `UTF-16` (and `UTF16`, via `xmlParseCharEncoding` encoding.c:1196 →
/// `xmlGetCharEncodingName` :1257 → the static table).
///
/// ISO-8859-N: the judge's static table carries the OUTPUT direction too (UTF8ToISO8859x,
/// encoding.c:1373-1389 — compiled in whenever iconv/ICU are off, OUTSIDE the LIBXML_OUTPUT_ENABLED
/// ifdef), so [`iso8859x_encoding`] resolves the 14 names before the [`from_name`] fallback.
/// Probed — every shape the judge transcodes, char-refs and passes through matches the model.
pub fn output_handler(name: &str) -> Option<(Encoding, bool)> {
    let lower = name.to_ascii_lowercase();
    if cfg!(windows)
        && matches!(
            lower.as_str(),
            "utf16le" | "utf16be" | "unicode" | "csunicode" | "unicodefeff"
        )
    {
        return None;
    }
    if shift_jis_name(&lower) {
        return Some((Encoding::ShiftJis, false));
    }
    // UCS-2 output: both judges transcode it, with a platform-split endianness (probed over the
    // whole valid-XML BMP). The difftest's Windows oracle answers BIG-endian pairs (`003C
    // 006F...`); the Linux judge's iconv answers LITTLE-endian (`3C00 6F00...`). Neither writes a
    // BOM for the plain name. `ISO-10646-UCS-2`/`Unicode-1.1` PASS THROUGH on Linux and are NOT
    // resolved here; `csUnicode` transcodes WITH a BOM — rare, left alone.
    if matches!(lower.as_str(), "ucs-2" | "ucs2") {
        return Some((Encoding::Ucs2, false));
    }
    // EUC-JP output: both judges transcode it with identical bytes EXCEPT the
    // C1 controls, which split by platform (probed) — the split lives in the
    // encoder ([`crate::parse::eucjp`]), not in name resolution. No BOM.
    // `euc_jp`, `EUC-JP-2` and `x-euc-jp` resolve to nothing on the judge's
    // iconv (probed) and pass through here too.
    if matches!(lower.as_str(), "euc-jp" | "eucjp") {
        return Some((Encoding::EucJp, false));
    }
    // ISO-2022-JP output: `iso-2022-jp` and `csiso2022jp` resolve on BOTH judges; `iso2022jp` (no
    // hyphens) resolves only on Linux, where the judge's iconv knows it — the Windows oracle passes
    // it through. No BOM. The encoder is [`crate::parse::iso2022jp`].
    if matches!(lower.as_str(), "iso-2022-jp" | "csiso2022jp") {
        return Some((Encoding::Iso2022jp, false));
    }
    if !cfg!(windows) && lower == "iso2022jp" {
        return Some((Encoding::Iso2022jp, false));
    }
    if let Some(enc) = iso8859x_encoding(name) {
        return Some((enc, false));
    }
    from_name(name).map(|enc| (enc, matches!(lower.as_str(), "utf-16" | "utf16")))
}

/// The ISO-8859-N names, for input and output, mirroring
/// `xmlFindCharEncodingHandler` for them (no iconv/ICU, empty alias table):
///
/// 1. the static table, case-insensitive (encoding.c:1753-1762): `ISO-8859-N`
///    for N in 2..=11 and 13..=16 — there is NO 12 (:1375-1388);
/// 2. the canonical-name fallback (:1862-1872): `xmlParseCharEncoding` knows
///    ISO-LATIN-2 / "ISO LATIN 2" (and only 1 and 2 among the ISO-LATIN
///    aliases, :1211-1217), whose canonical name ISO-8859-2 has a static
///    entry — so those two spellings resolve too (probed: both transcode).
///    `xmlParseCharEncoding` stops at ISO-8859-9, so ISO-LATIN-10..16 and
///    anything past 16 resolve through nothing (probed: UTF-8 passthrough).
fn iso8859x_encoding(name: &str) -> Option<Encoding> {
    if let Some(enc) = iso8859x_from_upper(&name.to_ascii_uppercase()) {
        return Some(enc);
    }
    let canon = canonical_encoding_name(name)?;
    if canon == name {
        return None; // the fixed point: the fallback found nothing new
    }
    iso8859x_from_upper(&canon.to_ascii_uppercase())
}

/// Resolve the final encoding for a document: BOM/leading-byte detection wins
/// over the declared encoding (libxml2 `xmlDetectEncoding` +
/// `xmlSetDeclaredEncoding`: once sniffing sets an encoding, a mismatched
/// declaration only warns and the sniffed one is kept). With nothing sniffed,
/// the declaration is used; an unknown declared encoding is an error (D1). With
/// neither, the XML default UTF-8 applies.
///
/// `declared` is the already-extracted `encoding="..."` value (the tokenizer in
/// This code supplies it). `skip` is the number of leading bytes to strip.
pub fn resolve_encoding(bytes: &[u8], declared: Option<&str>) -> Result<(Encoding, usize), Error> {
    // Without the two-byte shapes the sniff finds, a document that says UTF-16 is read as it is
    // (parser.c:10392-10405).
    let wide = |name: &&str| {
        ["UTF-16", "UTF16"]
            .iter()
            .any(|w| w.eq_ignore_ascii_case(name))
    };
    let sniffed = detect(bytes)?;
    if declared.as_ref().is_some_and(wide) && sniffed.is_none() {
        return Ok((Encoding::Utf8, 0));
    }
    if let Some((enc, skip)) = sniffed {
        // The SNIFFED encoding wins, but libxml2 still resolves the declaration's name and a name
        // with no handler is FATAL (parser.c:10394-10437 `xmlFindCharEncodingHandler` → NULL →
        // `XML_ERR_UNSUPPORTED_ENCODING`, which stops the parse at :10603). Probed: a UTF-8 BOM
        // plus `encoding="BOGUS"` is rc 6 on the judge.
        if let Some(name) = declared {
            let declared_enc = from_name(name).ok_or_else(|| unsupported(name))?;
            // A UCS-2 declaration on a UTF-8-sniffed document (a BOM): the
            // sniff installed NO encoder, so libxml2 installs the UCS-2 handler
            // and RE-DECODES everything from the cursor on in it (parser.c:
            // 10420-10438 -> xmlSwitchInputEncoding, parserInternals.c:1189).
            // The declaration's own terminator is re-paired as 16-bit units, so
            // the parse always fails there (probed: rc 6, "Blank needed here" +
            // garbled text). Fail here too. (`Encoding::Ucs2` only arises on
            // Linux — see [`from_name`].)
            if enc == Encoding::Utf8 && declared_enc == Encoding::Ucs2 {
                return Err(Error::Xml(
                    "UCS-2 declaration over a UTF-8 document: the rest is re-decoded as UCS-2 and fails"
                        .to_string(),
                ));
            }
            return Ok((enc, skip));
        }
        return Ok((enc, skip));
    }
    if let Some(name) = declared {
        let enc = from_name(name).ok_or_else(|| unsupported(name))?;
        return Ok((enc, 0));
    }
    Ok((Encoding::Utf8, 0))
}

// ---------------------------------------------------------------------------
// The `--encoding` hint
// ---------------------------------------------------------------------------

/// What `xmlFindCharEncodingHandler` (encoding.c:1724) answers for xsltproc's
/// `--encoding` argument (xsltproc.c:611-613 stores it, :328-330 hands it to
/// `xmlReadFile`/`xmlReadFd`, parser.c:14817-14826 installs the handler).
///
/// This is NOT [`from_name`]: that resolves what a document declares for ITSELF through the whole
/// `xmlEncTable` (the wider set the difftest's Python oracle accepts), while the hint goes through
/// the judge's much smaller resolver — the static table plus the canonical-name fallback, with NO
/// iconv and NO ICU in the judge's build and an EMPTY alias table (`xmlRegisterCharEncodingAlias`
/// has no caller in 2.11.9). Probed resolves `ISO-8859-15` and rejects
/// `windows-1252`/`UCS-2`/`latin1`/`iso_8859-1`/"  ISO-8859-1  ".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputHandler {
    /// A handler whose input conversion works.
    Encode(Encoding),
    /// "HTML" — the static entry is `MAKE_HANDLER("HTML", NULL, UTF8ToHtml)`
    /// (encoding.c:1367), so `xmlEncInputChunk`'s `handler->input == NULL` arm
    /// returns -2 with nothing converted (encoding.c:2062-2064) and
    /// `xmlCharEncInput` hands -2 back (encoding.c:2222). EVERY input fails:
    /// probed, `--encoding HTML` on a plain ASCII document is rc 6, no output.
    Broken,
}

/// The static `defaultHandlers` table (encoding.c:1352-1393) — `upper` is the
/// name uppercased first, exactly as the lookup does (:1755-1760).
fn static_handler(upper: &str) -> Option<InputHandler> {
    let enc = match upper {
        "UTF-8" => Encoding::Utf8,
        "UTF-16LE" => Encoding::Utf16Le,
        "UTF-16BE" => Encoding::Utf16Be,
        "UTF-16" => Encoding::Utf16Le,
        "ISO-8859-1" => Encoding::Iso88591,
        "ASCII" | "US-ASCII" => Encoding::Ascii,
        "HTML" => return Some(InputHandler::Broken),
        other => iso8859x_from_upper(other)?,
    };
    Some(InputHandler::Encode(enc))
}

/// `ISO-8859-N` for the N the judge tables statically (2..=11 and 13..=16 —
/// there is NO 12, encoding.c:1373-1389).
fn iso8859x_from_upper(upper: &str) -> Option<Encoding> {
    let n = upper.strip_prefix("ISO-8859-")?.parse::<u8>().ok()?;
    if (2..=11).contains(&n) || (13..=16).contains(&n) {
        Some(Encoding::Iso8859x(n))
    } else {
        None
    }
}

/// `xmlParseCharEncoding` (encoding.c:1165-1240) mapped straight to
/// `xmlGetCharEncodingName` (:1249-1298): the name a document declares that is
/// NOT in the static table still reaches a handler through the fallback at
/// encoding.c:1858-1867. Only the canonical name matters here.
fn canonical_encoding_name(name: &str) -> Option<&'static str> {
    match name.to_ascii_uppercase().as_str() {
        "UTF-8" | "UTF8" => Some("UTF-8"),
        "UTF-16" | "UTF16" => Some("UTF-16"),
        "ISO-10646-UCS-2" | "UCS-2" | "UCS2" => Some("ISO-10646-UCS-2"),
        "ISO-10646-UCS-4" | "UCS-4" | "UCS4" => Some("ISO-10646-UCS-4"),
        "ISO-8859-1" | "ISO-LATIN-1" | "ISO LATIN 1" => Some("ISO-8859-1"),
        "ISO-8859-2" | "ISO-LATIN-2" | "ISO LATIN 2" => Some("ISO-8859-2"),
        "ISO-8859-3" => Some("ISO-8859-3"),
        "ISO-8859-4" => Some("ISO-8859-4"),
        "ISO-8859-5" => Some("ISO-8859-5"),
        "ISO-8859-6" => Some("ISO-8859-6"),
        "ISO-8859-7" => Some("ISO-8859-7"),
        "ISO-8859-8" => Some("ISO-8859-8"),
        "ISO-8859-9" => Some("ISO-8859-9"),
        "ISO-2022-JP" => Some("ISO-2022-JP"),
        // the canonical spelling has a HYPHEN, not the underscore
        "SHIFT_JIS" => Some("Shift-JIS"),
        "EUC-JP" => Some("EUC-JP"),
        _ => None,
    }
}

/// `xmlFindCharEncodingHandler(name)` for the judge's build: `None` when no
/// handler exists, so nothing is installed and no conversion happens.
///
/// The alias step is a no-op here (the alias table is never populated), and the
/// recursive fallback resolves ONCE: the canonical name is a fixed point of
/// `xmlParseCharEncoding`, so the second pass always compares equal and gives up
/// (encoding.c:1774 `strcmp(name, canon)`).
///
/// The Linux judge is built WITH iconv, so after the static table it opens the
/// name with `iconv_open("UTF-8", name)` (encoding.c:1776-1810) and resolves the
/// charsets we carry decoder tables for — the windows-125x pair, the Japanese
/// three and UCS-2 ([`iconv_input_encoding`]); the Windows judge has no iconv,
/// so those names reach no handler there. The iconv step sits BEFORE the
/// canonical-name fallback, matching the C's order.
pub fn input_handler(name: &str) -> Option<InputHandler> {
    if name.is_empty() {
        return None; // :1743 — `if (name[0] == 0) return(NULL)`
    }
    if let Some(handler) = static_handler(&name.to_ascii_uppercase()) {
        return Some(handler);
    }
    if cfg!(not(windows)) {
        if let Some(enc) = iconv_input_encoding(name) {
            return Some(InputHandler::Encode(enc));
        }
    }
    let canon = canonical_encoding_name(name)?;
    if canon == name {
        return None; // the fixed point: the fallback found nothing new
    }
    static_handler(&canon.to_ascii_uppercase())
}

/// The names the Linux judge's iconv resolves that we carry decoder tables for
/// (encoding.c:1776-1810 `iconv_open("UTF-8", name)`). The Windows judge has no iconv, so these
/// reach no handler there. Every road that asks `xmlFindCharEncodingHandler` uses this set:
/// [`input_handler`] (the STDIN hint) and the HTML reader's handler fallback in
/// [`crate::parse::html::encoding::html_encoding_handler`] (the `<meta>` charset, the FILE hint and
/// the flow guess — htmlCheckEncodingDirect feeds all three through the same lookup,
/// HTMLparser.c:3835/:448). UTF-8/16, ASCII and ISO-8859-N are already in the static table, so they
/// are not repeated here. The six Shift_JIS names are the ones iconv resolves (probed)
/// (ms932/windows-31j/x-sjis are rejected); the m226d difftest cases pin that set against the Linux
/// judge through the declaration road, and the hint road resolves through the same
/// `xmlFindCharEncodingHandler`. The two EUC-JP spellings are the ones the judge's iconv accepts
/// (`euc-jp` and `eucjp` resolve, `euc_jp` and `x-euc-jp` are rejected). The three ISO-2022-JP
/// spellings are the ones iconv resolves (probed) (`csiso2022jp` and `ISO2022JP` are glibc
/// aliases of the module); `JIS`/`CSJIS` are rejected, and `iso-2022-jp-2` resolves but is the
/// iso2022jp2 VARIANT whose extra code sets (Kana/GB2312/KSC5601/X0212) we do not carry. The two
/// UCS-2 spellings are the ones iconv resolves (probed) (`ucs-2` and `ucs2` in any casing
/// — probed through the XML FILE road, which resolves through the SAME `xmlFindCharEncodingHandler`
/// the STDIN road uses, HTMLparser.c:6934); `ucs_2` and the full canonical `ISO-10646-UCS-2` are
/// rejected — glibc carries no module under those names, and the canonical-name fallback is a fixed
/// point for them (encoding.c:1869).
pub(crate) fn iconv_input_encoding(name: &str) -> Option<Encoding> {
    match name.to_ascii_lowercase().as_str() {
        "windows-1251" | "cp1251" => Some(Encoding::Windows1251),
        "windows-1252" | "cp1252" => Some(Encoding::Windows1252),
        "shift_jis" | "shift-jis" | "sjis" | "ms_kanji" | "csshiftjis" | "cp932" => {
            Some(Encoding::ShiftJis)
        }
        "euc-jp" | "eucjp" => Some(Encoding::EucJp),
        "iso-2022-jp" | "csiso2022jp" | "iso2022jp" => Some(Encoding::Iso2022jp),
        "ucs-2" | "ucs2" | "osf00010100" | "osf00010101" | "osf00010102" => Some(Encoding::Ucs2),
        "latin1" | "l1" | "cp819" | "ibm819" | "iso-ir-100" | "csisolatin1" | "iso8859-1"
        | "iso88591" | "iso_8859-1" | "8859_1" | "osf00010001" => Some(Encoding::Iso88591),
        "ansi_x3.4-1968" | "ansi_x3.4-1986" | "iso-ir-6" | "cp367" | "ibm367" | "csascii"
        | "us" | "iso646-us" | "osf00010020" => Some(Encoding::Ascii),
        _ => iconv_charset(name),
    }
}

// ---------------------------------------------------------------------------
// Decoding (anything -> UTF-8)
// ---------------------------------------------------------------------------

/// Decode `bytes` from `encoding` into UTF-8. The caller must have already
/// stripped any BOM reported by [`detect`]/[`resolve_encoding`].
pub fn decode(encoding: Encoding, bytes: &[u8]) -> Result<Vec<u8>, Error> {
    match encoding {
        Encoding::Utf8 => decode_utf8(bytes),
        Encoding::Utf16Le => decode_utf16(bytes, true),
        Encoding::Utf16Be => decode_utf16(bytes, false),
        Encoding::Ascii => decode_8bit(bytes, encoding, cp_ascii),
        Encoding::Iso88591 => decode_8bit(bytes, encoding, cp_iso88591),
        Encoding::Iso8859x(n) => decode_iso8859x(n, bytes),
        Encoding::Windows1251 => decode_8bit(bytes, encoding, cp1251_byte),
        Encoding::Windows1252 => decode_8bit(bytes, encoding, cp1252_byte),
        Encoding::Charset(at) => whole(charset::decode(at, bytes)),
        Encoding::Bytes(at) => whole(byte_sets::decode(at, bytes)),
        Encoding::Tscii => whole(tscii::decode(bytes)),
        Encoding::Wide(at) => whole(wide::decode(at, bytes)),
        Encoding::Multi(at) => whole(multi::decode(at, bytes)),
        Encoding::Escaped(kind) => whole(escapes::decode(kind, bytes)),
        Encoding::Unicode(form) => whole(utf7::decode(form, bytes)),
        Encoding::ShiftJis => decode_sjis(bytes),
        Encoding::Ucs2 => decode_ucs2(bytes),
        Encoding::EucJp => eucjp::decode_eucjp(bytes),
        Encoding::Iso2022jp => crate::parse::iso2022jp::decode(bytes),
    }
}

/// A conversion that has to reach the end.
fn whole((text, wrong): (Vec<u8>, Option<usize>)) -> Result<Vec<u8>, Error> {
    match wrong {
        None => Ok(text),
        Some(at) => Err(Error::Utf16MidStreamBadPair(text, at)),
    }
}

/// Decode bytes in ISO-8859-N (N in 2..=16, no 12) into UTF-8 — the
/// `ISO8859xToUTF8` walk (encoding.c:2913-2962) INCLUDING its failure road.
///
/// A byte whose table entry is `0` has NO code point in that charset: the C
/// conversion returns -1 there, `xmlCharEncInput` maps -1 to -3 to 0 and
/// returns the bytes converted so far (encoding.c:2179-2222), so the parser
/// keeps the converted PREFIX and the parse then ends where the raw buffer
/// stops making progress (`xmlParserGrow` returns 0, never < 0, for these
/// handlers — no `xmlHaltParser`). Everything from the undefined byte on is
/// LOST, even bytes that would convert fine. Probed: i03/i04/i05/j02/j04 (a
/// `<meta charset="ISO-8859-6">` whose tail holds an undefined byte) and i10
/// (the flow route). A partial decode is therefore an `Ok`, never an error —
/// unlike [`Encoding::Ascii`], whose -2 DOES halt the parser.
///
/// That "-1, no halt" shape is the WINDOWS judge's STATIC handler (the table
/// is compiled in only when iconv is off). The LINUX judge resolves the same
/// names through glibc iconv, whose -2 (EILSEQ, encoding.c:1904) keeps the
/// converted prefix but makes the NEXT grow fail → `xmlHaltParser`. The two
/// geometries are told apart by [`decode_iso8859x_partial`] in the HTML
/// SNIFF road's `decode_tail`; every other caller keeps this no-halt `Ok`.
fn decode_iso8859x(n: u8, bytes: &[u8]) -> Result<Vec<u8>, Error> {
    decode_iso8859x_walk(n, bytes).map(|(out, _partial)| out)
}

/// [`decode_iso8859x`] plus the flag "an undefined byte ended the decode".
///
/// The HTML SNIFF road needs it because the platform split lives there: on
/// Linux the halt geometry of the converted prefix applies (iconv -2), on
/// Windows the prefix is simply parsed (static -1 → no halt). See
/// `decode_tail` in the HTML builder.
pub fn decode_iso8859x_partial(n: u8, bytes: &[u8]) -> Result<(Vec<u8>, bool), Error> {
    decode_iso8859x_walk(n, bytes)
}

/// The characters of the bytes from 0x80 in ISO-8859-N. The iconv on Linux has a newer ISO-8859-7, with three
/// characters more than the table in libxml2.
fn iso8859x_table(n: u8) -> Option<&'static [u16; 128]> {
    if n == 7 && !cfg!(windows) {
        return charset::high("iso-8859-7");
    }
    crate::parse::iso_tables::unicodetable(n)
}

fn decode_iso8859x_walk(n: u8, bytes: &[u8]) -> Result<(Vec<u8>, bool), Error> {
    let table = match iso8859x_table(n) {
        Some(table) => table,
        None => return Err(unsupported(iso8859x_label(n))),
    };
    let mut out = Vec::with_capacity(bytes.len());
    let mut partial = false;
    for &b in bytes {
        if b < 0x80 {
            out.push(b);
            continue;
        }
        let cp = table[usize::from(b) - 0x80];
        if cp == 0 {
            partial = true; // undefined code point — the REST of the resource is lost
            break;
        }
        push_codepoint(&mut out, u32::from(cp));
    }
    Ok((out, partial))
}

/// Code point -> ISO-8859-N byte: the inverse of the unicodetable — the judge's OUTPUT direction
/// (UTF8ToISO8859x, encoding.c 2.11.9) walks its COMPRESSED `xmltranscodetable_ISO8859_N`, and our
/// probes PROVED that table is exactly this inverse for every code point 0x80..=0xFFFF of all 14
/// charsets (no duplicates, 0 diffs in both directions), so the simple inverse reproduces it
/// byte-for-byte.
///
/// Code points the charset has no byte for — including everything at or above
/// U+10000, whose 4-byte UTF-8 road the C rejects outright (`d >= 0xF0`) —
/// return None; the save path turns that into a decimal char ref (probed: `&#402;` for ƒ under
/// ISO-8859-2). ASCII is identity (the C's
/// `d < 0x80` arm never consults the table).
fn iso8859x_cp_to_byte(n: u8, cp: u32) -> Option<u8> {
    if cp < 0x80 {
        return Some(cp as u8);
    }
    let table = iso8859x_table(n)?;
    for (i, &v) in table.iter().enumerate() {
        if u32::from(v) == cp {
            return Some(0x80 + i as u8);
        }
    }
    None
}

fn decode_utf8(bytes: &[u8]) -> Result<Vec<u8>, Error> {
    // UTF-8 is the internal representation; validate strictly the way libxml2's
    // parser does (no overlongs, no surrogates, no truncated tails).
    std::str::from_utf8(bytes).map_err(|e| Error::Xml(format!("invalid UTF-8: {e}")))?;
    Ok(bytes.to_vec())
}

fn decode_8bit<F>(bytes: &[u8], enc: Encoding, mut map: F) -> Result<Vec<u8>, Error>
where
    F: FnMut(u8) -> Option<u32>,
{
    let mut out = Vec::with_capacity(bytes.len());
    for (i, &b) in bytes.iter().enumerate() {
        let cp = map(b).ok_or_else(|| {
            Error::Xml(format!(
                "byte 0x{b:02X} at offset {i} is not valid in {}",
                encoding_label(enc)
            ))
        })?;
        push_codepoint(&mut out, cp);
    }
    Ok(out)
}

/// Decode UTF-16LE/BE bytes into UTF-8 — a port of libxml2's `UTF16LEToUTF8`
/// (encoding.c:503-576) / `UTF16BEToUTF8` (:746-818), surrogate arms included.
///
/// The three surrogate shapes and what the C does with each (probed, real xsltproc on
/// both roads):
///
/// * a HIGH surrogate whose low half is MISSING (the last unit, optionally
///   followed by an odd byte the C drops first at :520-521) — the `in >= inend`
///   break (:534-536) ends the conversion with the surrogate UNCONSUMED: the
///   tail is never converted and the parse ends at the converted prefix with
///   rc 0 (h01/h08 HTML, x01/x07 XML — judge `T[x]` / `E[root]|T[x]`). We
///   `break` here too: the prefix is the decoded resource.
/// * a LONE LOW surrogate — `(c & 0xFC00) == 0xD800` does NOT match 0xDC00, so it falls through to
///   the generic encoder (:558-566) and becomes the 3-byte INVALID UTF-8 `ED B0 80`. We emit those
///   bytes too, and the READERS decide what they are worth: the HTML road's text/comment/PI roads
///   DROP them ("Char 0xDC00 out of allowed range" + "Invalid char in CDATA", rc 0), while the XML
///   road still rejects the document (rc 6, x01 — `String::from_utf8` fails on them). The HTML
///   ATTRIBUTE road keeps the raw bytes (t04: `A[x\xed\xb0\x80y]`), which a `String` tree cannot
///   hold (not ported).
/// * a HIGH surrogate followed by a NON-low unit MID-STREAM — the C returns -2 keeping the
///   converted prefix (:551-555); the HTML road ends in rc 0 with the prefix's ELEMENTS and NO text
///   (h03/h16's empty tree and h17/h18's partial elements come from the halt's chunk-accurate point),
///   while the XML road is rc 6 (x04/x06). This code parses the WHOLE prefix with
///   its text suppressed (matching the N≥229 family regime, `E[html]|E[body]|E[p]`); the EMPTY
///   regime (a bad pair whose offset in the decoded input is ≤ 500 leaves the C's fatal
///   grow before the first tag's startElement — rootless tree, no output) and the exact halt point
///   are the HTML reader's job. The `Err` carries the prefix bytes AND
///   the bad pair's offset within this slice.
///
/// A trailing ODD byte is ignored: the C steps `(*inlenb % 2) == 1` (:520-521)
/// and processes whole 16-bit units.
fn decode_utf16(bytes: &[u8], le: bool) -> Result<Vec<u8>, Error> {
    let mut out = Vec::with_capacity(bytes.len());
    let valid_end = bytes.len() & !1;
    let mut i = 0;
    while i < valid_end {
        let unit_off = i;
        let unit = read_unit(bytes, &mut i, le);
        if (0xD800..=0xDFFF).contains(&unit) {
            if unit < 0xDC00 {
                // High surrogate: the next unit must be a low surrogate.
                if i + 2 > valid_end {
                    // `in >= inend` (:534-536): the surrogate is the last unit —
                    // the conversion stops and the tail is dropped (rc 0).
                    break;
                }
                let low = read_unit(bytes, &mut i, le);
                if (0xDC00..=0xDFFF).contains(&low) {
                    let cp =
                        0x10000 + ((u32::from(unit) - 0xD800) << 10) + (u32::from(low) - 0xDC00);
                    push_codepoint(&mut out, cp);
                } else {
                    // The C returns -2 KEEPING the converted prefix
                    // (encoding.c:551-555) — carry the prefix AND the bad pair's
                    // offset in the error (the HTML road places the
                    // chunk-accurate halt with it — the EMPTY regime iff early).
                    // The XML road rejects the document (rc 6, as before); the HTML
                    // road intercepts the variant.
                    return Err(Error::Utf16MidStreamBadPair(out, unit_off));
                }
            } else {
                // A LOW surrogate the pair branch did not claim.
                // `(c & 0xFC00) == 0xD800` is false for it, so the generic
                // encoder writes the code point's own bytes — the INVALID UTF-8
                // `ED B0 80` (encoding.c:558-566). Emit them; the reader drops
                // them on the text/comment roads and the XML road rejects them.
                push_surrogate_bytes(&mut out, u32::from(unit));
            }
        } else {
            push_codepoint(&mut out, u32::from(unit));
        }
    }
    Ok(out)
}

fn read_unit(bytes: &[u8], i: &mut usize, le: bool) -> u16 {
    let a = bytes[*i];
    let b = bytes[*i + 1];
    *i += 2;
    if le {
        u16::from_le_bytes([a, b])
    } else {
        u16::from_be_bytes([a, b])
    }
}

/// Append `cp` as UTF-8. Every code point produced by the decoders is a valid
/// Unicode scalar value (undefined bytes are rejected before this is reached).
/// Append code point `cp` to `out` as UTF-8; a value no `char` can hold is
/// skipped. Shared with [`crate::parse::iso2022jp`].
pub(crate) fn push_codepoint(out: &mut Vec<u8>, cp: u32) {
    if let Some(c) = char::from_u32(cp) {
        let mut buf = [0u8; 4];
        let s = c.encode_utf8(&mut buf);
        out.extend_from_slice(s.as_bytes());
    }
}

/// Append a code point no `char` can hold the way the C's generic encoder does
/// (encoding.c:558-566): U+DC00..U+DFFF is below 0x10000, so it takes the
/// 3-byte road and the result is INVALID UTF-8 (`ED B0 80` .. `ED BF BF`).
///
/// [`decode_utf16`]'s lone-low-surrogate arm and [`decode_utf8_lenient_at`] reach this; every other
/// decoder rejects its bad input before here.
fn push_surrogate_bytes(out: &mut Vec<u8>, cp: u32) {
    out.push(((cp >> 12) & 0x0F) as u8 | 0xE0);
    out.push(((cp >> 6) & 0x3F) as u8 | 0x80);
    out.push((cp & 0x3F) as u8 | 0x80);
}

/// Decode UCS-2 (ISO-10646-UCS-2) bytes into UTF-8 — the Linux judge's iconv road for `--encoding
/// UCS-2` and the `<meta>`/hint roads. The judge decodes LITTLE-endian. A trailing ODD byte is
/// ignored, as the C steps whole 16-bit units (`(*inlenb % 2) == 1`); a unit in 0xD800..=0xDFFF is
/// a surrogate the UCS-2 → UTF-8 conversion rejects (iconv EILSEQ, encoding.c:1904) → the parser
/// halts, so it is an `Err`. Every other unit is a BMP code point `char` can hold, so
/// [`push_codepoint`] emits it.
fn decode_ucs2(bytes: &[u8]) -> Result<Vec<u8>, Error> {
    let mut out = Vec::with_capacity(bytes.len());
    let valid_end = bytes.len() & !1;
    let mut i = 0;
    while i < valid_end {
        let unit = u16::from_le_bytes([bytes[i], bytes[i + 1]]);
        i += 2;
        if (0xD800..=0xDFFF).contains(&unit) {
            return Err(Error::Xml(format!(
                "UCS-2 surrogate unit U+{:04X} cannot be converted",
                unit
            )));
        }
        push_codepoint(&mut out, u32::from(unit));
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Encoding (UTF-8 -> anything), for the serializer
// ---------------------------------------------------------------------------

/// Encode UTF-8 `utf8` into `encoding`. Characters that the target encoding
/// cannot represent are an error (libxml2 returns `XML_ENC_ERR_INPUT`, which
/// aborts the save). `utf8` must be valid UTF-8.
pub fn encode(encoding: Encoding, utf8: &[u8]) -> Result<Vec<u8>, Error> {
    let text = std::str::from_utf8(utf8)
        .map_err(|e| Error::Xml(format!("invalid UTF-8 in output: {e}")))?;
    match encoding {
        Encoding::Utf8 => Ok(utf8.to_vec()),
        Encoding::Utf16Le => encode_utf16(text, true),
        Encoding::Utf16Be => encode_utf16(text, false),
        Encoding::Ascii => encode_8bit(text, encoding, cp_ascii_byte),
        Encoding::Iso88591 => encode_8bit(text, encoding, cp_iso88591_byte),
        // ISO-8859-N: the same inverse walk as
        // [`transcode`]'s arm, but an unencodable code point is an error here
        // (the encode contract), not a char ref.
        Encoding::Iso8859x(n) => encode_8bit(text, encoding, |cp| iso8859x_cp_to_byte(n, cp)),
        Encoding::Windows1251 => encode_8bit(text, encoding, cp1251_cp_to_byte),
        Encoding::Windows1252 => encode_8bit(text, encoding, cp1252_cp_to_byte),
        Encoding::Charset(at) => encode_with(text, encoding, |c, out| charset::push(at, c, out)),
        Encoding::Bytes(at) => encode_with(text, encoding, |c, out| byte_sets::push(at, c, out)),
        Encoding::Tscii => Ok(tscii::transcode(text)),
        Encoding::Wide(at) => encode_with(text, encoding, |c, out| wide::push(at, c, out)),
        Encoding::Multi(at) => Ok(multi::transcode(at, text)),
        Encoding::Escaped(kind) => Ok(escapes::transcode(kind, text)),
        Encoding::Unicode(form) => Ok(utf7::transcode(form, text)),
        Encoding::ShiftJis => encode_sjis(text),
        Encoding::Ucs2 => encode_ucs2(text),
        Encoding::EucJp => eucjp::encode_eucjp(text),
        // Unreachable today: output_handler resolves no ISO-2022-JP name, so
        // no caller asks for it. Its escape-sequence writer is not built yet
        // (the JIS tables alone are not enough); failing loudly beats a silent
        // wrong output.
        Encoding::Iso2022jp => Err(Error::Xml(
            "ISO-2022-JP output is not implemented".to_string(),
        )),
    }
}

/// Shift_JIS is variable-width, so it needs its own arm: an unmapped code point
/// is an error here (the input side aborts) and a character reference on the
/// save side ([`transcode_sjis`]).
fn encode_sjis(text: &str) -> Result<Vec<u8>, Error> {
    let mut out = Vec::with_capacity(text.len());
    for c in text.chars() {
        let cp = u32::from(c);
        let val = sjis_cp_to_bytes(cp)
            .ok_or_else(|| Error::Xml(format!("U+{cp:04X} cannot be encoded as Shift_JIS")))?;
        if val <= 0xFF {
            out.push(val as u8);
        } else {
            out.push((val >> 8) as u8);
            out.push(val as u8);
        }
    }
    Ok(out)
}

fn encode_8bit<F>(text: &str, enc: Encoding, map: F) -> Result<Vec<u8>, Error>
where
    F: Fn(u32) -> Option<u8>,
{
    let mut out = Vec::with_capacity(text.len());
    for c in text.chars() {
        let cp = u32::from(c);
        match map(cp) {
            Some(b) => out.push(b),
            None => {
                return Err(Error::Xml(format!(
                    "U+{cp:04X} cannot be encoded as {}",
                    encoding_label(enc)
                )));
            }
        }
    }
    Ok(out)
}

fn encode_utf16(text: &str, le: bool) -> Result<Vec<u8>, Error> {
    // Every code point is representable in UTF-16, so this never fails.
    Ok(push_utf16(text, le))
}

fn push_unit(out: &mut Vec<u8>, unit: u16, le: bool) {
    if le {
        out.extend_from_slice(&unit.to_le_bytes());
    } else {
        out.extend_from_slice(&unit.to_be_bytes());
    }
}

fn push_utf16(text: &str, le: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len() * 2);
    for c in text.chars() {
        let cp = u32::from(c);
        if cp <= 0xFFFF {
            push_unit(&mut out, cp as u16, le);
        } else {
            let v = cp - 0x10000;
            push_unit(&mut out, (0xD800 + (v >> 10)) as u16, le);
            push_unit(&mut out, (0xDC00 + (v & 0x3FF)) as u16, le);
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Output transcoding (UTF-8 -> anything, unencodable chars become char refs)
// ---------------------------------------------------------------------------

/// libxml2's `xmlCharEncOutput` (`encoding.c:2330`): the converter that fills
/// the output buffer libxslt created for `xsl:output/@encoding`.
///
/// This is the *output* twin of [`encode`], and the two differ in what happens
/// to a character the target cannot represent. [`encode`] is used for input
/// documents, where libxml2 aborts; on the save path libxml2 does not fail: when
/// the converter returns `-2`, `xmlCharEncOutput` replaces that one UTF-8
/// sequence with a **decimal** character reference (`snprintf("&#%d;")`) and runs
/// the converter again over it, which emits the reference as plain ASCII. So
/// `us-ascii` + `U+041F` yields `&#1055;`, never an error.
///
/// UTF-16 can represent every code point, so it never char-refs.
///
/// `utf8` must be valid UTF-8 — the serializer always produces it. Invalid UTF-8
/// is returned untouched: unreachable on the save path, and failing loudly there
/// would trade a byte-level divergence for a hard error.
pub fn transcode(encoding: Encoding, utf8: &[u8]) -> Vec<u8> {
    let Ok(text) = std::str::from_utf8(utf8) else {
        return utf8.to_vec();
    };
    match encoding {
        Encoding::Utf8 => utf8.to_vec(),
        Encoding::Utf16Le => push_utf16(text, true),
        Encoding::Utf16Be => push_utf16(text, false),
        Encoding::Ascii => transcode_8bit(text, cp_ascii_byte),
        Encoding::Iso88591 => transcode_8bit(text, cp_iso88591_byte),
        // ISO-8859-N: the judge's static table
        // carries the OUTPUT direction (UTF8ToISO8859x), so every save entry
        // point transcodes — unencodable code points become decimal char refs
        // (the C's -2 road + xmlCharEncOutput's `&#%d;` retry).
        Encoding::Iso8859x(n) => transcode_8bit(text, |cp| iso8859x_cp_to_byte(n, cp)),
        Encoding::Windows1251 => transcode_8bit(text, cp1251_cp_to_byte),
        Encoding::Windows1252 => transcode_8bit(text, cp1252_cp_to_byte),
        Encoding::Charset(at) => transcode_with(text, |c, out| charset::push(at, c, out)),
        Encoding::Bytes(at) => byte_sets::transcode(at, text).unwrap_or_default(),
        Encoding::Tscii => tscii::transcode(text),
        Encoding::Wide(at) => transcode_with(text, |c, out| wide::push(at, c, out)),
        Encoding::Multi(at) => multi::transcode(at, text),
        Encoding::Escaped(kind) => escapes::transcode(kind, text),
        Encoding::Unicode(form) => utf7::transcode(form, text),
        Encoding::ShiftJis => transcode_sjis(text),
        Encoding::Ucs2 => transcode_ucs2(text),
        // Both judges transcode EUC-JP output with identical bytes except the
        // C1 controls, which split by platform (probed); the encoder is
        // [`crate::parse::eucjp`].
        Encoding::EucJp => eucjp::transcode_eucjp(text),
        // Both judges transcode ISO-2022-JP output; the state-tracked encoder
        // is [`crate::parse::iso2022jp::transcode_iso2022jp`]. The one
        // platform split (leaving the Roman set) lives there, probed on both.
        Encoding::Iso2022jp => crate::parse::iso2022jp::transcode_iso2022jp(text),
    }
}

/// [`transcode`] with a `push` that answers whether the charset has the character.
fn transcode_with(text: &str, push: impl Fn(char, &mut Vec<u8>) -> bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    for c in text.chars() {
        if !push(c, &mut out) {
            push_charref(&mut out, c.into());
        }
    }
    out
}

/// [`encode`] with a `push` that answers whether the charset has the character.
fn encode_with(
    text: &str,
    enc: Encoding,
    push: impl Fn(char, &mut Vec<u8>) -> bool,
) -> Result<Vec<u8>, Error> {
    let mut out = Vec::with_capacity(text.len());
    match text.chars().find(|c| !push(*c, &mut out)) {
        None => Ok(out),
        Some(c) => Err(Error::Xml(format!(
            "U+{:04X} cannot be encoded as {}",
            u32::from(c),
            encoding_label(enc)
        ))),
    }
}

fn transcode_8bit<F>(text: &str, map: F) -> Vec<u8>
where
    F: Fn(u32) -> Option<u8>,
{
    let mut out = Vec::with_capacity(text.len());
    for c in text.chars() {
        let cp = u32::from(c);
        match map(cp) {
            Some(b) => out.push(b),
            None => push_charref(&mut out, cp),
        }
    }
    out
}

/// `&#<cp>;` in ASCII — the reference libxml2 splices in for a single
/// unencodable character. ASCII survives every 8-bit, UTF-16 and EUC-JP
/// converter unchanged, so the caller writes it straight into the output.
pub(crate) fn push_charref(out: &mut Vec<u8>, cp: u32) {
    out.extend_from_slice(b"&#");
    out.extend_from_slice(cp.to_string().as_bytes());
    out.push(b';');
}

/// Encode `text` as UCS-2 — the reverse of [`decode_ucs2`]. UCS-2 holds only the
/// BMP, so a code point above U+FFFF cannot be represented and is an error here
/// (the encode contract). LITTLE-endian, matching [`decode_ucs2`].
fn encode_ucs2(text: &str) -> Result<Vec<u8>, Error> {
    let mut out = Vec::with_capacity(text.len() * 2);
    for c in text.chars() {
        let cp = u32::from(c);
        if cp > 0xFFFF {
            return Err(Error::Xml(format!("UCS-2 cannot represent U+{:05X}", cp)));
        }
        push_unit(&mut out, cp as u16, true);
    }
    Ok(out)
}

/// [`encode_ucs2`]'s output twin: a code point above U+FFFF becomes a decimal
/// character reference instead of an error (the save path never fails).
///
/// The endianness is platform-split: the difftest's Windows oracle answers BIG-endian pairs, the
/// Linux judge's iconv LITTLE-endian pairs. The reference itself is TRANSCODED, not written raw:
/// the C replaces the unencodable char with the `&#n;` TEXT and RE-RUNS the converter over it
/// (encoding.c:2449-2456), so for a 2-byte target the ASCII reference becomes pairs in the
/// platform's endianness like any other char (probed: U+1F600 under Linux UCS-2 answers `2600 2300
/// 3100 ...` = `&#128512;` in LE).
fn transcode_ucs2(text: &str) -> Vec<u8> {
    let le = !cfg!(windows); // Windows big-endian, Linux little-endian
    let mut out = Vec::with_capacity(text.len() * 2);
    for c in text.chars() {
        let cp = u32::from(c);
        if cp > 0xFFFF {
            push_ucs2_charref(&mut out, cp, le);
        } else {
            push_unit(&mut out, cp as u16, le);
        }
    }
    out
}

/// Write the decimal character reference `&#<cp>;` for `cp` as UCS-2 pairs in
/// endianness `le` — the C re-runs the converter over the reference text
/// (encoding.c:2455), and every ASCII byte of it becomes a 2-byte unit.
fn push_ucs2_charref(out: &mut Vec<u8>, cp: u32, le: bool) {
    let mut buf = [0u8; 20];
    let mut n = 0;
    // `&#` then the decimal digits then `;` — at most 2 + 6 + 1 bytes.
    buf[n] = b'&';
    buf[n + 1] = b'#';
    n += 2;
    let digits = cp.to_string();
    buf[n..n + digits.len()].copy_from_slice(digits.as_bytes());
    n += digits.len();
    buf[n] = b';';
    n += 1;
    for &b in &buf[..n] {
        push_unit(out, u16::from(b), le);
    }
}

// ---------------------------------------------------------------------------
// Shift_JIS
// ---------------------------------------------------------------------------

/// The reverse of [`crate::parse::sjis::SJIS_MAP`], sorted by byte sequence.
/// Built once: decoding a Shift_JIS document is rare and the table is small.
fn sjis_reverse() -> &'static [(u16, u32)] {
    static REVERSE: OnceLock<Vec<(u16, u32)>> = OnceLock::new();
    REVERSE
        .get_or_init(|| {
            let mut v: Vec<(u16, u32)> = crate::parse::sjis::SJIS_MAP
                .iter()
                .map(|&(cp, val)| (val, cp))
                .collect();
            v.sort_unstable();
            v
        })
        .as_slice()
}

/// Code point -> Shift_JIS bytes (big-endian u16; a single byte lives in the
/// low half). Code points below 0x80 are ASCII identity and are not in the table.
fn sjis_cp_to_bytes(cp: u32) -> Option<u16> {
    if cp < 0x80 {
        return Some(cp as u16);
    }
    if !cfg!(windows) {
        // Read off the real program on Linux: the wide cent, pound and not signs are the narrow ones there.
        match cp {
            0xFFE0 => return Some(0x8191),
            0xFFE1 => return Some(0x8192),
            0xFFE2 => return Some(0x81CA),
            _ => {}
        }
    }
    crate::parse::sjis::SJIS_MAP
        .binary_search_by(|&(c, _)| c.cmp(&cp))
        .ok()
        .map(|i| crate::parse::sjis::SJIS_MAP[i].1)
}

/// Shift_JIS bytes -> code point.
fn sjis_to_cp(val: u16) -> Option<u32> {
    sjis_reverse()
        .binary_search_by(|&(v, _)| v.cmp(&val))
        .ok()
        .map(|i| sjis_reverse()[i].1)
}

/// True for a byte that can only start a one-byte Shift_JIS sequence.
fn sjis_is_single(b: u8) -> bool {
    b < 0x80 || (0xA1..=0xDF).contains(&b)
}

/// True for the first byte of a two-byte sequence: the JIS X 0208 leads.
fn sjis_is_lead(b: u8) -> bool {
    matches!(b, 0x81..=0x9F | 0xE0..=0xFC)
}

/// True for the second byte of a two-byte sequence.
fn sjis_is_trail(b: u8) -> bool {
    matches!(b, 0x40..=0x7E | 0x80..=0xFC)
}

/// Shift_JIS bytes -> UTF-8. The lead/trail check follows the encoding's own
/// byte structure; a pair outside [`crate::parse::sjis::SJIS_MAP`] is an error
/// (libxml2 aborts on an input document it cannot decode).
fn decode_sjis(bytes: &[u8]) -> Result<Vec<u8>, Error> {
    let mut out = Vec::with_capacity(bytes.len());
    decode_sjis_into(bytes, &mut out).map(|()| out)
}

/// Like [`decode_sjis`], with the text before the wrong byte in `out` and its place as the error. `None` when all of
/// it is text.
pub(super) fn wrong_sjis(bytes: &[u8]) -> Option<(Vec<u8>, usize)> {
    let mut out = Vec::with_capacity(bytes.len());
    decode_sjis_into(bytes, &mut out).err()?;
    // Every character of it had one byte or two.
    let text = String::from_utf8_lossy(&out);
    let wide = |c: char| sjis_cp_to_bytes(u32::from(c)).is_some_and(|bytes| bytes > 0xFF);
    let at = text.chars().map(|c| 1 + usize::from(wide(c))).sum();
    Some((out, at))
}

fn decode_sjis_into(bytes: &[u8], out: &mut Vec<u8>) -> Result<(), Error> {
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if sjis_is_single(b) {
            let cp = if b < 0x80 {
                u32::from(b) // ASCII identity; not in the table
            } else {
                sjis_to_cp(u16::from(b)).ok_or_else(|| {
                    Error::Xml(format!(
                        "byte 0x{b:02X} at offset {i} is not mapped in Shift_JIS"
                    ))
                })?
            };
            push_codepoint(out, cp);
            i += 1;
            continue;
        }
        if !sjis_is_lead(b) {
            return Err(Error::Xml(format!(
                "byte 0x{b:02X} at offset {i} is not valid in Shift_JIS"
            )));
        }
        if i + 2 > bytes.len() {
            // iconv waits for the rest of the character, and nobody asks for it at the end (EINVAL,
            // encoding.c:1900-1903).
            break;
        }
        let trail = bytes[i + 1];
        if !sjis_is_trail(trail) {
            return Err(Error::Xml(format!(
                "byte 0x{trail:02X} at offset {} is not a valid Shift_JIS trail byte",
                i + 1
            )));
        }
        let cp = sjis_to_cp(u16::from_be_bytes([b, trail])).ok_or_else(|| {
            Error::Xml(format!(
                "Shift_JIS sequence {b:02X}{trail:02X} at offset {i} is not mapped"
            ))
        })?;
        push_codepoint(out, cp);
        i += 2;
    }
    Ok(())
}

/// UTF-8 -> Shift_JIS. A code point the table does not cover becomes a decimal
/// character reference, exactly as [`transcode_8bit`] does for the 8-bit
/// encodings — libxml2's output converter char-refs what it cannot encode
/// instead of failing (`encoding.c:2330`).
///
/// The two judges' charmaps disagree on the single bytes 0x5C and 0x7E, in the
/// OPPOSITE direction to the CP932 family (which drops the YEN SIGN and
/// OVERLINE on Windows instead — see [`crate::parse::cp932_ext::drops_base`]).
/// The Windows charmap is the JIS X 0201 shape, where those two bytes BELONG to
/// the yen sign and the overline, so the ASCII BACKSLASH and TILDE have no entry
/// and come back as character references; Linux's charmap keeps them as the
/// ASCII identity. Probed over the whole valid-XML BMP on both judges.
fn transcode_sjis(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    for c in text.chars() {
        let cp = u32::from(c);
        if cfg!(windows) && (cp == 0x5C || cp == 0x7E) {
            push_charref(&mut out, cp);
            continue;
        }
        match sjis_cp_to_bytes(cp) {
            Some(val) if val <= 0xFF => out.push(val as u8),
            Some(val) => {
                out.push((val >> 8) as u8);
                out.push(val as u8);
            }
            None => push_charref(&mut out, cp),
        }
    }
    out
}

/// UTF-8 -> CP932-family bytes (the `cp932`/`ms932`/`windows-31j` output names).
///
/// The judges' CP932 charmap is the Shift_JIS table PLUS a set of extension
/// characters the plain Shift_JIS charmap lacks; [`cp932_ext`] carries them for
/// both platforms, whose charmaps disagree on part of the set. The base
/// Shift_JIS part is exactly [`transcode_sjis`]'s, so a code point neither table
/// covers still becomes a decimal character reference (`encoding.c:2330`).
pub fn transcode_cp932(utf8: &[u8]) -> Vec<u8> {
    let Ok(text) = std::str::from_utf8(utf8) else {
        return utf8.to_vec();
    };
    let mut out = Vec::with_capacity(text.len());
    for c in text.chars() {
        let cp = u32::from(c);
        // Windows's CP932 charmap gives the single bytes 0x5C and 0x7E to the
        // ASCII backslash and tilde, so the two JIS X 0201 symbols that reach
        // those same bytes have no entry there and stay character references.
        if cp932_ext::drops_base(cp) {
            push_charref(&mut out, cp);
            continue;
        }
        match sjis_cp_to_bytes(cp).or_else(|| cp932_ext::extension(cp)) {
            Some(val) if val <= 0xFF => out.push(val as u8),
            Some(val) => {
                out.push((val >> 8) as u8);
                out.push(val as u8);
            }
            None => push_charref(&mut out, cp),
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests;
