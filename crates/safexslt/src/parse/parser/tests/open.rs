//! Tests: open.

use super::*;

#[test]
fn uri_unescape_decodes_percent_triples() {
    // xmlURIUnescapeString (uri.c:1580-1625).
    assert_eq!(uri_unescape("doc%5Ffile.xml"), "doc_file.xml");
    assert_eq!(uri_unescape("xpointer(foo%7Cbar)"), "xpointer(foo|bar)");
    // Upper and lower hex both work (is_hex, uri.c:1559-1565).
    assert_eq!(uri_unescape("%61%62%63"), "abc");
    assert_eq!(uri_unescape("%6A%6B"), "jk");
    // A literal character is copied; the result never grows.
    assert_eq!(uri_unescape("plain.xml"), "plain.xml");
    assert_eq!(uri_unescape(""), "");
}

#[test]
fn uri_unescape_keeps_an_incomplete_tail_literal() {
    // The guard is `len > 2` (uri.c:1598): THREE bytes must remain, so a
    // trailing `%4` or `%` is copied rather than decoded or dropped.
    assert_eq!(uri_unescape("a%4"), "a%4");
    assert_eq!(uri_unescape("a%"), "a%");
    assert_eq!(uri_unescape("%"), "%");
    assert_eq!(uri_unescape("%41"), "A"); // exactly 3 bytes -> decoded
    // A `%` followed by a non-hex character is copied and the scan resumes
    // after the `%` alone (uri.c:1620).
    assert_eq!(uri_unescape("%zz"), "%zz");
    assert_eq!(uri_unescape("a%zb"), "a%zb");
    assert_eq!(uri_unescape("%2%20"), "%2 "); // only the second pair decodes
    assert_eq!(uri_unescape("100%"), "100%");
}

/// parser.c:5067-5069 — ANY PI target holding a colon, `"colons are
/// forbidden from PI names '%s'"`, at `cur` just past the target. PROBED T6
/// (column 12 of `<r><?xsl:foo?></c>`), `probe1.py` N7 and `probe2.py` P8 on
/// the stylesheet road.
#[test]
fn a_colon_in_a_pi_target_records_its_block() {
    let (code, rows) = ns_block("<r><?xsl:foo?></c>\n");
    assert_eq!(code, "TAG_NAME_MISMATCH");
    assert_eq!(
        &rows[0..3],
        [
            "namespace error : colons are forbidden from PI names 'xsl:foo'",
            "<r><?xsl:foo?></c>",
            "            ^",
        ]
    );
}

/// `xmlParsePITarget`'s reserved road. PROBED A1/A2/A6 and `probe3.py` P3/P9/P10: the caret sits
/// just past the target NAME (`xmlParseName` consumed it), the block is the THREE-row
/// `xmlFatalErrMsg` shape, and every other 4-character spelling takes `xmlFatalErr(ctxt, code,
/// NULL)` and answers the TABLE's text instead (parser-2.11.9.c:331-333, "Invalid PI name").
#[test]
fn a_reserved_pi_target_records_libxmlxs_block() {
    let block = |s: &str| match parse(s.as_bytes()) {
        Err(Error::XmlBlock(code, rows)) => (code, rows),
        other => panic!("expected XmlBlock, got {other:?} for {s:?}"),
    };

    // parser.c:5049-5053 — exactly `xml`, `cur` just past the name (column 5
    // of line 2: `<`, `?`, then `xml`).
    let (code, rows) = block("<doc/>\n<?xml version=\"1.0\"?>\n");
    assert_eq!(code, "RESERVED_XML_NAME");
    assert_eq!(
            rows,
            vec![
                "Entity: line 2: parser error : XML declaration allowed only at the start of the document"
                    .to_string(),
                "<?xml version=\"1.0\"?>".to_string(),
                "     ^".to_string(),
            ]
        );

    // parser.c:5054-5056 — `<?XML?>`, `<?Xml?>` and `<?xMl?>` all answer the
    // TABLE's text for the same code, with the window the PI's own line.
    for (shape, window) in [
        ("<doc/>\n<?XML?>\n", "<?XML?>"),
        ("<doc/>\n<?Xml?>\n", "<?Xml?>"),
        ("<doc/>\n<?xMl?>\n", "<?xMl?>"),
    ] {
        let (code, rows) = block(shape);
        assert_eq!(code, "RESERVED_XML_NAME", "{shape:?}");
        assert_eq!(
            rows,
            vec![
                "Entity: line 2: parser error : Invalid PI name".to_string(),
                window.to_string(),
                "     ^".to_string(),
            ],
            "{shape:?}"
        );
    }
}

