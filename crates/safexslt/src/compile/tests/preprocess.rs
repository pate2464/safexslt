//! Tests: preprocess.

use super::*;

#[test]
fn preprocess_declared_ext_uri_descends_into_foreign_top_level() {
    // xslt.c:3642-3646: a foreign top-level child whose URI IS a declared
    // extension keeps its content preprocessed — the comment and the blank
    // text inside <ex:widget> are removed. An UNdeclared URI (empty table)
    // keeps them: the walk skips the subtree.
    let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:ex="urn:ext" extension-element-prefixes="ex">
  <ex:widget><!-- inside -->

  </ex:widget>
</xsl:stylesheet>
"#;
    let mut doc = parse_at(xsl.as_bytes(), Some("style.xsl"), XSLT_PARSE_OPTIONS).unwrap();
    let root = doc.children(doc.root())[0];
    let ext_uris = extension_uris(&doc, root, RootKind::Stylesheet);
    assert_eq!(ext_uris, vec!["urn:ext".to_string()]);
    preprocess(&mut doc, root, true, &[], &ext_uris, &mut Vec::new());
    let widget = find_elem(&doc, root, "widget").unwrap();
    assert!(
        doc.children(widget).is_empty(),
        "declared URI: content preprocessed"
    );

    let mut doc2 = parse_at(xsl.as_bytes(), Some("style.xsl"), XSLT_PARSE_OPTIONS).unwrap();
    let root2 = doc2.children(doc2.root())[0];
    preprocess(&mut doc2, root2, true, &[], &[], &mut Vec::new());
    let widget2 = find_elem(&doc2, root2, "widget").unwrap();
    assert!(
        !doc2.children(widget2).is_empty(),
        "undeclared URI: content kept (comment + blank text)"
    );
}

#[test]
fn func_body_text_is_checked_before_the_move() {
    // The C checks the placement inside xsltParseTemplateContent while
    // the xsl:text elements are STILL in the tree (the move happens in
    // the same walk, after each element's check) — probe `txtC`: the
    // judge answers "element text only allowed within …", rc 5. This walk
    // runs BEFORE move_text_bodies for exactly that reason.
    let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:func="http://exslt.org/functions">
<func:function name="func:a">
  <xsl:text/>
  <func:result>1</func:result>
</func:function>
<xsl:template match="/"><r/></xsl:template>
</xsl:stylesheet>
"#;
    let m = compile_msg(xsl);
    assert!(
        m.contains("line 4 element text")
            && m.contains("element text only allowed within a template, variable or param"),
        "{m}"
    );
}

#[test]
fn preprocess_decl_move_relocates_root_and_per_node_exclusions() {
    // End-to-end: compile() runs the preprocessing decl-move. The root-level
    // exclusion relocates <out>'s foo decl; a per-node exclusion relocates
    // <sub>'s bar decl (scoped push). Both land on the stylesheet root.
    let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:foo="urn:foo" exclude-result-prefixes="foo">
  <xsl:template match="/">
    <out xmlns:foo="urn:foo"><sub xsl:exclude-result-prefixes="bar"
        xmlns:bar="urn:bar">x</sub></out>
  </xsl:template>
</xsl:stylesheet>
"#;
    let mut doc = parse_at(xsl.as_bytes(), Some("style.xsl"), XSLT_PARSE_OPTIONS).unwrap();
    let root = doc.children(doc.root())[0];
    let (exclude_ns, _) = exclude_result_prefixes(&doc, root, RootKind::Stylesheet);
    preprocess(&mut doc, root, true, &exclude_ns, &[], &mut Vec::new());
    // The stylesheet root now carries both relocated decls.
    let defs: Vec<String> = doc
        .namespace_declarations(root)
        .iter()
        .map(|&n| doc.get(n).value.clone().unwrap_or_default())
        .collect();
    assert!(defs.contains(&"urn:foo".to_string()));
    assert!(defs.contains(&"urn:bar".to_string()));
    // The <out> element no longer declares foo (moved off).
    let out = find_elem(&doc, root, "out").unwrap();
    let out_defs: Vec<String> = doc
        .namespace_declarations(out)
        .iter()
        .map(|&n| doc.get(n).name.clone())
        .collect();
    assert!(!out_defs.contains(&"foo".to_string()));
}

