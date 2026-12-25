//! What happens when an HTML file names its encoding in the middle of the text. Used by
//! [`super::builder::html_parse_bytes`].
//!
//! Ground truth: libxml2 **2.11.9** — `third_party/release-src/libxml2-2.11.9/`,
//! NOT `third_party/libxml2/` (that tree is 2.16.0, whose `htmlCheckMeta` is a
//! different, HTML5-shaped function that never re-decodes anything).
//!
//! # The three regimes
//!
//! What decides how the REST of a resource is read is the pair
//! (`ctxt->charset`, `ctxt->input->buf->encoder`), which is [`Regime`]:
//!
//! * [`Regime::Raw`] — `charset != UTF8`, no encoder. Every byte is one character
//!   and the first byte >= 0x80 runs `htmlCurrentChar`'s flow conversion
//!   (HTMLparser.c:418-462).
//! * [`Regime::Utf8Raw`] — `charset == UTF8` but NO encoder installed. The raw
//!   bytes are read as UTF-8 by `htmlCurrentChar` (:464-527); the first INVALID
//!   sequence raises `encoding_error` (:533-563), which installs ISO-8859-1 and
//!   re-decodes the rest — [`crate::parse::decode::decode_utf8_lenient`] models
//!   that half.
//! * [`Regime::Encoded`] — an encoder IS installed. `xmlSwitchInputEncoding`
//!   (parserInternals.c:1213-1229) then returns early forever, so nothing can
//!   change the decoding again: the regime is FROZEN.
//!
//! `xmlSwitchEncoding(UTF8)` and `xmlSwitchEncoding(ASCII)` install NO handler
//! (parserInternals.c:1122-1136, "default encoding, no conversion should be
//! needed") — they only set `charset = UTF8`, which is why `<meta charset=
//! "UTF-8">` leaves the tail in [`Regime::Utf8Raw`] rather than in an encoder.
//!
//! Every rule below was checked with 77 inputs against the real `xsltproc --html`.
//!
//! # The handler table, and the judge's iconv
//!
//! `xmlFindCharEncodingHandler` (encoding.c:1724) first checks the static
//! `defaultHandlers` table (encoding.c:1352-1390) — UTF-8, UTF-16LE/BE, UTF-16,
//! ISO-8859-1, ASCII, US-ASCII, HTML — and, when neither iconv nor ICU is
//! compiled in, also ISO-8859-2..16 (the table entries sit behind
//! `#if !ICONV && !ICU`, encoding.c:1373-1389). That is
//! [`html_encoding_handler`]'s static part, and it is NOT
//! [`crate::parse::decode::from_name`] (which resolves the XML declaration's
//! names through our own hand-rolled set).
//!
//! The WINDOWS judge is built WITHOUT iconv: `<meta charset="windows-1252">` prints
//! `htmlCheckEncoding: unknown encoding windows-1252` and changes nothing. The
//! LINUX judge IS built with iconv (encoding.c:1776-1810 `iconv_open`): the same names reach a real
//! handler there — probed: `<meta charset="sjis">` decodes `88 EA` to 一 and `<meta charset=
//! "windows-1252">` decodes `E9` to é, on the meta, FILE-hint and flow roads alike.
//! [`html_encoding_handler`] splits on `cfg!(not(windows))` where the C's `LIBXML_ICONV_ENABLED`
//! ifdef is.

use crate::parse::decode::Encoding;

use super::builder::Attribute;
use super::errors::{HtmlError, Origin, code};
use super::is_blank_ch;

/// How the REST of the resource is decoded — see the module docs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Regime {
    /// `charset != UTF8`, no encoder: the raw bytes, one per character, until
    /// the first byte >= 0x80 ([`resolve_flow`] decides what happens there).
    Raw,
    /// `charset == UTF8`, NO encoder: the raw bytes read as UTF-8; the first
    /// invalid sequence hands the rest to ISO-8859-1.
    Utf8Raw,
    /// An encoder is installed for `enc`: the rest is re-decoded with it and the
    /// regime can never change again.
    Encoded(Encoding),
}

impl Regime {
    /// `ctxt->input->buf->encoder != NULL` — the test `htmlFindEncoding`
    /// (:352-356) and `htmlCheckEncodingDirect`'s "wrong encoding meta"
    /// (:3820-3826) both read, and the one that makes [`Regime::Encoded`] final.
    pub fn encoder_installed(&self) -> bool {
        matches!(self, Regime::Encoded(_))
    }
}

/// `xmlStrcasestr` — the offset of the first case-insensitive occurrence of
/// `needle` in `hay` (the C's returned pointer), or `None`.
fn casestr(hay: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || hay.len() < needle.len() {
        return None;
    }
    (0..=(hay.len() - needle.len()))
        .find(|&i| hay[i..i + needle.len()].eq_ignore_ascii_case(needle))
}

/// One of the bytes `htmlFindEncoding`'s name scan accepts (:374-378) — spelled
/// out in 2.11.9, so a byte >= 0x80 always stops the name.
fn is_encoding_name_byte(c: u8) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b':' | b'/')
}

/// `htmlCheckEncodingDirect`'s leading-blank skip (:3808) — SPACE and TAB only,
/// NOT LF/CR (which [`is_blank_ch`] counts), and NOT trailing blanks:
/// `charset="UTF-8 "` keeps its trailing space and resolves to nothing.
fn skip_leading_blanks(name: &str) -> &str {
    let bytes = name.as_bytes();
    let mut i = 0;
    while i < bytes.len() && (bytes[i] == b' ' || bytes[i] == b'\t') {
        i += 1;
    }
    &name[i..]
}

/// `htmlFindEncoding` (HTMLparser.c:349-382) — the forward heuristic scan
/// `htmlCurrentChar` runs when it meets a non-ASCII byte and no encoding was
/// ever set.
///
/// It looks for `HTTP-EQUIV`, then `CONTENT`, then `CHARSET=` (each a
/// case-insensitive search continuing from the previous match), and copies the
/// run of `[A-Za-z0-9\-_:/]` behind the `=`. Two consequences the probes show:
///
/// * it scans RAW TEXT, so a `charset=` inside a COMMENT counts (d02) and one
///   inside a `<script>` too;
/// * the name run is greedy over alphanumerics, so `CHARSET=UTF-8AB` guesses
///   "UTF-8AB" and resolves to nothing (d01: `Unsupported encoding`).
///
/// `bytes` is the resource FROM THE CURSOR on. The C's own guards
/// (`input->encoding != NULL`, `buf->encoder != NULL`, `*end != 0`) are the
/// caller's: this is only reached in [`Regime::Raw`] with no encoding set, and
/// a whole-resource read always ends at a NUL.
pub fn find_encoding(bytes: &[u8]) -> Option<String> {
    let mut at = casestr(bytes, b"HTTP-EQUIV")?;
    at += casestr(&bytes[at..], b"CONTENT")?;
    at += casestr(&bytes[at..], b"CHARSET=")? + 8;
    let start = at;
    while at < bytes.len() && is_encoding_name_byte(bytes[at]) {
        at += 1;
    }
    if at == start {
        return None;
    }
    // The scanned bytes are all in `is_encoding_name_byte`, so ASCII.
    String::from_utf8(bytes[start..at].to_vec()).ok()
}

/// What `xmlParseCharEncoding` (encoding.c:1165-1240) answers for a name.
///
/// The 2.11.9 table, compared on the UPPERCASED name (no alias is ever
/// registered — `xmlCharEncodingAliases` stays NULL unless a host calls
/// `xmlAddEncodingAlias`, and neither libxml2 nor libxslt does). Note what is
/// NOT in it: `UTF-16LE` and `UTF-16BE` are absent, so they fall through to
/// [`html_encoding_handler`] (probe c08/c09 — a real switch), while `UTF-16`
/// resolves to UTF16LE and hits the "wrong encoding meta" branch (c10/e05).
/// The empty name is `XML_CHAR_ENCODING_NONE`, not an error (:1187).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CharEnc {
    /// `""` — `xmlSwitchEncoding(NONE)` only sets `charset = UTF8`.
    None,
    Utf8,
    /// `UTF-16` / `UTF16` — the backward-compatible mapping to UTF-16LE.
    Utf16Le,
    Ucs2,
    Ucs4Le,
    /// `ISO-8859-N`, `ISO-LATIN-N` or `ISO LATIN N` for N in 1..=9.
    Iso8859(u8),
    Iso2022jp,
    ShiftJis,
    EucJp,
    /// Anything else — `xmlFindCharEncodingHandler` gets the name instead.
    Error,
}

/// `xmlParseCharEncoding` (encoding.c:1165).
pub fn parse_char_encoding(name: &str) -> CharEnc {
    let upper = name.to_ascii_uppercase();
    match upper.as_str() {
        "" => CharEnc::None,
        "UTF-8" | "UTF8" => CharEnc::Utf8,
        "UTF-16" | "UTF16" => CharEnc::Utf16Le,
        "ISO-10646-UCS-2" | "UCS-2" | "UCS2" => CharEnc::Ucs2,
        "ISO-10646-UCS-4" | "UCS-4" | "UCS4" => CharEnc::Ucs4Le,
        // The aliases exist for 1 and 2 ONLY (encoding.c:1211-1217); 3..=9 are
        // the plain "ISO-8859-N" names (:1219-1225), so "ISO-LATIN-5" and
        // "ISO LATIN 6" are ERROR here and reach the handler table, which does
        // not know them either → unknown encoding → NoChange.
        "ISO-8859-1" | "ISO-LATIN-1" | "ISO LATIN 1" => CharEnc::Iso8859(1),
        "ISO-8859-2" | "ISO-LATIN-2" | "ISO LATIN 2" => CharEnc::Iso8859(2),
        "ISO-8859-3" => CharEnc::Iso8859(3),
        "ISO-8859-4" => CharEnc::Iso8859(4),
        "ISO-8859-5" => CharEnc::Iso8859(5),
        "ISO-8859-6" => CharEnc::Iso8859(6),
        "ISO-8859-7" => CharEnc::Iso8859(7),
        "ISO-8859-8" => CharEnc::Iso8859(8),
        "ISO-8859-9" => CharEnc::Iso8859(9),
        "ISO-2022-JP" => CharEnc::Iso2022jp,
        "SHIFT_JIS" => CharEnc::ShiftJis,
        "EUC-JP" => CharEnc::EucJp,
        _ => CharEnc::Error,
    }
}

