//! Tests: input.

use super::*;

#[test]
fn pi_the_guard_is_two_bytes() {
    // Not a PI: nothing happens, no error, the cursor does not move.
    for input in ["", "<", "<!", "<x", "?", "?>"] {
        let mut ctx = HtmlCtx::with_input(input);
        ctx.parse_pi();
        assert!(!ctx.fatal, "{input}");
        assert_eq!(ctx.pos, 0, "{input}");
        assert!(ctx.doc.children(ctx.doc.root()).is_empty(), "{input}");
    }
}

#[test]
fn pubid_bytes_match_the_c_table() {
    // xmlIsPubidChar_tab (chvalid.c:27), decoded by our probes: 84 entries — LF, CR and `
    // !#$%'()*+,-./0-9:;=?@A-Z_a-z`.
    const ALLOWED: &str =
        " !#$%'()*+,-./0123456789:;=?@ABCDEFGHIJKLMNOPQRSTUVWXYZ_abcdefghijklmnopqrstuvwxyz";
    for b in 0u8..=0x7F {
        let c = char::from(b);
        let want = ALLOWED.contains(c) || matches!(b, 0x0A | 0x0D);
        assert_eq!(is_pubid_byte(b), want, "byte {b:#04x}");
    }
    assert!(!is_pubid_byte(0x09)); // no TAB
    assert!(!is_pubid_byte(0x80)); // nothing above 0x7F
    // IS_CHAR_CH (chvalid.h:108) is the opposite: tab, LF, CR and >= 0x20.
    assert!(is_char_byte(0x80));
    assert!(!is_char_byte(0x0B));
}

// -- the FILE road's --encoding hint --------------------------

#[test]
fn hint_ascii_takes_the_prefix_road() {
    // Pure ASCII: the conversion is the identity, so the hint road matches the
    // sniff road exactly (probe11 F).
    assert_eq!(
        dump_hint(b"<p>caf</p>\n", "ASCII"),
        dump_bytes(b"<p>caf</p>\n")
    );
    // The FIRST byte is >= 0x80: the first grow fails before startDocument,
    // myDoc stays NULL → Err (probe9 P1, judge rc 6).
    assert!(matches!(
        html_parse_bytes(b"\xe9<p>x</p>\n", Some("ASCII"), HintRoad::File),
        Err(Error::Xml(_))
    ));
    // A converted PREFIX but a high byte later: startDocument fires, but the
    // first htmlCurrentChar grows, fails and halts, so the parse reads NOTHING
    // → the empty document (probe9 P10 / probe11 G, judge rc 0, no output).
    let doc = html_parse_bytes(b"AB\xe9\n", Some("ASCII"), HintRoad::File).expect("empty document");
    assert!(doc.children(doc.root()).is_empty());
    // A meta-tagged prefix behaves the same (probe11 G).
    let doc = html_parse_bytes(
        b"<meta charset=\"UTF-16\">\xe9<p>x</p>\n",
        Some("ASCII"),
        HintRoad::File,
    )
    .expect("empty document");
    assert!(doc.children(doc.root()).is_empty());
}

#[test]
fn hint_latin1_decodes_the_whole_resource_with_no_bom_skip() {
    // ISO-8859-1 → a real encoder over the WHOLE resource. The buffer was empty
    // at switch time, so NO BOM is skipped: a leading EF BB BF is the TEXT ï»¿
    // wrapped in an implied <p> (probe11 H / probe6). The sniff road WOULD strip
    // the BOM, so the two roads differ here.
    assert_ne!(
        dump_hint(b"\xef\xbb\xbf<p>caf\xe9</p>\n", "ISO-8859-1"),
        dump_bytes(b"\xef\xbb\xbf<p>caf\xe9</p>\n")
    );
    // The hint road keeps the BOM as text; é decodes latin-1. The trailing LF is
    // a text node of its own (probe11 H: judge `<p>ï»¿</p>\n<p>café</p>\n`).
    assert_eq!(
        dump_hint(b"\xef\xbb\xbf<p>caf\xe9</p>\n", "ISO-8859-1"),
        "<html><body><p>T[ï»¿]</p><p>T[café]</p>T[\n]</body></html>"
    );
    // Without a BOM the hint road matches the sniff road (both latin-1).
    assert_eq!(
        dump_hint(b"<p>caf\xe9</p>\n", "ISO-8859-1"),
        dump_bytes(b"<p>caf\xe9</p>\n")
    );
}

#[test]
fn hint_utf16_strips_a_leading_bom_via_the_sniff() {
    // The utf16 HINT installs a real encoder and decodes the WHOLE resource
    // (no BOM skipped at switch time), so a leading FF FE becomes U+FEFF that
    // the document-start sniff — which still runs, on the DECODED buffer — then
    // strips (probe11 C: clean café, no U+FEFF).
    let mut bytes = b"\xFF\xFE".to_vec();
    bytes.extend(u16("<p>caf</p>\n", true));
    assert_eq!(
        dump_doc(&html_parse_bytes(&bytes, Some("UTF-16LE"), HintRoad::File).expect("decodes"),),
        dump_bytes(b"<p>caf</p>\n")
    );
    // Without the BOM the utf16le hint decodes the raw bytes as utf-16 (probe5).
    let mut plain = u16("<p>x</p>\n", true);
    plain.extend_from_slice(b"\xe9");
    assert!(html_parse_bytes(&plain, Some("UTF-16LE"), HintRoad::File).is_ok());
}

// -- the STDIN road's --encoding hint -------------------------

#[test]
fn stdin_unknown_hint_is_exactly_the_sniff_road() {
    // htmlDoRead acts only when a handler exists (HTMLparser.c:6932): an
    // unknown name installs NOTHING and leaves `input->encoding` NULL, so the
    // mid-parse switch machinery stays alive. probe1 C-*/G-*, probe2 f-*.
    let plain = b"<p>\xe9</p>\n";
    assert_eq!(dump_stdin(plain, "BOGUS"), dump_bytes(plain));
    assert_eq!(dump_stdin(plain, ""), dump_bytes(plain));
    // There is no leading-blank skip on this road (:3808 belongs to
    // htmlCheckEncodingDirect, which htmlDoRead never reaches): the FILE road
    // applies " ISO-8859-1" and keeps the BOM as text, this road ignores it
    // and the sniff strips the BOM.
    let bom = b"\xef\xbb\xbf<p>x</p>\n";
    assert_eq!(dump_stdin(bom, " ISO-8859-1"), dump_bytes(bom));
    assert_ne!(
        dump_stdin(bom, " ISO-8859-1"),
        dump_hint(bom, " ISO-8859-1")
    );
    // windows-1252 is a name the WINDOWS judge carries no handler for (no
    // iconv), so there the hint is ignored and the sniff road runs; the LINUX
    // judge's iconv resolves it, so this "unknown hint" shape is Windows-only
    // and the resolved behaviour is pinned by the handler-table test.
    if cfg!(windows) {
        assert_eq!(dump_stdin(plain, "windows-1252"), dump_bytes(plain));
        // The FILE road LOCKS the switch for the same name (FileHint::NoSwitch),
        // so the two roads disagree exactly here — probe2 f-unknown-meta-latin2
        // shows the judge following the SNIFF road (Ą, not ¡).
        let meta =
            b"<html><head><meta charset=\"ISO-8859-2\"></head><body><p>\xa1</p></body></html>";
        assert_eq!(dump_stdin(meta, "windows-1252"), dump_bytes(meta));
        assert_ne!(
            dump_stdin(meta, "windows-1252"),
            dump_hint(meta, "windows-1252")
        );
        // A flow guess behind an unknown hint is alive too (probe1 C-unknown-flow).
        let flow = b"<p>\xe9HTTP-EQUIV CONTENT CHARSET=ISO-8859-2 TAIL</p>\n";
        assert_eq!(dump_stdin(flow, "windows-1252"), dump_bytes(flow));
    }
}

