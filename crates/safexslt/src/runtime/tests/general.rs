//! Tests: general.

use super::*;

// The capi's user-param road evaluates at the CALL, so the engine
// needs a standalone entry point. These pin its two halves.
/// The value of `expr` as a C host's call computes it, with the parameters it gave before.
fn host_param(params: &[Param], expr: &str) -> Result<Value, Error> {
    let style = compile(&sheet(r#"<xsl:variable name="g" select="1"/>"#));
    let input = src("<r><a>1</a></r>");
    let hooks = HostHooks::default();
    let ctx = TransformContext::for_host(&style, &input, params, hooks, Globals::Leave)?;
    ctx.eval_user_param_expr(expr, "p")
}

#[test]
fn a_host_parameter_is_evaluated_at_the_input() {
    assert!(matches!(host_param(&[], "2*21"), Ok(Value::Number(n)) if n == 42.0));
    assert!(matches!(host_param(&[], "count(//a)"), Ok(Value::Number(n)) if n == 1.0));
}

#[test]
fn a_parameter_finds_no_nodes_before_there_is_a_document() {
    let style = compile(&sheet(""));
    let input = src("<r><a>1</a></r>");
    let ctx = TransformContext::new(&style, &input).unwrap();
    let text = |expr: &str| match ctx.eval_user_param(expr, "p", false) {
        Ok(Value::Number(n)) => n.to_string(),
        Ok(Value::Str(s)) => s,
        Ok(Value::Nodes(nodes)) => format!("{} nodes", nodes.len()),
        Ok(other) => format!("{other:?}"),
        Err(e) => e.to_string(),
    };
    for expr in ["/", ".", "//a", "//.", "..|/r", "(/r)[1]", "current()"] {
        assert_eq!(text(expr), "0 nodes", "{expr}");
    }
    assert_eq!(text("count(/) + count(//a) - -1"), "1");
    assert_eq!(text("concat('<', string(/r/a), '>')"), "<>");
    assert_eq!(
        text("count(/) = 0 and not(. or 1 > 2) and 'x'"),
        "Bool(true)"
    );
}

#[test]
fn a_parameter_is_evaluated_before_keys_and_instructions_exist() {
    let style = compile(&sheet(r#"<xsl:key name="k" match="a" use="."/>"#));
    let input = src("<r><a>1</a></r>");
    let ctx = TransformContext::new(&style, &input).unwrap();
    let param = |expr: &str| ctx.eval_user_param_expr(expr, "p");
    assert!(matches!(param("count(key('k', '1'))"), Ok(Value::Number(n)) if n == 0.0));
    assert!(matches!(param("format-number(1.5)"), Ok(Value::Number(n)) if n == 1.5));
    assert!(!ctx.has_error());
    assert!(matches!(
        param("element-available('if')"),
        Ok(Value::Bool(false))
    ));
    assert!(ctx.has_error());
    assert!(param("format-number(1.5, '0.00')").is_err());
}

#[test]
fn outside_a_run_there_are_keys_and_globals_only_when_asked_for() {
    let style = compile(&sheet(
        r#"<xsl:key name="k" match="a" use="."/><xsl:variable name="g" select="7"/>"#,
    ));
    let input = src("<r><a>1</a></r>");
    let number = |globals, keys, expr: &str| {
        let ctx = TransformContext::outside_run(&style, &input, globals, keys).unwrap();
        ctx.eval_host_xpath(input.root(), expr, None).ok()
    };
    let count = "count(key('k', '1'))";
    assert_eq!(
        number(Globals::Leave, false, count),
        Some(Value::Number(0.0))
    );
    assert_eq!(
        number(Globals::Leave, true, count),
        Some(Value::Number(1.0))
    );
    assert_eq!(number(Globals::Leave, true, "$g"), None);
    assert_eq!(number(Globals::Keep, true, "$g"), Some(Value::Number(7.0)));
}

#[test]
fn a_wrong_host_parameter_is_an_error() {
    assert!(host_param(&[], "1+").is_err());
    // Parameters see no namespace declarations (variables.c:1595-1596).
    assert!(host_param(&[], "//p:a").is_err());
}

#[test]
fn a_host_parameter_sees_the_earlier_ones_and_no_global_variable() {
    let earlier = |before| {
        let mut param = Param::xpath("a", "40 + 2");
        param.before = before;
        [param]
    };
    for (before, sum) in [
        (Before::Checked, 43.0),
        (Before::Known(Value::Number(7.0)), 8.0),
    ] {
        let value = host_param(&earlier(before), "$a + 1");
        assert!(matches!(value, Ok(Value::Number(n)) if n == sum));
    }
    assert!(host_param(&[], "$a + 1").is_err());
    assert!(host_param(&[], "$g + 1").is_err());
}

#[test]
fn a_parameter_name_is_split() {
    let namespaces = BTreeMap::from([("q".to_string(), "urn:q".to_string())]);
    let split = |raw: &str| {
        let found = split_param_name(raw, &namespaces);
        (found.name, found.ns_uri, found.problem.is_some())
    };
    let own = |s: &str| s.to_string();
    assert_eq!(split("{urn:z}a"), (own("a"), Some(own("urn:z")), false));
    assert_eq!(split("{urn:z"), (own("{urn:z"), None, true));
    assert_eq!(split("q:a:b"), (own("a:b"), Some(own("urn:q")), false));
    assert_eq!(split("z:a"), (own("a"), None, true));
    assert_eq!(split(":a"), (own(":a"), None, false));
}

#[test]
fn host_node_string_reads_the_first_node_content() {
    let style = compile(&sheet(r#"<xsl:template match="/"/>"#));
    let input = src("<r>hello</r>");
    let ctx = TransformContext::new(&style, &input).unwrap();
    let r = input.children(input.root())[0];
    // templates.c:154-158 — the string road converts a node-set through its
    // first node's content (xmlXPathConvertString → xmlNodeGetContent).
    assert_eq!(ctx.host_node_string(r), "hello");
}

#[test]
fn the_profiler_state_is_absent_without_the_flag() {
    // Without the flag the context carries NO state (a run pays nothing) —
    // the C's profile stream is NULL, so `ctxt->profile` stays 0.
    crate::profile::set_profile(false);
    let style = compile(&sheet(r#"<xsl:template match="/"><out/></xsl:template>"#));
    let doc = src("<doc/>");
    let ctx = TransformContext::new(&style, &doc).unwrap();
    assert!(ctx.profiler.borrow().is_none());
}

#[test]
fn the_profiling_table_is_absent_without_the_flag() {
    // xsltproc.c:384-390 passes a NULL profile stream without the flag, so
    // transform.c:6165 never formats anything.
    crate::profile::set_profile(false);
    let style = compile(&sheet(r#"<xsl:template match="/"><out/></xsl:template>"#));
    let doc = src("<doc/>");
    let ctx = TransformContext::new(&style, &doc).unwrap();
    ctx.run().unwrap();
    assert!(ctx.profiling_table().is_none());
}

#[test]
fn the_default_walk_guard_names_the_input_node() {
    // transform.c:1998 passes `cur`, an INPUT node, so the context line names the node the walk
    // stopped ON and the INPUT document's URL (`file …/deep.xml line 2 element n4`). A
    // template-less stylesheet runs the built-in default rules, so the walk descends: depth 0 → n0
    // → 1 → n1 → 2 → the check fires on n2.
    let xsl = sheet("");
    let style = compile(&xsl);
    let doc = src("<n0><n1><n2><n3/></n2></n1></n0>");
    let mut ctx = TransformContext::new(&style, &doc).unwrap();
    ctx.max_depth = 2;
    let e = ctx.run().unwrap_err();
    assert!(
        e.to_string().starts_with("runtime error: element n2\n"),
        "{e}"
    );
    assert!(
        e.to_string()
            .contains("xsltDefaultProcessOneNode: Maximum template depth exceeded."),
        "{e}"
    );
}

#[test]
fn context_node_name_gives_libxlts_own_name_to_a_text_node() {
    // The mapping behind `a_text_first_constructor_names_the_node_text`:
    // an element keeps its own name, a text node answers libxml2's "text".
    let doc = src("<d>T</d>");
    let d = first_element_child(&doc, doc.root()).expect("the element child");
    assert_eq!(context_node_name(doc.get(d)), "d");
    let text = doc
        .children(d)
        .iter()
        .copied()
        .find(|c| doc.get(*c).kind == NodeKind::Text)
        .unwrap();
    assert_eq!(context_node_name(doc.get(text)), "text");
}

#[test]
fn the_engine_line_never_touches_the_state() {
    // libxml2 writes the line through its OWN generic error channel and only
    // sets `ctxt->error` — `ctxt->state` is untouched, so the exit code stays
    // whatever the XSLT site decided (xsltutils.c:770-772 is
    // `xsltTransformError` alone). That is the ONE thing that separates
    // [`DocFailures::note_engine_line`] from [`DocFailures::note_logged_pair`].
    let mut d = DocFailures::default();
    d.note_engine_line(UNBOUND_VAR_LINE);
    assert_eq!(d.state, XsltState::Ok, "the state is NOT raised");
    assert_eq!(d.seq, 1, "the line still takes a log place");
    assert_eq!(d.log_text().unwrap(), UNBOUND_VAR_LINE);
    assert!(
        !d.forces_failure(),
        "a bare engine line fails nothing on its own"
    );
}

#[test]
fn the_default_walk_guard_text_is_libxlts_own() {
    // transform.c:1999-2008 — the DEFAULT-WALK site has its OWN text
    // ("xsltDefaultProcessOneNode: Maximum template depth exceeded."),
    // different from the sequence-constructor guard's. Locked verbatim: the end-to-end runaway test
    // above reaches the
    // sequence site; this one pins the walk site's wording.
    let text = default_walk_depth_text(3000);
    assert_eq!(
        text,
        "xsltDefaultProcessOneNode: Maximum template depth exceeded.\n\
             You can adjust xsltMaxDepth (--maxdepth) in order to raise the maximum number of \
             nested template calls and variables/params (currently set to 3000).\n"
    );
}

#[test]
fn limits_default_is_libxlts_own_pair() {
    // transform.c:72-73: `xsltMaxDepth = 3000`, `xsltMaxVars =
    // 15000`. A caller that passes no flags runs with these.
    let l = Limits::default();
    assert_eq!(l.max_depth, 3000);
    assert_eq!(l.max_vars, 15000);
}

// --- xsl:element ------------------------------------------

#[test]
fn split_qname_rules() {
    // xsltSplitQName (xsltutils.c:803): a leading ':' does NOT split, the
    // first ':' splits, a trailing ':' yields ("", prefix).
    assert_eq!(split_qname("foo"), ("foo".to_string(), None));
    assert_eq!(split_qname("a:b"), ("b".to_string(), Some("a".to_string())));
    assert_eq!(split_qname(":x"), (":x".to_string(), None));
    assert_eq!(
        split_qname("xml:"),
        (String::new(), Some("xml".to_string()))
    );
    assert_eq!(
        split_qname("a:b:c"),
        ("b:c".to_string(), Some("a".to_string()))
    );
}

#[test]
fn lre_text_only() {
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out>hello</out></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<out>hello</out>\n");
}

#[test]
fn lre_sibling_order() {
    let xsl = sheet_ns(r#"  <xsl:template match="/"><a/><b/></xsl:template>"#, "");
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<a/><b/>\n");
}

#[test]
fn lre_xsl_declaration_skipped_other_decls_kept() {
    // The skip is href-based (:770) — sibling declarations on the same
    // LRE are still copied.
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:foo="urn:foo"><foo:bar>x</foo:bar></out></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(
        ser(&out),
        "<out xmlns:foo=\"urn:foo\"><foo:bar>x</foo:bar></out>\n"
    );
}

// ------------------------------------------------------------------
// The LRE own-decl dedup against the result scope (xsltCopyNamespaceList namespaces.c:741-753) +
// the inherited block's effective rule (xmlNewNs rejects own-prefix duplicates, tree.c:553- 561).
// Every expected output probed against the oracle (our probes probe2.py D1-D4, probe3.py E1-E5,
// probe4.py E6/E7).
// ------------------------------------------------------------------

#[test]
fn lre_dedup_same_prefix_href_in_scope() {
    // D1: a nested LRE re-declaring the SAME prefix+href as its ancestor
    // is dropped (innermost wins).
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out xmlns:foo="urn:foo"><inner xmlns:foo="urn:foo">x</inner></out></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(
        ser(&out),
        "<out xmlns:foo=\"urn:foo\"><inner>x</inner></out>\n"
    );
}

#[test]
fn lre_dedup_vs_stylesheet_root_declaration() {
    // D2: the prefix is in scope via the stylesheet root's inherited decl
    // on the first-level LRE → the nested re-declaration is dropped.
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out><inner xmlns:foo="urn:foo">x</inner></out></xsl:template>"#,
        " xmlns:foo=\"urn:foo\"",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(
        ser(&out),
        "<out xmlns:foo=\"urn:foo\"><inner>x</inner></out>\n"
    );
}

#[test]
fn lre_no_dedup_different_href_shadows() {
    // D3: a DIFFERENT href is kept — shadowing is allowed.
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out xmlns:foo="urn:foo"><inner xmlns:foo="urn:bar">x</inner></out></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(
        ser(&out),
        "<out xmlns:foo=\"urn:foo\"><inner xmlns:foo=\"urn:bar\">x</inner></out>\n"
    );
}

#[test]
fn lre_empty_default_dedup_and_shadow() {
    // E4/E5: xmlns="" dedups against an ancestor xmlns="" (E4) and is
    // kept when no ancestor declares one (E5).
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out xmlns=""><inner xmlns="">x</inner></out></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<out xmlns=\"\"><inner>x</inner></out>\n");
    let xsl2 = sheet_ns(
        r#"  <xsl:template match="/"><out><inner xmlns="">x</inner></out></xsl:template>"#,
        "",
    );
    let out2 = run(&xsl2, "<doc/>").unwrap();
    assert_eq!(ser(&out2), "<out><inner xmlns=\"\">x</inner></out>\n");
}

#[test]
fn lre_inherited_vs_own_declaration() {
    // E2/E3: the LRE's OWN decl wins; the inherited block never adds a
    // duplicate prefix (same href → xmlSearchNs skip; different href →
    // xmlNewNs own-nsDef rejection).
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out xmlns:foo="urn:foo">x</out></xsl:template>"#,
        " xmlns:foo=\"urn:foo\"",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<out xmlns:foo=\"urn:foo\">x</out>\n");
    let xsl2 = sheet_ns(
        r#"  <xsl:template match="/"><out xmlns:foo="urn:bar">x</out></xsl:template>"#,
        " xmlns:foo=\"urn:foo\"",
    );
    let out2 = run(&xsl2, "<doc/>").unwrap();
    assert_eq!(ser(&out2), "<out xmlns:foo=\"urn:bar\">x</out>\n");
}

#[test]
fn eval_time_blocks_lock_the_probe_rows() {
    // The `XPath error :` block each EVAL-time site prints, locked against the our probes judge
    // output. The emission is a bare eprintln loop (io_warning precedent), so the rows are locked
    // here on the PURE pipeline the sites feed it: compile_located / parse_located →
    // libxml_error_block (this code keeps the raise offset). "1+" (f01/s01/s02/d01/d02/x01): fails
    // at offset 2 = strlen → bare line.
    let le = crate::streampat::compile_located("1+").unwrap_err();
    assert_eq!(
        safexslt_xpath::parser::libxml_error_block("1+", &le),
        vec!["XPath error : Invalid expression".to_string()]
    );
    // "a b" (p01 -param): trailing garbage at offset 2 → expression + caret.
    let le = crate::streampat::compile_located("a b").unwrap_err();
    assert_eq!(
        safexslt_xpath::parser::libxml_error_block("a b", &le),
        vec![
            "XPath error : Invalid expression".to_string(),
            "a b".to_string(),
            "  ^".to_string()
        ]
    );
    // "number(1+)" (n01): the synthesized amount fails at the ')' (offset 9).
    let le = safexslt_xpath::parser::parse_located("number(1+)").unwrap_err();
    assert_eq!(
        safexslt_xpath::parser::libxml_error_block("number(1+)", &le),
        vec![
            "XPath error : Invalid expression".to_string(),
            "number(1+)".to_string(),
            "         ^".to_string()
        ]
    );
}

#[test]
fn default_token_does_not_match_a_prefixed_binding() {
    // probe F2: a "#default" token does NOT match an element bound by a
    // PREFIX to the same URI → plain LRE copy; the root's default decl is
    // still inherited (the C guard requires prefix != NULL).
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><d:f xmlns:d="urn:d"/></xsl:template>"#,
        " xmlns=\"urn:d\" extension-element-prefixes=\"#default\"",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<d:f xmlns:d=\"urn:d\" xmlns=\"urn:d\"/>\n");
}

#[test]
fn unmarked_debug_is_an_lre() {
    // probe 2 (namespaces/extra shape): no extension-element-prefixes →
    // plain LRE copy with the inherited declaration.
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><libxml:debug/></xsl:template>"#,
        " xmlns:libxml=\"http://xmlsoft.org/XSLT/namespace\"",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(
        ser(&out),
        "<libxml:debug xmlns:libxml=\"http://xmlsoft.org/XSLT/namespace\"/>\n"
    );
}

#[test]
fn debug_lookup_is_uri_based_not_prefix_based() {
    // probe S shape + the registry: the prefix token marks the element,
    // but xsltExtElementLookup keys on the element's URI — rebound to a
    // different URI the module misses → fallback path → error (no
    // fallback child).
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><libxml:debug xmlns:libxml="urn:other"/></xsl:template>"#,
        " xmlns:libxml=\"urn:x\" extension-element-prefixes=\"libxml\"",
    );
    assert!(matches!(run(&xsl, "<doc/>"), Err(Error::Runtime(_))));
}

#[test]
fn a_cdata_node_answers_its_relatives_line_not_its_own_zero() {
    // A CDATA SECTION node is built by `xmlNewCDataBlock`
    // (SAX2.c:2570/2649), which NEVER stamps `line`, so `xmlGetLineNo`
    // (tree.c:4775-4783) falls it through to its PREV sibling and then to
    // its PARENT. The HTML reader makes one for every `<script>`/`<style>`
    // body (htmlParseScript → cdataBlock, HTMLparser.c:3148/3167); probed
    // `target/probe-m34c2ay` p6/p7/p11 and pinned by
    // `tests/cases/own/html-script-cdata`.
    let mut doc = Document::new();
    let root = doc.root();
    let script = doc.new_element(root, "script");
    doc.get_mut(script).line = 3;
    // No PREV sibling → the parent's line (the script body's own is 0).
    let cd = doc.push_text_result(script, "x\ny", false, true, false);
    assert!(doc.is_cdata(cd));
    assert_eq!(doc.get(cd).line, 0);
    assert_eq!(line_via_relatives(&doc, cd), 3);
    // A PREV sibling that carries a line wins (tree.c:4775-4780).
    let mut doc2 = Document::new();
    let p = doc2.new_element(doc2.root(), "p");
    doc2.get_mut(p).line = 7;
    let first = doc2.push_text(p, "aa");
    doc2.get_mut(first).line = 4;
    let cd2 = doc2.push_text_result(p, "bb", false, true, false);
    assert_eq!(line_via_relatives(&doc2, cd2), 4);
    // A PREV sibling with NO line still answers it (it is a TEXT node).
    let mut doc3 = Document::new();
    let p3 = doc3.new_element(doc3.root(), "p");
    doc3.get_mut(p3).line = 7;
    doc3.push_text(p3, "aa");
    let cd3 = doc3.push_text_result(p3, "bb", false, true, false);
    assert_eq!(line_via_relatives(&doc3, cd3), 0);
    // Nothing to fall through to: the parent is the DOCUMENT node → -1.
    let mut doc4 = Document::new();
    let cd4 = doc4.push_text_result(doc4.root(), "bb", false, true, false);
    assert_eq!(line_via_relatives(&doc4, cd4), -1);
}

#[test]
fn split_scan_is_case_insensitive_and_byte_wise() {
    // strings.c:177-206 — split.1's shapes: the delimiter is a SUBSTRING
    // compared case-INSENSITIVELY over its whole byte length (:190).
    assert_eq!(
        split_scan("a, simple, list", ", "),
        vec!["a", "simple", "list"]
    );
    assert_eq!(
        split_scan("data math str", " "),
        vec!["data", "math", "str"]
    );
    assert_eq!(split_scan("AxBx", "x"), vec!["A", "B"]);
    assert_eq!(split_scan("aXXb", "XX"), vec!["a", "b"]);
    assert_eq!(split_scan("aXXb", "xX"), vec!["a", "b"]);
    // A SHORT string does NOT match a LONGER delimiter — the oracle probe
    // answers `a` for split('a','ab') and `a` for split('aaa','aa'), i.e.
    // the 2.11.9 xmlStrncasecmp shape.
    assert_eq!(split_scan("a", "ab"), vec!["a"]);
    assert_eq!(split_scan("ab", "abc"), vec!["ab"]);
    assert_eq!(split_scan("aaa", "aa"), vec!["a"]);
    // An EMPTY delimiter emits ONE TOKEN PER BYTE (:178-188) — the oracle
    // probe shows split('aé','') emitting the RAW bytes \xc3 and \xa9 as
    // separate tokens. A lone byte 0x80+ is never valid UTF-8, so it rides
    // out as a raw-byte marker; the serializer's
    // collapse_raw_markers turns it back into the raw byte on output. ASCII
    // bytes need no encoding.
    assert_eq!(split_scan("foobar", ""), vec!["f", "o", "o", "b", "a", "r"]);
    assert_eq!(
        split_scan("aé", ""),
        vec![
            "a".to_string(),
            crate::serialize::raw_marker(0xC3),
            crate::serialize::raw_marker(0xA9)
        ]
    );
    // A 3-byte character splits into its three bytes ('中' = E4 B8 AD).
    assert_eq!(
        split_scan("中", ""),
        vec![
            crate::serialize::raw_marker(0xE4),
            crate::serialize::raw_marker(0xB8),
            crate::serialize::raw_marker(0xAD)
        ]
    );
    // A lone high byte goes through the TRAILING-byte path (:207-212) too.
    assert_eq!(
        split_scan("\u{e9}", ""),
        vec![
            crate::serialize::raw_marker(0xC3),
            crate::serialize::raw_marker(0xA9)
        ]
    );
    // Leading/trailing/consecutive delimiters discard empty tokens.
    assert_eq!(
        split_scan("-*- hello - world -*-", "-"),
        vec!["*", " hello ", " world ", "*"]
    );
    assert_eq!(split_scan("a,,b", ","), vec!["a", "b"]);
    assert_eq!(split_scan("", ","), Vec::<String>::new());
}

#[test]
fn byte_token_marks_only_high_bytes() {
    // An ASCII byte rides out as itself; 0x80-0xFF rides out as the
    // raw-byte marker that collapse_raw_markers turns back into the byte.
    assert_eq!(byte_token(0x00), "\u{0}");
    assert_eq!(byte_token(b'a'), "a");
    assert_eq!(byte_token(0x7F), "\u{7F}");
    assert_eq!(byte_token(0x80), crate::serialize::raw_marker(0x80));
    assert_eq!(byte_token(0xC3), crate::serialize::raw_marker(0xC3));
    assert_eq!(byte_token(0xFF), crate::serialize::raw_marker(0xFF));
}

#[test]
fn strncasecmp_and_casemap_mirror_libxml2() {
    // xmlstring.c:222/289 — casemap lowercases A-Z only, 0 maps to 0.
    assert_eq!(casemap(b'A'), b'a');
    assert_eq!(casemap(b'z'), b'z');
    assert_eq!(casemap(b'/'), b'/');
    assert_eq!(casemap(0), 0);
    assert!(strncasecmp_eq(b"ab", b"AB", 2));
    assert!(strncasecmp_eq(b"abc", b"AB", 2)); // prefix match within len
    assert!(!strncasecmp_eq(b"a", b"ab", 2)); // short s1 → no match
    assert!(!strncasecmp_eq(b"ab", b"abc", 3)); // short s1 → no match
    assert!(strncasecmp_eq(b"", b"", 0)); // len <= 0 → equal (:292)
    // The past-the-end read is the NUL: s2's byte 1 is gone → no match.
    assert!(!strncasecmp_eq(b"\xc3\xa9", b"\xc3", 2));
    assert!(strncasecmp_eq(b"\xc3\xa9", b"\xc3\xa9", 2));
}

#[test]
fn replace_scan_is_a_single_longest_match_pass() {
    // strings.c:723-762 — one left-to-right scan, the LONGEST pattern wins
    // at each position (:726-734, `slen[i] > max_len` is STRICT so the first
    // of two equal-length matches keeps the slot), and the replacement is
    // never re-scanned (:759 skips slen[i_match] bytes).
    assert_eq!(
        replace_scan("a, simple, list", &str_vec(&[", "]), &str_vec(&["-"])),
        "a-simple-list"
    );
    assert_eq!(
        replace_scan("a, simple, list", &str_vec(&["a, "]), &str_vec(&["the "])),
        "the simple, list"
    );
    assert_eq!(
        replace_scan("a, simple, list", &str_vec(&[", "]), &str_vec(&[""])),
        "asimplelist"
    );
    assert_eq!(
        replace_scan("abc", &str_vec(&["z"]), &str_vec(&["X"])),
        "abc"
    );
    assert_eq!(
        replace_scan("abc", &str_vec(&["b"]), &str_vec(&["bb"])),
        "abbc"
    );
    assert_eq!(
        replace_scan("aaa", &str_vec(&["aa"]), &str_vec(&["X"])),
        "Xa"
    );
    assert_eq!(
        replace_scan("abc", &str_vec(&["a", "ab"]), &str_vec(&["X", "Y"])),
        "Yc"
    );
    assert_eq!(
        replace_scan("abc", &str_vec(&["ab", "a"]), &str_vec(&["X", "Y"])),
        "Xc"
    );
    // A pattern longer than what is left can never match — :729 reads the
    // NUL and the pattern's non-NUL byte differs.
    assert_eq!(
        replace_scan("ab", &str_vec(&["abc"]), &str_vec(&["X"])),
        "ab"
    );
    // An empty source answers the empty string (:723's loop never runs).
    assert_eq!(replace_scan("", &str_vec(&["a"]), &str_vec(&["X"])), "");
    // Patterns match on their BYTE length (:681, xmlStrlen).
    assert_eq!(replace_scan("aé", &str_vec(&["é"]), &str_vec(&["X"])), "aX");
}

#[test]
fn utf8_char_size_matches_the_lead_byte_table() {
    // xmlstring.c:945-967 — `xmlUTF8Strsize(src, 1)`: the lead byte decides,
    // the C then walks the continuation bytes until the high bit clears.
    assert_eq!(utf8_char_size(b"a"), 1);
    assert_eq!(utf8_char_size(b"\xc3\xa9"), 2);
    assert_eq!(utf8_char_size(b"\xe4\xb8\xad"), 3);
    assert_eq!(utf8_char_size(b"\xf0\x9f\x98\x80"), 4);
}

#[test]
fn cdata_unbound_lines_one_per_unbound_token() {
    // transform.c:3649-3673 runs EVERY token, so a bad one does NOT stop the walk (probed: two
    // lines, in the value's order). The line is the WHOLE token, the local part, then the prefix
    // again (xsltutils.c:886-888).
    assert_eq!(
        cdata_unbound_lines("zz:a bb:c", nothing_bound),
        vec![
            "zz:a : no namespace bound to prefix zz".to_string(),
            "bb:c : no namespace bound to prefix bb".to_string()
        ]
    );
}

#[test]
fn cdata_unbound_lines_the_three_no_lookup_shapes() {
    // An unprefixed token (:868-869), a leading ':' (:857-859) and the magical `xml:` (:871-879, a
    // bare "xml:" included) all return BEFORE the lookup, so they print NOTHING.
    assert_eq!(
        cdata_unbound_lines("good :a xml:a xml:", nothing_bound),
        Vec::<String>::new()
    );
    // The rest of the value still walks.
    assert_eq!(
        cdata_unbound_lines("good :a xml:a xml: zz:b", nothing_bound),
        vec!["zz:b : no namespace bound to prefix zz".to_string()]
    );
}

#[test]
fn cdata_unbound_lines_bound_prefixes_print_nothing() {
    // A prefix that IS in scope resolves (:882-883) and writes no line — the
    // entry lands in the fresh style's stripSpaces hash, which is inert.
    assert_eq!(
        cdata_unbound_lines("zz:a good", |p| p == "zz"),
        Vec::<String>::new()
    );
    // One bound and one unbound: only the unbound one prints.
    assert_eq!(
        cdata_unbound_lines("zz:a uu:b", |p| p == "zz"),
        vec!["uu:b : no namespace bound to prefix uu".to_string()]
    );
}

// --- xsl:text ----------------------------------------------
// The load-time child-move (compile.rs, xslt.c:4932-5020) replaces every
// xsl:text by its children, so the sequence constructor's Text branch
// copies them — no runtime change was needed. All expectations below were
// probed against the real libxslt.

#[test]
fn xsl_text_outputs_its_content_in_order() {
    let xsl = sheet(r#"  <xsl:template match="/">A<xsl:text>B</xsl:text>C</xsl:template>"#);
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(text_of(&out), "ABC");
}

#[test]
fn empty_xsl_text_outputs_nothing() {
    let xsl = sheet(r#"  <xsl:template match="/"><xsl:text/></xsl:template>"#);
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(text_of(&out), "");
}

#[test]
fn adjacent_xsl_text_nodes_are_merged() {
    let xsl = sheet(
        r#"  <xsl:template match="/"><xsl:text>a</xsl:text><xsl:text>b</xsl:text></xsl:template>"#,
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(text_of(&out), "ab");
}

#[test]
fn doe_text_writes_raw_and_never_merges_with_plain() {
    // Probes P5+P6b+P9b: marked text is raw, and marked and plain text
    // stay SEPARATE nodes (transform.c:1057-1064 merge only on matching
    // markers) — the bytes below would be identical either way, so the
    // node structure is checked too.
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><out>a<xsl:text disable-output-escaping="yes">&lt;</xsl:text>b</out></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<r/>").unwrap();
    assert_eq!(ser(&out), "<out>a<b</out>\n");
    let o = out.children(out.root())[0]; // the <out> element
    let kids = out.children(o).to_vec();
    assert_eq!(kids.len(), 3);
    let markers: Vec<bool> = kids.iter().map(|&k| out.get(k).noenc).collect();
    assert_eq!(markers, vec![false, true, false]);
    let values: Vec<String> = kids
        .iter()
        .map(|&k| out.get(k).value.clone().unwrap_or_default())
        .collect();
    assert_eq!(
        values,
        vec!["a".to_string(), "<".to_string(), "b".to_string()]
    );
}

#[test]
fn doe_text_with_cdata_child_writes_raw() {
    // Probe P14: NOCDATA merges the CDATA child into text at parse time,
    // so the marking loop (xslt.c:4977) sees a text node → marked.
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><out><xsl:text disable-output-escaping="yes"><![CDATA[<]]></xsl:text></out></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<r/>").unwrap();
    assert_eq!(ser(&out), "<out><</out>\n");
}

#[test]
fn doe_text_with_cr_stays_raw() {
    // Probes P18/P19: the raw write is xmlOutputBufferWriteString — a CR
    // passes through as a literal CR, NOT `&#13;` (escaped text would
    // produce `a&#13;b`, cf. text_escapes_cr_only in serialize.rs).
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><out><xsl:text disable-output-escaping="yes">a&#13;b</xsl:text></out></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<r/>").unwrap();
    assert_eq!(ser(&out), "<out>a\rb</out>\n");
}

#[test]
fn doe_marker_propagates_through_default_rules() {
    // transform.c:1937/2066 → xsltCopyText:1111-1112 — the default rules
    // copy a marked source text as marked output text. White-box: the
    // marked fragment node is the exsl:node-set / copy-of scenario; today no stylesheet can make
    // one a context node.
    let xsl = sheet(r#"<xsl:template match="/"/> "#);
    let style = compile(&xsl);
    let input = src("<doc/>");
    let ctx = TransformContext::new(&style, &input).unwrap();
    let mut frag = Document::with_doc(1);
    let foo = frag.new_element(frag.root(), "foo"); // node 2
    let t = frag.push_text_marked(foo, "<&>", true); // node 3, marked
    assert_eq!(t.node, 3);
    ctx.fragments.borrow_mut().push(frag);
    // No template matches foo → the default rules process its children.
    ctx.process_one_node(NodeRef::new(1, 2), &Default::default())
        .unwrap();
    let out = ctx.output.borrow();
    let kids = out.children(out.root()).to_vec();
    assert_eq!(kids.len(), 1);
    assert!(out.get(kids[0]).noenc);
    assert_eq!(out.get(kids[0]).value.as_deref(), Some("<&>"));
}

#[test]
fn xptr_over_raises_come_back_even_when_the_cascade_succeeds() {
    // An `XML_XPTR_UNKNOWN_SCHEME` part does NOT break the cascade
    // (xpointer-2.11.9.c:1126-1128), so a later part can win: the judge
    // prints the line AND includes the resource (probe2 k01 — rc 0, the
    // `<a>` in the result, ONE bare stderr line). Printing therefore sits
    // outside the EMPTY-selection branch of `Ctxt::select`.
    let doc = src("<root><a n=\"1\">ATXT</a><b>BXT</b></root>");
    let (nodes, raises, _) = xptr_over(&doc, "foo(bar) xpointer(/root/a)");
    assert_eq!(nodes.len(), 1);
    assert_eq!(
        raises.iter().map(XptrRaise::lines).collect::<Vec<_>>(),
        vec![vec!["parser error : unsupported scheme 'foo'"]]
    );
}

#[test]
fn known_names_and_forwards_compatible_do_not_warn() {
    // The chain's OWN arm names print NOTHING (probed
    // `known-comment.xsl`/`known-copy.xsl`): comment/copy/fallback/document/
    // message/apply-imports/choose are KNOWN to preproc.c even though
    // `walk_body` has no compile arm for them — a false warning on any of
    // them would diverge from the judge's stderr.
    for name in [
        "comment",
        "copy",
        "fallback",
        "document",
        "message",
        "apply-imports",
        "choose",
    ] {
        let body = format!(r#"<xsl:template match="/"><xsl:{name}/></xsl:template>"#);
        let style = compile(&sheet(&body));
        let mut sets = InstructionSets::default();
        let mut pending = PendingDiags::default();
        let tmpl = find_elem(&style.doc, "template");
        walk_body(&style.doc, None, tmpl, &mut sets, &style, &mut pending, &[]).unwrap();
        assert!(
            pending.lines.is_empty(),
            "xsl:{name} is a known instruction"
        );
    }
    // forwards_compatible SUPPRESSES the arm entirely (the guard reads
    // `forwards_compatible == 0`; probe `unknown-fc.xsl`: version=2.0
    // prints only the parse-time version pair, nothing at engine-start).
    let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="2.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="/"><xsl:bogus/></xsl:template>
</xsl:stylesheet>
"#;
    let style = compile(xsl);
    assert_eq!(style.newer_from, Some(0));
    let mut sets = InstructionSets::default();
    let mut pending = PendingDiags {
        newer_version: true,
        ..PendingDiags::default()
    };
    let tmpl = find_elem(&style.doc, "template");
    walk_body(&style.doc, None, tmpl, &mut sets, &style, &mut pending, &[]).unwrap();
    assert!(
        pending.lines.is_empty(),
        "fc suppresses the unknown-instruction arm"
    );
}

#[test]
fn current_fn_reads_the_xslt_node_field() {
    // CurrentFn answers FnState::xslt_node (tctxt->node),
    // never FnState::node (xpctxt->node) — inside a predicate the two
    // differ (xpath.c:9610 moves only the latter).
    let state = FnState {
        node: NodeRef {
            doc: PRIMARY_DOC,
            node: 9,
            ns_owner: None,
        },
        xslt_node: NodeRef {
            doc: PRIMARY_DOC,
            node: 1,
            ns_owner: None,
        },
        proximity_position: 1,
        context_size: 1,
    };
    // `CurrentFn` carries the transform context now (its arity
    // line is logged), so the white-box call builds one.
    let style = compile(&sheet("<xsl:template match='/'/>"));
    let input = src("<doc/>");
    let ctx = TransformContext::new(&style, &input).unwrap();
    assert_eq!(
        CurrentFn {
            ctx: &ctx,
            node: None
        }
        .call(&Document::new(), &state, &[])
        .unwrap(),
        Value::Nodes(vec![NodeRef {
            doc: PRIMARY_DOC,
            node: 1,
            ns_owner: None,
        }])
    );
}

#[test]
fn document_base_is_the_stylesheet_url_without_xml_base() {
    // functions.c:329-333 fallback — no `xml:base` anywhere, so the base is
    // the stylesheet document's URL and `data.xml` sits next to it.
    assert_eq!(
        doc_base_run("m214e-none", "", DOC_COPY),
        "<data>TOP</data>\n"
    );
}

#[test]
fn document_base_follows_an_xml_base_on_the_stylesheet_root() {
    // A2: the root element IS on the instruction's ancestor chain, so
    // `xml:base="sub/"` reaches `xmlNodeGetBase(inst->doc, inst)`.
    assert_eq!(
        doc_base_run("m214e-root", " xml:base=\"sub/\"", DOC_COPY),
        "<data>SUB</data>\n"
    );
}

#[test]
fn an_included_key_resolves_against_the_include_url() {
    // probe J1: keys.c:687 pins `ctxt->inst = keyDef->inst` — the INCLUDED
    // document's node — so the key's `use` loads `sub/data.xml` and
    // `key('k','SUB')` hits.
    assert_eq!(
        include_case(
            "m214e4-k",
            &format!("  <xsl:include href=\"sub/inc.xsl\"/>\n  {PRINC_KEY_R}"),
            "sub/inc.xsl",
            INC_KEY
        ),
        "<r>KEY-SUB</r>\n"
    );
}

#[test]
fn a_nested_include_resolves_against_its_own_url() {
    // probe N1: `sub/a.xsl` includes `b.xsl`, resolved against a.xsl's own
    // URL → `sub/b.xsl`; the global declared THERE loads `sub/data.xml`.
    let dir = attr_scratch("m214e4-n1");
    std::fs::write(dir.join("data.xml"), TOP_DOC).unwrap();
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    std::fs::write(dir.join("sub").join("data.xml"), SUB_DOC).unwrap();
    let sheet = |body: &str| {
        format!(
            "<?xml version=\"1.0\"?>\n<xsl:stylesheet version=\"1.0\" \
                 xmlns:xsl=\"{XSLT}\">\n{body}\n</xsl:stylesheet>\n"
        )
    };
    std::fs::write(
        dir.join("style.xsl"),
        sheet(&format!(
            "  <xsl:include href=\"sub/a.xsl\"/>\n  {PRINC_GLOBAL_R}"
        )),
    )
    .unwrap();
    std::fs::write(
        dir.join("sub").join("a.xsl"),
        sheet("  <xsl:include href=\"b.xsl\"/>"),
    )
    .unwrap();
    std::fs::write(dir.join("sub").join("b.xsl"), sheet(INC_GLOBAL)).unwrap();
    assert_eq!(
        ser(&run_attr_scratch(&dir, "<page/>").unwrap()),
        "<r>SUB</r>\n"
    );
}

/// The artifact index keeps the FIRST entry of a repeated
/// NodeId (libxslt's append-only lists: keys.c:405 allows duplicate names).
#[test]
fn index_by_node_keeps_the_first_entry() {
    let inst = src("<r/>").root();
    let defs = [
        KeyDef {
            name: "a".into(),
            name_uri: None,
            match_pattern: "i".into(),
            use_expr: "@n".into(),
            inst,
            owner_url: None,
        },
        KeyDef {
            name: "b".into(),
            name_uri: None,
            match_pattern: "i".into(),
            use_expr: "@n".into(),
            inst,
            owner_url: None,
        },
    ];
    let idx = index_by_node(&defs, |k| k.inst);
    assert_eq!(idx.len(), 1);
    assert_eq!(idx[&inst], 0);
    assert!(index_by_node::<KeyDef>(&[], |k| k.inst).is_empty());
}

// The `--nonet` rows, locked against our probes.
#[test]
fn nonet_replaces_the_http_row_with_the_refusal() {
    // xmlIO.c:4050-4057 — `xmlNoNetExternalEntityLoader` refuses a
    // CASE-INSENSITIVE `ftp://` or `http://` prefix and returns NULL BEFORE
    // the default loader runs, so the HTTP callback never fires and the
    // refusal REPLACES its row. probe1.py `nonet-http` / `nonet-ftp`.
    crate::nonet::set_nonet(true);
    assert_eq!(
        load_failure_lines("http://example.invalid/x.xml"),
        vec![
            "I/O error : Attempt to load network entity http://example.invalid/x.xml".to_string(),
            "warning: failed to load external entity \"http://example.invalid/x.xml\"".to_string(),
        ]
    );
    assert_eq!(
        load_failure_lines("ftp://example.invalid/x.xml"),
        vec![
            "I/O error : Attempt to load network entity ftp://example.invalid/x.xml".to_string(),
            "warning: failed to load external entity \"ftp://example.invalid/x.xml\"".to_string(),
        ]
    );
    // The prefix is matched CASE-INSENSITIVELY and the URI is printed in its
    // OWN case. probe1.py `nonet-FTP` / `nonet-HtTp` — note the second one:
    // `HtTp://` reaches the refusal, NOT the `Unknown IO error` http row.
    assert_eq!(
        load_failure_lines("FTP://example.invalid/x.xml"),
        vec![
            "I/O error : Attempt to load network entity FTP://example.invalid/x.xml".to_string(),
            loader_warning("FTP://example.invalid/x.xml"),
        ]
    );
    assert_eq!(
        load_failure_lines("HtTp://example.invalid/x.xml"),
        vec![
            "I/O error : Attempt to load network entity HtTp://example.invalid/x.xml".to_string(),
            loader_warning("HtTp://example.invalid/x.xml"),
        ]
    );
    // A scheme that does NOT match keeps the pre-3b shape: `https://`,
    // `file://`, an unknown scheme and a local path leave the loader warning
    // alone. probe1.py `nonet-https` / `nonet-file` / `nonet-zzz` /
    // `nonet-local`.
    for uri in [
        "https://example.invalid/x.xml",
        "file:///nope/nope.xml",
        "zzz://example.invalid/x.xml",
        "nope-doc.xml",
    ] {
        assert_eq!(load_failure_lines(uri), vec![loader_warning(uri)], "{uri}");
    }
    // The URI the row carries is the one the loader was handed: a `?query`
    // stays, an ALL-UPPERCASE name stays, and the BARE prefix matches.
    // probe5.py `nonet-query` / `nonet-upper-path` / `nonet-short-uri`.
    assert_eq!(
        load_failure_lines("http://example.invalid/x.xml?q=1"),
        vec![
            "I/O error : Attempt to load network entity http://example.invalid/x.xml?q=1"
                .to_string(),
            loader_warning("http://example.invalid/x.xml?q=1"),
        ]
    );
    assert_eq!(
        load_failure_lines("HTTP://EXAMPLE.INVALID/x.XML"),
        vec![
            "I/O error : Attempt to load network entity HTTP://EXAMPLE.INVALID/x.XML".to_string(),
            loader_warning("HTTP://EXAMPLE.INVALID/x.XML"),
        ]
    );
    assert_eq!(
        load_failure_lines("ftp://"),
        vec![
            "I/O error : Attempt to load network entity ftp://".to_string(),
            loader_warning("ftp://"),
        ]
    );
    // The wipe: `--nonet --novalid` answers the PLAIN http row, because the
    // CLI never installs the bit. probe1.py `nonet-novalid`.
    crate::nonet::set_nonet(false);
    assert_eq!(
        load_failure_lines("http://example.invalid/x.xml"),
        vec![
            "error : No such file or directory".to_string(),
            "warning: failed to load external entity \"http://example.invalid/x.xml\"".to_string(),
        ]
    );
}

#[test]
fn the_net_prefix_is_exactly_six_or_seven_bytes() {
    // xmlStrncasecmp stops at the NUL, so a name SHORTER than the prefix
    // never matches, and a near-prefix is not the prefix.
    assert!(matches_net_prefix("ftp://"));
    assert!(matches_net_prefix("http://"));
    assert!(matches_net_prefix("FTP://x"));
    assert!(matches_net_prefix("HtTp://x"));
    assert!(!matches_net_prefix("https://example.invalid/x.xml"));
    assert!(!matches_net_prefix("ftp:/"));
    assert!(!matches_net_prefix("http:/"));
    assert!(!matches_net_prefix("ftps://x"));
    assert!(!matches_net_prefix(""));
    assert!(!matches_net_prefix("nope.xml"));
}

#[test]
fn the_context_window_carets_just_past_the_gt() {
    // in-plain: the DOCTYPE is on line 2, the `>` is the 36th char of the
    // line, and input->cur sits JUST past it (NEXT consumed the `>`), so
    // col = 36 and the caret is 36 spaces + `^`.
    let s = "<?xml version=\"1.0\"?>\n<!DOCTYPE doc SYSTEM \"nope-ext.dtd\">\n<doc/>\n";
    assert_eq!(
        ctx(s),
        (
            "<!DOCTYPE doc SYSTEM \"nope-ext.dtd\">".to_string(),
            format!("{}^", " ".repeat(36))
        )
    );
}

#[test]
fn the_context_window_keeps_tabs_in_the_caret() {
    // in-tab: the caret line REPLACES the content's spaces but KEEPS tabs
    // (error.c:229-230). The tabs sit at columns 9, 13 and 20.
    let s = "<?xml version=\"1.0\"?>\n<!DOCTYPE\tdoc\tSYSTEM\t\"nope-ext.dtd\">\n<doc/>\n";
    let caret = format!(
        "{}\t{}\t{}\t{}^",
        " ".repeat(9),
        " ".repeat(3),
        " ".repeat(6),
        " ".repeat(15)
    );
    assert_eq!(
        ctx(s),
        (
            "<!DOCTYPE\tdoc\tSYSTEM\t\"nope-ext.dtd\">".to_string(),
            caret
        )
    );
}

#[test]
fn the_context_window_is_the_80_char_line_on_line_one() {
    // in-line1: no XML declaration, the DOCTYPE is on line 1; the backward
    // search hits the buffer start, so col = pos and the window is the line.
    let s = "<!DOCTYPE doc SYSTEM \"nope-ext.dtd\">\n<doc/>\n";
    assert_eq!(
        ctx(s),
        (
            "<!DOCTYPE doc SYSTEM \"nope-ext.dtd\">".to_string(),
            format!("{}^", " ".repeat(36))
        )
    );
}

#[test]
fn the_context_window_is_only_the_gt_line_when_multiline() {
    // in-multiline: the DOCTYPE spans three lines and the `>` is alone on
    // line 3, so the window is that line (the prefix line is `:3:`).
    let s = "<?xml version=\"1.0\"?>\n<!DOCTYPE doc\n  SYSTEM \"nope-ext.dtd\">\n<doc/>\n";
    // line 3 = `  SYSTEM "nope-ext.dtd">` (24 chars), `>` at column 23,
    // pos just past it → col = 24.
    assert_eq!(
        ctx(s),
        (
            "  SYSTEM \"nope-ext.dtd\">".to_string(),
            format!("{}^", " ".repeat(24))
        )
    );
}

#[test]
fn the_context_window_caps_at_80_chars_and_79_caret() {
    // in-long-line: the DOCTYPE line is 98 chars; the backward search stops
    // after 80, the forward copy caps at 80, and the caret caps at 79.
    let a = "a".repeat(70);
    let s = format!(
        "<?xml version=\"1.0\"?>\n<!DOCTYPE doc SYSTEM \"{}.dtd\">\n<doc/>\n",
        a
    );
    assert_eq!(
        ctx(&s),
        (format!("TEM \"{}.dtd\"", a), format!("{}^", " ".repeat(79)))
    );
}

/// The place of the DOCTYPE in the second line of `s`.
fn place(file: Option<&str>, s: &str) -> crate::parse::parser::DiagPlace {
    let chars: Vec<char> = s.chars().collect();
    let (source, caret) = parser_warning_context(&chars, doctype_pos(s));
    crate::parse::parser::DiagPlace {
        file: file.map(str::to_string),
        line: 2,
        column: 1,
        context: vec![source, caret],
    }
}

#[test]
fn dtd_warning_lines_local_is_warning_plus_context() {
    let s = "<?xml version=\"1.0\"?>\n<!DOCTYPE doc SYSTEM \"nope-ext.dtd\">\n<doc/>\n";
    let rows = dtd_warning_lines(place(Some("file:/doc.xml"), s), "file:/nope.dtd", false);
    assert_eq!(
        rows,
        vec![
            "file:/doc.xml:2: warning: failed to load external entity \"file:/nope.dtd\""
                .to_string(),
            "<!DOCTYPE doc SYSTEM \"nope-ext.dtd\">".to_string(),
            format!("{}^", " ".repeat(36)),
        ]
    );
}

#[test]
fn dtd_warning_lines_http_carries_the_http_row() {
    let s = "<?xml version=\"1.0\"?>\n<!DOCTYPE doc SYSTEM \"nope-ext.dtd\">\n<doc/>\n";
    let uri = "http://example.invalid/x.dtd";
    let rows = dtd_warning_lines(place(Some("file:/doc.xml"), s), uri, false);
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[0], "error : No such file or directory");
    assert_eq!(
        rows[1],
        format!("file:/doc.xml:2: warning: failed to load external entity \"{uri}\"")
    );
    assert_eq!(rows[2], "<!DOCTYPE doc SYSTEM \"nope-ext.dtd\">");
    assert_eq!(rows[3], format!("{}^", " ".repeat(36)));
}

#[test]
fn dtd_warning_lines_nonet_refusal_replaces_the_http_row() {
    let s = "<?xml version=\"1.0\"?>\n<!DOCTYPE doc SYSTEM \"nope-ext.dtd\">\n<doc/>\n";
    let uri = "http://example.invalid/x.dtd";
    let rows = dtd_warning_lines(place(Some("file:/doc.xml"), s), uri, true);
    assert_eq!(rows.len(), 4);
    assert_eq!(
        rows[0],
        format!("I/O error : Attempt to load network entity {uri}")
    );
}

#[test]
fn dtd_warning_lines_nonet_https_and_local_keep_the_plain_warning() {
    let s = "<?xml version=\"1.0\"?>\n<!DOCTYPE doc SYSTEM \"nope-ext.dtd\">\n<doc/>\n";
    // https does NOT match the 6/7-byte net prefixes → no refusal, and it is
    // not `http://` → no http row: the warning + context alone.
    let rows = dtd_warning_lines(
        place(Some("file:/doc.xml"), s),
        "https://example.invalid/x.dtd",
        true,
    );
    assert_eq!(rows.len(), 3);
    assert_eq!(
        rows[0],
        "file:/doc.xml:2: warning: failed to load external entity \"https://example.invalid/x.dtd\""
    );
    // a local path under NONET: still just the warning.
    let rows = dtd_warning_lines(place(Some("file:/doc.xml"), s), "file:/nope.dtd", true);
    assert_eq!(rows.len(), 3);
}

#[test]
fn dtd_warning_lines_without_a_file_uri_uses_entity_line() {
    let s = "<?xml version=\"1.0\"?>\n<!DOCTYPE doc SYSTEM \"nope-ext.dtd\">\n<doc/>\n";
    let rows = dtd_warning_lines(place(None, s), "nope.dtd", false);
    assert_eq!(rows.len(), 3);
    assert_eq!(
        rows[0],
        "Entity: line 2: warning: failed to load external entity \"nope.dtd\""
    );
}