/// The reserved PI road RECORDS and does NOT abort, so the walk goes on and prints one block per
/// hit plus whatever it reaches next. PROBED G1/G5/I2 and `probe3.py` P1/P7: `xmlFatalErrMsg` only
/// clears `wellFormed`, `xmlParseMisc`'s loop keeps turning and `xmlParseDocument` answers -1 on
/// `!wellFormed` (parser.c:10856).
#[test]
fn a_reserved_pi_target_keeps_the_walk_going() {
    let block = |s: &str| match parse(s.as_bytes()) {
        Err(Error::XmlBlock(_code, rows)) => rows,
        other => panic!("expected XmlBlock, got {other:?} for {s:?}"),
    };
    let decl =
        "Entity: line 1: parser error : XML declaration allowed only at the start of the document";

    // probe G5/P1 — TWO reserved PIs in the prolog, then "Start tag expected"
    // at EOF (column 14 = the buffer length, the whole line is the window).
    assert_eq!(
        block("<?xml?><?xml?>"),
        vec![
            decl.to_string(),
            "<?xml?><?xml?>".to_string(),
            "     ^".to_string(),
            decl.to_string(),
            "<?xml?><?xml?>".to_string(),
            "            ^".to_string(),
            "Entity: line 1: parser error : Start tag expected, '<' not found".to_string(),
            "<?xml?><?xml?>".to_string(),
            "              ^".to_string(),
        ]
    );

    // probe I2 — the same road fires from inside the DOCTYPE's internal
    // subset, because `parse_pi_content` is shared.
    let rows = block("<!DOCTYPE r [<?xml?>]>\n<r/>");
    assert_eq!(rows[0], decl);
    assert_eq!(rows[1], "<!DOCTYPE r [<?xml?>]>");
    assert_eq!(rows[2], "                  ^");
    assert_eq!(rows.len(), 3);
}

/// libxml2's end-tag FAST PATH (`xmlParseQNameAndCompare`, parser.c:8878-8896) compares the end
/// tag's raw text against `prefix:local` WITHOUT calling `xmlParseQName`, so an end tag that
/// repeats a malformed start tag's `prefix:local` EXACTLY raises NO `Failed to parse QName` block.
/// PROBED F1/F2: F1 answers THREE blocks (two namespace + extra content); without the fast path the
/// end tag would add a FOURTH.
#[test]
fn the_end_tag_fast_path_suppresses_the_qname_block_on_an_exact_match() {
    let (code, rows) = ns_block("<r><a:b:c></a:b:c></r>x\n");
    assert_eq!(code, "DOCUMENT_END: extra content after document element");
    assert_eq!(
        rows,
        vec![
            "namespace error : Failed to parse QName 'a:b:'".to_string(),
            "<r><a:b:c></a:b:c></r>x".to_string(),
            "       ^".to_string(),
            "namespace error : Namespace prefix a on b:c is not defined".to_string(),
            "<r><a:b:c></a:b:c></r>x".to_string(),
            "         ^".to_string(),
            "Entity: line 1: parser error : Extra content at the end of the document".to_string(),
            "<r><a:b:c></a:b:c></r>x".to_string(),
            "                      ^".to_string(),
        ]
    );
}

#[test]
fn a_loader_gets_the_name_with_its_escapes() {
    // `xmlSaveUri` writes the result of `xmlBuildURI` (uri.c:2142): `document('a%20b.xml')` opens a file of exactly
    // that name when there is one, and only then `a b.xml`.
    assert_eq!(resolved("a%20b.xml", Some("d/s.xsl")), "d/a%20b.xml");
    assert_eq!(resolved("a%E9.xml", Some("d/s.xsl")), "d/a%E9.xml");
    assert_eq!(resolved("a%20b.xml", None), "a%20b.xml");
    // The fragment of the base is dropped, its query is not.
    assert_eq!(resolved("", Some("d/s.xsl?q#f")), "d/s.xsl?q");
    assert_eq!(resolved("#g", Some("d/s.xsl?q#f")), "d/s.xsl?q#g");
    assert_eq!(resolved("?r", Some("d/s.xsl?q#f")), "d/s.xsl?r");
    // Nothing to resolve.
    assert_eq!(build_uri("", None), None);
    assert_eq!(build_uri("", Some("a b")), None);
    assert_eq!(build_uri("a b", Some("d/")), None);
    assert_eq!(build_uri("sub\\x", Some("d/")), None);
}

