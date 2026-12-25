//! Tests: output documents.

use super::*;

#[test]
fn document_elem_unbound_method_still_writes_xml() {
    // transform.c:3549-3552 — `xsltGetQNameURI` NULLs the value and the `style->errors++` is inert,
    // so `style->method` stays NULL and the file is XML (probed: rc 0). The BARE line (`zz:xml : no
    // namespace bound to prefix zz`) rides stderr, which a unit test cannot read —
    // own/method-2 is its witness under `--messages`; here the shape (SUCCESS, XML file)
    // is the assertion.
    let path = tmp_path("unbound-method");
    let _guard = FileGuard(path.clone());
    let xsl = sheet(&format!(
        r#"<xsl:template match="/"><r><xsl:document href="{path}" method="zz:xml"><d>d</d></xsl:document></r></xsl:template>"#
    ));
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<r xmlns:p=\"urn:p\"/>\n");
    let text = read_path(&path);
    assert!(text.starts_with("<?xml version=\"1.0\"?>"), "{text}");
    assert!(text.contains("<d>d</d>"), "{text}");
}

#[test]
fn document_elem_unbound_cdata_tokens_still_write_xml() {
    // transform.c:3660-3676 — the tokens land in the FRESH style's
    // stripSpaces, so the content run and the save are untouched: the file
    // is XML with the content, and the run SUCCEEDS (probed m2/m4, rc 0).
    let path = tmp_path("unbound-cdata");
    let _guard = FileGuard(path.clone());
    let xsl = sheet(&format!(
        r#"<xsl:template match="/"><r><xsl:document href="{path}" cdata-section-elements="zz:a good">d</xsl:document></r></xsl:template>"#
    ));
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<r xmlns:p=\"urn:p\"/>\n");
    let text = read_path(&path);
    assert!(text.contains("d"), "{text}");
    assert!(!text.contains("CDATA"), "{text}");
}

#[test]
fn document_elem_writes_content_to_file() {
    // probe 1: the element produces NO result nodes (`<r/>`); the file
    // carries the serialized content WITH the declaration (fresh style —
    // xsltNewStylesheet defaults, xslt.c:754).
    let path = tmp_path("basic");
    let _guard = FileGuard(path.clone());
    let xsl = sheet_ns(
        &format!(
            r#"<xsl:template match="/"><r><xt:document href="{path}"><d>d</d></xt:document></r></xsl:template>"#
        ),
        XT,
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<r/>\n");
    let text = read_path(&path);
    assert!(text.starts_with("<?xml version=\"1.0\"?>"), "{text}");
    assert!(text.contains("<d>d</d>"), "{text}");
}

#[test]
fn document_elem_open_writes_the_unescaped_name() {
    // xmlIO-2.11.9.c:2638-2650: the open URI- unescapes a scheme-less name before it opens it, so
    // the escaping that compute_filename produced is undone on disk. Probed: `href="a b"` and
    // `href="a%20b"` BOTH write a file named "a b" on the oracle.
    let plain = tmp_path("pct name");
    let escaped = tmp_path("pct%20name");
    let _guard = FileGuard(plain.clone());
    let xsl = sheet_ns(
        &format!(
            r#"<xsl:template match="/"><r><xt:document href="{escaped}"><d>d</d></xt:document></r></xsl:template>"#
        ),
        XT,
    );
    run(&xsl, "<doc/>").unwrap();
    let text = read_path(&plain);
    assert!(text.contains("<d>d</d>"), "{text}");
    assert!(
        !std::path::Path::new(&escaped).exists(),
        "the escaped name must NOT be written: {escaped}"
    );
}

#[test]
fn document_elem_open_save_keeps_the_slash() {
    // xmlSaveUri KEEPS '/' in the path
    // (uri-2.11.9.c:1248) and the parser UNESCAPES the href before that
    // (:604-612), so `href="a%2Fb"` reaches the open as "a/b".
    //
    // This test was changed: `xsltCheckWrite` now runs
    // first (transform.c:3491) and CREATES the directory the re-serialised
    // name needs (security.c:328-330), so the shape the oracle used to refuse
    // with "unable to save to a/b" now SUCCEEDS. Probed (own case
    // extfile-mkdir-slash): the oracle writes "a/b.xml" and leaves the folder
    // behind. The raw-name fallback of 2b-11 is still there but can no longer
    // be reached through a "%2F"; a shape that still needs it is
    // `href="a%3Cb"` on Windows, where the unescaped "a<b" cannot be created
    // (own case extfile-unescape-open).
    let path = tmp_path("fb%2Fsub");
    // The name that reaches the disk: the re-serialised one, with the '/'
    // back. The ESCAPED name is never written.
    let written = "../../target/extdoc-ut-fb/sub.xml";
    // Declared FIRST so it drops LAST: `remove_dir` refuses a directory that
    // still holds the file.
    let dir = std::path::Path::new(written)
        .parent()
        .expect("the name carries a directory")
        .to_path_buf();
    let _dir_guard = DirGuard(dir);
    let _guard = FileGuard(written.to_string());
    let xsl = sheet_ns(
        &format!(
            r#"<xsl:template match="/"><r><xt:document href="{path}"><d>d</d></xt:document></r></xsl:template>"#
        ),
        XT,
    );
    run(&xsl, "<doc/>").unwrap();
    let text = read_path(written);
    assert!(text.contains("<d>d</d>"), "{text}");
    assert!(
        !std::path::Path::new(&path).exists(),
        "the escaped name must NOT be written: {path}"
    );
}

#[test]
fn document_elem_open_keeps_a_double_escaped_name() {
    // The unescape runs ONCE: "%252D" opens "%2D", which is NOT the dash, so
    // a file named "%2D" is written (xmlFileOpenW's strcmp sees "%2D").
    let once = tmp_path("dbl%2D.txt");
    let twice = tmp_path("dbl%252D.txt");
    let _guard = FileGuard(once.clone());
    let xsl = sheet_ns(
        &format!(
            r#"<xsl:template match="/"><r><xt:document href="{twice}"><d>d</d></xt:document></r></xsl:template>"#
        ),
        XT,
    );
    run(&xsl, "<doc/>").unwrap();
    assert!(read_path(&once).contains("<d>d</d>"));
    assert!(
        !std::path::Path::new(&twice).exists(),
        "the raw name must NOT be written: {twice}"
    );
}

#[test]
fn document_elem_indent_wires_format_and_newlines() {
    // transform.c:3600-3614 → the fresh style's indent feeds xsltSaveResultTo: "yes" → format=1
    // indentation; "no" → no trailing newline; absent stays -1 (flat + trailing newline, the
    // defaults).
    let path = tmp_path("indent-yes");
    let _guard = FileGuard(path.clone());
    let xsl = sheet_ns(
        &format!(
            r#"<xsl:template match="/"><r><xt:document href="{path}" indent="yes"><d><e/></d></xt:document></r></xsl:template>"#
        ),
        XT,
    );
    run(&xsl, "<doc/>").unwrap();
    assert_eq!(
        read_path(&path),
        "<?xml version=\"1.0\"?>\n<d>\n  <e/>\n</d>\n"
    );

    let path2 = tmp_path("indent-no");
    let _guard2 = FileGuard(path2.clone());
    let xsl2 = sheet_ns(
        &format!(
            r#"<xsl:template match="/"><r><xt:document href="{path2}" indent="no"><d><e/></d></xt:document></r></xsl:template>"#
        ),
        XT,
    );
    run(&xsl2, "<doc/>").unwrap();
    assert_eq!(read_path(&path2), "<?xml version=\"1.0\"?>\n<d><e/></d>");
}

#[test]
fn document_elem_method_text_writes_plain_text() {
    // method="text" → xsltutils.c:1616-1655 — every
    // text node's content raw, no declaration, no markup, no escaping. The
    // literal <a>x &lt; y</a> z contributes "x < y" then " z".
    let path = tmp_path("doc-text");
    let _guard = FileGuard(path.clone());
    let xsl = sheet_ns(
        &format!(
            r#"<xsl:template match="/"><r><xt:document href="{path}" method="text"><a>x &lt; y</a> z</xt:document></r></xsl:template>"#
        ),
        XT,
    );
    run(&xsl, "<doc/>").unwrap();
    assert_eq!(read_path(&path), "x < y z");
}

#[test]
fn document_elem_method_text_over_an_element_only_tree_writes_an_empty_file() {
    // xsltSaveResultToFilename creates the file whenever the result has
    // children (xsltutils.c:1748) — even when the TEXT serialization of those
    // children is empty (method="text" over <r/> has no text nodes → an EMPTY
    // file, not "no file").
    let path = tmp_path("doc-text-empty");
    let _guard = FileGuard(path.clone());
    let xsl = sheet_ns(
        &format!(
            r#"<xsl:template match="/"><r><xt:document href="{path}" method="text"><r/></xt:document></r></xsl:template>"#
        ),
        XT,
    );
    run(&xsl, "<doc/>").unwrap();
    assert_eq!(read_path(&path), "");
}

#[test]
fn document_elem_method_html_writes_html_with_the_meta_charset() {
    // method="html" → the html serializer with the
    // meta charset set first (xsltutils.c:1597-1605). No XML declaration.
    let path = tmp_path("doc-html");
    let _guard = FileGuard(path.clone());
    let xsl = sheet_ns(
        &format!(
            r#"<xsl:template match="/"><r><xt:document href="{path}" method="html"><html><head><title>t</title></head></html></xt:document></r></xsl:template>"#
        ),
        XT,
    );
    run(&xsl, "<doc/>").unwrap();
    let text = read_path(&path);
    assert!(!text.starts_with("<?xml"), "{text}");
    assert!(text.contains("charset=UTF-8"), "{text}");
    assert!(text.contains("<title>t</title>"), "{text}");
}

#[test]
fn document_elem_href_resolves_against_the_output_file() {
    // transform.c:5890-5893 stores the `-o` path as ctxt->outputFile and
    // :3468 uses it as the xmlBuildURI base, so a relative @href lands
    // BESIDE the output file instead of in the cwd. An absolute-path href
    // keeps its own path (uri-2.11.9.c:2060-2066).
    let child = "../../target/extdoc-ut-outbase-child.xml";
    let _guard = FileGuard(child.to_string());
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><r><xt:document href="extdoc-ut-outbase-child.xml"><d>d</d></xt:document></r></xsl:template>"#,
        XT,
    );
    run_with_output(&xsl, "<doc/>", Some("../../target/extdoc-ut-outbase.xml")).unwrap();
    assert!(read_path(child).contains("<d>d</d>"));
    // The base does not reach a reference that carries a scheme
    // (uri-2.11.9.c:1932-1938) — pinned by ext_doc_compute_filename_with_base.
}

