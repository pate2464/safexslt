//! Tests: raw bytes.

use super::*;

// ------------------------------------------------------------------
// The output-buffer transcoding (xsltutils.c:1782-1801).
// ------------------------------------------------------------------

#[test]
fn transcode_output_without_an_encoding_is_identity() {
    let bytes = b"<out>\xd0\x9f</out>";
    assert_eq!(transcode_output(bytes, None), bytes);
    // Probe p9: an EMPTY encoding name resolves to no handler.
    assert_eq!(transcode_output(bytes, Some("")), bytes);
}

#[test]
fn transcode_output_skips_the_utf8_dummy_encoder() {
    // xsltutils.c:1793-1798: "UTF-8" and "UTF8" case-insensitively.
    // Probes p3/p4/p5: the bytes go out as UTF-8 unchanged.
    let bytes = b"<out>\xd0\x9f</out>";
    assert_eq!(transcode_output(bytes, Some("UTF-8")), bytes);
    assert_eq!(transcode_output(bytes, Some("utf-8")), bytes);
    assert_eq!(transcode_output(bytes, Some("utf8")), bytes);
    // Probe q11: "UTF-8 " (trailing space) is not a UTF-8 name, but it
    // resolves to no handler either, so the bytes still pass through.
    assert_eq!(transcode_output(bytes, Some("UTF-8 ")), bytes);
}

#[test]
fn transcode_output_unknown_name_passes_through() {
    // Probe p8: "bogus-encoding" -> plain UTF-8, no error.
    let bytes = b"<out>\xd0\x9f</out>";
    assert_eq!(transcode_output(bytes, Some("bogus-encoding")), bytes);
}

#[test]
fn transcode_output_eucjp_transcodes_on_both_platforms() {
    // Both judges transcode the EUC-JP name (probed; the C1 controls are the
    // one platform split, pinned in the encoder's tests), so both platforms
    // resolve it; `euc_jp` resolves to nothing on the judge's iconv (probed)
    // and passes through.
    let utf8 = "<out>A\u{4E28}</out>".as_bytes(); // 丸 in UTF-8: E4 B8 A8
    let expected = b"<out>A\x8F\xB0\xA9</out>"; // X 0212: 8F B0 A9
    assert_eq!(transcode_output(utf8, Some("EUC-JP")), expected);
    assert_eq!(transcode_output(utf8, Some("eucjp")), expected);
    assert_eq!(transcode_output(utf8, Some("euc_jp")), utf8);
}

#[test]
fn transcode_output_ebcdic_cp_it_follows_the_platform() {
    // EBCDIC-CP-IT: the Linux judge's iconv resolves the name — glibc's IBM280
    // charmap declares `% alias EBCDIC-CP-IT` — and transcodes the buffer. The
    // Windows build carries no such iconv module, so its oracle answers plain
    // text and we pass through there too (measured on both oracles).
    let utf8 = b"<out>AB</out>\n";
    let out = transcode_output(utf8, Some("EBCDIC-CP-IT"));
    if cfg!(windows) {
        assert_eq!(out, utf8);
    } else {
        assert_eq!(
            out,
            [
                0x4c, 0x96, 0xa4, 0xa3, 0x6e, 0xc1, 0xc2, 0x4c, 0x61, 0x96, 0xa4, 0xa3, 0x6e, 0x25
            ]
        );
    }
    // The name resolves case-insensitively on both sides.
    assert_eq!(transcode_output(utf8, Some("ebcdic-cp-it")), out);
}