#[test]
fn ext_doc_output_uri_to_path() {
    // xmlFileOpenW (2.11.9 xmlIO.c:884-922) — the
    // translation the OUTPUT open runs. Two case-insensitive prefixes only,
    // and on _WIN32 the remainder starts AFTER the whole prefix.
    assert_eq!(output_uri_to_path("out.xml"), "out.xml");
    assert_eq!(output_uri_to_path("sub/out.xml"), "sub/out.xml");
    // NO `file:/` arm (:894-907): the name is verbatim, unlike uri_to_path.
    assert_eq!(output_uri_to_path("file:/o.txt"), "file:/o.txt");
    assert_eq!(output_uri_to_path("file:relative.xml"), "file:relative.xml");
    assert_eq!(output_uri_to_path("http://h/o.txt"), "http://h/o.txt");
    assert_eq!(output_uri_to_path("C:/o.txt"), "C:/o.txt");
    // The two prefixes, matched case-insensitively over 17 and 8 bytes.
    if cfg!(windows) {
        assert_eq!(output_uri_to_path("file:///o.txt"), "o.txt");
        assert_eq!(output_uri_to_path("file://localhost/o.txt"), "o.txt");
        assert_eq!(output_uri_to_path("FILE:///O.TXT"), "O.TXT");
        assert_eq!(output_uri_to_path("File://LocalHost/o.txt"), "o.txt");
        // Exactly the prefix → the empty remainder.
        assert_eq!(output_uri_to_path("file:///"), "");
        assert_eq!(output_uri_to_path("file://localhost/"), "");
        // NO drive-letter rule, and NO %XX decoding here.
        assert_eq!(output_uri_to_path("file:///C:/x/o.xml"), "C:/x/o.xml");
        assert_eq!(
            output_uri_to_path("file:///my%20dir/o.xml"),
            "my%20dir/o.xml"
        );
        // A short name never matches a long prefix (xmlStrncasecmp stops at
        // the NUL), so "file://" is verbatim.
        assert_eq!(output_uri_to_path("file://o.txt"), "file://o.txt");
    } else {
        assert_eq!(output_uri_to_path("file:///o.txt"), "/o.txt");
        assert_eq!(output_uri_to_path("file://localhost/o.txt"), "/o.txt");
        assert_eq!(output_uri_to_path("FILE:///O.TXT"), "/O.TXT");
        assert_eq!(output_uri_to_path("file:///"), "/");
        assert_eq!(output_uri_to_path("file:///C:/x/o.xml"), "/C:/x/o.xml");
    }
}

/// A resource the `--path` retry found carries the CANDIDATE as its name, and that name is what
/// libxml2 stamps the sub-document with (parserInternals.c:1587), so it is the base every later
/// system id inside the file resolves against (SAX2.c:522-528). Probed.
#[test]
fn load_resource_under_a_path_carries_the_candidate() {
    let dir = scratch("load_res_path");
    let res = dir.join("res");
    std::fs::create_dir_all(&res).unwrap();
    std::fs::write(res.join("t.dtd"), b"<!ENTITY e \"v\">").unwrap();
    crate::parse::search::set_search_paths(vec![res.to_string_lossy().into_owned()]);
    let (name, text) = load_resource(Some("t.dtd"), None, false).unwrap().unwrap();
    crate::parse::search::set_search_paths(Vec::new());
    assert_eq!(text, "<!ENTITY e \"v\">");
    // The candidate is `paths[i] + "/" + lastsegment`, un-resolved.
    assert_eq!(name, format!("{}/t.dtd", res.to_string_lossy()));
}

