//! Tests: namespaces.

use super::*;

/// xslt.c:6135 — `xmlGetNsProp(top, "version", NULL)` reads BINDING-LESS attributes only, so a
/// foreign-prefixed or `xsl:`-prefixed `@version` is INVISIBLE and takes the MISSING arm. Probed
/// (`foo:version="2.0"`) and `xslver.xsl` (`xsl:version="2.0"`): both answer `xsl:version is
/// missing`, and neither sets `forwards_compatible`.
#[test]
fn a_prefixed_version_attribute_counts_as_missing() {
    for attr in ["foo:version=\"2.0\"", "xsl:version=\"2.0\""] {
        let (r, diags) = compile_with_diags(&format!(
            "<?xml version=\"1.0\"?>\n<xsl:stylesheet {attr} xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\" xmlns:foo=\"urn:foo\">\n  <xsl:template match=\"/\">\n    <out>ok</out>\n  </xsl:template>\n</xsl:stylesheet>\n"
        ));
        let style = r.expect("a prefixed @version is a WARNING, not an error");
        assert!(
            !style.forwards_compatible,
            "{attr} is invisible to the version read"
        );
        assert_eq!(
            compile_diag_lines(&diags),
            vec![
                "compilation error: file style.xsl line 2 element stylesheet".to_string(),
                "xsl:version is missing: document may not be a stylesheet".to_string(),
            ]
        );
    }
}

// ------------------------------------------------------------------
// Extension-prefix TOKEN registration (root-only).
// ------------------------------------------------------------------

#[test]
fn extension_prefixes_default_token_registered_verbatim() {
    // bug-100: "#default" registers the TOKEN "#default" — not the URI.
    // Detection compares the element's bound prefix (xslt.c:5022-5023).
    let xsl = r##"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns="http://xmlsoft.org/XSLT/"
                extension-element-prefixes="#default">
  <xsl:template match="/"><test/></xsl:template>
</xsl:stylesheet>
"##;
    let s = compile(xsl).unwrap();
    assert_eq!(s.extension_prefixes, vec!["#default".to_string()]);
}

#[test]
fn extension_prefixes_prefix_token_registered_verbatim() {
    let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:func="urn:func" extension-element-prefixes="func">
  <xsl:template match="/"><out/></xsl:template>
</xsl:stylesheet>
"#;
    let s = compile(xsl).unwrap();
    assert_eq!(s.extension_prefixes, vec!["func".to_string()]);
}

#[test]
fn extension_prefixes_splits_on_blanks_and_multiple_tokens() {
    let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:a="urn:a" xmlns:b="urn:b"
                extension-element-prefixes="  a   b  ">
  <xsl:template match="/"><out/></xsl:template>
</xsl:stylesheet>
"#;
    let s = compile(xsl).unwrap();
    assert_eq!(s.extension_prefixes, vec!["a".to_string(), "b".to_string()]);
}

/// The token "xml" is NEVER an undefined-namespace warning:
/// `xmlSearchNsSafe` (tree.c:5669-5675, `IS_STR_XML`) resolves it to the
/// document's xml decl BEFORE the nsDef walk, so the C takes the registered
/// arm (xslt.c:1655/1786) and prints nothing. Our ns_defs never carry the xml
/// decl, so it is not registered either — but it must not warn.
#[test]
fn xml_prefix_token_never_warns_undefined() {
    let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                exclude-result-prefixes="xml" extension-element-prefixes="xml">
  <xsl:template match="/"><out/></xsl:template>
</xsl:stylesheet>
"#;
    let (r, diags) = compile_with_diags(xsl);
    assert!(r.is_ok());
    assert!(
        diags.iter().all(|d| d.severity != DiagSeverity::Warning),
        "the xml token must not warn: {:?}",
        diags
    );
}

#[test]
fn extension_prefixes_default_without_default_ns_is_skipped() {
    // "#default" but the root declares no default namespace: unresolvable
    // → warning, token skipped (probe P).
    let xsl = r##"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                extension-element-prefixes="#default">
  <xsl:template match="/"><out/></xsl:template>
</xsl:stylesheet>
"##;
    let s = compile(xsl).unwrap();
    assert!(s.extension_prefixes.is_empty());
}

#[test]
fn extension_prefixes_duplicate_token_registered_once() {
    // xsltRegisterExtPrefix returns -1 on a duplicate prefix and the root
    // caller ignores it (xslt.c:1663) — the first registration wins
    // (extensions/module.xsl's "registered twice" comment).
    let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:ex="urn:ext" extension-element-prefixes="ex ex">
  <xsl:template match="/"><out/></xsl:template>
</xsl:stylesheet>
"#;
    let s = compile(xsl).unwrap();
    assert_eq!(s.extension_prefixes, vec!["ex".to_string()]);
}