#[test]
fn transcode_output_ms932_follows_the_platform() {
    // ms932: the Linux judge's iconv resolves the name through glibc's
    // CP932-family charmap and transcodes the buffer (probed: ぁ→829F,
    // ゑ→82EF — the JIS X 0208 characters agree with the Shift_JIS table).
    // The Windows build carries no iconv module and its oracle answers plain
    // text, so we pass through there too (measured on both oracles).
    let utf8 = "<out>\u{3041}\u{3091}</out>\n".as_bytes();
    let out = transcode_output(utf8, Some("ms932"));
    if cfg!(windows) {
        assert_eq!(out, utf8);
    } else {
        assert_eq!(out, b"<out>\x82\x9F\x82\xEF</out>\n");
    }
    // The name resolves case-insensitively on both sides (the judge tries the
    // name and then its uppercase form, encoding.c:1776-1810).
    assert_eq!(transcode_output(utf8, Some("MS932")), out);
    // The unhandled-by-the-table characters still go out as decimal char refs
    // on Linux — U+4E02 is not in the Shift_JIS table.
    let unmapped = "<out>\u{4E02}</out>\n".as_bytes();
    let out = transcode_output(unmapped, Some("ms932"));
    if cfg!(windows) {
        assert_eq!(out, unmapped);
    } else {
        assert_eq!(out, b"<out>&#19970;</out>\n");
    }
}

#[test]
fn transcode_output_cp932_maps_extensions_on_both_platforms() {
    // cp932 resolves on BOTH platforms (the Windows oracle's iconv knows it),
    // so the CP932 extension characters map there too: ①→8740, ②→8741, ～→8160.
    let utf8 = "<out>\u{2460}\u{2461}\u{FF5E}</out>\n".as_bytes();
    let out = transcode_output(utf8, Some("cp932"));
    assert_eq!(out, b"<out>\x87\x40\x87\x41\x81\x60</out>\n");
    // The name resolves case-insensitively on both sides.
    assert_eq!(transcode_output(utf8, Some("CP932")), out);
    // U+2014 is platform-split: Windows char-refs it, the Linux judge maps 815C.
    let em = "<out>\u{2014}</out>\n".as_bytes();
    let out = transcode_output(em, Some("cp932"));
    if cfg!(windows) {
        assert_eq!(out, b"<out>&#8212;</out>\n");
    } else {
        assert_eq!(out, b"<out>\x81\x5C</out>\n");
    }
}

#[test]
fn transcode_output_windows31j_follows_the_platform() {
    // windows-31j: the Linux judge's iconv resolves it and transcodes through
    // the CP932-family charmap (①→8740, probed). The Windows build has no iconv
    // module and its oracle answers plain text, so we pass through there too.
    let utf8 = "<out>\u{2460}</out>\n".as_bytes();
    let out = transcode_output(utf8, Some("windows-31j"));
    if cfg!(windows) {
        assert_eq!(out, utf8);
    } else {
        assert_eq!(out, b"<out>\x87\x40</out>\n");
    }
    assert_eq!(transcode_output(utf8, Some("Windows-31J")), out);
}

#[test]
fn transcode_output_applies_to_the_whole_buffer() {
    // Probe p1: the declaration's ASCII survives, the Cyrillic becomes
    // cp1251 — the converter sits under the whole buffer, not the text.
    let doc = parse(b"<out/>").unwrap();
    let opts = SaveOptions {
        encoding: Some("windows-1251".to_string()),
        ..Default::default()
    };
    let utf8 = serialize_document(&doc, &opts);
    let out = transcode_output(&utf8, opts.encoding.as_deref());
    assert_eq!(
        String::from_utf8(out).unwrap(),
        "<?xml version=\"1.0\" encoding=\"windows-1251\"?>\n<out/>\n"
    );
    // Probe p2: "Windows-1251" resolves the same handler as "windows-1251"
    // (the declaration keeps the name's own case; see the assertion above).
    assert_eq!(
        transcode_output("\u{041F}".as_bytes(), Some("Windows-1251")),
        [0xCF]
    );
}

