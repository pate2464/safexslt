//! Tests: attribute sets.

use super::*;

#[test]
fn element_use_attribute_sets_applies_the_set() {
    // probe 01: the set's attributes are added to the element
    // (insert = the copy, before the children).
    let xsl = sheet_ns(
        r#"<xsl:attribute-set name="s"><xsl:attribute name="a">v</xsl:attribute></xsl:attribute-set>
<xsl:template match="/"><xsl:element name="foo" use-attribute-sets="s"/></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<foo a=\"v\"/>\n");
}

#[test]
fn the_verbose_flag_runs_the_attribute_set_sites_without_disturbing_the_result() {
    // With the `-v` bit installed, the engine's attribute-set sites answer on stderr — our probes
    // pins the exact seven texts against the judge (compile + resolve + apply). A test cannot read
    // its own stderr, so this only pins that the flag is READ and the whole walk
    // (compile_attribute_set → resolve_attr_sets → apply_attribute_set) survives it with the result
    // UNCHANGED. The flag is reset BEFORE the unwrap so a failing run cannot leak it into the next
    // test on this thread.
    crate::verbose::set_verbose(true);
    let xsl = sheet_ns(
        r#"<xsl:attribute-set name="s"><xsl:attribute name="a">v</xsl:attribute></xsl:attribute-set>
<xsl:template match="/"><xsl:element name="foo" use-attribute-sets="s"/></xsl:template>"#,
        "",
    );
    let result = run(&xsl, "<doc/>");
    crate::verbose::set_verbose(false);
    let out = result.unwrap();
    assert_eq!(ser(&out), "<foo a=\"v\"/>\n");
}

#[test]
fn element_use_attribute_sets_dynamic_value() {
    // probe 04: a `{}` value is evaluated at runtime (the
    // name-only read, ns=NULL) — a global variable resolves.
    let xsl = sheet_ns(
        r#"<xsl:attribute-set name="s"><xsl:attribute name="a">v</xsl:attribute></xsl:attribute-set>
<xsl:variable name="n" select="'s'"/>
<xsl:template match="/"><xsl:element name="foo" use-attribute-sets="{$n}"/></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<foo a=\"v\"/>\n");
}