#[test]
fn extension_prefixes_stylesheet_root_ignores_xsl_qualified_attr() {
    // Probe P2: the stylesheet root reads the UNPREFIXED attribute only
    // (xmlGetNsProp NULL); an xsl:-qualified one is invisible.
    let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:ex="urn:ext" xsl:extension-element-prefixes="ex">
  <xsl:template match="/"><out/></xsl:template>
</xsl:stylesheet>
"#;
    let s = compile(xsl).unwrap();
    assert!(s.extension_prefixes.is_empty());
}

#[test]
fn extension_prefixes_literal_result_root_reads_xsl_qualified_attr() {
    // xslt.c:6491: the literal-result root reads the xsl:-qualified one
    // (probe O: the oracle errors on this shape — the prefix IS registered).
    let xsl = r#"<?xml version="1.0"?>
<out xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:ex="urn:ext"
     xsl:version="1.0" xsl:extension-element-prefixes="ex"><ex:test/></out>
"#;
    let s = compile(xsl).unwrap();
    assert_eq!(s.extension_prefixes, vec!["ex".to_string()]);
}

#[test]
fn extension_prefixes_literal_result_root_ignores_plain_attr() {
    // Probe P3: xmlGetNsProp with XSLT_NAMESPACE requires a binding
    // (tree.c:6149-6152) — an unprefixed attribute never matches.
    let xsl = r#"<?xml version="1.0"?>
<out xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:ex="urn:ext"
     xsl:version="1.0" extension-element-prefixes="ex"><ex:test/></out>
"#;
    let s = compile(xsl).unwrap();
    assert!(s.extension_prefixes.is_empty());
}

#[test]
fn extension_prefixes_absent_is_empty() {
    let s = compile(IDENT_XSL).unwrap();
    assert!(s.extension_prefixes.is_empty());
}

// ------------------------------------------------------------------
// The `xsltCheckExtURI` preprocessing divergence — the
// extension URI table (extensions.c:1256) decides whether a foreign
// TOP-LEVEL child keeps its content preprocessed (xslt.c:3642-3646).
// ------------------------------------------------------------------

#[test]
fn extension_uris_maps_tokens_to_hrefs() {
    // The table is the resolvable tokens' HREFs (registration dedups by
    // TOKEN, extensions.c:561-565; the CHECK compares HREFs, :1266 — the
    // URI set is the same either way). An unresolvable token is dropped
    // (warning only, xslt.c:1653-1657).
    let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns="urn:def" xmlns:func="http://exslt.org/functions" xmlns:ex="urn:ext"
  extension-element-prefixes="func #default ex ex bogus">
  <xsl:template match="/"><o/></xsl:template>
</xsl:stylesheet>
"#;
    let doc = parse_at(xsl.as_bytes(), Some("style.xsl"), XSLT_PARSE_OPTIONS).unwrap();
    let root = doc.children(doc.root())[0];
    let uris = extension_uris(&doc, root, RootKind::Stylesheet);
    assert_eq!(
        uris,
        vec![
            "http://exslt.org/functions".to_string(),
            "urn:def".to_string(),
            "urn:ext".to_string()
        ]
    );
}

/// The compiled style CARRIES the registered URI set — what
/// `xsltRegisterExtPrefix`'s tail fires `styleInitFunc` for (extensions.c:
/// 583-597). The capi's module road (safexslt-capi's `extdata`) reads it off
/// the engine; an unresolvable token is dropped exactly like the table above.
#[test]
fn the_style_carries_the_registered_ext_uris() {
    let sheet = compile(
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:ex="urn:ext" extension-element-prefixes="ex bogus">
  <xsl:template match="/"><o/></xsl:template>
</xsl:stylesheet>
"#,
    )
    .expect("the stylesheet compiles");
    assert_eq!(sheet.ext_uris, vec!["urn:ext".to_string()]);
}

#[test]
fn preprocess_ext_uri_check_compares_uris_not_prefixes() {
    // extensions.c:1266 compares HREFs: prefix "a" is declared, the child
    // uses prefix "b" bound to the SAME URI → the content is processed.
    let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:a="urn:x" xmlns:b="urn:x" extension-element-prefixes="a">
  <b:thing><!-- c --></b:thing>
</xsl:stylesheet>
"#;
    let mut doc = parse_at(xsl.as_bytes(), Some("style.xsl"), XSLT_PARSE_OPTIONS).unwrap();
    let root = doc.children(doc.root())[0];
    let ext_uris = extension_uris(&doc, root, RootKind::Stylesheet);
    assert_eq!(ext_uris, vec!["urn:x".to_string()]);
    preprocess(&mut doc, root, true, &[], &ext_uris, &mut Vec::new());
    let thing = find_elem(&doc, root, "thing").unwrap();
    assert!(doc.children(thing).is_empty());
}

