//! Tests: chars.

use super::*;

#[test]
fn uri_unescape_does_not_rescan_and_is_lossy_on_bad_utf8() {
    // A decoded '%' is NOT re-scanned: the scan jumps by 3 (uri.c:1614).
    assert_eq!(uri_unescape("a%25b"), "a%b");
    assert_eq!(uri_unescape("a%2525b"), "a%25b");
    // libxml2 keeps the raw byte; we must return a String, so an escape
    // that yields invalid UTF-8 becomes U+FFFD (documented divergence).
    assert_eq!(uri_unescape("%C3"), "\u{FFFD}");
    assert_eq!(uri_unescape("%C3%A9"), "é"); // a complete two-byte sequence
    assert_eq!(uri_unescape("%C3%29"), "\u{FFFD})"); // 0x29 is not a continuation
}

#[test]
fn output_unescaped_name_is_the_open_first_candidate() {
    // xmlIO-2.11.9.c:2638-2650. A scheme-less name
    // that PARSES is unescaped, so the escape retry inside compute_filename
    // ("a b" → "a%20b") is undone again at the open.
    assert_eq!(output_unescaped_name("a%20b").as_deref(), Some("a b"));
    assert_eq!(output_unescaped_name("o.txt").as_deref(), Some("o.txt"));
    assert_eq!(output_unescaped_name("%2D").as_deref(), Some("-"));
    // Another scheme keeps its escapes (:2648-2649, xmlStrEqual "file").
    assert_eq!(output_unescaped_name("C:/x%20y.xml"), None);
    assert_eq!(output_unescaped_name("http://h/a%20b"), None);
    // The scheme test is CASE-SENSITIVE: xmlParse3986Scheme never lower-cases.
    assert_eq!(output_unescaped_name("FILE:o%20x.xml"), None);
    assert_eq!(
        output_unescaped_name("file:o%20x.xml").as_deref(),
        Some("file:o x.xml")
    );
    // A name that does not parse is never unescaped (puri == NULL).
    assert_eq!(output_unescaped_name("a b"), None);
    assert_eq!(output_unescaped_name(" -"), None);
}

/// With a base URI the prefix carries the CANONICALIZED document
/// URL (probe B10: an absolute Windows path answers `file:/C:/…`), and the
/// window + caret are computed from the failure offset (probe B5: the caret
/// sits ONE column past the last consumed character).
#[test]
fn the_block_prefix_is_the_canonical_document_url() {
    let name = if cfg!(windows) {
        "file:/C:/tmp/style.xsl"
    } else {
        "C:\\tmp\\style.xsl"
    };
    let err = parse_at(
        "<doc/>x\n".as_bytes(),
        Some("C:\\tmp\\style.xsl"),
        XSLT_PARSE_OPTIONS,
    )
    .expect_err("extra content");
    let Error::XmlBlock(_code, rows) = err else {
        panic!("expected XmlBlock, got {err:?}");
    };
    assert_eq!(
        rows,
        vec![
            format!("{name}:1: parser error : Extra content at the end of the document"),
            "<doc/>x".to_string(),
            "      ^".to_string(),
        ]
    );
}

/// A target that merely STARTS with `xml` is not a failure: `<?xmlfoo?>` misses the W3C PI list and
/// only WARNS (parser.c:5063-5065, an unported message), so the document parses. PROBED A3 and
/// `probe2.py` J3 (rc 5 both sides).
#[test]
fn a_longer_xml_prefixed_pi_target_is_not_a_failure() {
    assert!(parse(b"<doc/>\n<?xmlfoo?>\n").is_ok());
    assert!(parse(b"<doc/>\n<?xml-stylesheet?>\n").is_ok());
    // A colon in the target is the tolerated `namespace error :` road
    // (parser.c:5067-5069), so it is NOT a failure either.
    assert!(parse(b"<doc/>\n<?xsl:foo?>").is_ok());
}

