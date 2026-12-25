//! Output encodings, and bytes that must reach the output unchanged although Rust strings cannot hold them.

use super::*;

/// Transcode a finished UTF-8 result into `xsl:output/@encoding`.
///
/// libxslt picks the output buffer's encoder in `xsltSaveResultToFile` and its
/// siblings (xsltutils.c:1782-1801): with no encoding it passes NULL, and
/// otherwise it asks `xmlFindCharEncodingHandler` for one — EXCEPT when the name
/// is case-insensitively `UTF-8` or `UTF8` ("Don't use UTF-8 dummy encoder").
/// A NULL handler means the bytes go out untouched, which is why an unknown or
/// empty encoding name yields plain UTF-8 rather than an error.
/// The declaration's `encoding=` attribute is written as-is either way
/// (xsltutils.c:1671-1684), so `Windows-1251` keeps its case while the bytes
/// become cp1251.
///
/// The transcoding itself is [`decode::transcode`]: characters the target
/// cannot represent become DECIMAL character references, not errors (probes
/// p6/p17: `us-ascii` + U+041F → `&#1055;`), and it covers the whole buffer —
/// declaration, doctype ids, attributes and text alike.
///
/// Applied to the bytes a save path produced, AFTER the fact: both
/// [`serialize_document`] and [`serialize_text`] keep producing UTF-8 and this
/// is the only place that changes the encoding. An empty result is zero bytes
/// and needs no transcoding.
pub fn transcode_output(bytes: &[u8], encoding: Option<&str>) -> Vec<u8> {
    let Some(name) = encoding else {
        return bytes.to_vec();
    };
    if name.eq_ignore_ascii_case("UTF-8") || name.eq_ignore_ascii_case("UTF8") {
        return bytes.to_vec();
    }
    // The CP932 family (cp932/ms932/windows-31j): the judges' CP932 charmap is
    // the Shift_JIS table plus extension characters, which `transcode_cp932`
    // carries. `cp932` resolves on BOTH platforms (the Windows oracle's iconv
    // knows it); `ms932`/`windows-31j` resolve only on Linux, where glibc's
    // iconv accepts them — the Windows build has no iconv module and its oracle
    // answers plain text for those two, so [`cp932_family`] leaves them out
    // there and they fall through to the no-handler passthrough.
    if cp932_family(name) {
        return decode::transcode_cp932(bytes);
    }
    let Some((enc, bom)) = decode::output_handler(name) else {
        return bytes.to_vec();
    };
    let mut out = decode::transcode(enc, bytes);
    if bom {
        let mut with_bom = Vec::with_capacity(out.len() + 2);
        with_bom.extend_from_slice(&[0xFF, 0xFE]);
        with_bom.extend_from_slice(&out);
        out = with_bom;
    }
    out
}

/// Is `name` one of the CP932-family output encodings this platform resolves?
///
/// `cp932` is resolved on both platforms — the Windows oracle (its iconv)
/// knows it. `ms932` and `windows-31j` resolve only on Linux, where glibc's
/// iconv accepts them (probed: both transcode the whole buffer and map the
/// CP932 extension characters); the Windows build carries no iconv module and
/// its oracle answers plain text for those two, so they are NOT in the family
/// there. Case-insensitive, like the C's name lookup (encoding.c:1776-1810).
fn cp932_family(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    if lower == "cp932" {
        return true;
    }
    cfg!(not(windows)) && (lower == "ms932" || lower == "windows-31j")
}

/// [`transcode_output`] for a file that a stylesheet writes, where it matters that the output failed: `None`. That only
/// happens with the few charsets that have no way to write a character reference.
pub(crate) fn transcode_file(bytes: &[u8], encoding: Option<&str>) -> Option<Vec<u8>> {
    if let Some((decode::Encoding::Bytes(at), _)) = encoding.and_then(decode::output_handler) {
        return crate::parse::byte_sets::transcode(at, std::str::from_utf8(bytes).ok()?);
    }
    Some(transcode_output(bytes, encoding))
}