#[test]
fn document_elem_file_uri_href_opens_the_translated_path() {
    // xsltSaveResultToFilename opens through
    // xmlFdOpen → xmlConvertUriToPath (xmlIO.c:681-716), so a file:-scheme
    // href writes to the PATH it names. The href keeps its scheme through
    // compute_filename_with_base (uri-2.11.9.c:1932-1938) and is translated
    // only at the open. Every file: form keeps a leading '/', so the target
    // must be ABSOLUTE (on Windows the drive-letter strip turns
    // "file:///C:/x" into "C:/x"; elsewhere the slash is part of the path).
    let dir = std::env::current_dir()
        .unwrap()
        .join("../../target")
        .canonicalize()
        .unwrap();
    // canonicalize() may hand back the Windows verbatim prefix `\\?\`.
    let dir = dir.to_string_lossy().replace('\\', "/");
    let dir = dir.strip_prefix("//?/").unwrap_or(&dir).to_string();
    let path = format!("{dir}/extdoc-ut-fileuri.xml");
    let _guard = FileGuard(path.clone());
    let uri = format!("file:///{}", path.trim_start_matches('/'));
    let xsl = sheet_ns(
        &format!(
            r#"<xsl:template match="/"><r><xt:document href="{uri}"><d>d</d></xt:document></r></xsl:template>"#
        ),
        XT,
    );
    run(&xsl, "<doc/>").unwrap();
    assert!(read_path(&path).contains("<d>d</d>"));
}

#[test]
fn document_elem_append_opens_the_raw_name() {
    // transform.c:3826-3830 — the append branch calls fopen() on the RAW
    // filename, so a URI-named href is NOT translated back to a path and the
    // open fails on BOTH platforms (Windows: the name's stream part carries
    // '/', which CreateFileW refuses; Linux: no "file:src" directory exists)
    // → "unable to save to" → the transform fails (:3839-3842).
    // The security walk runs on the SCHEME-STRIPPED path first
    // (security.c:352-382): "src" EXISTS in the crate dir, so nothing is
    // created there and the failure is the RAW open alone, on both platforms.
    // A bare "file:relative.xml" would NOT pin this: on Windows NTFS the raw
    // name opens as an ALTERNATE DATA STREAM of a new "file" parent file
    // (probed: the run SUCCEEDS and leaves a zero-byte "file" behind), so the
    // failure shape would differ per platform. A "file:///..." href would not
    // pin it on Linux either: there the mkdir walk on the stripped
    // "/../../target" hits EACCES for a non-root user and a FAILED mkdir is a
    // SILENT SKIP (transform.c:3491-3500), so the run would SUCCEED there.
    let uri = "file:src/x.xml";
    let xsl = sheet_ns(
        &format!(
            r#"<xsl:template match="/"><r><xt:document href="{uri}" append="true"><d>d</d></xt:document></r></xsl:template>"#
        ),
        XT,
    );
    let err = run(&xsl, "<doc/>").unwrap_err();
    assert!(
        err.verbatim().contains("unable to save to"),
        "expected a save failure, got {err:?}"
    );
}

