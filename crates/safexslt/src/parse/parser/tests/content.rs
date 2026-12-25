//! Tests: content.

use super::*;

#[test]
fn line_ending_normalization_in_text() {
    // XML 2.11: every literal CR in character data becomes one LF (CRLF and a lone CR both);
    // charrefs keep their CR. Probe-confirmed: the normalization is uniform, no context dependence.
    assert_eq!(text_of("<a>x\r\ny</a>"), "x\ny"); // CRLF → LF
    assert_eq!(text_of("<a>x\ry</a>"), "x\ny"); // lone CR → LF
    assert_eq!(text_of("<a>x\r\n</a>"), "x\n"); // CRLF at end
    assert_eq!(text_of("<a>x\r</a>"), "x\n"); // lone CR at end
    assert_eq!(text_of("<a>\r\n\r\nx</a>"), "\n\nx"); // consecutive CRLFs
    assert_eq!(text_of("<a>\r\n</a>"), "\n"); // CRLF-only content
    assert_eq!(text_of("<a>x\ry\r\nz</a>"), "x\ny\nz"); // mixed
    assert_eq!(text_of("<a>x\ty</a>"), "x\ty"); // tab untouched
    // CR before / after non-ASCII: no context dependence
    assert_eq!(text_of("<a>x\r\n\u{e9}</a>"), "x\n\u{e9}");
    assert_eq!(text_of("<a>\u{e9}\r\nx</a>"), "\u{e9}\nx");
    // charref CR is preserved (decoded outside character data)
    assert_eq!(text_of("<a>x&#13;y</a>"), "x\ry");
    // charref CR + following CRLF: the CRLF still normalizes
    assert_eq!(text_of("<a>x&#13;\r\ny</a>"), "x\r\ny");
    assert_eq!(text_of("<a>x&#10;y</a>"), "x\ny"); // charref LF
}

#[test]
fn line_ending_normalization_in_cdata() {
    // NOCDATA merges CDATA into text, so the same normalization applies.
    assert_eq!(text_of("<a><![CDATA[x\r\ny]]></a>"), "x\ny");
    assert_eq!(text_of("<a><![CDATA[x\ry]]></a>"), "x\ny");
    assert_eq!(text_of("<a><![CDATA[\r\n]]></a>"), "\n");
    // CDATA + following text both normalize and merge into one node
    assert_eq!(text_of("<a><![CDATA[x\r\ny]]>z\rw</a>"), "x\nyz\nw");
    // a charref inside CDATA is literal text, not expanded, no CR
    assert_eq!(text_of("<a><![CDATA[x&#13;y]]></a>"), "x&#13;y");
}

#[test]
fn line_ending_normalization_in_comment() {
    // XML 2.11: comment content is normalized like character data — every literal CR becomes one LF
    // (CRLF and a lone CR alike). Oracle- probed. The DTD-internal-subset caller drops comments, so
    // this only affects the document tree.
    fn comment_of(s: &str) -> String {
        let doc = ok(s);
        let a = root_element(&doc);
        let c = doc.children(a)[0];
        assert_eq!(doc.get(c).kind, NodeKind::Comment);
        doc.get(c).value.clone().unwrap()
    }
    assert_eq!(comment_of("<a><!--x\r\ny--></a>"), "x\ny"); // CRLF → LF
    assert_eq!(comment_of("<a><!--x\ry--></a>"), "x\ny"); // lone CR → LF
    assert_eq!(comment_of("<a><!--x\r\n--></a>"), "x\n"); // CRLF at end
    assert_eq!(comment_of("<a><!--x\r--></a>"), "x\n"); // lone CR at end
    assert_eq!(comment_of("<a><!--\r\nx--></a>"), "\nx"); // CRLF at start
    assert_eq!(comment_of("<a><!--\r--></a>"), "\n"); // CR-only content
    assert_eq!(comment_of("<a><!--x\ry\r\nz--></a>"), "x\ny\nz"); // mixed
    assert_eq!(comment_of("<a><!--x\ty--></a>"), "x\ty"); // tab untouched
    assert_eq!(comment_of("<a><!----></a>"), ""); // empty content
}