#[test]
fn misplaced_text_is_rejected() {
    let xsl = IDENT_XSL.replace("</xsl:stylesheet>", " oops\n</xsl:stylesheet>");
    assert!(compile(&xsl).is_err());
}

#[test]
fn preprocessing_removes_comments_pis_and_blank_text() {
    // xsltPreprocessStylesheet (xslt.c:3487): comments/PIs and
    // whitespace-only text are unlinked from the tree.
    let xsl = IDENT_XSL
        .replace(
            "</xsl:template>",
            "    <!-- inside -->\n    <?pi d?>\n  </xsl:template>",
        )
        .replace("</xsl:stylesheet>", "  <!-- top -->\n</xsl:stylesheet>");
    let s = compile(&xsl).unwrap();
    assert_eq!(count_kind(&s, NodeKind::Comment), 0);
    assert_eq!(count_kind(&s, NodeKind::Pi), 0);
    // The IDENT_XSL indentation/whitespace text nodes are gone too.
    assert_eq!(count_blank_text(&s), 0);
}

#[test]
fn preprocessing_keeps_xsl_text_content() {
    // xslt.c:3558: xsl:text children are skipped by preprocessing — its
    // whitespace text survives even without xml:space — and the load-time
    // move then lifts it out as a sibling text node (xslt.c:4985-5016).
    let xsl = IDENT_XSL.replace(
        "</xsl:template>",
        "    <xsl:text>  </xsl:text>\n  </xsl:template>",
    );
    let s = compile(&xsl).unwrap();
    // No xsl:text element is reachable any more (it was unlinked).
    assert_eq!(
        s.doc
            .document_order()
            .iter()
            .filter(|&&n| { s.doc.get(n).kind == NodeKind::Element && s.doc.get(n).name == "text" })
            .count(),
        0
    );
    // The whitespace text node moved out into the template body.
    assert!(s.doc.document_order().iter().any(|&n| {
        s.doc.get(n).kind == NodeKind::Text && s.doc.get(n).value.as_deref() == Some("  ")
    }));
}

#[test]
fn xsl_text_is_replaced_by_its_children() {
    // xslt.c:4985-5016: every child takes the xsl:text element's slot, in
    // document order; the emptied element is unlinked (:5018).
    let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="/">A<xsl:text>B</xsl:text>C</xsl:template>
</xsl:stylesheet>
"#;
    let s = compile(xsl).unwrap();
    assert_eq!(count_element_named(&s, "text"), 0);
    let templ = s.templates().next().unwrap();
    let descs: Vec<(NodeKind, String)> = s
        .doc
        .children(templ)
        .iter()
        .map(|&k| {
            (
                s.doc.get(k).kind,
                s.doc.get(k).value.clone().unwrap_or_default(),
            )
        })
        .collect();
    assert_eq!(
        descs,
        vec![
            (NodeKind::Text, "A".to_string()),
            (NodeKind::Text, "B".to_string()),
            (NodeKind::Text, "C".to_string()),
        ]
    );
}

#[test]
fn xsl_text_with_element_child_is_rejected() {
    // xslt.c:4965-4980: a non-text, non-comment child → "xslt:text content
    // problem" → style->errors++ → the load fails (immediate Err).
    let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="/"><xsl:text><foo/></xsl:text></xsl:template>
</xsl:stylesheet>
"#;
    match compile(xsl) {
        Err(Error::Stylesheet(m)) => {
            assert!(m.contains("xslt:text content problem"), "{m}");
        }
        other => panic!("expected a stylesheet error, got {other:?}"),
    }
}