#[test]
fn document_elem_http_href_fails_the_run() {
    // An `http://` href: the judge's HTTP handler takes the name (xmlIO.c:1756-1760), its memory
    // buffer always opens, and the PUT at buffer CLOSE fails SILENTLY (errno 0) — so the open
    // raises NO `I/O error` line and the run fails with the prefix + "unable to save to" (probed:
    // rc 9, three lines, NO file). The line rides stderr, which this test cannot read —
    // own/ioerr-doc-http checks it under `--messages`; here the shape (the run FAILS with the save
    // message) is the assertion.
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><r><xt:document href="http://127.0.0.1:1/o.xml"><d>d</d></xt:document></r></xsl:template>"#,
        XT,
    );
    let err = run(&xsl, "<doc/>").unwrap_err();
    assert!(
        err.verbatim()
            .contains("xsltDocumentElem: unable to save to http://127.0.0.1:1/o.xml"),
        "expected a save failure, got {err:?}"
    );
}

#[cfg(windows)]
#[test]
fn document_elem_open_recovers_on_the_raw_name() {
    // The RECOVERY shape: the unescaped attempt FAILS and the raw one OPENS, so the run SUCCEEDS.
    // On Windows "a<b.xml" cannot be created (ERROR_INVALID_NAME → EINVAL), so `href="a%3Cb.xml"`
    // writes the RAW name; the judge answered rc 0, the file `a%3Cb.xml`, and ONE `I/O error :
    // Invalid argument` for the failed attempt (probed: own case ioerr-doc-recovery). The line
    // rides stderr, which this test cannot read — the difftest case checks it under `--messages`;
    // here the shape itself is the assertion. The href IS the raw name: its unescaped candidate
    // holds a '<', which Windows refuses (ERROR_INVALID_NAME → EINVAL), so the fallback runs.
    let name = tmp_path("rec%3Cname");
    let unescaped = name.replace("%3C", "<");
    let _guard = FileGuard(name.clone());
    let xsl = sheet_ns(
        &format!(
            r#"<xsl:template match="/"><r><xt:document href="{name}"><d>d</d></xt:document></r></xsl:template>"#
        ),
        XT,
    );
    run(&xsl, "<doc/>").expect("the raw name must open after the unescaped one fails");
    assert!(read_path(&name).contains("<d>d</d>"));
    assert!(
        !std::path::Path::new(&unescaped).exists(),
        "the unescaped name must NOT be written: {unescaped}"
    );
}

#[test]
fn a_forbidden_document_element_is_skipped_and_fails_the_run() {
    // transform.c:3489-3497 under `--nowrite`: the element is SKIPPED (no file at all — the check
    // runs before the content and the save) and the denial is RECORDED, so the run ends `Err` and
    // transform.c:6171-6174 nulls the result → sxsltproc exits 9. Probed: `--nowrite` +
    // `xsl:document` → rc 9, EMPTY stdout, no file.
    let path = tmp_path("sec-nowrite-doc");
    let _guard = FileGuard(path.clone());
    let xsl = sheet_ns(
        &format!(
            r#"<xsl:template match="/"><r><xt:document href="{path}"><d>d</d></xt:document></r></xsl:template>"#
        ),
        XT,
    );
    let err = run_sec(&xsl, "<doc/>", &forbidding()).unwrap_err();
    assert!(
        err.verbatim().contains("write rights for"),
        "expected the denial, got {err:?}"
    );
    assert!(
        !std::path::Path::new(&path).exists(),
        "the refused file must NOT be written: {path}"
    );
}

#[test]
fn a_refused_document_element_does_not_stop_the_walk() {
    // transform.c:3497 RETURNS from the element only — `CHECK_STOPPED` tests XSLT_STATE_STOPPED and
    // a denial raised XSLT_STATE_ERROR, so the sequence constructor goes on. Probed
    // (`two-docs-one-denied`): with `--writesubtree p2.xml` the FIRST element is refused and the
    // SECOND still writes its file.
    let refused = tmp_path("sec-walk-refused");
    let kept = tmp_path("sec-walk-kept");
    let _guard = FileGuard(kept.clone());
    let sec = SecurityPrefs {
        write_file: crate::parse::parser::SecCheck::Subtree(Some(kept.clone())),
        ..SecurityPrefs::default()
    };
    let xsl = sheet_ns(
        &format!(
            r#"<xsl:template match="/"><r>
                     <xt:document href="{refused}"><a/></xt:document>
                     <xt:document href="{kept}"><b/></xt:document>
                   </r></xsl:template>"#
        ),
        XT,
    );
    let err = run_sec(&xsl, "<doc/>", &sec).unwrap_err();
    assert!(err.verbatim().contains("write rights for"), "{err:?}");
    assert!(
        std::path::Path::new(&kept).is_file(),
        "the ALLOWED element must still write"
    );
    assert!(
        !std::path::Path::new(&refused).exists(),
        "the refused one must NOT: {refused}"
    );
}

#[test]
fn a_host_hook_that_allows_a_write_writes_the_file() {
    // The hook's 1 carries on (security.c:302's `if (ret == 0)` is false):
    // the element writes and the run SUCCEEDS — nothing was refused.
    let path = tmp_path("sec-hook-allowed");
    let _guard = FileGuard(path.clone());
    let xsl = sheet_ns(
        &format!(
            r#"<xsl:template match="/"><r><xt:document href="{path}"><d>d</d></xt:document></r></xsl:template>"#
        ),
        XT,
    );
    let hook: HostSecHook = std::sync::Arc::new(|_slot, _value| Some(1));
    run_sec_hooked(&xsl, "<doc/>", hook).unwrap();
    assert!(read_path(&path).contains("<d>d</d>"));
}

#[test]
fn document_elem_method_unbound_prefix_serializes_as_xml() {
    // xsltutils.c:884-891 — a prefix that is NOT
    // bound sets `*name = NULL`, so transform.c:3550 bumps the inert
    // `style->errors++` and `style->method` stays NULL: the element writes
    // XML and SUCCEEDS. The local part "html" never reaches the save.
    let path = tmp_path("doc-method-unbound");
    let _guard = FileGuard(path.clone());
    let xsl = sheet_ns(
        &format!(
            r#"<xsl:template match="/"><r><xt:document href="{path}" method="bar:html"><d>d</d></xt:document></r></xsl:template>"#
        ),
        XT,
    );
    run(&xsl, "<doc/>").unwrap();
    let text = read_path(&path);
    assert!(text.starts_with("<?xml version=\"1.0\"?>"), "{text}");
    assert!(text.contains("<d>d</d>"), "{text}");
}