#[test]
fn element_use_attribute_sets_unknown_is_skipped() {
    // probe 06: an unknown set name is silently skipped.
    let xsl = sheet_ns(
        r#"<xsl:attribute-set name="s"><xsl:attribute name="a">v</xsl:attribute></xsl:attribute-set>
<xsl:template match="/"><xsl:element name="foo" use-attribute-sets="nope"/></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<foo/>\n");
}

#[test]
fn element_use_attribute_sets_invalid_qname_fails() {
    // probe 07: an invalid QName in the runtime list is
    // xsltTransformError(ctxt) → the transform fails.
    let xsl = sheet_ns(
        r#"<xsl:attribute-set name="s"><xsl:attribute name="a">v</xsl:attribute></xsl:attribute-set>
<xsl:template match="/"><xsl:element name="foo" use-attribute-sets="a:b:c"/></xsl:template>"#,
        "",
    );
    assert!(run(&xsl, "<doc/>").is_err());
}

#[test]
fn attr_set_recursion_across_styles_is_fatal() {
    // bug-191 shape: main's x uses the import's y; y uses z; z uses x —
    // the chain-aware lookup (attributes.c:561-578) re-enters x while it
    // is RESOLVING → "recursion detected" → the load fails.
    let dir = attr_scratch("attr-recursion");
    std::fs::write(
        dir.join("inc.xsl"),
        sheet(
            r#"  <xsl:attribute-set name="y" use-attribute-sets="z"/>
  <xsl:attribute-set name="z" use-attribute-sets="x"/>"#,
        ),
    )
    .unwrap();
    std::fs::write(
        dir.join("style.xsl"),
        import_sheet(
            &["inc.xsl"],
            r#"  <xsl:attribute-set name="x" use-attribute-sets="y"/>"#,
        ),
    )
    .unwrap();
    let err = run_attr_scratch(&dir, "<doc/>").unwrap_err();
    assert!(format!("{err}").contains("recursion detected"));
}

#[test]
fn attr_set_recursion_inside_one_import_is_fatal() {
    // The callback visits EVERY style's table (attributes.c:712-735): an
    // import-internal recursion is an error even when the principal sheet
    // never references those sets.
    let dir = attr_scratch("attr-recursion-internal");
    std::fs::write(
        dir.join("inc.xsl"),
        sheet(
            r#"  <xsl:attribute-set name="a" use-attribute-sets="b"/>
  <xsl:attribute-set name="b" use-attribute-sets="a"/>"#,
        ),
    )
    .unwrap();
    std::fs::write(dir.join("style.xsl"), import_sheet(&["inc.xsl"], "")).unwrap();
    let err = run_attr_scratch(&dir, "<doc/>").unwrap_err();
    assert!(format!("{err}").contains("recursion detected"));
}

#[test]
fn attr_set_use_reaching_an_import_resolves() {
    // The chain lookup finds the import's set (no recursion): the set
    // resolves and the merge runs — but the import's `y` is EMPTY,
    // so nothing is appended and the output matches libxslt exactly.
    let dir = attr_scratch("attr-use-import");
    std::fs::write(
        dir.join("inc.xsl"),
        sheet(r#"  <xsl:attribute-set name="y"/>"#),
    )
    .unwrap();
    std::fs::write(
            dir.join("style.xsl"),
            import_sheet(
                &["inc.xsl"],
                r#"  <xsl:attribute-set name="x" use-attribute-sets="y"><xsl:attribute name="b">2</xsl:attribute></xsl:attribute-set>
  <xsl:template match="/"><xsl:element name="foo" use-attribute-sets="x"/></xsl:template>"#,
            ),
        )
        .unwrap();
    let out = run_attr_scratch(&dir, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<foo b=\"2\"/>\n");
}

#[test]
fn attr_set_same_name_in_import_does_not_disturb_resolution() {
    // bug-188 shape: the import declares the same set name; libxslt merges
    // it (attributes.c:629-647) with FIRST-WINS dedup — every attr here is a
    // name-dup, so all are dropped — and removes it from the import's table
    // (:641). This code performs the real merge; the output is unchanged.
    let dir = attr_scratch("attr-same-name");
    std::fs::write(
            dir.join("inc.xsl"),
            sheet(r#"  <xsl:attribute-set name="s"><xsl:attribute name="b">BAD</xsl:attribute></xsl:attribute-set>"#),
        )
        .unwrap();
    std::fs::write(
            dir.join("style.xsl"),
            import_sheet(
                &["inc.xsl"],
                r#"  <xsl:attribute-set name="s" use-attribute-sets="t"><xsl:attribute name="b">GOOD</xsl:attribute></xsl:attribute-set>
  <xsl:attribute-set name="t"><xsl:attribute name="c">GOOD</xsl:attribute></xsl:attribute-set>
  <xsl:template match="/"><xsl:element name="foo" use-attribute-sets="s"/></xsl:template>"#,
            ),
        )
        .unwrap();
    let out = run_attr_scratch(&dir, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<foo b=\"GOOD\" c=\"GOOD\"/>\n");
}

#[test]
fn imported_attr_set_children_precompile_at_load() {
    // A bad instruction inside an IMPORTED set's xsl:attribute content must
    // reject the run exactly as for the principal's: libxslt parses the
    // imported doc as its own style, so its children are precomputed at LOAD
    // (xslt.c:6233 → xsltParseStylesheetTop → xsltParseStylesheetAttributeSet).
    // Earlier, the children were never walked and the run succeeded.
    let dir = attr_scratch("attr-import-compile");
    std::fs::write(
            dir.join("inc.xsl"),
            sheet(
                r#"  <xsl:attribute-set name="s"><xsl:attribute name="a"><xsl:value-of select="(((("/></xsl:attribute></xsl:attribute-set>"#,
            ),
        )
        .unwrap();
    std::fs::write(
        dir.join("style.xsl"),
        import_sheet(
            &["inc.xsl"],
            r#"  <xsl:template match="/"><out/></xsl:template>"#,
        ),
    )
    .unwrap();
    assert!(run_attr_scratch(&dir, "<doc/>").is_err());
}

#[test]
fn copy_use_attribute_set_applies_to_the_element_copy() {
    // probes 33/34 + follow-up probe2: comp->use (cns_prop
    // "use-attribute-sets", XSLT_NS — binding-less OR xsl-bound) applies
    // to the ELEMENT copy. NOTE: xsl:copy does NOT copy the source's
    // attributes (xmlDocCopyNode extended=0 → xmlStaticCopyNode `goto
    // out` before the props, tree.c:3927 — oracle: `<doc a="A"/>`
    // copies to `<doc/>`), so the set's attr lands on the BARE copy.
    let xsl = sheet_ns(
        r#"<xsl:attribute-set name="s"><xsl:attribute name="b">v</xsl:attribute></xsl:attribute-set>
<xsl:template match="doc"><xsl:copy use-attribute-sets="s"><xsl:apply-templates/></xsl:copy></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc a=\"A\"/>").unwrap();
    assert_eq!(ser(&out), "<doc b=\"v\"/>\n");
}

#[test]
fn copy_use_attribute_set_foreign_binding_is_ignored() {
    // probe 35: a foreign-bound use-attribute-sets does NOT match
    // cns_prop (XSLT_NS) — the set is not applied.
    let xsl = sheet_ns(
        r#"<xsl:attribute-set name="s"><xsl:attribute name="b">v</xsl:attribute></xsl:attribute-set>
<xsl:template match="doc"><xsl:copy f:use-attribute-sets="s"><xsl:apply-templates/></xsl:copy></xsl:template>"#,
        " xmlns:f=\"urn:f\"",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<doc/>\n");
}

#[test]
fn attrset_name_is_read_binding_less() {
    // Probe 13: xmlGetNsProp(cur, "name", NULL) — a prefix-bound f:name
    // is MISSED → "name is missing" (stderr-only, NON-fatal) → the set is
    // never registered and the reference is skipped.
    let xsl = sheet_ns(
        r#"<xsl:attribute-set f:name="s"><xsl:attribute name="a">v</xsl:attribute></xsl:attribute-set>
<xsl:template match="/"><xsl:element name="e" use-attribute-sets="s"/></xsl:template>"#,
        " xmlns:f=\"urn:f\"",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<e/>\n");
}

#[test]
fn attrset_invalid_name_is_a_load_error() {
    // Probe 14: errors++ → the load fails.
    let xsl = sheet_ns(
        r#"<xsl:attribute-set name="a:b:c"><xsl:attribute name="a">v</xsl:attribute></xsl:attribute-set>
<xsl:template match="/"><r/></xsl:template>"#,
        "",
    );
    assert!(run(&xsl, "<doc/>").is_err());
}

#[test]
fn attrset_missing_or_empty_name_is_ignored() {
    // Probes 16/17: stderr-only, the set is not registered.
    let missing = sheet_ns(
        r#"<xsl:attribute-set><xsl:attribute name="a">v</xsl:attribute></xsl:attribute-set>
<xsl:template match="/"><r/></xsl:template>"#,
        "",
    );
    let out = run(&missing, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<r/>\n");
    let empty = sheet_ns(
        r#"<xsl:attribute-set name=""><xsl:attribute name="a">v</xsl:attribute></xsl:attribute-set>
<xsl:template match="/"><r/></xsl:template>"#,
        "",
    );
    let out = run(&empty, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<r/>\n");
}

#[test]
fn attrset_unexpected_children_are_non_fatal() {
    // Probes 21/22/23: a non-xsl child, an xsl:comment child and a
    // non-XSLT-ns-bound child are stderr-only — the valid xsl:attribute
    // still applies.
    let xsl = sheet_ns(
        r#"<xsl:attribute-set name="s"><foo/><xsl:comment>c</xsl:comment><xsl:attribute name="a">v</xsl:attribute></xsl:attribute-set>
<xsl:template match="/"><xsl:element name="e" use-attribute-sets="s"/></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<e a=\"v\"/>\n");
}

#[test]
fn attrset_duplicate_definitions_merge() {
    // Probe 24: the second declaration of the same name APPENDS to the
    // first set's attrs (both apply, document order).
    let xsl = sheet_ns(
        r#"<xsl:attribute-set name="s"><xsl:attribute name="a">1</xsl:attribute></xsl:attribute-set>
<xsl:attribute-set name="s"><xsl:attribute name="b">2</xsl:attribute></xsl:attribute-set>
<xsl:template match="/"><xsl:element name="e" use-attribute-sets="s"/></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<e a=\"1\" b=\"2\"/>\n");
}

#[test]
fn attrset_chain_merges_used_set_first_wins() {
    // Probes 25/26: the using set's OWN attrs come first (document
    // order), then the used set's appended; a duplicate (name, ns) in
    // the used set is DROPPED — the using set's own value wins (probe
    // 26: x="used", oracle-confirmed).
    let xsl = sheet_ns(
        r#"<xsl:attribute-set name="a"><xsl:attribute name="x">own</xsl:attribute></xsl:attribute-set>
<xsl:attribute-set name="b" use-attribute-sets="a"><xsl:attribute name="y">2</xsl:attribute><xsl:attribute name="x">used</xsl:attribute></xsl:attribute-set>
<xsl:template match="/"><xsl:element name="e" use-attribute-sets="b"/></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<e y=\"2\" x=\"used\"/>\n");
}

#[test]
fn attrset_dedup_key_is_name_and_namespace() {
    // Probe 27: same local name, DIFFERENT @namespace → different keys →
    // both kept (the C compares comp->name/comp->ns strings).
    let xsl = sheet_ns(
        r#"<xsl:attribute-set name="a"><xsl:attribute name="x">own</xsl:attribute></xsl:attribute-set>
<xsl:attribute-set name="b" use-attribute-sets="a"><xsl:attribute name="x" namespace="urn:n">used</xsl:attribute></xsl:attribute-set>
<xsl:template match="/"><xsl:element name="e" use-attribute-sets="b"/></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(
        ser(&out),
        "<e xmlns:ns_1=\"urn:n\" ns_1:x=\"used\" x=\"own\"/>\n"
    );
}

#[test]
fn attrset_dynamic_names_dedup_against_each_other() {
    // Probe 43: two dynamic names (comp->name NULL == NULL) dedup —
    // the used set's attr is dropped, the using set's own survives.
    let xsl = sheet_ns(
        r#"<xsl:attribute-set name="a"><xsl:attribute name="{$n}">1</xsl:attribute></xsl:attribute-set>
<xsl:attribute-set name="b" use-attribute-sets="a"><xsl:attribute name="{$n}">2</xsl:attribute></xsl:attribute-set>
<xsl:variable name="n" select="'d'"/>
<xsl:template match="/"><xsl:element name="e" use-attribute-sets="b"/></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<e d=\"2\"/>\n");
}

#[test]
fn attrset_recursion_is_fatal() {
    // Probes 28/29: self- and mutual recursion → errors++ → the load fails.
    let self_rec = sheet_ns(
        r#"<xsl:attribute-set name="a" use-attribute-sets="a"><xsl:attribute name="x">1</xsl:attribute></xsl:attribute-set>
<xsl:template match="/"><r/></xsl:template>"#,
        "",
    );
    assert!(run(&self_rec, "<doc/>").is_err());
    let mutual = sheet_ns(
        r#"<xsl:attribute-set name="a" use-attribute-sets="b"><xsl:attribute name="x">1</xsl:attribute></xsl:attribute-set>
<xsl:attribute-set name="b" use-attribute-sets="a"><xsl:attribute name="y">2</xsl:attribute></xsl:attribute-set>
<xsl:template match="/"><r/></xsl:template>"#,
        "",
    );
    assert!(run(&mutual, "<doc/>").is_err());
}

#[test]
fn attrset_depth_cap_is_fatal() {
    // attributes.c:616 — a 101-set chain resolved from the head reaches
    // depth 101 > 100 → errors++. (libxslt iterates the HASH — arbitrary
    // order; our BTreeMap resolves "s0" first, so the cap fires
    // deterministically. Pathological, no corpus case.)
    let mut body = String::new();
    for i in 0..=100 {
        let usepart = if i < 100 {
            format!(r#" use-attribute-sets="s{}""#, i + 1)
        } else {
            String::new()
        };
        body.push_str(&format!(
                r#"<xsl:attribute-set name="s{i}"{usepart}><xsl:attribute name="a{i}">v</xsl:attribute></xsl:attribute-set>"#
            ));
    }
    body.push_str(r#"<xsl:template match="/"><r/></xsl:template>"#);
    let xsl = sheet_ns(&body, "");
    assert!(run(&xsl, "<doc/>").is_err());
}

#[test]
fn attrset_use_list_errors_are_fatal() {
    // Probes 30/32: an invalid QName and an unresolvable prefix in the
    // set's own @use-attribute-sets → errors++.
    let bad = sheet_ns(
        r#"<xsl:attribute-set name="a" use-attribute-sets="b:c:d"><xsl:attribute name="x">1</xsl:attribute></xsl:attribute-set>
<xsl:template match="/"><r/></xsl:template>"#,
        "",
    );
    assert!(run(&bad, "<doc/>").is_err());
    let unbound = sheet_ns(
        r#"<xsl:attribute-set name="a" use-attribute-sets="q:b"><xsl:attribute name="x">1</xsl:attribute></xsl:attribute-set>
<xsl:template match="/"><r/></xsl:template>"#,
        "",
    );
    assert!(run(&unbound, "<doc/>").is_err());
}

#[test]
fn attrset_prefixed_name_matching() {
    // Probes 18/19: a prefixed set name keys on (ncname, URI); a
    // prefixed reference matches, an unprefixed one does NOT (ns NULL).
    let hit = sheet_ns(
        r#"<xsl:attribute-set name="p:s"><xsl:attribute name="a">v</xsl:attribute></xsl:attribute-set>
<xsl:template match="/"><xsl:element name="e" use-attribute-sets="p:s"/></xsl:template>"#,
        " xmlns:p=\"urn:p\"",
    );
    let out = run(&hit, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<e a=\"v\"/>\n");
    let miss = sheet_ns(
        r#"<xsl:attribute-set name="p:s"><xsl:attribute name="a">v</xsl:attribute></xsl:attribute-set>
<xsl:template match="/"><xsl:element name="e" use-attribute-sets="s"/></xsl:template>"#,
        " xmlns:p=\"urn:p\"",
    );
    let out = run(&miss, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<e/>\n");
}

#[test]
fn attrset_value_content_is_literal_not_avt() {
    // Probe 02: the CONTENT of a set's xsl:attribute is a sequence
    // constructor, never an AVT — `{@a}` stays literal (the single-text
    // path copies the content verbatim).
    let xsl = sheet_ns(
        r#"<xsl:attribute-set name="s"><xsl:attribute name="a">{@a}</xsl:attribute></xsl:attribute-set>
<xsl:template match="/"><xsl:element name="e" use-attribute-sets="s"/></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc a=\"A\"/>").unwrap();
    assert_eq!(ser(&out), "<e a=\"{@a}\"/>\n");
}

#[test]
fn attrset_attribute_body_moves_xsl_text_out() {
    // attributes.c:467 — xsltParseStylesheetAttributeSet runs
    // xsltParseTemplateContent over each xsl:attribute child, so an
    // xsl:text THERE is replaced by its children at LOAD, exactly like a
    // template body's. Without the move the element survives into the body
    // and the sequence-constructor dispatch has no xsl:text arm — the run
    // died with "not implemented". The value must concatenate the moved
    // text with the surrounding content.
    let xsl = sheet_ns(
        r#"<xsl:variable name="f" select="3.5"/>
<xsl:attribute-set name="s"><xsl:attribute name="font-size"><xsl:value-of select="$f * 2"/><xsl:text>pt</xsl:text></xsl:attribute><xsl:attribute name="x"><xsl:text>1</xsl:text><xsl:text>2</xsl:text></xsl:attribute></xsl:attribute-set>
<xsl:template match="/"><xsl:element name="e" use-attribute-sets="s"/></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<e font-size=\"7pt\" x=\"12\"/>\n");
}

#[test]
fn attrset_nameless_set_never_walks_its_children() {
    // attributes.c:380-386 — a missing/empty @name returns BEFORE the
    // children loop, so libxslt never visits the set's xsl:attribute
    // bodies: a malformed xsl:text (an ELEMENT child is a "content
    // problem") there is NOT an error, and the load succeeds. The
    // compile-time text move must skip the same children, or the C's
    // non-failure would wrongly become ours.
    let bad_text = r#"<xsl:text><b/></xsl:text>"#;
    let nameless = sheet_ns(
        &format!(
            r#"<xsl:attribute-set><xsl:attribute name="a">{bad_text}</xsl:attribute></xsl:attribute-set>
<xsl:template match="/"><r/></xsl:template>"#
        ),
        "",
    );
    let out = run(&nameless, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<r/>\n");
    // Contrast: under a NAMED set the children ARE walked
    // (attributes.c:467) → errors++ → the load fails. [`run`] unwraps the
    // compile, so the failure is asserted at the compile call itself.
    let named = sheet_ns(
        &format!(
            r#"<xsl:attribute-set name="s"><xsl:attribute name="a">{bad_text}</xsl:attribute></xsl:attribute-set>
<xsl:template match="/"><r/></xsl:template>"#
        ),
        "",
    );
    let doc = parse(named.as_bytes()).unwrap();
    assert!(Stylesheet::compile(doc).is_err());
}

#[test]
fn attrset_lre_prefixed_is_applied_and_not_copied() {
    // Probe 36: an xsl-PREFIXED use-attribute-sets on an LRE applies the
    // set; the attribute itself is skipped (XSLT-ns skip).
    let xsl = sheet_ns(
        r#"<xsl:attribute-set name="s"><xsl:attribute name="a">v</xsl:attribute></xsl:attribute-set>
<xsl:template match="/"><e xsl:use-attribute-sets="s"/></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<e a=\"v\"/>\n");
}

#[test]
fn attrset_lre_unprefixed_is_ignored_and_copied() {
    // Probe 37: UNPREFIXED → the ns check (templates.c:685-687) fails →
    // the set is NOT applied and the attribute stays in the output.
    let xsl = sheet_ns(
        &(SET_A.to_string()
            + r#"<xsl:template match="/"><e use-attribute-sets="s"/></xsl:template>"#),
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<e use-attribute-sets=\"s\"/>\n");
}

#[test]
fn attrset_elem_foreign_bound_use_matches() {
    // Probe 38: the xsl:element compile read is NAME-ONLY (xmlGetProp —
    // bindings ignored), so a foreign-bound f:use-attribute-sets MATCHES
    // and the set applies.
    let xsl = sheet_ns(
        &(SET_A.to_string()
            + r#"<xsl:template match="/"><xsl:element name="e" f:use-attribute-sets="s"/></xsl:template>"#),
        " xmlns:f=\"urn:f\"",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<e a=\"v\"/>\n");
}

#[test]
fn attrset_in_a_body_is_refused() {
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><xsl:attribute-set name="s"><xsl:attribute name="a">v</xsl:attribute></xsl:attribute-set><r/></xsl:template>"#,
        "",
    );
    let Err(Error::Stylesheet(text)) = run(&xsl, "<doc/>") else {
        panic!("not refused");
    };
    assert!(text.ends_with("element attribute-set only allowed as child of stylesheet"));
}

#[test]
fn attrset_table_is_resolved_at_engine_start() {
    // White-box: compile_instructions builds the table with the used
    // set's attrs MERGED in and the use list CLEARED (attributes.c:586).
    let xsl = sheet_ns(
        r#"<xsl:attribute-set name="a"><xsl:attribute name="x">1</xsl:attribute></xsl:attribute-set>
<xsl:attribute-set name="b" use-attribute-sets="a"><xsl:attribute name="y">2</xsl:attribute></xsl:attribute-set>
<xsl:template match="/"><r/></xsl:template>"#,
        "",
    );
    let style = compile(&xsl);
    let sets = compile_instructions(&style).unwrap();
    assert_eq!(sets.attr_sets.len(), 2);
    let b = sets.attr_sets.get(&("b".to_string(), None)).unwrap();
    assert_eq!(b.attrs.len(), 2);
    assert!(b.uses.is_empty());
    assert_eq!(b.state, AttrSetState::Resolved);
    let a = sets.attr_sets.get(&("a".to_string(), None)).unwrap();
    assert_eq!(a.attrs.len(), 1);
}

#[test]
fn attrset_lre_literal_value_replaces_the_set_value() {
    // Probe p01/p02: templates.c:695-697 reads `hasAttr = target->properties
    // != NULL` AFTER the sets ran, and :757-758 then builds every literal
    // attribute with `xmlSetNsProp` (tree.c:6556) — which UPDATES the
    // existing attribute IN PLACE. The literal value wins and keeps the
    // SET's slot; the set's value is replaced, not duplicated. The source
    // order of the two attributes does not matter (the sets run in a first
    // pass over the whole list).
    let xsl = sheet_ns(
        &(SET_WC.to_string()
            + r#"<xsl:template match="/"><o><t xsl:use-attribute-sets="a" w="9"/></o></xsl:template>"#),
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<o><t w=\"9\" c=\"red\"/></o>\n");
    let xsl2 = sheet_ns(
        &(SET_WC.to_string()
            + r#"<xsl:template match="/"><o><t w="9" xsl:use-attribute-sets="a"/></o></xsl:template>"#),
        "",
    );
    let out2 = run(&xsl2, "<doc/>").unwrap();
    assert_eq!(ser(&out2), "<o><t w=\"9\" c=\"red\"/></o>\n");
}

#[test]
fn attrset_lre_override_keeps_each_set_slot() {
    // Probe p06/p38: overriding BOTH attributes keeps the set's order —
    // the values are replaced in place, nothing is appended.
    let xsl = sheet_ns(
        &(SET_WC.to_string()
            + r#"<xsl:template match="/"><o><t xsl:use-attribute-sets="a" c="blue" w="9"/></o></xsl:template>"#),
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<o><t w=\"9\" c=\"blue\"/></o>\n");
}

#[test]
fn attrset_lre_avt_value_overrides_the_set() {
    // Probe p03: the AVT is evaluated into the SAME attribute (the C clears
    // the found prop's children and writes the new text, templates.c:799-839).
    let xsl = sheet_ns(
        &(SET_WC.to_string()
            + r#"<xsl:template match="/"><o><t xsl:use-attribute-sets="a" w="{1+6}"/></o></xsl:template>"#),
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<o><t w=\"7\" c=\"red\"/></o>\n");
}

#[test]
fn attrset_lre_literal_attribute_outside_the_set_is_appended() {
    // Probe p05: a name the set does not define is appended AFTER the set's
    // attributes (`xmlNewPropInternal` adds at the end, tree.c:1504-1517).
    let xsl = sheet_ns(
        &(SET_WC.to_string()
            + r#"<xsl:template match="/"><o><t xsl:use-attribute-sets="a" z="9"/></o></xsl:template>"#),
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<o><t w=\"1\" c=\"red\" z=\"9\"/></o>\n");
}

#[test]
fn attrset_lre_empty_or_unknown_set_leaves_has_attr_clear() {
    // Probe p07/p08/p42: `hasAttr` is `target->properties != NULL`, so an
    // EMPTY set (or an UNKNOWN name silently skipped, attributes.c:1208)
    // leaves it at 0 — the C then deliberately skips the duplicate check
    // (templates.c:759-763). A later real set in the same list still applies.
    let xsl = sheet_ns(
        r#"<xsl:attribute-set name="e"/>
<xsl:attribute-set name="x"><xsl:attribute name="w">X</xsl:attribute></xsl:attribute-set>
<xsl:template match="/"><o><t xsl:use-attribute-sets="nope x" w="9"/></o></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<o><t w=\"9\"/></o>\n");
    let xsl2 = sheet_ns(
        r#"<xsl:attribute-set name="e"/>
<xsl:template match="/"><o><t xsl:use-attribute-sets="e" w="9"/></o></xsl:template>"#,
        "",
    );
    let out2 = run(&xsl2, "<doc/>").unwrap();
    assert_eq!(ser(&out2), "<o><t w=\"9\"/></o>\n");
}

#[test]
fn attrset_lre_namespaced_override_rebinds_the_attribute() {
    // Probe p20/p21: the dedup key is (local name, ns HREF) —
    // `xmlGetPropNodeInternal` (tree.c:6122) compares `prop->ns->href`, not
    // the prefix — and `xmlSetNsProp` assigns the NEW binding even to a
    // duplicate (tree.c:6594 `prop->ns = ns`). The set's `w` (urn:u, no
    // prefix → the generated `ns_1` decl) is replaced by the literal's `u:w`
    // and REBOUND to the in-scope `u` declaration; the orphaned `ns_1` decl
    // stays on the element.
    let set_p = r#"<xsl:attribute-set name="p"><xsl:attribute name="w" namespace="urn:u">1</xsl:attribute><xsl:attribute name="z">Z</xsl:attribute></xsl:attribute-set>"#;
    let xsl = sheet_ns(
        &(set_p.to_string()
            + r#"<xsl:template match="/"><o><t u:w="9" xsl:use-attribute-sets="p"/></o></xsl:template>"#),
        " xmlns:u=\"urn:u\"",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(
        ser(&out),
        "<o xmlns:u=\"urn:u\"><t xmlns:ns_1=\"urn:u\" u:w=\"9\" z=\"Z\"/></o>\n"
    );
}

#[test]
fn attrset_lre_different_href_keeps_both_attributes() {
    // Probe p22/p43/p44: a different namespace URI is a DIFFERENT dedup key,
    // and a bound vs an unbound attribute never matches (`nsName == NULL`
    // requires `prop->ns == NULL`, tree.c:6136-6143) — both survive, the
    // set's first.
    let set_p = r#"<xsl:attribute-set name="p"><xsl:attribute name="w" namespace="urn:u">1</xsl:attribute></xsl:attribute-set>"#;
    let xsl = sheet_ns(
        &(set_p.to_string()
            + r#"<xsl:template match="/"><o><t u:w="9" xsl:use-attribute-sets="p"/></o></xsl:template>"#),
        " xmlns:u=\"urn:other\"",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(
        ser(&out),
        "<o xmlns:u=\"urn:other\"><t xmlns:ns_1=\"urn:u\" ns_1:w=\"1\" u:w=\"9\"/></o>\n"
    );
    let xsl2 = sheet_ns(
        &(SET_WC.to_string()
            + r#"<xsl:template match="/"><o><t u:w="9" xsl:use-attribute-sets="a"/></o></xsl:template>"#),
        " xmlns:u=\"urn:u\"",
    );
    let out2 = run(&xsl2, "<doc/>").unwrap();
    assert_eq!(
        ser(&out2),
        "<o xmlns:u=\"urn:u\"><t w=\"1\" c=\"red\" u:w=\"9\"/></o>\n"
    );
}

#[test]
fn attrset_lre_xml_prefix_override_dedups() {
    // Probe p46: the `xml` prefix has no declaration of its own — the
    // binding is the hidden predefined ns node (tree.rs `xml_namespace`),
    // whose href matches, so the dedup fires.
    let set_s = r#"<xsl:attribute-set name="s"><xsl:attribute name="space" namespace="http://www.w3.org/XML/1998/namespace">preserve</xsl:attribute></xsl:attribute-set>"#;
    let xsl = sheet_ns(
        &(set_s.to_string()
            + r#"<xsl:template match="/"><o><t xml:space="9" xsl:use-attribute-sets="s"/></o></xsl:template>"#),
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<o><t xml:space=\"9\"/></o>\n");
}

#[test]
fn attrset_element_and_copy_override_the_set_with_xsl_attribute() {
    // Probes p30/p31/p32/p48: `xsl:element` (transform.c:4222-4235) and
    // `xsl:copy` (transform.c:3950-3953) apply the set BEFORE the sequence
    // constructor, so a following `xsl:attribute` dedups against it through
    // `xmlSetNsProp` (attributes.c:1048) — the set's slot keeps its
    // position and a new name is appended.
    let xsl = sheet_ns(
        &(SET_WC.to_string()
            + r#"<xsl:template match="/"><o><xsl:element name="t" use-attribute-sets="a"><xsl:attribute name="w">9</xsl:attribute><xsl:attribute name="q">Q</xsl:attribute></xsl:element></o></xsl:template>"#),
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<o><t w=\"9\" c=\"red\" q=\"Q\"/></o>\n");
    let xsl2 = sheet_ns(
        &(SET_WC.to_string()
            + r#"<xsl:template match="s"><xsl:copy use-attribute-sets="a"><xsl:attribute name="w">9</xsl:attribute></xsl:copy></xsl:template><xsl:template match="/"><o><xsl:apply-templates/></o></xsl:template>"#),
        "",
    );
    let out2 = run(&xsl2, "<doc><s a=\"A\"/></doc>").unwrap();
    assert_eq!(ser(&out2), "<o><s w=\"9\" c=\"red\"/></o>\n");
}

#[test]
fn an_invalid_qname_in_use_attribute_sets_logs_its_pair_and_lets_the_walk_continue() {
    // attributes.c:1170-1175 LOGS AND RETURNS. `xsltTransformError`
    // raises the STATE only (xsltutils.c:770-772) and `CHECK_STOPPED` tests
    // STOPPED (xsltInternals.h:1811), so the walk goes ON and a later
    // `<xt:document>` STILL WRITES ITS FILE (probe4 16/18/28: the judge
    // answers rc 9 + files=['out.xml'], our `Err` wrote NOTHING). The
    // `return` stops the LIST, not the walk.
    let child = tmp_path("uas-badqname");
    let _guard = FileGuard(child.clone());
    let xsl = sheet_ns(
        &format!(
            r#"<xsl:template match="/"><r><xsl:element name="e" use-attribute-sets=":x"><k>1</k></xsl:element><xt:document href="{child}"><d>d</d></xt:document></r></xsl:template>"#
        ),
        XT,
    );
    let err = run(&xsl, "<doc/>").unwrap_err();
    assert!(
        err.verbatim()
            .contains("The name ':x' in use-attribute-sets is not a valid QName."),
        "expected the invalid-QName pair, got {err:?}"
    );
    assert!(
        read_path(&child).contains("<d>d</d>"),
        "the write AFTER the failing use-attribute-sets must still happen"
    );
}

#[test]
fn an_unbound_prefix_in_use_attribute_sets_logs_its_pair_and_lets_the_walk_continue() {
    // attributes.c:1178-1185, the unbound-prefix twin of the
    // arm above: LOG AND RETURN, so the walk goes ON. The C's text says
    // "use-attribute-set" (SINGULAR) — kept for fidelity.
    let child = tmp_path("uas-unbound");
    let _guard = FileGuard(child.clone());
    let xsl = sheet_ns(
        &format!(
            r#"<xsl:template match="/"><r><xsl:element name="e" use-attribute-sets="zz:t"><k>1</k></xsl:element><xt:document href="{child}"><d>d</d></xt:document></r></xsl:template>"#
        ),
        XT,
    );
    let err = run(&xsl, "<doc/>").unwrap_err();
    assert!(
        err.verbatim()
            .contains("use-attribute-set : No namespace found for QName 'zz:t'"),
        "expected the unbound-prefix pair, got {err:?}"
    );
    assert!(
        read_path(&child).contains("<d>d</d>"),
        "the write AFTER the failing use-attribute-sets must still happen"
    );
}

#[test]
fn the_use_attribute_sets_pair_names_the_attribute_node_on_the_lre_road() {
    // The two arms pass their `inst` ARGUMENT, and on the LRE
    // road (templates.c:682/689) that is the `xsl:use-attribute-sets`
    // ATTRIBUTE node, not the element. xsltPrintErrorContext names
    // `node->name` (xsltutils.c:697-698), so the judge answers "element
    // use-attribute-sets" while `ctxt->inst` would name the element — hence
    // [`TransformContext::note_fn_log_at`]. Probe4 20 BYTE-MATCHes it.
    let child = tmp_path("m215db-uas-lre");
    let _guard = FileGuard(child.clone());
    let xsl = sheet_ns(
        &format!(
            r#"<xsl:template match="/"><r><e xsl:use-attribute-sets=":x"><k>1</k></e><xt:document href="{child}"><d>d</d></xt:document></r></xsl:template>"#
        ),
        XT,
    );
    let err = run(&xsl, "<doc/>").unwrap_err();
    assert!(
        err.verbatim().contains(
            "element use-attribute-sets\n\
                 The name ':x' in use-attribute-sets is not a valid QName."
        ),
        "the context line must name the ATTRIBUTE, got {err:?}"
    );
    assert!(
        read_path(&child).contains("<d>d</d>"),
        "the write AFTER the failing use-attribute-sets must still happen"
    );
}

/// A rejected `xsl:attribute-set` is reported once, between the templates around it.
#[test]
fn an_attribute_set_rejection_stands_between_the_templates() {
    let xsl = sheet(
        r#"  <xsl:template match="/"><out><xsl:value-of select="1+"/></out></xsl:template>
  <xsl:attribute-set name="a :b"/>
  <xsl:template match="b"><out><xsl:value-of select="a b"/></out></xsl:template>"#,
    );
    let text = engine_error_text(&xsl);
    let first = text.find("'1+'").expect("the first template's payload");
    let second = text.find("'a b'").expect("the second template's payload");
    let sets: Vec<_> = text.match_indices("is not a valid QName").collect();
    assert_eq!(sets.len(), 1, "{text}");
    assert!(first < sets[0].0 && sets[0].0 < second, "{text}");
}

/// The include fold stamps `FuncDef::owner_url` with the
/// INCLUDED file's URL, and the principal's own definitions keep `None`.
#[test]
fn the_include_fold_stamps_func_def_owner_urls() {
    let dir = doc_scratch(
        "m216cz3bf25-stamp",
        &[
            (
                "inc.xsl",
                r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:f="http://exslt.org/functions"
  extension-element-prefixes="f">
  <f:function name="f:g"><o/></f:function>
</xsl:stylesheet>
"#,
            ),
            (
                "style.xsl",
                r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:f="http://exslt.org/functions"
  extension-element-prefixes="f">
  <f:function name="f:h"><o/></f:function>
  <xsl:include href="inc.xsl"/>
</xsl:stylesheet>
"#,
            ),
        ],
    );
    let base = dir.join("style.xsl").to_string_lossy().into_owned();
    let bytes = std::fs::read(dir.join("style.xsl")).unwrap();
    let doc =
        crate::parse::parse_at(&bytes, Some(&base), crate::parse::XSLT_PARSE_OPTIONS).unwrap();
    let style = Stylesheet::compile_at(doc, Some(&base)).unwrap();
    assert_eq!(style.func_defs.len(), 2);
    assert!(
        style
            .func_defs
            .iter()
            .any(|d| d.name == "h" && d.owner_url.is_none()),
        "{:?}",
        style.func_defs
    );
    assert!(
        style.func_defs.iter().any(|d| d.name == "g"
            && d.owner_url
                .as_deref()
                .is_some_and(|u| u.ends_with("inc.xsl"))),
        "{:?}",
        style.func_defs
    );
}

// ------------------------------------------------------------------
// An INCLUDED `xsl:attribute-set`'s NESTED body names the INCLUDED file. A set is NOT an artifact
// (no `owner_url` rides along with one), so the fold stamps the top-level NODE
// (`Stylesheet::attr_set_owners`, filled by `splice_include_top_level`) and the engine-start walk
// looks the node up when it compiles the set. Probed, `r33`.
// ------------------------------------------------------------------

/// Probe r36 — the included set's nested `xsl:value-of` names the INCLUDED
/// file; the principal's own template keeps its own.
#[test]
fn engine_start_names_an_included_attribute_set_body_file() {
    let dir = doc_scratch(
        "m216cz3bf25c-attrset",
        &[
            (
                "inc.xsl",
                r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:attribute-set name="s">
    <xsl:attribute name="a"><xsl:value-of select="1+"/></xsl:attribute>
  </xsl:attribute-set>
</xsl:stylesheet>
"#,
            ),
            (
                "style.xsl",
                r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:include href="inc.xsl"/>
  <xsl:template match="/"><out><xsl:value-of select="a b"/></out></xsl:template>
</xsl:stylesheet>
"#,
            ),
        ],
    );
    let lines = context_lines(&engine_error_in(&dir));
    // Document order: the include's entry (line 3 of style.xsl) comes
    // FIRST, so the set's nested payload is line 0, the principal's is 1.
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(
        lines[0].contains("inc.xsl")
            && lines[0].contains("line 4")
            && lines[0].ends_with("element value-of"),
        "{}",
        lines[0]
    );
    assert!(
        lines[1].contains("style.xsl") && !lines[1].contains("inc.xsl"),
        "{}",
        lines[1]
    );
}

/// A NESTED include's set names the NESTED file, not the intermediate one —
/// the recursion in `splice_include_top_level` stamps each level with its
/// own url (`child.doc.url`).
#[test]
fn engine_start_names_a_nested_include_attribute_set_file() {
    let dir = doc_scratch(
        "m216cz3bf25c-nested",
        &[
            (
                "deep.xsl",
                r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:attribute-set name="s">
    <xsl:attribute name="a"><xsl:value-of select="1+"/></xsl:attribute>
  </xsl:attribute-set>
</xsl:stylesheet>
"#,
            ),
            (
                "mid.xsl",
                r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:include href="deep.xsl"/>
</xsl:stylesheet>
"#,
            ),
            (
                "style.xsl",
                r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:include href="mid.xsl"/>
  <xsl:template match="/"><out><xsl:value-of select="a b"/></out></xsl:template>
</xsl:stylesheet>
"#,
            ),
        ],
    );
    let lines = context_lines(&engine_error_in(&dir));
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(
        lines[0].contains("deep.xsl") && lines[0].ends_with("element value-of"),
        "{}",
        lines[0]
    );
    assert!(lines[1].contains("style.xsl"), "{}", lines[1]);
}

/// An IMPORTED style's OWN include folds into that style
/// (`fold_chain_includes`), so the set's stamp rides on the chain style and
/// the walk reads it there. (The ORDER against the judge is the debt — ours walks the principal
/// first — so only the FILE names are
/// asserted.)
#[test]
fn engine_start_names_an_imported_style_included_attribute_set_file() {
    let dir = doc_scratch(
        "m216cz3bf25c-chain",
        &[
            (
                "inc.xsl",
                r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:attribute-set name="s">
    <xsl:attribute name="a"><xsl:value-of select="1+"/></xsl:attribute>
  </xsl:attribute-set>
</xsl:stylesheet>
"#,
            ),
            (
                "imp.xsl",
                r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:include href="inc.xsl"/>
</xsl:stylesheet>
"#,
            ),
            (
                "style.xsl",
                r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:import href="imp.xsl"/>
  <xsl:template match="/"><out><xsl:value-of select="a b"/></out></xsl:template>
</xsl:stylesheet>
"#,
            ),
        ],
    );
    let lines = context_lines(&engine_error_in(&dir));
    assert_eq!(lines.len(), 2, "{lines:?}");
    let inc_line = lines
        .iter()
        .find(|l| l.contains("inc.xsl"))
        .unwrap_or_else(|| panic!("no inc.xsl line in {lines:?}"));
    assert!(inc_line.ends_with("element value-of"), "{inc_line}");
    let principal_line = lines
        .iter()
        .find(|l| l.contains("style.xsl"))
        .unwrap_or_else(|| panic!("no style.xsl line in {lines:?}"));
    assert!(
        principal_line.ends_with("element value-of"),
        "{principal_line}"
    );
}

/// The fold stamps ONLY the included sets: the principal's
/// own `xsl:attribute-set` node stays unstamped (`None` falls back to
/// `doc.url`).
#[test]
fn the_include_fold_stamps_only_included_attribute_sets() {
    let dir = doc_scratch(
        "m216cz3bf25c-stamp",
        &[
            (
                "inc.xsl",
                r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:attribute-set name="s"><xsl:attribute name="a" value="1"/></xsl:attribute-set>
</xsl:stylesheet>
"#,
            ),
            (
                "style.xsl",
                r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:attribute-set name="p"><xsl:attribute name="b" value="2"/></xsl:attribute-set>
  <xsl:include href="inc.xsl"/>
</xsl:stylesheet>
"#,
            ),
        ],
    );
    let base = dir.join("style.xsl").to_string_lossy().into_owned();
    let bytes = std::fs::read(dir.join("style.xsl")).unwrap();
    let doc =
        crate::parse::parse_at(&bytes, Some(&base), crate::parse::XSLT_PARSE_OPTIONS).unwrap();
    let style = Stylesheet::compile_at(doc, Some(&base)).unwrap();
    // Two sets on the spliced spine: the principal's own and the included
    // one. Exactly ONE is stamped, with the include's URL.
    let sets: Vec<NodeId> = style
        .top_level
        .iter()
        .filter(|&&(k, _)| k == TopLevelKind::AttributeSet)
        .map(|&(_, n)| n)
        .collect();
    assert_eq!(sets.len(), 2, "{:?}", style.top_level);
    assert_eq!(
        style.attr_set_owners.len(),
        1,
        "{:?}",
        style.attr_set_owners
    );
    let (node, url) = &style.attr_set_owners[0];
    assert!(sets.contains(node), "{node:?} not on the spine");
    assert!(url.ends_with("inc.xsl"), "{url}");
}
