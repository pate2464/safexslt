//! Tests: general.

use super::*;

#[test]
fn simple_document() {
    let doc = ok("<a>hello</a>");
    let a = root_element(&doc);
    assert_eq!(doc.get(a).kind, NodeKind::Element);
    assert_eq!(doc.get(a).name, "a");
    assert_eq!(doc.string_value(a), "hello");
    assert_eq!(doc.children(a).len(), 1);
    assert_eq!(doc.get(doc.children(a)[0]).kind, NodeKind::Text);
}

#[test]
fn empty_and_missing_root() {
    err("");
    err("   ");
    err("no root here");
    err("<a>"); // unterminated
    err("<a>text"); // premature end
}

/// The four PORTED sites answer [`Error::XmlBlock`]: the code is the parser's own (unchanged, so
/// nothing downstream sees a difference) and the rows are libxml2's `parser error :` block. PROBED
/// A1/A3/A4 and `probe2.py` B1-B12, `probe3.py` C1-C3.
///
/// These build the sheet with `parse` (NO base URI), so the prefix takes the
/// `Entity: line {n}: ` branch — the `{uri}:{line}: ` one is pinned by
/// [`parse_at`] below and by the difftest case.
#[test]
fn a_ported_parse_failure_carries_libxmlxs_error_block() {
    let block = |s: &str| match parse(s.as_bytes()) {
        Err(Error::XmlBlock(code, rows)) => (code, rows),
        other => panic!("expected XmlBlock, got {other:?} for {s:?}"),
    };

    // parser.c:10435-10438 — `CUR == 0` at offset 0: line 1, and `cur` IS the
    // buffer's NUL, so the window is EMPTY and the caret sits at column 0.
    let (code, rows) = block("");
    assert_eq!(code, "DOCUMENT_EMPTY");
    assert_eq!(
        rows,
        vec![
            "Entity: line 1: parser error : Document is empty".to_string(),
            String::new(),
            "^".to_string(),
        ]
    );

    // parser.c:10501-10505 — raised just past the prolog Misc, so at EOF here.
    let (code, rows) = block("<!-- c -->\n");
    assert_eq!(code, "DOCUMENT_EMPTY: start tag expected, '<' not found");
    assert_eq!(
        rows,
        vec![
            "Entity: line 2: parser error : Start tag expected, '<' not found".to_string(),
            String::new(),
            "^".to_string(),
        ]
    );

    // parser.c:9712-9719 — the RAW name and the line the element was pushed on.
    let (code, rows) = block("<doc><unclosed>\n");
    assert_eq!(code, "TAG_NOT_FINISHED: premature end of data");
    assert_eq!(
        rows,
        vec![
            "Entity: line 2: parser error : Premature end of data in tag unclosed line 1"
                .to_string(),
            String::new(),
            "^".to_string(),
        ]
    );

    // parser.c:10514 `xmlParserCheckEOF` — `cur` is wherever the parser stopped,
    // and `xmlParseMisc` already ate the trailing blanks.
    let (code, rows) = block("<doc/>\nhello\n");
    assert_eq!(code, "DOCUMENT_END: extra content after document element");
    assert_eq!(
        rows,
        vec![
            "Entity: line 2: parser error : Extra content at the end of the document".to_string(),
            "hello".to_string(),
            "^".to_string(),
        ]
    );
}

/// The reader goes on after a mistake in a DTD, and the first one names the failure.
#[test]
fn an_error_in_a_dtd_has_its_messages() {
    let Err(Error::XmlBlock(code, rows)) = parse(b"<!DOCTYPE a [<!ENTITY>]><a/>") else {
        panic!("expected an error with rows");
    };
    assert_eq!(code, "SPACE_REQUIRED");
    let told: Vec<_> = rows.iter().filter(|r| r.contains("error")).collect();
    assert_eq!(
        told,
        [
            "Entity: line 1: parser error : Space required after '<!ENTITY'",
            "Entity: line 1: parser error : xmlParseEntityDecl: no name",
            "Entity: line 1: parser error : internal error: xmlParseInternalSubset: \
             error detected in Markup declaration",
        ]
    );
}