#[test]
fn line_ending_normalization_in_pi() {
    // XML 2.11: PI content is normalized like character data too.
    // Leading blanks (which include CR, XML's S production) are consumed by
    // skip_blanks before content collection, so a CR-only PI body is empty.
    fn pi_of(s: &str) -> Option<String> {
        let doc = ok(s);
        let a = root_element(&doc);
        let p = doc.children(a)[0];
        assert_eq!(doc.get(p).kind, NodeKind::Pi);
        doc.get(p).value.clone()
    }
    assert_eq!(pi_of("<a><?pi x\r\ny?></a>").as_deref(), Some("x\ny")); // CRLF → LF
    assert_eq!(pi_of("<a><?pi x\ry?></a>").as_deref(), Some("x\ny")); // lone CR → LF
    assert_eq!(pi_of("<a><?pi x\r\n?></a>").as_deref(), Some("x\n")); // CRLF at end
    assert_eq!(pi_of("<a><?pi x\r?></a>").as_deref(), Some("x\n")); // lone CR at end
    assert_eq!(pi_of("<a><?pi  x\r\ny?></a>").as_deref(), Some("x\ny")); // extra blank
    // leading blanks incl. CR are skipped → empty content (probe: <?pi \r?> → '')
    assert_eq!(pi_of("<a><?pi \r?></a>").as_deref(), Some(""));
    assert_eq!(pi_of("<a><?pi ?></a>").as_deref(), Some("")); // `?>` after blank
    assert_eq!(pi_of("<a><?pi?></a>"), None); // `?>` right after target → NULL
}

/// parser.c:8791 / :8808 — the two malformed-QName texts, each at its OWN
/// offset: `:a` blames column 6 because `xmlParseName` CONSUMED the whole
/// name, `a:` blames column 6 because the second NCName consumed NOTHING.
/// PROBED T4/T5, and `probe1.py` N6 for the third text (`a:b:` blames the
/// SECOND colon, column 7, because :8827 raises BEFORE its NEXT).
#[test]
fn a_malformed_qname_records_its_own_text_and_offset() {
    let (code, rows) = ns_block("<r><:a></c>\n");
    assert_eq!(code, "TAG_NAME_MISMATCH");
    assert_eq!(
        &rows[0..3],
        [
            "namespace error : Failed to parse QName ':a'",
            "<r><:a></c>",
            "      ^",
        ]
    );

    let (_, rows) = ns_block("<r><a:></c>\n");
    assert_eq!(
        &rows[0..3],
        [
            "namespace error : Failed to parse QName 'a:'",
            "<r><a:></c>",
            "      ^",
        ]
    );

    // `a:b:` — the THIRD text, `'{}:{}:'`, raised before the NEXT (:8827).
    let (_, rows) = ns_block("<r><a:b:></c>\n");
    assert_eq!(
        &rows[0..3],
        [
            "namespace error : Failed to parse QName 'a:b:'",
            "<r><a:b:></c>",
            "       ^",
        ]
    );
}

#[test]
fn xml_declaration() {
    ok("<?xml version=\"1.0\"?>\n<a/>");
    ok("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><a/>");
    ok("<?xml version=\"1.1\"?><a/>"); // 1.x → warning, accepted
    err("<?xml><a/>"); // version missing
    err("<?xml version=\"2.0\"?><a/>"); // unknown version → fatal
    err("<?xml version=\"1.0\"<a/>"); // not finished
    err(" <?xml version=\"1.0\"?><a/>"); // declaration not at byte 0 → reserved-name fatal
}