#[test]
fn document_elem_method_unbound_prefix_allows_the_html_auto_detection() {
    // transform.c:3762-3766 tests the RESOLVED `method == NULL`, so an
    // unbound prefix still lets an unbound <html> first-significant root flip
    // the type to HTML_DOCUMENT_NODE and the file goes out as html.
    let path = tmp_path("doc-method-unbound-html");
    let _guard = FileGuard(path.clone());
    let xsl = sheet_ns(
        &format!(
            r#"<xsl:template match="/"><r><xt:document href="{path}" method="bar:html"><html><head><title>t</title></head></html></xt:document></r></xsl:template>"#
        ),
        XT,
    );
    run(&xsl, "<doc/>").unwrap();
    let text = read_path(&path);
    assert!(!text.starts_with("<?xml"), "{text}");
    assert!(text.contains("charset=UTF-8"), "{text}");
    assert!(text.contains("<title>t</title>"), "{text}");
}

#[test]
fn document_elem_method_bound_prefix_writes_an_empty_file() {
    // a BOUND
    // prefix leaves `style->methodURI` set, the save refuses it
    // (xsltutils.c:1578-1584) and `xsltSaveResultToFilename` DISCARDS that
    // -1 (:1766) — the file was already created empty at :1758. So the run
    // SUCCEEDS and the file is EMPTY, whatever the local part says.
    for (name, method) in [
        ("foo-html", "foo:html"),
        ("foo-xml", "foo:xml"),
        ("foo-text", "foo:text"),
        ("xml-html", "xml:html"),
    ] {
        let path = tmp_path(&format!("doc-method-{name}"));
        let _guard = FileGuard(path.clone());
        let xsl = sheet_ns(
            &format!(
                r#"<xsl:template match="/"><r><xt:document href="{path}" method="{method}"><d>d</d></xt:document></r></xsl:template>"#
            ),
            &format!("{XT} xmlns:foo=\"urn:foo\""),
        );
        run(&xsl, "<doc/>").unwrap();
        assert_eq!(
            read_path(&path),
            "",
            "method={method} must leave an empty file"
        );
    }
}

