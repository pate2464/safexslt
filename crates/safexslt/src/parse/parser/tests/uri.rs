//! Tests: uri.

use super::*;

#[test]
fn split_uri_fragment_splits_at_the_first_hash() {
    // xsltDocumentFunction (functions.c:201) strips the fragment
    // before resolving the URI (XPointer needs xmlXptrEvaluate).
    let (u, f) = split_uri_fragment("menu.xml");
    assert_eq!(u, "menu.xml");
    assert_eq!(f, None);
    let (u, f) = split_uri_fragment("http://x.example/a.xml#id(b)");
    assert_eq!(u, "http://x.example/a.xml");
    assert_eq!(f.as_deref(), Some("id(b)"));
    // The FIRST '#' splits — a later one stays inside the fragment.
    let (u, f) = split_uri_fragment("a#b#c");
    assert_eq!(u, "a");
    assert_eq!(f.as_deref(), Some("b#c"));
    let (u, f) = split_uri_fragment("#");
    assert_eq!(u, "");
    assert_eq!(f.as_deref(), Some(""));
}

#[test]
fn uri_reference_acceptance() {
    // Valid references (uri.c:913 — absolute OR relative, full consumption).
    for v in [
        "urn:x",
        "foo/bar",
        "a%20b",
        "e.ent",
        "pct%20x.ent",
        "///x",
        "?x",
        "http://ex.com/a/b?c=d#e",
        "//ex.com",
        "/abs/path",
        "urn:x#",
        "//1.2.3.4:80/x",
        "//user:pass@ex.com:8080/p",
        "//[::1]/x",
        "//ex.com:2147483647/x", // INT_MAX port is fine
        "a:b",
    ] {
        assert!(uri_reference_is_valid(v), "expected valid: {v}");
    }
    // Invalid: spaces, non-ASCII, bad pct-encoding, leftover characters.
    for v in [
        "a b",
        "urn:café",
        "%zz",
        "a%2g",
        ":foo",
        "a b.ent",
        "//1.2.3.4.5:80/x", // IPv4 host ends early → leftover
        "//:99999999999/x", // port overflow
        "//ex.com:2147483648/x",
        "urn:x[a]",
        "urn:[::1]", // brackets only inside an authority
        "ex.com/x y",
    ] {
        assert!(!uri_reference_is_valid(v), "expected invalid: {v}");
    }
}

#[test]
fn ext_doc_uri_save_reference() {
    // xmlBuildURI(URI, NULL) re-serialises a
    // SCHEME-LESS reference with xmlSaveUri (uri-2.11.9.c:1947-1950), and
    // the save KEEPS '/' in the path (:1248) while escaping every other byte
    // that is not unreserved/`;@&=+$,` (:1242-1260). The parser unescapes
    // first (:604-612), so a "%2F" in the href becomes a real separator.
    assert_eq!(
        compute_filename_with_base("a%2Fb", None).as_deref(),
        Some("a/b")
    );
    assert_eq!(
        compute_filename_with_base("a%2Fb%2Fc", None).as_deref(),
        Some("a/b/c")
    );
    // The other kept characters decode the same way.
    assert_eq!(
        compute_filename_with_base("a%3Bb", None).as_deref(),
        Some("a;b")
    );
    assert_eq!(
        compute_filename_with_base("a%40b", None).as_deref(),
        Some("a@b")
    );
    // An escape decoding into an UNRESERVED byte is simply re-emitted.
    assert_eq!(
        compute_filename_with_base("a%41b", None).as_deref(),
        Some("aAb")
    );
    // A space and a ':' are NOT in the path keep-set, so they stay escaped.
    assert_eq!(
        compute_filename_with_base("a%20b", None).as_deref(),
        Some("a%20b")
    );
    assert_eq!(
        compute_filename_with_base("a%3Ab", None).as_deref(),
        Some("a%3Ab")
    );
    // The escape retry goes back through xmlBuildURI (transform.c:3472) —
    // an identity, because escaping is what the save itself would do.
    assert_eq!(
        compute_filename_with_base("p<2.xml", None).as_deref(),
        Some("p%3C2.xml")
    );
    assert_eq!(
        compute_filename_with_base("a b", None).as_deref(),
        Some("a%20b")
    );
    assert_eq!(
        compute_filename_with_base("%252D.txt", None).as_deref(),
        Some("%252D.txt")
    );
    // A scheme-bearing reference is xmlStrdup'd VERBATIM (:1932-1938).
    assert_eq!(
        compute_filename_with_base("C:/x/p.xml", None).as_deref(),
        Some("C:/x/p.xml")
    );
    assert_eq!(
        compute_filename_with_base("file:a%2Fb", None).as_deref(),
        Some("file:a%2Fb")
    );
    // The names the corpus produces are untouched.
    assert_eq!(
        compute_filename_with_base("p1.xml", None).as_deref(),
        Some("p1.xml")
    );
    assert_eq!(
        compute_filename_with_base("../../../target/x.xml", None).as_deref(),
        Some("../../../target/x.xml")
    );
    assert_eq!(
        compute_filename_with_base("%2D", None).as_deref(),
        Some("-")
    );
    assert_eq!(compute_filename_with_base("", None), None);
    // path-empty ("#frag"): the fragment keeps unreserved AND reserved
    // (:1304-1320), so a decoded '+' survives.
    assert_eq!(
        compute_filename_with_base("#frag", None).as_deref(),
        Some("#frag")
    );
    assert_eq!(
        compute_filename_with_base("a#b%2Bc", None).as_deref(),
        Some("a#b+c")
    );
    assert_eq!(
        compute_filename_with_base("a#b%20c", None).as_deref(),
        Some("a#b%20c")
    );
    // query_raw is emitted VERBATIM (:1262-1277) — no re-escaping at all.
    assert_eq!(
        compute_filename_with_base("a?b%2Bc", None).as_deref(),
        Some("a?b%2Bc")
    );
    assert_eq!(
        compute_filename_with_base("a?", None).as_deref(),
        Some("a?")
    );
    // The "//" network-path form: the server is copied verbatim ("TODO:
    // escaping?", :1170) and an EMPTY host emits nothing at all (:1130).
    assert_eq!(
        compute_filename_with_base("//host/p", None).as_deref(),
        Some("//host/p")
    );
    assert_eq!(
        compute_filename_with_base("//u%41@h:8080/p", None).as_deref(),
        Some("//uA@h:8080/p")
    );
    assert_eq!(compute_filename_with_base("//", None).as_deref(), Some(""));
}