#[test]
fn stdin_table_names_match_the_file_road() {
    // For a name that resolves to a REAL encoder on both roads the two roads
    // are the same: the buffer is empty at switch time either way, so no BOM
    // is skipped and the whole resource is decoded in one pass.
    for hint in [
        "ISO-8859-1",
        "ISO-LATIN-2",
        "ISO-8859-15",
        "UTF-16LE",
        "UTF-16BE",
        "ASCII",
    ] {
        assert_eq!(
            dump_stdin(b"<p>caf\xe9</p>\n", hint),
            dump_hint(b"<p>caf\xe9</p>\n", hint),
            "{hint}"
        );
    }
    // probe1 H-latin1-bom / probe2 A-latin2: the BOM is TEXT (no skip at
    // switch time) and 0xa1 uses the charset's own table. NOT for ASCII — its
    // first byte is >= 0x80, so that road fails before startDocument.
    for hint in ["ISO-8859-1", "ISO-LATIN-2", "UTF-16LE"] {
        assert_eq!(
            dump_stdin(b"\xef\xbb\xbf<p>x</p>\n", hint),
            dump_hint(b"\xef\xbb\xbf<p>x</p>\n", hint),
            "{hint}"
        );
    }
    // probe2 A-latin2: 0xa1 is Ą (U+0104) in ISO-8859-2, ¡ (U+00A1) in
    // ISO-8859-1 — the table really is the hint's, not the sniff's.
    assert!(dump_stdin(b"<p>\xa1</p>", "ISO-8859-2").contains('\u{104}'));
    assert!(dump_stdin(b"<p>\xa1</p>", "ISO-8859-1").contains('\u{00a1}'));
    assert_ne!(
        dump_stdin(b"<p>\xa1</p>", "ISO-8859-2"),
        dump_bytes(b"<p>\xa1</p>")
    );
    // The UTF-16 BOM is stripped by the sniff on the DECODED buffer
    // (probe1 B-utf16le-bom: a clean café, no U+FEFF).
    let mut bytes = b"\xFF\xFE".to_vec();
    bytes.extend(u16("<p>caf\u{e9}</p>\n", true));
    let dumped = dump_stdin(&bytes, "UTF-16LE");
    assert!(dumped.contains("caf\u{e9}"), "{dumped}");
    assert!(!dumped.contains('\u{feff}'), "{dumped}");
    // Without the BOM the same hint decodes the raw bytes as utf-16.
    let mut plain = u16("<p>x</p>\n", true);
    plain.extend_from_slice(b"\xe9");
    assert!(html_parse_bytes(&plain, Some("UTF-16LE"), HintRoad::Stdin).is_ok());
    // probe2 c-utf16le-odd: an odd stream drops its trailing pending byte.
    assert_eq!(
        dump_stdin(b"<p>x\xe9\x00</p", "UTF-16LE"),
        dump_hint(b"<p>x\xe9\x00</p", "UTF-16LE")
    );
}

#[test]
fn stdin_names_the_file_road_stops_on_are_ignored() {
    // UCS-2 / ISO-2022-JP have NO handler in the WINDOWS judge's build, so
    // htmlDoRead installs nothing at all (probe1 G-ucs2: rc 0, plain latin-1)
    // while the FILE road's xmlStopParser gives rc 6. The LINUX judge has
    // iconv: UCS-2, Shift-JIS, EUC-JP and ISO-2022-JP resolve through
    // xmlFindCharEncodingHandler, so the STDIN road installs a REAL encoder
    // there (and the FILE road decodes too).
    let plain = b"<p>\xe9</p>\n";
    if cfg!(windows) {
        assert!(html_parse_bytes(plain, Some("UCS-2"), HintRoad::File).is_err());
    } else {
        assert!(html_parse_bytes(plain, Some("UCS-2"), HintRoad::File).is_ok());
    }
    assert!(html_parse_bytes(plain, Some("UCS-2"), HintRoad::Stdin).is_ok());
    if cfg!(windows) {
        // No iconv: the name is ignored, plain latin-1 (probe1 G-ucs2).
        assert_eq!(dump_stdin(plain, "UCS-2"), dump_bytes(plain));
    } else {
        // iconv resolves: the units of `plain` (0x703C, 0xE93E, 0x2F3C, 0x3E70)
        // are valid BMP, so the road decodes and the dump differs from latin-1.
        assert_ne!(dump_stdin(plain, "UCS-2"), dump_bytes(plain));
        // A valid little-endian stream decodes whole (café).
        assert!(dump_stdin(&u16("<p>caf\u{e9}</p>\n", true), "UCS-2").contains("caf\u{e9}"));
    }
    if cfg!(windows) {
        // No iconv: SHIFT_JIS reaches no handler on STDIN either → ignored,
        // plain latin-1 (probe1 G-shiftjis). EUC-JP: the same, ignored.
        assert_eq!(dump_stdin(plain, "SHIFT_JIS"), dump_bytes(plain));
        assert_eq!(dump_stdin(plain, "EUC-JP"), dump_bytes(plain));
    } else {
        // iconv resolves: the lone 0xE9 is a lead byte whose trail `<` is invalid. The text before it is too
        // short to go on with, so the document stays empty.
        let read = |bytes: &[u8]| html_parse_bytes(bytes, Some("SHIFT_JIS"), HintRoad::Stdin);
        let doc = read(plain).unwrap();
        assert!(doc.children(doc.root()).is_empty());
        // With nothing before the wrong byte there is no document.
        assert!(read(b"\xe9<p>cd\n").is_err());
        // A valid ShiftJis stream decodes whole (the kanji pair 88 EA → 一).
        assert!(dump_stdin(b"<p>\x88\xea</p>\n", "SHIFT_JIS").contains('\u{4e00}'));
        // EUC-JP: same split. The lone 0xE9 is a lead byte whose trail is `<`,
        // so the read fails at an EARLY offset → the EMPTY regime (rootless
        // tree, stdout b''). A valid stream decodes whole (A4 A1 → ぁ).
        let doc = html_parse_bytes(plain, Some("EUC-JP"), HintRoad::Stdin).expect("empty regime");
        assert!(doc.children(doc.root()).is_empty());
        assert!(dump_stdin(b"<p>\xa4\xa1</p>\n", "EUC-JP").contains('\u{3041}'));
    }
    // The Inputless HTML handler DOES resolve here, so every read fails.
    assert!(matches!(
        html_parse_bytes(plain, Some("HTML"), HintRoad::Stdin),
        Err(Error::Xml(_))
    ));
    // ... except for an EMPTY resource, where the handler is never reached
    // (probe4/probe5 "empty": the judge exits 0 on both roads).
    let empty = html_parse_bytes(b"", Some("HTML"), HintRoad::Stdin).expect("empty parses");
    assert!(empty.children(empty.root()).is_empty());
    // The FILE road's xmlStopParser shapes have NO such exemption: they run at
    // context creation, before the first read.
    if cfg!(windows) {
        assert!(html_parse_bytes(b"", Some("UCS-2"), HintRoad::File).is_err());
    } else {
        // The empty resource decodes to nothing, so the parse succeeds.
        assert!(html_parse_bytes(b"", Some("UCS-2"), HintRoad::File).is_ok());
    }
    assert!(html_parse_bytes(b"", Some("HTML"), HintRoad::File).is_ok());
}