/// The marker of one raw byte: the NONCHARACTER `U+10FFFE`
/// followed by the byte's own code point (`U+0080..U+00FF`, i.e. the UTF-8 pair
/// `C2 80..C2 BF` / `C3 80..C3 BF`) — seven bytes in all.
///
/// `--html --encoding UTF-8` on STDIN installs `UTF8ToUTF8`, a NO-OP COPY
/// (encoding.c:358-384), so the reader runs over the resource's RAW bytes and
/// `htmlCurrentChar` hands back the offending byte verbatim once an encoder IS
/// installed (HTMLparser.c:567-571, `*len = 1`), and `COPY_BUF`'s `l == 1` arm
/// (HTMLparser.c:330-332) copies that RAW byte into the text buffer. A Rust
/// `String` cannot hold it: the classic wtf-8 range U+DC80..U+DCFF is no use
/// either because every code point of it is a SURROGATE and `char` cannot hold
/// one, and U+FFFE is out because the tree builder drops every non-IS_CHAR char
/// (HTMLparser.c:3199). So the reader rides each byte as this two-character
/// marker (builder.rs `identity_text`) — both halves ARE IS_CHAR, so the builder
/// keeps them — and [`collapse_raw_markers`] puts the byte back on the way out.
/// The pair lives here so it cannot drift apart.
///
/// The prefix is a NONCHARACTER: no document carries one on purpose, so a marker
/// in the buffer always came from the identity road and the collapse cannot touch
/// anything else.
pub(crate) fn raw_marker(b: u8) -> String {
    let mut s = String::with_capacity(7);
    s.push(MARKER_PREFIX);
    // U+0080..U+00FF is always a valid char; the bytes reach it 1:1.
    s.push(char::from_u32(u32::from(b)).unwrap_or(char::REPLACEMENT_CHARACTER));
    s
}

/// The prefix of the KEEP marker: `U+10FFFD`, the noncharacter
/// just below [`MARKER_PREFIX`].
///
/// A [`raw_marker`] pair DEMOTES at an attribute site ([`markers_to_chars`]) because
/// `htmlParseHTMLAttribute` re-encodes the byte's code point. The INVALID UTF-8 a lone low
/// surrogate produces (`ED B0 80` .. `ED BF BF`, encoding.c:558-566) must NOT demote:
/// `htmlCurrentChar` hands `htmlParseHTMLAttribute` the code point U+DC00 itself
/// (HTMLparser.c:519-521 raises the error and STILL returns `val`), and the `c < 0x10000` arm
/// writes the very same three bytes, so the C's attribute value holds them raw and the serializer
/// writes them verbatim (probed: `A[x\xed\xb0\x80y]`). A SECOND prefix is what tells the two
/// provenances apart — [`markers_to_chars`] only walks [`MARKER_PREFIX`], so a keep pair passes
/// through an attribute untouched and [`collapse_raw_markers`] still puts the byte back.
pub(crate) fn raw_marker_keep(b: u8) -> String {
    let mut s = String::with_capacity(7);
    s.push(KEEP_PREFIX);
    s.push(char::from_u32(u32::from(b)).unwrap_or(char::REPLACEMENT_CHARACTER));
    s
}

/// `pub(crate)` so the builder's two 1000-byte flush loops can tell a pair's two
/// halves apart and keep them out of `nbchar` (builder.rs
/// [`crate::parse::html::builder::HtmlCtx::pair_byte_at_cursor`]).
pub(crate) const KEEP_PREFIX: char = KEEP_MARKER_PREFIX;

/// Is `c` one of the TWO marker prefixes ([`MARKER_PREFIX`] or [`KEEP_PREFIX`])?
///
/// The builder's start-tag dump loop has to ask "did the C's
/// `NEXT` land on a byte the reader could not decode?". [`raw_marker`] and
/// [`raw_marker_keep`] are the only things the reader puts there, so the prefix
/// IS the answer.
pub(crate) fn is_marker_prefix(c: char) -> bool {
    c == MARKER_PREFIX || c == KEEP_PREFIX
}