#[test]
fn text_run_scan_ahead_fast_path() {
    // A run with nothing the per-character loop would special-case before
    // '<', '&' or the input end is copied whole in ONE exactly-sized
    // allocation; every answer must match the loop it replaces.
    fn node_value(s: &str) -> (String, usize) {
        let doc = ok(s);
        let a = root_element(&doc);
        let t = doc.children(a)[0];
        let v = doc.get(t).value.clone().expect("text node");
        let cap = v.capacity();
        (v, cap)
    }
    // A long pure run: past 32 chars, where the loop grew its buffer
    // five times (4 → 8 → 16 → 32 → 64 → 128); the fast path answers
    // exactly 100, which is what pins the shape.
    let long: String = (0..100)
        .map(|i| char::from(b'a' + (i % 26) as u8))
        .collect();
    let (v, cap) = node_value(&format!("<a>{long}</a>"));
    assert_eq!(v, long);
    assert_eq!(cap, 100, "the fast path allocates exactly the run length");
    // The growth boundaries: 4 (the first capacity) and 5 (the first realloc).
    assert_eq!(text_of("<a>abcd</a>"), "abcd");
    assert_eq!(text_of("<a>abcde</a>"), "abcde");
    // Whitespace runs — the common shape between elements.
    assert_eq!(text_of("<a>\n  x\n</a>"), "\n  x\n");
    // Characters >= 0x80 are pushed verbatim by both paths.
    assert_eq!(text_of("<a>café→ü</a>"), "café→ü");
    // A run ending at '&' keeps its prefix; the reference appends after it.
    assert_eq!(text_of("<a>abcdefg&amp;x</a>"), "abcdefg&x");
    // A CR anywhere routes the WHOLE run to the slow loop (normalization).
    assert_eq!(text_of("<a>abcdefg\r\nx</a>"), "abcdefg\nx");
    // ']]>' after a long pure prefix is still fatal — the fast path must
    // not swallow it.
    err("<a>abcdefg]]>x</a>");
    // An invalid char after a long pure prefix is still fatal.
    err("<a>abcdefg\u{0}x</a>");
    // ']' pairs that are NOT ']]>' stay in the fast path.
    assert_eq!(text_of("<a>a]]b]]c</a>"), "a]]b]]c");
}

#[test]
fn text_errors() {
    err("<a>]]></a>"); // misplaced CDATA end
    err("<a>a\u{0}b</a>"); // control character
    err("<a>&foo;</a>"); // undeclared entity
    err("<a>&amp</a>"); // missing semicolon
    err("<a>&</a>"); // no name
}

#[test]
fn cdata_merges_into_text() {
    let doc = ok("<a>x<![CDATA[raw < & >]]>y</a>");
    let a = root_element(&doc);
    // NOCDATA: one merged text node.
    assert_eq!(doc.children(a).len(), 1);
    assert_eq!(doc.string_value(a), "xraw < & >y");
    // an unterminated section (no `]]>`) is fatal; `]]` alone is not enough.
    err("<a><![CDATA[unterminated</a>");
    err("<a><![CDATA[x]]y</a>");
}

#[test]
fn comments() {
    let doc = ok("<a><!-- hello -->t</a>");
    let a = root_element(&doc);
    assert_eq!(doc.get(doc.children(a)[0]).kind, NodeKind::Comment);
    assert_eq!(
        doc.get(doc.children(a)[0]).value.as_deref(),
        Some(" hello ")
    );
    err("<a><!--a---></a>"); // '--' not followed by '>'
    err("<a><!-- unterminated</a>");
}

