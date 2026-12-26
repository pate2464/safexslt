//! Tests: imports 2.

use super::*;

#[test]
fn imported_literal_result_include_folds_into_the_imported_style() {
    // An imported style's includes fold into THAT style, so the
    // folded literal template lands in the import's registry — through the
    // SAME fix, one level down (`fold_chain_includes` →
    // `merge_includes_into_principal`). Probe L3.
    let dir = scratch("m211c5-literal-chain");
    write_xsl(&dir, "inc.xsl", &literal_sheet("<r>CHAIN-LR</r>"));
    write_xsl(
        &dir,
        "imp.xsl",
        &sheet_body(
            r#"  <xsl:include href="inc.xsl"/>
  <xsl:template match="page"><r>IMP</r></xsl:template>"#,
        ),
    );
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_body(r#"  <xsl:import href="imp.xsl"/>"#),
    );
    let s = compile_scratch(&dir).unwrap();
    let imp = &s.imports[0];
    assert_eq!(imp.registry.templates.len(), 2);
    // The include comes first in imp.xsl's document order.
    let folded = &imp.registry.templates[0];
    assert_eq!(s.doc.get(folded.elem).kind, NodeKind::Root);
    assert!(
        folded
            .owner_url
            .as_deref()
            .is_some_and(|u| u.ends_with("inc.xsl"))
    );
    assert!(imp.includes.is_empty());
    // The principal keeps its own (empty) registry — the fold did not leak.
    assert!(s.registry.templates.is_empty());
}

#[test]
fn included_version_2_relaxes_the_parent_unknown_element() {
    // Probe P2: the include is parsed BEFORE xsl:foo, so its version="2.0"
    // sets the parent's forwards_compatible and xsl:foo is relaxed — the load
    // SUCCEEDS (it used to fail with "unknown foo element").
    let dir = scratch("m211c6-fc-before");
    write_xsl(
        &dir,
        "inc.xsl",
        &sheet_v2(r#"  <xsl:template match="noop"/>"#),
    );
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_body(
            r#"  <xsl:include href="inc.xsl"/>
  <xsl:foo/>
  <xsl:template match="page"><r>OK</r></xsl:template>"#,
        ),
    );
    let s = compile_scratch(&dir).unwrap();
    // The relaxed unknown element survives as TopLevelKind::Unknown (inert).
    assert!(s.top_level.iter().any(|&(k, _)| k == TopLevelKind::Unknown));
    // The flag folds into the field (the include declared 2.0).
    assert!(s.forwards_compatible);
}

#[test]
fn unknown_element_before_a_version_2_include_is_rejected() {
    // Probe P1/P7: POSITION matters. xsl:foo is walked BEFORE the include is
    // parsed, so forwards_compatible is still 0 and the element is rejected
    // (xslt.c:6246) even though the include declares version="2.0".
    let dir = scratch("m211c6-fc-after");
    write_xsl(
        &dir,
        "inc.xsl",
        &sheet_v2(r#"  <xsl:template match="noop"/>"#),
    );
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_body(
            r#"  <xsl:foo/>
  <xsl:include href="inc.xsl"/>
  <xsl:template match="page"><r>OK</r></xsl:template>"#,
        ),
    );
    let e = compile_err(&dir);
    assert!(e.contains("unknown foo element"), "got: {e}");
}

#[test]
fn literal_include_version_2_relaxes_the_parent() {
    // Probe P3: a LITERAL-RESULT include with xsl:version="2.0" sets the
    // parent's forwards_compatible (xslt.c:6522), so xsl:foo is relaxed.
    let dir = scratch("m211c6-fc-literal");
    write_xsl(&dir, "inc.xsl", &literal_sheet_v2("<r>LR</r>"));
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_body(
            r#"  <xsl:include href="inc.xsl"/>
  <xsl:foo/>
  <xsl:template match="page"><r>PRINCIPAL</r></xsl:template>"#,
        ),
    );
    let s = compile_scratch(&dir).unwrap();
    assert!(s.top_level.iter().any(|&(k, _)| k == TopLevelKind::Unknown));
    assert!(s.forwards_compatible);
}

#[test]
fn import_version_2_does_not_relate_the_parent() {
    // Probe P4: an imported doc is parsed as its OWN style (xslt.c:6565 →
    // xsltParseStylesheetImportedDoc), so its version="2.0" sets the IMPORTED
    // style's forwards_compatible, NOT the parent's. xsl:foo is still rejected.
    let dir = scratch("m211c6-fc-import");
    write_xsl(
        &dir,
        "imp.xsl",
        &sheet_v2(r#"  <xsl:template match="noop"/>"#),
    );
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_body(
            r#"  <xsl:import href="imp.xsl"/>
  <xsl:foo/>
  <xsl:template match="page"><r>OK</r></xsl:template>"#,
        ),
    );
    let e = compile_err(&dir);
    assert!(e.contains("unknown foo element"), "got: {e}");
}

#[test]
fn nested_include_version_2_relaxes_the_parent() {
    // A NESTED include's version also propagates — libxslt parses the nested
    // root through the parent style recursively (imports.c:265), so inc2's
    // version="2.0" sets the parent's forwards_compatible at inc1's position.
    let dir = scratch("m211c6-fc-nested");
    write_xsl(
        &dir,
        "inc2.xsl",
        &sheet_v2(r#"  <xsl:template match="noop"/>"#),
    );
    write_xsl(
        &dir,
        "inc1.xsl",
        &sheet_body(r#"  <xsl:include href="inc2.xsl"/>"#),
    );
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_body(
            r#"  <xsl:include href="inc1.xsl"/>
  <xsl:foo/>
  <xsl:template match="page"><r>OK</r></xsl:template>"#,
        ),
    );
    let s = compile_scratch(&dir).unwrap();
    assert!(s.top_level.iter().any(|&(k, _)| k == TopLevelKind::Unknown));
    assert!(s.forwards_compatible);
}

// ------------------------------------------------------------------
// The OPPOSITE direction of — the PARENT's
// `forwards_compatible` relaxes an INCLUDED doc's OWN unknown top-level
// elements. libxslt parses the included top level THROUGH the parent style
// (imports.c:265 → xsltParseStylesheetProcess → xsltParseStylesheetTop), so
// the included doc's unknown elements are checked against the PARENT's flag
// (xslt.c:6246): a version-2.0 PARENT relaxes a version-1.0 include's
// `xsl:foo`. The parent's flag-at-the-include's-position is
// threaded down via `compile_inner`'s `parent_fc`; IMPORTS do NOT propagate
// (an imported doc is its own style, flag starts at 0 — xslt.c:780).
// ------------------------------------------------------------------

#[test]
fn parent_version_2_relaxes_an_included_unknown_element() {
    // Probe P8: the PARENT declares version="2.0" (its own forwards_compatible)
    // and the INCLUDED doc (version 1.0) carries xsl:foo. libxslt parses the
    // included top level through the parent style, so xsl:foo is checked
    // against the PARENT's flag and relaxed — the load SUCCEEDS (it used to
    // fail with "unknown foo element").
    let dir = scratch("m211c7-parent-fc");
    write_xsl(
        &dir,
        "inc.xsl",
        &sheet_body(
            r#"  <xsl:foo/>
  <xsl:template match="noop"/>"#,
        ),
    );
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_v2(
            r#"  <xsl:include href="inc.xsl"/>
  <xsl:template match="page"><r>OK</r></xsl:template>"#,
        ),
    );
    let s = compile_scratch(&dir).unwrap();
    // The relaxed unknown element survives (inert) in the merged top level.
    assert!(s.top_level.iter().any(|&(k, _)| k == TopLevelKind::Unknown));
    assert!(s.forwards_compatible);
}

#[test]
fn included_unknown_element_is_still_rejected_without_a_relaxed_flag() {
    // Control: neither the parent nor the include declares a non-1.0/1.1
    // version, so the included xsl:foo is still rejected (xslt.c:6246).
    let dir = scratch("m211c7-no-fc");
    write_xsl(
        &dir,
        "inc.xsl",
        &sheet_body(
            r#"  <xsl:foo/>
  <xsl:template match="noop"/>"#,
        ),
    );
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_body(
            r#"  <xsl:include href="inc.xsl"/>
  <xsl:template match="page"><r>OK</r></xsl:template>"#,
        ),
    );
    let e = compile_err(&dir);
    assert!(e.contains("unknown foo element"), "got: {e}");
}

#[test]
fn an_earlier_include_version_2_relaxes_a_later_included_unknown() {
    // Include A (v2.0) is parsed BEFORE include B, so A's version sets the
    // parent's flag; B's xsl:foo is then relaxed (the fc_sofar walk grows by
    // each loaded include's folded flag).
    let dir = scratch("m211c7-across");
    write_xsl(
        &dir,
        "a.xsl",
        &sheet_v2(r#"  <xsl:template match="noop"/>"#),
    );
    write_xsl(
        &dir,
        "b.xsl",
        &sheet_body(
            r#"  <xsl:foo/>
  <xsl:template match="noop"/>"#,
        ),
    );
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_body(
            r#"  <xsl:include href="a.xsl"/>
  <xsl:include href="b.xsl"/>
  <xsl:template match="page"><r>OK</r></xsl:template>"#,
        ),
    );
    let s = compile_scratch(&dir).unwrap();
    assert!(s.top_level.iter().any(|&(k, _)| k == TopLevelKind::Unknown));
    assert!(s.forwards_compatible);
}