#[test]
fn ext_doc_compute_filename_with_base() {
    // xmlBuildURI(URL, ctxt->outputFile) with the
    // CLI -o as the base (uri-2.11.9.c:1903 + transform.c:3468-3477).
    // A NULL base keeps the old path exactly.
    assert_eq!(
        compute_filename_with_base("p1.xml", None).as_deref(),
        Some("p1.xml")
    );
    assert_eq!(compute_filename_with_base("", None), None);
    // A relative reference is merged into the base's directory.
    assert_eq!(
        compute_filename_with_base("p1.xml", Some("dir/out.xml")).as_deref(),
        Some("dir/p1.xml")
    );
    assert_eq!(
        compute_filename_with_base("../p1.xml", Some("dir/sub/out.xml")).as_deref(),
        Some("dir/p1.xml")
    );
    // An EMPTY reference is the BASE itself (:1952-1961).
    assert_eq!(
        compute_filename_with_base("", Some("dir/out.xml")).as_deref(),
        Some("dir/out.xml")
    );
    // A base that does not parse is IGNORED (:1945-1951) — except for the
    // empty reference, which then has nothing to return.
    assert_eq!(
        compute_filename_with_base("p1.xml", Some("dir out.xml")).as_deref(),
        Some("p1.xml")
    );
    assert_eq!(compute_filename_with_base("", Some("dir out.xml")), None);
    // A scheme-bearing reference stays verbatim, and a reference that does
    // not parse goes through the escape retry.
    assert_eq!(
        compute_filename_with_base("C:/x/p.xml", Some("dir/out.xml")).as_deref(),
        Some("C:/x/p.xml")
    );
    assert_eq!(
        compute_filename_with_base("p<2.xml", Some("dir/out.xml")).as_deref(),
        Some("dir/p%3C2.xml")
    );
}

#[test]
fn ext_doc_base_arm_reserialises() {
    // xmlBuildURI's step 7 is `val = xmlSaveUri(res)`
    // (uri-2.11.9.c:2136-2141) and the merge runs on the PARSED components,
    // which the parser UNESCAPES first (:604-612).
    // (1) A decoded "%2F" is a real '/' BEFORE the merge, so "%2Fabs" parses
    //     to the path "/abs" and step 5 (:2060-2066) takes it as ABSOLUTE.
    assert_eq!(
        compute_filename_with_base("%2Fabs", Some("out.xml")).as_deref(),
        Some("/abs")
    );
    //     The same escape INSIDE a name is invisible (the save keeps '/'),
    //     which is why the ticket's example only shows at the FRONT.
    assert_eq!(
        compute_filename_with_base("a%2Fb%2Fc", Some("out.xml")).as_deref(),
        Some("a/b/c")
    );
    //     A byte the save does NOT keep stays escaped: ' ' is not in the
    //     path keep-set (:1242-1260).
    assert_eq!(
        compute_filename_with_base("a%20b", Some("out.xml")).as_deref(),
        Some("a%20b")
    );
    // (2) Step 2 (:1978-2001) — a path-EMPTY, server-less, port-less
    //     reference names the CURRENT DOCUMENT, so the BASE is the answer and
    //     the reference's fragment overrides the base's.
    assert_eq!(
        compute_filename_with_base("#f", Some("out.xml")).as_deref(),
        Some("out.xml#f")
    );
    assert_eq!(
        compute_filename_with_base("#f", Some("sub/out.xml")).as_deref(),
        Some("sub/out.xml#f")
    );
    //     A path-bearing reference keeps its own path and only gains the
    //     fragment (:2060-2066 does not fire — no leading '/').
    assert_eq!(
        compute_filename_with_base("a#f", Some("out.xml")).as_deref(),
        Some("a#f")
    );
    //     A query survives the merge as `query_raw`, emitted VERBATIM
    //     (:1262-1277).
    assert_eq!(
        compute_filename_with_base("a%2Fb?x=1", Some("out.xml")).as_deref(),
        Some("a/b?x=1")
    );
    // (3) Step 4 (:2029-2049) — the reference's own authority wins and its
    //     path is used AS-IS, so no merge happens at all.
    assert_eq!(
        compute_filename_with_base("//host/p", Some("out.xml")).as_deref(),
        Some("//host/p")
    );
    assert_eq!(
        compute_filename_with_base("//u%41@h:80/p", Some("out.xml")).as_deref(),
        Some("//uA@h:80/p")
    );
    // (4) A base that does NOT parse leaves `val = xmlSaveUri(ref)`
    //     (:1945-1950) — the SAVED reference, not the raw one.
    assert_eq!(
        compute_filename_with_base("c%2Fd.xml", Some("a b.xml")).as_deref(),
        Some("c/d.xml")
    );
    // (5) A scheme-bearing base keeps its prefix (xmlSaveUri re-emits the
    //     scheme VERBATIM, :1093-1107) and merges into its path.
    //     CORRECTED this pin: the path's ':' is outside the keep-set
    //     (:1247-1250) BUT :1221-1241 exempts a `file:` URI whose path starts
    //     "/X:" — "the colon in file:///d: should not be escaped or Windows
    //     accesses fail later" — so the drive letter is copied VERBATIM. The
    //     old expectation was our own simplification; the OPEN unescaped the
    //     `%3A` anyway (2b-11), which is why nothing observable changed.
    assert_eq!(
        compute_filename_with_base("b.xml", Some("file:/C:/x/o.xml")).as_deref(),
        Some("file:/C:/x/b.xml")
    );
    assert_eq!(
        compute_filename_with_base("b.xml", Some("file://host/x")).as_deref(),
        Some("file://host/b.xml")
    );
    // (6) An EMPTY @href re-serialises the BASE (:1952-1961) — an identity for
    //     a name the save would not change, and NULL for a base that does not
    //     parse (:1945-1950 runs xmlSaveUri on a NULL ref, :1082).
    assert_eq!(
        compute_filename_with_base("", Some("a%20b.xml")).as_deref(),
        Some("a%20b.xml")
    );
    assert_eq!(compute_filename_with_base("", Some("a b.xml")), None);
}