#[test]
fn stdin_ascii_takes_the_same_prefix_road() {
    // Pure ASCII: the conversion is the identity.
    assert_eq!(
        dump_stdin(b"<p>ABC</p>\n", "ASCII"),
        dump_bytes(b"<p>ABC</p>\n")
    );
    // The FIRST byte is >= 0x80: the first grow fails before startDocument.
    assert!(matches!(
        html_parse_bytes(b"\xe9<p>x</p>\n", Some("ASCII"), HintRoad::Stdin),
        Err(Error::Xml(_))
    ));
    // A high byte later: the parse reads NOTHING (probe1 F-ascii-later,
    // probe2 b-ascii-1000 — the judge emits no result at all).
    let doc =
        html_parse_bytes(b"AB\xe9\n", Some("ASCII"), HintRoad::Stdin).expect("empty document");
    assert!(doc.children(doc.root()).is_empty());
}

#[test]
fn strip_leading_feff_only_touches_utf16_with_a_bom() {
    use decode::Encoding;
    assert_eq!(
        strip_leading_feff("\u{FEFF}abc".to_string(), Encoding::Utf16Le),
        "abc"
    );
    assert_eq!(
        strip_leading_feff("\u{FEFF}abc".to_string(), Encoding::Utf16Be),
        "abc"
    );
    // No leading U+FEFF → unchanged.
    assert_eq!(
        strip_leading_feff("abc".to_string(), Encoding::Utf16Le),
        "abc"
    );
    // A non-utf16 encoding never strips (latin-1 turns EF BB BF into ï»¿ TEXT).
    assert_eq!(
        strip_leading_feff("\u{FEFF}abc".to_string(), Encoding::Iso88591),
        "\u{FEFF}abc"
    );
}

#[test]
fn sniff_table_the_four_byte_shapes() {
    use decode::{CharEncoding, detect_char_encoding};
    let hits: &[(&[u8], CharEncoding)] = &[
        (b"\x00\x00\x00\x3C", CharEncoding::Ucs4Be),
        (b"\x3C\x00\x00\x00", CharEncoding::Ucs4Le),
        (b"\x00\x00\x3C\x00", CharEncoding::Ucs4_2143),
        (b"\x00\x3C\x00\x00", CharEncoding::Ucs4_3412),
        (b"\x4C\x6F\xA7\x94", CharEncoding::Ebcdic),
        (b"\x3C\x3F\x78\x6D", CharEncoding::Utf8), // '<?xm'
        (b"\x3C\x00\x3F\x00", CharEncoding::Utf16Le),
        (b"\x00\x3C\x00\x3F", CharEncoding::Utf16Be),
    ];
    for (bytes, want) in hits {
        assert_eq!(detect_char_encoding(bytes), Some(*want), "{bytes:?}");
    }
    // A plain ASCII document sniffs as NOTHING.
    assert_eq!(detect_char_encoding(b"<html><body>"), None);
    // The BOM shapes and the length ladder.
    assert_eq!(
        detect_char_encoding(b"\xEF\xBB\xBFx"),
        Some(CharEncoding::Utf8)
    );
    assert_eq!(
        detect_char_encoding(b"\xFE\xFFxx"),
        Some(CharEncoding::Utf16Be)
    );
    assert_eq!(
        detect_char_encoding(b"\xFF\xFExx"),
        Some(CharEncoding::Utf16Le)
    );
    assert_eq!(detect_char_encoding(b"\xFF"), None);
    assert_eq!(detect_char_encoding(b""), None);
    // A UCS-4 BOM is read as UTF-16LE by the TWO-byte rule.
    assert_eq!(
        detect_char_encoding(b"\xFF\xFE\x00\x00"),
        Some(CharEncoding::Utf16Le)
    );
}

#[test]
fn sniff_labels_and_handlers() {
    use decode::CharEncoding;
    assert_eq!(CharEncoding::Utf8.label(), "UTF-8");
    assert_eq!(CharEncoding::Utf16Le.label(), "UTF-16");
    assert_eq!(CharEncoding::Utf16Be.label(), "UTF-16");
    assert_eq!(CharEncoding::Ucs4Be.label(), "ISO-10646-UCS-4");
    assert_eq!(CharEncoding::Ucs4_3412.label(), "ISO-10646-UCS-4");
    assert_eq!(CharEncoding::Ebcdic.label(), "EBCDIC");
    assert_eq!(
        CharEncoding::Utf8.decode_with(b""),
        Some(decode::Encoding::Utf8)
    );
    assert_eq!(
        CharEncoding::Utf16Le.decode_with(b""),
        Some(decode::Encoding::Utf16Le)
    );
    assert_eq!(
        CharEncoding::Utf16Be.decode_with(b""),
        Some(decode::Encoding::Utf16Be)
    );
    assert_eq!(CharEncoding::Ucs4Le.decode_with(b""), None);
    // The iconv of Linux reads EBCDIC.
    let ebcdic = CharEncoding::Ebcdic.decode_with(b"");
    assert_eq!(ebcdic.is_some(), !cfg!(windows));
}

#[test]
fn bom_sniffing_decodes_the_resource() {
    // a00/a01/a02/a03: the same tree from ASCII, a UTF-8 BOM, a UTF-16LE BOM
    // and a UTF-16BE BOM.
    let plain = b"<html><body><p>x</p></body></html>\n";
    let want = "<html><body><p>T[x]</p></body></html>";
    assert_eq!(dump_bytes(plain), want);
    assert_eq!(
        dump_bytes(&[b"\xEF\xBB\xBF".as_slice(), plain].concat()),
        want
    );
    assert_eq!(
        dump_bytes(
            &[
                b"\xFF\xFE".as_slice(),
                &u16(std::str::from_utf8(plain).unwrap(), true)
            ]
            .concat()
        ),
        want
    );
    assert_eq!(
        dump_bytes(
            &[
                b"\xFE\xFF".as_slice(),
                &u16(std::str::from_utf8(plain).unwrap(), false)
            ]
            .concat()
        ),
        want
    );
    // b04/b05: the BOM is skipped even with one unit left.
    assert_eq!(
        dump_bytes(b"\xEF\xBB\xBFa"),
        "<html><body><p>T[a]</p></body></html>"
    );
    assert_eq!(
        dump_bytes(b"\xFF\xFEa\x00"),
        "<html><body><p>T[a]</p></body></html>"
    );
    // b06: a real multi-byte code point survives the BOM path (the probe
    // dumps it as `T[\xe4\xb8\xad]`).
    assert_eq!(
        dump_bytes(b"\xEF\xBB\xBF<p>\xe4\xb8\xad</p>"),
        "<html><body><p>T[中]</p></body></html>"
    );
}