#[test]
fn a_later_include_version_2_does_not_relax_an_earlier_included_unknown() {
    // Include A (v1.0, xsl:foo) is parsed BEFORE include B (v2.0), so A's foo
    // is checked while the flag is still 0 — rejected even though B declares
    // version="2.0" (POSITION matters, same rule as the P1/P7).
    let dir = scratch("m211c7-later-nohelp");
    write_xsl(
        &dir,
        "a.xsl",
        &sheet_body(
            r#"  <xsl:foo/>
  <xsl:template match="noop"/>"#,
        ),
    );
    write_xsl(
        &dir,
        "b.xsl",
        &sheet_v2(r#"  <xsl:template match="noop"/>"#),
    );
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_body(
            r#"  <xsl:include href="a.xsl"/>
  <xsl:include href="b.xsl"/>
  <xsl:template match="page"><r>OK</r></xsl:template>"#,
        ),
    );
    let e = compile_err(&dir);
    assert!(e.contains("unknown foo element"), "got: {e}");
}

#[test]
fn parent_version_2_does_not_reach_an_imported_unknown_element() {
    // An imported doc is parsed as its OWN style (xsltNewStylesheetInternal
    // starts forwards_compatible at 0, xslt.c:780), so the parent's
    // version="2.0" does NOT relax the imported xsl:foo — still rejected.
    let dir = scratch("m211c7-import-nohelp");
    write_xsl(
        &dir,
        "imp.xsl",
        &sheet_body(
            r#"  <xsl:foo/>
  <xsl:template match="noop"/>"#,
        ),
    );
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_v2(
            r#"  <xsl:import href="imp.xsl"/>
  <xsl:template match="page"><r>OK</r></xsl:template>"#,
        ),
    );
    let e = compile_err(&dir);
    assert!(e.contains("unknown foo element"), "got: {e}");
}

#[test]
fn nested_include_sees_the_parent_flag_through_its_parent() {
    // Parent v2.0, include A (v1.0), A includes B (v1.0, xsl:foo). B is
    // parsed through A's compile, whose fc_sofar was seeded with parent_fc
    // (the parent's flag) — so B's foo is relaxed. The flag propagates down
    // the whole include tree, one parse position at a time.
    let dir = scratch("m211c7-nested");
    write_xsl(
        &dir,
        "b.xsl",
        &sheet_body(
            r#"  <xsl:foo/>
  <xsl:template match="noop"/>"#,
        ),
    );
    write_xsl(
        &dir,
        "a.xsl",
        &sheet_body(r#"  <xsl:include href="b.xsl"/>"#),
    );
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_v2(
            r#"  <xsl:include href="a.xsl"/>
  <xsl:template match="page"><r>OK</r></xsl:template>"#,
        ),
    );
    let s = compile_scratch(&dir).unwrap();
    assert!(s.top_level.iter().any(|&(k, _)| k == TopLevelKind::Unknown));
    assert!(s.forwards_compatible);
}

#[test]
fn imported_include_folds_into_the_imported_style() {
    let dir = scratch("imported-include-fold");
    // INC carries a key (kChild), a global (vChild) and a template.
    write_xsl(&dir, "inc.xsl", MERGE_CHILD);
    // I: identity sheet + include inc.xsl + variable vI.
    write_xsl(
        &dir,
        "i.xsl",
        &ident_with_include("inc.xsl").replace(
            "</xsl:stylesheet>",
            "  <xsl:variable name=\"vI\"/>\n</xsl:stylesheet>",
        ),
    );
    // P: identity sheet + import i.xsl + variable vP.
    write_xsl(&dir, "style.xsl", &sheet_with_imports(&["i.xsl"], "vP"));
    let s = compile_scratch(&dir).unwrap();
    let imp = &s.imports[0];
    // INC's variable/key fold into the IMPORTED style's globals/keys.
    assert!(imp.globals.iter().any(|g| g.name == "vChild"));
    assert!(imp.keys.iter().any(|k| k.name == "kChild"));
    // I's identity (1) + INC's template (1) = 2, both in I's registry.
    assert_eq!(imp.registry.templates.len(), 2);
    // The includes list is cleared after the fold.
    assert!(imp.includes.is_empty());
    // The folded template's elem resolves in the imported style's arena (the
    // merged clone) and reads its own attributes/pattern from there.
    let folded = imp
        .registry
        .templates
        .iter()
        .find(|t| plain_attr(&imp.doc, t.elem, "match") == Some("/"))
        .expect("the folded `match=\"/\"` template");
    assert_eq!(imp.doc.get(folded.elem).kind, NodeKind::Element);
    assert_eq!(plain_attr(&imp.doc, folded.elem, "match"), Some("/"));
    // NOT folded into the principal — the include folds into the imported
    // style, not up the chain (imports keep their precedence separation).
    assert!(!s.globals.iter().any(|g| g.name == "vChild"));
    assert_eq!(s.registry.templates.len(), 1); // P's identity only
}

#[test]
fn imported_include_named_template_is_chain_reachable() {
    let dir = scratch("imported-include-named");
    write_xsl(
        &dir,
        "inc.xsl",
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template name="incNamed"><N/></xsl:template>
</xsl:stylesheet>
"#,
    );
    write_xsl(&dir, "i.xsl", &ident_with_include("inc.xsl"));
    write_xsl(&dir, "style.xsl", &sheet_with_imports(&["i.xsl"], "vP"));
    let s = compile_scratch(&dir).unwrap();
    let imp = &s.imports[0];
    // The named template folds into the imported style's named registry —
    // find_template walks chain registry.named, so it reaches this at the
    // imported style's position (style_pos 1).
    assert!(
        imp.registry
            .named
            .contains_key(&("incNamed".to_string(), None))
    );
}

#[test]
fn imported_include_nested_folds_recursively() {
    let dir = scratch("imported-include-nested");
    write_xsl(&dir, "inc2.xsl", NESTED_CHILD);
    // INC includes inc2.xsl.
    write_xsl(&dir, "inc.xsl", &sheet_with_includes(&["inc2.xsl"]));
    // I includes inc.xsl.
    write_xsl(&dir, "i.xsl", &ident_with_include("inc.xsl"));
    write_xsl(&dir, "style.xsl", &sheet_with_imports(&["i.xsl"], "vP"));
    let s = compile_scratch(&dir).unwrap();
    let imp = &s.imports[0];
    // Both INC's and the NESTED inc2's artifacts reach the imported style.
    assert!(imp.globals.iter().any(|g| g.name == "vGrand"));
    assert!(imp.keys.iter().any(|k| k.name == "kGrand"));
    // I's identity (1) + INC's identity (1) + inc2's `b` (1) = 3.
    assert_eq!(imp.registry.templates.len(), 3);
    assert!(imp.includes.is_empty());
}

#[test]
fn imported_include_own_import_attaches_to_the_imported_style() {
    let dir = scratch("imported-include-import");
    // J: a sheet with a variable vJ.
    write_xsl(&dir, "j.xsl", &sheet_with_imports(&[], "vJ"));
    // INC: imports j.xsl (its OWN import) + variable vMid.
    write_xsl(&dir, "inc.xsl", &sheet_with_imports(&["j.xsl"], "vMid"));
    // I: includes inc.xsl.
    write_xsl(&dir, "i.xsl", &ident_with_include("inc.xsl"));
    // P: imports i.xsl.
    write_xsl(&dir, "style.xsl", &sheet_with_imports(&["i.xsl"], "vP"));
    let s = compile_scratch(&dir).unwrap();
    let imp = &s.imports[0];
    // INC's OWN import (j.xsl) attaches to the IMPORTED style's chain —
    // libxslt runs xsltParseStylesheetImport against the including style,
    // which here is the imported style I (flatten_chain_include_imports).
    assert_eq!(imp.imports.len(), 1);
    assert!(imp.imports[0].globals.iter().any(|g| g.name == "vJ"));
    // The precedence chain: P, I, J.
    assert_eq!(s.import_chain().len(), 3);
    // INC's own global (vMid) folds into the imported style (include has no
    // precedence separation); J's global stays on J (import separation).
    assert!(imp.globals.iter().any(|g| g.name == "vMid"));
    assert!(!imp.globals.iter().any(|g| g.name == "vJ"));
}