#[test]
fn pi_colon() {
    // NS_ERR_COLON (parser.c:5067-5069, xmlNsErr — ERROR): TOLERATED,
    // libxml2 logs to stderr but continues parsing.
    let doc = ok("<?a:b data?><a/>");
    // PI is at document level alongside root element
    assert_eq!(doc.children(doc.root()).len(), 2);

    let doc = ok("<!DOCTYPE a [<?x:y z?>]><a/>");
    // PI in DTD internal subset is dropped, not in document tree
    assert_eq!(doc.children(root_element(&doc)).len(), 0);

    // the `xml` target itself stays FATAL everywhere
    err("<?xml?><a/>");
    err("<!DOCTYPE a [<!ENTITY e \"<?xml?>PI\">]><a>&e;</a>");

    // ... but a colon in an `xml*` target is only warning + colon ERROR
    let doc = ok("<?xml:foo?><a/>");
    assert_eq!(doc.children(doc.root()).len(), 2);

    let doc = ok("<!DOCTYPE a [<!ENTITY e \"<?x:y?>PIEXT\">]><a>&e;</a>");
    let a = root_element(&doc);
    // the PI survives as a child (probe 73: <a><?x:y?>PIEXT</a>)
    assert_eq!(doc.string_value(a), "PIEXT");
    assert_eq!(doc.children(a).len(), 2);
    assert_eq!(doc.get(doc.children(a)[0]).kind, NodeKind::Pi);
}

#[test]
fn encoding_declaration() {
    // UTF-8 declared.
    ok("<?xml version=\"1.0\" encoding=\"UTF-8\"?><a>café</a>");
    // ISO-8859-1 declared, latin-1 bytes.
    let mut bytes = b"<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><a>caf".to_vec();
    bytes.push(0xE9); // é in latin-1
    bytes.extend_from_slice(b"</a>");
    let doc = parse(&bytes).unwrap();
    assert_eq!(doc.string_value(root_element(&doc)), "café");
    // shift_jis is now a KNOWN input encoding. A document declaring
    // it decodes through the probe-derived table — U+4E00 is Shift_JIS 88 EA.
    let mut bytes = b"<?xml version=\"1.0\" encoding=\"shift_jis\"?><a>".to_vec();
    bytes.extend_from_slice(&[0x88, 0xEA]);
    bytes.extend_from_slice(b"</a>");
    let doc = parse(&bytes).unwrap();
    assert_eq!(doc.string_value(root_element(&doc)), "\u{4E00}");
    // an encoding we do not hand-roll → error (D1).
    err("<?xml version=\"1.0\" encoding=\"euc_jp\"?><a/>");
}

#[test]
fn declared_encoding_comes_only_from_the_declaration() {
    // An `encoding=` attribute AFTER the declaration is not a
    // pseudo-attribute. This stylesheet (short enough for the old scan to
    // reach its `xsl:output`) used to decode itself as UTF-16 and die.
    let doc = ok(
        "<?xml version=\"1.0\"?>\n<xsl:stylesheet version=\"1.0\" xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">\n<xsl:output encoding=\"UTF-16\"/>\n</xsl:stylesheet>",
    );
    assert_eq!(doc.get(root_element(&doc)).name, "stylesheet");
    // The declaration's own value still wins.
    let mut bytes = b"<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><a>caf".to_vec();
    bytes.push(0xE9);
    bytes.extend_from_slice(b"</a>");
    let doc = parse(&bytes).unwrap();
    assert_eq!(doc.string_value(root_element(&doc)), "café");
    // ... and this code makes shift_jis a KNOWN input encoding: the declaration
    // wins and the document decodes (U+4E00 is Shift_JIS 88 EA).
    let mut bytes = b"<?xml version=\"1.0\" encoding=\"sjis\"?><a>".to_vec();
    bytes.extend_from_slice(&[0x88, 0xEA]);
    bytes.extend_from_slice(b"</a>");
    let doc = parse(&bytes).unwrap();
    assert_eq!(doc.string_value(root_element(&doc)), "\u{4E00}");
    // an unknown one in the declaration is still an error.
    err("<?xml version=\"1.0\" encoding=\"euc_jp\"?><a/>");
}