#[test]
fn document_elem_method_xhtml_writes_the_html_dump() {
    //
    // transform.c:3702-3710 LOGS "unsupported method xhtml" and does NOT
    // `goto error` — `ctxt->type = XSLT_OUTPUT_HTML` and
    // `htmlNewDocNoDtD(doctypeSystem, doctypePublic)`, so the content runs
    // and the save takes the XHTML arm (xsltutils.c:1607-1615). That arm's
    // methodURI check (:1578-1584) EXEMPTS `method == "xhtml"`, so unlike
    // [`DocElemMethod::Refused`] the file IS written; only
    // transform.c:6173 fails the run afterwards.
    let cases: &[(&str, &str, &str, &str)] = &[
        ("plain", "p:xhtml", "", "<p>x</p>\n"),
        (
            "system",
            "p:xhtml",
            r#" doctype-system="s.dtd""#,
            "<!DOCTYPE html SYSTEM \"s.dtd\">\n<p>x</p>\n",
        ),
        (
            "public",
            "p:xhtml",
            r#" doctype-public="-//X//EN""#,
            "<!DOCTYPE html PUBLIC \"-//X//EN\">\n<p>x</p>\n",
        ),
        (
            "both-ids",
            "p:xhtml",
            r#" doctype-system="s.dtd" doctype-public="-//X//EN""#,
            "<!DOCTYPE html PUBLIC \"-//X//EN\" \"s.dtd\">\n<p>x</p>\n",
        ),
        // :871-879 — the "xml:" prefix is assumed without a lookup, so the
        // local part still lands in the :3702 arm (probe: n.html, o.html).
        ("xml-prefix", "xml:xhtml", "", "<p>x</p>\n"),
        // :3706 never calls `xsltGetHTMLIDs`, so the version is IGNORED:
        // version="5" gives NO doctype (probe: j.html = 9 bytes, while
        // `p:html version="5"` would build the HTML 4.0 Transitional one).
        ("version-5", "p:xhtml", r#" version="5""#, "<p>x</p>\n"),
        (
            "version-bogus",
            "p:xhtml",
            r#" version="bogus""#,
            "<p>x</p>\n",
        ),
    ];
    for &(name, method, extra, want) in cases {
        assert_eq!(
            run_xhtml_doc(name, method, extra, "<p>x</p>"),
            want,
            "method={method}"
        );
    }
    // The content shapes that are NOT `<p>x</p>`.
    assert_eq!(
        run_xhtml_doc("nested2", "p:xhtml", "", "<p>a<b>c</b></p>"),
        "<p>a<b>c</b></p>\n"
    );
    assert_eq!(run_xhtml_doc("text", "p:xhtml", "", "plain"), "plain\n");
}

#[test]
fn document_elem_method_xhtml_file_gate() {
    // htmlNewDocNoDtD(doctypeSystem, doctypePublic) (:3706) links a DTD child into `doc->children`
    // ONLY when an id is set (HTMLparser.c:2256-2265) and NEVER consults the version. An EMPTY
    // content therefore leaves `result->children == NULL` → xsltutils.c:1748 returns BEFORE the
    // open → NO file; with an id the child is there → the file is created, but xsltSaveResultTo's
    // DTD-only arm (:1573-1576) writes NOTHING into it. Probed: "p:xhtml empty" → none, "+system
    // empty" → 0 bytes, "+version=5 empty" → none.
    for (name, extra, want) in [
        ("xhtml-empty", "", None),
        ("xhtml-empty-system", r#" doctype-system="s.dtd""#, Some("")),
        ("xhtml-empty-version", r#" version="5""#, None),
        ("xhtml-empty-version-bogus", r#" version="bogus""#, None),
    ] {
        let path = tmp_path(&format!("doc-method-{name}"));
        let _guard = FileGuard(path.clone());
        let xsl = sheet_ns(
            &format!(
                r#"<xsl:template match="/"><r><xt:document href="{path}" method="p:xhtml"{extra}></xt:document></r></xsl:template>"#
            ),
            &format!("{XT} xmlns:p=\"urn:p\""),
        );
        assert!(
            run(&xsl, "<doc/>").is_err(),
            "method shape {name} must fail"
        );
        let exists = std::path::Path::new(&path).exists();
        match want {
            Some(bytes) => assert_eq!(read_path(&path), bytes, "shape {name}"),
            None => assert!(!exists, "shape {name} must leave NO file"),
        }
    }
}

#[test]
fn document_elem_method_xhtml_format_is_always_on() {
    // htmlDocContentDumpOutput hardcodes format 1 (HTMLtree.c:1175-1178), so `indent="no"` does NOT
    // flatten the dump — while the method="html" arm normalises only -1 → 1 and keeps 0
    // (xsltutils.c:1602-1603). Probe: `p:xhtml` indent="no" over `<div><p>a</p><p>b</p></div>` → 31
    // bytes WITH the format newlines (z2.html), the method="html" control with indent="no" → 28
    // flat bytes (z5.html).
    let flat = "<div><p>a</p><p>b</p></div>\n";
    assert_ne!(
        run_xhtml_doc(
            "xhtml-divs-indent-no",
            "p:xhtml",
            r#" indent="no""#,
            "<div><p>a</p><p>b</p></div>"
        ),
        flat,
        "indent=\"no\" must NOT flatten the xhtml dump"
    );
    assert_eq!(
        run_xhtml_doc(
            "xhtml-divs-indent-no2",
            "p:xhtml",
            r#" indent="no""#,
            "<div><p>a</p><p>b</p></div>"
        ),
        "<div>\n<p>a</p>\n<p>b</p>\n</div>\n"
    );
    assert_eq!(
        run_xhtml_doc("xhtml-divs", "p:xhtml", "", "<div><p>a</p><p>b</p></div>"),
        "<div>\n<p>a</p>\n<p>b</p>\n</div>\n"
    );
}

#[test]
fn document_elem_method_malformed_values_fail() {
    // transform.c:3556-3561 — the values the C refuses: an unprefixed
    // unknown name, a leading ':' and an EMPTY value (xsltutils.c:846-859
    // leaves them standing) and "xml:" (:874-876). A BOUND prefix with an
    // unknown local part dies in the content run (:3721-3724) BEFORE the
    // save, so no file appears either. Probe round 2: rc 1 on all of them.
    // "foo:xhtml" is NOT in this list: :3702-3710
    // only LOGS "unsupported method xhtml" and carries on, so it writes the
    // html dump — see document_elem_method_xhtml_*.
    for bad in [":xml", "xml:", "", "xmlxml", "foo:bar", "bar"] {
        let xsl = sheet_ns(
            &format!(
                r#"<xsl:template match="/"><r><xt:document href="../../target/doc-method-bad.xml" method="{bad}"><d/></xt:document></r></xsl:template>"#
            ),
            &format!("{XT} xmlns:foo=\"urn:foo\""),
        );
        assert!(run(&xsl, "<doc/>").is_err(), "method={bad:?} must fail");
    }
}

#[test]
fn document_elem_invalid_method_still_writes_the_file() {
    // transform.c:3556-3561 is a WARNING (`style->warnings++`), not an abort — and `style->method`
    // was already NULLed at :3544, so the element takes the XML branch (:3728-3729),
    // `xsltSaveResultToFilename` writes it, and only transform.c:6173 (`ctxt->state !=
    // XSLT_STATE_OK`) fails the run afterwards. Probed: rc 1 WITH 31 bytes on disk.
    for (name, bad) in [
        ("empty", ""),
        ("colon", ":xml"),
        ("xmlcolon", "xml:"),
        ("unknown", "xmlxml"),
        ("bar", "bar"),
    ] {
        let path = tmp_path(&format!("doc-method-defer-{name}"));
        let _guard = FileGuard(path.clone());
        let xsl = sheet_ns(
            &format!(
                r#"<xsl:template match="/"><r><xt:document href="{path}" method="{bad}"><d>d</d></xt:document></r></xsl:template>"#
            ),
            XT,
        );
        assert!(
            run(&xsl, "<doc/>").is_err(),
            "method={bad:?} must still fail"
        );
        // The oracle's bytes for this shape (probe, 31 bytes).
        assert_eq!(read_path(&path), "<?xml version=\"1.0\"?>\n<d>d</d>\n");
    }
}

#[test]
fn document_elem_invalid_standalone_indent_omit_write_the_file() {
    // The same WARNING shape for the other three attributes
    // (transform.c:3591-3596 / :3609-3613 / :3626-3630): the fresh style
    // keeps its default, so the file goes out as plain XML and the run
    // still fails at transform.c:6173.
    for (name, attr) in [
        ("standalone", r#"standalone="maybe""#),
        ("indent", r#"indent="maybe""#),
        ("omit", r#"omit-xml-declaration="maybe""#),
    ] {
        let path = tmp_path(&format!("doc-attr-defer-{name}"));
        let _guard = FileGuard(path.clone());
        let xsl = sheet_ns(
            &format!(
                r#"<xsl:template match="/"><r><xt:document href="{path}" {attr}><d>d</d></xt:document></r></xsl:template>"#
            ),
            XT,
        );
        assert!(run(&xsl, "<doc/>").is_err(), "{attr} must still fail");
        assert_eq!(read_path(&path), "<?xml version=\"1.0\"?>\n<d>d</d>\n");
    }
}

#[test]
fn document_elem_failing_content_still_writes_the_partial_file() {
    // transform.c:3745 IGNORES `xsltApplySequenceConstructor`'s outcome, so a failing instruction
    // inside the content leaves the PARTIAL tree on disk and the error surfaces only at
    // transform.c:6173. Probe: rc 1 + `<?xml version="1.0"?>\n<p>a</p>\n` — the `<p>b</p>` after
    // the failure is never reached.
    let path = tmp_path("doc-partial-content");
    let _guard = FileGuard(path.clone());
    let xsl = sheet_ns(
        &format!(
            r#"<xsl:template match="/"><r><xt:document href="{path}"><p>a</p><xsl:if test="$undef">z</xsl:if><p>b</p></xt:document></r></xsl:template>"#
        ),
        XT,
    );
    assert!(run(&xsl, "<doc/>").is_err());
    assert_eq!(read_path(&path), "<?xml version=\"1.0\"?>\n<p>a</p>\n");
}

#[test]
fn document_elem_invalid_method_over_an_empty_tree_writes_no_file() {
    // The deferred error does NOT create a file on its own: a result with no
    // children makes `xsltSaveResultToFilename` return at xsltutils.c:1748-1749
    // BEFORE `xmlOutputBufferCreateFilename`, so the run fails with nothing on
    // disk either.
    let path = tmp_path("doc-method-defer-childless");
    let _guard = FileGuard(path.clone());
    let xsl = sheet_ns(
        &format!(
            r#"<xsl:template match="/"><r><xt:document href="{path}" method="bar"><xsl:if test="false()">x</xsl:if></xt:document></r></xsl:template>"#
        ),
        XT,
    );
    assert!(run(&xsl, "<doc/>").is_err());
    assert!(
        !std::path::Path::new(&path).exists(),
        "a childless result must leave no file"
    );
}

#[test]
fn document_elem_html_doctype_over_empty_content_writes_an_empty_file() {
    // A doctype attribute — an EMPTY string counts (`!= NULL` is what :3688
    // tests) — or a version that IS in xsltHTMLVersions fills the ids, so
    // the DTD child exists and the file is opened EMPTY.
    for (name, attrs) in [
        ("system", r#"method="html" doctype-system="s.dtd""#),
        (
            "public",
            r#"method="html" doctype-public="-//W3C//DTD HTML 4.01//EN""#,
        ),
        ("system-empty", r#"method="html" doctype-system="""#),
        ("public-empty", r#"method="html" doctype-public="""#),
        ("version-5", r#"method="html" version="5""#),
        ("version-4.01", r#"method="html" version="4.01""#),
        ("version-3.2", r#"method="html" version="3.2""#),
    ] {
        let path = doc_elem_empty(&format!("doc-html-dtd-{name}"), attrs, XT);
        let _guard = FileGuard(path.clone());
        assert_eq!(read_path(&path), "", "{attrs} must leave an EMPTY file");
    }
}

#[test]
fn document_elem_html_without_ids_over_empty_content_writes_no_file() {
    // htmlNewDocNoDtD(NULL, NULL) creates no intSubset (HTMLparser.c:2256),
    // so children stays NULL and :1748-1749 returns before the open
    // (probe e/f: version="bogus", version="", no version at all).
    for (name, attrs) in [
        ("version-bogus", r#"method="html" version="bogus""#),
        ("version-empty", r#"method="html" version="""#),
        ("no-ids", r#"method="html""#),
    ] {
        let path = doc_elem_empty(&format!("doc-html-nodtd-{name}"), attrs, XT);
        let _guard = FileGuard(path.clone());
        assert!(
            !std::path::Path::new(&path).exists(),
            "{attrs} must leave NO file"
        );
    }
}

#[test]
fn document_elem_bound_html_prefix_over_empty_content_matches_html() {
    // :3686 compares the LOCAL part only, so a BOUND prefix lands in the
    // same html branch: "foo:html" + an id → a 0-byte file (probe h/h2),
    // "foo:html" with no ids → none (h3), and "foo:text"/"foo:xml" keep
    // `xmlNewDoc` (:3713/:3730) → none (i/j).
    for (name, attrs, expect) in [
        (
            "foo-html-system",
            r#"method="foo:html" doctype-system="s.dtd""#,
            true,
        ),
        ("foo-html-version", r#"method="foo:html" version="5""#, true),
        ("foo-html-noids", r#"method="foo:html""#, false),
        (
            "foo-text-system",
            r#"method="foo:text" doctype-system="s.dtd""#,
            false,
        ),
        (
            "foo-xml-system",
            r#"method="foo:xml" doctype-system="s.dtd""#,
            false,
        ),
    ] {
        let path = doc_elem_empty(
            &format!("doc-method-dtd-{name}"),
            attrs,
            &format!("{XT} xmlns:foo=\"urn:foo\""),
        );
        let _guard = FileGuard(path.clone());
        let exists = std::path::Path::new(&path).exists();
        assert_eq!(
            exists,
            expect,
            "{attrs} must leave {} a file",
            if expect { "" } else { "NO" }
        );
        if expect {
            assert_eq!(read_path(&path), "", "the save refuses a methodURI (:1578)");
        }
    }
}

#[test]
fn document_elem_non_html_methods_over_empty_content_write_no_file() {
    // `xmlNewDoc` has no intSubset, and the post-processing that attaches
    // one (:3796-3803) only runs when a ROOT exists (:3751) — so an empty
    // content leaves children NULL and no file, whatever the ids say
    // (probe j/k/m: text, xml, no method).
    for (name, attrs) in [
        ("text", r#"method="text" doctype-system="s.dtd""#),
        ("xml", r#"method="xml" doctype-system="s.dtd""#),
        ("none", r#"doctype-system="s.dtd""#),
    ] {
        let path = doc_elem_empty(&format!("doc-nodtd-{name}"), attrs, XT);
        let _guard = FileGuard(path.clone());
        assert!(
            !std::path::Path::new(&path).exists(),
            "{attrs} must leave NO file"
        );
    }
}

#[test]
fn document_elem_html_doctype_with_content_still_writes_the_doctype() {
    // The gate must not swallow a NON-empty result — the DTD-only arm needs
    // `children->next == NULL` (xsltutils.c:1574-1575), so with content the
    // dump runs (probe: html + version="5" + `<p>x</p>` → 25 bytes).
    let path = tmp_path("doc-html-dtd-content");
    let _guard = FileGuard(path.clone());
    let xsl = sheet_ns(
        &format!(
            r#"<xsl:template match="/"><r><xt:document href="{path}" method="html" version="5"><p>x</p></xt:document></r></xsl:template>"#
        ),
        XT,
    );
    run(&xsl, "<doc/>").unwrap();
    let text = read_path(&path);
    assert!(text.starts_with("<!DOCTYPE html>\n"), "{text}");
    assert!(text.contains("<p>x</p>"), "{text}");
}

#[test]
fn cdata_branch_beats_doe_marker() {
    // The cdata branch comes FIRST (:909 before the noescape branch at
    // :929): marked text into a cdata-section element still becomes
    // CDATA — the marker is moot (CDATA dumps raw).
    let xsl = sheet(
        r#"<xsl:output cdata-section-elements="out"/><xsl:template match="/"><out><xsl:value-of select="doc/t" disable-output-escaping="yes"/></out></xsl:template>"#,
    );
    let out = run(&xsl, "<doc><t>&lt;b&gt;&amp;</t></doc>").unwrap();
    assert_eq!(ser(&out), "<out xmlns:p=\"urn:p\"><![CDATA[<b>&]]></out>\n");
}

#[test]
fn cdata_requires_xml_output_type() {
    // method="text" → ctxt->type != XML (:5911-5983) → no CDATA nodes;
    // the text is plain and escaped as usual (the file/result dump for
    // method=text itself is separate — here only the branch).
    let xsl = sheet(
        r#"<xsl:output method="text" cdata-section-elements="out"/><xsl:template match="/"><out><xsl:value-of select="doc/t"/></out></xsl:template>"#,
    );
    let out = run(&xsl, "<doc><t>a&amp;b</t></doc>").unwrap();
    assert_eq!(ser(&out), "<out xmlns:p=\"urn:p\">a&amp;b</out>\n");
}

#[test]
fn document_elem_method_toggles_output_type() {
    // The document element's OWN method attribute sets ctxt->type for its
    // content run (:3684-3739; an ABSENT method forces XML at :3728-3729)
    // while the MAIN style's cdataSection stays in force (ctxt->style is
    // never swapped) — and the type is restored afterwards (:3853). The file
    // is now serialized by the REAL method=text branch (xsltutils.c:1616-
    // 1655): every text node's content raw, no markup, no declaration.
    let path = tmp_path("doc-cdata");
    let _guard = FileGuard(path.clone());
    let xsl = sheet_ns(
        &format!(
            r#"<xsl:output cdata-section-elements="d"/><xsl:template match="/"><r><xt:document href="{path}" method="text"><d>a&amp;b</d></xt:document><d>after</d></r></xsl:template>"#
        ),
        XT,
    );
    let out = run(&xsl, "<doc/>").unwrap();
    // method="text" → the file is the TEXT serialization: the literal
    // <d>a&amp;b</d> contributes its parsed text "a&b" (&amp; → &), written
    // raw with no <d> markup and no CDATA wrapper.
    let text = read_path(&path);
    assert_eq!(text, "a&b", "{text}");
    // After the element the main type is back → the result-tree `d`
    // IS a CDATA node again.
    assert_eq!(ser(&out), "<r><d><![CDATA[after]]></d></r>\n");
}

#[test]
fn output_reads_static_file_then_dynamic_href() {
    // saxon:output @file — the STATIC name-only read (comp->filename).
    let path = tmp_path("saxon-file");
    let _guard = FileGuard(path.clone());
    let xsl = sheet_ns(
        &format!(
            r#"<xsl:template match="/"><r><saxon:output file="{path}">x</saxon:output></r></xsl:template>"#
        ),
        SAXON,
    );
    run(&xsl, "<doc/>").unwrap();
    assert!(read_path(&path).starts_with("<?xml"));

    // ... and @href when @file is absent (the dynamic SAXON-ns read,
    // transform.c:3410-3413).
    let path2 = tmp_path("saxon-href");
    let _guard2 = FileGuard(path2.clone());
    let xsl2 = sheet_ns(
        &format!(
            r#"<xsl:template match="/"><r><saxon:output href="{path2}">x</saxon:output></r></xsl:template>"#
        ),
        SAXON,
    );
    run(&xsl2, "<doc/>").unwrap();
    assert!(read_path(&path2).starts_with("<?xml"));
}

#[test]
fn write_select_is_an_xpath_expression() {
    // transform.c:3419-3438 (bug #59212): @select evaluates to the URL.
    // An UNPREFIXED step works; the input carries the filename in @name.
    let path = tmp_path("wselect");
    let _guard = FileGuard(path.clone());
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><r><redirect:write select="doc/@name">w</redirect:write></r></xsl:template>"#,
        REDIRECT,
    );
    let input = format!("<doc name=\"{path}\"/>");
    run(&xsl, &input).unwrap();
    assert!(read_path(&path).starts_with("<?xml"));
}

#[test]
fn xsl_document_writes_without_marking() {
    // probes 37/38 round 1: xsl:document (XSLT ns) works unmarked — the
    // is_xslt_elem arm dispatches it (preproc.c:2331 compiles it directly).
    let path = tmp_path("xsl-doc");
    let _guard = FileGuard(path.clone());
    let xsl = sheet(&format!(
        r#"<xsl:template match="/"><r><xsl:document href="{path}">d</xsl:document></r></xsl:template>"#
    ));
    run(&xsl, "<doc/>").unwrap();
    assert!(read_path(&path).starts_with("<?xml"));
}

#[test]
fn document_elem_without_href_fails() {
    // transform.c:3459-3463 — no URL → "href/URI-Reference not found".
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><r><xt:document>d</xt:document></r></xsl:template>"#,
        XT,
    );
    assert!(run(&xsl, "<doc/>").is_err());
}

#[test]
fn document_elem_href_error_lets_the_walk_continue() {
    // probe5 shape f: transform.c:3459-3462 LOGS the pair and
    // RETURNS, so the walk CONTINUES — a later <xt:document> with a valid href
    // still writes its file (the judge writes out.xml; rc 9 on both sides,
    // empty stdout). The run fails only at the END (transform.c:6171-6175).
    let child = tmp_path("doccont-child");
    let _guard = FileGuard(child.clone());
    let xsl = sheet_ns(
        &format!(
            r#"<xsl:template match="/"><r><xt:document/><xt:document href="{child}"><d>d</d></xt:document></r></xsl:template>"#
        ),
        XT,
    );
    let err = run(&xsl, "<doc/>").unwrap_err();
    assert!(
        err.verbatim()
            .contains("xsltDocumentElem: href/URI-Reference not found"),
        "expected the not-found pair, got {err:?}"
    );
    assert!(read_path(&child).contains("<d>d</d>"));
}

#[test]
fn document_elem_save_failure_lets_the_walk_continue() {
    // probe5 shape g: transform.c:3839-3842 LOGS the save
    // failure and falls to the `error:` label (:3850-3863), so the walk
    // CONTINUES — the element AFTER the failed save still writes its file.
    // The failing href is a path under a FILE (blk.txt/o.xml): both open
    // candidates fail, the pair is logged once, the second element writes.
    let blk = tmp_path("doccont-blk");
    std::fs::write(&blk, b"blocker").unwrap();
    let _blk_guard = FileGuard(blk.clone());
    let child = tmp_path("doccont-save-child");
    let _child_guard = FileGuard(child.clone());
    let xsl = sheet_ns(
        &format!(
            r#"<xsl:template match="/"><r><xt:document href="{blk}/o.xml"><d>x</d></xt:document><xt:document href="{child}"><d>d</d></xt:document></r></xsl:template>"#
        ),
        XT,
    );
    let err = run(&xsl, "<doc/>").unwrap_err();
    assert!(
        err.verbatim()
            .contains("xsltDocumentElem: unable to save to"),
        "expected the save failure, got {err:?}"
    );
    assert!(read_path(&child).contains("<d>d</d>"));
}

#[test]
fn an_unsupported_methods_own_children_are_skipped() {
    // The RETURN-vs-FALL-THROUGH discriminator in its element form:
    // `goto error` leaves BEFORE the content run at :3745, so a write INSIDE
    // the failing element's children must NOT run while the sibling write
    // after it MUST. probe14 B2: the judge answers `out2.xml` ONLY.
    let self_path = tmp_path("docmethod-bound-self2");
    let _self_guard = FileGuard(self_path.clone());
    let inside = tmp_path("docmethod-bound-inside");
    let _inside_guard = FileGuard(inside.clone());
    let after = tmp_path("docmethod-bound-after");
    let _after_guard = FileGuard(after.clone());
    let xsl = sheet_ns(
        &format!(
            r#"<xsl:template match="/"><r><xt:document href="{self_path}" method="p:bar"><xt:document href="{inside}"><d>i</d></xt:document></xt:document><xt:document href="{after}"><d>a</d></xt:document></r></xsl:template>"#
        ),
        &format!("{XT} xmlns:p=\"urn:p\""),
    );
    let err = run(&xsl, "<doc/>").unwrap_err();
    assert!(
        err.verbatim().contains("unsupported method (bar)"),
        "expected the dispatch pair, got {err:?}"
    );
    assert!(
        !std::path::Path::new(&inside).exists(),
        "the children of the failing element must NOT run (:3726)"
    );
    assert!(read_path(&after).contains("<d>a</d>"));
}

#[test]
fn append_true_omits_declaration_and_appends() {
    // transform.c:3814-3824 + probes 18/20 round 1: "true"/"yes" → append
    // mode (fopen "ab") + declaration omitted.
    let path = tmp_path("append");
    std::fs::write(&path, b"OLD").unwrap();
    let _guard = FileGuard(path.clone());
    let xsl = sheet_ns(
        &format!(
            r#"<xsl:template match="/"><r><xt:document href="{path}" append="true"><d>d</d></xt:document></r></xsl:template>"#
        ),
        XT,
    );
    run(&xsl, "<doc/>").unwrap();
    let text = read_path(&path);
    assert!(text.starts_with("OLD<d>d</d>"), "{text}");
}

#[test]
fn append_other_value_forces_declaration_on() {
    // probes 21/22 round 2: ANY other value ("TRUE", "") → the else branch
    // sets omitXmlDeclaration=0, OVERRIDING omit-xml-declaration="yes".
    let path = tmp_path("append-true");
    let _guard = FileGuard(path.clone());
    let xsl = sheet_ns(
        &format!(
            r#"<xsl:template match="/"><r><xt:document href="{path}" append="TRUE" omit-xml-declaration="yes">d</xt:document></r></xsl:template>"#
        ),
        XT,
    );
    run(&xsl, "<doc/>").unwrap();
    assert!(read_path(&path).starts_with("<?xml"));
}

#[test]
fn empty_content_writes_no_file() {
    // probe 22 round 1: xsltSaveResultToFilename returns 0 before fopen
    // when the result has no children — no file is created.
    let path = tmp_path("empty");
    let _guard = FileGuard(path.clone());
    let xsl = sheet_ns(
        &format!(r#"<xsl:template match="/"><r><xt:document href="{path}"/></r></xsl:template>"#),
        XT,
    );
    run(&xsl, "<doc/>").unwrap();
    assert!(!std::path::Path::new(&path).exists());
}

#[test]
fn version_passes_through_verbatim() {
    // probe 9 round 3: version="abc" → the declaration carries it.
    let path = tmp_path("version");
    let _guard = FileGuard(path.clone());
    let xsl = sheet_ns(
        &format!(
            r#"<xsl:template match="/"><r><xt:document href="{path}" version="abc">d</xt:document></r></xsl:template>"#
        ),
        XT,
    );
    run(&xsl, "<doc/>").unwrap();
    assert!(read_path(&path).contains(r#"version="abc""#));
}

#[test]
fn nested_document_writes_inner_file_only() {
    // probe 43 round 1: the inner document writes its file; the outer's content (just the inner
    // element) produces no nodes → the outer file is NOT created (empty result). The inner @href
    // resolves against the OUTER element's filename (transform.c:3503-3507), so a BARE name lands
    // beside the outer file : outer "sub/o2.xml" + inner "i2.xml" writes sub/i2.xml.
    let inner = tmp_path("nested-inner");
    let outer = tmp_path("nested-outer");
    let _g1 = FileGuard(inner.clone());
    let _g2 = FileGuard(outer.clone());
    let xsl = sheet_ns(
        &format!(
            r#"<xsl:template match="/"><r><xt:document href="{outer}"><xt:document href="extdoc-ut-nested-inner.xml">d</xt:document></xt:document></r></xsl:template>"#
        ),
        XT,
    );
    run(&xsl, "<doc/>").unwrap();
    assert!(read_path(&inner).starts_with("<?xml"));
    assert!(!std::path::Path::new(&outer).exists());
}

#[test]
fn a_format_number_unresolvable_qname_prefix_lets_the_walk_continue() {
    // functions.c:650-657 is the same LOG-ONLY shape: the C nulls `ncname`, SKIPS the
    // decimal-format lookup and keeps `formatValues = sheet->decimalFormat` (:641), so the value IS
    // pushed and the walk goes ON. 9/10 BYTE-MATCH (rc 9, the pair, files=['out.xml']); before the
    // fix ours raised, answered rc 10 with an extra "XPath evaluation returned no result." pair and
    // wrote NOTHING.
    let child = tmp_path("fnlog-fmt");
    let _guard = FileGuard(child.clone());
    let xsl = sheet_ns(
        &format!(
            r#"<xsl:template match="/"><r><xsl:value-of select="format-number(1,'0','und:fmt')"/></r><xt:document href="{child}"><d>d</d></xt:document></xsl:template>"#
        ),
        XT,
    );
    let err = run(&xsl, "<doc/>").unwrap_err();
    assert!(
        err.verbatim()
            .contains("format-number : No namespace found for QName 'und:fmt'"),
        "expected the QName pair, got {err:?}"
    );
    assert!(
        read_path(&child).contains("<d>d</d>"),
        "the write AFTER the failing format-number must still happen"
    );
}

#[test]
fn a_stopped_site_does_not_write_output() {
    // transform.c:6173 — `state != XSLT_STATE_OK` nulls the result at the END,
    // so nothing the walk already emitted survives. The error carries libxslt's
    // text, not the result tree.
    let xsl = sheet(
        r#"<xsl:template match="/"><out>TEXT<xsl:apply-templates select="1"/></out></xsl:template>"#,
    );
    let e = run(&xsl, "<doc/>").unwrap_err();
    assert!(matches!(e, Error::Stopped(_)), "got {e:?}");
    assert!(
        !e.verbatim().contains("TEXT"),
        "the result must be nulled, got {}",
        e.verbatim()
    );
}

#[test]
fn an_installed_writer_stores_the_documents_and_can_fail() {
    use std::sync::{Arc, Mutex};
    let stored = Arc::new(Mutex::new(Vec::new()));
    let store = Arc::clone(&stored);
    let before = crate::parse::parser::install_result_writer(Some(Arc::new(
        move |uri: &str, bytes: &[u8]| {
            let text = String::from_utf8_lossy(bytes).into_owned();
            store.lock().unwrap().push((uri.to_owned(), text));
            !uri.contains("full")
        },
    )));
    let sheet = |name: &str| {
        sheet_ns(
            &format!(
                r#"<xsl:template match="/"><r><xsl:document href="{name}"><d/></xsl:document></r></xsl:template>"#
            ),
            "",
        )
    };
    let good = run(&sheet("mem:a.xml"), "<r/>");
    let bad = run(&sheet("mem:full.xml"), "<r/>");
    crate::parse::parser::install_result_writer(before);
    assert!(good.is_ok());
    assert!(
        bad.unwrap_err()
            .verbatim()
            .contains("unable to save to mem:full.xml")
    );
    let text = "<?xml version=\"1.0\"?>\n<d/>\n".to_owned();
    assert_eq!(
        *stored.lock().unwrap(),
        [
            ("mem:a.xml".to_owned(), text.clone()),
            ("mem:full.xml".to_owned(), text)
        ]
    );
}