/// What `xmlFindCharEncodingHandler` found for a name in the JUDGE's build
/// (encoding.c:1724-1760: the `defaultHandlers` table, then — LINUX only —
/// `iconv_open`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Handler {
    /// No handler: `htmlCheckEncoding: unknown encoding %s` (:3841) or
    /// `Unsupported encoding %s` (:457) — nothing is installed and the regime
    /// stays as it was. Probed on the WINDOWS judge: c04/c05/c11/e14/e15
    /// (windows-1252, windows-1251, bogus). The LINUX judge's iconv resolves
    /// the windows-125x pair and the Shift_JIS set instead (see
    /// [`html_encoding_handler`]).
    Unknown,
    /// A handler we can transcode with.
    Known(Encoding),
    /// The `HTML` entry (encoding.c:1367): the handler exists but its INPUT
    /// function is NULL, so `xmlCharEncInput` always fails → `xmlHaltParser` →
    /// the parse ENDS (probe e09, `switching encoding: encoder error`).
    Inputless,
}

/// `xmlFindCharEncodingHandler(name)` for the judge's build (encoding.c:1724):
/// the static `defaultHandlers` table (encoding.c:1352-1390), matched
/// case-insensitively — then, on the LINUX judge only, the iconv fallback.
///
/// ISO-8859-2..16 ARE in the WINDOWS judge's table (it is compiled in exactly
/// when iconv is off, which the probes prove: c03 decodes ISO-8859-2 and c04
/// rejects windows-1252; e08 decodes ISO-8859-10). They resolve to
/// [`Encoding::Iso8859x`] and the tail is re-decoded with the generated table
/// in [`crate::parse::iso_tables`]. There is NO
/// ISO-8859-12 — the table skips it, so it answers [`Handler::Unknown`].
/// On the LINUX judge those names are NOT in the table (the
/// entries are `#if !ICONV`), but glibc's iconv resolves them to the same
/// [`Encoding`] — the halt geometry of a failed conversion lives in the tail
/// decode's platform split, not in this table.
///
/// The iconv arm (encoding.c:1776-1810, `LIBXML_ICONV_ENABLED`) resolves the names
/// [`crate::parse::decode::iconv_input_encoding`] carries decoder tables for — the windows-125x
/// pair, the six Shift_JIS names and the two EUC-JP spellings. Probed on the Linux judge: `<meta
/// charset="sjis">` and `<meta charset="windows-1252">` install a real encoder. The WINDOWS judge
/// has no iconv, so those names stay [`Handler::Unknown`] there.
pub fn html_encoding_handler(name: &str) -> Handler {
    match name.to_ascii_uppercase().as_str() {
        "UTF-8" => Handler::Known(Encoding::Utf8),
        "UTF-16LE" => Handler::Known(Encoding::Utf16Le),
        "UTF-16BE" => Handler::Known(Encoding::Utf16Be),
        "UTF-16" => Handler::Known(Encoding::Utf16Le),
        "ISO-8859-1" => Handler::Known(Encoding::Iso88591),
        "ISO-8859-2" => Handler::Known(Encoding::Iso8859x(2)),
        "ISO-8859-3" => Handler::Known(Encoding::Iso8859x(3)),
        "ISO-8859-4" => Handler::Known(Encoding::Iso8859x(4)),
        "ISO-8859-5" => Handler::Known(Encoding::Iso8859x(5)),
        "ISO-8859-6" => Handler::Known(Encoding::Iso8859x(6)),
        "ISO-8859-7" => Handler::Known(Encoding::Iso8859x(7)),
        "ISO-8859-8" => Handler::Known(Encoding::Iso8859x(8)),
        "ISO-8859-9" => Handler::Known(Encoding::Iso8859x(9)),
        "ISO-8859-10" => Handler::Known(Encoding::Iso8859x(10)),
        "ISO-8859-11" => Handler::Known(Encoding::Iso8859x(11)),
        "ISO-8859-13" => Handler::Known(Encoding::Iso8859x(13)),
        "ISO-8859-14" => Handler::Known(Encoding::Iso8859x(14)),
        "ISO-8859-15" => Handler::Known(Encoding::Iso8859x(15)),
        "ISO-8859-16" => Handler::Known(Encoding::Iso8859x(16)),
        "ASCII" | "US-ASCII" => Handler::Known(Encoding::Ascii),
        "HTML" => Handler::Inputless,
        // The LINUX judge's iconv fallback (encoding.c:1776-1810): a name the
        // table does not know still reaches a handler through iconv_open — the
        // names we carry decoder tables for. The WINDOWS judge has no iconv,
        // so those names answer Unknown there.
        _ => {
            if cfg!(not(windows)) {
                if let Some(enc) = crate::parse::decode::iconv_input_encoding(name) {
                    return Handler::Known(enc);
                }
            }
            Handler::Unknown
        }
    }
}

/// What a charset NAME resolves to — [`super::builder::HtmlCtx`]'s driver turns
/// this into a new [`Regime`] at the trigger's byte offset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Switch {
    /// Nothing installed, the regime stays as it was: a name with no handler
    /// (windows-1252, bogus names, ISO-8859-12, ISO-LATIN-5 — probes c04/c05/
    /// c11/i06/i07/i08) and the encoder-already-installed freeze (e11).
    NoChange,
    /// `charset = UTF8` with NO encoder: the tail is read as raw UTF-8
    /// ([`Regime::Utf8Raw`]).
    Utf8Raw,
    /// An encoder is installed and the REST of the resource is re-decoded with
    /// it ([`Regime::Encoded`]).
    Encoded(Encoding),
    /// The parse ENDS here: `encoding not supported: %s` + `xmlStopParser`
    /// (parserInternals.c:1160-1170) or an encoder whose input conversion fails
    /// (`xmlHaltParser`). The document is truncated at the trigger — probes
    /// e06 (SHIFT_JIS, WINDOWS judge only — LINUX's iconv resolves it), e07
    /// (UCS-2), e09 (HTML), e13 (ASCII + a non-ASCII tail; the ASCII arm is the
    /// driver's, it needs the tail).
    Stop,
}

/// `htmlCheckEncodingDirect` (HTMLparser.c:3793-3868) — what a `<meta>` charset
/// NAME decides.
///
/// The caller has already done the two guards the C runs first: `input->encoding
/// != NULL` (the "do not change encoding" return, :3801) and the leading-space
/// skip is done here (:3808, spaces and TABS only — not LF/CR, which is why
/// `charset="\nUTF-8"` is an unknown encoding and not UTF-8). `input->encoding`
/// is set to the name BEFORE the resolution (:3810-3812), so even a name that
/// resolves to nothing blocks every LATER switch.
///
/// `encoder_installed` is `ctxt->input->buf->encoder != NULL`. The C reads it in
/// two places — the "wrong encoding meta" test (:3820-3826) and, behind it,
/// `xmlSwitchInputEncoding`'s early return (:1212-1228). The driver passes it for
/// BOTH ways an encoder gets installed: the [`Regime::Encoded`] sniff, and —
/// The ISO-8859-1 encoder that [`Regime::Utf8Raw`]'s
/// `encoding_error` road installs at its first invalid byte (HTMLparser.c:567-570;
/// the driver's [`super::builder::meta_frozen`] decides whether the `<meta>` sits
/// behind it).
pub fn resolve_meta(name: &str, encoder_installed: bool) -> Switch {
    let trimmed = skip_leading_blanks(name);
    let switch = match parse_char_encoding(trimmed) {
        // xmlSwitchEncoding(NONE) (:1130-1134) and (UTF8) (:1136-1139) install
        // no handler — they only set charset = UTF8. Probes c12/e04 (""), c00.
        CharEnc::None | CharEnc::Utf8 => Switch::Utf8Raw,
        // The UTF-16/UCS-4 shapes: the C refuses to switch ("htmlCheckEncoding:
        // wrong encoding meta", :3823-3827) and sets charset = UTF8 anyway.
        // Probe c10/e05 ("UTF-16").
        CharEnc::Utf16Le | CharEnc::Ucs4Le => Switch::Utf8Raw,
        // UCS-2: the WINDOWS judge has no iconv → xmlGetCharEncodingHandler(UCS2)
        // is NULL → `xmlStopParser` (:1155-1170) → the document is truncated.
        // The LINUX judge's iconv resolves the name → a real
        // little-endian encoder: the tail is re-decoded with it. With an encoder
        // ALREADY installed the install goes through xmlSwitchInputEncoding's
        // early return (parserInternals.c:1212-1228), which the encoder_installed
        // rule below turns into NoChange.
        CharEnc::Ucs2 => {
            if cfg!(windows) {
                Switch::Stop
            } else {
                Switch::Encoded(Encoding::Ucs2)
            }
        }
        // ISO-2022-JP: the same shape as UCS-2 and EUC-JP. The WINDOWS judge has no iconv → NULL
        // handler → `xmlStopParser`; the LINUX judge's iconv resolves "ISO-2022-JP"
        // (encoding.c:1687-1690 → :1776-1810) → the real escape-sequence decoder (probed: `$B0#` →
        // 娃, `ESC ( J` + 0x5C → ¥). With an encoder ALREADY installed the install goes through
        // xmlSwitchInputEncoding's early return (parserInternals.c:1212- 1228), which the
        // encoder_installed rule below turns into NoChange.
        CharEnc::Iso2022jp => {
            if cfg!(windows) {
                Switch::Stop
            } else {
                Switch::Encoded(Encoding::Iso2022jp)
            }
        }
        // EUC-JP: the same shape as UCS-2 and Shift-JIS. The WINDOWS judge has no iconv → NULL
        // handler → `xmlStopParser`; the LINUX judge's iconv resolves "EUC-JP"
        // (encoding.c:1699-1702 → :1776-1810) → the real JIS decoder (probed: a full round-trip
        // reproduces the judge). With an encoder ALREADY installed the install goes through
        // xmlSwitchInputEncoding's early return (parserInternals.c:1212- 1228), which the
        // encoder_installed rule below turns into NoChange.
        CharEnc::EucJp => {
            if cfg!(windows) {
                Switch::Stop
            } else {
                Switch::Encoded(Encoding::EucJp)
            }
        }
        // Shift-JIS: the WINDOWS judge has no iconv → NULL handler → `xmlStopParser`.
        // The LINUX judge's iconv resolves "SHIFT-JIS"/"SHIFT_JIS"/"Shift_JIS"
        // (encoding.c:1691-1698) → a real encoder: the tail is re-decoded with it (probed: `88 EA`
        // → 一), and with an encoder ALREADY installed the install goes through
        // `xmlSwitchInputEncoding`'s early return (parserInternals.c:1212-1228, swap without
        // re-decode — probed: the latin-1 tail survives the meta), which the encoder_installed rule
        // below turns into NoChange.
        CharEnc::ShiftJis => {
            if cfg!(windows) {
                Switch::Stop
            } else {
                Switch::Encoded(Encoding::ShiftJis)
            }
        }
        // xmlGetCharEncodingHandler(8859_1) finds the static handler → a real
        // switch with a re-decode (probe c02/c16 — indistinguishable from Raw,
        // d08 tells it apart). 2..=9 resolve the same way through their static
        // tables (c03 → ISO-8859-2; 10..=16 arrive through the handler-table
        // arm below, e08 → ISO-8859-10).
        CharEnc::Iso8859(1) => Switch::Encoded(Encoding::Iso88591),
        CharEnc::Iso8859(n) => Switch::Encoded(Encoding::Iso8859x(n)),
        CharEnc::Error => match html_encoding_handler(trimmed) {
            Handler::Known(enc) => Switch::Encoded(enc),
            // An encoder is ALREADY installed: `xmlSwitchToEncoding` → `xmlSwitchInputEncoding`
            // returns at its EARLY test (parserInternals.c:1212-1228) BEFORE the conversion that
            // would fail, so the Inputless HTML handler never halts the parse and nothing changes
            // (probe b03: a bad byte installed ISO-8859-1, then `<meta charset="HTML">` keeps the
            // latin-1 tail and rc stays 0).
            Handler::Inputless if encoder_installed => Switch::NoChange,
            Handler::Inputless => Switch::Stop,
            Handler::Unknown => Switch::NoChange,
        },
    };
    // An encoder is ALREADY installed: xmlSwitchInputEncoding returns early
    // WITHOUT re-decoding (parserInternals.c:1213-1229) and the re-decode block
    // at :3851-3866 finds the raw buffer exhausted, so nothing observable
    // changes whatever the name is. Probe e11 (a UTF-16LE BOM file whose meta
    // names UTF-16LE: the dump is untouched). The ONLY exception
    // is the TABLE road's `Stop` — `xmlSwitchEncoding`'s `xmlStopParser` fallback
    // (parserInternals.c:1153-1163) runs before any encoder test, so UCS-2 still
    // halts on the WINDOWS judge. The HANDLER road's Stop is
    // not: it goes through the early return (b03). On LINUX Shift-JIS finds an
    // iconv handler and never reaches that fallback at all.
    if encoder_installed && !matches!(switch, Switch::Stop) {
        return Switch::NoChange;
    }
    switch
}