/// Strip every keep-marker pair from `s` — the parser's
/// text/comment/PI/script buffers, where the C's IS_CHAR gate never copies
/// U+DC00..U+DFFF (HTMLparser.c:3199-3204 / :3538-3541). `None` when `s` holds
/// no marker, so the common road costs one membership scan and no allocation.
pub(crate) fn strip_keep_markers(s: &str) -> Option<String> {
    if !s.contains(KEEP_PREFIX) {
        return None;
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find(KEEP_PREFIX) {
        out.push_str(&rest[..i]);
        let after = &rest[i + KEEP_PREFIX.len_utf8()..];
        match after.chars().next() {
            Some(c) if (0x80..=0xFF).contains(&(c as u32)) => {
                rest = &after[c.len_utf8()..];
            }
            // A stray prefix (never produced) stays.
            _ => {
                out.push(KEEP_PREFIX);
                rest = after;
            }
        }
    }
    out.push_str(rest);
    Some(out)
}

/// The ATTRIBUTE-VALUE form of a marker pair.
///
/// `htmlParseHTMLAttribute` (HTMLparser.c:2832-2857) RE-ENCODES every char it
/// reads: `c = CUR_CHAR(l)` and then the `c < 0x80` / `< 0x800` / `< 0x10000`
/// chain writes the code point's own UTF-8. So the raw byte a TEXT node keeps
/// verbatim (COPY_BUF's `l == 1` arm) becomes U+0080+b inside an attribute value
/// — probe8: `title="caf\xe9"` answers `caf\xc3\xa9` through value-of and dumps
/// as `title="caf&#xE9;"`. A string with no marker is returned as it is.
pub(crate) fn markers_to_chars(s: &str) -> String {
    if !s.contains(MARKER_PREFIX) {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find(MARKER_PREFIX) {
        out.push_str(&rest[..i]);
        let after = &rest[i + MARKER_PREFIX.len_utf8()..];
        // Only the pair demotes: a stray prefix (never produced) stays.
        match after.chars().next() {
            Some(c) if (0x80..=0xFF).contains(&(c as u32)) => {
                out.push(c);
                rest = &after[c.len_utf8()..];
            }
            _ => {
                out.push(MARKER_PREFIX);
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// Put the identity road's raw bytes back.
///
/// Every save path ends with a UTF-8 buffer that may hold markers
/// ([`raw_marker`]); the judge's tree holds the RAW byte and writes it verbatim,
/// so the markers collapse back to their single byte here — BEFORE
/// [`transcode_output`], which is where a non-UTF-8 `xsl:output/@encoding` meets
/// them.
///
/// A buffer with no `0xF4` at all (the common case) is returned untouched after
/// one membership scan; `F4 8F BF BE`/`F4 8F BF BD` + a `C2/C3` continuation
/// pair is the only shape that collapses — the two prefixes of [`raw_marker`]
/// and [`raw_marker_keep`].
pub(crate) fn collapse_raw_markers(out: &mut Vec<u8>) {
    if !out.contains(&0xF4) {
        return;
    }
    let mut read = 0;
    let mut write = 0;
    while read < out.len() {
        match marker_at(out, read) {
            Some(byte) => {
                out[write] = byte;
                write += 1;
                read += 6;
            }
            None => {
                out[write] = out[read];
                write += 1;
                read += 1;
            }
        }
    }
    out.truncate(write);
}

/// The raw byte a marker pair at `i` stands for, or `None` when the six bytes
/// there are not one. `U+10FFFE` ([`raw_marker`]) and `U+10FFFD`
/// ([`raw_marker_keep`]) share the shape; only the prefix differs.
pub(super) fn marker_at(b: &[u8], i: usize) -> Option<u8> {
    if i + 6 > b.len()
        || b[i..i + 3] != [0xF4, 0x8F, 0xBF]
        || !matches!(b[i + 3], 0xBE | 0xBD)
        || !matches!(b[i + 4], 0xC2 | 0xC3)
        || b[i + 5] & 0xC0 != 0x80
    {
        return None;
    }
    Some(((b[i + 4] & 0x03) << 6) | (b[i + 5] & 0x3F))
}

/// `b` with the byte itself for each [`raw_marker_keep`] pair, for the attribute escaper. A
/// [`raw_marker`] pair has already been demoted to a char by [`markers_to_chars`] before it gets there.
pub(super) fn without_keep_markers(b: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let keep = b[i..].starts_with(&[0xF4, 0x8F, 0xBF, 0xBD]);
        match marker_at(b, i).filter(|_| keep) {
            Some(byte) => {
                out.push(byte);
                i += 6;
            }
            None => {
                out.push(b[i]);
                i += 1;
            }
        }
    }
    out
}