#[test]
fn preprocess_exclude_push_recurses_into_undeclared_foreign_top_level() {
    // xslt.c:3605-3610: a per-node exclude push > 0 recurses into the
    // children REGARDLESS of the foreign-skip check — the comment inside
    // the undeclared <bar> is removed even though its URI is not declared.
    let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:foo="urn:foo">
  <bar xmlns:foo="urn:foo" xsl:exclude-result-prefixes="foo"><!-- c --></bar>
</xsl:stylesheet>
"#;
    let mut doc = parse_at(xsl.as_bytes(), Some("style.xsl"), XSLT_PARSE_OPTIONS).unwrap();
    let root = doc.children(doc.root())[0];
    preprocess(&mut doc, root, true, &[], &[], &mut Vec::new());
    let bar = find_elem(&doc, root, "bar").unwrap();
    assert!(
        doc.children(bar).is_empty(),
        "push > 0 recurses (xslt.c:3605)"
    );
}

#[test]
fn preprocess_decl_move_runs_on_skipped_foreign_top_level() {
    // xslt.c:3567 runs BEFORE the foreign-skip check (:3642): even a
    // skipped foreign top-level element relocates its excluded declarations
    // onto the root (the root-level table seeds the stack, xslt.c:6487).
    // The root declares foo (so the token resolves — an unresolvable token
    // is a warning only and seeds nothing) and <b:sub> RE-declares it,
    // giving it its own nsDef to relocate. <b:sub> is genuinely foreign
    // (a bound, non-XSLT, undeclared URI — an UNPREFIXED element with no
    // binding has ns == None and never matches the skip check).
    let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:foo="urn:foo" exclude-result-prefixes="foo">
  <b:sub xmlns:b="urn:b" xmlns:foo="urn:foo"><!-- c --></b:sub>
</xsl:stylesheet>
"#;
    let mut doc = parse_at(xsl.as_bytes(), Some("style.xsl"), XSLT_PARSE_OPTIONS).unwrap();
    let root = doc.children(doc.root())[0];
    let (exclude_ns, _) = exclude_result_prefixes(&doc, root, RootKind::Stylesheet);
    assert_eq!(exclude_ns, vec!["urn:foo".to_string()]);
    preprocess(&mut doc, root, true, &exclude_ns, &[], &mut Vec::new());
    let sub = find_elem(&doc, root, "sub").unwrap();
    let sub_defs: Vec<String> = doc
        .namespace_declarations(sub)
        .iter()
        .map(|&n| doc.get(n).name.clone())
        .collect();
    assert_eq!(sub_defs, vec!["b".to_string()], "foo relocated, b stays");
    // The comment inside the skipped subtree survives (no recursion).
    assert_eq!(doc.children(sub).len(), 1);
}

#[test]
fn extension_prefix_token_exempts_the_first_func_body() {
    // `xsltRegisterExtPrefix` fires `xsltStyleGetExtData` at
    // PREFIX-registration time (xslt.c:1663), BEFORE the top-level walk —
    // an `extension-element-prefixes` token bound to the functions URI
    // exempts even the FIRST function's body. Probe `txtA`: the judge
    // answers rc 0 with the transform's stdout.
    let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:func="http://exslt.org/functions" extension-element-prefixes="func">
<func:function name="func:a">
  <xsl:text/>
  <func:result select="'ok'"/>
</func:function>
<xsl:template match="/"><r/></xsl:template>
</xsl:stylesheet>
"#;
    compile(xsl).unwrap();
}

// ------------------------------------------------------------------
// exclude-result-prefixes — the root's tokens resolved to HREFs (xslt.c:1753
// xsltParseStylesheetExcludePrefix). All expected behaviours probed (probe2.py ctrlB/D/E).
// ------------------------------------------------------------------

#[test]
fn exclude_ns_stylesheet_root_reads_plain_attr_as_href() {
    // Probe A1: the UNPREFIXED attribute on xsl:stylesheet is read; the
    // token resolves to the bound URI (exclPrefixTab holds HREFs).
    let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:doc="urn:doc" exclude-result-prefixes="doc">
  <xsl:template match="/"><out/></xsl:template>
</xsl:stylesheet>
"#;
    let s = compile(xsl).unwrap();
    assert_eq!(s.exclude_ns, vec!["urn:doc".to_string()]);
}