/// The declaration takes over only PAST the first 4000-byte read chunk. probed: the boundary is
/// exactly raw offset 4000, whatever the declaration's length.
#[test]
fn c_the_declaration_takes_over_past_the_read_chunk() {
    let decl = b"<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?>\n<a>";
    // latin-1 é one byte PAST the chunk → the declaration decodes it.
    let doc = parse_at_encoded(
        &padded_at(decl, 4000, &[0xE9]),
        None,
        XSLT_PARSE_OPTIONS,
        Some("UTF-8"),
    )
    .unwrap();
    assert_eq!(
        doc.string_value(root_element(&doc)),
        format!("{}éZ", "x".repeat(4000 - decl.len()))
    );
    // ... one byte EARLIER it is inside the chunk the hint converted, and
    // the UTF-8 handler rejects it.
    assert!(
        parse_at_encoded(
            &padded_at(decl, 3999, &[0xE9]),
            None,
            XSLT_PARSE_OPTIONS,
            Some("UTF-8"),
        )
        .is_err()
    );
    // A file no bigger than the chunk is all hint — the declaration never
    // gets a turn (probe6: pad=2000 → rc 6).
    let small = padded_at(decl, 100, &[0xE9]);
    assert!(parse_at_encoded(&small, None, XSLT_PARSE_OPTIONS, Some("UTF-8")).is_err());
    // A LONGER declaration does not move the boundary (probe1 H/I).
    let long = b"<?xml version=\"1.0\"      encoding=\"ISO-8859-1\"      ?>\n<a>";
    let doc = parse_at_encoded(
        &padded_at(long, 4000, &[0xE9]),
        None,
        XSLT_PARSE_OPTIONS,
        Some("UTF-8"),
    )
    .unwrap();
    assert_eq!(
        doc.string_value(root_element(&doc)),
        format!("{}éZ", "x".repeat(4000 - long.len()))
    );
    assert!(
        parse_at_encoded(
            &padded_at(long, 3999, &[0xE9]),
            None,
            XSLT_PARSE_OPTIONS,
            Some("UTF-8"),
        )
        .is_err()
    );
}

/// A declaration naming UTF-8/UTF8 or UTF-16/UTF16 NEVER swaps the handler (2.11.9
/// parser.c:10390-10419), so the hint keeps decoding the tail. probed A/E and `probe3.py` P4/P5/P6.
#[test]
fn c_a_native_declaration_never_swaps() {
    for decl_name in ["UTF-8", "utf-8", "UTF8", "UTF-16", "utf16"] {
        let decl = format!("<?xml version=\"1.0\" encoding=\"{decl_name}\"?>\n<a>");
        let v = padded_at(decl.as_bytes(), 4000, &[0xC3, 0xA9]);
        // é in UTF-8, read as latin-1 by the hint: Ã©
        let doc = parse_at_encoded(&v, None, XSLT_PARSE_OPTIONS, Some("ISO-8859-1")).unwrap();
        assert_eq!(
            doc.string_value(root_element(&doc)),
            format!("{}Ã©Z", "x".repeat(4000 - decl.len())),
            "decl {decl_name}"
        );
        // and the tail is NOT re-decoded as UTF-8 either
        assert!(declared_encoding_is_native(decl_name));
    }
    assert!(!declared_encoding_is_native("ISO-8859-1"));
    assert!(!declared_encoding_is_native("ASCII"));
    assert!(!declared_encoding_is_native("utf-16le"));
}

/// "HTML" as the DECLARATION swaps in a handler that converts nothing, so a
/// file with a tail fails while a small one is fine. probed P1/P1b.
#[test]
fn c_an_html_declaration_fails_only_the_tail() {
    let decl = b"<?xml version=\"1.0\" encoding=\"HTML\"?>\n<a>";
    let small = padded_at(decl, 100, &[0xE9]);
    let doc = parse_at_encoded(&small, None, XSLT_PARSE_OPTIONS, Some("ISO-8859-1")).unwrap();
    assert_eq!(
        doc.string_value(root_element(&doc)),
        format!("{}éZ", "x".repeat(100 - decl.len()))
    );
    let big = padded_at(decl, 4000, &[0xE9]);
    assert!(parse_at_encoded(&big, None, XSLT_PARSE_OPTIONS, Some("ISO-8859-1")).is_err());
}

