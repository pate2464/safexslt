//! Tests: keys.

use super::*;

// ------------------------------------------------------------------
// xsl:key.
// ------------------------------------------------------------------

#[test]
fn split_match_pattern_prefixes_bare_names() {
    // keys.c:337-343 — a `@match` not starting with '/' gets "//" PREFIXED,
    // but the copied text is `&match[start]` — the leading blanks stay.
    assert_eq!(split_match_pattern("item").unwrap(), "//item");
    assert_eq!(split_match_pattern("  item").unwrap(), "//  item");
    assert_eq!(split_match_pattern("/doc/item").unwrap(), "/doc/item");
    assert_eq!(
        split_match_pattern("descendant-or-self::node()").unwrap(),
        "//descendant-or-self::node()"
    );
}

#[test]
fn split_match_pattern_joins_alternatives() {
    // Blanks are NOT trimmed from an alternative's body, so "p | q" keeps
    // them: "//p " and "// q" (keys.c:337-344).
    assert_eq!(split_match_pattern("p | q").unwrap(), "//p |// q");
    assert_eq!(split_match_pattern("/r/a|/r/b").unwrap(), "/r/a|/r/b");
    // The '/' test is per ALTERNATIVE, so a mixed list gets both forms.
    assert_eq!(split_match_pattern("a|/b").unwrap(), "//a|/b");
}

#[test]
fn split_match_pattern_keeps_predicates_intact() {
    // A '|' INSIDE a predicate is not an alternative separator (:318-329).
    assert_eq!(
        split_match_pattern("node()[self::sect][h1|h2]").unwrap(),
        "//node()[self::sect][h1|h2]"
    );
    // A quoted string inside a predicate hides its brackets too
    // (skipPredicate → skipString, keys.c:243-245).
    assert_eq!(
        split_match_pattern("a[@b='[x]']/c|d").unwrap(),
        "//a[@b='[x]']/c|//d"
    );
}

#[test]
fn split_match_pattern_rejects_empty_and_malformed() {
    // keys.c:331-335 (blank alternative) and :356-360 (empty @match).
    assert!(split_match_pattern("").is_err());
    assert!(split_match_pattern("   ").is_err());
    assert!(split_match_pattern("a||b").is_err());
    // :319-327 — an unterminated predicate.
    assert!(split_match_pattern("a[1").is_err());
}

#[test]
fn skip_predicate_and_skip_string_positions() {
    // skipPredicate (keys.c:236-262): the byte just past ']', nesting-aware.
    assert_eq!(skip_predicate(b"a[b]", 1), Some(4));
    assert_eq!(skip_predicate(b"a[[b]]", 1), Some(6));
    assert_eq!(skip_predicate(b"a[b]", 0), Some(0)); // not a '['
    assert_eq!(skip_predicate(b"a[", 1), None); // unterminated
    assert_eq!(skip_predicate(b"", 0), None);
    // skipString (keys.c:211-229): the byte past the closing quote; a
    // non-quote at `end` returns `end` unchanged.
    assert_eq!(skip_string(b"'ab'", 0), Some(4));
    assert_eq!(skip_string(b"'ab", 0), None);
    assert_eq!(skip_string(b"ab", 0), Some(0));
}

#[test]
fn key_name_splitting_follows_xml_split_qname2_2_11_9() {
    // functions.c:452 splits a key() name with xmlSplitQName2 — the
    // ORACLE's libxml2 is 2.11.9 (tree-2.11.9.c:267-312), which has NO
    // trailing-':' check (the vendored 2.16 tree.c added `name[len+1]==0`,
    // which the oracle does not have). Probe B1: <xsl:key name="p:"> +
    // key('p:','2') MATCHES → "p:" must split → ("", Some("p")).
    assert_eq!(split_qname("k"), ("k".into(), None));
    assert_eq!(split_qname("p:k"), ("k".into(), Some("p".into())));
    assert_eq!(split_qname("a:b:c"), ("b:c".into(), Some("a".into())));
    // ":x" (name[0] == ':') is NOT split — the caller keeps the whole
    // string (probe C1: key name ":x" loads and key(':x','2') matches).
    assert_eq!(split_qname(":x"), (":x".into(), None));
    // "x:" (colon last) SPLITS in 2.11.9.
    assert_eq!(split_qname("x:"), ("".into(), Some("x".into())));
    // Probe C2: an empty name registers as "" and key('') matches it.
    assert_eq!(split_qname(""), ("".into(), None));
    assert_eq!(split_qname(":"), (":".into(), None));
}