#[test]
fn exclude_ns_stylesheet_root_ignores_xsl_qualified_attr() {
    // Probe A2: an xsl:-qualified attribute on xsl:stylesheet is
    // invisible (isXsltElem=1 reads the no-namespace form only).
    let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:doc="urn:doc" xsl:exclude-result-prefixes="doc">
  <xsl:template match="/"><out/></xsl:template>
</xsl:stylesheet>
"#;
    let s = compile(xsl).unwrap();
    assert!(s.exclude_ns.is_empty());
}

#[test]
fn exclude_ns_plain_wins_when_both_forms_present() {
    // Probe A3: with both forms the plain one is read (only it is
    // looked up); the xsl:-qualified token is invisible.
    let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:doc="urn:doc" xmlns:other="urn:other"
                exclude-result-prefixes="doc" xsl:exclude-result-prefixes="other">
  <xsl:template match="/"><out/></xsl:template>
</xsl:stylesheet>
"#;
    let s = compile(xsl).unwrap();
    assert_eq!(s.exclude_ns, vec!["urn:doc".to_string()]);
}

#[test]
fn exclude_ns_literal_result_root_reads_xsl_qualified_attr() {
    // Probe A5b/B5: the literal-result root reads the xsl:-qualified one.
    let xsl = r#"<?xml version="1.0"?>
<out xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:doc="urn:doc"
     xsl:version="1.0" xsl:exclude-result-prefixes="doc">x</out>
"#;
    let s = compile(xsl).unwrap();
    assert_eq!(s.exclude_ns, vec!["urn:doc".to_string()]);
}

#[test]
fn exclude_ns_literal_result_root_ignores_plain_attr() {
    // Probe A4b: the plain form on a literal-result root is invisible
    // (isXsltElem=0 requires the XSLT-ns binding).
    let xsl = r#"<?xml version="1.0"?>
<out xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:doc="urn:doc"
     xsl:version="1.0" exclude-result-prefixes="doc">x</out>
"#;
    let s = compile(xsl).unwrap();
    assert!(s.exclude_ns.is_empty());
}

#[test]
fn exclude_ns_default_token_resolves_to_default_href() {
    // Probe ctrlB: "#default" pushes the root's default-ns URI.
    // (r##" — the value contains the string "#default", whose `"#` would
    // close an r#" raw string early.)
    let xsl = r##"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns="urn:def" exclude-result-prefixes="#default">
  <xsl:template match="/"><out/></xsl:template>
</xsl:stylesheet>
"##;
    let s = compile(xsl).unwrap();
    assert_eq!(s.exclude_ns, vec!["urn:def".to_string()]);
}

#[test]
fn exclude_ns_dedups_href_and_splits_on_blanks() {
    // exclPrefixPush (xslt.c:164-168) refuses duplicates: two prefixes
    // bound to the SAME URI push once (probe ctrlD shape).
    let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:foo="urn:foo" xmlns:bar="urn:foo" xmlns:q="urn:q"
                exclude-result-prefixes="  foo   bar  q q  ">
  <xsl:template match="/"><out/></xsl:template>
</xsl:stylesheet>
"#;
    let s = compile(xsl).unwrap();
    assert_eq!(
        s.exclude_ns,
        vec!["urn:foo".to_string(), "urn:q".to_string()]
    );
}

#[test]
fn exclude_ns_absent_is_empty() {
    let s = compile(IDENT_XSL).unwrap();
    assert!(s.exclude_ns.is_empty());
}

#[test]
fn decl_move_relocates_excluded_prefixed_decl_to_root() {
    // xslt.c:3586-3592: the decl is detached from the source and PREPENDED
    // to the root's list; the parent is updated.
    let mut doc = Document::new();
    let root = doc.new_element(doc.root(), "stylesheet");
    let inner = doc.new_element(root, "out");
    let foo = doc.add_namespace(inner, "foo", "urn:foo");
    decl_move(&mut doc, inner, root, &["urn:foo".to_string()]);
    assert!(doc.namespace_declarations(inner).is_empty());
    let defs = doc.namespace_declarations(root);
    assert_eq!(defs.len(), 1);
    assert_eq!(defs[0], foo);
    assert_eq!(doc.parent(foo), Some(root));
    // scope still resolves foo through the root now
    assert_eq!(doc.resolve_namespace(inner, "foo"), Some("urn:foo"));
}

#[test]
fn decl_move_never_moves_a_default_ns_decl() {
    // xslt.c:3578 (`ns->prefix != NULL`): a default-ns declaration is
    // never relocated, even when its href is excluded.
    let mut doc = Document::new();
    let root = doc.new_element(doc.root(), "stylesheet");
    let inner = doc.new_element(root, "out");
    let def = doc.add_namespace(inner, "", "urn:def");
    decl_move(&mut doc, inner, root, &["urn:def".to_string()]);
    let defs = doc.namespace_declarations(inner);
    assert_eq!(defs.len(), 1);
    assert_eq!(defs[0], def);
    assert!(doc.namespace_declarations(root).is_empty());
}