/// an external subset found under a `--path` entry resolves its OWN relative ids against the
/// CANDIDATE, not against the name that was asked for. The judge answers `res/inner.ent`
/// (`<out>B</out>`).
#[test]
fn external_subset_under_a_path_resolves_against_the_candidate() {
    let dir = scratch("ext_path_base");
    let res = dir.join("res");
    std::fs::create_dir_all(&res).unwrap();
    std::fs::write(res.join("t.dtd"), b"<!ENTITY % pe SYSTEM \"pe.ent\">%pe;").unwrap();
    std::fs::write(res.join("pe.ent"), b"<!ENTITY e \"under-res\">").unwrap();
    // A DECOY in the base's own directory: the asked-for name would find
    // this one instead (parser.c:13610 hands the loader `sub.dtd`).
    write_file(&dir, "pe.ent", "<!ENTITY e \"at-base\">");
    crate::parse::search::set_search_paths(vec![res.to_string_lossy().into_owned()]);
    let base = dir.join("doc.xml");
    let (_doc, dtd) = parse_at_ok("<!DOCTYPE a SYSTEM \"t.dtd\"><a/>", base.to_str().unwrap());
    crate::parse::search::set_search_paths(Vec::new());
    assert!(
        matches!(&dtd.entities["e"], EntityDecl::InternalGeneral(v) if v == "under-res"),
        "{:?}",
        dtd.entities.get("e")
    );
}

#[test]
fn input_open_translation() {
    // The INPUT open is `xmlFileOpen` (2.11.9 xmlIO.c:857-872) — `xmlFileOpen_real`'s 17/8/6-byte
    // prefixes with the remainder starting AFTER the whole prefix on _WIN32, plus the UNESCAPED
    // retry. Probed: 18 DIFF of 24 before the fix. _WIN32: the remainder starts AFTER the WHOLE
    // prefix (:814/:820/:827), so `file:///sub/x` names `sub/x` — RELATIVE TO THE CWD; elsewhere
    // the leading slash STAYS (:816/:822/:829).
    if cfg!(windows) {
        assert_eq!(file_open_path("file:///sub/x"), "sub/x");
        assert_eq!(file_open_path("FILE:///sub/x"), "sub/x");
        assert_eq!(file_open_path("file://localhost/sub/x"), "sub/x");
        assert_eq!(file_open_path("file://LOCALHOST/sub/x"), "sub/x");
        assert_eq!(file_open_path("file:/sub/x"), "sub/x");
        // only the 6-byte `file:/` arm matches, so the slash STAYS
        assert_eq!(file_open_path("file://sub/x"), "/sub/x");
    } else {
        assert_eq!(file_open_path("file:///sub/x"), "/sub/x");
        assert_eq!(file_open_path("FILE:///sub/x"), "/sub/x");
        assert_eq!(file_open_path("file://localhost/sub/x"), "/sub/x");
        assert_eq!(file_open_path("file://LOCALHOST/sub/x"), "/sub/x");
        assert_eq!(file_open_path("file:/sub/x"), "/sub/x");
        // only the 6-byte `file:/` arm matches — it leaves TWO slashes here
        assert_eq!(file_open_path("file://sub/x"), "//sub/x");
    }
    // no prefix at all: the name itself
    assert_eq!(file_open_path("sub/x"), "sub/x");
    assert_eq!(file_open_path("file:relative.xml"), "file:relative.xml");
    assert_eq!(file_open_path("file:"), "file:");
    // `xmlStrncasecmp` stops at the NUL, so a name SHORTER than a prefix
    // never matches it
    assert_eq!(file_open_path("file"), "file");

    let dir = scratch("m211ax_open");
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    write_file(&dir, "sub/inc.xsl", "IMP");
    write_file(&dir, "sub/in c.xsl", "IMP");
    let abs = dir.to_str().unwrap().replace('\\', "/");
    // the RAW name first (:862) — all three forms reach the same file
    assert_eq!(
        read_local(&format!("file:///{abs}/sub/inc.xsl")).as_deref(),
        Some(&b"IMP"[..])
    );
    assert_eq!(
        read_local(&format!("file:/{abs}/sub/inc.xsl")).as_deref(),
        Some(&b"IMP"[..])
    );
    assert_eq!(
        read_local(&format!("FILE://LOCALHOST/{abs}/sub/inc.xsl")).as_deref(),
        Some(&b"IMP"[..])
    );
    // the unescape RETRY (:864-866): %20 and %2F are decoded and the prefix
    // strip runs AGAIN on the unescaped name
    assert_eq!(
        read_local(&format!("file:///{abs}/sub/in%20c.xsl")).as_deref(),
        Some(&b"IMP"[..])
    );
    assert_eq!(
        read_local(&format!("file:///{abs}/sub%2Fin%20c.xsl")).as_deref(),
        Some(&b"IMP"[..])
    );
    // a name with nothing to unescape is not retried with a different string
    assert!(read_local(&format!("file:///{abs}/nodir9/x")).is_none());
    // a non-`file` scheme is None — no network (D5)
    assert!(read_local("http://example.invalid/x").is_none());
}