#[test]
fn transcode_output_char_refs_unencodable_characters() {
    // Probe p6: us-ascii + "Пр" -> decimal char refs.
    let utf8 = "<out>\u{041F}\u{0440}</out>".as_bytes();
    let out = transcode_output(utf8, Some("us-ascii"));
    assert_eq!(String::from_utf8(out).unwrap(), "<out>&#1055;&#1088;</out>");
    // Probe p15: the DOCTYPE's quoted id is transcoded too — é is not in
    // windows-1251, so it becomes a char ref inside the ASCII markup.
    let utf8 = "<!DOCTYPE out SYSTEM \"caf\u{00E9}.dtd\">\n".as_bytes();
    let out = transcode_output(utf8, Some("windows-1251"));
    assert_eq!(
        String::from_utf8(out).unwrap(),
        "<!DOCTYPE out SYSTEM \"caf&#233;.dtd\">\n"
    );
}

#[test]
fn transcode_output_utf16_bom() {
    // Probe q1/q2: "UTF-16" and "UTF16" write FF FE first.
    let utf8 = "<out/>\n".as_bytes();
    let out = transcode_output(utf8, Some("UTF-16"));
    assert_eq!(&out[..2], &[0xFF, 0xFE]);
    assert_eq!(&out[2..6], &[b'<', 0, b'o', 0]);
    let out = transcode_output(utf8, Some("UTF16"));
    assert_eq!(&out[..2], &[0xFF, 0xFE]);
    // Probe p11/q3: UTF-16LE / UTF-16BE carry NO BOM.
    let out = transcode_output(utf8, Some("UTF-16LE"));
    assert_eq!(&out[..4], &[b'<', 0, b'o', 0]);
    let out = transcode_output(utf8, Some("UTF-16BE"));
    assert_eq!(&out[..4], &[0, b'<', 0, b'o']);
}

#[test]
fn text_dump_is_raw_and_has_no_trailing_newline() {
    // xmlOutputBufferWriteString does NOT escape (:1623) and the branch
    // never writes "\n" — not even when the source text has newlines.
    assert_eq!(t(b"<r>a &amp; b &lt; c</r>"), "a & b < c");
    assert_eq!(t(b"<r>\nx\n</r>"), "\nx\n");
}

#[test]
fn noenc_text_writes_raw() {
    // probes P5+P18+P6: marked (xmlStringTextNoenc) text is written
    // RAW by the serializer — no escaping of `&`, `<`, `>` — and a CR stays
    // a literal CR (no `&#13;`), while adjacent UNmarked text is still
    // escaped (the markers never merge across each other, tree.rs).
    let mut doc = Document::new();
    let root = doc.new_element(doc.root(), "root");
    doc.push_text(root, "a&b"); // plain -> escaped
    doc.push_text_marked(root, "<c>\rd", true); // marked -> raw
    let out = serialize_document(&doc, &SaveOptions::default());
    let expected = b"<?xml version=\"1.0\"?>\n<root>a&amp;b<c>\rd</root>\n";
    assert_eq!(out, expected);
}

// ------------------------------------------------------------------
// The doc->encoding gate on attribute non-ASCII escaping. Probes A1-A14.
// ------------------------------------------------------------------

#[test]
fn attr_nonascii_raw_when_encoding_set() {
    // Probe A2: encoding="UTF-8" → the bytes go out raw (no hex refs).
    let mut doc = Document::new();
    let root = doc.new_element(doc.root(), "root");
    doc.set_attribute(root, "a", "caf\u{00E9}");
    let opts = SaveOptions {
        encoding: Some("UTF-8".to_string()),
        ..Default::default()
    };
    let out = serialize_document(&doc, &opts);
    assert!(out.ends_with(b"<root a=\"caf\xc3\xa9\"/>\n"));
}

#[test]
fn attr_nonascii_raw_with_empty_or_unknown_encoding() {
    // Probe A4: encoding="" — libxslt xmlStrdup's it into res->encoding,
    // so the gate holds (raw). Probe A5: an unknown name also sets
    // doc->encoding (raw bytes, no handler to transcode them).
    for name in ["", "bogus-encoding"] {
        let mut doc = Document::new();
        let root = doc.new_element(doc.root(), "root");
        doc.set_attribute(root, "a", "caf\u{00E9}");
        let opts = SaveOptions {
            encoding: Some(name.to_string()),
            ..Default::default()
        };
        let out = serialize_document(&doc, &opts);
        assert!(out.ends_with(b"<root a=\"caf\xc3\xa9\"/>\n"));
    }
}