#[test]
fn ext_doc_scheme_len() {
    // The scheme and its ':' (uri-2.11.9.c:962-984), or 0 — the same
    // acceptance [`has_uri_scheme`] reports, as a LENGTH.
    assert_eq!(scheme_len(b""), 0);
    assert_eq!(scheme_len(b"out.xml"), 0);
    assert_eq!(scheme_len(b"a b.xml"), 0);
    assert_eq!(scheme_len(b"%66ile:/x"), 0);
    assert_eq!(scheme_len(b"C:/x"), 2);
    assert_eq!(scheme_len(b"file:/x"), 5);
    assert_eq!(scheme_len(b"file:"), 5);
    assert_eq!(scheme_len(b"urn:x"), 4);
    assert_eq!(scheme_len(b"1a:x"), 0);
    assert_eq!(scheme_len(b":x"), 0);
}

#[test]
fn ext_doc_uri_escape_str() {
    // xmlURIEscapeStr (2.11.9 uri.c:1690): '@'/ISA_UNRESERVED/list kept,
    // everything else percent-escaped UPPERCASE, byte-by-byte; the empty
    // string returns as-is.
    assert_eq!(uri_escape_str("", ":/.?,"), "");
    assert_eq!(uri_escape_str("a<b>c", ":/.?,"), "a%3Cb%3Ec");
    assert_eq!(
        uri_escape_str("a@b-c_d.e:f/g?h,i", ":/.?,"),
        "a@b-c_d.e:f/g?h,i"
    );
    // byte-by-byte: a multi-byte character becomes several refs.
    assert_eq!(uri_escape_str("é", ":/.?,"), "%C3%A9");
}

#[test]
fn entity_system_uri() {
    // An invalid one is an error the document survives (parser.c:5447-5455), as long as
    // nothing refers to the entity.
    ok("<!DOCTYPE a [<!ENTITY e SYSTEM \"a b.ent\">]><a/>");
    ok("<!DOCTYPE a [<!ENTITY e SYSTEM \"a b.gif\" NDATA g>]><a/>");
    ok("<!DOCTYPE a [<!ENTITY % pe SYSTEM \"a b.ent\">]><a/>");
    ok("<!DOCTYPE a [<!ENTITY e PUBLIC \"p\" \"a b.ent\">]><a>&e;</a>");
    err("<!DOCTYPE a [<!ENTITY e SYSTEM \"a b.ent\">]><a>&e;</a>");
    err("<!DOCTYPE a [<!ENTITY % pe SYSTEM \"a b.ent\"> %pe; ]><a/>");
    // valid relative/absolute ids are fine; PUBLIC-only
    // keeps no URI → no check.
    ok("<!DOCTYPE a [<!ENTITY e SYSTEM \"e.ent\">]><a/>");
    ok("<!DOCTYPE a [<!ENTITY e SYSTEM \"urn:x\">]><a/>");
    ok("<!DOCTYPE a [<!ENTITY e PUBLIC \"pub\" \"urn:pub\">]><a/>");
    // fragments are FATAL (:5462/:5526), empty fragment included;
    err("<!DOCTYPE a [<!ENTITY e SYSTEM \"e.ent#f\">]><a/>");
    err("<!DOCTYPE a [<!ENTITY e SYSTEM \"e.ent#\">]><a/>");
    // The fragment of an invalid URI is never looked at.
    ok("<!DOCTYPE a [<!ENTITY e SYSTEM \"a b#f\">]><a/>");
}