/// A `\\?\` long-path `-o` name. uri-2.11.9.c:2420-2422 keeps such a name VERBATIM (no backslash →
/// slash), so the walk scans and mkdirs the PREFIXED directory. The filed note claimed
/// `std::fs::create_dir` and the C's `mkdir` DISAGREE on it; five probes (our probes … `probe5.py`,
/// 40 shapes: an absolute `\\?\C:\…` name, a missing subdir, forward slashes inside the prefix, `.`
/// and `..` components, a 300-char component, a path past MAX_PATH, a drive that does not exist,
/// `--nomkdir`/`--nowrite`/ `--writesubtree`, and ten RELATIVE `\\?\` names) found NO difference —
/// the two sides answer the same exit code, the same stderr and leave the same files on every one.
/// There is therefore nothing to reconcile; what was missing was the CASE (the item's own rule).
/// These assertions pin the agreement, and `own/lp-relative` (+ its control) pins it end to
/// end.
#[cfg(windows)]
#[test]
fn a_long_path_name_is_scanned_and_created_verbatim() {
    let dir = scratch("m30bxc_longpath");
    let native = dir.to_string_lossy().into_owned();
    let lp = format!("\\\\?\\{native}");
    // The scan keeps the prefix and splits at the LAST separator, exactly as it
    // does for an ordinary name (xmlIO.c:3711-3719) — no URI conversion.
    assert_eq!(
        parser_get_directory(&format!("{lp}\\sub\\out.xml")).unwrap(),
        format!("{lp}\\sub")
    );
    // The walk CREATES the missing directory under the prefix (:328-330), and
    // creates it under the PREFIX: the slash-converted twin stays absent.
    let target = format!("{lp}\\sub\\out.xml");
    assert_eq!(check_write(&SecurityPrefs::default(), &target), 1);
    assert!(std::path::Path::new(&format!("{lp}\\sub")).is_dir());
    assert!(!std::path::Path::new(&format!("{lp}/sub")).exists());
    // A directory that CANNOT be created under the prefix fails the mkdir and
    // keeps the errno the C's leaves: `?` is illegal in a name (Win32
    // ERROR_INVALID_NAME 123, folded to EINVAL 22 by [`crate::ioerr`]).
    let bad = format!("{lp}\\q?r\\out.xml");
    let (ret, errno) = check_write_ctx_errno(&SecurityPrefs::default(), &bad, None);
    assert_eq!(ret, -1);
    assert_eq!(errno, 22);
}

#[test]
fn write_target_is_the_path_the_scan_sees() {
    // security.c:358-382 — only a NULL scheme or EXACTLY "file" reaches the
    // filesystem; every other scheme is a NETWORK resource.
    assert_eq!(write_target("sub/dir/o.xml").unwrap(), "sub/dir/o.xml");
    // An unparsable name keeps the WHOLE string as its path (:359-367).
    assert_eq!(write_target("a b/c.xml").unwrap(), "a b/c.xml");
    // A drive letter parses as a scheme, so it is NETWORK — no directories.
    assert!(write_target("C:/x/o.xml").is_none());
    assert!(write_target("http://h/o.xml").is_none());
    // `file:` keeps only what is left of the scheme and the authority.
    assert_eq!(write_target("file:/x/o.xml").unwrap(), "/x/o.xml");
    assert_eq!(write_target("file://host/x/o.xml").unwrap(), "/x/o.xml");
    if cfg!(windows) {
        // :371-376 — "/C:..." drops its leading slash.
        assert_eq!(write_target("file:/C:/x/o.xml").unwrap(), "C:/x/o.xml");
        assert_eq!(write_target("/C:/x/o.xml").unwrap(), "C:/x/o.xml");
    } else {
        assert_eq!(write_target("/C:/x/o.xml").unwrap(), "/C:/x/o.xml");
    }
}

#[test]
fn create_write_dirs_is_a_no_op_for_a_network_name() {
    // :388-402 — a scheme that is not "file" only asks the (NULL) WRITE_NETWORK
    // callback, so nothing is created and the call reports success.
    let dir = scratch("m30b_network");
    assert!(create_write_dirs("http://h/sub/dir/o.xml"));
    assert!(create_write_dirs("C:/sub/dir/o.xml"));
    assert!(!dir.join("http:").exists());
}

// ---- The security block (check_write) -------------------------

#[test]
fn the_default_block_is_the_m30b_behaviour() {
    // xsltproc.c:550-551 memsets the block, so every callback is NULL and
    // both `xsltGetSecurityPrefs` tests are skipped: the mkdir walk runs and
    // the answer is 1 — exactly [`create_write_dirs`].
    let dir = scratch("m30e5_default");
    let sec = SecurityPrefs::default();
    let target = dir.join("a").join("b").join("o.xml");
    assert_eq!(check_write(&sec, &target.to_string_lossy()), 1);
    assert!(target.parent().unwrap().is_dir());
    // A refused-looking name with no flags is still allowed.
    assert_eq!(check_write(&sec, "http://h/o.xml"), 1);
}