#[test]
fn imported_include_exclude_ns_folds_into_the_imported_style() {
    let dir = scratch("imported-include-exclude");
    let inc = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:n="urn:inc" exclude-result-prefixes="n">
  <xsl:template match="/"><r/></xsl:template>
</xsl:stylesheet>
"#;
    write_xsl(&dir, "inc.xsl", inc);
    write_xsl(&dir, "i.xsl", &ident_with_include("inc.xsl"));
    write_xsl(&dir, "style.xsl", &sheet_with_imports(&["i.xsl"], "vP"));
    let s = compile_scratch(&dir).unwrap();
    let imp = &s.imports[0];
    // The included root's exclude-result-prefixes land in the IMPORTED
    // style's exclusion list (imports.c:252-265 → xslt.c:6487), NOT the
    // principal's — the imported style is the one parsing the include.
    assert!(imp.exclude_ns.iter().any(|h| h == "urn:inc"));
    assert!(!s.exclude_ns.iter().any(|h| h == "urn:inc"));
}

#[test]
fn merge_absorbs_import_document_into_the_principal_arena() {
    let dir = scratch("merge-basic");
    write_xsl(&dir, "inc.xsl", MERGE_CHILD);
    write_xsl(&dir, "style.xsl", &sheet_with_imports(&["inc.xsl"], "vA"));
    let s = compile_scratch(&dir).unwrap();
    let imp = &s.imports[0];
    // Every NodeId the import stores resolves in the PRINCIPAL arena.
    assert_eq!(s.doc.get(imp.root).name, "stylesheet");
    let tmpl = imp.registry.templates[0].elem;
    assert_eq!(s.doc.get(tmpl).kind, NodeKind::Element);
    assert_eq!(s.doc.get(tmpl).name, "template");
    assert_eq!(s.doc.get(imp.globals[0].node).name, "variable");
    assert_eq!(
        plain_attr(&s.doc, imp.globals[0].node, "name").unwrap(),
        "vChild"
    );
    assert_eq!(s.doc.get(imp.keys[0].inst).name, "key");
    for &(_, n) in &imp.top_level {
        assert_eq!(s.doc.get(n).kind, NodeKind::Element);
    }
    // The `xml:space` attribute keeps its binding — remapped to the
    // PRINCIPAL's hidden xml namespace node (identity comparisons work).
    let out = s
        .doc
        .children(tmpl)
        .iter()
        .copied()
        .find(|&c| s.doc.get(c).name == "out")
        .expect("the <out> element");
    let attr = s.doc.get(out).attrs[0];
    assert_eq!(s.doc.get(attr).name, "space");
    assert_eq!(s.doc.get(attr).value.as_deref(), Some("preserve"));
    assert_eq!(s.doc.get(attr).ns, Some(NodeId::primary(XML_NS_INDEX)));
    // The principal's own indices never move.
    assert_eq!(s.doc.get(s.root).name, "stylesheet");
    assert_eq!(s.doc.get(s.registry.templates[0].elem).name, "template");
    // The import's subtree stays ORPHANED from the principal root — the
    // document-order walk (and every namespace gather) is unchanged.
    assert!(!s.doc.document_order().contains(&tmpl));
}

#[test]
fn rebase_node_in_place_moves_the_strings_and_rebases_the_ids() {
    // The merge MOVES an absorbed node's `name`/`value` into the merged arena
    // instead of cloning them (the style's own document is never read again),
    // so the rebase must touch ONLY the NodeId references.
    let mut n = Node {
        kind: NodeKind::Element,
        name: "out".to_string(),
        value: Some("text".to_string()),
        parent: Some(NodeId::primary(2)),
        children: [NodeId::primary(4)].into(),
        attrs: [NodeId::primary(5)].into(),
        ns_defs: [NodeId::primary(6)].into(),
        ns: Some(NodeId::primary(XML_NS_INDEX)),
        noenc: true,
        cdata: false,
        interned: false,
        line: 7,
        // The sibling links are arena indices — they rebase like the
        // children they point between.
        sib_next: 3,
        sib_prev: crate::tree::NO_SIB,
    };
    crate::compile::imports::rebase_node_in_place(&mut n, 100);
    assert_eq!(n.name, "out");
    assert_eq!(n.value.as_deref(), Some("text"));
    assert_eq!(n.parent, Some(NodeId::primary(102)));
    assert_eq!(n.children, vec![NodeId::primary(104)]);
    assert_eq!(n.attrs, vec![NodeId::primary(105)]);
    assert_eq!(n.ns_defs, vec![NodeId::primary(106)]);
    // The hidden xml namespace node keeps the PRINCIPAL's index 1.
    assert_eq!(n.ns, Some(NodeId::primary(XML_NS_INDEX)));
    assert!(n.noenc);
    assert_eq!(n.line, 7);
    assert_eq!(n.sib_next, 103);
    assert_eq!(n.sib_prev, crate::tree::NO_SIB);
}

#[test]
fn every_import_doc_shares_the_merged_arena() {
    let dir = scratch("merge-clone");
    write_xsl(&dir, "inc.xsl", MERGE_CHILD);
    write_xsl(&dir, "style.xsl", &sheet_with_imports(&["inc.xsl"], "vA"));
    let s = compile_scratch(&dir).unwrap();
    let imp = &s.imports[0];
    // The refresh pass: the import's doc IS the merged arena — the SAME
    // `Arc` the principal holds — so its own rebased NodeIds resolve there
    // and the chain attribute-set compile and any other reader can use it.
    // Sharing (not cloning) is the whole point: one arena for the chain.
    assert!(Arc::ptr_eq(&imp.doc, &s.doc));
    assert_eq!(imp.doc.nodes.len(), s.doc.nodes.len());
    assert_eq!(imp.doc.get(imp.root).name, "stylesheet");
    assert_eq!(imp.doc.get(imp.registry.templates[0].elem).name, "template");
    assert_eq!(imp.doc.get(imp.globals[0].node).name, "variable");
    assert_eq!(imp.doc.get(imp.keys[0].inst).name, "key");
}

#[test]
fn each_style_keeps_its_own_document_url_across_the_merge() {
    // The chain now SHARES the merged arena — whose URL is the
    // PRINCIPAL's — so the import's OWN url (its href) rides in `doc_url`.
    // It must survive, because `one_arg_base` reads `node_base` from the
    // OWNING style's doc URL (functions.c:327-328 — `tctxt->inst->doc`), so an
    // imported instruction falls back to the IMPORT's URL, not the principal's.
    let dir = scratch("merge-url");
    write_xsl(&dir, "inc.xsl", MERGE_CHILD);
    write_xsl(&dir, "style.xsl", &sheet_with_imports(&["inc.xsl"], "vA"));
    let s = compile_scratch(&dir).unwrap();
    let imp = &s.imports[0];
    // The principal's doc URL is its own file...
    assert!(s.doc.url.as_deref().unwrap().ends_with("style.xsl"));
    // ...and the import's OWN url is ITS file, NOT the principal's.
    let imp_url = imp.doc_url.as_deref().expect("import doc_url");
    assert!(imp_url.ends_with("inc.xsl"), "import url = {imp_url}");
    assert_ne!(imp_url, s.doc.url.as_deref().unwrap());
    // The shared arena itself carries the principal's URL.
    assert!(Arc::ptr_eq(&imp.doc, &s.doc));
}

#[test]
fn nested_imports_merge_recursively() {
    let dir = scratch("merge-nested");
    write_xsl(&dir, "c.xsl", &sheet_with_imports(&[], "vC"));
    write_xsl(&dir, "b.xsl", &sheet_with_imports(&["c.xsl"], "vB"));
    write_xsl(&dir, "style.xsl", &sheet_with_imports(&["b.xsl"], "vA"));
    let s = compile_scratch(&dir).unwrap();
    let b = &s.imports[0];
    let c = &b.imports[0];
    // C's stored NodeIds resolve in the PRINCIPAL arena (absorbed at its
    // own offset, after B's).
    assert_eq!(s.doc.get(c.root).name, "stylesheet");
    assert_eq!(s.doc.get(c.registry.templates[0].elem).name, "template");
    assert_eq!(plain_attr(&s.doc, c.globals[0].node, "name").unwrap(), "vC");
    // Every style's doc SHARES the FINAL merged arena.
    assert!(Arc::ptr_eq(&b.doc, &s.doc));
    assert!(Arc::ptr_eq(&c.doc, &s.doc));
    assert_eq!(c.doc.get(c.root).name, "stylesheet");
}

#[test]
fn sibling_imports_absorb_at_distinct_offsets() {
    let dir = scratch("merge-siblings");
    write_xsl(&dir, "b.xsl", &sheet_with_imports(&[], "vB"));
    write_xsl(&dir, "c.xsl", &sheet_with_imports(&[], "vC"));
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_with_imports(&["b.xsl", "c.xsl"], "vA"),
    );
    let s = compile_scratch(&dir).unwrap();
    let b = &s.imports[0];
    let c = &s.imports[1];
    // Both resolve in the principal arena, at distinct offsets (b absorbed
    // first — DOCUMENT order).
    assert_eq!(s.doc.get(b.registry.templates[0].elem).name, "template");
    assert_eq!(s.doc.get(c.registry.templates[0].elem).name, "template");
    assert_ne!(b.registry.templates[0].elem, c.registry.templates[0].elem);
    assert!(b.registry.templates[0].elem.node < c.registry.templates[0].elem.node);
}