#[test]
fn unsupported_sniffed_encodings_fail_the_input() {
    // a06/a07/a09/b02/b03: xmlSwitchEncoding has no handler, reports
    // `encoding not supported: %s` and stops the parser BEFORE startDocument,
    // so htmlDoRead returns NULL → xsltproc rc 6, no output.
    for (bytes, label) in [
        (vec![0u8, 0, 0, 0x3C], "ISO-10646-UCS-4"),
        (vec![0x3C, 0, 0, 0], "ISO-10646-UCS-4"),
        (vec![0, 0, 0x3C, 0], "ISO-10646-UCS-4"),
        (vec![0, 0x3C, 0, 0], "ISO-10646-UCS-4"),
        (vec![0x4C, 0x6F, 0xA7, 0x94], "EBCDIC"),
    ] {
        let read = html_parse_bytes(&bytes, None, HintRoad::File);
        // The iconv of Linux reads EBCDIC and big-endian UCS-4.
        if !cfg!(windows) && (label == "EBCDIC" || bytes[3] == 0x3C) {
            assert!(read.is_ok(), "{bytes:?}");
            continue;
        }
        match read.unwrap_err() {
            Error::Xml(msg) => assert_eq!(msg, format!("unsupported encoding: {label}")),
            other => panic!("expected Error::Xml, got {other:?}"),
        }
    }
}

#[test]
fn undetected_input_is_read_as_iso_latin_1() {
    // a10: a 3-byte UTF-8 BOM is NEVER sniffed (the C needs four bytes), so
    // the BOM is text and the flow conversion decodes it as latin-1.
    assert_eq!(
        dump_bytes(b"\xEF\xBB\xBF"),
        "<html><body><p>T[ï»¿]</p></body></html>"
    );
    // a11: a plain UTF-8 file with a `é` comes out as `Ã©` — the reader
    // plugged ISO-8859-1 in at the first non-ASCII byte. The probe input is
    // the full document, so its trailing blank is DROPPED (c2's rule).
    assert_eq!(
        dump_bytes("<html><body><p>café</p></body></html>\n".as_bytes()),
        "<html><body><p>T[cafÃ©]</p></body></html>"
    );
    // a12/a13: single and run-of-high bytes, latin-1 one for one. Without
    // the closing tags the implied body is still open, so the trailing
    // newline is KEPT as a text node.
    assert_eq!(
        dump_bytes(b"<p>\xe9</p>\n"),
        "<html><body><p>T[é]</p>T[\n]</body></html>"
    );
    assert_eq!(
        dump_bytes(b"<p>\xe9\xe8\xee\xfb</p>\n"),
        "<html><body><p>T[éèîû]</p>T[\n]</body></html>"
    );
    // a13-style: the non-ASCII byte inside a COMMENT still triggers the
    // conversion (htmlCurrentChar reads comments through CUR_CHAR too).
    assert_eq!(
        dump_bytes(b"<html><body><!-- \xe9 --><p>x</p></body></html>\n"),
        "<html><body>C[ é ]<p>T[x]</p></body></html>"
    );
}

#[test]
fn utf8_after_a_bom_is_lenient_not_strict() {
    // a14: a UTF-8 BOM installs the (no-op) UTF-8 encoder, so invalid UTF-8
    // is NOT an error — each bad byte becomes its own code point.
    assert_eq!(
        dump_bytes(b"\xEF\xBB\xBF<p>\xe9\xe8</p>"),
        "<html><body><p>T[éè]</p></body></html>"
    );
    // The same bytes with NO BOM take the latin-1 path instead — the same
    // text here, but reached by a different rule (a15).
    assert_eq!(
        dump_bytes(b"<p>\xe9\xe8</p>"),
        "<html><body><p>T[éè]</p></body></html>"
    );
}

#[test]
fn utf16_without_a_bom_is_sniffed_from_the_leading_units() {
    // b00: `3C 00 3F 00` is the UTF-16LE shape; the switch decodes from the
    // very first byte because there is no BOM to skip. The first unit is
    // then "<?html>...", a PI with NO content (probe: `P[html=]`), followed
    // by the real document.
    let mut bytes = vec![0x3C, 0x00, 0x3F, 0x00];
    bytes.extend(u16("html><body><p>x</p></body></html>\n", true));
    assert_eq!(
        dump_bytes(&bytes),
        "P[html]<html><body><p>T[x]</p></body></html>"
    );
    // b07: a trailing ODD byte is dropped by the encoder.
    let mut with_odd = b"\xFF\xFE".to_vec();
    with_odd.extend(u16("<p>x</p>", true));
    with_odd.push(b'A');
    assert_eq!(
        dump_bytes(&with_odd),
        "<html><body><p>T[x]</p></body></html>"
    );
}