#[test]
fn compile_key_rejects_a_variable_reference() {
    // XML_XPATH_NOVAR (keys.c:374-375) → XPATH_FORBID_VARIABLE_ERROR.
    let doc = src("<r/>");
    let def = KeyDef {
        name: "a".into(),
        name_uri: None,
        match_pattern: "i[$v]".into(),
        use_expr: "@n".into(),
        inst: doc.root(),
        owner_url: None,
    };
    let mut pending = PendingDiags::default();
    assert!(compile_key(&def, 0, &doc, None, &mut pending).is_none());
    // The pattern error is one entry with both messages, the expression gives two.
    assert_eq!(pending.lines.len(), 1);
    let def2 = KeyDef {
        use_expr: "concat($v, @n)".into(),
        ..def
    };
    let mut pending2 = PendingDiags::default();
    assert!(compile_key(&def2, 0, &doc, None, &mut pending2).is_none());
    assert_eq!(pending2.lines.len(), 2);
}

#[test]
fn compile_key_rejects_an_unparsable_expression() {
    let doc = src("<r/>");
    let def = KeyDef {
        name: "a".into(),
        name_uri: None,
        match_pattern: "i".into(),
        use_expr: "@@".into(),
        inst: doc.root(),
        owner_url: None,
    };
    let mut pending = PendingDiags::default();
    assert!(compile_key(&def, 0, &doc, None, &mut pending).is_none());
    assert_eq!(pending.lines.len(), 1);
}

/// keys.c:375-394 runs BOTH compiles even when the FIRST
/// failed, so a key with a bad `match` AND a bad `use` collects TWO payloads.
#[test]
fn compile_key_collects_both_a_bad_match_and_a_bad_use() {
    let doc = src("<r/>");
    let def = KeyDef {
        name: "a".into(),
        name_uri: None,
        match_pattern: "i a".into(),
        use_expr: "@@".into(),
        inst: doc.root(),
        owner_url: None,
    };
    let mut pending = PendingDiags::default();
    assert!(compile_key(&def, 0, &doc, None, &mut pending).is_none());
    assert_eq!(pending.lines.len(), 2);
    assert!(
        pending.lines[0]
            .text
            .contains("'match' pattern compilation failed")
    );
    assert!(
        pending.lines[1]
            .text
            .contains("'use' expression compilation failed")
    );
}

#[test]
fn a_duplicate_key_name_shares_one_table() {
    // keys.c:737-760 — several definitions may carry the same name; they
    // all fill ONE table (xsltInitDocKeyTable:513-525 runs each of them).
    let xsl = sheet(
        r#"<xsl:key name="dup" match="a" use="@n"/>
  <xsl:key name="dup" match="b" use="@n"/>
  <xsl:template match="/"><r><xsl:for-each select="key('dup','1')"><e><xsl:value-of select="name()"/></e></xsl:for-each></r></xsl:template>"#,
    );
    let out = run(&xsl, "<r><a n='1'/><b n='1'/></r>").unwrap();
    assert_eq!(text_of(&out), "ab");
}

#[test]
fn a_node_set_second_argument_iterates() {
    // functions.c:400-426 — one lookup per node of the second argument.
    let xsl = sheet(
        r#"<xsl:key name="k" match="i" use="@n"/>
  <xsl:template match="r"><r><v><xsl:value-of select="count(key('k', i/@n))"/></v></r></xsl:template>"#,
    );
    let out = run(&xsl, "<r><i n='1'>a</i><i n='2'>b</i><i/></r>").unwrap();
    // '1' → 1 node, '2' → 1 node; the third `i` has no @n, so it contributes
    // no node to the argument node-set at all.
    assert_eq!(text_of(&out), "2");
}