#[test]
fn merge_absorbs_exactly_every_document_node_once() {
    // The merged arena holds the principal's nodes plus EVERY imported and
    // included document's nodes, each exactly once — the invariant the arena
    // reserve counts on. Parse each file on its own and compare.
    let dir = scratch("merge-count");
    write_xsl(&dir, "c.xsl", &sheet_with_imports(&[], "vC"));
    write_xsl(&dir, "b.xsl", &sheet_with_imports(&["c.xsl"], "vB"));
    write_xsl(&dir, "style.xsl", &sheet_with_imports(&["b.xsl"], "vA"));
    let s = compile_scratch(&dir).unwrap();
    let nodes = |name: &str| {
        let bytes = std::fs::read(dir.join(name)).unwrap();
        parse_at(&bytes, None, XSLT_PARSE_OPTIONS)
            .unwrap()
            .nodes
            .len()
    };
    assert_eq!(
        s.doc.nodes.len(),
        nodes("style.xsl") + nodes("b.xsl") + nodes("c.xsl")
    );
}

#[test]
fn merge_reserves_the_whole_absorbed_arena_in_one_allocation() {
    // The absorb loop's pushes must not re-grow the arena: the count mirrors
    // the traversal, so ONE reserve_exact lands exactly on the final length —
    // capacity == len proves it (an under- or over-count would leave spare
    // capacity). Nothing after the merge adds arena nodes.
    let dir = scratch("merge-reserve");
    write_xsl(&dir, "c.xsl", &sheet_with_imports(&[], "vC"));
    write_xsl(&dir, "b.xsl", &sheet_with_imports(&["c.xsl"], "vB"));
    write_xsl(&dir, "style.xsl", &sheet_with_imports(&["b.xsl"], "vA"));
    let s = compile_scratch(&dir).unwrap();
    assert_eq!(s.doc.nodes.capacity(), s.doc.nodes.len());
}

#[test]
fn an_included_global_variable_records_once_with_the_child_url() {
    // The include child's compile_inner records the pairs with the CHILD's
    // URL (imports.c:265), and `compile_globals` runs in that one pass, so
    // each pair records exactly ONCE (probe p15: `file p15-inc.xsl line 3`).
    let dir = scratch("gvwarn-inc");
    write_xsl(
        &dir,
        "inc.xsl",
        &IDENT_XSL.replace(
            "</xsl:stylesheet>",
            "  <xsl:variable select=\"1\"/>\n</xsl:stylesheet>",
        ),
    );
    write_xsl(
            &dir,
            "style.xsl",
            &IDENT_XSL.replace(
                "xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">",
                "xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">\n  <xsl:include href=\"inc.xsl\"/>\n",
            ),
        );
    let (r, diags) = compile_scratch_with_diags(&dir);
    assert!(r.is_err());
    assert_eq!(diags.len(), 2, "{diags:?}");
    let file = diags[0].file.clone().unwrap_or_default();
    assert!(file.ends_with("inc.xsl"), "the child's URL: {file}");
    // The child's declaration sits on IDENT_XSL's line 8 (just before the
    // close tag) — the CHILD's own line, not the principal's.
    assert_eq!(diags[0].line, 8);
    assert_eq!(diags[0].name, "variable");
    assert_eq!(
        diag_msgs(&diags),
        vec![
            "The attribute 'name' is missing.".to_string(),
            "xsl:variable : missing name attribute".to_string()
        ]
    );
}

// --- The registration-time check across an include --------------

#[test]
fn include_var_var_redefinition_rejected() {
    // probe s1: an included variable redeclaring the principal's is a REGISTRATION-time error even
    // across an include — variables.c:1405-1416 walks the WHOLE `style->variables` list and never
    // compares documents, and imports.c:265 parses the included root through the PARENT style, so
    // both declarations are in the same list -> `style->errors++` -> the load fails (xslt.c:6715).
    // The oracle raises XSLTParseError "redefinition of global variable v".
    let dir = scratch("m227d-var-var-inc");
    write_xsl(&dir, "inc.xsl", &sheet_with_var("v"));
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_with_raw_top(
            "",
            "  <xsl:variable name=\"v\"/>\n  <xsl:include href=\"inc.xsl\"/>\n",
        ),
    );
    assert!(compile_err(&dir).contains("redefinition of global variable"));
}

#[test]
fn two_includes_same_var_rejected() {
    // The check never compares documents, so two INCLUDED files declaring the
    // same variable collide through the parent's list too.
    let dir = scratch("m227d-two-inc");
    write_xsl(&dir, "inc1.xsl", &sheet_with_var("v"));
    write_xsl(&dir, "inc2.xsl", &sheet_with_var("v"));
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_with_raw_top(
            "",
            "  <xsl:include href=\"inc1.xsl\"/>\n  <xsl:include href=\"inc2.xsl\"/>\n",
        ),
    );
    assert!(compile_err(&dir).contains("redefinition of global variable"));
}

#[test]
fn include_var_over_principal_param_is_accepted() {
    // Guard: param+variable is NOT flagged at
    // registration (:1407-1408 requires BOTH entries to be variables), so
    // the include's variable compiles beside the principal's param.
    let dir = scratch("m227d-param-var-inc");
    write_xsl(&dir, "inc.xsl", &sheet_with_var("v"));
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_with_raw_top(
            "",
            "  <xsl:param name=\"v\"/>\n  <xsl:include href=\"inc.xsl\"/>\n",
        ),
    );
    assert!(compile_scratch(&dir).is_ok());
}

#[test]
fn the_chain_helpers_see_an_imports_declarations() {
    // The walk asks the CHAIN, exactly like libxslt's `xsltNextImport`
    // walk (imports.c:322-334/349-383): an IMPORT's declaration reaches the
    // principal's chain even though the principal declares nothing itself.
    let dir = scratch("chain-space");
    write_xsl(
        &dir,
        "imp.xsl",
        &sheet_with_imports(&[], "vi").replace(
            "</xsl:stylesheet>",
            "  <xsl:strip-space elements=\"*\"/>\n</xsl:stylesheet>",
        ),
    );
    write_xsl(&dir, "style.xsl", &sheet_with_imports(&["imp.xsl"], "va"));
    let s = compile_scratch(&dir).unwrap();
    let chain = s.import_chain();
    assert_eq!(chain.len(), 2, "the principal and its import");
    assert!(
        !chain_needs_space_handling(&chain[..1]),
        "the principal declares nothing"
    );
    assert!(chain_needs_space_handling(&chain));
    assert!(chain_elem_space_stripped(&chain, b"anything", None));
}

#[test]
fn include_missing_elements_attr_records_once_from_its_own_pass() {
    // The fold's recompute passes NO sink, so an INCLUDED declaration's pair comes from the CHILD's
    // own `compile_inner` — with the child's URL, stamped at the include's position. Probed: the
    // judge answers the child's pair FIRST, then the principal's own declaration after the include.
    let dir = scratch("inc-noelem");
    write_xsl(
        &dir,
        "inc.xsl",
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:strip-space/>
  <xsl:template match="/"/>
</xsl:stylesheet>
"#,
    );
    let principal = sheet_with_includes(&["inc.xsl"]).replace(
        "</xsl:stylesheet>",
        "  <xsl:preserve-space/>\n</xsl:stylesheet>",
    );
    write_xsl(&dir, "style.xsl", &principal);
    let (r, diags) = compile_scratch_with_diags(&dir);
    assert!(r.is_ok());
    assert_eq!(diags.len(), 2, "each declaration records ONE pair");
    assert_eq!(
        diags[0].file.as_deref(),
        Some(url_of(&dir, "inc.xsl").as_str())
    );
    assert_eq!(diags[0].line, 3);
    assert_eq!(diags[0].name, "strip-space");
    assert_eq!(
        diags[0].message,
        "xsltParseStylesheetStripSpace: missing elements attribute"
    );
    assert_eq!(
        diags[1].file.as_deref(),
        Some(url_of(&dir, "style.xsl").as_str())
    );
    assert_eq!(diags[1].name, "preserve-space");
    assert_eq!(
        diags[1].message,
        "xsltParseStylesheetPreserveSpace: missing elements attribute"
    );
}

#[test]
fn import_missing_elements_attr_records_from_the_imported_pass() {
    // An imported doc compiles as its OWN style through the importer's sink (`load_import` →
    // `compile_inner`), so its pair carries the imported file's URL. Probed: the judge answers
    // `file …impkid.xsl line 3 element strip-space` then the principal's.
    let dir = scratch("imp-noelem");
    write_xsl(
        &dir,
        "imp.xsl",
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:preserve-space/>
  <xsl:template match="/"/>
</xsl:stylesheet>
"#,
    );
    let principal = sheet_with_imports(&["imp.xsl"], "vParent").replace(
        "</xsl:stylesheet>",
        "  <xsl:strip-space/>\n</xsl:stylesheet>",
    );
    write_xsl(&dir, "style.xsl", &principal);
    let (r, diags) = compile_scratch_with_diags(&dir);
    assert!(r.is_ok());
    assert_eq!(diags.len(), 2, "got: {diags:?}");
    assert_eq!(
        diags[0].file.as_deref(),
        Some(url_of(&dir, "imp.xsl").as_str())
    );
    assert_eq!(diags[0].line, 3);
    assert_eq!(
        diags[0].message,
        "xsltParseStylesheetPreserveSpace: missing elements attribute"
    );
    assert_eq!(
        diags[1].file.as_deref(),
        Some(url_of(&dir, "style.xsl").as_str())
    );
    assert_eq!(
        diags[1].message,
        "xsltParseStylesheetStripSpace: missing elements attribute"
    );
}

