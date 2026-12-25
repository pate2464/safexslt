//! Tests: reading.

use super::*;

/// A path is the index of the top-level element and the number of the node in it.
#[test]
fn node_path_orders_nodes_like_the_document() {
    let doc = parse_at(
        b"<r><a/><b><c/><d/></b><e/></r>",
        Some("s.xsl"),
        XSLT_PARSE_OPTIONS,
    )
    .unwrap();
    let root = doc.children(doc.root())[0];
    // The stylesheet element itself has an empty path.
    assert_eq!(node_path(&doc, root), Vec::<u32>::new());
    let a = doc.children(root)[0];
    let b = doc.children(root)[1];
    assert_eq!(node_path(&doc, a), vec![0u32]);
    assert_eq!(node_path(&doc, b), vec![1u32]);
    let (c, d) = (doc.children(b)[0], doc.children(b)[1]);
    assert_eq!(node_path(&doc, c), vec![1u32, c.node]);
    assert!(node_path(&doc, b) < node_path(&doc, c));
    assert!(node_path(&doc, c) < node_path(&doc, d));
    // What is said about an element after its content.
    let last = after_content(diag_at(&doc, b, String::new())).path;
    assert!(node_path(&doc, d) < last);
    assert!(last < node_path(&doc, doc.children(root)[2]));
}

/// xslt.c:6141-6142 — `1.0` and `1.1` are the two supported versions and record NOTHING (our
/// probes's sibling: a versioned root's stderr is empty on the judge).
#[test]
fn a_supported_version_records_nothing() {
    for v in ["1.0", "1.1"] {
        let (r, diags) = compile_with_diags(&format!(
            "<?xml version=\"1.0\"?>\n<xsl:stylesheet version=\"{v}\" xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">\n  <xsl:template match=\"/\">\n    <out>ok</out>\n  </xsl:template>\n</xsl:stylesheet>\n"
        ));
        r.expect("a supported version compiles");
        assert!(diags.is_empty(), "version {v} recorded {diags:?}");
    }
}

#[test]
fn transform_root_is_a_stylesheet() {
    let xsl = IDENT_XSL.replace("xsl:stylesheet", "xsl:transform");
    let s = compile(&xsl).unwrap();
    assert_eq!(s.kind, RootKind::Stylesheet);
}

// ------------------------------------------------------------------
// Name-only attribute reads (xmlGetProp).
// ------------------------------------------------------------------

#[test]
fn name_only_attr_ignores_bindings() {
    // Probes 5/7 round 1: a foreign-bound @href/@file still matches a
    // name-only lookup. plain_attr (libxml2's xmlGetNsProp-with-NULL =
    // binding-less only) does NOT — the two helpers differ.
    let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="/"><e xmlns:f="urn:f" xmlns:z="urn:z" f:href="bound" href="plain" z:u="undef"/></xsl:template>
</xsl:stylesheet>
"#;
    let s = compile(xsl).unwrap();
    let tpl = s.templates().next().unwrap();
    let e = s
        .doc
        .children(tpl)
        .iter()
        .find(|&&c| s.doc.get(c).kind == NodeKind::Element && s.doc.get(c).name == "e")
        .copied()
        .unwrap();
    // First match in tree order wins (xmlHasProp scans the properties
    // list): f:href is bound to urn:f but its stored name is "href".
    assert_eq!(name_only_attr(&s.doc, e, "href"), Some("bound"));
    // plain_attr is xmlGetNsProp-with-NULL: binding-less attributes only.
    assert_eq!(plain_attr(&s.doc, e, "href"), Some("plain"));
    // A bound attribute matches by its LOCAL name (z:u → "u"); the full
    // prefixed name never matches. (An UNDEFINED prefix is a parse error
    // in our parser — NS_ERR_UNDEFINED_NAMESPACE is fatal — so that case
    // cannot be constructed here.)
    assert_eq!(name_only_attr(&s.doc, e, "u"), Some("undef"));
    assert_eq!(name_only_attr(&s.doc, e, "z:u"), None);
    assert_eq!(name_only_attr(&s.doc, e, "nope"), None);
    // An element without the attribute: None (the kind check mirrors
    // xmlHasProp's XML_ELEMENT_NODE test; every caller passes an
    // instruction element).
    assert_eq!(name_only_attr(&s.doc, tpl, "href"), None);
}