#[test]
fn check_write_ctx_errno_is_zero_when_no_mkdir_runs() {
    // The errno a FAILED mkdir leaves behind. A plain http name is a NETWORK resource
    // (security.c:368-369): NO mkdir walk runs, so the errno stays 0 and libxml2's HTTP
    // PUT-at-close line is SILENT (probed: `-o "http://x"` answers nothing).
    let sec = SecurityPrefs::default();
    assert_eq!(check_write_ctx_errno(&sec, "http://x", None), (1, 0));
    // A name whose directory already exists also creates nothing → errno 0.
    let dir = scratch("m30e5bz4x3b_errno_zero");
    let target = dir.join("o.xml");
    assert_eq!(
        check_write_ctx_errno(&sec, &target.to_string_lossy(), None),
        (1, 0)
    );
}

#[test]
fn xml_space_value_is_validated_not_fatal() {
    // invalid xml:space values are warnings only.
    ok("<a xml:space=\"preserve\"/>");
    ok("<a xml:space=\"default\"/>");
    ok("<a xml:space=\"bogus\"/>");
}

/// A multi-byte sequence STRADDLING the 4000-byte cut. With nothing swapping the hint converts the
/// WHOLE file in one piece — the C road has no boundary there either — but with a swap the head
/// really is cut and the sequence is broken. probed S1-S3.
#[test]
fn c_a_straddling_sequence_is_only_broken_when_it_swaps() {
    let euro = "€".as_bytes(); // e2 82 ac, starts at 3998 → straddles 4000
    // UTF-8 hint + a UTF-8 declaration: native, no swap → fine.
    let utf8decl = padded_at(
        b"<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<a>",
        3998,
        euro,
    );
    let doc = parse_at_encoded(&utf8decl, None, XSLT_PARSE_OPTIONS, Some("UTF-8")).unwrap();
    assert!(doc.string_value(root_element(&doc)).ends_with("€Z"));
    // No declaration at all → fine.
    let mut v = b"<a>".to_vec();
    v.extend(std::iter::repeat_n(b'x', 3998 - v.len()));
    v.extend_from_slice(euro);
    v.extend_from_slice(b"Z</a>\n");
    let doc = parse_at_encoded(&v, None, XSLT_PARSE_OPTIONS, Some("UTF-8")).unwrap();
    assert!(doc.string_value(root_element(&doc)).ends_with("€Z"));
    // UTF-8 hint + a latin-1 declaration: the swap cuts the sequence → error.
    let latdecl = padded_at(
        b"<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?>\n<a>",
        3998,
        euro,
    );
    assert!(parse_at_encoded(&latdecl, None, XSLT_PARSE_OPTIONS, Some("UTF-8")).is_err());
}

// -- DTDATTR: default insertion + special attribute types --

#[test]
fn split_qname3_rules() {
    // xmlSplitQName3 (tree.c:268): first ':' splits, but a leading or
    // trailing ':' means no split.
    assert_eq!(split_qname3("a"), ("a".to_string(), None));
    assert_eq!(
        split_qname3("p:a"),
        ("a".to_string(), Some("p".to_string()))
    );
    assert_eq!(split_qname3(":a"), (":a".to_string(), None));
    assert_eq!(split_qname3("a:"), ("a:".to_string(), None));
    assert_eq!(
        split_qname3("a:b:c"),
        ("b:c".to_string(), Some("a".to_string()))
    );
    assert_eq!(
        split_qname3("a::b"),
        (":b".to_string(), Some("a".to_string()))
    );
}

#[test]
fn dtd_entities_type_is_dead_code() {
    let (_, dtd) = parse_dtd("<!DOCTYPE a [<!ATTLIST a b ENTITIES \"x y\">]><a/>");
    assert_eq!(dtd.attlists[0].attrs[0].atype, AttrType::Entities);
}

#[test]
fn dtd_comments_and_pis_go_to_dtd_node() {
    // SAX2.c:895 — inside the subset, comments and PIs are appended to the
    // DTD node, never to the document tree.
    let doc = ok("<!DOCTYPE a [<!-- c --><?php p?><!ENTITY e \"v\">]><a>text</a>");
    let root = root_element(&doc);
    assert_eq!(doc.children(root).len(), 1);
    assert_eq!(doc.get(doc.children(root)[0]).kind, NodeKind::Text);
    dtd_err("<!DOCTYPE a [<!-- unclosed]><a/>"); // COMMENT_NOT_FINISHED
}

