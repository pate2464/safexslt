//! Tests: general.

use super::*;

#[test]
fn canonical_identity_compiles() {
    let s = compile(IDENT_XSL).unwrap();
    assert_eq!(s.kind, RootKind::Stylesheet);
    assert_eq!(s.version, "1.0");
    assert_eq!(s.namespaces.get("xsl").map(String::as_str), Some(XSLT_NS));
    let templates: Vec<NodeId> = s.templates().collect();
    assert_eq!(templates.len(), 1);
    assert_eq!(s.doc.get(templates[0]).name, "template");
    assert!(
        s.top_level
            .iter()
            .any(|&(k, _)| k == TopLevelKind::Template)
    );
}

#[test]
fn unknown_xsl_element_is_rejected() {
    let xsl = IDENT_XSL.replace("</xsl:stylesheet>", "  <xsl:nonsense/>\n</xsl:stylesheet>");
    assert!(compile(&xsl).is_err());
}

/// libxslt prints EVERY failing construct's pair: a principal carrying a bad `@match` (line 3) AND
/// a bad `xsl:number/@count` (line 7) answers TWO pairs, rc 5. Our engine printed only the
/// template's — the number pattern compiled ONLY at ENGINE-START, and a load that fails at compile
/// phase never reaches it. The compile-phase walk now records the number payloads and the rejection
/// carries them all, in document order.
#[test]
fn a_bad_match_and_a_bad_count_record_both_pairs_in_document_order() {
    let dir = scratch("two");
    write_xsl(
        &dir,
        "style.xsl",
        concat!(
            "<?xml version=\"1.0\"?>\n",
            "<xsl:stylesheet version=\"1.0\" xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">\n",
            "<xsl:template match=\"a[\">\n",
            "  <r/>\n",
            "</xsl:template>\n",
            "<xsl:template match=\"b\">\n",
            "  <xsl:number count=\"c[\"/>\n",
            "</xsl:template>\n",
            "</xsl:stylesheet>\n",
        ),
    );
    let err = compile_err(&dir);
    let at = |needle: &str| {
        err.find(needle)
            .unwrap_or_else(|| panic!("{needle:?} missing from:\n{err}"))
    };
    // The judge's order: the template's pair (line 3) FIRST, the number's
    // pair (line 7) SECOND — document order across the two templates.
    assert!(at("line 3 element template") < at("failed to compile 'a['"));
    assert!(at("failed to compile 'a['") < at("line 7 element number"));
    assert!(at("line 7 element number") < at("failed to compile 'c['"));
}

/// The control: a VALID `xsl:number` compiles clean (the
/// compile-phase collection is diagnostic-only; the engine-start walk still
/// compiles it into the instruction sets — difftest case
/// `own/incok` guards the rc-0 road end to end).
#[test]
fn a_valid_number_still_compiles() {
    let dir = scratch("m216cz3be4z-ok");
    write_xsl(
        &dir,
        "style.xsl",
        concat!(
            "<?xml version=\"1.0\"?>\n",
            "<xsl:stylesheet version=\"1.0\" xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">\n",
            "<xsl:template match=\"/\">\n",
            "  <res><xsl:number count=\"a\"/></res>\n",
            "</xsl:template>\n",
            "</xsl:stylesheet>\n",
        ),
    );
    assert!(compile_scratch(&dir).is_ok());
}

#[test]
fn depth_is_checked_per_ancestor_not_once_for_the_chain() {
    // imports.c:69-79 checks `++depth >= XSLT_MAX_NESTING` BEFORE the URI at
    // EVERY step, so a 40-deep chain whose FIRST entry (the style itself) is
    // the URI answers `recursion detected` — the old whole-chain-length test
    // answered the depth message instead.
    let dir = scratch("depth-order");
    for i in 1..=38 {
        let next = format!("s{}.xsl", i + 1);
        write_xsl(
            &dir,
            &format!("s{i}.xsl"),
            &sheet_with_imports(&[next.as_str()], &format!("v{i}")),
        );
    }
    // s39's chain is [s39 … s1, style] = 40 entries, and it imports ITSELF.
    write_xsl(&dir, "s39.xsl", &sheet_with_imports(&["s39.xsl"], "v39"));
    write_xsl(&dir, "style.xsl", &sheet_with_imports(&["s1.xsl"], "v0"));
    let text = compile_err(&dir);
    assert!(text.contains("\nrecursion detected"), "{text}");
}

#[test]
fn empty_stylesheet_is_rejected() {
    // A well-formed document always has a root element, so the empty case
    // is only reachable from a hand-built tree (libxslt's
    // "empty stylesheet" guard, xslt.c:6474).
    assert!(Stylesheet::compile(Document::new()).is_err());
}

#[test]
fn forwards_compatible_ignores_unknown_xsl_element() {
    // xslt.c:6141/6246: version "2.0" -> unknown top-level xsl elements
    // are ignored (warning), not rejected.
    let xsl = IDENT_XSL
        .replace("version=\"1.0\" xmlns:xsl", "version=\"2.0\" xmlns:xsl")
        .replace("</xsl:stylesheet>", "  <xsl:nonsense/>\n</xsl:stylesheet>");
    let s = compile(&xsl).unwrap();
    assert!(s.forwards_compatible);
    assert_eq!(s.templates().count(), 1);
    // With version 1.0 the same element is a compile error (fatal).
    let xsl10 = IDENT_XSL.replace("</xsl:stylesheet>", "  <xsl:nonsense/>\n</xsl:stylesheet>");
    assert!(compile(&xsl10).is_err());
}