/// Probed: the judge answers `<res:out>text</res:out>`.
#[test]
fn a_default_alias_reaches_an_included_literal_result_root() {
    let dir = scratch("m211e2-q06");
    write_xsl(&dir, "inc.xsl", &lre_doc(" xmlns:res=\"urn:res\""));
    write_xsl(
        &dir,
        "style.xsl",
        &alias_sheet(
            r##"  <xsl:namespace-alias stylesheet-prefix="#default" result-prefix="res"/>
  <xsl:include href="inc.xsl"/>"##,
            " xmlns:res=\"urn:res\"",
        ),
    );
    let s = compile_scratch(&dir).unwrap();
    let doc_node = included_lre_doc_node(&s);
    let root = first_element(&s.doc, doc_node);
    assert_eq!(s.doc.get(root).name, "out");
    assert_eq!(bound_href(&s.doc, root).as_deref(), Some("urn:res"));
}

/// The walk descends: every descendant of the included root is bound too.
#[test]
fn a_default_alias_reaches_the_included_roots_descendants() {
    let dir = scratch("m211e2-p1");
    write_xsl(
        &dir,
        "inc.xsl",
        "<?xml version=\"1.0\"?>\n<out xmlns:xsl=\"http://www.w3.org/1999/XSL/\
Transform\" xmlns:res=\"urn:res\" xsl:version=\"1.0\"><inner/></out>\n",
    );
    write_xsl(
        &dir,
        "style.xsl",
        &alias_sheet(
            r##"  <xsl:namespace-alias stylesheet-prefix="#default" result-prefix="res"/>
  <xsl:include href="inc.xsl"/>"##,
            " xmlns:res=\"urn:res\"",
        ),
    );
    let s = compile_scratch(&dir).unwrap();
    let root = first_element(&s.doc, included_lre_doc_node(&s));
    let inner = first_element(&s.doc, root);
    assert_eq!(s.doc.get(inner).name, "inner");
    assert_eq!(bound_href(&s.doc, inner).as_deref(), Some("urn:res"));
}

/// Probed: the alias is parsed at the `xsl:include` element's position, so a LATER declaration is
/// not yet set.
#[test]
fn a_default_alias_after_the_include_does_not_reach_the_included_root() {
    let dir = scratch("m211e2-p3");
    write_xsl(&dir, "inc.xsl", &lre_doc(" xmlns:res=\"urn:res\""));
    write_xsl(
        &dir,
        "style.xsl",
        &alias_sheet(
            r##"  <xsl:include href="inc.xsl"/>
  <xsl:namespace-alias stylesheet-prefix="#default" result-prefix="res"/>"##,
            " xmlns:res=\"urn:res\"",
        ),
    );
    let s = compile_scratch(&dir).unwrap();
    // The field IS set (the parse pass runs over the whole top level) ...
    assert_eq!(s.default_alias.as_deref(), Some("urn:res"));
    let root = first_element(&s.doc, included_lre_doc_node(&s));
    assert_eq!(bound_href(&s.doc, root), None);
}

/// Probed — the CONTROL. libxml2's `xmlSearchNsByHref` searches from the node in its OWN document,
/// so the PRINCIPAL's declaration is out of reach: neither side binds. This is what keeps the
/// merged arena from over-reaching.
#[test]
fn a_principal_only_declaration_does_not_reach_the_included_root() {
    let dir = scratch("m211e2-q03");
    write_xsl(&dir, "inc.xsl", &lre_doc(""));
    write_xsl(
        &dir,
        "style.xsl",
        &alias_sheet(
            r##"  <xsl:namespace-alias stylesheet-prefix="#default" result-prefix="res"/>
  <xsl:include href="inc.xsl"/>"##,
            " xmlns:res=\"urn:res\"",
        ),
    );
    let s = compile_scratch(&dir).unwrap();
    let root = first_element(&s.doc, included_lre_doc_node(&s));
    assert_eq!(bound_href(&s.doc, root), None);
}

/// Probed: an IMPORT declaring the alias and including the literal-result root. The imported style
/// reads a CLONE of the merged arena (`refresh_docs`), so the binding must be applied against the
/// PRINCIPAL's doc — a clone-local write is thrown away.
#[test]
fn an_imported_default_alias_reaches_an_included_literal_result_root() {
    let dir = scratch("m211e2-p9");
    write_xsl(&dir, "inc.xsl", &lre_doc(" xmlns:res=\"urn:res\""));
    write_xsl(
        &dir,
        "imp.xsl",
        &alias_sheet(
            r##"  <xsl:namespace-alias stylesheet-prefix="#default" result-prefix="res"/>
  <xsl:include href="inc.xsl"/>"##,
            " xmlns:res=\"urn:res\"",
        ),
    );
    write_xsl(
        &dir,
        "style.xsl",
        &alias_sheet("  <xsl:import href=\"imp.xsl\"/>", " xmlns:res=\"urn:res\""),
    );
    let s = compile_scratch(&dir).unwrap();
    let imp = &s.imports[0];
    assert_eq!(imp.default_alias.as_deref(), Some("urn:res"));
    let doc_node = included_lre_doc_node(imp);
    let root = first_element(&s.doc, doc_node);
    assert_eq!(s.doc.get(root).name, "out");
    assert_eq!(bound_href(&s.doc, root).as_deref(), Some("urn:res"));
}

/// Probed: the C tests `cur->ns == NULL`, so an element that already carries a prefix is never
/// rebound.
#[test]
fn a_prefixed_included_root_is_left_alone() {
    let dir = scratch("m211e2-p6");
    write_xsl(
        &dir,
        "inc.xsl",
        "<?xml version=\"1.0\"?>\n<q:out xmlns:xsl=\"http://www.w3.org/1999/XSL/\
Transform\" xmlns:q=\"urn:q\" xmlns:res=\"urn:res\" xsl:version=\"1.0\">text\
</q:out>\n",
    );
    write_xsl(
        &dir,
        "style.xsl",
        &alias_sheet(
            r##"  <xsl:namespace-alias stylesheet-prefix="#default" result-prefix="res"/>
  <xsl:include href="inc.xsl"/>"##,
            " xmlns:res=\"urn:res\"",
        ),
    );
    let s = compile_scratch(&dir).unwrap();
    let root = first_element(&s.doc, included_lre_doc_node(&s));
    assert_eq!(s.doc.get(root).name, "out");
    assert_eq!(bound_href(&s.doc, root).as_deref(), Some("urn:q"));
}

#[test]
fn decimal_format_import_chain_lookup_and_duplicates() {
    // Probes I1/I2/I2b/I5: an imported NAMED format is reachable from the
    // principal (xsltDecimalFormatGetByQName walks xsltNextImport,
    // imports.c:297-310) and a duplicate is resolved across the chain with
    // the IMPORT winning — imports are compiled in the FIRST top-level loop
    // (xslt.c:6156-6170), so they register first.
    let dir = scratch("m213a-chain");
    write_xsl(
        &dir,
        "i.xsl",
        &sheet_with(r#"  <xsl:decimal-format name="f" decimal-separator="*"/>"#),
    );
    write_xsl(
        &dir,
        "j.xsl",
        &sheet_with(
            r#"  <xsl:import href="i.xsl"/>
  <xsl:decimal-format name="g" decimal-separator="~"/>"#,
        ),
    );
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_with(
            r#"  <xsl:import href="j.xsl"/>
  <xsl:decimal-format name="f" decimal-separator="!"/>
  <xsl:decimal-format name="h" decimal-separator="^"/>"#,
        ),
    );
    let s = compile_scratch(&dir).unwrap();
    // I5 — reachable through the NESTED chain (j imports i).
    assert_eq!(
        s.decimal_format_by_qname(None, Some("g"))
            .unwrap()
            .decimal_point,
        "~"
    );
    // I2 — the import's "f" wins over the principal's duplicate.
    assert_eq!(
        s.decimal_format_by_qname(None, Some("f"))
            .unwrap()
            .decimal_point,
        "*"
    );
    // I2b — the principal's own fresh declaration still registers.
    assert_eq!(
        s.decimal_format_by_qname(None, Some("h"))
            .unwrap()
            .decimal_point,
        "^"
    );
    // The principal's LIST carries only its own formats: "f" was rejected
    // as a duplicate at compile time (xslt.c:1445-1452).
    assert_eq!(s.decimal_formats.len(), 2);
    assert_eq!(s.decimal_formats[1].name.as_deref(), Some("h"));
    // The imported styles keep their own lists.
    assert_eq!(s.imports[0].decimal_formats.len(), 2);
    assert_eq!(s.imports[0].decimal_formats[1].name.as_deref(), Some("g"));
}