/// The whole our probes table, re-typed from `out_dump.txt` / `out_dump2.txt` so the test needs no
/// probe directory at run time. 31 of the 37 cases agree; the six that do not are named in the
/// comment of the test that covers them (`probe_cases_the_encoding_switch_still_owns`).
#[test]
fn probe_encoding_table() {
    let body = b"<html><body><p>x</p></body></html>\n";
    let plain = "<html><body><p>T[x]</p></body></html>";

    // a00-a03: ASCII, a UTF-8 BOM, a UTF-16LE BOM and a UTF-16BE BOM all
    // give the same tree.
    assert_eq!(dump_bytes(body), plain);
    assert_eq!(
        dump_bytes(&[b"\xEF\xBB\xBF".as_slice(), body].concat()),
        plain
    );
    assert_eq!(
        dump_bytes(
            &[
                b"\xFF\xFE".as_slice(),
                &u16("<html><body><p>x</p></body></html>\n", true)
            ]
            .concat()
        ),
        plain
    );
    assert_eq!(
        dump_bytes(
            &[
                b"\xFE\xFF".as_slice(),
                &u16("<html><body><p>x</p></body></html>\n", false)
            ]
            .concat()
        ),
        plain
    );

    // a04: UTF-16LE with NO BOM. `3C 00 68 00` is not a sniff shape, so the
    // reader stays on raw bytes; the NUL after `<` ends the parse and the
    // tree is EMPTY (probe rc 0, no output).
    let mut a04 = b"<\x00h\x00t\x00m\x00l\x00>".to_vec();
    a04.extend(u16("<body><p>x</p></body></html>\n", true));
    assert_eq!(dump_bytes(&a04), "");

    // a05: a real UCS-4 BOM `FF FE 00 00` is read as UTF-16LE by the
    // TWO-byte rule; the two leading NUL units make the document EMPTY
    // (probe: "Document is empty", rc 0).
    assert_eq!(
        dump_bytes(b"\xFF\xFE\x00\x00<html><body><p>x</p></body></html>\n"),
        ""
    );

    // a08: `<?xm` sniffs as UTF-8, which is an identity switch — the prolog
    // is then parsed as a PI (probe `P[xml=version="1.0"?]`).
    assert_eq!(
        dump_bytes(b"<?xml version=\"1.0\"?>\n<html><body><p>x</p></body></html>\n"),
        "P[xml=version=\"1.0\"?]<html><body><p>T[x]</p></body></html>"
    );

    // a10-a13 / a20 / b11 / b12 / b13 / b14: the ISO-8859-1 fallback.
    assert_eq!(
        dump_bytes(b"\xEF\xBB\xBF"),
        "<html><body><p>T[ï»¿]</p></body></html>"
    );
    assert_eq!(
        dump_bytes(b"<html><body><p>\xe9\xe8\xee\xfb</p></body></html>\n"),
        "<html><body><p>T[éèîû]</p></body></html>"
    );
    // a20: `charset` on a NON-meta element is not htmlCheckMeta's business.
    assert_eq!(
        dump_bytes(b"<html><body p=\"x\" charset=\"windows-1252\"><p>\xe9</p></body></html>\n"),
        "<html><body><p>T[é]</p></body></html>"
    );
    // b11: HTTP-EQUIV with no `CHARSET=` behind it → htmlFindEncoding finds
    // nothing → latin-1 (probe `T[\xc3\xa9]|C[ HTTP-EQUIV CONTENT ]`).
    assert_eq!(
        dump_bytes(b"<html><body><p>\xe9</p><!-- HTTP-EQUIV CONTENT --></body></html>\n"),
        "<html><body><p>T[é]</p>C[ HTTP-EQUIV CONTENT ]</body></html>"
    );
    // b12: the non-ASCII byte comes BEFORE the meta, so the flow conversion
    // has already plugged latin-1 in by the time htmlCheckMeta runs.
    assert_eq!(
        dump_bytes(b"<html><body><p>\xe9</p><meta charset=\"windows-1252\"></body></html>\n"),
        "<html><body><p>T[é]</p><meta></meta></body></html>"
    );
    // b14: a non-ASCII byte inside an attribute value still triggers the
    // conversion; the dump does not show attributes.
    assert_eq!(
        dump_bytes(b"<html><body><p a=\"\xe9\">x</p></body></html>\n"),
        "<html><body><p>T[x]</p></body></html>"
    );

    // a14-a17 / a19 / a21: the meta cases whose DECODE is right even though
    // the switch itself is still missing.
    assert_eq!(
            dump_bytes(
                b"<html><head><meta charset=\"windows-1252\"></head><body><p>\xe9\xe8</p></body></html>\n"
            ),
            "<html><head><meta></meta></head><body><p>T[éè]</p></body></html>"
        );
    assert_eq!(
            dump_bytes(
                b"<html><head><meta http-equiv=\"Content-Type\" content=\"text/html; charset=windows-1252\"></head><body><p>\xe9\xe8</p></body></html>\n"
            ),
            "<html><head><meta></meta></head><body><p>T[éè]</p></body></html>"
        );
    assert_eq!(
            dump_bytes(
                b"\xFF\xFE"
                    .iter()
                    .chain(u16("<html><head><meta charset=\"windows-1252\"></head><body><p>x</p></body></html>\n", true).iter())
                    .copied()
                    .collect::<Vec<u8>>()
                    .as_slice()
            ),
            "<html><head><meta></meta></head><body><p>T[x]</p></body></html>"
        );
    assert_eq!(
        dump_bytes(b"<html><head><meta charset=\"bogus-9\"></head><body><p>x</p></body></html>\n"),
        "<html><head><meta></meta></head><body><p>T[x]</p></body></html>"
    );
    // a21: a `<meta>` in the BODY — htmlCheckMeta runs wherever the tag is,
    // and the text lands directly under body (no implied p).
    assert_eq!(
        dump_bytes(b"<html><body><meta charset=\"windows-1252\">\xe9</body></html>\n"),
        "<html><body><meta></meta>T[é]</body></html>"
    );

    // b00 / b04-b07: the sniff shapes and the BOM skips.
    let mut b00 = vec![0x3C, 0x00, 0x3F, 0x00];
    b00.extend(u16("html><body><p>x</p></body></html>\n", true));
    assert_eq!(
        dump_bytes(&b00),
        "P[html]<html><body><p>T[x]</p></body></html>"
    );
    assert_eq!(
        dump_bytes(b"\xEF\xBB\xBFa"),
        "<html><body><p>T[a]</p></body></html>"
    );
    assert_eq!(
        dump_bytes(b"\xFF\xFEa\x00"),
        "<html><body><p>T[a]</p></body></html>"
    );
    assert_eq!(
        dump_bytes(b"\xEF\xBB\xBF<p>\xe4\xb8\xad</p>"),
        "<html><body><p>T[中]</p></body></html>"
    );
    let mut b07 = b"\xFF\xFE".to_vec();
    b07.extend(u16("<p>x</p>", true));
    b07.push(b'A');
    assert_eq!(dump_bytes(&b07), "<html><body><p>T[x]</p></body></html>");
}

/// The probe cases the encoding switch still does NOT reproduce (b09),
/// plus a18 and b08 — the gaps, now reproduced
/// and kept here as regression guards. Each with the reason and task that owns it.
#[test]
fn probe_cases_the_encoding_switch_still_owns() {
    // a18 (`<meta charset="UTF-16LE">`): the driver DOES switch here — the
    // name is not in xmlParseCharEncoding's table (encoding.c:1195 only knows
    // "UTF-16"), so xmlFindCharEncodingHandler finds the handler and the tail
    // is re-decoded as UTF-16LE from the tag's own '>' (byte 36). The re-decode
    // pairs that '>' with the byte after it, so htmlParseElementInternal sees
    // CUR != '>' and takes the GT_REQUIRED road (nodePop + htmlnamePop), which
    // leaves the text to run htmlCheckParagraph with the name stack back at
    // "head" and open an IMPLIED body>p; the 37-byte tail is ODD, so the
    // pending byte is dropped. Reproduced (the dedicated
    // test meta_charset_utf16_odd_tail_drops_the_pending_byte pins it too).
    assert_eq!(
        dump_bytes(b"<html><head><meta charset=\"UTF-16LE\"></head><body><p>x</p></body></html>\n"),
        "<html><head><meta></meta></head><body><p>T[\u{3C3E}\u{682F}\u{6165}\u{3E64}\u{623C}\u{646F}\u{3E79}\u{703C}\u{783E}\u{2F3C}\u{3E70}\u{2F3C}\u{6F62}\u{7964}\u{3C3E}\u{682F}\u{6D74}\u{3E6C}]</p></body></html>"
    );

    // b08 (a UTF-16 stream ending on an UNPAIRED HIGH surrogate): the oracle
    // DROPS it (rc 0, the tree parses normally). Fixed since —
    // `decode_utf16` now breaks out of the loop (`in >= inend`,
    // encoding.c:533-536) and the tail is dropped, so this parses.
    let mut b08 = b"\xFF\xFE".to_vec();
    b08.extend(u16("<p>x</p>", true));
    b08.extend_from_slice(&[0x00, 0xD8]);
    assert_eq!(dump_bytes(&b08), "<html><body><p>T[x]</p></body></html>");

    // b09 (a LONE LOW surrogate): the oracle emits U+DC00 as the invalid UTF-8
    // ED B0 80 ("Char 0xDC00 out of allowed range") and then DROPS it — rc 0,
    // the tree parses normally. Fixed : `decode_utf16` writes the
    // three bytes (encoding.c:558-566) and `to_string` drops what the tree
    // cannot hold. The ATTRIBUTE road still keeps them.
    let mut b09 = b"\xFF\xFE".to_vec();
    b09.extend(u16("<p>x</p>", true));
    b09.extend_from_slice(&[0x00, 0xDC]);
    assert_eq!(dump_bytes(&b09), "<html><body><p>T[x]</p></body></html>");
}

