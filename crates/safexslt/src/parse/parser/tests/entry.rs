//! Tests: entry.

use super::*;

/// `--encoding` FORCES the input's decoding: the leading-byte/BOM detection is switched off and the
/// declaration cannot replace the forced encoding. Every expectation below was probed against the
/// real xsltproc.
#[test]
fn a_forced_encoding_decodes_the_whole_input() {
    // latin-1 bytes, NO declaration, hint ISO-8859-1 → é
    let mut bytes = b"<a>caf".to_vec();
    bytes.push(0xE9);
    bytes.extend_from_slice(b"</a>\n");
    let doc = parse_at_encoded(&bytes, None, XSLT_PARSE_OPTIONS, Some("ISO-8859-1")).unwrap();
    assert_eq!(doc.string_value(root_element(&doc)), "café");
    // The SAME bytes with NO hint are rejected (invalid UTF-8).
    assert!(parse_at(&bytes, None, XSLT_PARSE_OPTIONS).is_err());
    // UTF-8 bytes forced to latin-1 come out as mojibake — the declaration
    // (`ISO-8859-1`) does NOT undo it, and neither would UTF-8.
    let mut utf8 = b"<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?>\n<a>caf".to_vec();
    utf8.extend_from_slice(&[0xC3, 0xA9]); // é in UTF-8
    utf8.extend_from_slice(b"</a>\n");
    let doc = parse_at_encoded(&utf8, None, XSLT_PARSE_OPTIONS, Some("ISO-8859-1")).unwrap();
    assert_eq!(doc.string_value(root_element(&doc)), "cafÃ©");
    // Forcing UTF-8 over latin-1 bytes fails: the byte is not valid UTF-8.
    assert!(parse_at_encoded(&bytes, None, XSLT_PARSE_OPTIONS, Some("UTF-8")).is_err());
}

/// The BOM is NOT skipped once a hint is given — `xmlParseDocument`'s
/// leading-byte detection is guarded by `ctxt->encoding == NULL`
/// (parser.c:10718), and `--encoding` set it.
#[test]
fn a_hint_switches_off_the_bom_detection() {
    let mut bytes = vec![0xEF, 0xBB, 0xBF];
    bytes.extend_from_slice(b"<a>hi</a>\n");
    // No hint: the UTF-8 BOM is stripped and the document parses.
    assert!(parse_at(&bytes, None, XSLT_PARSE_OPTIONS).is_ok());
    // With any hint at all — resolved or not — it is KEPT and the first
    // character is not '<'.
    for hint in ["UTF-8", "ISO-8859-1", "BOGUS", "windows-1252"] {
        assert!(
            parse_at_encoded(&bytes, None, XSLT_PARSE_OPTIONS, Some(hint)).is_err(),
            "hint {hint} must keep the BOM"
        );
    }
}

#[test]
fn utf16_bom() {
    let mut bytes = vec![0xFF, 0xFE];
    let unit: Vec<u8> = "<a>hi</a>"
        .encode_utf16()
        .flat_map(|u| u.to_le_bytes())
        .collect();
    bytes.extend_from_slice(&unit);
    let doc = parse(&bytes).unwrap();
    assert_eq!(doc.string_value(root_element(&doc)), "hi");
}

#[test]
fn utf16_declaration_is_visible_to_the_parser() {
    // libxml2 DECODES with the sniffed encoder BEFORE it reads the declaration
    // (parser.c:10718-10733), so a UTF-16 document's `encoding="..."` is seen
    // and an unresolvable name is fatal — even though `<?xml` is NUL-interleaved
    // in the raw bytes and a plain scan cannot read it. The real xsltproc
    // rejects `encoding="UCS-2"` on a UTF-16 file for exactly this reason.
    let text = "<?xml version=\"1.0\" encoding=\"BOGUS\"?>\n<a>hi</a>\n";
    let bytes: Vec<u8> = text.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    assert!(parse_at(&bytes, None, XSLT_PARSE_OPTIONS).is_err());
}