#[test]
fn xsl_text_with_pi_child_is_rejected() {
    // The PI survives preprocessing (xsl:text's subtree is verbatim) and
    // hits the same content-problem check.
    let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="/"><xsl:text><?pi d?></xsl:text></xsl:template>
</xsl:stylesheet>
"#;
    assert!(matches!(compile(xsl), Err(Error::Stylesheet(_))));
}

#[test]
fn xsl_text_comment_child_is_moved_out() {
    // xslt.c:4966-4968 tolerates comment children, and the move loop
    // (:4987-5014) moves EVERY child — comments included.
    let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="/"><xsl:text><!--c-->B</xsl:text></xsl:template>
</xsl:stylesheet>
"#;
    let s = compile(xsl).unwrap();
    let templ = s.templates().next().unwrap();
    let kinds: Vec<NodeKind> = s
        .doc
        .children(templ)
        .iter()
        .map(|&k| s.doc.get(k).kind)
        .collect();
    assert_eq!(kinds, vec![NodeKind::Comment, NodeKind::Text]);
}

#[test]
fn xsl_text_doe_yes_marks_every_text_child() {
    // xslt.c:4945-4963 + :4977-4978: a binding-less
    // disable-output-escaping="yes" marks EVERY text child with the
    // xmlStringTextNoenc equivalent; comments are never marked. CDATA
    // children are merged into text by the parser (NOCDATA), so they get
    // marked too, and comment-split children both carry the
    // marker.
    let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="/"><xsl:text disable-output-escaping="yes">a&lt;![CDATA[x]]&amp;b</xsl:text></xsl:template>
</xsl:stylesheet>
"#;
    let s = compile(xsl).unwrap();
    let templ = s.templates().next().unwrap();
    let kids = s.doc.children(templ).to_vec();
    assert_eq!(kids.len(), 1);
    assert_eq!(s.doc.get(kids[0]).kind, NodeKind::Text);
    assert!(s.doc.get(kids[0]).noenc);
    assert_eq!(s.doc.get(kids[0]).value.as_deref(), Some("a<![CDATA[x]]&b"));
}

#[test]
fn xsl_text_doe_comment_children_not_marked() {
    // xslt.c:4966-4968 skips comments BEFORE the marking (:4977) — they
    // keep noenc = false (and the sequence constructor drops them anyway).
    let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="/"><xsl:text disable-output-escaping="yes">a<!--c-->b</xsl:text></xsl:template>
</xsl:stylesheet>
"#;
    let s = compile(xsl).unwrap();
    let templ = s.templates().next().unwrap();
    let kids = s.doc.children(templ).to_vec();
    assert_eq!(kids.len(), 3);
    assert!(s.doc.get(kids[0]).noenc);
    assert!(!s.doc.get(kids[1]).noenc); // the comment
    assert!(s.doc.get(kids[2]).noenc);
}

#[test]
fn xsl_text_doe_binding_less_only() {
    // Probe P3: xmlGetNsProp(cur, ..., NULL) matches BINDING-LESS
    // attributes only — a prefixed xsl:disable-output-escaping does NOT
    // match, so the children stay unmarked (escaped output).
    let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="/"><xsl:text xsl:disable-output-escaping="yes">&lt;</xsl:text></xsl:template>
</xsl:stylesheet>
"#;
    let s = compile(xsl).unwrap();
    let templ = s.templates().next().unwrap();
    let kids = s.doc.children(templ).to_vec();
    assert_eq!(kids.len(), 1);
    assert!(!s.doc.get(kids[0]).noenc);
}

#[test]
fn xsl_text_doe_invalid_value_is_ignored() {
    // Probes P4/P4b: libxslt validates warning-only (style->warnings++),
    // never fatal — "maybe" and "YES" (case-sensitive) are accepted with
    // NO marking.
    for val in ["maybe", "YES", "no", "Yes", ""] {
        let xsl = format!(
            r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="/"><xsl:text disable-output-escaping="{val}">&lt;</xsl:text></xsl:template>
</xsl:stylesheet>
"#
        );
        let s = compile(&xsl).unwrap();
        let templ = s.templates().next().unwrap();
        let kids = s.doc.children(templ).to_vec();
        assert_eq!(kids.len(), 1);
        assert!(!s.doc.get(kids[0]).noenc, "DOE='{val}' must not mark");
    }
}