/// The HINT road takes the same interception: the converted prefix
/// (BOM's U+FEFF included) is stripped and parsed under [`HtmlCtx::with_short_input`].
/// The shape sits beyond the BOM limit (resource offset > 502)
/// so the road runs — the old 7-char shape is EMPTY on the judge (probe sB: b'').
#[test]
fn midstream_bad_pair_hint_road_parses_the_prefix() {
    // 230 A's → body offset 546 (see the test above); `xx&amp;` is completed
    // before the halt at c = 24.
    let mut bytes = b"\xFF\xFE".to_vec();
    bytes.extend(u16(
        &format!(
            "<html><body><p>xx&amp;yy{}</p></body></html>\n",
            "A".repeat(230)
        ),
        true,
    ));
    bytes.extend_from_slice(&[0x00, 0xD8, 0x41, 0x00]);
    assert_eq!(
        dump_hint(&bytes, "UTF-16LE"),
        "<html><body><p>T[xx&]</p></body></html>"
    );
}

/// The EMPTY regime on the SNIFF road — a bad pair whose BODY offset is ≤ 500 leaves the C's fatal
/// grow (GROW@2635 inside htmlParseHTMLName) before the first tag's startElement → rootless tree →
/// stdout COMPLETELY EMPTY. Judge shapes: g215/g216 (N=215/216, B=500/502) and g196 (B=462) — every
/// boundary re-run 3x deterministic.
#[test]
fn midstream_bad_pair_empty_regime_sniff_road() {
    let bad = [0x00, 0xD8, 0x41, 0x00]; // HIGH then 'A'
    // N=216: text 250 chars → BODY offset 500 = the limit (the old "c216
    // outlier" — NOT one: GROW@2635 fires at curEnd 249 with buffer 250).
    let mut bytes = b"\xFF\xFE".to_vec();
    bytes.extend(u16(
        &format!("<html><body><p>{}</p></body></html>\n", "A".repeat(216)),
        true,
    ));
    bytes.extend_from_slice(&bad);
    assert_eq!(dump_bytes(&bytes), "");
    // N=217: BODY offset 502 > 500 → NOT empty → the CHAOS window
    // (-c-ii-b): the parse ran on the first H=3 chars ("<ht") →
    // E[html]|E[body]|E[ht] (judge probe7 N=217).
    let mut bytes2 = b"\xFF\xFE".to_vec();
    bytes2.extend(u16(
        &format!("<html><body><p>{}</p></body></html>\n", "A".repeat(217)),
        true,
    ));
    bytes2.extend_from_slice(&bad);
    assert_eq!(dump_bytes(&bytes2), "<html><body><ht></ht></body></html>");
    // A tiny resource (N=10, BODY offset 88 — bad pair inside C1) is EMPTY too.
    let mut bytes3 = b"\xFF\xFE".to_vec();
    bytes3.extend(u16(
        &format!("<html><body><p>{}</p></body></html>\n", "A".repeat(10)),
        true,
    ));
    bytes3.extend_from_slice(&bad);
    assert_eq!(dump_bytes(&bytes3), "");
    // The empty-prefix edge: the bad pair as the FIRST body unit (offset 0,
    // prefix ""). The encoding switch had NOTHING to
    // convert (c_out == 0), so it halts there — "switching encoding: encoder
    // error" + xmlStopParser → xsltproc exits 6 (probe21 q01/q02/q03), NOT
    // the empty tree of the regimes below.
    let mut bytes4 = b"\xFF\xFE".to_vec();
    bytes4.extend_from_slice(&bad);
    assert!(matches!(
        html_parse_bytes(&bytes4, None, HintRoad::File),
        Err(Error::Xml(_))
    ));
}

/// The EMPTY regime on the HINT road — no BOM: resource
/// offset ≤ 500 → rootless (judge n235: b=500 EMPTY; n236: b=502 CHAOS, so
/// the limit is exactly 500 here). With BOM: offset ≤ 502 → rootless
/// (judge q235: b=502 EMPTY; q236: b=504 CHAOS). The a-family text
/// (`<html><body><p>` + N A's + `</p></body></html>\n`, M_len = 34+N) puts
/// the bad pair at resource offset 2·M_len (+2 with the BOM).
#[test]
fn midstream_bad_pair_empty_regime_hint_road() {
    let bad = [0x00, 0xD8, 0x41, 0x00];
    let text = |n: usize| format!("<html><body><p>{}</p></body></html>\n", "A".repeat(n));
    // No BOM, N=216: M_len 250 → resource offset 500 = the limit.
    let mut bytes = u16(&text(216), true);
    bytes.extend_from_slice(&bad);
    assert_eq!(dump_hint(&bytes, "UTF-16LE"), "");
    // No BOM, N=217: offset 502 > 500 → the CHAOS window (-c-ii-b):
    // H=3 → "<ht" (judge probe9 n217).
    let mut bytes2 = u16(&text(217), true);
    bytes2.extend_from_slice(&bad);
    assert_eq!(
        dump_hint(&bytes2, "UTF-16LE"),
        "<html><body><ht></ht></body></html>"
    );
    // With BOM, N=216: offset 2+500 = 502 = the BOM limit.
    let mut bytes3 = b"\xFF\xFE".to_vec();
    bytes3.extend(u16(&text(216), true));
    bytes3.extend_from_slice(&bad);
    assert_eq!(dump_hint(&bytes3, "UTF-16LE"), "");
    // The STDIN road shares the same logic (judge verification is -c-ii-d).
    assert_eq!(dump_stdin(&bytes, "UTF-16LE"), "");
}

/// The EMPTY-PREFIX edge end to end. A bad pair as the
/// first unit the encoder sees leaves `xmlCharEncInput` with `c_out == 0`
/// (encoding.c:2222), so `xmlSwitchInputEncoding` answers "switching encoding:
/// encoder error" and halts (parserInternals.c:1291-1296) and
/// `xmlSwitchEncoding` then `xmlStopParser`s (:1163-1168) — xsltproc exits 6
/// with an empty stdout (probe21 q01/q02/q03). Content AFTER the pair changes
/// nothing (q02); a hint road whose resource carried a UTF-16 BOM is NOT this
/// shape because the BOM decodes to U+FEFF (q04: rc 0).
#[test]
fn midstream_bad_pair_with_no_prefix_halts_the_switch() {
    let bad = [0x00, 0xD8, 0x41, 0x00];
    // SNIFF road: BOM + the bad pair alone.
    let mut sniff = b"\xFF\xFE".to_vec();
    sniff.extend_from_slice(&bad);
    assert!(matches!(
        html_parse_bytes(&sniff, None, HintRoad::File),
        Err(Error::Xml(_))
    ));
    // Markup AFTER the pair does not give the switch anything to convert.
    let mut sniff2 = b"\xFF\xFE".to_vec();
    sniff2.extend_from_slice(&bad);
    sniff2.extend(u16("<html><body><p>x</p></body></html>", true));
    assert!(matches!(
        html_parse_bytes(&sniff2, None, HintRoad::File),
        Err(Error::Xml(_))
    ));
    // The FILE hint road without a BOM: the same shape, the same halt.
    assert!(matches!(
        html_parse_bytes(&bad, Some("UTF-16LE"), HintRoad::File),
        Err(Error::Xml(_))
    ));
    // ... but WITH a BOM the prefix is U+FEFF, so the parse runs (rc 0).
    let mut bom = b"\xFF\xFE".to_vec();
    bom.extend_from_slice(&bad);
    bom.extend(u16("<html>", true));
    assert!(html_parse_bytes(&bom, Some("UTF-16LE"), HintRoad::File).is_ok());
}