#[test]
fn decimal_format_imported_unnamed_does_not_touch_the_principal_default() {
    // Probes I3/I6 — defaults are PER STYLE: an imported UNNAMED declaration
    // edits the IMPORT's own default only.
    let dir = scratch("m213a-unnamed-import");
    write_xsl(
        &dir,
        "i.xsl",
        &sheet_with(r#"  <xsl:decimal-format decimal-separator="*"/>"#),
    );
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_with(r#"  <xsl:import href="i.xsl"/>"#),
    );
    let s = compile_scratch(&dir).unwrap();
    assert_eq!(s.imports[0].decimal_formats[0].decimal_point, "*");
    assert_eq!(s.decimal_formats.len(), 1);
    assert_eq!(s.decimal_formats[0].decimal_point, ".");
    assert_eq!(s.decimal_formats[0].name, None);
}

#[test]
fn decimal_format_include_registers_in_the_principal() {
    // imports.c:252-265 — an included root parses INTO the parent style, so
    // its declarations register in the PRINCIPAL's list at the include
    // element's document-order position (merge_includes_into_principal
    // recomputes them from the spliced top_level).
    let dir = scratch("m213a-include");
    write_xsl(
        &dir,
        "inc.xsl",
        &sheet_with(r#"  <xsl:decimal-format name="f" decimal-separator="*"/>"#),
    );
    write_xsl(
            &dir,
            "style.xsl",
            &IDENT_XSL.replace(
                "xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">",
                "xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">\n  <xsl:include href=\"inc.xsl\"/>",
            ),
        );
    let s = compile_scratch(&dir).unwrap();
    assert_eq!(s.decimal_formats.len(), 2);
    assert_eq!(s.decimal_formats[1].name.as_deref(), Some("f"));
    assert_eq!(s.decimal_formats[1].decimal_point, "*");
    assert_eq!(
        s.decimal_format_by_qname(None, Some("f"))
            .unwrap()
            .decimal_point,
        "*"
    );
}

/// A CROSS-FILE duplicate (principal vs include) is only visible at the merge recompute: libxslt
/// has ONE `style->decimalFormat` list (the included root parses INTO the parent style,
/// imports.c:265), so its check at xslt.c:1445-1452 sees every declaration. Probed (principal "f"
/// at line 3, then the include's "f" at line 3): the pair names the INCLUDE's own file and line, rc
/// 0 (a WARNING — the load SUCCEEDS), and the principal's declaration — registered first — wins.
#[test]
fn a_cross_file_duplicate_records_the_include_url() {
    let dir = scratch("m216cz3bc3-xfile");
    write_xsl(
        &dir,
        "inc.xsl",
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:decimal-format name="f" decimal-separator="*"/>
</xsl:stylesheet>
"#,
    );
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_with(
            "  <xsl:decimal-format name=\"f\" decimal-separator=\"-\"/>\n  <xsl:include href=\"inc.xsl\"/>",
        ),
    );
    let (r, diags) = compile_scratch_with_diags(&dir);
    assert!(r.is_ok(), "a warning must not fail the load");
    assert_eq!(diags.len(), 1, "got: {diags:?}");
    let d = &diags[0];
    assert_eq!(d.line, 3);
    assert_eq!(d.name, "decimal-format");
    assert!(d.context, "the arm carries the context line");
    assert_eq!(
        d.message,
        "xsltParseStylestyleDecimalFormat: f already exists"
    );
    assert!(
        d.file.as_deref().unwrap().ends_with("inc.xsl"),
        "the line must carry the INCLUDE's URL, got {:?}",
        d.file
    );
    // The principal's declaration was registered FIRST and wins; the
    // include's duplicate is rejected (xslt.c:1445-1452).
    let s = r.unwrap();
    assert_eq!(
        s.decimal_format_by_qname(None, Some("f"))
            .unwrap()
            .decimal_point,
        "-"
    );
}

/// The same collision with the PRINCIPAL as the OFFENDER (include first, principal "f" after): the
/// pair names the principal's own file and line (probed: `file b.xsl line 5`), and the INCLUDE's
/// declaration — registered first — wins.
#[test]
fn a_principal_duplicate_after_an_include_records_the_principal_url() {
    let dir = scratch("m216cz3bc3-xfile-b");
    write_xsl(
        &dir,
        "inc.xsl",
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:decimal-format name="f" decimal-separator="*"/>
</xsl:stylesheet>
"#,
    );
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_with(
            "  <xsl:include href=\"inc.xsl\"/>\n  <xsl:decimal-format name=\"f\" decimal-separator=\"!\"/>",
        ),
    );
    let (r, diags) = compile_scratch_with_diags(&dir);
    assert!(r.is_ok(), "a warning must not fail the load");
    assert_eq!(diags.len(), 1, "got: {diags:?}");
    let d = &diags[0];
    assert_eq!(d.line, 4);
    assert_eq!(d.name, "decimal-format");
    assert_eq!(
        d.message,
        "xsltParseStylestyleDecimalFormat: f already exists"
    );
    assert!(
        d.file.as_deref().unwrap().ends_with("style.xsl"),
        "the line must carry the PRINCIPAL's URL, got {:?}",
        d.file
    );
    let s = r.unwrap();
    assert_eq!(
        s.decimal_format_by_qname(None, Some("f"))
            .unwrap()
            .decimal_point,
        "*"
    );
}

/// A SAME-FILE duplicate beside an include is recorded ONCE (by the file's own `compile_inner`
/// pass); the recompute's owner comparison (both sides principal → `None == None`) must not repeat
/// it (probed: one pair at line 5, rc 0).
#[test]
fn a_same_file_duplicate_beside_an_include_is_recorded_once() {
    let dir = scratch("m216cz3bc3-mix");
    write_xsl(
        &dir,
        "incG.xsl",
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:decimal-format name="g" decimal-separator="~"/>
</xsl:stylesheet>
"#,
    );
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_with(
            "  <xsl:decimal-format name=\"f\" decimal-separator=\"*\"/>\n  <xsl:decimal-format name=\"f\" decimal-separator=\"!\"/>\n  <xsl:include href=\"incG.xsl\"/>",
        ),
    );
    let (r, diags) = compile_scratch_with_diags(&dir);
    assert!(r.is_ok(), "a warning must not fail the load");
    assert_eq!(diags.len(), 1, "got: {diags:?}");
    let d = &diags[0];
    assert_eq!(d.line, 4);
    assert!(d.file.as_deref().unwrap().ends_with("style.xsl"));
    assert_eq!(
        d.message,
        "xsltParseStylestyleDecimalFormat: f already exists"
    );
}

/// A same-file duplicate INSIDE an include keeps the include's URL, recorded once by the include's
/// OWN pass; the recompute's owner comparison (both sides the include → equal) skips it (probed:
/// `file incD.xsl line 4`, rc 0).
#[test]
fn a_same_file_duplicate_inside_an_include_is_recorded_once() {
    let dir = scratch("m216cz3bc3-incd");
    write_xsl(
        &dir,
        "incD.xsl",
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:decimal-format name="f" decimal-separator="*"/>
  <xsl:decimal-format name="f" decimal-separator="!"/>
</xsl:stylesheet>
"#,
    );
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_with(r#"  <xsl:include href="incD.xsl"/>"#),
    );
    let (r, diags) = compile_scratch_with_diags(&dir);
    assert!(r.is_ok(), "a warning must not fail the load");
    assert_eq!(diags.len(), 1, "got: {diags:?}");
    let d = &diags[0];
    assert_eq!(d.line, 4);
    assert_eq!(d.name, "decimal-format");
    assert!(
        d.file.as_deref().unwrap().ends_with("incD.xsl"),
        "the line must carry the INCLUDE's URL, got {:?}",
        d.file
    );
    assert_eq!(
        d.message,
        "xsltParseStylestyleDecimalFormat: f already exists"
    );
}

/// The control: when the colliding declaration is the include's FIRST child, the pair still prints
/// BEFORE the include's later internal line (`[i, 0] < [i, 1]`; probed — the judge answers pair
/// then warning).
#[test]
fn a_cross_file_pair_at_the_includes_first_child_stays_first() {
    let dir = scratch("m216cz3bc3x-before");
    write_xsl(
        &dir,
        "inc.xsl",
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:decimal-format name="f" decimal-separator="*"/>
  <xsl:attribute-set/>
</xsl:stylesheet>
"#,
    );
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_with(
            "  <xsl:decimal-format name=\"f\" decimal-separator=\"-\"/>\n  <xsl:include href=\"inc.xsl\"/>",
        ),
    );
    let (r, diags) = compile_scratch_with_diags(&dir);
    assert!(r.is_ok(), "a warning must not fail the load");
    let lines = compile_diag_lines(&diags);
    assert_eq!(lines.len(), 3, "got: {lines:?}");
    assert!(lines[0].contains("inc.xsl"), "got: {}", lines[0]);
    assert!(
        lines[0].contains("element decimal-format"),
        "got: {}",
        lines[0]
    );
    assert_eq!(
        lines[1],
        "xsltParseStylestyleDecimalFormat: f already exists"
    );
    assert_eq!(lines[2], "xsl:attribute-set : name is missing");
}