#[test]
fn ns_uri_validity() {
    // WAR_NS_URI (parser.c:9323-9327 default / 9407-9411 prefixed,
    // xmlNsErr — ERROR): TOLERATED, libxml2 logs to stderr but continues
    // parsing.
    let doc = ok("<a xmlns:p=\"a b\"/>");
    assert_eq!(doc.namespace_declarations(root_element(&doc)).len(), 1);

    let doc = ok("<a xmlns=\"a b\"/>");
    assert_eq!(doc.namespace_declarations(root_element(&doc)).len(), 1);

    let doc = ok("<a xmlns:p=\"urn:café\"/>");
    assert_eq!(doc.namespace_declarations(root_element(&doc)).len(), 1);

    let doc = ok("<a xmlns:p=\"%zz\"/>");
    assert_eq!(doc.namespace_declarations(root_element(&doc)).len(), 1);

    // valid / relative / pct URIs are fine (relative → warning only,
    // probes 34/35/38).
    ok("<a xmlns:p=\"urn:x\"/>");
    ok("<a xmlns:p=\"foo/bar\"/>");
    ok("<a xmlns:p=\"a%20b\"/>");
    // inside entity content the error is tolerated and the declaration
    // is still pushed (fall-through, parser.c:9407-9431).
    let doc = ok("<!DOCTYPE a [<!ENTITY e \"<z xmlns:p='a b'/>\">]><a>&e;</a>");
    let a = root_element(&doc);
    let z = doc.children(a)[0];
    assert_eq!(doc.namespace_declarations(z).len(), 1);
}

#[test]
fn reserved_uri_declarations_in_entity_content() {
    // Reserved-ns declarations are ERROR-level xmlNsErr and DROPPED (goto
    // next_attr, parser.c:9338-9405). Inside entity content the error is
    // tolerated (child context) but the drop is kept. Oracle probes
    // resv_xmlns_prefixed_entity / resv_xmlns_default_entity /
    // xml_prefixed_wrong_uri_entity all serialize to <a><z/></a>.
    let doc =
        ok("<!DOCTYPE a [<!ENTITY e \"<z xmlns:p='http://www.w3.org/2000/xmlns/'/>\">]><a>&e;</a>");
    let z = doc.children(root_element(&doc))[0];
    assert!(doc.namespace_declarations(z).is_empty());
    let doc =
        ok("<!DOCTYPE a [<!ENTITY e \"<z xmlns='http://www.w3.org/2000/xmlns/'/>\">]><a>&e;</a>");
    let z = doc.children(root_element(&doc))[0];
    assert!(doc.namespace_declarations(z).is_empty());
    // the xml prefix mapped to a wrong URI is likewise not kept (:9370)
    let doc = ok("<!DOCTYPE a [<!ENTITY e \"<z xmlns:xml='bad'/>\">]><a>&e;</a>");
    let z = doc.children(root_element(&doc))[0];
    assert!(doc.namespace_declarations(z).is_empty());
    // ... but the main document also tolerates all three
    let doc = ok("<a xmlns:p='http://www.w3.org/2000/xmlns/'/>");
    assert!(doc.namespace_declarations(root_element(&doc)).is_empty());
    let doc = ok("<a xmlns='http://www.w3.org/2000/xmlns/'/>");
    assert!(doc.namespace_declarations(root_element(&doc)).is_empty());
    let doc = ok("<a xmlns:xml='bad'/>");
    assert!(doc.namespace_declarations(root_element(&doc)).is_empty());
}

/// A hint whose name resolves NO handler installs nothing, but the
/// declaration still chooses the encoding.
#[test]
fn an_unresolved_hint_leaves_the_declaration_in_charge() {
    let mut bytes = b"<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?>\n<a>caf".to_vec();
    bytes.push(0xE9);
    bytes.extend_from_slice(b"</a>\n");
    for hint in ["BOGUS", "windows-1252", ""] {
        let doc = parse_at_encoded(&bytes, None, XSLT_PARSE_OPTIONS, Some(hint)).unwrap();
        assert_eq!(doc.string_value(root_element(&doc)), "café", "hint {hint}");
    }
    // An unresolvable DECLARATION is fatal even when the hint resolved.
    let bogus = b"<?xml version=\"1.0\" encoding=\"BOGUS\"?>\n<a>hi</a>\n".to_vec();
    assert!(parse_at_encoded(&bogus, None, XSLT_PARSE_OPTIONS, Some("ISO-8859-1")).is_err());
    // ... and even with a BOM in front (the sniff does not skip the check).
    let mut bommed = vec![0xEF, 0xBB, 0xBF];
    bommed.extend_from_slice(b"<?xml version=\"1.0\" encoding=\"BOGUS\"?>\n<a>hi</a>\n");
    assert!(parse_at(&bommed, None, XSLT_PARSE_OPTIONS).is_err());
}