#[test]
fn decl_move_root_is_exempt_and_empty_stack_is_noop() {
    let mut doc = Document::new();
    let root = doc.new_element(doc.root(), "stylesheet");
    let foo = doc.add_namespace(root, "foo", "urn:foo");
    // root exempt (xslt.c:3573, `root != cur`)
    decl_move(&mut doc, root, root, &["urn:foo".to_string()]);
    let defs = doc.namespace_declarations(root);
    assert_eq!(defs.len(), 1);
    assert_eq!(defs[0], foo);
    // empty stack: nothing is excluded, nothing moves
    let inner = doc.new_element(root, "out");
    let bar = doc.add_namespace(inner, "bar", "urn:bar");
    decl_move(&mut doc, inner, root, &[]);
    assert_eq!(doc.namespace_declarations(inner).len(), 1);
    assert_eq!(doc.namespace_declarations(inner)[0], bar);
}

#[test]
fn literal_result_requires_xsl_version() {
    let xsl = r#"<?xml version="1.0"?>
<foo xmlns:xsl="http://www.w3.org/1999/XSL/Transform">hello</foo>
"#;
    assert!(compile(xsl).is_err());
}

#[test]
fn literal_result_with_version_is_literal_result() {
    let xsl = r#"<?xml version="1.0"?>
<foo xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xsl:version="1.0">hello</foo>
"#;
    let s = compile(xsl).unwrap();
    assert_eq!(s.kind, RootKind::LiteralResult);
    assert_eq!(s.version, "1.0");
    assert!(s.top_level.is_empty());
}

#[test]
fn literal_result_version_sets_forwards_compatible() {
    // xslt.c:6518: xsl:version "2.0" on a literal-result root.
    let xsl = r#"<?xml version="1.0"?>
<foo xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xsl:version="2.0">hello</foo>
"#;
    let s = compile(xsl).unwrap();
    assert!(s.forwards_compatible);
    assert_eq!(s.kind, RootKind::LiteralResult);
}

#[test]
fn missing_elements_attr_skips_the_children_check() {
    // The C returns BEFORE the check on the missing-attribute road : rc 0 and the warning pair
    // ONLY.
    let (r, diags) = compile_with_diags(&strip_sheet(r#"  <xsl:strip-space>x</xsl:strip-space>"#));
    assert!(r.is_ok());
    assert_eq!(
        compile_diag_lines(&diags),
        vec![
            "compilation error: file style.xsl line 4 element strip-space".to_string(),
            "xsltParseStylesheetStripSpace: missing elements attribute".to_string(),
        ]
    );
}

#[test]
fn literal_result_without_version_records_the_pair_and_an_empty_err() {
    // xslt.c:6506-6510: a literal-result root without `xsl:version` raises
    // `xsltTransformError(NULL, ret, cur, "xsltParseStylesheetProcess : document is not a
    // stylesheet")` — the context line (file = the document's URL, line/name from the ROOT) + the
    // message, in the SINK; the Err is EMPTY so the CLI prints nothing on top of it
    // (xsltproc.c:856-859 prints nothing at the end of a failed compile). Our old text was
    // libxslt's wording NEVER. PROBED P-plain-doc: the judge answers the pair ONCE, rc 5.
    let (r, diags) = compile_with_diags("<doc/>\n");
    match &r {
        Err(Error::Stylesheet(m)) => assert!(m.is_empty(), "Err must be empty: {m:?}"),
        other => panic!("expected an empty Stylesheet error, got {other:?}"),
    }
    assert_eq!(
        compile_diag_lines(&diags),
        vec![
            "compilation error: file style.xsl line 1 element doc".to_string(),
            "xsltParseStylesheetProcess : document is not a stylesheet".to_string(),
        ]
    );
}