#[test]
fn attr_ascii_escapes_survive_raw_mode() {
    // Probe A11: only the non-ASCII arm is gated — `&` still becomes
    // `&amp;` and \n/\r/\t still become refs when the bytes pass raw.
    let mut doc = Document::new();
    let root = doc.new_element(doc.root(), "root");
    doc.set_attribute(root, "a", "x&y\u{00E9}\nz");
    let opts = SaveOptions {
        encoding: Some("UTF-8".to_string()),
        ..Default::default()
    };
    let out = serialize_document(&doc, &opts);
    assert!(out.ends_with(b"<root a=\"x&amp;y\xc3\xa9&#10;z\"/>\n"));
}

#[test]
fn attr_raw_then_transcoded_to_the_target_encoding() {
    // Probes A6/A8/A9: the raw bytes meet the transcode — us-ascii
    // char-refs é, cp1251 CANNOT hold it either (0xE9 there is й) so it
    // char-refs too, ISO-8859-1 emits the 0xE9 byte.
    let mut doc = Document::new();
    let root = doc.new_element(doc.root(), "root");
    doc.set_attribute(root, "a", "caf\u{00E9}");
    for (enc, expect) in [
        ("us-ascii", b"caf&#233;".to_vec()),
        ("windows-1251", b"caf&#233;".to_vec()),
        ("ISO-8859-1", b"caf\xe9".to_vec()),
    ] {
        let opts = SaveOptions {
            encoding: Some(enc.to_string()),
            ..Default::default()
        };
        let utf8 = serialize_document(&doc, &opts);
        let out = transcode_output(&utf8, opts.encoding.as_deref());
        let mut tail = b"<root a=\"".to_vec();
        tail.extend_from_slice(&expect);
        tail.extend_from_slice(b"\"/>\n");
        assert!(out.ends_with(&tail));
    }
}

#[test]
fn attr_raw_multibyte_passthrough() {
    // Probe A7's shape without transcoding: 3-byte CJK and 4-byte emoji
    // pass through verbatim when the encoding is set (the hex-ref arm —
    // including its IS_CHAR checks — never runs).
    let mut doc = Document::new();
    let root = doc.new_element(doc.root(), "root");
    doc.set_attribute(root, "a", "\u{4E2D}\u{1F600}");
    let opts = SaveOptions {
        encoding: Some("UTF-8".to_string()),
        ..Default::default()
    };
    let out = serialize_document(&doc, &opts);
    assert!(out.ends_with(b"<root a=\"\xe4\xb8\xad\xf0\x9f\x98\x80\"/>\n"));
}

#[test]
fn html_text_encoding() {
    // D1: `<`, `>`, `&` in text → entities; `"` raw.
    assert_eq!(
        hf(&parse(b"<doc><p>a &amp; b &lt; c &gt; d</p></doc>").unwrap()),
        "<doc><p>a &amp; b &lt; c &gt; d</p></doc>\n"
    );
    // D2/D3: script/style parents → RAW text (no escaping).
    assert_eq!(
        hf(&parse(b"<doc><script>if (a&lt;b &amp;&amp; c&gt;d)</script></doc>").unwrap()),
        "<doc><script>if (a<b && c>d)</script></doc>\n"
    );
    // D4: non-ASCII raw UTF-8 (html).
    assert_eq!(
        hf(&parse("<doc><p>café</p></doc>".as_bytes()).unwrap()),
        "<doc><p>café</p></doc>\n"
    );
    // D5: 0x7F raw; G5: CR raw (html).
    assert_eq!(
        hf(&parse(b"<doc><p>a&#127;b</p></doc>").unwrap()),
        "<doc><p>a\x7fb</p></doc>\n"
    );
    assert_eq!(
        hf(&parse(b"<doc><p>a&#13;b</p></doc>").unwrap()),
        "<doc><p>a\rb</p></doc>\n"
    );
    // G1: `&{…}` in TEXT (attr=0) → `&` always escaped.
    assert_eq!(
        hf(&parse(b"<doc><p>x&amp;{y}z</p></doc>").unwrap()),
        "<doc><p>x&amp;{y}z</p></doc>\n"
    );
}