/// A NESTED include's cross-file pair stamps the FULL nested path, not the OUTER include's:
/// `style.xsl`'s include sits at child 2, `mid.xsl`'s own include at child 0 and the colliding `f`
/// at `inner.xsl`'s child 2, so the pair is `[2, 0, 2]` (probed: the judge answers pair, mid's
/// warning, then the principal's). Stamped at the outer path (`[2, 2]`, what the recursion used to
/// pass down) it sorts AFTER `mid.xsl`'s own line at child 1, so the warning printed first.
#[test]
fn a_nested_include_cross_file_pair_carries_the_full_nested_path() {
    let dir = scratch("m216cz3bc3y-nested");
    write_xsl(
        &dir,
        "inner.xsl",
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="//a"/>
  <xsl:template match="//b"/>
  <xsl:decimal-format name="f" decimal-separator="*"/>
</xsl:stylesheet>
"#,
    );
    write_xsl(
        &dir,
        "mid.xsl",
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:include href="inner.xsl"/>
  <xsl:attribute-set/>
</xsl:stylesheet>
"#,
    );
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_with(
            "  <xsl:template match=\"/\"><out/></xsl:template>\n  <xsl:decimal-format name=\"f\" decimal-separator=\"-\"/>\n  <xsl:include href=\"mid.xsl\"/>\n  <xsl:attribute-set/>",
        ),
    );
    let (r, diags) = compile_scratch_with_diags(&dir);
    assert!(r.is_ok(), "a warning must not fail the load");
    let lines = compile_diag_lines(&diags);
    assert_eq!(lines.len(), 4, "got: {lines:?}");
    assert!(lines[0].contains("inner.xsl"), "got: {}", lines[0]);
    assert!(
        lines[0].contains("element decimal-format"),
        "got: {}",
        lines[0]
    );
    assert_eq!(
        lines[1],
        "xsltParseStylestyleDecimalFormat: f already exists"
    );
    // The stamp: the outer include at the principal's child 2, the nested
    // include at mid's child 0, the colliding node at inner's child 2.
    let pair = diags
        .iter()
        .find(|d| d.message.contains("already exists"))
        .expect("the pair");
    assert_eq!(pair.path, vec![2, 0, 2], "got: {:?}", pair.path);
}

/// The rule: an INCLUDED document's declaration
/// records ONCE with the INCLUDE's URL, at the include's position (probed
/// `a18.xsl`: the include's pair FIRST, then the principal's).
#[test]
fn an_included_attribute_set_records_once_with_the_child_url() {
    let dir = scratch("attrset-inc");
    write_xsl(
        &dir,
        "inc.xsl",
        &IDENT_XSL.replace(
            "</xsl:stylesheet>",
            "  <xsl:attribute-set name=\"inc bad\"/>\n</xsl:stylesheet>",
        ),
    );
    write_xsl(
        &dir,
        "style.xsl",
        &IDENT_XSL.replace(
            "xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">",
            "xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">\n  \
                 <xsl:include href=\"inc.xsl\"/>\n  \
                 <xsl:attribute-set name=\"prin bad\"/>",
        ),
    );
    let (r, diags) = compile_scratch_with_diags(&dir);
    assert!(r.is_err());
    assert_eq!(diags.len(), 2, "{diags:?}");
    // The ORDER is the debt (ours appends per PASS: the principal's
    // categorize lines first, the include's nested lines after), so this locks
    // the URL and the count, not the position — the judge answers the include's
    // FIRST (probed `a18.xsl`).
    let child = diags
        .iter()
        .find(|d| d.file.as_deref().is_some_and(|f| f.ends_with("inc.xsl")))
        .unwrap_or_else(|| panic!("no include-URL line in {diags:?}"));
    assert_eq!(
        child.message,
        "xsl:attribute-set : The name 'inc bad' is not a valid QName."
    );
    let parent = diags
        .iter()
        .find(|d| d.file.as_deref().is_some_and(|f| f.ends_with("style.xsl")))
        .unwrap_or_else(|| panic!("no principal-URL line in {diags:?}"));
    assert_eq!(
        parent.message,
        "xsl:attribute-set : The name 'prin bad' is not a valid QName."
    );
}

#[test]
fn import_missing_href_records_the_pair_at_the_element() {
    // imports.c:129-133 — `xmlGetNsProp(cur, "href", NULL)` found nothing.
    let dir = scratch("imp-nohref");
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_with_failing_load("xsl:import", ""),
    );
    let (r, diags) = compile_scratch_with_diags(&dir);
    assert_eq!(reject_text(&r), "");
    check_reject_pair(&diags, "import", 3, "xsl:import : missing href attribute");
}

#[test]
fn import_invalid_uri_reference_records_the_pair() {
    // imports.c:137-141 — `xmlBuildURI` returned NULL.
    let dir = scratch("imp-badref");
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_with_failing_load("xsl:import", " href=\"http://ex ample/x.xsl\""),
    );
    let (r, diags) = compile_scratch_with_diags(&dir);
    assert_eq!(reject_text(&r), "");
    check_reject_pair(
        &diags,
        "import",
        3,
        "xsl:import : invalid URI reference http://ex ample/x.xsl",
    );
}

#[test]
fn import_unable_to_load_records_the_pair() {
    // imports.c:165-169 — `xsltDocDefaultLoader` returned NULL. The loader's rows land FIRST
    // (xsltproc.c:189-197 prints them WHILE the
    // load runs, at the element's position), then the pair ONCE in the sink —
    // and the Err carries NO text (xsltproc.c:850-855: the C's CLI prints
    // nothing at the end of a failed compile), so the duplicate an earlier change allowed is gone
    // and the road matches the judge.
    let dir = scratch("m216cz3bh-imp-noload");
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_with_failing_load("xsl:import", " href=\"gone.xsl\""),
    );
    let (r, diags) = compile_scratch_with_diags(&dir);
    match &r {
        Err(Error::Stylesheet(m)) => assert!(m.is_empty(), "Err must be empty: {m:?}"),
        other => panic!("expected an empty Stylesheet error, got {other:?}"),
    }
    let lines = compile_diag_lines(&diags);
    assert_eq!(lines.len(), 5, "got: {lines:?}");
    assert!(
        lines[0].starts_with("warning: failed to load external entity")
            && lines[0].contains("gone.xsl"),
        "got: {}",
        lines[0]
    );
    assert!(
        lines[1].ends_with("line 3 element import") && lines[1].contains("style.xsl line"),
        "got: {}",
        lines[1]
    );
    assert!(
        lines[2].starts_with("xsl:import : unable to load ") && lines[2].contains("gone.xsl"),
        "got: {}",
        lines[2]
    );
    assert!(
        lines[3].ends_with("line 4 element key") && lines[3].contains("style.xsl line"),
        "got: {}",
        lines[3]
    );
    assert_eq!(lines[4], "xsl:key : error missing use");
}

#[test]
fn import_and_include_http_href_under_nonet_keep_the_plain_http_row() {
    // Under `--nonet` these roads KEEP the
    // PLAIN http row, because they hand the loader XSLT_PARSE_OPTIONS (no
    // NONET bit), so the refusal (`I/O error : Attempt to load network
    // entity …`) must NOT appear. PROBED probe1.py `C-import-nonet` /
    // `D-include-nonet`.
    crate::nonet::set_nonet(true);
    let imp = scratch("m215b3cb-imp-http-nonet");
    write_xsl(
        &imp,
        "style.xsl",
        &sheet_with_failing_load("xsl:import", " href=\"http://example.invalid/x.xsl\""),
    );
    let (ri, diags_i) = compile_scratch_with_diags(&imp);
    let inc = scratch("m215b3cb-inc-http-nonet");
    write_xsl(
        &inc,
        "style.xsl",
        &sheet_with_failing_load("xsl:include", " href=\"http://example.invalid/x.xsl\""),
    );
    let (rc, diags_c) = compile_scratch_with_diags(&inc);
    crate::nonet::set_nonet(false);
    for (r, diags, tag) in [(&ri, &diags_i, "import"), (&rc, &diags_c, "include")] {
        match r {
            Err(Error::Stylesheet(m)) => assert!(m.is_empty(), "Err must be empty: {m:?}"),
            other => panic!("expected an empty Stylesheet error, got {other:?}"),
        }
        let lines = compile_diag_lines(diags);
        // The http row STANDS (not the refusal), then the warning, then the
        // pair, then the key pair — six lines, same shape as without the bit.
        assert_eq!(lines.len(), 6, "{tag}: got: {lines:?}");
        assert_eq!(lines[0], "error : No such file or directory", "{tag}");
        assert!(
            lines[1].starts_with("warning: failed to load external entity"),
            "{tag}: got: {}",
            lines[1]
        );
        assert!(
            !lines
                .iter()
                .any(|l| l.contains("Attempt to load network entity")),
            "{tag}: the refusal must NOT appear: {lines:?}"
        );
    }
}