#[test]
fn whitespace_only_text_preserved() {
    let doc = ok("<a>  </a>");
    let a = root_element(&doc);
    assert_eq!(doc.children(a).len(), 1);
    assert_eq!(doc.get(doc.children(a)[0]).value.as_deref(), Some("  "));
}

#[test]
fn undeclared_general_content_rule() {
    // (probes p1 / empty.xml / miss.dtd.xml / pe-empty.xml /
    // std-ext.xml): the content-path WFC rule. No DTD at all → fatal.
    err("<r>&e;</r>");
    // An external subset — even a MISSING one (the SYSTEM id sets
    // has_external_subset before the load) → tolerated. The
    // tolerated reference now adds an ENTITY_REF node (xmlSAX2Reference,
    // SAX2.c:2499) — it contributes nothing to the string-value but is
    // present in the tree (the serializer prints `&e;`, copy-of copies it).
    let doc = ok("<!DOCTYPE r SYSTEM \"nonexistent.dtd\"><r>&e;</r>");
    let r = root_element(&doc);
    assert_eq!(doc.string_value(r), "");
    let kids = doc.children(r);
    assert_eq!(kids.len(), 1);
    assert_eq!(doc.get(kids[0]).kind, NodeKind::EntityRef);
    assert_eq!(doc.get(kids[0]).name, "e");
    // A completed PE ref → tolerated (same ENTITY_REF node).
    let doc = ok("<!DOCTYPE r [<!ENTITY % pe \"\"> %pe;]><r>&e;</r>");
    let r = root_element(&doc);
    assert_eq!(doc.string_value(r), "");
    assert_eq!(doc.get(doc.children(r)[0]).kind, NodeKind::EntityRef);
    // standalone="yes" wins over the subset → fatal.
    err(
        "<?xml version=\"1.0\" standalone=\"yes\"?><!DOCTYPE r SYSTEM \"nonexistent.dtd\"><r>&e;</r>",
    );
    // A PE-declared name is "undeclared" for the general lookup, so the
    // same rule applies (probes: entity_parameter_name_in_content).
    err("<!DOCTYPE r [<!ENTITY % pe \"v\">]><r>&pe;</r>");
}

#[test]
fn text_answers_the_line_it_ends_on() {
    let doc = ok("<a>\n  text\n</a>");
    let a = root_element(&doc);
    assert_eq!(doc.get(a).line, 1);
    let t = doc.children(a)[0];
    assert_eq!(doc.get(t).line, 3, "the text runs up to the </a> on line 3");
}

#[test]
fn crlf_counts_as_one_line_break() {
    // libxml2 bumps `input->line` once per CRLF pair (parser.c:4501-4508)
    // and NEXTL only ever fires on '\n' (parser.c:2094-2099), so a lone CR
    // is not a break either — counting '\n' is the whole rule.
    let doc = ok("<a>\r\n<b/>\r\n</a>");
    let a = root_element(&doc);
    assert_eq!(doc.get(a).line, 1);
    let b = child_of_kind(&doc, a, NodeKind::Element);
    assert_eq!(doc.get(b).name, "b");
    assert_eq!(doc.get(b).line, 2, "CRLF is ONE break: <b/> is on line 2");
}

#[test]
fn appended_text_keeps_the_creating_run_stamp() {
    // xmlSAX2Text stamps ONLY when it CREATES the node
    // (xmlSAX2TextNode, SAX2.c:1924-1934); the append and coalesce paths
    // (:2582-2658) never re-stamp — probe case6: `a&amp;\nb` answers the
    // line the first run created the node on.
    let doc = ok("<doc>a&amp;\nb</doc>");
    let d = root_element(&doc);
    let kids = doc.children(d);
    assert_eq!(kids.len(), 1, "the runs coalesce into one text node");
    assert_eq!(doc.get(kids[0]).line, 1);
}