/// parser.c:9629-9634 — the element's OWN prefix, `"Namespace prefix %s on
/// %s is not defined"`, with `cur` just past the QName (probe T1: column 7
/// of `<r><a:b></a:c></r>`). The block renders BEFORE the mismatch it does
/// not cause, and the reported CODE stays the mismatch's.
#[test]
fn an_undefined_prefix_block_precedes_the_failure_it_does_not_cause() {
    let (code, rows) = ns_block("<r><a:b></a:c></r>\n");
    assert_eq!(code, "TAG_NAME_MISMATCH");
    assert_eq!(
        rows,
        vec![
            "namespace error : Namespace prefix a on b is not defined".to_string(),
            "<r><a:b></a:c></r>".to_string(),
            "       ^".to_string(),
            "Entity: line 1: parser error : Opening and ending tag mismatch: b line 1 and c"
                .to_string(),
            "<r><a:b></a:c></r>".to_string(),
            "              ^".to_string(),
        ]
    );
}

/// The ERROR-level property itself: `xmlNsErr` clears `nsWellFormed`, NOT
/// `wellFormed`, so every one of these shapes PARSES and the tree is what an
/// undefined prefix leaves (the full qualified name, no binding). PROBED T8
/// and `probe1.py` N1/N2/N4: rc 0 with the transform's real output.
#[test]
fn an_undefined_prefix_does_not_make_the_document_unusable() {
    let doc = ok("<r><a:b/></r>");
    let r = root_element(&doc);
    let b = doc.children(r)[0];
    assert_eq!(doc.get(b).name, "a:b");
    assert!(
        doc.get(b).ns.is_none(),
        "an undefined prefix binds to nothing"
    );

    let doc = ok("<r a:b=\"1\"/>");
    let r = root_element(&doc);
    let atts = doc.attributes(r);
    assert_eq!(atts.len(), 1);
    assert_eq!(doc.get(atts[0]).name, "a:b");
    assert!(
        doc.get(atts[0]).ns.is_none(),
        "an undefined prefix binds to nothing"
    );

    // A colon in a PI target and a malformed QName are equally non-fatal:
    // the PI still lands and the fallback name is the whole qualified name.
    let doc = ok("<r><?xsl:foo?></r>");
    let r = root_element(&doc);
    assert_eq!(doc.children(r).len(), 1);
    assert_eq!(doc.get(doc.children(r)[0]).kind, crate::tree::NodeKind::Pi);
    let doc = ok("<r><:a/></r>");
    let r = root_element(&doc);
    assert_eq!(doc.get(doc.children(r)[0]).name, ":a");
}

/// `xmlParseQName` splits a malformed QName at its FIRST colon (parser.c:8824-8844:
/// `xmlBuildQName(rest, second)` re-joins under the SECOND segment while `*prefix = p` keeps the
/// FIRST), so a prefixed START tag plus a malformed END tag reports the END tag's split LOCAL name
/// ("b:c"), not the whole name ("p:b:c"). PROBED C2/C3/C4 and our probes.
#[test]
fn a_prefixed_start_with_a_malformed_end_reports_the_split_local() {
    let (code, rows) = ns_block("<r><p:a></p:b:c></r>\n");
    assert_eq!(code, "TAG_NAME_MISMATCH");
    assert_eq!(
        rows,
        vec![
            "namespace error : Namespace prefix p on a is not defined".to_string(),
            "<r><p:a></p:b:c></r>".to_string(),
            "       ^".to_string(),
            "namespace error : Failed to parse QName 'p:b:'".to_string(),
            "<r><p:a></p:b:c></r>".to_string(),
            "             ^".to_string(),
            "Entity: line 1: parser error : Opening and ending tag mismatch: a line 1 and b:c"
                .to_string(),
            "<r><p:a></p:b:c></r>".to_string(),
            "                ^".to_string(),
        ]
    );
}