#[test]
fn html_disable_output_escaping_is_raw() {
    // G4: disable-output-escaping marks text noenc → written RAW under html.
    let mut doc = Document::new();
    let p = doc.new_element(doc.root(), "p");
    doc.push_text_marked(p, "a<b>&c", true);
    assert_eq!(hf(&doc), "<p>a<b>&c</p>\n");
}

#[test]
fn html_cdata_node_is_raw_and_not_text() {
    // a CDATA node (HTML_PRESERVE_NODE = XML_CDATA_SECTION_NODE,
    // HTMLtree.c:901-905) is NOT XML_TEXT_NODE for the html dump — its
    // content goes RAW (no escaping), and the newline rules treat it as
    // "not text" like a comment.
    let mut doc = Document::new();
    let p = doc.new_element(doc.root(), "p");
    doc.push_text_result(p, "a<b>&c", false, true, false);
    assert_eq!(hf(&doc), "<p>a<b>&c</p>\n");
    // A cdata FIRST child counts as "not text" → the newline after the open
    // tag fires (block element, >1 child, name not 'p…').
    let mut doc2 = Document::new();
    let div = doc2.new_element(doc2.root(), "div");
    doc2.push_text_result(div, "x", false, true, false);
    doc2.new_element(div, "span");
    assert_eq!(hf(&doc2), "<div>\nx<span></span>\n</div>\n");
}

#[test]
fn html_attr_entity_encoding() {
    // E7/U-amp: `&` in an attribute → `&amp;` (both URI and non-URI paths).
    assert_eq!(
        hf(&parse(b"<doc><a href=\"x&amp;y\">z</a></doc>").unwrap()),
        "<doc><a href=\"x&amp;y\">z</a></doc>\n"
    );
    assert_eq!(
        hf(&parse(b"<doc><a title=\"x&amp;y\">z</a></doc>").unwrap()),
        "<doc><a title=\"x&amp;y\">z</a></doc>\n"
    );
    // U-lt: `<` → `&lt;` (entity-encode runs BEFORE the URI escape).
    assert_eq!(
        hf(&parse(b"<doc><a href=\"x&lt;y\">z</a></doc>").unwrap()),
        "<doc><a href=\"x&lt;y\">z</a></doc>\n"
    );
    // V-ampbrace/G3: `&{…}` raw when a `}` follows; `&{` without `}` → `&amp;{`.
    assert_eq!(
        hf(&parse(b"<doc><a href=\"x&amp;{y}\">z</a></doc>").unwrap()),
        "<doc><a href=\"x&{y}\">z</a></doc>\n"
    );
    assert_eq!(
        hf(&parse(b"<doc><a href=\"x&amp;{y\">z</a></doc>").unwrap()),
        "<doc><a href=\"x&amp;{y\">z</a></doc>\n"
    );
    // G2: SSI `<!--…-->` in an attribute value stays raw.
    assert_eq!(
        hf(&parse(b"<doc><a href=\"a&lt;!--#incl--&gt;b\">z</a></doc>").unwrap()),
        "<doc><a href=\"a<!--#incl-->b\">z</a></doc>\n"
    );
}