// ---- The XML_MAX_TEXT_LENGTH gate (SAX2.c:2610-2614) ----

/// The message of the block libxml2 prints for a parse that stopped on `s`. PROBED: a 10 000
/// 000-byte text run answers rc 0 and 10 000 001 answers rc 6 with `xmlSAX2Characters: huge text
/// node`.
fn stop_message(s: &str) -> String {
    match parse(s.as_bytes()) {
        Err(Error::XmlBlock(_, rows)) => rows.first().cloned().unwrap_or_default(),
        Err(Error::Xml(m)) => m,
        Err(other) => panic!("expected a parser error, got {other}"),
        Ok(_) => panic!("expected an error, parsed ok"),
    }
}

/// A run of exactly the cap is kept in full: the C tests
/// `nodelen + len > XML_MAX_TEXT_LENGTH` (SAX2.c:2610), so the cap itself is
/// legal.
#[test]
fn a_text_run_at_the_cap_is_kept() {
    let s = format!("<a>{}</a>\n", "x".repeat(crate::parse::TEXT_MAX));
    let doc = ok(&s);
    assert_eq!(
        doc.string_value(root_element(&doc)).len(),
        crate::parse::TEXT_MAX
    );
}

/// One byte past the cap is refused, with libxml2's own wording.
#[test]
fn a_text_run_one_past_the_cap_is_refused() {
    let s = format!("<a>{}</a>\n", "x".repeat(crate::parse::TEXT_MAX + 1));
    assert!(stop_message(&s).contains("xmlSAX2Characters: huge text node"));
}

/// The cap counts the WHOLE node, so the runs a reference splits a text into
/// add up: at the cap the node is kept, one past it the parse stops.
#[test]
fn references_count_toward_the_cap() {
    let base = "x".repeat(crate::parse::TEXT_MAX - 1);
    let doc = ok(&format!("<a>{}&#65;</a>\n", base));
    assert_eq!(
        doc.string_value(root_element(&doc)).len(),
        crate::parse::TEXT_MAX
    );
    let over = format!("<a>{}&#65;&#66;</a>\n", base);
    assert!(stop_message(&over).contains("xmlSAX2Characters: huge text node"));
}

/// NOCDATA merges a CDATA section into the text node, so the same cap governs
/// it. The section alone fills the buffer before it gets there.
#[test]
fn a_cdata_run_past_the_cap_is_refused() {
    let s = format!(
        "<a><![CDATA[{}]]></a>\n",
        "x".repeat(crate::parse::TEXT_MAX + 1)
    );
    assert!(stop_message(&s).contains("Huge input lookup"));
    let s = format!(
        "<a>{}<![CDATA[xx]]></a>\n",
        "x".repeat(crate::parse::TEXT_MAX - 1)
    );
    assert!(stop_message(&s).contains("xmlSAX2Characters: huge text node"));
}

/// `--huge` lifts the cap to XML_MAX_HUGE_LENGTH (1e9): probed, the judge answers rc 0 with real
/// output on a run past [`crate::parse::TEXT_MAX`] under `--huge`.
#[test]
fn huge_lifts_the_text_cap() {
    let opts = ParseOptions {
        huge: true,
        ..crate::parse::XSLT_PARSE_OPTIONS
    };
    let s = format!("<a>{}</a>\n", "x".repeat(crate::parse::TEXT_MAX + 1));
    let doc = crate::parse::parse_at(s.as_bytes(), None, opts)
        .unwrap_or_else(|e| panic!("expected ok under --huge, got {e}"));
    assert_eq!(
        doc.string_value(root_element(&doc)).len(),
        crate::parse::TEXT_MAX + 1
    );
}

// ---- The comment / PI accumulation caps ----