#[test]
fn decl_move_only_moves_excluded_hrefs() {
    let mut doc = Document::new();
    let root = doc.new_element(doc.root(), "stylesheet");
    let inner = doc.new_element(root, "out");
    let foo = doc.add_namespace(inner, "foo", "urn:foo");
    let bar = doc.add_namespace(inner, "bar", "urn:bar");
    // only urn:foo is excluded
    decl_move(&mut doc, inner, root, &["urn:foo".to_string()]);
    let defs = doc.namespace_declarations(inner);
    assert_eq!(defs.len(), 1);
    assert_eq!(defs[0], bar); // foo was moved off, bar stays
    assert_eq!(doc.namespace_declarations(root).len(), 1);
    assert!(doc.namespace_declarations(root)[0] == foo);
}

#[test]
fn node_exclude_push_resolves_tokens_at_element_scope() {
    // The token resolves IN SCOPE AT THE ELEMENT (xmlSearchNs walks the
    // ancestor chain, xslt.c:1785-1788); the HREF is pushed.
    let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="/">
    <out xsl:exclude-result-prefixes="foo" xmlns:foo="urn:foo">x</out>
  </xsl:template>
</xsl:stylesheet>
"#;
    let doc = parse_at(xsl.as_bytes(), Some("style.xsl"), XSLT_PARSE_OPTIONS).unwrap();
    let out = find_elem(&doc, doc.root(), "out").unwrap();
    let mut stack: Vec<String> = Vec::new();
    let pushed = node_exclude_push(&doc, out, &mut stack, |_| {});
    assert_eq!(pushed, 1);
    assert_eq!(stack, vec!["urn:foo".to_string()]);
}

#[test]
fn node_exclude_push_dedups_and_skips_unresolvable() {
    // exclPrefixPush dedups (xslt.c:164-168); an unresolvable token is a
    // WARNING only (xslt.c:1789-1793) — not pushed.
    let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="/">
    <out xsl:exclude-result-prefixes="foo foo nope" xmlns:foo="urn:foo">x</out>
  </xsl:template>
</xsl:stylesheet>
"#;
    let doc = parse_at(xsl.as_bytes(), Some("style.xsl"), XSLT_PARSE_OPTIONS).unwrap();
    let out = find_elem(&doc, doc.root(), "out").unwrap();
    let mut stack: Vec<String> = Vec::new();
    let pushed = node_exclude_push(&doc, out, &mut stack, |_| {});
    assert_eq!(pushed, 1);
    assert_eq!(stack, vec!["urn:foo".to_string()]);
}

#[test]
fn node_exclude_push_default_token_resolves_to_default_ns() {
    // "#default" resolves to the default-ns URI in scope (xslt.c:1786).
    let xsl = r##"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="/">
    <out xsl:exclude-result-prefixes="#default" xmlns="urn:def">x</out>
  </xsl:template>
</xsl:stylesheet>
"##;
    let doc = parse_at(xsl.as_bytes(), Some("style.xsl"), XSLT_PARSE_OPTIONS).unwrap();
    let out = find_elem(&doc, doc.root(), "out").unwrap();
    let mut stack: Vec<String> = Vec::new();
    let pushed = node_exclude_push(&doc, out, &mut stack, |_| {});
    assert_eq!(pushed, 1);
    assert_eq!(stack, vec!["urn:def".to_string()]);
}

#[test]
fn node_exclude_push_absent_attribute_pushes_nothing() {
    let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="/"><out>x</out></xsl:template>
</xsl:stylesheet>
"#;
    let doc = parse_at(xsl.as_bytes(), Some("style.xsl"), XSLT_PARSE_OPTIONS).unwrap();
    let out = find_elem(&doc, doc.root(), "out").unwrap();
    let mut stack: Vec<String> = Vec::new();
    let pushed = node_exclude_push(&doc, out, &mut stack, |_| {});
    assert_eq!(pushed, 0);
    assert!(stack.is_empty());
}

#[test]
fn func_function_definitions_are_collected() {
    // `function` is the only extension-module TOP-LEVEL element
    // libexslt registers (functions.c:830-832), so each definition lands in
    // `Stylesheet::func_defs` keyed by (`ns->href`, local name) (:570) with
    // `nargs` counting the LEADING `xsl:param`s (:539-543).
    let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:func="http://exslt.org/functions"
  xmlns:f="f.uri"
  extension-element-prefixes="func">
  <func:function name="f:total">
    <xsl:param name="n1" select="0"/>
    <xsl:param name="n2"/>
    <func:result select="$n1+$n2"/>
  </func:function>
</xsl:stylesheet>"#;
    let s = compile(xsl).unwrap();
    assert_eq!(s.func_defs.len(), 1);
    let d = &s.func_defs[0];
    assert_eq!(d.uri, "f.uri");
    assert_eq!(d.name, "total");
    assert_eq!(d.nargs, 2);
    assert!(d.content.is_some());
    assert_eq!(s.doc.get(d.node).name, "function");
}

