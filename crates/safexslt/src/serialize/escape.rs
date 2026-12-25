//! Escaping of text and attribute values (xmlsave.c, entities.c).

use super::*;

/// `xmlEscapeContent` (xmlIO.c:3406): `<` `>` `&` → entities, `\r` →
/// `&#13;`. `\n`, `\t` and non-ASCII pass through (UTF-8). The C loop stops
/// at the NUL terminator; parsed strings never contain one, but the break is
/// faithful.
pub(super) fn escape_text(s: &str, out: &mut Vec<u8>) {
    for &c in s.as_bytes() {
        match c {
            0 => break,
            b'<' => push(out, "&lt;"),
            b'>' => push(out, "&gt;"),
            b'&' => push(out, "&amp;"),
            b'\r' => push(out, "&#13;"),
            _ => out.push(c),
        }
    }
}

/// `xmlBufAttrSerializeTxtContent` (2.11.9 xmlsave.c:1978). ASCII: `\n` →
/// `&#10;`, `\r` → `&#13;`, `\t` → `&#9;`, `"` `<` `>` `&` → entities.
///
/// Bytes >= 0x80 are gated on `doc->encoding` (2.11.9 :2029-2030, identical
/// gate in third_party 2.16.0 xmlsave.c:2145): the hex-ref arm runs ONLY when
/// `doc == NULL || doc->encoding == NULL`. libxslt sets the result document's
/// encoding from `xsl:output/@encoding` (transform.c:5996-5998 — `xmlStrdup`,
/// so an EMPTY name counts as set), so with an encoding set the bytes go out
/// RAW UTF-8 and the buffer-level transcoding ([`transcode_output`])
/// encodes them afterwards (probes A2-A5: UTF-8/empty/bogus names all raw;
/// probe A6: us-ascii + é → `caf&#233;` — the transcode's decimal ref).
///
/// With no encoding (the gate holds): decode the UTF-8 sequence exactly as the
/// C code does (including its `cur[1] != 0` guards and the `*cur < 0xC0` lone-
/// continuation-byte case); a valid IS_CHAR code point becomes an UPPERCASE
/// unpadded hex char ref; a malformed sequence or non-IS_CHAR point becomes
/// per-byte hex refs (xmlsave.c:2068-2075 — the raw byte, then advance one,
/// so each continuation byte becomes its own hex ref).
///
/// Answers what libxml2 complains about while it does that.
pub(super) fn escape_attr(s: &str, out: &mut Vec<u8>, raw: bool) -> Vec<&'static str> {
    let mut complaints = Vec::new();
    // A keep-marker pair stands for ONE byte of the C's tree. The C decodes the BYTES, which can make a
    // character of such a byte and its neighbours, so the pairs go first.
    let unmarked;
    let b = if s.contains(super::KEEP_PREFIX) {
        unmarked = without_keep_markers(s.as_bytes());
        &unmarked[..]
    } else {
        s.as_bytes()
    };
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c == 0 {
            break; // C string terminator
        }
        if c < 0x80 {
            match c {
                b'\n' => push(out, "&#10;"),
                b'\r' => push(out, "&#13;"),
                b'\t' => push(out, "&#9;"),
                b'"' => push(out, "&quot;"),
                b'<' => push(out, "&lt;"),
                b'>' => push(out, "&gt;"),
                b'&' => push(out, "&amp;"),
                _ => out.push(c),
            }
            i += 1;
            continue;
        }
        if raw {
            // The C condition is false for every byte when doc->encoding is
            // set — the whole arm (and its `cur[1]` guards) is skipped and the
            // byte falls through to `else { cur++; }` verbatim.
            out.push(c);
            i += 1;
            continue;
        }
        // (*cur >= 0x80) && (cur[1] != 0): a missing next byte reads the NUL
        // terminator → false → raw pass-through (xmlsave.c:2029-2030).
        // Unreachable for valid UTF-8 (a trailing lead byte is invalid), but
        // modelled faithfully.
        if b.get(i + 1).copied().unwrap_or(0) == 0 {
            out.push(c);
            i += 1;
            continue;
        }
        let mut val: u32 = 0;
        let mut l: usize = 1;
        if c < 0xC0 {
            // Lone continuation byte (invalid UTF-8): hex ref of the raw
            // byte, advance one (xmlsave.c:2039-2045).
            complaints.push("string is not in UTF-8");
            write_hex_char_ref(out, u32::from(c));
            i += 1;
            continue;
        } else if c < 0xE0 {
            val = (u32::from(c & 0x1F) << 6) | u32::from(b[i + 1] & 0x3F);
            l = 2;
        } else if c < 0xF0 && b.get(i + 2).copied().unwrap_or(0) != 0 {
            val = (u32::from(c & 0x0F) << 12)
                | (u32::from(b[i + 1] & 0x3F) << 6)
                | u32::from(b[i + 2] & 0x3F);
            l = 3;
        } else if c < 0xF8
            && b.get(i + 2).copied().unwrap_or(0) != 0
            && b.get(i + 3).copied().unwrap_or(0) != 0
        {
            val = (u32::from(c & 0x07) << 18)
                | (u32::from(b[i + 1] & 0x3F) << 12)
                | (u32::from(b[i + 2] & 0x3F) << 6)
                | u32::from(b[i + 3] & 0x3F);
            l = 4;
        }
        if l == 1 || !is_char(val) {
            // Malformed sequence or non-IS_CHAR code point: hex ref of the
            // RAW byte, advance one (xmlsave.c:2068-2075).
            complaints.push("invalid character value");
            write_hex_char_ref(out, u32::from(c));
            i += 1;
        } else {
            write_hex_char_ref(out, val);
            i += l;
        }
    }
    complaints
}

/// `xmlSerializeHexCharRef` (xmlsave.c:109): `&#x` + UPPERCASE hex digits,
/// no zero padding, + `;` (probe: `&#xE9;`).
pub(super) fn write_hex_char_ref(out: &mut Vec<u8>, val: u32) {
    push(out, "&#x");
    push(out, &format!("{:X}", val));
    out.push(b';');
}