#[test]
fn dtd_intsubset_garbage_is_fatal() {
    // Anything that is not a markupdecl, PEReference or blank → fatal.
    dtd_err("<!DOCTYPE a [garbage]><a/>");
    dtd_err("<!DOCTYPE a [<![IGNORE[x]]>]><a/>"); // conditional sections need PARSER_EXTERNAL
    dtd_err("<!DOCTYPE a [<!ELEMENT]><a/>"); // SPACE_REQUIRED after 'ELEMENT'
}

#[test]
fn xml_id_is_case_sensitive() {
    // `xml:ID` is not `xml:id` (SAX2.c:2099 compares bytes).
    let doc = ok("<doc xml:ID=\"x\"/>");
    assert_eq!(id_attr(&doc, "x"), None);
}

#[test]
fn external_subset_missing_is_a_warning_not_fatal() {
    let dir = scratch("ext_missing");
    // The base is a document FILE URI (xmlResolvePath strips the last
    // segment — uri.c:1911-1913), not a bare directory.
    let base = dir.join("doc.xml");
    let dir_str = base.to_str().unwrap();
    // parserInternals.c:228-239: ENOENT is a WARNING when not validating
    // (the comment names xsltproc); the document parses without the DTD.
    let (doc, dtd) = parse_at_ok("<!DOCTYPE a SYSTEM \"nope.dtd\"><a/>", dir_str);
    assert!(dtd.has_external_subset);
    assert!(dtd.attlists.is_empty());
    assert_eq!(doc.children(doc.root()).len(), 1);
}

#[test]
fn entity_value_pe_internal_top_is_fatal() {
    // The pre-check's guard (2.11.9 parser.c:3842-3843): a well-formed
    // %name; in the TOP-LEVEL internal subset is fatal — whether declared
    // or not. The same reference in an external subset is
    // fine (entity_value_pe_chain_expands).
    dtd_err("<!DOCTYPE a [<!ENTITY % pe2 \"inner\"><!ENTITY % pe \"%pe2;\">]><a/>");
    dtd_err("<!DOCTYPE a [<!ENTITY % pe \"%x;\">]><a/>");
}

#[test]
fn entity_value_pe_after_exhausted_splice_is_internal_again() {
    let dir = scratch("ev_exhausted");
    let base = dir.join("doc.xml");
    let dir_str = base.to_str().unwrap();
    // probe in16: once the spliced content is exhausted, inputNr is back
    // to 1 — the next declaration's value %pe; is PE_INTERNAL again.
    write_file(&dir, "ex.ent", "<!ENTITY % q 'v'>");
    let m = parse_at_err(
        "<!DOCTYPE a [<!ENTITY % pe SYSTEM \"ex.ent\">%pe;<!ENTITY % r \"%q;\">]><a/>",
        dir_str,
    );
    assert!(m.contains("PE_INTERNAL"), "{m}");
}

#[test]
fn entity_value_pe_loop_is_fatal() {
    let dir = scratch("ev_loop");
    let base = dir.join("doc.xml");
    let dir_str = base.to_str().unwrap();
    // A PE whose loaded content references itself: the XML_ENT_EXPANDING
    // guard (2.11.9 parser.c:2747-2753) fires ENTITY_LOOP.
    write_file(&dir, "lp.ent", "%a;");
    write_file(
        &dir,
        "lp.dtd",
        "<!ENTITY % a SYSTEM \"lp.ent\"><!ENTITY g \"%a;\">",
    );
    let m = parse_at_err("<!DOCTYPE a SYSTEM \"lp.dtd\"><a/>", dir_str);
    assert!(m.contains("ENTITY_LOOP"), "{m}");
}

#[test]
fn entity_value_control_char_is_not_finished() {
    // The first pass stops at the first non-IS_CHAR character (2.11.9
    // parser.c:3780) — ENTITY_NOT_FINISHED, before any pre-check.
    dtd_err("<!DOCTYPE a [<!ENTITY e \"a\u{1}b\">]><a/>");
}