/// `htmlCheckMeta`'s attribute walk (HTMLparser.c:3909-3934) — the charset NAME
/// the `<meta>` tag hands to [`resolve_meta`], or `None` when the tag carries
/// no encoding at all.
///
/// The C walks the flat `[name, value, name, value, ...]` array and, per pair
/// with a NON-NULL value:
/// * `http-equiv` == `Content-Type` (both case-insensitive) → remember it;
/// * `charset` → `htmlCheckEncodingDirect(value)` RIGHT AWAY, and since that
///   sets `input->encoding` the FIRST such attribute wins for good (probe d18:
///   two `charset` attributes → ISO-8859-1 from the first);
/// * `content` → remember it.
///
/// Only when NO `charset` attribute was seen does the `http-equiv` route run
/// (:3932-3933), through [`http_equiv_encoding`]. Probe d07 tells the two apart:
/// `http-equiv="Content-Type" content="...charset=ISO-8859-1" charset="UTF-8"`
/// → the `charset` ATTRIBUTE is processed first in the walk and wins (UTF-8),
/// and the http-equiv route behind it is a no-op.
///
/// A valueless attribute is skipped entirely (`value != NULL` is in every
/// branch) — probe d05 (`<meta charset>`), f12 (valueless `content`).
pub fn meta_encoding_name<'a>(atts: &'a [Attribute]) -> Option<&'a str> {
    let mut http_equiv = false;
    let mut content: Option<&'a str> = None;
    for attr in atts {
        let value = match attr.value.as_deref() {
            Some(v) => v,
            None => continue,
        };
        if eq_ignore_case(attr.name.as_bytes(), b"http-equiv")
            && eq_ignore_case(value.as_bytes(), b"Content-Type")
        {
            http_equiv = true;
        } else if eq_ignore_case(attr.name.as_bytes(), b"charset") {
            return Some(value);
        } else if eq_ignore_case(attr.name.as_bytes(), b"content") {
            content = Some(value);
        }
    }
    if http_equiv {
        return http_equiv_encoding(content?.as_bytes());
    }
    None
}

/// `xmlStrcasecmp` (case-insensitive, ASCII — the names are HTML attribute
/// names and a fixed literal).
fn eq_ignore_case(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.eq_ignore_ascii_case(b)
}

/// `htmlCheckEncoding` (HTMLparser.c:3880-3898) — the charset NAME inside an
/// `http-equiv="Content-Type"` `content` value.
///
/// The C's exact (and quirky) shape:
/// 1. `xmlStrcasestr(value, "charset")`; when found, skip the 7 letters.
/// 2. If the byte there is IS_BLANK_CH, search the WHOLE value again for `"="`
///    (not from the `charset` match — :3888 restarts at `attvalue`).
/// 3. Only when that byte IS `'='` does the rest of the value become the name.
///
/// So the name runs to the END of the value: `content="text/html; charset=UTF-8;
/// x=1"` guesses `UTF-8 ; x=1` and resolves to nothing, and a
/// `charset` inside a longer word counts (e19, `xcharset=UTF-8`). Probed too:
/// `charset =UTF-8` (e16, the blank arm) and `charset=UTF-8` with no type part
/// (e17).
pub fn http_equiv_encoding(content: &[u8]) -> Option<&str> {
    let mut at = casestr(content, b"charset")?;
    at += 7;
    // Past the end the C reads the buffer's NUL terminator: not a blank and not
    // '=', so no switch (xmlIsBlank_ch(0) is false, chvalid.h:88-93).
    if at < content.len() && is_blank_ch(content[at]) {
        at = casestr(content, b"=")?;
    }
    if at < content.len() && content[at] == b'=' {
        return std::str::from_utf8(&content[at + 1..]).ok();
    }
    None
}

/// What `htmlCurrentChar`'s flow conversion (HTMLparser.c:418-462) decides at
/// the first non-ASCII byte, and what it leaves in `input->encoding`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlowSwitch {
    /// The regime the REST of the resource is decoded with (never
    /// [`Switch::NoChange`] — a guess always installs something or sets
    /// `charset = UTF8`).
    pub switch: Switch,
    /// `ctxt->input->encoding` — set to the GUESS when [`find_encoding`] found
    /// one (:446-448), which blocks every later `<meta>` switch; left NULL when
    /// nothing was found, so a later `<meta>` still can switch (probe d00: the
    /// byte `\x80` before `<meta charset="UTF-8">` leaves the tail latin-1
    /// because the ISO-8859-1 switch installed an encoder).
    pub input_encoding: Option<String>,
    /// The error about the guess, with libxml2's number.
    pub complaint: Option<(i32, String)>,
}

/// What `htmlCheckEncodingDirect` says about the name of an encoding (HTMLparser.c:3820-3843),
/// with libxml2's number of the error.
pub(super) fn meta_complaint(name: &str, encoder_installed: bool) -> Option<(i32, String)> {
    let name = skip_leading_blanks(name);
    match parse_char_encoding(name) {
        CharEnc::Utf16Le | CharEnc::Ucs4Le if !encoder_installed => Some((
            code::INVALID_ENCODING,
            "htmlCheckEncoding: wrong encoding meta".into(),
        )),
        CharEnc::Error => match html_encoding_handler(name) {
            Handler::Unknown => Some((
                code::UNSUPPORTED_ENCODING,
                format!("htmlCheckEncoding: unknown encoding {name}"),
            )),
            _ => None,
        },
        _ => None,
    }
}

/// The error of `xmlSwitchEncoding` about an encoding that libxml2 knows but can't convert
/// (parserInternals.c:1153-1163).
pub(super) fn unsupported(name: &str) -> Option<HtmlError> {
    let known = match parse_char_encoding(skip_leading_blanks(name)) {
        CharEnc::Ucs2 => "ISO-10646-UCS-2",
        CharEnc::Iso2022jp => "ISO-2022-JP",
        CharEnc::ShiftJis => "Shift-JIS",
        CharEnc::EucJp => "EUC-JP",
        _ => return None,
    };
    let message = format!("encoding not supported: {known}");
    let mut error = HtmlError::new(code::UNSUPPORTED_ENCODING, 0, message);
    error.origin = Origin::Common;
    Some(error)
}

/// `htmlCurrentChar`'s raw-byte branch (:432-462), for `bytes` = the resource
/// FROM THE CURSOR on (the byte at its head is >= 0x80).
///
/// * Nothing guessed → `xmlSwitchEncoding(8859_1)` → the static handler → a real
///   switch with a re-decode, and `input->encoding` stays NULL (:443-445).
/// * A guess → `input->encoding` is set to it FIRST, then the handler is looked
///   up (:446-455). A handler whose name IS "UTF-8" is deliberately NOT
///   installed ("can produce invalid UTF-8"), and neither is a missing one —
///   both leave `charset = UTF8` with no encoder, i.e. [`Regime::Utf8Raw`], and
///   the trigger byte itself is then read as UTF-8 by the fall-through at :464
///   (probe f01: `\xc3\xa9` ahead of `CHARSET=bogusCD` decodes as é).
/// * Any other guess installs its handler and re-decodes the rest (probes f04
///   UTF-16LE, f03 ISO-8859-2). The `HTML` handler is the exception: it exists
///   but its input function is NULL, so the conversion fails and the parser is
///   halted (:1281-1290) — `Switch::Stop`.
pub fn resolve_flow(bytes: &[u8]) -> FlowSwitch {
    let guess = match find_encoding(bytes) {
        None => {
            return FlowSwitch {
                switch: Switch::Encoded(Encoding::Iso88591),
                input_encoding: None,
                complaint: None,
            };
        }
        Some(name) => name,
    };
    let handler = html_encoding_handler(&guess);
    let complaint = matches!(handler, Handler::Unknown).then(|| {
        (
            code::INVALID_ENCODING,
            format!("Unsupported encoding {guess}"),
        )
    });
    let input_encoding = Some(guess);
    let switch = match handler {
        // "Don't use UTF-8 encoder which isn't required and can produce invalid
        // UTF-8." (:450-452) — and an unknown name errors the same way (:456).
        Handler::Known(Encoding::Utf8) | Handler::Unknown => Switch::Utf8Raw,
        Handler::Known(enc) => Switch::Encoded(enc),
        Handler::Inputless => Switch::Stop,
    };
    FlowSwitch {
        switch,
        input_encoding,
        complaint,
    }
}