#[test]
fn build_uri_percent_unescapes_the_reference() {
    // Difftest probes: own/import-escape
    // (%2E in an @href) and own/import-base-escape (%5F in an
    // xml:base). A %-escape in the reference is decoded before the merge.
    assert_eq!(resolved("inc%2Exsl", Some("dir/base.xsl")), "dir/inc.xsl");
    assert_eq!(resolved("sub%5F", Some("dir/base.xsl")), "dir/sub_");
    // %2F is '/', so the decoded reference contributes a path segment.
    assert_eq!(resolved("a%2Fb.xsl", Some("dir/")), "dir/a/b.xsl");
    // An absolute-path reference is unescaped before the step-5 test.
    assert_eq!(resolved("/a%2Eb.xml", Some("dir/base.xsl")), "/a.b.xml");
    // The SCHEME is tested on the RAW string, so a scheme-bearing reference
    // is returned VERBATIM and is never unescaped (xmlParseURISafe
    // uri.c:962-984).
    assert_eq!(
        resolved("http://x/a%20b.xml", Some("dir/")),
        "http://x/a%20b.xml"
    );
    assert_eq!(resolved("C:/x%20y.xml", Some("dir/")), "C:/x%20y.xml");
    // `%66ile:` is no scheme, and then a colon in its first segment makes it no reference at all (uri.c:709).
    assert_eq!(build_uri("%66ile:///x", Some("dir/base.xsl")), None);
}

#[test]
fn build_relative_uri_a_base_without_a_path() {
    // :2249-2252 — a base with NO path hands the reference's path over RAW
    // (2.11.9 jumps straight to `done`; the 2.16 rewrite escapes it).
    assert_eq!(
        build_relative_uri("file:/a/b.xml", Some("file:")),
        Some("/a/b.xml".into())
    );
    // :2308-2311 — "foo/" against "foo/bar" is "./".
    assert_eq!(
        build_relative_uri("file:/a/b/", Some("file:/a/b/c.xsl")),
        Some("./".into())
    );
}

#[test]
fn canonic_path_forms() {
    // xmlCanonicPath (uri-2.11.9.c:2395) gives a file input its name. Only a Windows build turns a
    // `Drive:\...` path into the one-slash `file:/Drive:/...` form (xmlSaveUri's file special case,
    // uri-2.11.9.c:1227-1241) and other backslashes into slashes.
    let on_windows = [
        ("C:\\Users\\x\\style.xsl", "file:/C:/Users/x/style.xsl"),
        ("C:\\a\\b.xsl", "file:/C:/a/b.xsl"),
        (
            "C:/My files/it's (1).xsl",
            "file:/C:/My%20files/it's%20(1).xsl",
        ),
        ("C:\\50%\\a#b[1].xsl", "file:/C:/50%25/a%23b%5B1%5D.xsl"),
        ("sub\\import.xsl", "sub/import.xsl"),
    ];
    for (path, uri) in on_windows {
        let expected = if cfg!(windows) { uri } else { path };
        assert_eq!(canonic_path(path), expected);
    }
    // Already a URI → unchanged.
    assert_eq!(canonic_path("C:/Users/x/style.xsl"), "C:/Users/x/style.xsl");
    assert_eq!(canonic_path("data.xml"), "data.xml");
    assert_eq!(canonic_path("http://x/a.xsl"), "http://x/a.xsl");
    // A relative name keeps its space: messages show the name as it was typed.
    assert_eq!(canonic_path("my files/a.xsl"), "my files/a.xsl");
    // `\\?\` long-path prefix is kept verbatim (uri-2.11.9.c:2420).
    assert_eq!(canonic_path("\\\\?\\C:\\a\\b"), "\\\\?\\C:\\a\\b");
    // A leading `//` (not `///`) loses one slash, then parses as a URI.
    assert_eq!(canonic_path("//server/share"), "/server/share");
}