#[test]
fn meta_encoding_html_is_refused() {
    // B7: "html" is not a real encoding → return -1, no meta anywhere.
    // (No body sibling here → html/head each have ONE child → flat dump;
    // probe B7's newlines come from its body.)
    assert_eq!(
        meta_dump(b"<html><head><title>x</title></head></html>", "html"),
        "<html><head><title>x</title></head></html>\n"
    );
    assert_eq!(
        meta_dump(b"<html><head><title>x</title></head></html>", "HTML"),
        "<html><head><title>x</title></head></html>\n"
    );
}

#[test]
fn xhtml_meta_charset_follows_the_output_encoding() {
    // `ctxt->encoding` is the encoding STRING verbatim (p70-p72): the
    // default is "UTF-8", an empty name gives `charset=""`.
    let doc = parse(b"<html xmlns=\"http://www.w3.org/1999/xhtml\"><head><title/></head></html>")
        .unwrap();
    assert!(xenc(&doc, "UTF-8").contains("charset=UTF-8\" />"));
    assert!(xenc(&doc, "").contains("charset=\" />"));
    assert!(xenc(&doc, "bogus-enc").contains("charset=bogus-enc\" />"));
    // The injected meta is NOT transcoded — it is plain buffer text.
    assert!(xenc(&doc, "ISO-8859-1").contains("charset=ISO-8859-1\" />"));
}

// ------------------------------------------------------------------
// The identity road's raw bytes ride as wtf-8 markers.
// ------------------------------------------------------------------

#[test]
fn collapse_raw_markers_restores_the_identity_road_bytes() {
    // One marker in the middle of a buffer.
    let mut buf = format!("caf{}!", raw_marker(0xE9)).into_bytes();
    collapse_raw_markers(&mut buf);
    assert_eq!(buf, b"caf\xe9!");
    // The whole range 0x80..0xFF, side by side, each marker 5 bytes.
    let mut buf = Vec::new();
    for b in 0x80u8..=0xFF {
        buf.extend_from_slice(raw_marker(b).as_bytes());
    }
    collapse_raw_markers(&mut buf);
    assert_eq!(buf, (0x80u8..=0xFF).collect::<Vec<u8>>());
    // NOT a marker: the prefix followed by a byte that is not a C2/C3 lead,
    // and a truncated tail, both survive untouched.
    let mut buf = b"\xF4\x8F\xBF\xBE\xC3\xA9\xF4\x8F\xBF\xBE\xC3".to_vec();
    collapse_raw_markers(&mut buf);
    // "é" (C3 A9) after a bare prefix DOES collapse — that is the design:
    // U+10FFFE is a noncharacter, so the pair is always a marker.
    assert_eq!(buf, b"\xE9\xF4\x8F\xBF\xBE\xC3");
    let mut buf = b"a\xF4\x8F\xBF\xBE\xF4\x8F\xBF\xBE\x42".to_vec();
    collapse_raw_markers(&mut buf);
    assert_eq!(buf, b"a\xF4\x8F\xBF\xBE\xF4\x8F\xBF\xBE\x42");
    // An empty buffer.
    let mut buf = Vec::new();
    collapse_raw_markers(&mut buf);
    assert!(buf.is_empty());
}

#[test]
fn markers_to_chars_is_the_attribute_value_form() {
    // htmlParseHTMLAttribute re-encodes every char (HTMLparser.c:2832-2857),
    // so the raw byte becomes its own code point in an attribute value.
    assert_eq!(
        markers_to_chars(&format!("caf{}", raw_marker(0xE9))),
        "caf\u{E9}"
    );
    assert_eq!(
        markers_to_chars(&format!("{}{}", raw_marker(0x80), raw_marker(0xFF))),
        "\u{80}\u{FF}"
    );
    // A string with no marker is returned unchanged (the fast path).
    assert_eq!(markers_to_chars("caf\u{E9}"), "caf\u{E9}");
    assert_eq!(markers_to_chars(""), "");
    // A stray prefix (never produced by the reader) stays.
    let stray = "\u{10FFFE}x".to_string();
    assert_eq!(markers_to_chars(&stray), stray);
}