/// What the FILE road's `--encoding` hint resolves to.
///
/// xsltproc.c:611-613 stores the argument; htmlReadFile → htmlCreateFileParserCtxt
/// (:6486) feeds it through `htmlCheckEncoding` as `"charset=" + name`, which lands
/// in [`htmlCheckEncodingDirect`] (:3793-3867) — the SAME name resolution a `<meta>`
/// uses. Two things make the hint road its own function:
///
/// * the buffer is EMPTY at switch time (htmlLoadExternalEntity only opens the stream
///   lazily), so `xmlSwitchInputEncoding` installs the handler WITHOUT re-decoding or
///   skipping a BOM (parserInternals.c:1213-1268). The whole resource is decoded later
///   with NO BOM skip — a latin-1 hint turns a leading `EF BB BF` into the TEXT ï»¿
///   (probe H), while a utf-16 hint's leading `FF FE` becomes U+FEFF that the
///   document-start sniff (which still runs, on the DECODED buffer) then strips.
/// * `input->encoding` is set to the name BEFORE resolution (:3810-3812), which LOCKS
///   every later switch: a `<meta>` becomes a no-op (:3801) and `htmlFindEncoding`
///   returns NULL (:352-356), so the flow conversion always falls back to ISO-8859-1.
///   The lock is why the driver parses ONCE (every mid-parse switch is a no-op or an
///   ISO-8859-1 tail — what [`Regime::Raw`] already decodes); see
///   [`super::builder::html_parse_hinted`].
///
/// The hint NEVER produces a "switch at a trigger" — it applies to the whole resource.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileHint {
    /// `xmlStopParser` (a table name with no handler: UCS-2, ISO-2022-JP, Shift-JIS,
    /// EUC-JP — the WINDOWS judge only: no iconv there, so all four reach NULL
    /// handlers; the LINUX judge's iconv resolves them and decodes the whole
    /// resource — we carry decoders for all four).
    /// `__xmlErrEncoding` sets `disableSAX` (parserInternals.c:144-148,
    /// recovery off), so `startDocument` never fires, `myDoc` stays NULL and
    /// htmlDoRead returns NULL → rc 6. htmlCheckEncoding runs at CONTEXT
    /// creation — BEFORE the first read — so this shape fails whatever the
    /// resource holds, an empty file included (probe5: UCS-2/SHIFT_JIS/
    /// ISO-2022-JP/EUC-JP on `b""` → rc 6). Probed: UCS-2/SHIFT_JIS (probe5),
    /// ISO-2022-JP and HTML (probe8).
    Stop,
    /// The Inputless `HTML` handler (encoding.c:1367, `input = NULL`). Unlike
    /// [`FileHint::Stop`] this one fails INSIDE the parse, at the first grow, so
    /// an EMPTY resource never reaches it: `xmlCharEncInput` returns 0 while the
    /// raw buffer is empty (`toconv == 0`, encoding.c:2160-2161) and the document
    /// parses as empty → rc 0 with no output (probe4/probe5 "empty"). Any byte at
    /// all converts at the first grow → -2 → `xmlHaltParser` → NULL doc → rc 6
    /// (probe4 "blank"/"one"/"short", probe8).
    Broken,
    /// A real encoder is installed and the WHOLE resource is decoded with it, no BOM
    /// skipped at switch time. [`Encoding::Ascii`] is the special one: its conversion
    /// fails at the first byte >= 0x80, so the driver takes the prefix road
    /// ([`super::builder::html_parse_ascii`]).
    Encoded(Encoding),
    /// `charset = UTF8` with NO encoder — `xmlSwitchEncoding(NONE/UTF8)`
    /// (parserInternals.c:1130-1139) or the "wrong encoding meta" branch (UTF-16 /
    /// UCS-4: an error is printed but nothing switches, :3823-3827). The sniff STILL
    /// runs on the RAW bytes (the hint sets `input->encoding`, never `ctxt->encoding`,
    /// so the :4971 guard passes); nothing-detected maps to [`Regime::Utf8Raw`].
    /// Probed: utf-8 hint + mixed bytes → éÃ© (probe5), utf-16 hint + `FF FE` → clean
    /// café (probe8), UCS-4 hint + mixed → éé (probe9 P2).
    CharsetUtf8,
    /// Nothing installed and `charset` stays the DEFAULT — a name with no handler
    /// (windows-1252, ISO-8859-12, bogus; probe9 P3/P7). The sniff still runs;
    /// nothing-detected maps to [`Regime::Raw`]. Probed: bogus hint + a `CHARSET=`
    /// marker after the high byte still decodes latin-1 (the lock blocks the guess,
    /// probe11 A).
    NoSwitch,
}

/// `htmlCheckEncodingDirect` for the FILE road's hint (HTMLparser.c:3793-3867).
///
/// `name` is the raw `--encoding` argument. The leading SPACE/TAB skip (:3808) is the
/// same one [`resolve_meta`] does (probe9 P9/P11: `" ISO-8859-1"` and `"\tISO-8859-1"`
/// both apply). The resolution is the `<meta>` one — [`parse_char_encoding`] then
/// [`html_encoding_handler`] — see [`FileHint`] for the two road differences.
pub fn resolve_file_hint(name: &str) -> FileHint {
    let trimmed = skip_leading_blanks(name);
    match parse_char_encoding(trimmed) {
        // xmlSwitchEncoding(NONE) and (UTF8) install NO handler — they only set
        // charset = UTF8 (parserInternals.c:1130-1139). The empty hint "" is NONE.
        CharEnc::None | CharEnc::Utf8 => FileHint::CharsetUtf8,
        // The UTF-16/UCS-4 shapes: the "wrong encoding meta" branch (:3823-3827)
        // prints an error but does NOT switch, and sets charset = UTF8 anyway.
        CharEnc::Utf16Le | CharEnc::Ucs4Le => FileHint::CharsetUtf8,
        // The LINUX judge has iconv: `xmlGetCharEncodingHandler(ShiftJis)` tries
        // "SHIFT-JIS"/"SHIFT_JIS"/"Shift_JIS" (encoding.c:1590-1710) and glibc's
        // iconv resolves them → a real encoder over the whole resource (probed:
        // `--encoding SHIFT_JIS` decodes the kanji pair 88 EA to 一 and the
        // halfwidth C3 A9 to ﾃｩ). The WINDOWS judge has no iconv → NULL handler →
        // `xmlStopParser` → disableSAX → NULL doc → rc 6 (probe5: even on `b""`).
        CharEnc::ShiftJis => {
            if cfg!(windows) {
                FileHint::Stop
            } else {
                FileHint::Encoded(Encoding::ShiftJis)
            }
        }
        // UCS-2: the WINDOWS judge has no iconv → NULL handler → xmlStopParser → disableSAX → NULL
        // doc → rc 6. The LINUX judge's iconv resolves "ISO-10646-UCS-2"/"UCS-2"/"UCS2"
        // (encoding.c:1590) → a real little-endian encoder over the whole resource (probed: `[41
        // 00]` → 'A').
        CharEnc::Ucs2 => {
            if cfg!(windows) {
                FileHint::Stop
            } else {
                FileHint::Encoded(Encoding::Ucs2)
            }
        }
        // ISO-2022-JP: the same shape as UCS-2 and EUC-JP. The WINDOWS judge has no iconv → NULL
        // handler → xmlStopParser → disableSAX → NULL doc → rc 6 (probe8). The LINUX judge's iconv
        // resolves "ISO-2022-JP" (encoding.c:1687-1690) → the real escape-sequence decoder over the
        // whole resource.
        CharEnc::Iso2022jp => {
            if cfg!(windows) {
                FileHint::Stop
            } else {
                FileHint::Encoded(Encoding::Iso2022jp)
            }
        }
        // EUC-JP: the same shape as UCS-2 and Shift-JIS. The WINDOWS judge has no iconv → NULL
        // handler → xmlStopParser → disableSAX → NULL doc → rc 6. The LINUX judge's iconv resolves
        // "EUC-JP" (encoding.c:1699-1702) → the real JIS decoder over the whole resource (probed: a
        // full round-trip reproduces the judge).
        CharEnc::EucJp => {
            if cfg!(windows) {
                FileHint::Stop
            } else {
                FileHint::Encoded(Encoding::EucJp)
            }
        }
        // ISO-8859-1..9 resolve to their static handler → a real encoder over the
        // whole resource (probe7: latin-2 hint decodes with the generated table).
        CharEnc::Iso8859(1) => FileHint::Encoded(Encoding::Iso88591),
        CharEnc::Iso8859(n) => FileHint::Encoded(Encoding::Iso8859x(n)),
        // Not in the table → the handler fallback. UTF-16LE / UTF-16BE are NOT in the
        // table, so they reach here and install a REAL encoder (probe5/8 — a real
        // utf-16 decode, NOT the wrong-encoding branch). `Handler::Known(Encoding::Utf8)`
        // is unreachable: every UTF-8 spelling is in the table above.
        CharEnc::Error => match html_encoding_handler(trimmed) {
            Handler::Known(enc) => FileHint::Encoded(enc),
            Handler::Inputless => FileHint::Broken,
            Handler::Unknown => FileHint::NoSwitch,
        },
    }
}