/// The address of a document is a URI even if its file name is none, or nothing could be found
/// relative to it (SAX2.c:1009).
#[test]
fn the_address_of_a_document_in_a_folder_with_a_space_is_escaped() {
    let doc = parse_at(b"<a/>", Some("my files/a.xml"), XSLT_PARSE_OPTIONS).unwrap();
    assert_eq!(doc.url.as_deref(), Some("my%20files/a.xml"));
    let base = doc.url.as_deref();
    assert_eq!(
        build_uri("b.xml", base).as_deref(),
        Some("my%20files/b.xml")
    );
}

#[test]
fn path_to_uri_fixup_values() {
    // xmlPathToURI (uri-2.11.9.c:2536-2575), the conversion xmlNodeSetBase applies to every value
    // it writes. A value that parses stands verbatim on EVERY platform (uri-2.11.9.c:2545-2548).
    // The tail is PLATFORM-SPLIT (the C's `#if defined(_WIN32)`, uri-2.11.9.c:2552-2568): the
    // WINDOWS judge answers the five transformed forms below; the LINUX judge percent-escapes the
    // verbatim canonic path instead (cases `xinclude-base-drive`, `xinclude-base-protocol`).
    if cfg!(windows) {
        assert_eq!(path_to_uri("C:\\sub"), "file:/C:/sub");
        assert_eq!(path_to_uri("sub\\x"), "sub/x");
        assert_eq!(path_to_uri("C:\\sub\\"), "file:/C:/sub/");
        assert_eq!(path_to_uri("ab://c?d e"), "ab://c?d%20e");
        // A `\\?\` long path: canonic keeps it verbatim, the conversion turns
        // its backslashes, and the path branch escapes '?' and ':'.
        assert_eq!(path_to_uri("\\\\?\\C:\\a"), "//%3F/C%3A/a");
    } else {
        // Linux: no early return, no backslash conversion; xmlSaveUri escapes the
        // verbatim canonic path (uri-2.11.9.c:1242-1260), so '\' → %5C and ':' →
        // %3A. `ab://c?d e` first passes the COMMON "://" escape branch (→
        // `ab://c?d%20e`), and the path branch then escapes its `%` to `%25`.
        assert_eq!(path_to_uri("C:\\sub"), "C%3A%5Csub");
        assert_eq!(path_to_uri("sub\\x"), "sub%5Cx");
        assert_eq!(path_to_uri("C:\\sub\\"), "C%3A%5Csub%5C");
        assert_eq!(path_to_uri("ab://c?d e"), "ab%3A//c%3Fd%2520e");
        assert_eq!(path_to_uri("\\\\?\\C:\\a"), "%5C%5C%3F%5CC%3A%5Ca");
    }
    // Common to both platforms.
    assert_eq!(path_to_uri("a b"), "a%20b");
    assert_eq!(path_to_uri("sub/"), "sub/");
    assert_eq!(path_to_uri("C:/sub"), "C:/sub");
    assert_eq!(path_to_uri("nodir"), "nodir");
    assert_eq!(path_to_uri(""), "");
    assert_eq!(path_to_uri("sub/a.xml"), "sub/a.xml");
    // The final road re-serialises byte-wise: a non-ASCII character the
    // parse rejects comes back as its UTF-8 percent-escapes (uri-2.11.9.c
    // :1242-1260) — which is what makes the judge's `%C3%A9` base match.
    assert_eq!(path_to_uri("sub/\u{e9}x/"), "sub/%C3%A9x/");
}

#[test]
fn entities_never_come_from_standard_input() {
    assert_eq!(not_stdin("-"), "./-");
    assert_eq!(not_stdin("a-"), "a-");
    // There is no such file, so the reference is left out.
    let doc = parse(b"<!DOCTYPE r [<!ENTITY e SYSTEM '-'>]><r>a&e;b</r>").unwrap();
    let r = doc.children(doc.root())[0];
    assert_eq!(doc.string_value(r), "ab");
}