/// libxml2's `xmlFatalErrMsg` only sets `wellFormed = 0`; the parser KEEPS GOING, so one document
/// answers SEVERAL `parser error :` blocks. PROBED R1/R2/R4/R5/R6/R7/R10/R12.
///
/// The C's shape is a FLAT content loop (`xmlParseContentInternal`,
/// parser.c:9852-9916): an end tag BELOW its own level is parsed by the
/// loop's `xmlParseElementEnd` and the loop continues, so the NEXT end tag is
/// compared against the NEXT open element. Our recursion is equivalent once
/// the mismatch RECORDS instead of returning `Err`.
#[test]
fn a_recovered_mismatch_records_one_block_per_hit() {
    let block = |s: &str| match parse(s.as_bytes()) {
        Err(Error::XmlBlock(code, rows)) => (code, rows),
        other => panic!("expected XmlBlock, got {other:?} for {s:?}"),
    };

    // R1 — `<r><a></b></c></r>`: mismatch a/b (caret 10), then the parent's
    // own end tag is compared against `r` → mismatch r/c (caret 14), then
    // `</r>` is left over → Extra content (caret 14). THREE blocks.
    let (code, rows) = block("<r><a></b></c></r>");
    assert_eq!(code, "TAG_NAME_MISMATCH");
    assert_eq!(
        rows,
        vec![
            "Entity: line 1: parser error : Opening and ending tag mismatch: a line 1 and b"
                .to_string(),
            "<r><a></b></c></r>".to_string(),
            "          ^".to_string(),
            "Entity: line 1: parser error : Opening and ending tag mismatch: r line 1 and c"
                .to_string(),
            "<r><a></b></c></r>".to_string(),
            "              ^".to_string(),
            "Entity: line 1: parser error : Extra content at the end of the document".to_string(),
            "<r><a></b></c></r>".to_string(),
            "              ^".to_string(),
        ]
    );

    // R2 — `<doc>\n<p>text</doc>\n</p>\n`: the nested `</doc>` is blamed on
    // `p` (line 2) and the leftover `</p>` on `doc` (line 1). TWO blocks, each
    // on its OWN line — the line is counted at that block's own `cur`.
    let (_, rows) = block("<doc>\n<p>text</doc>\n</p>");
    assert_eq!(
        rows,
        vec![
            "Entity: line 2: parser error : Opening and ending tag mismatch: p line 2 and doc"
                .to_string(),
            "<p>text</doc>".to_string(),
            "             ^".to_string(),
            "Entity: line 3: parser error : Opening and ending tag mismatch: doc line 1 and p"
                .to_string(),
            "</p>".to_string(),
            "    ^".to_string(),
        ]
    );

    // R12 — `<a></b></a>`: the root's end tag mismatches, and the SECOND `</a>`
    // is then Extra content at the same column.
    let (_, rows) = block("<a></b></a>");
    assert_eq!(rows.len(), 6);
    assert_eq!(
        rows[0],
        "Entity: line 1: parser error : Opening and ending tag mismatch: a line 1 and b"
    );
    assert_eq!(
        rows[3],
        "Entity: line 1: parser error : Extra content at the end of the document"
    );

    // R5 — `<r><a></b>\n`: after the recovery the walk runs out of input, so
    // the PARENT records `Premature end of data` for `r` (NOT for `a`, whose
    // end tag was consumed). The trailing LF puts `cur` on line 2 with an EMPTY
    // window — the EOF rule.
    let (_, rows) = block("<r><a></b>\n");
    assert_eq!(rows.len(), 6);
    assert_eq!(
        rows[3],
        "Entity: line 2: parser error : Premature end of data in tag r line 1"
    );
    assert_eq!(rows[4], String::new());
    assert_eq!(rows[5], "^");
}

#[test]
fn processing_instructions() {
    // libxml2 skips the blanks after the target before scanning content
    // (xmlParsePI: SKIP_BLANKS), so the content has no leading space.
    let doc = ok("<a><?target data?></a>");
    let a = root_element(&doc);
    let pi = doc.children(a)[0];
    assert_eq!(doc.get(pi).kind, NodeKind::Pi);
    assert_eq!(doc.get(pi).name, "target");
    assert_eq!(doc.get(pi).value.as_deref(), Some("data"));

    // trailing blanks inside the content ARE kept.
    let doc = ok("<a><?target data ?></a>");
    assert_eq!(
        doc.get(doc.children(root_element(&doc))[0])
            .value
            .as_deref(),
        Some("data ")
    );

    // '<?target?>' has NULL content, '<?target ?>' has empty content.
    let doc = ok("<a><?t?></a>");
    assert_eq!(doc.get(doc.children(root_element(&doc))[0]).value, None);
    let doc = ok("<a><?t ?></a>");
    assert_eq!(
        doc.get(doc.children(root_element(&doc))[0])
            .value
            .as_deref(),
        Some("")
    );

    ok("<a><?xml-stylesheet type=\"text/xsl\" href=\"s.xsl\"?></a>");
    err("<a><?xml foo?></a>"); // reserved name 'xml' → fatal
    // the target is the whole name, so `<?targetdata?>` is fine (NULL content);
    // a non-blank, non-`?>` character right after the target is fatal.
    ok("<a><?targetdata?></a>");
    err("<a><?target\"x\"?></a>");
}