#[test]
fn a_prefixed_key_name_resolves_through_the_call_site_scope() {
    // functions.c:461 — xmlXPathNsLookup over the namespaces in scope at
    // the instruction. p is declared on the stylesheet ROOT, so
    // it is in scope at the value-of.
    let xsl = sheet_ns(
        r#"  <xsl:key name="p:k" match="i" use="@n"/>
  <xsl:template match="/"><r><v><xsl:value-of select="count(key('p:k','1'))"/></v></r></xsl:template>"#,
        r#" xmlns:p="urn:p""#,
    );
    let out = run(&xsl, "<r><i n='1'/></r>").unwrap();
    assert_eq!(text_of(&out), "1");
}

#[test]
fn the_innermost_call_site_declaration_wins() {
    // xmlGetNsList lists the INNERMOST declaration first, and
    // xmlXPathNsLookup returns the first match (xpath.c:5148-5153). Two
    // key tables share the name "k" with different URIs, so the count tells
    // which prefix binding was used: urn:inner → 0, urn:outer → 1.
    let xsl = sheet_ns(
        r#"  <xsl:key name="p:k" xmlns:p="urn:outer" match="i" use="'x'"/>
  <xsl:key name="p:k" xmlns:p="urn:inner" match="i" use="'y'"/>
  <xsl:template match="/"><r><v xmlns:p="urn:outer"><w xmlns:p="urn:inner"><xsl:value-of select="count(key('p:k','x'))"/></w></v></r></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<r><i n='1'/></r>").unwrap();
    assert_eq!(text_of(&out), "0");
}

#[test]
fn a_missed_lookup_does_not_re_initialise_an_existing_table() {
    // keys.c:854-856 — `ctxt->keyInitLevel--` runs on EVERY path out of
    // xsltInitCtxtKey (the `exit:` and `error:` labels fall through to it).
    // Two definitions share the local name "k" with different URIs and the
    // call site binds "p" to urn:inner, so 'x' MISSES (only urn:outer's
    // table has it) and 'y' hits. A level left raised would make
    // xsltGetKey's `keyInitLevel != 0` retry (:477-485) rebuild urn:inner's
    // table and append the SAME node again (:840 — xmlXPathNodeSetAdd does
    // not dedup), so the second count doubles. Oracle: "0|1".
    let xsl = sheet_ns(
        r#"  <xsl:key name="p:k" xmlns:p="urn:outer" match="i" use="'x'"/>
  <xsl:key name="p:k" xmlns:p="urn:inner" match="i" use="'y'"/>
  <xsl:template match="/"><r><v xmlns:p="urn:inner"><xsl:value-of select="count(key('p:k','x'))"/><xsl:text>|</xsl:text><xsl:value-of select="count(key('p:k','y'))"/></v></r></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<r><i n='1'/></r>").unwrap();
    assert_eq!(text_of(&out), "0|1");
}

#[test]
fn the_xml_prefix_is_magical() {
    // functions.c:468 → xmlXPathNsLookup("xml") always resolves.
    let xsl = sheet(
        r#"<xsl:key name="xml:k" match="i" use="@n"/>
  <xsl:template match="/"><r><v><xsl:value-of select="count(key('xml:k','1'))"/></v></r></xsl:template>"#,
    );
    let out = run(&xsl, "<r><i n='1'/></r>").unwrap();
    assert_eq!(text_of(&out), "1");
}

#[test]
fn an_empty_use_node_set_skips_the_node() {
    // keys.c:789-812 — a node-set `use` that is EMPTY contributes nothing;
    // any other type is cast to ONE string (even "").
    let xsl = sheet(
        r#"<xsl:key name="k" match="i" use="@nope"/>
  <xsl:template match="/"><r><v><xsl:value-of select="count(key('k',''))"/></v></r></xsl:template>"#,
    );
    let out = run(&xsl, "<r><i n='1'/></r>").unwrap();
    assert_eq!(text_of(&out), "0");
}

#[test]
fn a_scalar_use_casts_to_one_string() {
    // keys.c:800-812 — `use="number()"`-style scalars are stringified once.
    let xsl = sheet(
        r#"<xsl:key name="k" match="i" use="string(42)"/>
  <xsl:template match="/"><r><v><xsl:value-of select="count(key('k','42'))"/></v></r></xsl:template>"#,
    );
    let out = run(&xsl, "<r><i/><i/></r>").unwrap();
    assert_eq!(text_of(&out), "2");
}

#[test]
fn a_number_value_key_reference_inherits_the_root_scope() {
    // Nothing declared on the instruction, so the walk reaches the root:
    // urn:p is the key's URI and the table is found → 1.
    let xsl = sheet_ns(
        r#"  <xsl:key name="p:k" match="i" use="@n"/>
  <xsl:template match="/"><v><xsl:number value="count(key('p:k','1'))"/></v></xsl:template>"#,
        r#" xmlns:p="urn:p""#,
    );
    let out = run(&xsl, "<r><i n='1'/></r>").unwrap();
    assert_eq!(text_of(&out), "1");
}

#[test]
fn a_predicate_key_reference_resolves_at_the_pattern_owner() {
    // pattern.c:913 installs comp->nsList before the PREDICATE eval. The
    // template element declares p → urn:site, so the urn:key table misses,
    // the predicate is false for EVERY candidate and the built-in rules copy
    // the text. (`and @n='1'` makes the predicate candidate-dependent —
    // `key('p:k','1')` alone is non-empty for both.)
    let xsl = sheet_ns(
        r#"  <xsl:key name="p:k" xmlns:p="urn:key" match="i" use="@n"/>
  <xsl:template match="i[key('p:k','1') and @n='1']" xmlns:p="urn:site"><hit>[<xsl:value-of select="."/>]</hit></xsl:template>
  <xsl:template match="/"><v><xsl:apply-templates select="//i"/></v></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<r><i n='1'>a</i><i n='2'>b</i></r>").unwrap();
    assert_eq!(text_of(&out), "ab");
}

#[test]
fn a_predicate_key_reference_matches_when_the_owner_binds_the_prefix() {
    // The same stylesheet with p → urn:key on the ROOT: the table is found,
    // so ONLY the n='1' candidate takes the custom template. The `[...]`
    // marker tells the two apart — the built-in rule would copy plain "a".
    let xsl = sheet_ns(
        r#"  <xsl:key name="p:k" match="i" use="@n"/>
  <xsl:template match="i[key('p:k','1') and @n='1']"><hit>[<xsl:value-of select="."/>]</hit></xsl:template>
  <xsl:template match="/"><v><xsl:apply-templates select="//i"/></v></xsl:template>"#,
        r#" xmlns:p="urn:key""#,
    );
    let out = run(&xsl, "<r><i n='1'>a</i><i n='2'>b</i></r>").unwrap();
    assert_eq!(text_of(&out), "[a]b");
}

#[test]
fn a_direct_key_reference_also_resolves_at_the_pattern_owner() {
    // pattern.c:1082 → :563-566: the DIRECT (consecutive-predicate) path
    // installs the same list. An earlier change threaded the FnResolver through here;
    // This code threads the scope.
    let xsl = sheet_ns(
        r#"  <xsl:key name="p:k" xmlns:p="urn:key" match="i" use="@n"/>
  <xsl:template match="i[key('p:k','1')][1]" xmlns:p="urn:site"><hit/></xsl:template>
  <xsl:template match="/"><v><xsl:apply-templates select="//i"/></v></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<r><i n='1'>a</i><i n='2'>b</i></r>").unwrap();
    assert_eq!(text_of(&out), "ab");
}

#[test]
fn a_recursive_key_yields_an_empty_node_set() {
    // Probe E — keys.c:652-663 sets STOPPED for a recursive key, but the
    // oracle does NOT fail the transform (count 0, OK): the nested retry
    // finds no table, so the key stays empty. We skip the definition.
    let xsl = sheet(
        r#"<xsl:key name="k" match="i" use="key('k','x')"/>
  <xsl:template match="/"><r><v><xsl:value-of select="count(key('k','x'))"/></v></r></xsl:template>"#,
    );
    let out = run(&xsl, "<r><i/></r>").unwrap();
    assert_eq!(text_of(&out), "0");
}

#[test]
fn a_multi_step_key_pattern_resolves_mid_walk() {
    // P3/P3b: key('k','lookup')/span lands in the NAMED bucket (steps[0]
    // is Elem, not KEY — pattern.c:2102-2117), so it is scanned WITHOUT
    // the flag: the KEY step is tested against the PARENT mid-walk.
    let xsl = sheet(
        r#"<xsl:key name="k" match="div" use="@id"/>
  <xsl:template match="/"><r><xsl:apply-templates select="doc/div/span"/></r></xsl:template>
  <xsl:template match="key('k','lookup')/span">SPAN</xsl:template>"#,
    );
    let out = run(&xsl, "<doc><div id='lookup'><span/></div></doc>").unwrap();
    assert_eq!(text_of(&out), "SPAN");
    // the parent is not in the key → no match → built-in (element not copied)
    let out2 = run(&xsl, "<doc><div id='other'><span/></div></doc>").unwrap();
    assert_eq!(text_of(&out2), "");
}

#[test]
fn a_flagged_node_with_another_key_value_falls_through() {
    // P4 + the conflict loop in both directions: div#other IS flagged (the
    // key produced a string for it) but its value is not 'lookup' → the
    // key template loses to the generic; div#lookup matches (0.5 > -0.5).
    let xsl = sheet(
        r#"<xsl:key name="k" match="div" use="@id"/>
  <xsl:template match="key('k','lookup')">KEYMATCH</xsl:template>
  <xsl:template match="*">GENERIC</xsl:template>
  <xsl:template match="/"><r><xsl:apply-templates select="doc/div"/></r></xsl:template>"#,
    );
    let out = run(&xsl, "<doc><div id='other'/></doc>").unwrap();
    assert_eq!(text_of(&out), "GENERIC");
    let out2 = run(&xsl, "<doc><div id='lookup'/></doc>").unwrap();
    assert_eq!(text_of(&out2), "KEYMATCH");
}

#[test]
fn a_prefixed_key_name_in_a_pattern_never_matches() {
    // P2 — the value3-NULL quirk (pattern.c:322 + the "URGENT TODO" at
    // :1400): the pattern's key name is the RAW literal "p:k" looked up
    // with URI NULL, so it never finds the declaration stored as
    // ("k", Some("urn:p")). The flagged node falls through to the generic.
    let xsl = sheet(
        r#"<xsl:key name="p:k" match="div" use="@id"/>
  <xsl:template match="key('p:k','lookup')">KEYMATCH</xsl:template>
  <xsl:template match="*">GENERIC</xsl:template>
  <xsl:template match="/"><r><xsl:apply-templates select="doc/div"/></r></xsl:template>"#,
    );
    let out = run(&xsl, "<doc><div id='lookup'/></doc>").unwrap();
    assert_eq!(text_of(&out), "GENERIC");
}

#[test]
fn a_key_over_text_nodes_flags_the_text_node() {
    // P7 — the flag is not element-only: a key matching text() flags the
    // text node, and keyed_match finds its template there.
    let xsl = sheet(
        r#"<xsl:key name="tk" match="text()" use="."/>
  <xsl:template match="key('tk','hello')">TEXTKEY</xsl:template>
  <xsl:template match="/"><r><xsl:apply-templates/></r></xsl:template>"#,
    );
    let out = run(&xsl, "<r>hello</r>").unwrap();
    assert_eq!(text_of(&out), "TEXTKEY");
}

#[test]
fn current_in_a_key_use_is_the_matched_node() {
    // keys.c:775-776 — the use expression runs with the MATCHED node as the
    // context node; this is general/bug-183's shape (probe P6 → "hello").
    let xsl = sheet(
        r#"<xsl:key name="k" match="val" use="current()/@k"/>
  <xsl:template match="/"><result><xsl:value-of select="key('k','one')"/></result></xsl:template>"#,
    );
    let out = run(&xsl, "<root><val k='one'>hello</val></root>").unwrap();
    assert_eq!(text_of(&out), "hello");
}

/// keys.c:388-392 — `xsl:key`'s `@use`; the pair's node is `keyDef->inst`
/// (keys.c:687), the `xsl:key` element itself.
#[test]
fn engine_start_key_prints_the_block_then_the_pair() {
    let xsl = sheet(
        r#"  <xsl:key name="k" match="a" use="a b"/>
  <xsl:template match="/"><out/></xsl:template>"#,
    );
    assert_eq!(
        engine_error_text(&xsl),
        "XPath error : Invalid expression\na b\n  ^\n\
             compilation error: element key\n\
             xsl:key : 'use' expression compilation failed 'a b'"
    );
}
