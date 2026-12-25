//! Tests: the inherited namespace cache (`Template::inherited_ns`).

use super::*;

/// The fill computes each template's list ONCE at the compile's end — the
/// shape libxslt uses: `xsltGetInheritedNsList` runs at the template's
/// registration (xslt.c:5419, xslt.c:1111-1182) and the transform reads the
/// cached pairs per apply (transform.c:2924-2931). A template whose ancestors
/// declare `p` inherits it; the XSLT declaration itself never does (:1128).
#[test]
fn root_declarations_are_cached_on_every_template() {
    let style = compile(
        "<?xml version=\"1.0\"?>\n<xsl:stylesheet version=\"1.0\" xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\" xmlns:p=\"urn:p\">\n  <xsl:template match=\"a\"><p:x/></xsl:template>\n  <xsl:template match=\"b\"><p:y/></xsl:template>\n</xsl:stylesheet>\n",
    )
    .expect("compiles");
    assert_eq!(style.registry.templates.len(), 2);
    for t in &style.registry.templates {
        assert_eq!(
            t.inherited_ns.to_vec(),
            vec![("p".to_string(), "urn:p".to_string())],
            "template at position {} got {:?}",
            t.position,
            t.inherited_ns
        );
    }
}

/// Extension tokens (:1131-1133) and excluded hrefs (:1139-1142) stay out of
/// the cache; a plain declaration still rides in.
#[test]
fn extension_and_excluded_declarations_stay_out_of_the_cache() {
    let style = compile(
        "<?xml version=\"1.0\"?>\n<xsl:stylesheet version=\"1.0\" xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\" xmlns:e=\"urn:e\" xmlns:d=\"urn:d\" xmlns:p=\"urn:p\" extension-element-prefixes=\"e\" exclude-result-prefixes=\"d\">\n  <xsl:template match=\"a\"><o/></xsl:template>\n</xsl:stylesheet>\n",
    )
    .expect("compiles");
    assert_eq!(
        style.registry.templates[0].inherited_ns.to_vec(),
        vec![("p".to_string(), "urn:p".to_string())]
    );
}

/// Innermost wins (:1146-1150): the template element's own `p` claims the
/// prefix, the root's is shadowed. The default declaration (prefix "") is
/// inherited — the C's extension-token guard requires `cur->prefix != NULL`,
/// so the default is never skipped by it.
#[test]
fn innermost_binding_wins_and_the_default_declaration_is_inherited() {
    let style = compile(
        "<?xml version=\"1.0\"?>\n<xsl:stylesheet version=\"1.0\" xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\" xmlns=\"urn:root\" xmlns:p=\"urn:outer\">\n  <xsl:template match=\"a\" xmlns:p=\"urn:inner\"><o/></xsl:template>\n</xsl:stylesheet>\n",
    )
    .expect("compiles");
    assert_eq!(
        style.registry.templates[0].inherited_ns.to_vec(),
        vec![
            ("p".to_string(), "urn:inner".to_string()),
            ("".to_string(), "urn:root".to_string()),
        ]
    );
}

/// A literal-result stylesheet's ONE implicit template has the DOCUMENT node
/// as its elem (xslt.c:6530-6544) — the walk finds no Element ancestors, so
/// the cached list is empty. Empty behaves exactly like the C's uncached NULL:
/// the copy sites skip the block (runtime/copying.rs).
#[test]
fn a_literal_result_template_inherits_nothing() {
    let style = compile(
        "<?xml version=\"1.0\"?>\n<out xmlns=\"urn:def\" xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\" xsl:version=\"1.0\">hi</out>\n",
    )
    .expect("compiles");
    assert_eq!(style.registry.templates.len(), 1);
    assert!(style.registry.templates[0].inherited_ns.is_empty());
}

/// The fill RECURSES into the import chain: a chain style's templates carry
/// THEIR OWN style's root declarations, not the principal's — the runtime
/// reads the chain style's registry when its template applies.
#[test]
fn imported_styles_templates_carry_their_own_roots_declarations() {
    let dir = scratch("inherited-import");
    write_xsl(
        &dir,
        "imp.xsl",
        "<?xml version=\"1.0\"?>\n<xsl:stylesheet version=\"1.0\" xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\" xmlns:q=\"urn:q\">\n  <xsl:template match=\"b\"><q:y/></xsl:template>\n</xsl:stylesheet>\n",
    );
    write_xsl(
        &dir,
        "style.xsl",
        "<?xml version=\"1.0\"?>\n<xsl:stylesheet version=\"1.0\" xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\" xmlns:p=\"urn:p\">\n  <xsl:import href=\"imp.xsl\"/>\n  <xsl:template match=\"a\"><p:x/></xsl:template>\n</xsl:stylesheet>\n",
    );
    let style = compile_scratch(&dir).expect("compiles");
    let own = style
        .registry
        .templates
        .iter()
        .find(|t| t.r#match.as_deref() == Some("a"))
        .expect("the principal's template");
    assert_eq!(
        own.inherited_ns.to_vec(),
        vec![("p".to_string(), "urn:p".to_string())]
    );
    let imp = style.imports.first().expect("the import chain style");
    assert_eq!(
        imp.registry.templates[0].inherited_ns.to_vec(),
        vec![("q".to_string(), "urn:q".to_string())]
    );
}