#[test]
fn xsl_text_move_covers_global_variable_body() {
    // variables.c:2090/2152: global variable/param bodies go through
    // xsltParseTemplateContent too, so their xsl:text is moved as well.
    let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:variable name="v"><xsl:text>hi</xsl:text></xsl:variable>
</xsl:stylesheet>
"#;
    let s = compile(xsl).unwrap();
    assert_eq!(count_element_named(&s, "text"), 0);
    let g = &s.globals[0];
    let kids = s.doc.children(g.node).to_vec();
    assert_eq!(kids.len(), 1);
    assert_eq!(s.doc.get(kids[0]).kind, NodeKind::Text);
    assert_eq!(s.doc.get(kids[0]).value.as_deref(), Some("hi"));
}

#[test]
fn xsl_text_move_recurses_into_instruction_bodies() {
    // xslt.c:5052: the walk recurses through every other element's
    // children — an xsl:text inside a nested instruction is moved too.
    let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="/"><xsl:variable name="v"><xsl:text>X</xsl:text></xsl:variable></xsl:template>
</xsl:stylesheet>
"#;
    let s = compile(xsl).unwrap();
    assert_eq!(count_element_named(&s, "text"), 0);
    let var = s
        .doc
        .document_order()
        .iter()
        .copied()
        .find(|&n| s.doc.get(n).kind == NodeKind::Element && s.doc.get(n).name == "variable")
        .expect("the xsl:variable element");
    let kids = s.doc.children(var).to_vec();
    assert_eq!(kids.len(), 1);
    assert_eq!(s.doc.get(kids[0]).value.as_deref(), Some("X"));
}

#[test]
fn xsl_text_move_covers_literal_result_body() {
    // The implicit template's elem is the root element (xslt.c:6541), so
    // a literal-result stylesheet's xsl:text is moved too.
    let xsl = r#"<?xml version="1.0"?>
<foo xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xsl:version="1.0">A<xsl:text>B</xsl:text>C</foo>
"#;
    let s = compile(xsl).unwrap();
    assert_eq!(count_element_named(&s, "text"), 0);
    let descs: Vec<(NodeKind, String)> = s
        .doc
        .children(s.root)
        .iter()
        .map(|&k| {
            (
                s.doc.get(k).kind,
                s.doc.get(k).value.clone().unwrap_or_default(),
            )
        })
        .collect();
    assert_eq!(
        descs,
        vec![
            (NodeKind::Text, "A".to_string()),
            (NodeKind::Text, "B".to_string()),
            (NodeKind::Text, "C".to_string()),
        ]
    );
}

#[test]
fn foreign_top_level_children_are_not_preprocessed() {
    // xslt.c:3642: a foreign top-level element's content is skipped —
    // its comments stay in the tree.
    let xsl = IDENT_XSL.replace(
        "</xsl:stylesheet>",
        "  <ext:thing xmlns:ext=\"urn:ext\"><!-- kept --></ext:thing>\n</xsl:stylesheet>",
    );
    let s = compile(&xsl).unwrap();
    assert_eq!(count_kind(&s, NodeKind::Comment), 1);
    // ... but a comment inside an XSLT element is removed.
    let xsl2 = IDENT_XSL.replace("</xsl:template>", "    <!-- gone -->\n  </xsl:template>");
    let s2 = compile(&xsl2).unwrap();
    assert_eq!(count_kind(&s2, NodeKind::Comment), 0);
}