#[test]
fn import_of_non_stylesheet_records_the_child_pair_at_the_import() {
    // The imported `<doc/>` (no xsl:version) raises the pair through the CHILD's compile
    // (xslt.c:6508-6510); it rides the sink stamped at the import's position, and the child's EMPTY
    // Err must NOT push a payload (an empty payload would join a blank line into the parent's
    // text). PROBED P-imp-nonstyle: the judge answers the pair ONCE, rc 5.
    let dir = scratch("m215b3cd-imp-nonstyle");
    write_xsl(&dir, "ref.xsl", "<doc/>\n");
    write_xsl(&dir, "style.xsl", &sheet_with_imports(&["ref.xsl"], "v1"));
    let (r, diags) = compile_scratch_with_diags(&dir);
    match &r {
        Err(Error::Stylesheet(m)) => assert!(m.is_empty(), "Err must be empty: {m:?}"),
        other => panic!("expected an empty Stylesheet error, got {other:?}"),
    }
    let lines = compile_diag_lines(&diags);
    // EXACTLY the child's pair — no blank line from an empty payload.
    assert_eq!(lines.len(), 2, "got: {lines:?}");
    assert!(
        lines[0].ends_with("line 1 element doc") && lines[0].contains("ref.xsl"),
        "got: {}",
        lines[0]
    );
    assert_eq!(
        lines[1],
        "xsltParseStylesheetProcess : document is not a stylesheet"
    );
}

#[test]
fn import_of_an_unparseable_child_records_the_plain_unable_to_load() {
    // imports.c:163-169 is ONE arm for BOTH a missing file and a file that
    // does not PARSE, so the parse failure records the SAME wording — and the
    // `({e})` detail that used to hang off the Err is gone (libxslt never
    // prints it; libxml2's own `parser error :` block in front of the pair is
    // the loader's).
    let dir = scratch("imp-mal");
    write_xsl(&dir, "bad.xml", "<?xml version=\"1.0\"?>\n<r><y></z></r>\n");
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_with_failing_load("xsl:import", " href=\"bad.xml\""),
    );
    let (r, diags) = compile_scratch_with_diags(&dir);
    // The file WAS loaded (the parse failed), so NO loader rows —
    // the pair sits in the sink ALONE (libxml2's own `parser error :` block in
    // front of it is the debt), and the Err is EMPTY.
    match &r {
        Err(Error::Stylesheet(m)) => assert!(m.is_empty(), "Err must be empty: {m:?}"),
        other => panic!("expected an empty Stylesheet error, got {other:?}"),
    }
    let lines = compile_diag_lines(&diags);
    // The child's end-tag mismatch is now a PORTED site, so
    // libxml2's block sits in front of the pair (probe B10, byte for byte).
    assert_eq!(lines.len(), 7, "got: {lines:?}");
    assert!(
        lines[0].ends_with(":2: parser error : Opening and ending tag mismatch: y line 2 and z"),
        "got: {}",
        lines[0]
    );
    assert_eq!(lines[1], "<r><y></z></r>");
    assert_eq!(lines[2], "          ^");
    assert!(
        lines[3].ends_with("line 3 element import") && lines[3].contains("style.xsl line"),
        "got: {}",
        lines[3]
    );
    assert!(
        lines[4].starts_with("xsl:import : unable to load ") && lines[4].contains("bad.xml"),
        "got: {}",
        lines[4]
    );
    assert!(
        !lines[4].contains("XML error"),
        "the C appends no parse detail: {}",
        lines[4]
    );
    assert!(
        lines[5].ends_with("line 4 element key") && lines[5].contains("style.xsl line"),
        "got: {}",
        lines[5]
    );
    assert_eq!(lines[6], "xsl:key : error missing use");
}

#[test]
fn include_missing_href_records_the_pair_at_the_element() {
    // imports.c:219-223 — the include site's own wording.
    let dir = scratch("inc-nohref");
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_with_failing_load("xsl:include", ""),
    );
    let (r, diags) = compile_scratch_with_diags(&dir);
    assert_eq!(reject_text(&r), "");
    check_reject_pair(&diags, "include", 3, "xsl:include : missing href attribute");
}

#[test]
fn include_invalid_uri_reference_records_the_pair() {
    // imports.c:227-231.
    let dir = scratch("inc-badref");
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_with_failing_load("xsl:include", " href=\"http://ex ample/x.xsl\""),
    );
    let (r, diags) = compile_scratch_with_diags(&dir);
    assert_eq!(reject_text(&r), "");
    check_reject_pair(
        &diags,
        "include",
        3,
        "xsl:include : invalid URI reference http://ex ample/x.xsl",
    );
}

#[test]
fn include_unable_to_load_records_the_pair() {
    // imports.c:237-241 — same shape as the import road: the
    // loader's rows FIRST, the pair ONCE in the sink, the Err empty.
    let dir = scratch("m216cz3bh-inc-noload");
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_with_failing_load("xsl:include", " href=\"gone.xsl\""),
    );
    let (r, diags) = compile_scratch_with_diags(&dir);
    match &r {
        Err(Error::Stylesheet(m)) => assert!(m.is_empty(), "Err must be empty: {m:?}"),
        other => panic!("expected an empty Stylesheet error, got {other:?}"),
    }
    let lines = compile_diag_lines(&diags);
    assert_eq!(lines.len(), 5, "got: {lines:?}");
    assert!(
        lines[0].starts_with("warning: failed to load external entity")
            && lines[0].contains("gone.xsl"),
        "got: {}",
        lines[0]
    );
    assert!(
        lines[1].ends_with("line 3 element include") && lines[1].contains("style.xsl line"),
        "got: {}",
        lines[1]
    );
    assert!(
        lines[2].starts_with("xsl:include : unable to load ") && lines[2].contains("gone.xsl"),
        "got: {}",
        lines[2]
    );
    assert!(
        lines[3].ends_with("line 4 element key") && lines[3].contains("style.xsl line"),
        "got: {}",
        lines[3]
    );
    assert_eq!(lines[4], "xsl:key : error missing use");
}

#[test]
fn include_of_an_unparseable_child_records_the_plain_unable_to_load() {
    // imports.c:237-241 — same single arm, same plain wording.
    let dir = scratch("inc-mal");
    write_xsl(&dir, "bad.xml", "<?xml version=\"1.0\"?>\n<r><y></z></r>\n");
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_with_failing_load("xsl:include", " href=\"bad.xml\""),
    );
    let (r, diags) = compile_scratch_with_diags(&dir);
    // The file WAS loaded (the parse failed), so NO loader rows;
    // the pair sits in the sink ALONE and the Err is EMPTY.
    match &r {
        Err(Error::Stylesheet(m)) => assert!(m.is_empty(), "Err must be empty: {m:?}"),
        other => panic!("expected an empty Stylesheet error, got {other:?}"),
    }
    let lines = compile_diag_lines(&diags);
    // Same as the import road: the block goes in front.
    assert_eq!(lines.len(), 7, "got: {lines:?}");
    assert!(
        lines[0].ends_with(":2: parser error : Opening and ending tag mismatch: y line 2 and z"),
        "got: {}",
        lines[0]
    );
    assert_eq!(lines[1], "<r><y></z></r>");
    assert_eq!(lines[2], "          ^");
    assert!(
        lines[3].ends_with("line 3 element include") && lines[3].contains("style.xsl line"),
        "got: {}",
        lines[3]
    );
    assert!(
        lines[4].starts_with("xsl:include : unable to load ") && lines[4].contains("bad.xml"),
        "got: {}",
        lines[4]
    );
    assert!(
        !lines[4].contains("XML error"),
        "the C appends no parse detail: {}",
        lines[4]
    );
    assert!(
        lines[5].ends_with("line 4 element key") && lines[5].contains("style.xsl line"),
        "got: {}",
        lines[5]
    );
    assert_eq!(lines[6], "xsl:key : error missing use");
}

#[test]
fn a_stylesheet_knows_the_files_it_includes() {
    let dir = scratch("included-files");
    let head =
        "<xsl:stylesheet version=\"1.0\" xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">";
    write_xsl(
        &dir,
        "deep.xsl",
        &format!("{head}<xsl:template name=\"d\"/></xsl:stylesheet>"),
    );
    write_xsl(
        &dir,
        "inc.xsl",
        &format!("{head}<xsl:include href=\"deep.xsl\"/></xsl:stylesheet>"),
    );
    write_xsl(
        &dir,
        "style.xsl",
        &format!("{head}<xsl:include href=\"inc.xsl\"/></xsl:stylesheet>"),
    );
    let style = compile_scratch(&dir).unwrap();
    let names: Vec<_> = style
        .included_files
        .iter()
        .map(|file| {
            assert_eq!(style.doc.get(file.include).name, "include");
            assert_eq!(style.doc.get(file.root).name, "stylesheet");
            let url = file.url.as_deref().unwrap_or_default();
            url.rsplit(['/', '\\'])
                .next()
                .unwrap_or_default()
                .to_string()
        })
        .collect();
    assert_eq!(names, ["inc.xsl", "deep.xsl"]);
}