#[test]
fn uri_helpers() {
    assert!(has_uri_scheme("http://x/y"));
    assert!(has_uri_scheme("C:/x.dtd"));
    assert!(!has_uri_scheme("sub.dtd"));
    assert!(!has_uri_scheme("dir/sub.dtd"));
    assert!(!has_uri_scheme(""));
    // _WIN32: the remainder starts AFTER the WHOLE prefix (:814/:820/:827),
    // so `file:///tmp/x.dtd` is CWD-relative, NOT the drive root; elsewhere
    // the leading slash STAYS (:816/:822/:829).
    if cfg!(windows) {
        assert_eq!(file_open_path("file:///C:/dir/x.dtd"), "C:/dir/x.dtd");
        assert_eq!(file_open_path("file:///tmp/x.dtd"), "tmp/x.dtd");
    } else {
        assert_eq!(file_open_path("file:///C:/dir/x.dtd"), "/C:/dir/x.dtd");
        assert_eq!(file_open_path("file:///tmp/x.dtd"), "/tmp/x.dtd");
    }
    assert_eq!(file_open_path("/tmp/x.dtd"), "/tmp/x.dtd");
    // load_resource: readable → (name, text); unreadable / non-local → None
    // (a warning in libxml2, parserInternals.c:228-239).
    let dir = scratch("load_res");
    write_file(&dir, "r.txt", "hello");
    let raw = dir.join("r.txt").to_str().unwrap().to_string();
    let (name, text) = load_resource(Some(&raw), None, false).unwrap().unwrap();
    assert_eq!(text, "hello");
    // Without a `--path` the name it was opened under IS the one
    // it was asked for (parserInternals.c:1587).
    assert_eq!(name, raw);
    assert!(
        load_resource(Some("no_such_file_xyz"), None, false)
            .unwrap()
            .is_none()
    );
    assert!(
        load_resource(Some("http://example.invalid/x"), None, false)
            .unwrap()
            .is_none()
    );
}

#[test]
fn uri_resolution_rules() {
    // xmlBuildURISafe/xmlResolvePath semantics (uri.c:1863/1972).
    assert_eq!(resolved("a.dtd", None), "a.dtd");
    assert_eq!(resolved("", Some("base.dtd")), "base.dtd");
    assert_eq!(
        resolved("http://x/y.dtd", Some("base.dtd")),
        "http://x/y.dtd"
    );
    // A Windows drive letter parses as a URI scheme → absolute (uri.c:2008).
    assert_eq!(resolved("C:/x.dtd", Some("dir/base.dtd")), "C:/x.dtd");
    assert_eq!(resolved("sub.dtd", Some("dir/base.dtd")), "dir/sub.dtd");
    // '\' is not a URI character, so xmlBuildURI's base parse
    // FAILS (uri-2.11.9.c:1945-1951) and the base is IGNORED — the
    // reference resolves as-is. Real filesystem paths never reach here:
    // libxml2 canonicalizes them first (parser-2.11.9.c:12211).
    assert_eq!(resolved("sub.dtd", Some("dir\\base.dtd")), "sub.dtd");
    assert_eq!(resolved("/abs.dtd", Some("dir/base.dtd")), "/abs.dtd");
    assert_eq!(resolved("../up.dtd", Some("dir/base.dtd")), "up.dtd");
    assert_eq!(resolved("a/../b.dtd", Some("d/base.dtd")), "d/b.dtd");
    // No separator in the base: xmlResolvePath leaves the result NULL and
    // uses the reference as-is (uri.c:1918-1932).
    assert_eq!(resolved("b.dtd", Some("base.dtd")), "b.dtd");
    // --- A base WITH A SCHEME keeps scheme + authority ----------
    // A Windows drive letter IS a scheme (uri.c:1744 writes "C:"), so the
    // prefix split must reproduce the old path-only result exactly.
    assert_eq!(
        resolved("data.xml", Some("C:/Users/x/style.xsl")),
        "C:/Users/x/data.xml"
    );
    // The backslash base does not parse → ignored → the reference.
    // (Canonicalization turns it into `file:/C:/Users/x/style.xsl` BEFORE
    // xmlBuildURI, so the real flow keeps the scheme — see canonic_path.)
    assert_eq!(
        resolved("data.xml", Some("C:\\Users\\x\\style.xsl")),
        "data.xml"
    );
    assert_eq!(resolved("data.xml", Some("C:/")), "C:/data.xml");
    assert_eq!(resolved("/abs.xml", Some("C:/x/")), "C:/abs.xml");
    // The oracle's URIs, probed http-x / ftp-h / http-x-noauth-path: the authority's "//" survives.
    assert_eq!(resolved("data.xml", Some("http://x/")), "http://x/data.xml");
    assert_eq!(resolved("data.xml", Some("http://x")), "http://x/data.xml");
    assert_eq!(
        resolved("data.xml", Some("ftp://h/docs/")),
        "ftp://h/docs/data.xml"
    );
    // urn:x has no "//": xmlSaveUri writes scheme + ":" + path (uri.c:1744),
    // so the reference is appended WITHOUT a slash.
    assert_eq!(resolved("data.xml", Some("urn:x")), "urn:data.xml");
    assert_eq!(resolved("data.xml", Some("urn:sub/")), "urn:sub/data.xml");
    // A `file://` base with an EMPTY authority keeps all three slashes so
    // open_resource still sees a loadable local path (probe file-W).
    assert_eq!(
        resolved("data.xml", Some("file:///C:/x/")),
        "file:///C:/x/data.xml"
    );
    assert_eq!(
        resolved("data.xml", Some("file://host/d/")),
        "file://host/d/data.xml"
    );
    // A scheme base whose path is relative merges like a plain path.
    assert_eq!(resolved("d.xml", Some("urn:x/y/")), "urn:x/y/d.xml");
    assert_eq!(resolved("d.xml", Some("urn:")), "urn:d.xml");
    // ... and an absolute-path reference replaces the path (step 5).
    assert_eq!(resolved("/d.xml", Some("urn:x/")), "urn:/d.xml");
    // The reference's own scheme still wins over the base.
    assert_eq!(resolved("http://y/z.xml", Some("urn:x/")), "http://y/z.xml");
}