#[test]
fn func_function_with_an_undeclared_prefix_is_ignored_not_fatal() {
    // functions.c:517-525 — `xmlSearchNs` misses → "undeclared prefix", also
    // non-fatal (no `style->errors++`).
    let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:func="http://exslt.org/functions"
  extension-element-prefixes="func">
  <func:function name="ghost:total"/>
</xsl:stylesheet>"#;
    let s = compile(xsl).unwrap();
    assert!(s.func_defs.is_empty());
}

#[test]
fn push_unique_tokens_dedups_against_the_registered_list() {
    // The same rule `collect_one_include` applies to `acc.ext_prefixes` and
    // `acc.exclude_ns` — a token two includes declare registers ONCE, so
    // the boundary counts index into the same list the union holds.
    let mut registered = vec!["own".to_string()];
    Stylesheet::push_unique_tokens(&mut registered, &["ex".to_string(), "own".to_string()]);
    Stylesheet::push_unique_tokens(&mut registered, &["ex".to_string()]);
    assert_eq!(registered, vec!["own".to_string(), "ex".to_string()]);
}

#[test]
fn global_variable_prefixed_name() {
    let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:p="urn:p">
  <xsl:variable name="p:v" select="1"/>
  <xsl:template match="/"/>
</xsl:stylesheet>
"#;
    let s = compile(xsl).unwrap();
    assert_eq!(s.globals[0].name, "v");
    assert_eq!(s.globals[0].ns_uri.as_deref(), Some("urn:p"));
}