/// What the STDIN road's `--encoding` hint resolves to.
///
/// xsltproc.c:328-330 hands the same `encoding` global to `htmlReadFd`, but
/// `htmlReadFd` (HTMLparser.c:7044-7070) does NOT go through
/// `htmlCreateFileParserCtxt`/`htmlCheckEncoding` like the FILE road: it builds
/// the context first and lets `htmlDoRead` (:6924-6945) resolve the name itself:
///
/// ```c
/// hdlr = xmlFindCharEncodingHandler(encoding);
/// if (hdlr != NULL) {
///     xmlSwitchToEncoding(ctxt, hdlr);
///     ctxt->input->encoding = xmlStrdup(encoding);   // the LOCK
/// }
/// ```
///
/// So the resolver is [`crate::parse::decode::input_handler`] — the judge's
/// `xmlFindCharEncodingHandler` (encoding.c:1724: the static `defaultHandlers` table + the
/// canonical-name fallback, no iconv, no ICU, an empty alias table) — and NOT
/// [`parse_char_encoding`] + [`html_encoding_handler`], which is what a `<meta>` and the FILE
/// road's hint use. The two disagree exactly where it matters:
///
/// * a name with NO handler is silently IGNORED — `hdlr == NULL` skips the whole block, so nothing
///   is installed AND `input->encoding` stays NULL: the mid-parse switch machinery is untouched.
///   The WINDOWS judge has no iconv, so `UCS-2`, `SHIFT_JIS`, `windows-1252` and `""` are ignored
///   there (probe1 G-ucs2/G-shiftjis/f-*: plain latin-1, rc 0), while the FILE road stops
///   (`xmlStopParser` → rc 6) for UCS-2 and Shift-JIS and LOCKS for windows-1252. The LINUX judge's
///   iconv resolves UCS-2 (`ucs-2`/`ucs2` — probed through the XML road, which resolves through the
///   same call), SHIFT_JIS, windows-1252, EUC-JP and ISO-2022-JP → a real encoder here; `ucs_2` and
///   `ISO-10646-UCS-2` are rejected by glibc.
/// * `UTF-8` DOES resolve, to the identity handler `UTF8ToUTF8`
///   (encoding.c:358-384, a no-op copy) — the FILE road never installs one
///   (`xmlSwitchEncoding(UTF8)` installs NO handler, parserInternals.c:1136).
/// * `HTML` resolves to the Inputless entry, so every read fails (probe E-html:
///   rc 6, no output).
///
/// `xmlSwitchInputEncoding` sets `ctxt->charset = UTF8` on the install road
/// (parserInternals.c:1229) and skips a BOM only when the buffer is NOT empty
/// (:1234 `xmlBufIsEmpty`) — the fd is read lazily, so it is empty here, exactly
/// as on the FILE road: a latin-1 hint turns a leading `EF BB BF` into the TEXT
/// ï»¿ (probe H-latin1-bom).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StdinHint {
    /// `xmlFindCharEncodingHandler` returned NULL: htmlDoRead installs NOTHING
    /// and sets no lock, so the road is EXACTLY the no-hint sniff road.
    Ignored,
    /// A real encoder over the WHOLE resource, no BOM skipped at switch time.
    /// [`Encoding::Ascii`] is the special one: its conversion fails at the first
    /// byte >= 0x80, so the driver takes the prefix road
    /// ([`super::builder::html_parse_ascii`]).
    Encoded(Encoding),
    /// The Inputless `HTML` handler: `xmlEncInputChunk` returns -2 with nothing
    /// converted (encoding.c:2062-2064) → `xmlHaltParser` before startDocument →
    /// `myDoc` NULL → rc 6. An EMPTY resource is the exception — the handler is
    /// never reached (`toconv == 0`, encoding.c:2160-2161), so the document
    /// parses as empty and the run exits 0 (probe4/probe5 "empty").
    Broken,
    /// The UTF-8 identity handler: bytes reach the parser UNTOUCHED, and
    /// `htmlCurrentChar`'s `encoding_error` arm returns the RAW byte once an
    /// encoder is installed (HTMLparser.c:567-571) — a text node holding a byte
    /// that is not valid UTF-8. Only a resource that IS valid UTF-8 is modelled here.
    Identity,
}