#[test]
fn build_relative_uri_climbs_and_drops() {
    // xmlBuildRelativeURI (uri-2.11.9.c:2187-2376), the XInclude
    // xml:base fixup's base builder (xinclude-2.11.9.c:1557).
    let base = "file:/a/b/c.xsl";
    // Same directory: the unique suffix has no '/' — the caller drops it.
    assert_eq!(
        build_relative_uri("file:/a/b/d.xml", Some(base)),
        Some("d.xml".into())
    );
    // One directory down: the suffix keeps its '/'.
    assert_eq!(
        build_relative_uri("file:/a/b/sub/d.xml", Some(base)),
        Some("sub/d.xml".into())
    );
    // One up: the base still has a '/' from the differing point.
    assert_eq!(
        build_relative_uri("file:/a/d.xml", Some("file:/a/b/c.xsl")),
        Some("../d.xml".into())
    );
    // Two up.
    assert_eq!(
        build_relative_uri("file:/a/d.xml", Some("file:/a/b/e/c.xsl")),
        Some("../../d.xml".into())
    );
    // A completely different tree: every base segment must be climbed.
    assert_eq!(
        build_relative_uri("file:/x/y/b.xml", Some("file:/a/b/c.xsl")),
        Some("../../x/y/b.xml".into())
    );
}

#[test]
fn build_relative_uri_the_short_circuits() {
    // :2199-2200 — an EMPTY URI is the NULL answer.
    assert_eq!(build_relative_uri("", Some("file:/a/b.xsl")), None);
    // :2219-2222 — a NULL or EMPTY base returns the URI unchanged.
    assert_eq!(
        build_relative_uri("file:/a/b.xml", None),
        Some("file:/a/b.xml".into())
    );
    assert_eq!(
        build_relative_uri("file:/a/b.xml", Some("")),
        Some("file:/a/b.xml".into())
    );
    // :2245-2248 — equal paths give the EMPTY string.
    assert_eq!(
        build_relative_uri("file:/a/b.xml", Some("file:/a/b.xml")),
        Some(String::new())
    );
    // :2237-2244 — a different SCHEME returns the URI verbatim.
    assert_eq!(
        build_relative_uri("file:/a/b.xml", Some("http://x/")),
        Some("file:/a/b.xml".into())
    );
    // :2237-2244 — a different SERVER returns it verbatim too.
    assert_eq!(
        build_relative_uri("http://x/a/b.xml", Some("http://y/c.xml")),
        Some("http://x/a/b.xml".into())
    );
    // A reference whose first character is '.' (:2209-2214) keeps its path
    // verbatim — "./a/b.xml" is compared as a RELATIVE path, so the "a/"
    // prefix matches and only "b.xml" is left.
    assert_eq!(
        build_relative_uri("./a/b.xml", Some("file:/a/c.xsl")),
        Some("b.xml".into())
    );
}

#[test]
fn scheme_base_file_uri_stays_loadable() {
    // A `file://` base with an EMPTY authority must keep all three
    // slashes (uri.c:1744 writes "//" + the authority, which is empty), so
    // `open_resource` still strips the scheme and finds a local path.
    let uri = resolved("d.xml", Some("file:///C:/x/"));
    assert_eq!(uri, "file:///C:/x/d.xml");
    // xmlFileOpen arms: _WIN32 takes the remainder AFTER the 8-byte
    // `file:///` prefix, elsewhere the leading slash STAYS (xmlIO.c:814-822).
    if cfg!(windows) {
        assert_eq!(file_open_path(&uri), "C:/x/d.xml");
    } else {
        assert_eq!(file_open_path(&uri), "/C:/x/d.xml");
    }
    // The scheme is still recognised as non-local when the path is absent.
    assert!(open_resource(Some("file:///no_such_m214j/d.xml"), None, false).is_none());
}