#[test]
fn href_charset_rejections() {
    // An xsl:import/xsl:include href must PARSE as a URI reference
    // or xmlBuildURI returns NULL (uri-2.11.9.c:1925-1931 — the `goto done`
    // is BEFORE the scheme shortcut at :1932-1938 and BEFORE the
    // xmlSaveUri(ref) retry a BASE failure takes at :1947-1951), and
    // imports.c:137-140/227-230 raise `invalid URI reference`. The task's
    // characters are all outside pchar, so the reference is rejected. The
    // oracle's 2.11.9 xmlParse3986URIReference (uri-2.11.9.c:913) uses the
    // SAME grammar as uri_reference_is_valid: absolute-then-relative, both
    // requiring full consumption (:852 absolute, :894 relative).
    for v in [
        "C:\\Users\\x\\imp.xsl", // Windows path, backslash
        "sub\\imp.xsl",          // relative, backslash
        "a b.xsl",               // space
        "a{b.xsl",               // '{'
        "a|b.xsl",               // '|'
        "a^b.xsl",               // '^'
        "urn:café",              // non-ASCII byte
    ] {
        assert!(!uri_reference_is_valid(v), "expected invalid: {v}");
    }
    // Ordinary hrefs still pass — no regression for the corpus.
    for v in [
        "imp.xsl",
        "sub/imp.xsl",
        "http://x/imp.xsl",
        "C:/x/imp.xsl", // drive letter + '/' parses as scheme C:
        "C:x",          // drive-relative parses as scheme C: + path x
    ] {
        assert!(uri_reference_is_valid(v), "expected valid: {v}");
    }
}

#[test]
fn ext_doc_compute_filename() {
    // xsltDocumentElem's filename computation (transform.c:3468-3477) with
    // a NULL base — libxml2 2.11.9's xmlBuildURI (uri.c:1903): empty →
    // None; a parseable reference → as-is; a parse failure → the
    // xmlURIEscapeStr(":/.?,") retry (probe 2 round 3: p<2.xml →
    // p%3C2.xml; probe 41 round 1: C:/... kept as-is).
    assert_eq!(compute_filename_with_base("", None), None);
    assert_eq!(
        compute_filename_with_base("p1.xml", None).as_deref(),
        Some("p1.xml")
    );
    assert_eq!(
        compute_filename_with_base("../../../target/x.xml", None).as_deref(),
        Some("../../../target/x.xml")
    );
    assert_eq!(
        compute_filename_with_base("C:/Users/x/p.xml", None).as_deref(),
        Some("C:/Users/x/p.xml")
    );
    assert_eq!(
        compute_filename_with_base("p<2.xml", None).as_deref(),
        Some("p%3C2.xml")
    );
    // A space: the oracle's 2.11.9 parser ACCEPTS it (probe 18 round 1
    // wrote " pw18.xml " verbatim); our 2.16.0-based acceptance escapes it
    // — same success/failure, different name (unobservable).
    assert_eq!(
        compute_filename_with_base("a b", None).as_deref(),
        Some("a%20b")
    );
}

// -- xsltCheckWrite's directory creation (security.c:261-405) -----

#[test]
fn parser_get_directory_takes_the_last_separator() {
    // xmlIO.c:3711-3719 — the scan runs from the END, so the LAST separator
    // wins, and a separator as the FIRST byte yields it ALONE (`dir[1] = 0`).
    assert_eq!(
        parser_get_directory("o.xml").unwrap(),
        std::env::current_dir().unwrap().to_string_lossy()
    );
    assert_eq!(parser_get_directory("sub/o.xml").unwrap(), "sub");
    assert_eq!(parser_get_directory("a/b/c/d.xml").unwrap(), "a/b/c");
    assert_eq!(parser_get_directory("/o.xml").unwrap(), "/");
    assert_eq!(parser_get_directory("/").unwrap(), "/");
    assert_eq!(parser_get_directory("sub/").unwrap(), "sub");
    // A name with NO separator gets the cwd, never NULL (:3721-3724).
    assert!(parser_get_directory("").is_some());
    if cfg!(windows) {
        // IS_XMLPGD_SEP counts '\' too (:3704).
        assert_eq!(parser_get_directory("sub\\dir\\o.xml").unwrap(), "sub\\dir");
    }
}