/// `htmlDoRead`'s hint block (HTMLparser.c:6930-6943) for the STDIN road.
///
/// `name` is the raw `--encoding` argument. NOTE there is NO leading-blank skip here — that is
/// `htmlCheckEncodingDirect`'s (:3808), which this road never reaches: `" ISO-8859-1"` is an
/// unknown encoding on STDIN and applies on the FILE road (probe11 P9/P11 vs a probe).
pub fn resolve_stdin_hint(name: &str) -> StdinHint {
    match crate::parse::decode::input_handler(name) {
        // :1743 `if (name[0] == 0) return(NULL)`, the empty alias table and the
        // fixed-point fallback all land here.
        None => StdinHint::Ignored,
        Some(crate::parse::decode::InputHandler::Broken) => StdinHint::Broken,
        Some(crate::parse::decode::InputHandler::Encode(Encoding::Utf8)) => StdinHint::Identity,
        Some(crate::parse::decode::InputHandler::Encode(enc)) => StdinHint::Encoded(enc),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One `<meta>` attribute pair.
    fn att(name: &str, value: Option<&str>) -> Attribute {
        Attribute {
            name: name.to_string(),
            value: value.map(str::to_string),
        }
    }

    // -- htmlFindEncoding ---------------------------------------------------

    #[test]
    fn find_encoding_needs_all_three_markers_in_order() {
        // d02.html: the markers sit inside a COMMENT — htmlFindEncoding scans
        // RAW text, so the comment counts.
        assert_eq!(
            find_encoding(b"\x80<!-- HTTP-EQUIV CONTENT CHARSET=UTF-8 -->"),
            Some("UTF-8".to_string())
        );
        // No HTTP-EQUIV at all (c00's tail) -> nothing to guess.
        assert_eq!(find_encoding(b"\x80<meta charset=\"UTF-8\">AB"), None);
        // HTTP-EQUIV without CONTENT.
        assert_eq!(find_encoding(b"\x80HTTP-EQUIV CHARSET=UTF-8"), None);
        // CONTENT without CHARSET=.
        assert_eq!(find_encoding(b"\x80HTTP-EQUIV CONTENT type"), None);
        // The order matters: the second search starts AT the HTTP-EQUIV match,
        // so a CONTENT ahead of it is never seen.
        assert_eq!(find_encoding(b"\x80CONTENT CHARSET=UTF-8 HTTP-EQUIV"), None);
        // Case-insensitive on all three markers.
        assert_eq!(
            find_encoding(b"\x80http-equiv content charset=iso-8859-1"),
            Some("iso-8859-1".to_string())
        );
    }

    #[test]
    fn find_encoding_name_run_is_greedy_over_alphanumerics() {
        // d01.html: `CHARSET=UTF-8AB` — A and B are alnum, so the guess is
        // "UTF-8AB", which resolves to no handler ("Unsupported encoding").
        assert_eq!(
            find_encoding(b"\x80HTTP-EQUIV CONTENT CHARSET=UTF-8AB\xc3\xa9"),
            Some("UTF-8AB".to_string())
        );
        // A space stops the run (f02).
        assert_eq!(
            find_encoding(b"\x80HTTP-EQUIV CONTENT CHARSET=UTF-8 CD"),
            Some("UTF-8".to_string())
        );
        // `-`, `_`, `:` and `/` are part of the name (:374-378).
        assert_eq!(
            find_encoding(b"\x80HTTP-EQUIV CONTENT CHARSET=x-8_bit:c/d"),
            Some("x-8_bit:c/d".to_string())
        );
        // Nothing behind the '=' -> NULL, not an empty string (:379-380).
        assert_eq!(find_encoding(b"\x80HTTP-EQUIV CONTENT CHARSET="), None);
        assert_eq!(
            find_encoding(b"\x80HTTP-EQUIV CONTENT CHARSET=\"UTF-8\""),
            None
        );
    }

    // -- xmlParseCharEncoding ----------------------------------------------

    #[test]
    fn parse_char_encoding_is_the_2119_table() {
        assert_eq!(parse_char_encoding(""), CharEnc::None);
        assert_eq!(parse_char_encoding("UTF-8"), CharEnc::Utf8);
        assert_eq!(parse_char_encoding("utf8"), CharEnc::Utf8);
        assert_eq!(parse_char_encoding("UTF-16"), CharEnc::Utf16Le);
        assert_eq!(parse_char_encoding("utf16"), CharEnc::Utf16Le);
        // NOT in the table — they reach html_encoding_handler instead (c08/c09).
        assert_eq!(parse_char_encoding("UTF-16LE"), CharEnc::Error);
        assert_eq!(parse_char_encoding("UTF-16BE"), CharEnc::Error);
        assert_eq!(parse_char_encoding("UCS-2"), CharEnc::Ucs2);
        assert_eq!(parse_char_encoding("UCS-4"), CharEnc::Ucs4Le);
        assert_eq!(parse_char_encoding("iso-latin-1"), CharEnc::Iso8859(1));
        assert_eq!(parse_char_encoding("iso-latin-2"), CharEnc::Iso8859(2));
        assert_eq!(parse_char_encoding("ISO-8859-9"), CharEnc::Iso8859(9));
        // RE-POINTED: the old assertion said "ISO LATIN 9" resolves —
        // the 2.11.9 table has the ISO-LATIN / ISO LATIN aliases for 1 and 2
        // ONLY (encoding.c:1211-1225), so 3..=9 are ERROR and reach the
        // handler table, which does not know them.
        assert_eq!(parse_char_encoding("ISO LATIN 9"), CharEnc::Error);
        assert_eq!(parse_char_encoding("ISO-LATIN-5"), CharEnc::Error);
        assert_eq!(parse_char_encoding("shift_jis"), CharEnc::ShiftJis);
        assert_eq!(parse_char_encoding("euc-jp"), CharEnc::EucJp);
        assert_eq!(parse_char_encoding("iso-2022-jp"), CharEnc::Iso2022jp);
        // c04/c05/c11: windows-125x and junk are NOT in the table.
        assert_eq!(parse_char_encoding("windows-1252"), CharEnc::Error);
        assert_eq!(parse_char_encoding("bogus-8bit"), CharEnc::Error);
        // htmlFindEncoding's greedy name is not a table name either.
        assert_eq!(parse_char_encoding("UTF-8AB"), CharEnc::Error);
    }

    #[test]
    fn html_encoding_handler_is_the_judges_table_and_the_linux_iconv_arm() {
        assert_eq!(
            html_encoding_handler("UTF-8"),
            Handler::Known(Encoding::Utf8)
        );
        assert_eq!(
            html_encoding_handler("utf-16le"),
            Handler::Known(Encoding::Utf16Le)
        );
        assert_eq!(
            html_encoding_handler("UTF-16BE"),
            Handler::Known(Encoding::Utf16Be)
        );
        assert_eq!(
            html_encoding_handler("UTF-16"),
            Handler::Known(Encoding::Utf16Le)
        );
        assert_eq!(
            html_encoding_handler("ISO-8859-1"),
            Handler::Known(Encoding::Iso88591)
        );
        assert_eq!(
            html_encoding_handler("ASCII"),
            Handler::Known(Encoding::Ascii)
        );
        assert_eq!(
            html_encoding_handler("us-ascii"),
            Handler::Known(Encoding::Ascii)
        );
        // e09: the handler exists but cannot read anything.
        assert_eq!(html_encoding_handler("HTML"), Handler::Inputless);
        // a14/c04: the WINDOWS judge has no iconv — no handler. The LINUX judge's iconv resolves
        // the names we carry decoder tables for (the `iconv_input_encoding` set).
        if cfg!(windows) {
            assert_eq!(html_encoding_handler("windows-1252"), Handler::Unknown);
            assert_eq!(html_encoding_handler("windows-1251"), Handler::Unknown);
            assert_eq!(html_encoding_handler("sjis"), Handler::Unknown);
        } else {
            assert_eq!(
                html_encoding_handler("windows-1252"),
                Handler::Known(Encoding::Windows1252)
            );
            assert_eq!(
                html_encoding_handler("windows-1251"),
                Handler::Known(Encoding::Windows1251)
            );
            assert_eq!(
                html_encoding_handler("sjis"),
                Handler::Known(Encoding::ShiftJis)
            );
        }
        // c03/e08 resolve in the judge — and now so do we (b-viii-b-iii).
        assert_eq!(
            html_encoding_handler("ISO-8859-2"),
            Handler::Known(Encoding::Iso8859x(2))
        );
        assert_eq!(
            html_encoding_handler("ISO-8859-10"),
            Handler::Known(Encoding::Iso8859x(10))
        );
        assert_eq!(
            html_encoding_handler("iso-8859-16"),
            Handler::Known(Encoding::Iso8859x(16))
        );
        // the table SKIPS 12 (encoding.c:1375-1388) — probe i06.
        assert_eq!(html_encoding_handler("ISO-8859-12"), Handler::Unknown);
        // "UTF8" is NOT a default-handler name (the table has "UTF-8").
        assert_eq!(html_encoding_handler("UTF8"), Handler::Unknown);
    }

    // -- htmlCheckEncodingDirect -------------------------------------------

    #[test]
    fn resolve_meta_covers_every_probed_name() {
        // c00/c01/c13/c14/c15/c17/c18/d15/d16/d17/f13/f14/f15/f16: UTF-8 and
        // "" install NO handler — they only set charset = UTF8.
        assert_eq!(resolve_meta("UTF-8", false), Switch::Utf8Raw);
        assert_eq!(resolve_meta("utf-8", false), Switch::Utf8Raw);
        assert_eq!(resolve_meta("", false), Switch::Utf8Raw);
        assert_eq!(resolve_meta("   ", false), Switch::Utf8Raw);
        assert_eq!(resolve_meta("\t", false), Switch::Utf8Raw);
        // c10/e05: "UTF-16" resolves to UTF16LE and hits the "wrong encoding
        // meta" branch — no switch, charset = UTF8 anyway.
        assert_eq!(resolve_meta("UTF-16", false), Switch::Utf8Raw);
        assert_eq!(resolve_meta("UCS-4", false), Switch::Utf8Raw);
        // c08/c09/e10: the endianness names are NOT in the table, so the
        // handler lookup installs a real encoder.
        assert_eq!(
            resolve_meta("UTF-16LE", false),
            Switch::Encoded(Encoding::Utf16Le)
        );
        assert_eq!(
            resolve_meta("UTF-16BE", false),
            Switch::Encoded(Encoding::Utf16Be)
        );
        // c02/c16/d08: ISO-8859-1 resolves to the static handler.
        assert_eq!(
            resolve_meta("ISO-8859-1", false),
            Switch::Encoded(Encoding::Iso88591)
        );
        // e09: HTML has no handler -> xmlStopParser, the document is truncated.
        assert_eq!(resolve_meta("HTML", false), Switch::Stop);
        // e07: UCS-2 has no handler on the WINDOWS judge -> stop. The LINUX
        // judge's iconv resolves it -> a real little-endian encoder over the tail.
        if cfg!(windows) {
            assert_eq!(resolve_meta("UCS-2", false), Switch::Stop);
        } else {
            assert_eq!(
                resolve_meta("UCS-2", false),
                Switch::Encoded(Encoding::Ucs2)
            );
        }
        // e06: Shift-JIS has no handler on the WINDOWS judge -> stop. The LINUX judge's iconv
        // resolves it -> a real encoder over the tail (probed: `88 EA` -> 一).
        if cfg!(windows) {
            assert_eq!(resolve_meta("SHIFT_JIS", false), Switch::Stop);
        } else {
            assert_eq!(
                resolve_meta("SHIFT_JIS", false),
                Switch::Encoded(Encoding::ShiftJis)
            );
        }
        // EUC-JP: no handler on the WINDOWS judge -> stop. The LINUX judge's iconv resolves
        // "EUC-JP"/"euc-jp" (encoding.c:1699-1702) -> the real JIS decoder over the tail; the
        // unhyphenated "EUCJP" arrives through the handler road (iconv accepts it).
        if cfg!(windows) {
            assert_eq!(resolve_meta("EUC-JP", false), Switch::Stop);
            assert_eq!(resolve_meta("euc-jp", false), Switch::Stop);
            assert_eq!(resolve_meta("EUCJP", false), Switch::NoChange);
        } else {
            assert_eq!(
                resolve_meta("EUC-JP", false),
                Switch::Encoded(Encoding::EucJp)
            );
            assert_eq!(
                resolve_meta("eucjp", false),
                Switch::Encoded(Encoding::EucJp)
            );
        }
        // ISO-2022-JP: the same shape. The LINUX judge's iconv resolves the canonical name
        // (encoding.c:1687-1690) and the glibc alias "csiso2022jp" through the handler road; "JIS"
        // is rejected by iconv and stays an unknown encoding on both platforms.
        if cfg!(windows) {
            assert_eq!(resolve_meta("ISO-2022-JP", false), Switch::Stop);
            assert_eq!(resolve_meta("csiso2022jp", false), Switch::NoChange);
            assert_eq!(resolve_meta("JIS", false), Switch::NoChange);
        } else {
            assert_eq!(
                resolve_meta("ISO-2022-JP", false),
                Switch::Encoded(Encoding::Iso2022jp)
            );
            assert_eq!(
                resolve_meta("csiso2022jp", false),
                Switch::Encoded(Encoding::Iso2022jp)
            );
            assert_eq!(resolve_meta("JIS", false), Switch::NoChange);
        }
        // c04/c05/c11/e14/e15: unknown -> nothing installed, regime unchanged.
        // The LINUX judge's iconv resolves the windows-125x pair instead.
        if cfg!(windows) {
            assert_eq!(resolve_meta("windows-1252", false), Switch::NoChange);
            assert_eq!(resolve_meta("windows-1251", false), Switch::NoChange);
        } else {
            assert_eq!(
                resolve_meta("windows-1252", false),
                Switch::Encoded(Encoding::Windows1252)
            );
            assert_eq!(
                resolve_meta("windows-1251", false),
                Switch::Encoded(Encoding::Windows1251)
            );
        }
        assert_eq!(resolve_meta("bogus-8bit", false), Switch::NoChange);
        assert_eq!(resolve_meta("UTF-8AB", false), Switch::NoChange);
        // The handler road's lowercase names (xmlParseCharEncoding -> ERROR ->
        // xmlFindCharEncodingHandler, :3835): "sjis" resolves through the LINUX judge's iconv
        // (probed: 88 EA -> 一) and is an unknown encoding on the WINDOWS judge.
        if cfg!(windows) {
            assert_eq!(resolve_meta("sjis", false), Switch::NoChange);
        } else {
            assert_eq!(
                resolve_meta("sjis", false),
                Switch::Encoded(Encoding::ShiftJis)
            );
        }
        // c03/e08: ISO-8859-2..16 resolve in the judge — and now so do we.
        assert_eq!(
            resolve_meta("ISO-8859-2", false),
            Switch::Encoded(Encoding::Iso8859x(2))
        );
        assert_eq!(
            resolve_meta("iso-latin-2", false),
            Switch::Encoded(Encoding::Iso8859x(2))
        );
        assert_eq!(
            resolve_meta("ISO-8859-16", false),
            Switch::Encoded(Encoding::Iso8859x(16))
        );
        // i06/i07/i08: no table for 12, and the ISO-LATIN / ISO LATIN aliases
        // stop at 2 — those names are unknown encodings, regime unchanged.
        assert_eq!(resolve_meta("ISO-8859-12", false), Switch::NoChange);
        assert_eq!(resolve_meta("ISO-LATIN-5", false), Switch::NoChange);
        assert_eq!(resolve_meta("ISO LATIN 6", false), Switch::NoChange);
        // The leading-blank skip is spaces and TABS only (:3808) — a LF is NOT
        // skipped, and neither is a TRAILING blank.
        assert_eq!(resolve_meta("\nUTF-8", false), Switch::NoChange);
        assert_eq!(resolve_meta(" \t UTF-8", false), Switch::Utf8Raw);
        assert_eq!(resolve_meta("UTF-8 ", false), Switch::NoChange);
        // e11: with an encoder installed NOTHING changes, whatever the name is.
        assert_eq!(resolve_meta("UTF-16LE", true), Switch::NoChange);
        assert_eq!(resolve_meta("UTF-16", true), Switch::NoChange);
        assert_eq!(resolve_meta("ISO-8859-1", true), Switch::NoChange);
        // ... but the no-handler names still STOP on the WINDOWS judge: xmlSwitchEncoding's
        // fallback (parserInternals.c:1155-1170) runs before any encoder check. The LINUX judge's
        // Shift-JIS finds an iconv handler and goes through the early return instead — NoChange via
        // the rule below (probed: the latin-1 tail survives).
        if cfg!(windows) {
            assert_eq!(resolve_meta("SHIFT_JIS", true), Switch::Stop);
        } else {
            assert_eq!(resolve_meta("SHIFT_JIS", true), Switch::NoChange);
        }
        // UCS-2 with an encoder installed: the WINDOWS judge still stops (the
        // Stop fallback runs before any encoder check); the LINUX judge's arm
        // returns Encoded(Ucs2), and the encoder_installed rule turns that into
        // NoChange (parserInternals.c:1212-1228 early return).
        if cfg!(windows) {
            assert_eq!(resolve_meta("ISO-10646-UCS-2", true), Switch::Stop);
        } else {
            assert_eq!(resolve_meta("ISO-10646-UCS-2", true), Switch::NoChange);
        }
        // The handler-road names with an encoder installed: the swap goes
        // through the early return on BOTH judges — nothing observable changes.
        assert_eq!(resolve_meta("sjis", true), Switch::NoChange);
        assert_eq!(resolve_meta("windows-1252", true), Switch::NoChange);
        // The HANDLER road's Stop is NOT — it goes through `xmlSwitchToEncoding` →
        // `xmlSwitchInputEncoding`, whose early test (:1212-1228) returns before the conversion
        // that would fail. Probe b03: a bad byte installed ISO-8859-1, `<meta charset="HTML">`
        // keeps the latin-1 tail and rc stays 0.
        assert_eq!(resolve_meta("HTML", true), Switch::NoChange);
        assert_eq!(resolve_meta("HTML", false), Switch::Stop);
        // The bad-byte road freezes the other handler-table names the same way
        // (b04 UTF-16 → the table road's UTF16LE, b07 ISO-8859-2).
        assert_eq!(resolve_meta("ISO-8859-2", true), Switch::NoChange);
        assert_eq!(resolve_meta("UTF-16BE", true), Switch::NoChange);
    }

    // -- htmlCheckMeta ------------------------------------------------------

    #[test]
    fn meta_encoding_name_walks_the_attributes() {
        // c00: the charset attribute.
        assert_eq!(
            meta_encoding_name(&[att("charset", Some("UTF-8"))]),
            Some("UTF-8")
        );
        // d18: the FIRST charset attribute wins — htmlCheckEncodingDirect set
        // input->encoding, so the second is a no-op.
        assert_eq!(
            meta_encoding_name(&[
                att("charset", Some("ISO-8859-1")),
                att("charset", Some("UTF-8")),
            ]),
            Some("ISO-8859-1")
        );
        // d05/f11: a valueless charset attribute is skipped entirely.
        assert_eq!(meta_encoding_name(&[att("charset", None)]), None);
        assert_eq!(
            meta_encoding_name(&[att("charset", None), att("charset", Some("UTF-8"))]),
            Some("UTF-8")
        );
        // f12: http-equiv without a valueless content -> no route.
        assert_eq!(
            meta_encoding_name(&[
                att("http-equiv", Some("Content-Type")),
                att("content", None),
            ]),
            None
        );
        // d06: http-equiv is NOT "Content-Type" -> the http route never runs,
        // and the charset ATTRIBUTE wins.
        assert_eq!(
            meta_encoding_name(&[
                att("http-equiv", Some("X")),
                att("content", Some("charset=UTF-8")),
                att("charset", Some("ISO-8859-1")),
            ]),
            Some("ISO-8859-1")
        );
        // d07: the charset attribute is processed BEFORE the http-equiv route,
        // so it wins even though the content names ISO-8859-1.
        assert_eq!(
            meta_encoding_name(&[
                att("http-equiv", Some("Content-Type")),
                att("content", Some("text/html; charset=ISO-8859-1")),
                att("charset", Some("UTF-8")),
            ]),
            Some("UTF-8")
        );
        // c15: the http-equiv route.
        assert_eq!(
            meta_encoding_name(&[
                att("http-equiv", Some("Content-Type")),
                att("content", Some("text/html; charset=UTF-8")),
            ]),
            Some("UTF-8")
        );
        // c16: the same with ISO-8859-1 and no space.
        assert_eq!(
            meta_encoding_name(&[
                att("http-equiv", Some("Content-Type")),
                att("content", Some("text/html;charset=ISO-8859-1")),
            ]),
            Some("ISO-8859-1")
        );
        // d19: no charset= in the content -> nothing.
        assert_eq!(
            meta_encoding_name(&[
                att("http-equiv", Some("Content-Type")),
                att("content", Some("text/html")),
            ]),
            None
        );
        // f16: HTTP-EQUIV / CONTENT uppercase, "content-type" lowercase.
        assert_eq!(
            meta_encoding_name(&[
                att("http-equiv", Some("content-type")),
                att("content", Some("text/html; charset=UTF-8")),
            ]),
            Some("UTF-8")
        );
        // d10/d11: a <meta> inside a comment or a script is never a TAG, so
        // htmlCheckMeta is not called for it at all (the builder never sees it).
    }

    #[test]
    fn http_equiv_encoding_is_the_quirky_c_search() {
        // e17: "charset=UTF-8" with no type part.
        assert_eq!(http_equiv_encoding(b"charset=UTF-8"), Some("UTF-8"));
        // e16: a blank right after "charset" restarts the search for "=" at the
        // START of the value (:3888) — the first "=" wins.
        assert_eq!(
            http_equiv_encoding(b"text/html; charset =UTF-8"),
            Some("UTF-8")
        );
        assert_eq!(
            http_equiv_encoding(b"text/html;charset =UTF-8"),
            Some("UTF-8")
        );
        // e18: the name runs to the END of the value.
        assert_eq!(
            http_equiv_encoding(b"text/html; charset=UTF-8 ; x=1"),
            Some("UTF-8 ; x=1")
        );
        // e19: "charset" inside a longer word counts.
        assert_eq!(http_equiv_encoding(b"xcharset=UTF-8"), Some("UTF-8"));
        // d19: no "charset" at all.
        assert_eq!(http_equiv_encoding(b"text/html"), None);
        // "charset" at the very end: the C reads the NUL terminator, which is
        // neither a blank nor '='.
        assert_eq!(http_equiv_encoding(b"text/html; charset"), None);
        // "charset=" with nothing behind it -> an empty name -> CharEnc::None.
        assert_eq!(http_equiv_encoding(b"charset="), Some(""));
        // The blank arm finds no "=" at all.
        assert_eq!(http_equiv_encoding(b"charset x"), None);
    }

    // -- htmlCurrentChar's flow conversion ---------------------------------

    #[test]
    fn resolve_flow_switches_to_latin1_when_nothing_is_guessed() {
        // d20/a11/e00: no HTTP-EQUIV anywhere -> ISO-8859-1 for the rest, and
        // input->encoding stays NULL so a LATER <meta> can still switch (d00).
        let out = resolve_flow(b"\x80 plain text with no markers");
        assert_eq!(out.switch, Switch::Encoded(Encoding::Iso88591));
        assert_eq!(out.input_encoding, None);
    }

    #[test]
    fn resolve_flow_guesses_install_a_handler_except_utf8() {
        // f04: UTF-16LE -> a real encoder, the rest is garbage.
        let out = resolve_flow(b"\x80HTTP-EQUIV CONTENT CHARSET=UTF-16LE CD");
        assert_eq!(out.switch, Switch::Encoded(Encoding::Utf16Le));
        assert_eq!(out.input_encoding.as_deref(), Some("UTF-16LE"));
        // f03/i09: ISO-8859-2 resolves in the judge and installs its table —
        // the tail is re-decoded with it (probe i09: both \xa1 come out as ą).
        let out = resolve_flow(b"\x80HTTP-EQUIV CONTENT CHARSET=ISO-8859-2 CD");
        assert_eq!(out.switch, Switch::Encoded(Encoding::Iso8859x(2)));
        assert_eq!(out.input_encoding.as_deref(), Some("ISO-8859-2"));
        // f02: the handler IS "UTF-8" -> deliberately NOT installed.
        let out = resolve_flow(b"\x80HTTP-EQUIV CONTENT CHARSET=UTF-8 CD");
        assert_eq!(out.switch, Switch::Utf8Raw);
        assert_eq!(out.input_encoding.as_deref(), Some("UTF-8"));
        // f00/f01/d01: a guess with no handler -> charset = UTF8 anyway.
        let out = resolve_flow(b"\x80HTTP-EQUIV CONTENT CHARSET=bogusCD");
        assert_eq!(out.switch, Switch::Utf8Raw);
        assert_eq!(out.input_encoding.as_deref(), Some("bogusCD"));
        // e09's shape: the HTML handler exists but cannot read anything.
        let out = resolve_flow(b"\x80HTTP-EQUIV CONTENT CHARSET=HTML");
        assert_eq!(out.switch, Switch::Stop);
        // Guesses only the LINUX judge's iconv resolves: the WINDOWS judge has
        // no handler -> charset = UTF8 anyway; the LINUX judge installs a real
        // encoder (the `iconv_input_encoding` set, as on the meta road). The
        // guess is stored as `input->encoding` BEFORE the lookup (:446-448),
        // so the lock rides both answers.
        let out = resolve_flow(b"\x80HTTP-EQUIV CONTENT CHARSET=windows-1252 CD");
        assert_eq!(out.input_encoding.as_deref(), Some("windows-1252"));
        if cfg!(windows) {
            assert_eq!(out.switch, Switch::Utf8Raw);
        } else {
            assert_eq!(out.switch, Switch::Encoded(Encoding::Windows1252));
        }
        let out = resolve_flow(b"\x80HTTP-EQUIV CONTENT CHARSET=sjis CD");
        assert_eq!(out.input_encoding.as_deref(), Some("sjis"));
        if cfg!(windows) {
            assert_eq!(out.switch, Switch::Utf8Raw);
        } else {
            assert_eq!(out.switch, Switch::Encoded(Encoding::ShiftJis));
        }
    }

    // -- the FILE road's --encoding hint --------------------------

    #[test]
    fn resolve_file_hint_covers_every_shape() {
        // charset = UTF8, no handler: UTF-8 spellings and the empty hint.
        assert_eq!(resolve_file_hint("UTF-8"), FileHint::CharsetUtf8);
        assert_eq!(resolve_file_hint("utf8"), FileHint::CharsetUtf8);
        assert_eq!(resolve_file_hint(""), FileHint::CharsetUtf8);
        // The "wrong encoding meta" branch: UTF-16/UCS-4 print an error but do not
        // switch, and set charset = UTF8 anyway (probe8 utf16+utf16bom, probe9 P2/P12).
        assert_eq!(resolve_file_hint("UTF-16"), FileHint::CharsetUtf8);
        assert_eq!(resolve_file_hint("UCS-4"), FileHint::CharsetUtf8);
        // A table name with no handler → xmlStopParser → NULL doc → rc 6. UCS-2: WINDOWS stops;
        // LINUX's iconv resolves it → a real little-endian encoder over the whole resource.
        if cfg!(windows) {
            assert_eq!(resolve_file_hint("UCS-2"), FileHint::Stop);
        } else {
            assert_eq!(
                resolve_file_hint("UCS-2"),
                FileHint::Encoded(Encoding::Ucs2)
            );
        }
        // ISO-2022-JP: WINDOWS stops (no iconv → NULL handler → rc 6, probe8); LINUX's iconv
        // resolves it → the real escape-sequence decoder over the whole resource. The glibc alias
        // "csiso2022jp" arrives through the handler road: LINUX resolves it, WINDOWS leaves it
        // unknown (NoSwitch — the sniff then runs and nothing is detected).
        if cfg!(windows) {
            assert_eq!(resolve_file_hint("ISO-2022-JP"), FileHint::Stop);
            assert_eq!(resolve_file_hint("csiso2022jp"), FileHint::NoSwitch);
        } else {
            assert_eq!(
                resolve_file_hint("ISO-2022-JP"),
                FileHint::Encoded(Encoding::Iso2022jp)
            );
            assert_eq!(
                resolve_file_hint("csiso2022jp"),
                FileHint::Encoded(Encoding::Iso2022jp)
            );
        }
        // EUC-JP: WINDOWS stops (no iconv → NULL handler → rc 6); LINUX's iconv resolves it → the
        // real JIS decoder over the whole resource. The unhyphenated "EUCJP" arrives through the
        // handler road: LINUX resolves it, WINDOWS leaves it unknown.
        if cfg!(windows) {
            assert_eq!(resolve_file_hint("EUC-JP"), FileHint::Stop);
            assert_eq!(resolve_file_hint("EUCJP"), FileHint::NoSwitch);
        } else {
            assert_eq!(
                resolve_file_hint("EUC-JP"),
                FileHint::Encoded(Encoding::EucJp)
            );
            assert_eq!(
                resolve_file_hint("EUCJP"),
                FileHint::Encoded(Encoding::EucJp)
            );
        }
        // Shift-JIS: the WINDOWS judge has no iconv → NULL handler → Stop (probe5);
        // the LINUX judge's iconv resolves "SHIFT-JIS"/"SHIFT_JIS"/"Shift_JIS" →
        // a real ShiftJis encoder (probed: the kanji pair 88 EA decodes to 一).
        if cfg!(windows) {
            assert_eq!(resolve_file_hint("SHIFT_JIS"), FileHint::Stop);
        } else {
            assert_eq!(
                resolve_file_hint("SHIFT_JIS"),
                FileHint::Encoded(Encoding::ShiftJis)
            );
        }
        // ISO-8859-1..9 → a real encoder over the whole resource.
        assert_eq!(
            resolve_file_hint("ISO-8859-1"),
            FileHint::Encoded(Encoding::Iso88591)
        );
        assert_eq!(
            resolve_file_hint("iso-latin-2"),
            FileHint::Encoded(Encoding::Iso8859x(2))
        );
        assert_eq!(
            resolve_file_hint("ISO-8859-9"),
            FileHint::Encoded(Encoding::Iso8859x(9))
        );
        // UTF-16LE / UTF-16BE are NOT in the table → the handler fallback installs a
        // REAL encoder (probe5/8), NOT the wrong-encoding branch.
        assert_eq!(
            resolve_file_hint("UTF-16LE"),
            FileHint::Encoded(Encoding::Utf16Le)
        );
        assert_eq!(
            resolve_file_hint("UTF-16BE"),
            FileHint::Encoded(Encoding::Utf16Be)
        );
        // ISO-8859-10..11, 13..16 arrive through the handler table (12 is absent).
        assert_eq!(
            resolve_file_hint("ISO-8859-10"),
            FileHint::Encoded(Encoding::Iso8859x(10))
        );
        assert_eq!(resolve_file_hint("ISO-8859-12"), FileHint::NoSwitch);
        // ASCII/US-ASCII → the Ascii encoder (the driver's prefix road).
        assert_eq!(
            resolve_file_hint("ASCII"),
            FileHint::Encoded(Encoding::Ascii)
        );
        assert_eq!(
            resolve_file_hint("us-ascii"),
            FileHint::Encoded(Encoding::Ascii)
        );
        // The Inputless HTML handler → the parse ends before startDocument (and an
        // EMPTY resource is the exception — see FileHint::Broken).
        assert_eq!(resolve_file_hint("HTML"), FileHint::Broken);
        // A name with no handler → nothing installed, charset stays the default. The LINUX judge's
        // iconv resolves the windows-125x pair and the Shift_JIS set (the `iconv_input_encoding`
        // set) instead — probed on the FILE road: `--encoding sjis` decodes 88 EA to 一.
        if cfg!(windows) {
            assert_eq!(resolve_file_hint("windows-1252"), FileHint::NoSwitch);
            assert_eq!(resolve_file_hint("sjis"), FileHint::NoSwitch);
        } else {
            assert_eq!(
                resolve_file_hint("windows-1252"),
                FileHint::Encoded(Encoding::Windows1252)
            );
            assert_eq!(
                resolve_file_hint("sjis"),
                FileHint::Encoded(Encoding::ShiftJis)
            );
        }
        assert_eq!(resolve_file_hint("BOGUS"), FileHint::NoSwitch);
    }

    #[test]
    fn resolve_file_hint_skips_leading_space_and_tab_only() {
        // probe9 P9/P11: a leading SPACE or TAB is skipped, the name applies.
        assert_eq!(
            resolve_file_hint("  ISO-8859-1"),
            FileHint::Encoded(Encoding::Iso88591)
        );
        assert_eq!(
            resolve_file_hint("\tISO-8859-1"),
            FileHint::Encoded(Encoding::Iso88591)
        );
        // A LEADING LF is NOT skipped (:3808 — SPACE and TAB only), so it is an
        // unknown encoding (the same rule resolve_meta follows).
        assert_eq!(resolve_file_hint("\nUTF-8"), FileHint::NoSwitch);
        // A TRAILING blank is kept, so "UTF-8 " resolves to nothing.
        assert_eq!(resolve_file_hint("UTF-8 "), FileHint::NoSwitch);
    }

    // -- the STDIN road's --encoding hint ------------------------

    #[test]
    fn resolve_stdin_hint_uses_the_handler_table_not_the_charset_names() {
        // UCS-2: htmlDoRead only acts when a handler exists (HTMLparser.c:6932). The WINDOWS judge
        // has no iconv → no handler → silently ignored (probe1 G-ucs2: plain latin-1, rc 0). The
        // LINUX judge's iconv resolves "UCS-2"/"UCS2" in any casing (probed through the XML road —
        // the same xmlFindCharEncodingHandler call) → a real little-endian encoder over the whole
        // resource. "ucs_2" and the full canonical "ISO-10646-UCS-2" are rejected by glibc on BOTH
        // platforms.
        if cfg!(windows) {
            assert_eq!(resolve_stdin_hint("UCS-2"), StdinHint::Ignored);
        } else {
            assert_eq!(
                resolve_stdin_hint("UCS-2"),
                StdinHint::Encoded(Encoding::Ucs2)
            );
            assert_eq!(
                resolve_stdin_hint("ucs2"),
                StdinHint::Encoded(Encoding::Ucs2)
            );
        }
        for name in ["ucs_2", "ISO-10646-UCS-2"] {
            assert_eq!(resolve_stdin_hint(name), StdinHint::Ignored, "{name}");
        }
        // Shift-JIS: the WINDOWS judge has no iconv → no handler → ignored (probe1
        // G-shiftjis: plain latin-1, rc 0); the LINUX judge's iconv resolves it →
        // a real ShiftJis encoder over the whole resource.
        if cfg!(windows) {
            assert_eq!(resolve_stdin_hint("SHIFT_JIS"), StdinHint::Ignored);
        } else {
            assert_eq!(
                resolve_stdin_hint("SHIFT_JIS"),
                StdinHint::Encoded(Encoding::ShiftJis)
            );
        }
        // ISO-2022-JP: the WINDOWS judge has no iconv → no handler → ignored (probed: plain
        // pass-through, rc 0); the LINUX judge's iconv resolves the canonical name and the glibc
        // aliases → a real Iso2022jp encoder over the whole resource. "JIS"/"CSJIS" are rejected by
        // iconv, and "iso-2022-jp-2" is known on Linux only.
        if cfg!(windows) {
            for name in ["ISO-2022-JP", "iso-2022-jp", "csiso2022jp", "ISO2022JP"] {
                assert_eq!(resolve_stdin_hint(name), StdinHint::Ignored, "{name}");
            }
        } else {
            for name in ["ISO-2022-JP", "iso-2022-jp", "csiso2022jp", "ISO2022JP"] {
                assert_eq!(
                    resolve_stdin_hint(name),
                    StdinHint::Encoded(Encoding::Iso2022jp),
                    "{name}"
                );
            }
        }
        for name in ["JIS", "CSJIS"] {
            assert_eq!(resolve_stdin_hint(name), StdinHint::Ignored, "{name}");
        }
        let second = resolve_stdin_hint("iso-2022-jp-2");
        assert_eq!(second == StdinHint::Ignored, cfg!(windows));
        // EUC-JP: the WINDOWS judge has no iconv → no handler → ignored (plain
        // latin-1); the LINUX judge's iconv resolves it → a real EucJp encoder
        // over the whole resource.
        if cfg!(windows) {
            assert_eq!(resolve_stdin_hint("EUC-JP"), StdinHint::Ignored);
        } else {
            assert_eq!(
                resolve_stdin_hint("EUC-JP"),
                StdinHint::Encoded(Encoding::EucJp)
            );
        }
        // The FILE road's CharsetUtf8 shapes are the IDENTITY handler here —
        // UTF-8 installs UTF8ToUTF8 (probe1 D-utf8-identity: the raw 0xE9 byte).
        assert_eq!(resolve_stdin_hint("UTF-8"), StdinHint::Identity);
        assert_eq!(resolve_stdin_hint("utf8"), StdinHint::Identity);
        assert_eq!(
            resolve_stdin_hint("UTF-16"),
            StdinHint::Encoded(Encoding::Utf16Le)
        );
        let ucs4 = resolve_stdin_hint("UCS-4");
        assert_eq!(ucs4 == StdinHint::Ignored, cfg!(windows));
        // A real encoder, as on the FILE road (probe2 a-utf16le-meta).
        assert_eq!(
            resolve_stdin_hint("ISO-8859-1"),
            StdinHint::Encoded(Encoding::Iso88591)
        );
        assert_eq!(
            resolve_stdin_hint("iso-latin-2"),
            StdinHint::Encoded(Encoding::Iso8859x(2))
        );
        assert_eq!(
            resolve_stdin_hint("UTF-16BE"),
            StdinHint::Encoded(Encoding::Utf16Be)
        );
        assert_eq!(
            resolve_stdin_hint("ISO-8859-15"),
            StdinHint::Encoded(Encoding::Iso8859x(15))
        );
        assert_eq!(
            resolve_stdin_hint("ASCII"),
            StdinHint::Encoded(Encoding::Ascii)
        );
        // The Inputless HTML handler → every read fails (probe1 E-html: rc 6).
        assert_eq!(resolve_stdin_hint("HTML"), StdinHint::Broken);
        // No handler at all → NOTHING happens, not even the lock (probe1/f-*:
        // the judge keeps the mid-parse switch alive).
        assert_eq!(resolve_stdin_hint(""), StdinHint::Ignored);
        // windows-1252: no handler on the Windows judge (ignored), a real encoder
        // on the Linux judge's iconv.
        if cfg!(windows) {
            assert_eq!(resolve_stdin_hint("windows-1252"), StdinHint::Ignored);
        } else {
            assert_eq!(
                resolve_stdin_hint("windows-1252"),
                StdinHint::Encoded(Encoding::Windows1252)
            );
        }
        assert_eq!(resolve_stdin_hint("BOGUS"), StdinHint::Ignored);
        assert_eq!(resolve_stdin_hint("ISO-8859-12"), StdinHint::Ignored);
        // There is NO leading-blank skip on this road (:3808 belongs to
        // htmlCheckEncodingDirect, which htmlDoRead never calls).
        assert_eq!(resolve_stdin_hint(" ISO-8859-1"), StdinHint::Ignored);
        assert_eq!(resolve_stdin_hint("UTF-8 "), StdinHint::Ignored);
    }
}