#[test]
fn build_uri_values() {
    // The value pipeline of the fixup's rebuild branch (xinclude-2.11.9.c:1591-1606 -> xmlBuildURI,
    // uri-2.11.9.c:1902-2152). Every value below is the judge's own answer from our probes /
    // `probe3.py` / `probe4.py`, with "sub/a.xml" as the include resource's URL.
    let base = "sub/a.xml";
    // An escape that decodes to a byte no String can hold survives as its
    // own %XX — the lossy `String::from_utf8_lossy` road turned it into
    // U+FFFD and emitted `sub/%EF%BF%BDx/`.
    assert_eq!(build_uri("%E9x/", Some(base)).as_deref(), Some("sub/%E9x/"));
    assert_eq!(
        build_uri("%E9%E9", Some(base)).as_deref(),
        Some("sub/%E9%E9")
    );
    assert_eq!(build_uri("%41x", Some(base)).as_deref(), Some("sub/Ax"));
    assert_eq!(
        build_uri("%E9%41x", Some(base)).as_deref(),
        Some("sub/%E9Ax")
    );
    // `%25` stays an escape (it decodes to '%', which xmlSaveUri re-escapes).
    assert_eq!(
        build_uri("%25E9x", Some(base)).as_deref(),
        Some("sub/%25E9x")
    );
    // libxml2's IS_UNRESERVED is wider than RFC 3986's: `(` and `)` are
    // MARKs (uri-2.11.9.c:100-102) and survive, `?` and `%` do not.
    assert_eq!(
        build_uri("%C3%28x", Some(base)).as_deref(),
        Some("sub/%C3(x")
    );
    assert_eq!(build_uri("%3F", Some(base)).as_deref(), Some("sub/%3F"));
    assert_eq!(build_uri("a%20b", Some(base)).as_deref(), Some("sub/a%20b"));
    // A literal backslash is NOT a separator, so it is just a byte to be
    // merged into the base and re-escaped.
    assert_eq!(
        build_uri("sub%5Cx", Some(base)).as_deref(),
        Some("sub/sub%5Cx")
    );
    // Step 6 normalises with the '/'-only xmlNormalizeURIPath.
    assert_eq!(
        build_uri("sub/./x", Some(base)).as_deref(),
        Some("sub/sub/x")
    );
    assert_eq!(
        build_uri("sub//x", Some(base)).as_deref(),
        Some("sub/sub/x")
    );
    assert_eq!(build_uri("%E9/../x", Some(base)).as_deref(), Some("sub/x"));
    // ':' is reserved in a path: escaped by xmlSaveUri (:1242-1260).
    assert_eq!(
        build_uri("sub/x:y", Some(base)).as_deref(),
        Some("sub/sub/x%3Ay")
    );
    // :1952-1961 — an empty reference saves the BASE itself.
    assert_eq!(build_uri("", Some(base)).as_deref(), Some("sub/a.xml"));
    // :1932-1938 — a reference with a scheme stands verbatim.
    assert_eq!(build_uri("ab://c", Some(base)).as_deref(), Some("ab://c"));
    // :1930-1931 — a reference that does not parse answers NULL, which the
    // caller records as "trying to rebuild base from %s" (:1598-1603).  A
    // space is not an ISA_PCHAR, so xmlParse3986Query stops at it
    // (:296-298) and :852-854 fails the whole reference — in 2.11.9 too,
    // not only in our port.
    assert_eq!(build_uri("sub/ x", Some(base)), None);
    assert_eq!(build_uri("ab://c?d e", Some(base)), None);
    assert_eq!(build_uri("sub/%x", Some(base)), None);
    // The same pipeline on the INCLUDE NODE'S OWN base road (:1957 `xmlNodeGetBase`, then :1961
    // `xmlBuildURI(href, base)`), with the DOCUMENT's URL as the base. Every value is the judge's
    // own answer from our probes / `probe2.py`.
    let doc_url = "in-x.xml";
    // `%5C` decodes to a backslash, which is NOT a separator on this road, so
    // the base comes back escaped and the href resolves against NOTHING.
    assert_eq!(
        build_uri("sub%5Cx", Some(doc_url)).as_deref(),
        Some("sub%5Cx")
    );
    assert_eq!(
        build_uri("sub/a.xml", Some("sub%5Cx")).as_deref(),
        Some("sub/a.xml")
    );
    // `%E9` keeps its raw byte, so the merged href names a directory that does
    // not exist and the load fails (:1376) instead of loading the resource.
    assert_eq!(
        build_uri("sub/%E9x/", Some(doc_url)).as_deref(),
        Some("sub/%E9x/")
    );
    assert_eq!(
        build_uri("sub/a.xml", Some("sub/%E9x/")).as_deref(),
        Some("sub/%E9x/sub/a.xml")
    );
    // The HREF's own escape: the parser decodes `%20` and xmlSaveUri
    // re-escapes it, so the loader is handed the name LITERALLY.
    assert_eq!(
        build_uri("a%20b.xml", Some(doc_url)).as_deref(),
        Some("a%20b.xml")
    );
    // `%41` decodes to 'A', which needs no escape — the two are NOT alike.
    assert_eq!(
        build_uri("x%41.xml", Some(doc_url)).as_deref(),
        Some("xA.xml")
    );
    // :1221-1241 — the `file:`-drive exception keeps "/X:" verbatim.
    assert_eq!(
        build_uri("b.xml", Some("file:/C:/x/o.xml")).as_deref(),
        Some("file:/C:/x/b.xml")
    );
    assert_eq!(
        build_uri("", Some("file:/C:/x/o.xml")).as_deref(),
        Some("file:/C:/x/o.xml")
    );
}

#[test]
fn entity_decl_uri_resolution() {
    // SAX2.c:565-599: a SYSTEM id is resolved against the URI of the file
    // being parsed at DECLARATION time — the document's base for internal
    // declarations, the subset's own URI for external-subset ones.
    let dir = scratch("uri_res");
    // The base is a document FILE URI — xmlResolvePath strips its last
    // segment (uri.c:1911-1913) — so resolved URIs live in the directory.
    let dir_slash = dir.to_str().unwrap().replace('\\', "/");
    // xmlCanonicPath (uri-2.11.9.c:2429-2432): a path that already parses as
    // a URI reference comes back VERBATIM, so on Linux the resolved entity
    // URI carries NO `file:/` scheme; only the Windows drive arm (:2483-2495)
    // prepends it.
    let scheme = if cfg!(windows) { "file:/" } else { "" };
    let base = dir.join("doc.xml");
    let dir_str = base.to_str().unwrap();
    let expected = format!("{scheme}{dir_slash}/sub.ent");
    let (_, dtd) = parse_at_ok("<!DOCTYPE a [<!ENTITY e SYSTEM \"sub.ent\">]><a/>", dir_str);
    assert!(matches!(
        &dtd.entities["e"],
        EntityDecl::ExternalGeneralParsed { uri: Some(u), .. } if u == &expected
    ));
    // Inside the external subset, the base is the subset's own URI.
    write_file(&dir, "t.dtd", "<!ENTITY e SYSTEM \"sub.ent\">");
    let (_, dtd) = parse_at_ok("<!DOCTYPE a SYSTEM \"t.dtd\"><a/>", dir_str);
    assert!(matches!(
        &dtd.entities["e"],
        EntityDecl::ExternalGeneralParsed { uri: Some(u), .. } if u == &expected
    ));
}