// ------------------------------------------------------------------
// The lone low surrogate's bytes ride as KEEP markers.
// ------------------------------------------------------------------

/// The keep pair collapses like the identity road's — the ONLY difference is
/// the prefix ([`raw_marker_keep`] uses `U+10FFFD`), and [`collapse_raw_markers`]
/// takes both.
#[test]
fn keep_markers_collapse_to_the_same_bytes() {
    let mut buf = format!(
        "x{}{}{}y",
        raw_marker_keep(0xED),
        raw_marker_keep(0xB0),
        raw_marker_keep(0x80)
    )
    .into_bytes();
    collapse_raw_markers(&mut buf);
    assert_eq!(buf, b"x\xED\xB0\x80y");
    // The whole range, both prefixes side by side.
    let mut buf = Vec::new();
    for b in 0x80u8..=0xFF {
        buf.extend_from_slice(raw_marker(b).as_bytes());
        buf.extend_from_slice(raw_marker_keep(b).as_bytes());
    }
    collapse_raw_markers(&mut buf);
    let mut want = Vec::new();
    for b in 0x80u8..=0xFF {
        want.push(b);
        want.push(b);
    }
    assert_eq!(buf, want);
    // A bare KEEP prefix with no byte after it stays.
    let mut buf = "\u{10FFFD}x".to_string().into_bytes();
    collapse_raw_markers(&mut buf);
    assert_eq!(buf, "\u{10FFFD}x".as_bytes());
}

/// The attribute site DEMOTES the identity road's marker ([`markers_to_chars`])
/// and leaves the KEEP pair alone — that is what tells the two provenances
/// apart: U+DC00 re-encodes to the very bytes it arrived as.
#[test]
fn markers_to_chars_leaves_the_keep_pairs_alone() {
    let keep = format!(
        "x{}{}{}y",
        raw_marker_keep(0xED),
        raw_marker_keep(0xB0),
        raw_marker_keep(0x80)
    );
    assert_eq!(markers_to_chars(&keep), keep);
    // Mixed: the identity road's byte demotes, the keep pair does not.
    let mixed = format!("{}{}", raw_marker(0xE9), raw_marker_keep(0xED));
    assert_eq!(
        markers_to_chars(&mixed),
        format!("\u{E9}{}", raw_marker_keep(0xED))
    );
}

/// The text/comment/PI/script buffers drop the pairs (the C's IS_CHAR gate).
#[test]
fn strip_keep_markers_drops_the_bytes_the_text_roads_never_copy() {
    assert_eq!(strip_keep_markers("ab"), None); // the fast path: no marker
    assert_eq!(
        strip_keep_markers(&format!("a{}b", raw_marker_keep(0xED))),
        Some("ab".to_string())
    );
    // A DEMOTE marker is not the text road's business — it stays.
    let demote = format!("a{}b", raw_marker(0xE9));
    assert_eq!(strip_keep_markers(&demote), None);
    // A stray prefix survives.
    assert_eq!(
        strip_keep_markers("\u{10FFFD}x").as_deref(),
        Some("\u{10FFFD}x")
    );
}

/// The builder's start-tag dump loop asks "did the C's `NEXT`
/// land on a byte the reader could not decode?", and the marker prefixes are
/// the only thing the reader puts there.
#[test]
fn is_marker_prefix_tells_the_two_provenances_apart() {
    assert!(is_marker_prefix(raw_marker(0xE9).chars().next().unwrap()));
    assert!(is_marker_prefix(
        raw_marker_keep(0xED).chars().next().unwrap()
    ));
    // The byte half of a pair is NOT a prefix, and neither is any ordinary
    // char — a document carries no noncharacter of its own on purpose.
    assert!(!is_marker_prefix('\u{E9}'));
    assert!(!is_marker_prefix('a'));
    assert!(!is_marker_prefix('\u{10FFFC}'));
    assert!(!is_marker_prefix('\u{10FFFF}'));
}