#[test]
fn drive_letter_reference_is_verbatim() {
    // The oracle is libxml2 2.11.9, whose
    // xmlParse3986Scheme (uri-2.11.9.c:214) has NO drive-letter exemption:
    // "C:/x" parses as scheme "C" and xmlBuildURI returns the reference
    // VERBATIM (:1932-1938). libxml2 2.16's LIBXML_WINPATH_ENABLED
    // (uri.c:232, :1843, :2027-2042) must NOT be ported — and could not be:
    // an absolute reference resolves to itself under both models.
    assert!(has_uri_scheme("C:/x"));
    assert!(has_uri_scheme("C:x"));
    assert!(has_uri_scheme("c:/x"));
    assert!(has_uri_scheme("C1:/x")); // two letters is still a scheme
    assert!(!has_uri_scheme("1C:/x"));
    // The task's shape: a drive reference against an `http://` base stays
    // verbatim (probe: `<r xml:base="http://x/">TOP</r>` on BOTH sides).
    assert_eq!(resolved("C:/x/d.xml", Some("http://y/")), "C:/x/d.xml");
    assert_eq!(resolved("C:/x/d.xml", Some("http://y")), "C:/x/d.xml");
    assert_eq!(resolved("C:/x/d.xml", Some("urn:x")), "C:/x/d.xml");
    assert_eq!(resolved("C:/x/d.xml", Some("C:/dir/")), "C:/x/d.xml");
    assert_eq!(resolved("C:/x/d.xml", Some("dir/")), "C:/x/d.xml");
    assert_eq!(resolved("C:/x/d.xml", None), "C:/x/d.xml");
    // A drive-RELATIVE reference keeps its "C:" as well (Windows resolves
    // it against the CWD's drive — difftest case own/drive-relative).
    assert_eq!(resolved("C:./d.xml", Some("http://y/")), "C:./d.xml");
    assert_eq!(resolved("C:./d.xml", Some("dir/")), "C:./d.xml");
    // A drive BASE still merges a RELATIVE reference into it.
    assert_eq!(resolved("d.xml", Some("C:/dir/")), "C:/dir/d.xml");
}

#[test]
fn normalize_uri_path_is_slash_only() {
    // xmlNormalizeURIPath (uri-2.11.9.c:1430-1604), which xmlBuildURI's step 6 calls (:2133).  It
    // takes NO isFile flag: a '\' is never a separator (probed r-bs keeps `sub\x` whole), and an
    // all-'/' path is returned untouched (:1436-1440).
    fn n(p: &str) -> String {
        let mut v = p.as_bytes().to_vec();
        normalize_uri_path(&mut v);
        String::from_utf8_lossy(&v).into_owned()
    }
    assert_eq!(n("sub/a.xml"), "sub/a.xml");
    assert_eq!(n("sub/./x"), "sub/x");
    assert_eq!(n("sub//x"), "sub/x");
    assert_eq!(n("/a/./b"), "/a/b");
    assert_eq!(n("//a"), "//a");
    assert_eq!(n("/"), "/");
    assert_eq!(n("a/.."), "");
    assert_eq!(n("a/b/../c"), "a/c");
    assert_eq!(n("/../a"), "/a"); // (g): an absolute path drops leading ".."
    assert_eq!(n("sub\\x"), "sub\\x");
    assert_eq!(n("sub%5Cx"), "sub%5Cx");
}

#[test]
fn entity_content_unparsed_is_fatal() {
    // The oracle reports "Entity reference to unparsed entity n".
    err("<!DOCTYPE r [\n<!NOTATION gif SYSTEM \"gif.exe\">\n\
             <!ENTITY n SYSTEM \"n.dat\" NDATA gif>\n]>\n<r>&n;</r>");
}

#[test]
fn entity_content_loop_is_fatal() {
    // Direct self-reference.
    err("<!DOCTYPE r [\n<!ENTITY a \"&a;\">\n]>\n<r>&a;</r>");
    // Mutual reference: XML_ENT_EXPANDING is set for the whole duration of
    // a's content parse, which includes b's, so the inner &a; is fatal even
    // though a's spliced region is already exhausted at that position.
    err("<!DOCTYPE r [\n<!ENTITY a \"&b;\"><!ENTITY b \"&a;\">\n]>\n<r>&a;</r>");
}

#[test]
fn entity_content_unbalanced_is_fatal() {
    // libxml2 parses the replacement text as a BALANCED chunk
    // (xmlParseBalancedChunkMemoryInternal); an unclosed element inside it
    // leaves the parent's end tag stranded → we reject too.
    err("<!DOCTYPE r [\n<!ENTITY e \"<a>\">\n]>\n<r>&e;</r>");
}

#[test]
fn entity_parameter_name_in_content_is_undeclared() {
    // xmlGetDocEntity searches the GENERAL entity tables only, so a name
    // declared as a parameter entity is "undeclared" in content.
    err("<!DOCTYPE r [\n<!ENTITY % pe \"v\">\n]>\n<r>&pe;</r>");
}