#[test]
fn global_variable_unresolvable_prefix_rejected() {
    // xsltGetQNameURI2: prefix "q" is not bound → errors++.
    assert!(compile(&with_globals(r#"<xsl:variable name="q:v" select="1"/>"#)).is_err());
}

#[test]
fn an_unbound_global_prefix_records_the_pair_and_the_registration_pair() {
    // preproc.c:1294 goes through `xsltGetQNameURI2` WITH the style, so its arm is the
    // `xsltTransformError` pair (xsltutils.c:953-958 — probe p16 answers `No namespace bound to
    // prefix 'q'.`, capital N and a period). `comp->name` is still NULL, so the registration pair
    // records behind it.
    let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:variable name="q:v" select="1"/>
  <xsl:template match="/"/>
</xsl:stylesheet>
"#;
    let (r, diags) = compile_with_diags(xsl);
    assert!(r.is_err());
    assert_eq!(
        compile_diag_lines(&diags),
        vec![
            "compilation error: file style.xsl line 3 element variable".to_string(),
            "No namespace bound to prefix 'q'.".to_string(),
            "compilation error: file style.xsl line 3 element variable".to_string(),
            "xsl:variable : missing name attribute".to_string(),
        ]
    );
}

#[test]
fn a_bad_global_select_records_each_functions_own_wording() {
    // preproc.c:1851-1854 (variable) vs :1923-1926 (param) — the C's two
    // wordings DIFFER.
    let (_, d1) = compile_with_diags(&with_globals(r#"<xsl:variable name="v" select="1+"/>"#));
    assert_eq!(
        diag_msgs(&d1),
        vec![
            // libxml2's OWN `XPath error :` block FIRST.
            "XPath error : Invalid expression".to_string(),
            "XSLT-variable: Failed to compile the XPath expression '1+'.".to_string(),
        ]
    );
    let (_, d2) = compile_with_diags(&with_globals(r#"<xsl:param name="p" select="1+"/>"#));
    assert_eq!(
        diag_msgs(&d2),
        vec![
            "XPath error : Invalid expression".to_string(),
            "XSLT-param: could not compile select expression '1+'.".to_string(),
        ]
    );
}

#[test]
fn a_prefixed_key_name_keeps_its_prefix_uri() {
    // xsltGetQNameURI (xsltutils.c:883-899): the part before the first ':'
    // becomes the prefix, looked up with xmlSearchNs at the xsl:key element.
    let xsl = key_sheet_p(r#"  <xsl:key name="p:k" match="i" use="@n"/>"#);
    let s = compile(&xsl).unwrap();
    assert_eq!(s.keys[0].name, "k");
    assert_eq!(s.keys[0].name_uri.as_deref(), Some("urn:p"));
}

#[test]
fn an_unbound_key_name_prefix_is_rejected() {
    // xsltGetQNameURI (xsltutils.c:884-892): xmlSearchNs misses → *name =
    // NULL → xslt.c:5151-5153 style->errors++ → the load fails. (Only the
    // RUNTIME key() name lookup degrades to a NULL URI — functions.c:466-470.)
    let err = compile(&key_sheet(r#"  <xsl:key name="zz:k" match="i" use="@n"/>"#)).unwrap_err();
    assert!(
        matches!(&err, Error::Stylesheet(m) if m.contains("no namespace bound to prefix")),
        "{err:?}"
    );
}

#[test]
fn default_alias_is_set_when_no_default_ns_is_in_scope() {
    // namespaces.c:258-275: a #default LITERAL with no namespace in scope
    // is the special style->defaultAlias field, NOT a hash entry.
    let s = compile(&alias_sheet(
        r##"  <xsl:namespace-alias stylesheet-prefix="#default" result-prefix="bb"/>
  <xsl:template match="/"><root><child/></root></xsl:template>"##,
        " xmlns:bb=\"urn:bb\"",
    ))
    .unwrap();
    assert!(s.ns_aliases.is_empty());
    assert_eq!(s.default_alias.as_deref(), Some("urn:bb"));
}

#[test]
fn default_alias_last_declaration_wins() {
    // The C OVERWRITES style->defaultAlias on every declaration (the
    // "BUG TODO" at namespaces.c:262-271) — probe p19 (oracle uses urn:c).
    let s = compile(&alias_sheet(
        r##"  <xsl:namespace-alias stylesheet-prefix="#default" result-prefix="b"/>
  <xsl:namespace-alias stylesheet-prefix="#default" result-prefix="c"/>
  <xsl:template match="/"><root/></xsl:template>"##,
        " xmlns:b=\"urn:b\" xmlns:c=\"urn:c\"",
    ))
    .unwrap();
    assert_eq!(s.default_alias.as_deref(), Some("urn:c"));
}

#[test]
fn default_alias_rebinds_unbound_literal_result_elements() {
    // xslt.c:5035-5039: <root> AND its <child> (the walk descends through
    // every element child) are bound to the namespace whose URI equals the
    // alias. Probe p2.
    let s = compile(&alias_sheet(
        r##"  <xsl:namespace-alias stylesheet-prefix="#default" result-prefix="bb"/>
  <xsl:template match="/"><root><child/></root></xsl:template>"##,
        " xmlns:bb=\"urn:bb\"",
    ))
    .unwrap();
    let tpl = s.templates().next().unwrap();
    let root = first_element(&s.doc, tpl);
    assert_eq!(s.doc.get(root).name, "root");
    assert_eq!(bound_href(&s.doc, root).as_deref(), Some("urn:bb"));
    let child = first_element(&s.doc, root);
    assert_eq!(s.doc.get(child).name, "child");
    assert_eq!(bound_href(&s.doc, child).as_deref(), Some("urn:bb"));
}

#[test]
fn default_alias_declaration_after_the_template_does_not_apply() {
    // The rebinding happens while the top level is parsed, so an alias
    // declared AFTER the template is not yet set (probe p1: unbound).
    let s = compile(&alias_sheet(
        r##"  <xsl:template match="/"><root/></xsl:template>
  <xsl:namespace-alias stylesheet-prefix="#default" result-prefix="bb"/>"##,
        " xmlns:bb=\"urn:bb\"",
    ))
    .unwrap();
    // The FIELD is still set (the parse pass runs over the whole top level),
    // but the template body was already walked with defaultAlias == None.
    assert_eq!(s.default_alias.as_deref(), Some("urn:bb"));
    let tpl = s.templates().next().unwrap();
    assert_eq!(bound_href(&s.doc, first_element(&s.doc, tpl)), None);
}

#[test]
fn default_alias_leaves_bound_elements_alone() {
    // xslt.c:5035 tests `cur->ns == NULL` — an element that already has a
    // binding is never rebound, even to a different prefix.
    let s = compile(&alias_sheet(
        r##"  <xsl:namespace-alias stylesheet-prefix="#default" result-prefix="bb"/>
  <xsl:template match="/"><a:keep/><root/></xsl:template>"##,
        " xmlns:a=\"urn:a\" xmlns:bb=\"urn:bb\"",
    ))
    .unwrap();
    let tpl = s.templates().next().unwrap();
    let first = first_element(&s.doc, tpl);
    // <a:keep/> keeps its urn:a binding; <root/> (the SECOND element child)
    // is the one the alias rebinds.
    assert_eq!(s.doc.get(first).name, "keep");
    assert_eq!(bound_href(&s.doc, first).as_deref(), Some("urn:a"));
    let root = s
        .doc
        .children(tpl)
        .iter()
        .copied()
        .find(|&c| s.doc.get(c).name == "root")
        .unwrap();
    assert_eq!(bound_href(&s.doc, root).as_deref(), Some("urn:bb"));
}

#[test]
fn find_ns_by_href_scans_own_decls_then_ancestors() {
    // xmlSearchNsByHref (tree.c:5801-5846).
    let mut doc = Document::new();
    let outer = doc.new_element(doc.root(), "outer");
    let outer_decl = doc.add_namespace(outer, "bb", "urn:bb");
    let inner = doc.new_element(outer, "inner");
    let own = doc.add_namespace(inner, "cc", "urn:cc");
    assert_eq!(find_ns_by_href(&doc, inner, "urn:cc"), Some(own));
    assert_eq!(find_ns_by_href(&doc, inner, "urn:bb"), Some(outer_decl));
    assert_eq!(find_ns_by_href(&doc, outer, "urn:bb"), Some(outer_decl));
    assert_eq!(find_ns_by_href(&doc, inner, "urn:nope"), None);
}

#[test]
fn decimal_format_invalid_qname_returns_early() {
    // xslt.c:1430-1436 — `xmlValidateQName` fails → warning → RETURN, which
    // skips BOTH the attribute loop AND the children check (probe E1: the
    // text child does NOT make the load fail).
    for name in ["0f", "", ":f", "f:"] {
        let xsl = sheet_with(&format!(
            r#"  <xsl:decimal-format name="{name}" decimal-separator="*">text</xsl:decimal-format>"#
        ));
        let s = compile(&xsl).unwrap();
        assert_eq!(s.decimal_formats.len(), 1, "name={name:?}");
        assert_eq!(s.decimal_formats[0].decimal_point, ".");
    }
}

#[test]
fn decimal_format_unbound_prefix_returns_early() {
    // xslt.c:1440-1444 — `xsltGetQNameURI` nulls the name for an
    // unresolvable prefix → warning → RETURN (probe E3: the text child is
    // not checked either). general/bug-203 is exactly this shape.
    let s = compile(&sheet_with(
        r#"  <xsl:decimal-format name="p:f" decimal-separator="*">text</xsl:decimal-format>"#,
    ))
    .unwrap();
    assert_eq!(s.decimal_formats.len(), 1);
    assert_eq!(s.decimal_formats[0].decimal_point, ".");
}

/// The duplicate message prints the LOCAL part: `prop` is cut by xsltGetQNameURI (xsltutils.c:897)
/// before the message formats it, so a prefixed `p:f` prints `f`.
#[test]
fn a_prefixed_duplicate_decimal_format_prints_the_local_part() {
    let (r, diags) = compile_with_diags(&sheet_with_raw_top(
        r#" xmlns:p="urn:p""#,
        "  <xsl:decimal-format name=\"p:f\" decimal-separator=\"*\"/>\n  <xsl:decimal-format name=\"p:f\" decimal-separator=\"!\"/>",
    ));
    assert!(r.is_ok());
    assert_eq!(
        compile_diag_lines(&diags),
        vec![
            "compilation error: file style.xsl line 4 element decimal-format".to_string(),
            "xsltParseStylestyleDecimalFormat: f already exists".to_string(),
        ]
    );
}

/// [`alias_search_ns`] — the two shapes `resolve_namespace` does NOT cover
/// (tree.c:5669-5675, 5688) plus the plain ancestor-chain lookup.
#[test]
fn alias_search_ns_covers_the_two_search_shapes() {
    let doc = parse_at(
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns="urn:def" xmlns:p="urn:p">
  <xsl:namespace-alias/>
</xsl:stylesheet>
"#
        .as_bytes(),
        Some("style.xsl"),
        XSLT_PARSE_OPTIONS,
    )
    .unwrap();
    let root = stylesheet_root(&doc).unwrap();
    assert_eq!(alias_search_ns(&doc, root, ""), None);
    assert_eq!(alias_search_ns(&doc, root, "xml").as_deref(), Some(XML_NS));
    assert_eq!(alias_search_ns(&doc, root, "p").as_deref(), Some("urn:p"));
    assert_eq!(alias_search_ns(&doc, root, "zzz"), None);
}

/// attributes.c:400-410: an unresolvable prefix pair (probed
/// a5: `No namespace found for QName 'zz:s'`, NO trailing period).
#[test]
fn an_attribute_set_with_an_unbound_prefix_records_one_pair() {
    let (r, diags) = compile_with_diags(&attrset_sheet(r#"<xsl:attribute-set name="zz:s"/>"#));
    assert!(r.is_err());
    assert_eq!(
        diag_msgs(&diags),
        vec!["xsl:attribute-set : No namespace found for QName 'zz:s'"]
    );
}