/// The two regimes the CHAOS window leaves out, end to end
/// on the SNIFF road — the judge's trees (probe11 F1) are E[html] for body
/// offsets 506..512 (H=6 → `"<html>"`) and E[html]|E[body] for 518..524
/// (H=12 → `"<html><body>"`).
#[test]
fn midstream_bad_pair_html_regimes_sniff_road() {
    let bad = [0x00, 0xD8, 0x41, 0x00]; // HIGH then 'A'
    let text = |n: usize| format!("<html><body><p>{}</p></body></html>\n", "A".repeat(n));
    // N=219 → body offset 506 → H=6 → "<html>".
    let mut bytes = b"\xFF\xFE".to_vec();
    bytes.extend(u16(&text(219), true));
    bytes.extend_from_slice(&bad);
    assert_eq!(dump_bytes(&bytes), "<html></html>");
    // N=222 → offset 512 → H=6 → "<html>".
    let mut bytes2 = b"\xFF\xFE".to_vec();
    bytes2.extend(u16(&text(222), true));
    bytes2.extend_from_slice(&bad);
    assert_eq!(dump_bytes(&bytes2), "<html></html>");
    // N=225 → offset 518 → H=12 → "<html><body>".
    let mut bytes3 = b"\xFF\xFE".to_vec();
    bytes3.extend(u16(&text(225), true));
    bytes3.extend_from_slice(&bad);
    assert_eq!(dump_bytes(&bytes3), "<html><body></body></html>");
    // N=228 → offset 524 → H=12 → "<html><body>".
    let mut bytes4 = b"\xFF\xFE".to_vec();
    bytes4.extend(u16(&text(228), true));
    bytes4.extend_from_slice(&bad);
    assert_eq!(dump_bytes(&bytes4), "<html><body></body></html>");
}

/// An input that runs out KEEPS the text runs the content
/// loop flushed before the halt and DROPS the run in progress at it (the C's
/// `if (ctxt->instate == XML_PARSER_EOF) return;`, HTMLparser.c:3233). Start
/// tags still parse (unlike `halted`, which blocks them —
/// `start_tag_halted_element_gets_no_attributes`).
#[test]
fn running_out_keeps_completed_runs_and_drops_the_open_one() {
    // `<p>a</p>` completed before the halt; `tail` is the run in progress.
    let mut ctx = HtmlCtx::with_short_input("<html><body><p>a</p>tail", 24);
    ctx.parse_document();
    // `a` survives (terminated by `</p>`), `tail` does not (open at the halt).
    assert_eq!(dump_tree(&ctx), "<html><body><p>T[a]</p></body></html>");
    // The stacks were consumed normally — every element opened and closed.
    assert!(ctx.names.is_empty());
}

/// A TRAILING lone `<` (the last byte of the
/// truncated prefix) is silent — in the C it sat at `c-1` with a name START at
/// `c`, so htmlParseStartTag's NEXT landed on `c`, GROW@3981 halted and
/// htmlParseHTMLName saw CUR == 0 → nothing emitted (probe22 r4, the
/// `...-html-only-hi` case). A `<` WITH a byte after it still emits "<"
/// (probe c4.html's `<:foo>` road), so the silence is trailing-only.
#[test]
fn running_out_silences_a_trailing_lone_angle_bracket() {
    // Trailing `<` (last byte): silent.
    let mut ctx = HtmlCtx::with_short_input("<html><b", 7);
    ctx.parse_document();
    assert_eq!(dump_tree(&ctx), "<html></html>");

    // Non-trailing lone `<` (followed by a digit, not a name start): still
    // emits "<" — running out only silences the TRAILING one. The digit
    // run after it reaches the end of the input, so it is the open run and is
    // dropped; the "<" itself survives.
    let mut ctx2 = HtmlCtx::with_short_input("<html><1", 8);
    ctx2.parse_document();
    assert_eq!(dump_tree(&ctx2), "<html>T[<]</html>");
}

#[test]
fn strip_bom_follows_the_two_c_rules() {
    assert_eq!(strip_bom(b"\xEF\xBB\xBFab", Encoding::Utf8), &b"ab"[..]);
    // The UTF-8 BOM is only skipped for the three targets the C lists.
    assert_eq!(
        strip_bom(b"\xEF\xBB\xBFab", Encoding::Iso88591),
        b"\xEF\xBB\xBFab"
    );
    assert_eq!(strip_bom(b"\xFF\xFEab", Encoding::Utf16Le), &b"ab"[..]);
    // A UTF-16LE BOM is NOT skipped when decoding as UTF-16BE.
    assert_eq!(strip_bom(b"\xFF\xFEab", Encoding::Utf16Be), b"\xFF\xFEab");
    assert_eq!(strip_bom(b"\xFE\xFFab", Encoding::Utf16Be), &b"ab"[..]);
    // No BOM at all: untouched.
    assert_eq!(strip_bom(b"<html>", Encoding::Utf16Le), b"<html>");
}

// ---- The mid-parse switch driver --------------------

/// htmlCheckEncodingDirect (:3800) sets `ctxt->input->encoding` BEFORE it
/// resolves anything (:3808), and the guard at :3801 makes every LATER
/// `<meta>` a no-op — so the first name is the one that counts.
#[test]
fn meta_event_is_recorded_once_and_the_first_name_wins() {
    let ctx = parse("<meta charset=\"ISO-8859-1\"><meta charset=\"UTF-8\">");
    assert_eq!(
        ctx.meta_event.as_ref().map(|(_, n)| n.as_str()),
        Some("ISO-8859-1")
    );
}

/// b10 end to end: a non-ASCII byte with no `<meta>` in front of it runs htmlCurrentChar's flow
/// conversion (:432-462), which finds `CHARSET=` in the text that follows and re-decodes the REST
/// as UTF-16LE. The oracle agrees byte for byte.
#[test]
fn flow_conversion_redecodes_the_tail_with_the_guessed_encoding() {
    assert_eq!(
        dump_bytes(b"<p>\xe9<!-- HTTP-EQUIV CONTENT CHARSET=utf-16le --></p>\n"),
        "<html><body><p>T[㳩ⴡ\u{202d}呈偔䔭啑噉䌠乏䕔呎䌠䅈卒呅甽晴ㄭ氶\u{2065}ⴭ㰾瀯ਾ]</p></body></html>"
    );
}

/// The ISO-8859-2..16 arms of `decode_tail`:
/// the happy path walks the table; an undefined byte ends the tail but is
/// NOT an error and does NOT halt the parse (probes i03/i04/i10, and c03,
/// all judge-backed — the C maps ISO8859xToUTF8's -1 to 0 in grow).
#[test]
fn decode_tail_iso8859x_decodes_or_stops_at_undefined_bytes() {
    // c03.html — ISO-8859-2: \xc3 -> U+0102, \xa9 -> U+0160, \x80 -> U+0080.
    assert_eq!(
        decode_tail(
            b"AB\xC3\xA9CD\x80EF",
            &Switch::Encoded(Encoding::Iso8859x(2))
        ),
        "AB\u{102}\u{160}CD\u{80}EF".to_string()
    );
    // i03.html / j04.html — ISO-8859-6 has no 0xA1. On WINDOWS the static
    // handler (-1 → -3 → 0) does NOT halt: the prefix survives. On LINUX iconv's
    // -2 (EILSEQ) halts, and the prefix (< 250 bytes) contributes NOTHING — the
    // platform split lives in decode_tail (probed: own/html-meta-iso8859-6-stop).
    if cfg!(windows) {
        assert_eq!(
            decode_tail(b"AB\xA1CD", &Switch::Encoded(Encoding::Iso8859x(6))),
            "AB".to_string()
        );
        // i04.html / j02.html — the FIRST byte undefined: nothing survives.
        assert_eq!(
            decode_tail(b"\xA1AB", &Switch::Encoded(Encoding::Iso8859x(6))),
            "".to_string()
        );
    } else {
        let stops = |bytes: &[u8]| super::general::converted(Encoding::Iso8859x(6), bytes);
        assert_eq!(stops(b"AB\xA1CD"), Some(("AB".to_string(), 0)));
        assert_eq!(stops(b"\xA1AB"), Some((String::new(), 0)));
    }
    // i10.html — 0x80 IS defined in ISO-8859-6 (U+0080); only 0xA1 kills.
    // No undefined byte → not partial → identical on both platforms.
    assert_eq!(
        decode_tail(b"\x80AB", &Switch::Encoded(Encoding::Iso8859x(6))),
        "\u{80}AB".to_string()
    );
}