#[test]
fn a_bad_global_select_is_reported_once_and_the_error_is_empty() {
    // The command line program of libxslt prints NOTHING at the end of a failed compile (xsltproc.c:850-861).
    let (r, diags) = compile_with_diags(&with_globals(r#"<xsl:variable name="v" select="1+"/>"#));
    assert_eq!(r.unwrap_err().verbatim(), "");
    assert_eq!(compile_diag_lines(&diags).len(), 3, "{diags:?}");
}

#[test]
fn a_missing_name_does_not_stop_the_precomp_walk() {
    // `xsltGetQNameProperty` only `return`s out of ITSELF (preproc.c:1277),
    // so `xsltVariableComp` still compiles `@select` and walks the children,
    // and the registration pair lands LAST (probe p20: FOUR pairs).
    let (r, diags) = compile_with_diags(&with_globals(
        r#"<xsl:variable select="1+">kid</xsl:variable>"#,
    ));
    assert!(r.is_err());
    assert_eq!(
        diag_msgs(&diags),
        vec![
            "The attribute 'name' is missing.".to_string(),
            "XPath error : Invalid expression".to_string(),
            "XSLT-variable: Failed to compile the XPath expression '1+'.".to_string(),
            "XSLT-variable: There must be no child nodes, since the attribute \
                 'select' was specified."
                .to_string(),
            "xsl:variable : missing name attribute".to_string()
        ]
    );
}

#[test]
fn decimal_format_blank_text_and_comment_children_are_removed() {
    // The preprocessing walk (compile.rs:1951-1958) unlinks comments, PIs
    // and blank text BEFORE the top-level scan, so `cur->children` is NULL
    // and the load succeeds.
    let s = compile(&sheet_with(
        "  <xsl:decimal-format name=\"f\"><!-- c -->\n  <?pi p?>\n  </xsl:decimal-format>",
    ))
    .unwrap();
    assert_eq!(s.decimal_formats.len(), 2);
    assert_eq!(s.decimal_formats[1].name.as_deref(), Some("f"));
}

/// "yes" and "no" are the only two accepted values; both are silent (probed: an empty value DOES
/// warn, t2 line 4).
#[test]
fn an_acceptable_doe_value_records_nothing() {
    for v in ["yes", "no"] {
        let (r, diags) = compile_with_diags(&tmpl_sheet(&format!(
            r#"<xsl:text disable-output-escaping="{v}">hi</xsl:text>"#
        )));
        assert!(r.is_ok());
        assert!(diags.is_empty(), "{v}: got {diags:?}");
    }
    // An EMPTY value is present but neither "yes" nor "no" → both sites warn.
    let (r, diags) = compile_with_diags(&tmpl_sheet(
        r#"<xsl:text disable-output-escaping="">hi</xsl:text>"#,
    ));
    assert!(r.is_ok());
    assert_eq!(compile_diag_lines(&diags).len(), 4, "got: {diags:?}");
}

/// The walk CONTINUES past an offender (`style->errors` is read only at xslt.c:6715), so every
/// offender records its pair in document order (probed: two pairs, rc 5).
#[test]
fn two_content_problems_record_in_document_order() {
    let (r, diags) = compile_with_diags(&tmpl_sheet(
        r#"<xsl:text><b/></xsl:text>tail<xsl:text><c/></xsl:text>"#,
    ));
    assert!(r.is_err());
    assert_eq!(
        compile_diag_lines(&diags),
        vec![
            TEXT_CTX.to_string(),
            TEXT_CONTENT_ERROR.to_string(),
            TEXT_CTX.to_string(),
            TEXT_CONTENT_ERROR.to_string(),
        ]
    );
}

/// A clean `xsl:text` records NOTHING, so the unconditional
/// print in [`crate::pipeline::compile_with_report`] cannot add a byte.
#[test]
fn a_clean_xsl_text_records_nothing() {
    let (r, diags) = compile_with_diags(&tmpl_sheet(
        r#"<xsl:text disable-output-escaping="yes">hi</xsl:text>plain"#,
    ));
    assert!(r.is_ok());
    assert!(diags.is_empty(), "got: {diags:?}");
}