#[test]
fn uri_length_limits() {
    // XML_MAX_URI_LENGTH (parser.h:11): the external-subset path checks
    // the system id AND the base (SAX2.c:417-421); the declaration path
    // checks only the resolved URI (SAX2.c:593). Both are RESOURCE_LIMIT.
    let long = "x".repeat(2001);
    let m = parse_at_err(&format!("<!DOCTYPE a SYSTEM \"{long}\"><a/>"), ".");
    assert!(m.contains("RESOURCE_LIMIT"), "{m}");
    // Declaration path, no base: the resolved URI is the id itself.
    dtd_err(&format!("<!DOCTYPE a [<!ENTITY e SYSTEM \"{long}\">]><a/>"));
    // Exactly 2000 bytes is fine (the cap is strictly '>').
    let exact = "x".repeat(2000);
    let (_, dtd) = parse_dtd(&format!(
        "<!DOCTYPE a [<!ENTITY e SYSTEM \"{exact}\">]><a/>"
    ));
    assert!(matches!(
        &dtd.entities["e"],
        EntityDecl::ExternalGeneralParsed { uri: Some(u), .. } if u.len() == 2000
    ));
}

// -- unparsed-entity-uri lookup -------------------------

#[test]
fn entity_uri_internal_declarations() {
    // Probes 1/2/3/5/13: an internal NDATA (or parsed-SYSTEM) declaration
    // carries its resolved system URI; an internal value-only entity, a
    // parameter-entity name (the separate `pentities` table is never
    // searched), a predefined name (the fallback's URI is NULL) and an
    // undeclared name all yield None.
    let (doc, _) = parse_at_ok(
        "<!DOCTYPE doc [<!NOTATION GIF SYSTEM 'gif.exe'><!ENTITY test SYSTEM 'test.jpg' NDATA GIF><!ENTITY parsed SYSTEM 'p.txt'><!ENTITY int \"v\"><!ENTITY % pe SYSTEM 'pe.ent'>]><doc/>",
        "input.xml",
    );
    assert_eq!(doc.entity_uri("test"), Some("test.jpg"));
    assert_eq!(doc.entity_uri("parsed"), Some("p.txt"));
    assert_eq!(doc.entity_uri("int"), None);
    assert_eq!(doc.entity_uri("pe"), None);
    assert_eq!(doc.entity_uri("amp"), None);
    assert_eq!(doc.entity_uri("nope"), None);
    assert_eq!(doc.entity_uri(""), None);
}

#[test]
fn entity_uri_external_subset_standalone_gate() {
    // Probes 6a/6b/6c: xmlGetDocEntity consults the external-subset table
    // only when standalone != 1; an internal first declaration always wins
    // and is never gated. URIs resolve against the DECLARING file's URI
    // (the subset file for external declarations, the input for internal).
    let dir = scratch("m210c3_entity_uri");
    let base = dir.join("doc.xml");
    let dir_str = base.to_str().unwrap();
    let dirfwd = dir_str.replace('\\', "/");
    let dirpart = dirfwd.trim_end_matches("doc.xml");
    // Same verbatim-canonic rule as entity_decl_uri_resolution: the `file:/`
    // scheme exists only on the Windows drive path (uri-2.11.9.c:2429-2432).
    let scheme = if cfg!(windows) { "file:/" } else { "" };
    write_file(&dir, "s.dtd", "<!ENTITY ext SYSTEM 'ext.gif' NDATA GIF>");
    // 6a: not standalone -> found (resolved against the SUBSET file).
    let (doc, _) = parse_at_ok("<!DOCTYPE doc SYSTEM \"s.dtd\"><doc/>", dir_str);
    let expected_ext = format!("{scheme}{dirpart}ext.gif");
    assert_eq!(doc.entity_uri("ext"), Some(expected_ext.as_str()));
    // 6b: standalone="yes" -> the external table is skipped.
    let (doc, _) = parse_at_ok(
        "<?xml version=\"1.0\" standalone=\"yes\"?><!DOCTYPE doc SYSTEM \"s.dtd\"><doc/>",
        dir_str,
    );
    assert_eq!(doc.entity_uri("ext"), None);
    // 6c: internal first declaration wins, even under standalone.
    write_file(&dir, "s2.dtd", "<!ENTITY both SYSTEM 'ext2.gif' NDATA GIF>");
    let (doc, _) = parse_at_ok(
        "<?xml version=\"1.0\" standalone=\"yes\"?><!DOCTYPE doc SYSTEM \"s2.dtd\" [<!NOTATION GIF SYSTEM 'gif.exe'><!ENTITY both SYSTEM 'int2.gif' NDATA GIF>]><doc/>",
        dir_str,
    );
    let expected_int = format!("{scheme}{dirpart}int2.gif");
    assert_eq!(doc.entity_uri("both"), Some(expected_int.as_str()));
}

#[test]
fn a_uri_that_is_written_out_again_escapes_its_colons() {
    let saved = |uri| save_reference(uri).unwrap();
    assert_eq!(saved("urn:publicid:-:P"), "urn:publicid%3A-%3AP");
    assert_eq!(saved("file:/C:/a:b"), "file:/C:/a%3Ab");
    assert_eq!(saved("a.xml"), "a.xml");
}