/// A byte over 0x7F ends an ASCII text in the same way (encoding.c:198-200).
#[test]
fn a_wrong_byte_in_ascii_keeps_the_text_before_it() {
    let stops = |bytes: &[u8]| super::general::converted(Encoding::Ascii, bytes);
    assert_eq!(stops(b"\x80CD</p>"), Some((String::new(), 0)));
    assert_eq!(stops(b"AB\xC3\xA9CD"), Some(("AB".to_string(), 0)));
    // 257 bytes: the first eight can be read.
    let text = format!("></head><body><p>{}", "A".repeat(240));
    let bytes = [text.as_bytes(), b"\x80"].concat();
    assert_eq!(stops(&bytes), Some((text, 8)));
    assert_eq!(stops(b"ABCD"), None);
}

/// e10's shape with an INVALID UTF-8 byte ahead of the `<meta>`: the bad byte's `encoding_error`
/// road installs the ISO-8859-1 ENCODER, and an installed encoder makes every later switch return
/// early (parserInternals.c:1212-1228) with the raw buffer already exhausted
/// (encoding.c:2159-2161), so the meta changes NOTHING — the tail stays latin-1. Judge-backed: a01
/// (both sides byte-identical).
#[test]
fn bad_byte_ahead_of_the_meta_freezes_the_switch() {
    let dump = dump_bytes(
            b"\xEF\xBB\xBF<html><head>\x80<meta charset=\"UTF-16LE\"></head><body><p>AB\xC3\xA9CD</p></body></html>\n"
        );
    // The tail is latin-1 (Ã ©), NOT the UTF-16LE re-decode e10 produces.
    assert!(dump.contains("AB\u{c3}\u{a9}CD"), "{dump}");
    assert!(!dump.contains("\u{3C3E}"), "{dump}");
    // And the meta tag itself still parses normally, inside the implied p.
    assert!(dump.contains("<meta></meta>"), "{dump}");
}

/// [`meta_frozen`] — the comparison the freeze makes. The fallback offset is a
/// BODY offset and the trigger's is a decoded-text offset; Utf8Raw passes
/// valid UTF-8 through 1:1, so the two coincide up to the fallback.
#[test]
fn meta_frozen_reads_the_fallback_offset_against_the_trigger() {
    let body = |latin1_at: Option<usize>| Body {
        text: String::new(),
        latin1_at: latin1_at.map(|at| (at, at)),
    };
    let trigger = Trigger {
        byte: 37,
        kind: TriggerKind::Meta("UTF-16LE".to_string()),
    };
    // No invalid byte: the regime is untouched, nothing is frozen.
    assert!(!meta_frozen(&body(None), &trigger));
    // The fallback AHEAD of the meta (probe a01: 0x80 at body 12, the meta's
    // `>` at decoded 37) → the encoder is already installed → frozen.
    assert!(meta_frozen(&body(Some(12)), &trigger));
    // The fallback BEHIND it → the switch is still alive.
    assert!(!meta_frozen(&body(Some(58)), &trigger));
    // Equal offsets cannot happen in a real body ('>' is ASCII, the fallback
    // byte is >= 0x80), so the strict `>` costs nothing.
    assert!(!meta_frozen(&body(Some(37)), &trigger));
}

/// g03/g04/g10 — the FLOW trigger wins over a LATER meta (the é sits
/// earlier in the stream than the meta's `>`, and both offsets live in the
/// same decoded-text coordinate so the comparison stays right), and the
/// tail re-decodes from the trigger's BODY byte. g03/g04: the guess is
/// None (no HTTP-EQUIV chain) → ISO-8859-1; g10: the guess scan finds the
/// tail's http-equiv chain → UTF-8. The judge dumps
/// `E[html][body][p][meta]...|T[\xc3\xa9tail]` for all three.
#[test]
fn flow_trigger_wins_over_a_later_meta_and_maps_back() {
    // g03 — one DOCTYPE é (+1 byte of inflation).
    assert_eq!(
        dump_bytes(b"<!DOCTYPE html \xe9>\xe9<meta charset=\"ISO-8859-1\">tail"),
        "<html><body><p>T[\u{e9}]<meta></meta>T[tail]</p></body></html>"
    );
    // g04 — TWO DOCTYPE high bytes (+2), meta names UTF-8.
    assert_eq!(
        dump_bytes(b"<!DOCTYPE html \xe9\x80>\xe9<meta charset=\"UTF-8\">tail"),
        "<html><body><p>T[\u{e9}]<meta></meta>T[tail]</p></body></html>"
    );
    // g10 — the guess comes from the tail's http-equiv chain (UTF-8).
    assert_eq!(
        dump_bytes(
            b"<!DOCTYPE html \xe9>\xe9<meta http-equiv=\"Content-Type\" \
                  content=\"text/html;charset=UTF-8\">tail"
        ),
        "<html><body><p>T[\u{e9}]<meta></meta>T[tail]</p></body></html>"
    );
}

/// Standard input with `--encoding UTF-8` keeps wrong bytes as they are, also in the name of an entity.
#[test]
fn a_wrong_byte_in_a_name_stays_a_byte() {
    let read = |bytes: &[u8]| {
        let ctx = html_parse_stdin(bytes, "UTF-8").unwrap();
        let mut text = ctx.doc.string_value(ctx.doc.root()).into_bytes();
        crate::serialize::collapse_raw_markers(&mut text);
        let complaints = ctx.errors.iter().map(|error| error.message.clone());
        (text, complaints.collect::<Vec<_>>())
    };
    let (text, complaints) = read(b"<b>&a\xe9b;</b>");
    assert_eq!(text, b"&a\xe9b;");
    assert_eq!(
        complaints,
        ["Input is not proper UTF-8, indicate encoding !"]
    );
    // Behind such a byte in the public name of a DOCTYPE no text is kept.
    let (text, _) = read(b"<b>x<!DOCTYPE h PUBLIC \"\xe9\">y</b>");
    assert_eq!(text, b"x");
}

/// The place of the first wrong byte is another one in the text than in the input behind a surrogate.
#[test]
fn a_surrogate_moves_the_places_behind_it() {
    let body = utf8_body(b"a\xed\xa0\x80b\xe9c");
    let mark = crate::serialize::raw_marker_keep;
    let start = format!("a{}{}{}b", mark(0xED), mark(0xA0), mark(0x80));
    assert_eq!(body.latin1_at, Some((start.len(), 5)));
    assert_eq!(bytes_before(&body.text, start.len()), 5);
    assert_eq!(body.text, format!("{start}\u{e9}c"));
}