/// A comment body of exactly the cap is kept: the C tests `len > maxLength` (parser.c:4797-4802),
/// so the cap itself is legal. Probed: content of exactly TEXT_MAX answers rc 0.
#[test]
fn a_comment_body_at_the_cap_is_kept() {
    let s = format!("<a><!--{}--></a>\n", "x".repeat(crate::parse::TEXT_MAX));
    let doc = ok(&s);
    let c = doc.children(root_element(&doc))[0];
    assert_eq!(doc.get(c).kind, NodeKind::Comment);
    assert_eq!(
        doc.get(c).value.as_deref().map(str::len),
        Some(crate::parse::TEXT_MAX)
    );
}

/// One byte past the cap is refused with libxml2's own wording, and NO comment
/// node is created (the C frees the buffer and returns without sax->comment).
#[test]
fn a_comment_body_one_past_the_cap_is_refused() {
    let s = format!("<a><!--{}--></a>\n", "x".repeat(crate::parse::TEXT_MAX + 1));
    assert!(stop_message(&s).contains("Comment too big found"));
}

/// `--huge` lifts the comment cap to XML_MAX_HUGE_LENGTH (1e9): probed, the judge answers rc 0 on a
/// body past TEXT_MAX under `--huge`.
#[test]
fn huge_lifts_the_comment_cap() {
    let opts = ParseOptions {
        huge: true,
        ..crate::parse::XSLT_PARSE_OPTIONS
    };
    let s = format!("<a><!--{}--></a>\n", "x".repeat(crate::parse::TEXT_MAX + 1));
    let doc = crate::parse::parse_at(s.as_bytes(), None, opts)
        .unwrap_or_else(|e| panic!("expected ok under --huge, got {e}"));
    let c = doc.children(root_element(&doc))[0];
    assert_eq!(
        doc.get(c).value.as_deref().map(str::len),
        Some(crate::parse::TEXT_MAX + 1)
    );
}

/// A PI body is kept when the file up to its end has no more than the cap.
#[test]
fn a_pi_body_at_the_cap_is_kept() {
    let len = crate::parse::TEXT_MAX - "<a><?t ?></a>".len();
    let s = format!("<a><?t {}?></a>\n", "x".repeat(len));
    let doc = ok(&s);
    let p = doc.children(root_element(&doc))[0];
    assert_eq!(doc.get(p).kind, NodeKind::Pi);
    assert_eq!(doc.get(p).value.as_deref().map(str::len), Some(len));
}

/// One byte past the cap is refused. The judge's PI road dies in xmlParserGrow ("Huge input
/// lookup", parserInternals.c:331-337) — the body's own cap (parser.c:5222-5227) is never reached
/// because the PI scan's CUR_CHAR grows at every buffer chunk. Probed.
#[test]
fn a_pi_body_one_past_the_cap_is_refused() {
    let s = format!("<a><?t {}?></a>\n", "x".repeat(crate::parse::TEXT_MAX + 1));
    assert!(stop_message(&s).contains("Huge input lookup"));
}

/// `--huge` lifts the PI cap to XML_MAX_HUGE_LENGTH (1e9) and disables the
/// lookup check, so the judge answers rc 0 on a body past TEXT_MAX.
#[test]
fn huge_lifts_the_pi_cap() {
    let opts = ParseOptions {
        huge: true,
        ..crate::parse::XSLT_PARSE_OPTIONS
    };
    let s = format!("<a><?t {}?></a>\n", "x".repeat(crate::parse::TEXT_MAX + 1));
    let doc = crate::parse::parse_at(s.as_bytes(), None, opts)
        .unwrap_or_else(|e| panic!("expected ok under --huge, got {e}"));
    let p = doc.children(root_element(&doc))[0];
    assert_eq!(
        doc.get(p).value.as_deref().map(str::len),
        Some(crate::parse::TEXT_MAX + 1)
    );
}