#[test]
fn parser_get_directory_cuts_the_name_at_1023_bytes() {
    // 2.11.9 xmlIO.c:3709-3710 — `strncpy(dir, filename, 1023); dir[1023] = 0`,
    // so the scan (:3711-3715) sees the FIRST 1023 BYTES only: a separator at
    // byte 1022 is found, the one AT byte 1023 is overwritten by the NUL.
    let cwd = std::env::current_dir()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    // A separator AT byte 1023 is cut away: the buffer holds 1023 'a' and no
    // separator, so the name reads as separator-less -> the cwd (:3721-3724).
    let past = format!("{}{}", "a".repeat(1023), "/out.xml");
    assert_eq!(parser_get_directory(&past).unwrap(), cwd);
    // One byte EARLIER the separator IS inside the window -> those 1022 bytes.
    let before = format!("{}{}", "a".repeat(1022), "/out.xml");
    assert_eq!(parser_get_directory(&before).unwrap(), "a".repeat(1022));
    // The cut counts BYTES: a 2-byte character straddling byte 1023 leaves its
    // second half outside, and the separator past it is still hidden.
    let split = format!("{}é/out.xml", "x".repeat(1022));
    assert_eq!(split.len(), 1032); // 1022 + 2 (é) + 8 ("/out.xml")
    assert_eq!(parser_get_directory(&split).unwrap(), cwd);
    // A SHORT dir before the cut wins over the 1100-byte tail: "s" is scanned.
    let short = format!("s/{}out.xml", "a".repeat(1100));
    assert_eq!(parser_get_directory(&short).unwrap(), "s");
}

#[test]
fn depth_limit() {
    // 257 nested elements are fine; the 258th is rejected (parser.c:9737).
    let nested = |n: usize| {
        let mut s = String::new();
        for i in 0..n {
            s.push_str(&format!("<e{i}>"));
        }
        for i in (0..n).rev() {
            s.push_str(&format!("</e{i}>"));
        }
        s
    };
    ok(&nested(257));
    err(&nested(258));
}

/// "HTML" resolves to a handler whose input function is NULL, so the
/// conversion fails on EVERY byte (encoding.c:1367 + :2062).
#[test]
fn the_html_handler_never_converts() {
    let bytes = b"<a>hi</a>\n".to_vec();
    assert!(parse_at(&bytes, None, XSLT_PARSE_OPTIONS).is_ok());
    assert!(parse_at_encoded(&bytes, None, XSLT_PARSE_OPTIONS, Some("HTML")).is_err());
}

#[test]
fn nested_structure() {
    let doc = ok("<root><a/><b>text</b></root>");
    let root = root_element(&doc);
    assert_eq!(doc.children(root).len(), 2);
    assert_eq!(doc.get(doc.children(root)[0]).name, "a");
    assert_eq!(doc.get(doc.children(root)[1]).name, "b");
    assert_eq!(doc.string_value(root), "text");
}

#[test]
fn character_classes() {
    assert!(is_name_start('a'));
    assert!(is_name_start('_'));
    assert!(is_name_start(':'));
    assert!(is_name_start('é'));
    assert!(!is_name_start('1'));
    assert!(!is_name_start('-'));
    assert!(!is_name_start(' '));
    assert!(is_name_char('-'));
    assert!(is_name_char('.'));
    assert!(is_name_char('1'));
    assert!(!is_ncname_start(':'));
    assert!(!is_ncname_char(':'));
    assert!(is_char(0x20));
    assert!(is_char(0x7F));
    assert!(!is_char(0x0));
    assert!(!is_char(0x8));
    assert!(!is_char(0xD800));
    assert!(!is_char(0xFFFE));
    assert!(is_char(0x10000));
    assert!(is_blank(' '));
    assert!(is_blank('\t'));
    assert!(is_blank('\n'));
    assert!(!is_blank('\u{b}'));
    assert!(is_byte_char('\u{7f}'));
    assert!(!is_byte_char('\u{8}'));
}

#[test]
fn nodes_built_outside_a_parse_carry_no_line() {
    // libxml2 zero-fills every node its tree builders create outside a
    // parse (xmlNewDoc / xmlNewDocNode) — which is what a result tree is —
    // so `saxon:line-number` answers 0/-1 for them, never a real line.
    let mut doc = Document::new();
    let root = doc.root();
    assert_eq!(doc.get(root).line, 0);
    let e = doc.new_element(root, "x");
    assert_eq!(doc.get(e).line, 0);
    let t = doc.push_text(e, "text");
    assert_eq!(doc.get(t).line, 0);
}

#[test]
fn runs_of_characters_become_the_same_text() {
    for text in [
        "",
        "a",
        "xsl:value-of",
        "\u{7f}\t\n",
        "Stra\u{df}e",
        "a\u{20ac}\u{1d11e}b",
    ] {
        let run: Vec<char> = text.chars().collect();
        let copied = string_of(&run);
        assert_eq!(copied, text);
        assert_eq!(copied.capacity(), text.len());
    }
}
