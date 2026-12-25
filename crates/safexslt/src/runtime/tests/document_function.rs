//! Tests: document function.

use super::*;

#[test]
fn element_missing_name_is_a_load_error() {
    // e3: @name absent → style->errors++ → the load fails.
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><xsl:element/></xsl:template>"#,
        "",
    );
    assert!(matches!(run(&xsl, "<doc/>"), Err(Error::Stylesheet(_))));
}

#[test]
fn element_invalid_static_name_is_a_load_error() {
    // e4-e7/e25: empty, a:b:c, :x, trailing ':', a space — invalid QNames.
    for name in ["", "a:b:c", ":x", "xml:", " "] {
        let xsl = sheet_ns(
            &format!(r#"<xsl:template match="/"><xsl:element name="{name}"/></xsl:template>"#),
            "",
        );
        assert!(
            matches!(run(&xsl, "<doc/>"), Err(Error::Stylesheet(_))),
            "name={name:?}"
        );
    }
}

#[test]
fn element_unbound_static_prefix_is_a_load_error() {
    // e12: a static prefixed name whose prefix is undeclared → load fails.
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><xsl:element name="p:foo"/></xsl:template>"#,
        "",
    );
    assert!(matches!(run(&xsl, "<doc/>"), Err(Error::Stylesheet(_))));
}

#[test]
fn func_body_empty_xsl_text_is_moved_at_load() {
    // functions.c:528 — `exsltFuncFunctionComp` runs
    // `xsltParseTemplateContent` on the definition ITSELF, BEFORE
    // `func->content = inst->children` (:538), so an empty `xsl:text` is
    // unlinked and the body is just the `func:result`. bug-178: un-moved,
    // the element survives into the body, the runtime dispatch has no
    // `xsl:text` arm and the call fails.
    let xsl = sheet_ns(
        r#"  <func:function name="f:t">
    <xsl:text/>
    <func:result select="'ok'"/>
</func:function>
  <xsl:template match="/"><o><xsl:value-of select="f:t()"/></o></xsl:template>"#,
        FUNC_F_NS,
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(text_of(&out), "ok");
}

#[test]
fn tokens_fragment_holds_one_token_element_per_string() {
    // strings.c:65-107 — a fresh fragment document, one <token> ELEMENT per
    // token (no namespace), its content the single text child; the DocId is
    // fresh and never reclaimed (like exsl_text_fragment).
    let xsl = sheet(r#"<xsl:template match="/"/> "#);
    let style = compile(&xsl);
    let input = src("<doc/>");
    let ctx = TransformContext::new(&style, &input).unwrap();
    let v = ctx.exsl_tokens_fragment(&["a".to_string(), "b".to_string()]);
    let Value::Nodes(refs) = v else {
        panic!("expected a node-set");
    };
    assert_eq!(refs.len(), 2);
    // The fragment document is the one just pushed; root is node 0.
    let doc_id = refs[0].doc;
    assert_ne!(doc_id, PRIMARY_DOC);
    let frags = ctx.fragments.borrow();
    let frag = &frags[frags.len() - 1];
    assert_eq!(frag.get(refs[0]).kind, NodeKind::Element);
    assert_eq!(frag.get(refs[0]).name, "token");
    let kids = frag.children(refs[0]);
    assert_eq!(kids.len(), 1);
    assert_eq!(frag.get(kids[0]).kind, NodeKind::Text);
    assert_eq!(frag.get(kids[0]).value.as_deref(), Some("a"));
    assert_eq!(frag.get(refs[1]).name, "token");
    assert_eq!(
        frag.get(frag.children(refs[1])[0]).value.as_deref(),
        Some("b")
    );
    // The tokens are children of the fragment's root, in order.
    let root_kids = frag.children(frag.root());
    assert_eq!(root_kids, vec![refs[0], refs[1]]);
}

#[test]
fn replace_answers_a_fragment_holding_one_text_node() {
    // strings.c:563-583 — `xsltCreateRVT` + `xmlNewTextLen` + `xmlAddChild`, handed back as
    // `xmlXPathNewNodeSet(text_node)`. Oracle: count = 1 and `self::text()` answers the string.
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out><xsl:copy-of select="str:replace('abc','b','X')"/><xsl:value-of select="count(str:replace('abc','b','X'))"/><xsl:value-of select="str:replace('abc','b','X')/self::text()"/></out></xsl:template>"#,
        STR,
    );
    assert_eq!(ser(&run(&xsl, "<doc/>").unwrap()), "<out>aXc1aXc</out>\n");
    // An empty result still holds ONE (empty) text node: count 1, length 0.
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out><xsl:value-of select="count(str:replace('','a','X'))"/><xsl:value-of select="string-length(str:replace('','a','X'))"/></out></xsl:template>"#,
        STR,
    );
    assert_eq!(text_of(&run(&xsl, "<doc/>").unwrap()), "10");
    // The text node is escaped by the serializer like any other text.
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out><xsl:copy-of select="str:replace('a&amp;b','&amp;','&lt;')"/></out></xsl:template>"#,
        STR,
    );
    assert_eq!(ser(&run(&xsl, "<doc/>").unwrap()), "<out>a&lt;b</out>\n");
}

// ------------------------------------------------------------------
// A NODESET whose nodes live in a FRAGMENT document through the
// engine. `exsl:node-set` hands back `Value::Nodes` (the rejection arms
// only reject `Value::Rtf`), so the axis-step basis (:12005), the filter
// (:13335), the union (:13045) and the apply-templates/for-each selects
// (transform.c:4899/:5476) all ACCEPT it — and every walk must dispatch
// through the owning tree, not the input arena.
// Oracle-locked by own/text-key, own/frag-walks,
// own/frag-mixed, own/exsl and own/frag-copy.
// ------------------------------------------------------------------

#[test]
fn a_fragment_node_set_walks_an_axis_step() {
    // The basis arm takes Value::Nodes (eval.rs:1053) — an RTF is rejected,
    // a node-set of fragment refs is not. `//b` and `/*` from the fragment's
    // container read the fragment's OWN tree.
    let xsl = sheet_ns(
        r#"  <xsl:variable name="t"><a><b/></a></xsl:variable>
  <xsl:template match="/"><out><xsl:value-of select="count(exsl:node-set($t)//b)"/><xsl:value-of select="count(exsl:node-set($t)/*)"/><xsl:value-of select="count(exsl:node-set($t)/descendant-or-self::node())"/></out></xsl:template>"#,
        EXSL,
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(
        ser(&out),
        "<out xmlns:exsl=\"http://exslt.org/common\">113</out>\n"
    );
}

#[test]
fn a_fragment_node_set_walks_a_filter() {
    // eval.rs:1105 — the filter's CHECK_TYPE0(XPATH_NODESET) accepts the
    // retyped fragment; the positional predicate ranks inside the fragment.
    let xsl = sheet_ns(
        r#"  <xsl:variable name="t"><a key="k1">F1</a><a key="k2">F2</a></xsl:variable>
  <xsl:template match="/"><out><xsl:value-of select="count(exsl:node-set($t)/*[1])"/><xsl:value-of select="count(exsl:node-set($t)/*[2])"/><xsl:value-of select="count(exsl:node-set($t)/*[3])"/><xsl:value-of select="exsl:node-set($t)/*[2]/text()"/></out></xsl:template>"#,
        EXSL,
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(
        ser(&out),
        "<out xmlns:exsl=\"http://exslt.org/common\">110F2</out>\n"
    );
}

#[test]
fn a_fragment_node_set_unions_with_the_input_node_set() {
    // eval.rs:1072 — both operands are plain node-sets, so a fragment
    // operand is accepted; the merge dedups by NodeRef (doc included).
    let xsl = sheet_ns(
        r#"  <xsl:variable name="t"><a key="k1">F</a></xsl:variable>
  <xsl:template match="/"><out><xsl:value-of select="count(exsl:node-set($t)/* | //a)"/><xsl:value-of select="count(exsl:node-set($t)/* | exsl:node-set($t)/*)"/><xsl:value-of select="count(exsl:node-set($t) | //a)"/></out></xsl:template>"#,
        EXSL,
    );
    let out = run(&xsl, "<doc><a key=\"k2\">I</a></doc>").unwrap();
    assert_eq!(
        ser(&out),
        "<out xmlns:exsl=\"http://exslt.org/common\">212</out>\n"
    );
}

#[test]
fn apply_templates_select_accepts_a_fragment_node_set() {
    // transform.c:4899 — the select must be a plain node-set; the fragment's
    // element matches through its OWN tree.
    let xsl = sheet_ns(
        r#"  <xsl:variable name="t"><a key="k1">FV</a></xsl:variable>
  <xsl:template match="/"><out><xsl:apply-templates select="exsl:node-set($t)/*"/></out></xsl:template>
  <xsl:template match="a">M:<xsl:value-of select="@key"/>:<xsl:value-of select="text()"/></xsl:template>"#,
        EXSL,
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(
        ser(&out),
        "<out xmlns:exsl=\"http://exslt.org/common\">M:k1:FV</out>\n"
    );
}

#[test]
fn a_key_whose_context_node_is_the_text_child_fragment() {
    // The case: common.c:38-51 wraps a STRING in a fragment
    // whose ONE node is a TEXT child, and `key()` resolves the document from
    // the CONTEXT NODE's doc (functions.c:522-531) — so the key table is
    // built against the FRAGMENT, which holds no keyed element.
    let xsl = sheet_ns(
        r#"  <xsl:key name="k" match="*" use="@key"/>
  <xsl:variable name="s" select="'fred'"/>
  <xsl:template match="/"><out><xsl:for-each select="exsl:node-set($s)"><r><xsl:value-of select="count(key('k','k1'))"/></r><r2><xsl:value-of select="."/></r2><r3><xsl:value-of select="name()"/></r3></xsl:for-each></out></xsl:template>"#,
        EXSL,
    );
    let out = run(&xsl, "<doc><a key=\"k1\">I</a></doc>").unwrap();
    assert_eq!(
        ser(&out),
        "<out xmlns:exsl=\"http://exslt.org/common\"><r>0</r><r2>fred</r2><r3/></out>\n"
    );
}

#[test]
fn xsl_text_with_element_child_fails_the_load() {
    // xslt.c:4965-4980 — probed: COMPILE-FAIL ("xslt:text content problem").
    let xsl = sheet(r#"  <xsl:template match="/"><xsl:text><foo/></xsl:text></xsl:template>"#);
    let doc = parse(xsl.as_bytes()).unwrap();
    assert!(matches!(
        Stylesheet::compile(doc),
        Err(Error::Stylesheet(_))
    ));
}

#[test]
fn noenc_of_reads_input_and_fragment_nodes() {
    // The C reads cur->name == xmlStringTextNoenc off the node itself
    // (transform.c:1082/1111); the Rust mirror dispatches on node.doc.
    // Parsed input text is NEVER marked; a fragment text
    // can be (an RTF body built with DOE — reachable as a context node
    // once copy-of / exsl:node-set exist).
    let xsl = sheet(r#"<xsl:template match="/"/> "#);
    let style = compile(&xsl);
    let input = src("<doc><a>plain</a></doc>");
    let ctx = TransformContext::new(&style, &input).unwrap();
    let a = input.children(input.root())[0]; // <a>, node 2
    let t = input.children(a)[0]; // text "plain", node 3
    assert!(!ctx.noenc_of(t));
    let mut frag = Document::with_doc(1);
    let foo = frag.new_element(frag.root(), "foo"); // node 2
    frag.push_text(foo, "plain"); // node 3, unmarked
    let m = frag.push_text_marked(foo, "<&>", true); // node 4, marked
    assert_eq!(m.node, 4);
    ctx.fragments.borrow_mut().push(frag);
    assert!(!ctx.noenc_of(NodeRef::new(1, 3)));
    assert!(ctx.noenc_of(m));
}

// --- Result tree fragments for local variables/params ---------

#[test]
fn fragment_value_string_of_text_content() {
    // xsltEvalVariable :945-997 — the body runs into a fragment; the
    // value is the node-set holding its container root, whose string-value
    // is the text content.
    let xsl = sheet(
        r#"<xsl:template match="/"><xsl:variable name="v">hi</xsl:variable><xsl:value-of select="$v"/></xsl:template>"#,
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(text_of(&out), "hi");
}

#[test]
fn fragment_value_string_of_element_content() {
    // String-value of the fragment root = its text descendants.
    let xsl = sheet(
        r#"<xsl:template match="/"><xsl:variable name="v"><a>one</a><b>two</b></xsl:variable><xsl:value-of select="$v"/></xsl:template>"#,
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(text_of(&out), "onetwo");
}

#[test]
fn fragment_number_and_boolean_values() {
    // Number cast: "42" → 42, div 2 → 21.
    let xsl = sheet(
        r#"<xsl:template match="/"><xsl:variable name="v">42</xsl:variable><xsl:value-of select="$v div 2"/></xsl:template>"#,
    );
    assert_eq!(text_of(&run(&xsl, "<doc/>").unwrap()), "21");
    // Boolean cast: a non-empty node-set is true.
    let xsl = sheet(
        r#"<xsl:template match="/"><xsl:variable name="v">x</xsl:variable><xsl:value-of select="boolean($v)"/></xsl:template>"#,
    );
    assert_eq!(text_of(&run(&xsl, "<doc/>").unwrap()), "true");
    // Node-set comparison: the fragment's string-value is 'hi'.
    let xsl = sheet(
        r#"<xsl:template match="/"><xsl:variable name="v">hi</xsl:variable><xsl:value-of select="$v = 'hi'"/></xsl:template>"#,
    );
    assert_eq!(text_of(&run(&xsl, "<doc/>").unwrap()), "true");
}

#[test]
fn fragment_referenced_by_a_later_variable() {
    // The second variable's select evaluates over the TreeSet — the $v
    // reference resolves into the fragment.
    let xsl = sheet(
        r#"<xsl:template match="/"><xsl:variable name="v">hi</xsl:variable><xsl:variable name="w" select="concat($v, '!')"/><xsl:value-of select="$w"/></xsl:template>"#,
    );
    assert_eq!(text_of(&run(&xsl, "<doc/>").unwrap()), "hi!");
}

#[test]
fn fragment_body_with_apply_templates_copies_into_the_fragment() {
    // The body runs with output = the fragment (variables.c:980-981):
    // the default rules copy the selected text INTO the fragment.
    let xsl = sheet(
        r#"<xsl:template match="/"><xsl:variable name="v"><xsl:apply-templates select="doc/a"/></xsl:variable><xsl:value-of select="$v"/></xsl:template>"#,
    );
    let out = run(&xsl, "<doc><a>inner</a></doc>").unwrap();
    assert_eq!(text_of(&out), "inner");
}

#[test]
fn fragment_with_literal_result_element_has_the_copied_tree() {
    // Structural check: the fragment held the copied
    // element + text while the variable was in scope (the value_of output
    // proves it); after the template exits, the owning variable's fragment
    // is RECLAIMED — the slot is reset (content memory freed, DocId kept,
    // stable indexes) and cached for reuse (xsltReleaseRVT, cap 40).
    let xsl = sheet(
        r#"<xsl:template match="/"><xsl:variable name="v"><a>text</a></xsl:variable><xsl:value-of select="$v"/></xsl:template>"#,
    );
    let style = compile(&xsl);
    let doc = src("<doc/>");
    let ctx = TransformContext::new(&style, &doc).unwrap();
    ctx.run().unwrap();
    assert_eq!(text_of(&ctx.output.borrow()), "text");
    let frags = ctx.fragments.borrow();
    assert_eq!(frags.len(), 1);
    assert_eq!(frags[0].doc_id(), 1);
    // Reset: only the root + the hidden xml ns node remain.
    assert_eq!(frags[0].nodes.len(), 2);
    drop(frags);
    assert_eq!(*ctx.frag_free.borrow(), vec![1]);
}

// --- Fragment reclamation ------------------------------------

#[test]
fn reclaimed_fragment_slots_are_reused_by_later_variables() {
    // xsltCreateRVT pops the reuse cache (variables.c:79-91): two sequential
    // template applications, each with an RTF variable → the SECOND reuses
    // slot 1 (the first was reclaimed at its template's exit).
    let xsl = sheet(
        r#"<xsl:template match="/"><xsl:apply-templates select="doc/a"/></xsl:template>
<xsl:template match="a"><xsl:variable name="v"><xsl:value-of select="."/></xsl:variable><xsl:value-of select="$v"/></xsl:template>"#,
    );
    let style = compile(&xsl);
    let doc = src("<doc><a>x</a><a>y</a></doc>");
    let ctx = TransformContext::new(&style, &doc).unwrap();
    ctx.run().unwrap();
    assert_eq!(text_of(&ctx.output.borrow()), "xy");
    // One slot total — reused, not grown; the second application's own
    // reclaim parks the slot back in the cache.
    assert_eq!(ctx.fragments.borrow().len(), 1);
    assert_eq!(ctx.fragments.borrow()[0].nodes.len(), 2); // reset
    assert_eq!(*ctx.frag_free.borrow(), vec![1]);
    assert_eq!(ctx.next_doc_id.get(), 2);
}

#[test]
fn a_select_variable_does_not_own_another_variables_fragment() {
    // Ownership is the CREATION path (variables.c:971 — only the no-select
    // branch attaches variable->fragment), never the value's shape: $w's
    // select "$v" copies the RTF value, but only $v's pop reclaims —
    // exactly ONCE. A value-shape rule would reclaim the slot twice and
    // park the same id twice in the cache (two later fragments would
    // collide on one slot).
    let xsl = sheet(
        r#"<xsl:template match="/"><xsl:variable name="v">hi</xsl:variable><xsl:variable name="w" select="$v"/><xsl:value-of select="$w"/></xsl:template>"#,
    );
    let style = compile(&xsl);
    let doc = src("<doc/>");
    let ctx = TransformContext::new(&style, &doc).unwrap();
    ctx.run().unwrap();
    assert_eq!(text_of(&ctx.output.borrow()), "hi");
    assert_eq!(*ctx.frag_free.borrow(), vec![1]); // ONE entry, not [1, 1]
    assert_eq!(ctx.fragments.borrow()[0].nodes.len(), 2); // reset once
}

#[test]
fn global_rtf_fragments_are_never_reclaimed() {
    // libxslt marks a global's RVTs persistent (xsltFlagRVTs →
    // XSLT_RVT_GLOBAL, variables.c:1181; xsltRegisterPersistRVT :1208) —
    // they live for the whole transform. The global path drops the DocId,
    // so no stack element ever owns them.
    let xsl = sheet(
        r#"<xsl:variable name="v"><a>text</a></xsl:variable>
<xsl:template match="/"/>
"#,
    );
    let style = compile(&xsl);
    let doc = src("<doc/>");
    let ctx = TransformContext::new(&style, &doc).unwrap();
    ctx.run().unwrap();
    let frags = ctx.fragments.borrow();
    assert_eq!(frags.len(), 1);
    // NOT reset — the copied tree is still there (root + xml ns + <a> + text).
    assert_eq!(frags[0].nodes.len(), 4);
    drop(frags);
    assert!(ctx.frag_free.borrow().is_empty());
}

#[test]
fn with_param_fragment_is_reclaimed_after_the_call() {
    // xsl:with-param CONTENT rides the shared xsltEvalVariable path
    // (variables.c:1818/1988 → :971); the caller's list entry owns the
    // fragment and frees it when the instruction completes
    // (transform.c:4805-4806 xsltFreeStackElemList). The callee's
    // leading-param substitution pushes a CLONE that owns nothing.
    let xsl = sheet(
        r#"<xsl:template match="/"><xsl:call-template name="t"><xsl:with-param name="p"><b>para</b></xsl:with-param></xsl:call-template></xsl:template>
<xsl:template name="t"><xsl:param name="p"/><xsl:value-of select="$p"/></xsl:template>"#,
    );
    let style = compile(&xsl);
    let doc = src("<doc/>");
    let ctx = TransformContext::new(&style, &doc).unwrap();
    ctx.run().unwrap();
    assert_eq!(text_of(&ctx.output.borrow()), "para");
    assert_eq!(*ctx.frag_free.borrow(), vec![1]);
    assert_eq!(ctx.fragments.borrow()[0].nodes.len(), 2); // reset
}

// --- Result tree fragments for GLOBAL variables/params --------

#[test]
fn global_rtf_variable_has_the_fragment_value() {
    // xsltEvalGlobalVariable :1191-1247 — no @select and content: the body
    // runs into a fragment at transform start, and $v casts like a node-set.
    let xsl = sheet(
        r#"<xsl:variable name="v">hi</xsl:variable>
<xsl:template match="/"><xsl:value-of select="$v"/></xsl:template>"#,
    );
    assert_eq!(text_of(&run(&xsl, "<doc/>").unwrap()), "hi");
}

#[test]
fn global_rtf_param_has_the_fragment_value() {
    // A top-level xsl:param with content takes the same path (:1201-1229).
    let xsl = sheet(
        r#"<xsl:param name="p">para</xsl:param>
<xsl:template match="/"><xsl:value-of select="$p"/></xsl:template>"#,
    );
    assert_eq!(text_of(&run(&xsl, "<doc/>").unwrap()), "para");
}

#[test]
fn global_rtf_registers_its_fragment_document() {
    // Structural check: the global's fragment is owned by the context with
    // a sequential DocId from 1 and holds the copied tree.
    let xsl = sheet(
        r#"<xsl:variable name="v"><a>text</a></xsl:variable>
<xsl:template match="/"/>
"#,
    );
    let style = compile(&xsl);
    let doc = src("<doc/>");
    let ctx = TransformContext::new(&style, &doc).unwrap();
    ctx.run().unwrap();
    let frags = ctx.fragments.borrow();
    assert_eq!(frags.len(), 1);
    assert_eq!(frags[0].doc_id(), 1);
    let frag = &frags[0];
    let root = frag.root();
    let kids = frag.children(root);
    assert_eq!(kids.len(), 1);
    assert_eq!(frag.get(kids[0]).name, "a");
    assert_eq!(frag.string_value(root), "text");
}

#[test]
fn fragment_pushed_mid_evaluation_resolves_through_the_live_view() {
    // Fragment storage is a `RefCell` and registry
    // access is closure-based, so a fragment PUSHED WHILE a `TreeSet`
    // view is live is immediately resolvable through it — the capability
    // the on-demand RTF path needs. Library-
    // only proof; no behaviour change yet.
    let xsl = sheet(r#"<xsl:template match="/"/> "#);
    let style = compile(&xsl);
    let doc = src("<doc/>");
    let ctx = TransformContext::new(&style, &doc).unwrap();
    // The view is built over the (initially empty) fragment storage.
    let registry = FragmentRegistry {
        frags: &ctx.fragments,
    };
    let view = TreeSet::new(ctx.input, &registry);
    // Push a fragment mid-eval — exactly what eval_rtf does (DocIds sequential from 1, owned by the
    // context).
    let mut frag = Document::with_doc(1);
    let root = frag.root();
    let a = frag.new_element(root, "a");
    frag.push_text(a, "text");
    ctx.fragments.borrow_mut().push(frag);
    // Resolve the new fragment THROUGH the already-live view: direct tree
    // access dispatches to the registry's scoped borrow.
    let frag_root = NodeRef::new(1, 0);
    assert_eq!(view.kind(frag_root), Kind::Root);
    let kids = view.children(frag_root);
    assert_eq!(kids.len(), 1);
    assert_eq!(view.name(kids[0]), "a");
    assert_eq!(view.string_value(frag_root), "text");
    // A full XPath evaluation over the fragment resolves the same way
    // (the ROOT op dispatches through root_of, every step through pick).
    let eval = Evaluator::new(&view, &ctx.prefixes);
    let expr = parser::parse("//a").unwrap();
    assert_eq!(
        eval.eval(&expr, &Context::top(frag_root)).unwrap(),
        Value::Nodes(vec![kids[0]])
    );
    // The primary tree still resolves unchanged (no routing to the
    // registry for PRIMARY_DOC refs).
    assert_eq!(view.string_value(ctx.input.root()), "");
}

#[test]
fn instructions_in_a_global_body_are_compiled_at_load() {
    // variables.c:2090/2152 runs xsltParseTemplateContent over the global
    // content, so a bad select inside an RTF body rejects the load — the
    // same rejection a template body gets.
    let xsl = sheet(
        r#"<xsl:variable name="v"><xsl:value-of select="1+"/></xsl:variable>
<xsl:template match="/"/>
"#,
    );
    assert!(matches!(
        TransformContext::new(&compile(&xsl), &src("<doc/>")),
        Err(Error::Stylesheet(_))
    ));
}

#[test]
fn fragment_nodes_match_templates_through_their_own_tree() {
    // get_template walks the candidate's OWNING tree —
    // the runtime hands it a TreeSet view over the input + fragments, so a
    // fragment node (exsl:node-set) matches against its own document
    // instead of indexing the input arena at the wrong node. The input
    // `<doc/>` holds nodes 0-2; the fragment's nodes 3-4 do not exist there
    // at all — an input-arena index would read "doc" or panic.
    let xsl = sheet(
        r#"  <xsl:template match="foo[text()='F']">F</xsl:template>
  <xsl:template match="p:foo">P</xsl:template>"#,
    );
    let style = compile(&xsl);
    let input = src("<doc/>");
    let mut frag = Document::with_doc(1);
    let p = frag.add_namespace(frag.root(), "p", "urn:p");
    let foo = frag.new_element(frag.root(), "foo");
    frag.push_text(foo, "F");
    let pfoo = frag.new_element(frag.root(), "foo");
    frag.set_namespace(pfoo, Some(p));
    let bar = frag.new_element(frag.root(), "bar");
    let registry = FragmentRegistry {
        frags: &RefCell::new(vec![frag]),
    };
    let view = TreeSet::new(&input, &registry);
    // The predicate path reads the FRAGMENT's text: foo[text()='F']
    // matches (the input's node 2 "doc" has no text — it would not).
    let chain: [&TemplateRegistry; 1] = [&style.registry];
    let idx = get_template(&chain, &view, foo, None, None, 1, 1).unwrap();
    assert_eq!(idx, Some((0, 0)));
    // The namespace path reads the FRAGMENT's binding + href: p:foo
    // matches the namespaced template (node 3 is out of the input's range).
    let idx2 = get_template(&chain, &view, pfoo, None, None, 1, 1).unwrap();
    assert_eq!(idx2, Some((0, 1)));
    // A fragment element nothing matches.
    let idx3 = get_template(&chain, &view, bar, None, None, 1, 1).unwrap();
    assert_eq!(idx3, None);
}

#[test]
fn xptr_over_empty_fragment_raises_at_offset_zero() {
    // `xmlXPathParseName` fails on an EMPTY string -> XPATH_EXPR_ERROR at
    // offset 0 of an EMPTY base, so `int1 < strlen(str1)` is FALSE and the
    // dump block does not fire (probe1 c03: one bare `XPath error :` line).
    let doc = src("<root><a/></root>");
    let (_, raises, _) = xptr_over(&doc, "");
    assert_eq!(raises.len(), 1);
    assert!(raises[0].xpath);
    assert_eq!(raises[0].base, "");
    assert_eq!(raises[0].pos, 0);
    assert_eq!(raises[0].lines(), vec!["XPath error : Invalid expression"]);
}

#[test]
fn xpointer_xmlns_registers_prefixes_for_later_parts() {
    // the `xmlns()` scheme grows the
    // XPointer context's prefix table, and a LATER `xpointer()` body sees
    // the prefix — while a fresh fragment starts from an EMPTY table
    // (functions.c:154's `xmlXPathNewContext(doc)`).
    let xsl = sheet(r#"<xsl:template match="/"/>"#);
    let style = compile(&xsl);
    let input = src("<page/>");
    let ctx = TransformContext::new(&style, &input).unwrap();
    // A namespaced fragment: <t:test xmlns:t="urn:t"><t:p>one</t:p></t:test>
    let mut frag = Document::with_doc(1);
    let t = frag.add_namespace(frag.root(), "t", "urn:t");
    let test = frag.new_element(frag.root(), "test");
    frag.set_namespace(test, Some(t));
    let p = frag.new_element(test, "p");
    frag.set_namespace(p, Some(t));
    frag.push_text(p, "one");
    ctx.fragments.borrow_mut().push(frag);

    // Without the registration the prefix is undefined → EMPTY.
    assert!(ctx.eval_xpointer(1, "xpointer(//t:p)").is_empty());
    // With it, the body matches.
    assert_eq!(
        ctx.eval_xpointer(1, "xmlns(t=urn:t)xpointer(//t:p)").len(),
        1
    );
    // The registration does NOT leak into the next fragment: a fresh
    // context per `document()` call.
    assert!(ctx.eval_xpointer(1, "xpointer(//t:p)").is_empty());
    // A re-registration overwrites (xmlHashUpdateEntry, probe8 E10).
    assert_eq!(
        ctx.eval_xpointer(1, "xmlns(t=urn:a)xmlns(t=urn:t)xpointer(//t:p)")
            .len(),
        1
    );
    // A malformed body is a HARD stop: the later part never runs.
    assert!(ctx.eval_xpointer(1, "xmlns(t)xpointer(//t:p)").is_empty());
}

#[test]
fn xpointer_fragment_over_the_input_document_node() {
    // `document(<the input's own URI>)` answers PRIMARY_DOC — `doc_cache` is seeded with the
    // input's URL (transform.c:689 registers it in `ctxt->docList`), so `xsltLoadDocument` reuses
    // the INPUT tree instead of re-parsing it. The fragment must then be evaluated over
    // `self.input`, the one tree that lives OUTSIDE `fragments`. Before the dispatch `(0 - 1)`
    // wrapped to `usize::MAX`, the slot lookup missed and the fragment answered EMPTY where the
    // judge selects.
    let xsl = sheet(r#"<xsl:template match="/"/>"#);
    let style = compile(&xsl);
    let input = src(r#"<root><a n="1">ATXT</a><b/></root>"#);
    let ctx = TransformContext::new(&style, &input).unwrap();

    // An absolute path from the document node, with the context node pinned
    // to the document node (proximity 1, size 1).
    assert_eq!(ctx.eval_xpointer(PRIMARY_DOC, "xpointer(/root/a)").len(), 1);
    assert_eq!(
        ctx.eval_xpointer(PRIMARY_DOC, "xpointer(/root/a/@n)").len(),
        1
    );
    assert_eq!(
        ctx.eval_xpointer(PRIMARY_DOC, "xpointer(/root/a/text())")
            .len(),
        1
    );
    assert_eq!(ctx.eval_xpointer(PRIMARY_DOC, "xpointer(/root/*)").len(), 2);
    assert_eq!(ctx.eval_xpointer(PRIMARY_DOC, "xpointer(//a)").len(), 1);
    assert_eq!(
        ctx.eval_xpointer(PRIMARY_DOC, "xpointer(/root/@n)").len(),
        0
    );
    // The selected handles carry the INPUT's DocId, so a following step or
    // `copy-of` resolves them through `TreeSet`'s primary dispatch.
    let sel = ctx.eval_xpointer(PRIMARY_DOC, "xpointer(/root/a/@n)");
    assert_eq!(sel[0].doc, PRIMARY_DOC);
    assert_eq!(input.string_value(sel[0]), "1");

    // The guard for a NON-primary id is intact: an unregistered fragment
    // slot still answers EMPTY rather than panicking.
    assert!(ctx.eval_xpointer(99, "xpointer(/root/a)").is_empty());
    // A fragment document (id 1) is still reached through `fragments`.
    let mut frag = Document::with_doc(1);
    let a = frag.new_element(frag.root(), "a");
    frag.set_attribute(a, "n", "2");
    ctx.fragments.borrow_mut().push(frag);
    assert_eq!(ctx.eval_xpointer(1, "xpointer(/a/@n)").len(), 1);
}

#[test]
fn default_rules_walk_fragment_nodes_own_tree() {
    // The built-in rules read the node's OWN tree — the
    // C reads node->type/content/children off the node itself
    // (transform.c:1896). No template matches foo/text/b, so the default
    // rules run: foo's text is copied, b is not copied but its text child
    // IS processed → "textelem".
    let xsl = sheet(r#"  <xsl:template match="bar"/>"#);
    let style = compile(&xsl);
    let input = src("<doc/>");
    let ctx = frag_ctx(&style, &input);
    let foo = NodeRef::new(1, 3);
    ctx.process_one_node(foo, &Default::default()).unwrap();
    assert_eq!(text_of(&ctx.output.borrow()), "textelem");
}

#[test]
fn apply_templates_no_select_lists_fragment_children() {
    // The no-select path lists `node->children` of the
    // node's OWN tree (transform.c:4964). Without dispatch it would list
    // the INPUT's root children (the `<doc/>` element, which has no
    // children) and copy nothing. The fragment root's children are `<x/>`
    // (no children → nothing) and `<foo>` (→ "textelem").
    let xsl = sheet(r#"  <xsl:template match="/"><xsl:apply-templates/></xsl:template>"#);
    let style = compile(&xsl);
    let input = src("<doc/>");
    let ctx = frag_ctx(&style, &input);
    let inst = *ctx.instructions.keys().next().unwrap();
    ctx.apply_templates(NodeRef::new(1, 0), inst).unwrap();
    assert_eq!(text_of(&ctx.output.borrow()), "textelem");
}

#[test]
fn template_applies_to_fragment_nodes_end_to_end() {
    // The full path — lookup (b2e-2a) + template
    // application + the guard removal — processes a fragment node against
    // its OWN tree: the exsl:node-set scenario. The fragment `foo`
    // (node 3, out of the input's range) matches `match="foo"` and its
    // body's text lands in the result.
    let xsl = sheet(r#"  <xsl:template match="foo">MATCHED</xsl:template>"#);
    let style = compile(&xsl);
    let input = src("<doc/>");
    let ctx = frag_ctx(&style, &input);
    let foo = NodeRef::new(1, 3);
    ctx.process_one_node(foo, &Default::default()).unwrap();
    assert_eq!(text_of(&ctx.output.borrow()), "MATCHED");
}

#[test]
fn copy_of_an_rtf_variable_copies_the_fragment() {
    // :4470-4477 — XPATH_XSLT_TREE copies the fragment root's children. A
    // global RTF body's LRE carries no inherited declarations.
    let xsl = sheet(
        r#"  <xsl:variable name="v"><frag>inner</frag></xsl:variable>
  <xsl:template match="/"><xsl:copy-of select="$v"/></xsl:template>"#,
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<frag>inner</frag>\n");
}

#[test]
fn copy_of_a_marked_fragment_text_stays_raw() {
    // :1650-1651 — the DOE marker carries over through copy-of. An RTF
    // body's xsl:text with DOE="yes" is marked (xmlStringTextNoenc);
    // copy-of of the fragment keeps it RAW, unlike the scalar
    // branch which always escapes (:4494).
    let xsl = sheet(
        r#"  <xsl:variable name="v"><xsl:text disable-output-escaping="yes">&lt;raw&gt;</xsl:text></xsl:variable>
  <xsl:template match="/"><xsl:copy-of select="$v"/></xsl:template>"#,
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<raw>\n");
}

#[test]
fn copy_of_without_select_is_a_load_error() {
    // preproc.c:1182-1186 — @select absent → "select is missing" →
    // style->errors++ → the load fails. Our engine compiles the
    // instructions at TransformContext::new, so the error surfaces when the
    // engine starts (apply_stylesheet), not at Stylesheet::compile.
    let xsl = sheet(r#"  <xsl:template match="/"><xsl:copy-of/></xsl:template>"#);
    assert!(run(&xsl, "<doc/>").is_err());
}

#[test]
fn copy_of_with_a_bad_select_is_a_load_error() {
    // preproc.c:1188-1194 — a bad expression → style->errors++.
    let xsl = sheet(r#"  <xsl:template match="/"><xsl:copy-of select="[[["/></xsl:template>"#);
    assert!(run(&xsl, "<doc/>").is_err());
}

#[test]
fn for_each_missing_select_is_rejected_at_load() {
    // preproc.c:1784-1787 — @select is mandatory → style->errors++.
    let xsl = sheet(r#"  <xsl:template match="/"><xsl:for-each>x</xsl:for-each></xsl:template>"#);
    assert!(matches!(
        TransformContext::new(&compile(&xsl), &src("<doc/>")),
        Err(Error::Stylesheet(_))
    ));
}

#[test]
fn if_missing_test_is_rejected_at_load() {
    // preproc.c:1691-1696 — @test is mandatory.
    let xsl = sheet(r#"  <xsl:template match="/"><xsl:if>x</xsl:if></xsl:template>"#);
    assert!(matches!(
        TransformContext::new(&compile(&xsl), &src("<doc/>")),
        Err(Error::Stylesheet(_))
    ));
}

#[test]
fn when_missing_test_is_rejected_at_load() {
    // preproc.c:1737-1742 — @test is mandatory, wherever the when sits.
    let xsl = sheet(
        r#"  <xsl:template match="/"><xsl:choose><xsl:when>x</xsl:when></xsl:choose></xsl:template>"#,
    );
    assert!(matches!(
        TransformContext::new(&compile(&xsl), &src("<doc/>")),
        Err(Error::Stylesheet(_))
    ));
}

#[test]
fn attribute_unbound_static_prefix_is_a_load_error() {
    // probe 04 — preproc.c:1073-1079, style->errors++.
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><r><xsl:attribute name="q:a">v</xsl:attribute></r></xsl:template>"#,
        "",
    );
    assert!(matches!(run(&xsl, "<doc/>"), Err(Error::Stylesheet(_))));
}

#[test]
fn attribute_static_xmlns_name_is_a_load_error() {
    // probe 11 — preproc.c:1043-1046.
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><r><xsl:attribute name="xmlns">v</xsl:attribute></r></xsl:template>"#,
        "",
    );
    assert!(matches!(run(&xsl, "<doc/>"), Err(Error::Stylesheet(_))));
}

#[test]
fn attribute_missing_name_is_a_load_error() {
    // probe 25 — preproc.c:1021-1026.
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><r><xsl:attribute>v</xsl:attribute></r></xsl:template>"#,
        "",
    );
    assert!(matches!(run(&xsl, "<doc/>"), Err(Error::Stylesheet(_))));
}

#[test]
fn attribute_invalid_static_qname_is_a_load_error() {
    // probes 26/31/32 — "a:b:c", ":a" and "p:" are all invalid QNames.
    for bad in ["a:b:c", ":a", "p:"] {
        let xsl = sheet_ns(
            &format!(
                r#"<xsl:template match="/"><r><xsl:attribute name="{bad}">v</xsl:attribute></r></xsl:template>"#
            ),
            "",
        );
        assert!(
            matches!(run(&xsl, "<doc/>"), Err(Error::Stylesheet(_))),
            "name='{bad}' must be a load error"
        );
    }
}

#[test]
fn stray_otherwise_rejects_the_load() {
    // preproc.c:2280-2283 + xsltCheckParentElement (:164-205): an
    // xsl:otherwise whose DIRECT parent is not xsl:choose → "element
    // otherwise is not allowed within that context" → style->errors++ →
    // the load fails.
    let xsl = sheet(r#"  <xsl:template match="/"><xsl:otherwise>x</xsl:otherwise></xsl:template>"#);
    assert!(matches!(
        TransformContext::new(&compile(&xsl), &src("<doc/>")),
        Err(Error::Stylesheet(_))
    ));
    // conditionalerr12's exact shape: otherwise inside xsl:for-each.
    let xsl2 = sheet(
        r#"  <xsl:template match="/doc"><out><xsl:for-each select="person"><xsl:otherwise>m</xsl:otherwise><xsl:value-of select="name"/></xsl:for-each></out></xsl:template>"#,
    );
    assert!(matches!(
        TransformContext::new(
            &compile(&xsl2),
            &src("<doc><person><name>J</name></person></doc>")
        ),
        Err(Error::Stylesheet(_))
    ));
    // The check is on the DIRECT parent: an otherwise nested in xsl:if is
    // rejected even though the body otherwise sits in a template.
    let xsl3 = sheet(
        r#"  <xsl:template match="/"><xsl:if test="true()"><xsl:otherwise>x</xsl:otherwise></xsl:if></xsl:template>"#,
    );
    assert!(matches!(
        TransformContext::new(&compile(&xsl3), &src("<doc/>")),
        Err(Error::Stylesheet(_))
    ));
}

#[test]
fn number_empty_count_fails_the_load() {
    // count="" → xsltCompilePattern error → the load fails (pattern.c:1971;
    // probe empty-count). The number data compiles in TransformContext::new.
    let xsl = sheet(r#"<xsl:template match="/"><r><xsl:number count=""/></r></xsl:template>"#);
    let style = compile(&xsl);
    let doc = src("<r/>");
    assert!(matches!(
        TransformContext::new(&style, &doc),
        Err(Error::Stylesheet(_))
    ));
}

#[test]
fn key_after_a_document_switch_reads_the_loaded_document() {
    // functions.c:490-546 — the tables come from `xpctxt->node->doc`, so
    // inside `document('bib.xml')` the key answers bib.xml's entry, while
    // the very next read (no switch) still answers the INPUT's.
    let dir = doc_scratch(
        "m225b-doc-switch",
        &[("bib.xml", BIB_XML), ("style.xsl", "")],
    );
    let xsl = sheet(
        r#"<xsl:key name="k" match="entry" use="@n"/>
  <xsl:template match="/r"><o><xsl:for-each select="document('bib.xml')"><v><xsl:value-of select="key('k','1')"/></v></xsl:for-each><w><xsl:value-of select="key('k','1')"/></w></o></xsl:template>"#,
    );
    std::fs::write(dir.join("style.xsl"), xsl).unwrap();
    let out = run_attr_scratch(&dir, "<r><entry n='1'>inp</entry></r>").unwrap();
    assert_eq!(text_of(&out), "bibinp");
}

#[test]
fn two_loaded_documents_keep_separate_tables() {
    // keys.c:465/741 — `idoc->keys` hangs off the document info, so a second
    // `document()` gets its OWN tables under the SAME key name.
    let dir = doc_scratch(
        "m225b-two-docs",
        &[("bib.xml", BIB_XML), ("other.xml", OTHER_XML)],
    );
    let xsl = sheet(
        r#"<xsl:key name="k" match="entry" use="@n"/>
  <xsl:template match="/r"><o><xsl:for-each select="document('bib.xml')"><a><xsl:value-of select="key('k','1')"/></a></xsl:for-each>|<xsl:for-each select="document('other.xml')"><b><xsl:value-of select="key('k','1')"/></b></xsl:for-each></o></xsl:template>"#,
    );
    std::fs::write(dir.join("style.xsl"), xsl).unwrap();
    let out = run_attr_scratch(&dir, "<r/>").unwrap();
    assert_eq!(text_of(&out), "bib|other");
}

#[test]
fn reclaiming_a_fragment_drops_its_key_tables() {
    // variables.c:357-362 — xsltFreeDocumentKeys frees the doc info's keys
    // when the RVT is released, and the slot's id comes BACK through
    // frag_free (the tables are per DocId now, so a stale set would
    // be consulted for the fragment that reuses the id).
    let style = compile(&sheet(r#"  <xsl:template match="/"/>"#));
    let doc = src("<doc/>");
    let ctx = TransformContext::new(&style, &doc).unwrap();
    let id = ctx.acquire_fragment_doc();
    ctx.key_tables
        .borrow_mut()
        .entry(id)
        .or_default()
        .entry(("k".to_string(), None))
        .or_default();
    ctx.nb_keys_computed.borrow_mut().insert(id, 1);
    ctx.reclaim_fragment(id);
    assert!(ctx.key_tables.borrow().get(&id).is_none());
    assert!(ctx.nb_keys_computed.borrow().get(&id).is_none());
    // the id is reusable — the next container lands on the same slot.
    assert_eq!(ctx.acquire_fragment_doc(), id);
}

#[test]
fn a_fragment_context_node_keys_the_fragment_not_the_input() {
    // Shape a/d — decisive: the input has the SAME key value, so a lookup
    // against the input would print INPUT and an empty table would print "".
    let xsl = sheet_ns(
        r#"  <xsl:key name="k" match="*" use="@n"/>
  <xsl:template match="/doc"><out>
    <xsl:variable name="v"><entry n="XML">FRAG</entry></xsl:variable>
    <a><xsl:for-each select="lx:node-set($v)"><xsl:value-of select="key('k','XML')"/></xsl:for-each></a>
    <b><xsl:value-of select="key('k','XML')"/></b>
  </out></xsl:template>"#,
        LX_NS,
    );
    let out = run(&xsl, "<doc><entry n='XML'>INPUT</entry></doc>").unwrap();
    assert_eq!(text_of(&out), "FRAGINPUT");
}

#[test]
fn two_fragments_get_independent_key_tables() {
    // Shape e/h — one key name, two fragments: each builds its own table,
    // so $v has no 'Y' while $w does.
    let xsl = sheet_ns(
        r#"  <xsl:key name="k" match="*" use="@n"/>
  <xsl:template match="/doc"><out>
    <xsl:variable name="v"><entry n="X">V</entry></xsl:variable>
    <xsl:variable name="w"><entry n="Y">W</entry></xsl:variable>
    <e><xsl:for-each select="lx:node-set($v)"><xsl:value-of select="key('k','Y')"/></xsl:for-each>|<xsl:for-each select="lx:node-set($w)"><xsl:value-of select="key('k','Y')"/></xsl:for-each></e>
  </out></xsl:template>"#,
        LX_NS,
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(text_of(&out), "|W");
}

#[test]
fn a_global_fragment_keys_itself() {
    // Shape n — a global RTF is registered persistent (variables.c:1208)
    // and never reclaimed, so its DocId stays valid for the whole run.
    let xsl = sheet_ns(
        r#"  <xsl:key name="k" match="*" use="@n"/>
  <xsl:variable name="glob"><entry n="XML">GLOBAL</entry></xsl:variable>
  <xsl:template match="/doc"><out>
    <c><xsl:for-each select="lx:node-set($glob)"><xsl:value-of select="key('k','XML')"/></xsl:for-each></c>
    <b><xsl:value-of select="key('k','XML')"/></b>
  </out></xsl:template>"#,
        LX_NS,
    );
    let out = run(&xsl, "<doc><entry n='XML'>INPUT</entry></doc>").unwrap();
    assert_eq!(text_of(&out), "GLOBALINPUT");
}

#[test]
fn a_text_only_fragment_yields_an_empty_key() {
    // Shape p — the fragment has no element, so its table is empty and the
    // input's table is NOT consulted from a fragment context node.
    let xsl = sheet_ns(
        r#"  <xsl:key name="k" match="*" use="@n"/>
  <xsl:template match="/doc"><out>
    <xsl:variable name="t">text only</xsl:variable>
    <g><xsl:for-each select="lx:node-set($t)"><xsl:value-of select="count(key('k','XML'))"/></xsl:for-each></g>
    <h><xsl:value-of select="count(key('k','XML'))"/></h>
  </out></xsl:template>"#,
        LX_NS,
    );
    let out = run(&xsl, "<doc><entry n='XML'>INPUT</entry></doc>").unwrap();
    assert_eq!(text_of(&out), "01");
}

#[test]
fn a_reused_fragment_doc_id_builds_fresh_key_tables() {
    // Shape k — each item's fragment is reclaimed at scope exit and its
    // DocId comes back through frag_free. variables.c:357-362 frees the doc
    // info's keys BEFORE caching the RVT, so the next fragment must build a
    // fresh table: 100 / 010 / 001, not a stale 100 three times.
    let xsl = sheet_ns(
        r#"  <xsl:key name="k" match="*" use="@n"/>
  <xsl:template match="/doc"><out><xsl:apply-templates select="item"/></out></xsl:template>
  <xsl:template match="item">
    <xsl:variable name="v"><entry n="X{position()}">ITEM</entry></xsl:variable>
    <i><xsl:for-each select="lx:node-set($v)"><xsl:value-of select="count(key('k','X1'))"/><xsl:value-of select="count(key('k','X2'))"/><xsl:value-of select="count(key('k','X3'))"/></xsl:for-each></i>
  </xsl:template>"#,
        LX_NS,
    );
    let out = run(&xsl, "<doc><item/><item/><item/></doc>").unwrap();
    assert_eq!(text_of(&out), "100010001");
}

#[test]
fn a_fragment_attribute_context_node_keys_the_fragment() {
    // Shape v — the context node is an ATTRIBUTE inside the fragment.
    let xsl = sheet_ns(
        r#"  <xsl:key name="k" match="*" use="@n"/>
  <xsl:template match="/doc"><out>
    <xsl:variable name="v"><entry n="XML">FRAG</entry></xsl:variable>
    <f><xsl:for-each select="lx:node-set($v)/entry/@n"><xsl:value-of select="key('k','XML')"/></xsl:for-each></f>
    <g><xsl:for-each select="//entry/@n"><xsl:value-of select="key('k','XML')"/></xsl:for-each></g>
  </out></xsl:template>"#,
        LX_NS,
    );
    let out = run(&xsl, "<doc><entry n='XML'>INPUT</entry></doc>").unwrap();
    assert_eq!(text_of(&out), "FRAGINPUT");
}

#[test]
fn a_key_match_template_over_a_fragment_node_keys_the_input_document() {
    // Shape o/j — the keyed-MATCH path (pattern.c:2464-2476) reads
    // `ctxt->document`, which transform.c:696 pins to the INPUT, so
    // `xsltComputeAllKeys` computes the INPUT's tables even when the
    // candidate node is a fragment node. The fragment's entry therefore
    // takes the PLAIN template (its key() call still keys the fragment,
    // but the key PATTERN is not satisfied), while the input's takes the
    // key template. Our `compute_all_keys` ignores its node argument for
    // exactly this reason (KeyResolver::compute_all_keys).
    let xsl = sheet_ns(
        r#"  <xsl:key name="k" match="*" use="@n"/>
  <xsl:template match="/doc"><out>
    <xsl:variable name="v"><entry n="XML">FRAG</entry></xsl:variable>
    <xsl:apply-templates select="lx:node-set($v)/entry" mode="km"/>
    <xsl:apply-templates select="entry" mode="km"/>
  </out></xsl:template>
  <xsl:template match="key('k','XML')" mode="km"><KM1/></xsl:template>
  <xsl:template match="entry" mode="km"><KM2><xsl:value-of select="key('k','XML')"/></KM2></xsl:template>"#,
        LX_NS,
    );
    let out = run(&xsl, "<doc><entry n='XML'>INPUT</entry></doc>").unwrap();
    // KM1 contributes no text; only the fragment's KM2 does.
    assert_eq!(text_of(&out), "FRAG");
    assert!(
        ser(&out).contains("<KM1"),
        "the input's entry must take the key template"
    );
}

// -- The `document()` road's parse block -------------------

#[test]
fn a_malformed_document_resource_loads_nothing_and_the_run_goes_on() {
    // documents.c:101-124 parses the resource through libxml2, so a resource that is not
    // well-formed leaves libxml2's `parser error :` block on stderr and the load answers NULL. It
    // records NOTHING for it, so the transform SUCCEEDS: probed D1-D8 answers rc 0 and the SAME
    // stdout on both sides (the block is stderr-only). The rows are the parser's OWN, and the
    // emission is a bare loop through `crate::pipeline::report` (the `io_warning` precedent), so
    // they are locked here on the pure pipeline [`TransformContext::load_document`] feeds it.
    let dir = doc_base_scratch(
        "m215ceb4_block",
        "",
        r#"<xsl:template match="/"><out><xsl:copy-of select="document('bad.xml')"/></out></xsl:template>"#,
    );
    std::fs::write(dir.join("bad.xml"), "<r><a></b></r>\n").unwrap();
    let out = run_attr_scratch(&dir, "<doc/>").expect("a failed load does not fail the run");
    assert_eq!(ser(&out), "<out/>\n", "the node-set is empty");

    let name = dir.join("bad.xml").to_str().unwrap().to_string();
    let err = crate::parse::parser::parse_at(
        b"<r><a></b></r>\n",
        Some(&name),
        crate::parse::XSLT_PARSE_OPTIONS,
    )
    .expect_err("the resource is not well-formed");
    let Error::XmlBlock(_, rows) = err else {
        panic!("expected a block, got {err:?}");
    };
    assert_eq!(rows.len(), 3, "the mismatch block is three rows");
    // xmlCanonicPath (uri-2.11.9.c:2429-2432): on Linux the URL of a plain
    // absolute path stays VERBATIM, so the error line is prefixed with the
    // bare path; only the Windows drive arm (:2483-2495) turns it into a
    // `file:/` URI.
    let prefix = if cfg!(windows) {
        "file:/".to_string()
    } else {
        name.clone()
    };
    assert!(
        rows[0].starts_with(&prefix)
            && rows[0]
                .ends_with(":1: parser error : Opening and ending tag mismatch: a line 1 and b"),
        "got {:?}",
        rows[0]
    );
    assert_eq!(rows[1], "<r><a></b></r>");
    assert_eq!(rows[2], "          ^");
}

#[test]
fn a_failed_document_load_is_not_remembered() {
    // The RELEASE 1.1.45 loader
    // (`third_party/release-src/libxslt-1.1.45/libxslt/documents.c:60-108`)
    // has NO failed-load cache: `ctxt`/`type` are `ATTRIBUTE_UNUSED`, so every
    // `document()` CALL opens and parses again and a broken uri answers one
    // block PER CALL (probe2.py V1/V2/V3/V4/V5: two and three calls answer
    // TWO and THREE blocks). D-12545 Decision 2 already probed that on the
    // read road (documents/missing-cache gives TEN identical rows).
    // The state is what a repeated call answers: an EMPTY node-set, every
    // time, and the run still succeeds.
    let dir = doc_base_scratch(
        "m215ceb4_twice",
        "",
        r#"<xsl:template match="/"><out><xsl:copy-of select="document('bad.xml')"/><xsl:copy-of select="document('bad.xml')"/></out></xsl:template>"#,
    );
    std::fs::write(dir.join("bad.xml"), "<r><a></b></r>\n").unwrap();
    let out = run_attr_scratch(&dir, "<doc/>").expect("a failed load does not fail the run");
    assert_eq!(ser(&out), "<out/>\n");
}

#[test]
fn document_base_ignores_an_xml_base_that_is_not_an_ancestor() {
    // A5: the control — a SIBLING LRE's `xml:base` is not on the chain.
    let body = r#"<xsl:template match="/"><other/><wrap xml:base="sub/"/><xsl:copy-of select="document('data.xml')"/></xsl:template>"#;
    assert_eq!(
        doc_base_run("m214e-sibling", "", body),
        "<other/><wrap xml:base=\"sub/\"/><data>TOP</data>\n"
    );
}

#[test]
fn document_base_combines_nested_xml_bases() {
    // A6: tree.c:5042-5052 — the DEEPER `xml:base` is resolved against the
    // shallower one (`deep/` against `sub/`), then against doc->URL.
    let body = r#"<xsl:template match="/" xml:base="deep/"><xsl:copy-of select="document('data.xml')"/></xsl:template>"#;
    assert_eq!(
        doc_base_run("m214e-nested", " xml:base=\"sub/\"", body),
        "<data>DEEP</data>\n"
    );
}

/// XSLT_PARSE_OPTIONS is DTDATTR on, so the internal default survives.
#[test]
fn document_load_keeps_attlist_defaults_under_xslt_parse_options() {
    let dir = doc_opts_scratch("m30e3b-internal", false);
    assert_eq!(
        run_doc_opts(&dir, crate::parse::XSLT_PARSE_OPTIONS),
        "<out><r x=\"D\"/></out>\n"
    );
}

/// `--nodtdattr` (NOENT|DTDLOAD|NOCDATA) drops it: SAX2.c:2372 subtracts the
/// defaulted attributes when XML_COMPLETE_ATTRS is clear.
#[test]
fn document_load_drops_attlist_defaults_under_nodtdattr() {
    let dir = doc_opts_scratch("m30e3b-nodtdattr", false);
    let opts = crate::parse::ParseOptions {
        dtdattr: false,
        ..crate::parse::XSLT_PARSE_OPTIONS
    };
    assert_eq!(run_doc_opts(&dir, opts), "<out><r/></out>\n");
}

/// `--novalid` (NOENT|NOCDATA) drops DTDATTR too, so the same happens.
#[test]
fn document_load_drops_attlist_defaults_under_novalid() {
    let dir = doc_opts_scratch("m30e3b-novalid", false);
    let opts = crate::parse::ParseOptions {
        dtdload: false,
        dtdattr: false,
        ..crate::parse::XSLT_PARSE_OPTIONS
    };
    assert_eq!(run_doc_opts(&dir, opts), "<out><r/></out>\n");
}

/// DTDLOAD gates the external subset (SAX2.c:377), so under `--novalid` the
/// default declared in `ext.dtd` never reaches the tree.
#[test]
fn document_load_drops_an_external_subset_default_under_novalid() {
    let dir = doc_opts_scratch("m30e3b-ext", true);
    assert_eq!(
        run_doc_opts(&dir, crate::parse::XSLT_PARSE_OPTIONS),
        "<out><r x=\"D\"/></out>\n"
    );
    let opts = crate::parse::ParseOptions {
        dtdload: false,
        dtdattr: false,
        ..crate::parse::XSLT_PARSE_OPTIONS
    };
    assert_eq!(run_doc_opts(&dir, opts), "<out><r/></out>\n");
}

/// `ctxt->xinclude` = 1 (xsltproc.c:381-382, `--xinclude`): the loaded
/// resource's include IS resolved, and its ATTLIST default survives because
/// the option set is the default one.
#[test]
fn a_document_load_is_xincluded_when_ctxt_xinclude_is_set() {
    let dir = doc_xi_scratch("m30e4e-on");
    assert_eq!(
        run_doc_xi(&dir, crate::parse::XSLT_PARSE_OPTIONS, true),
        "<out><doc xmlns:xi=\"http://www.w3.org/2003/XInclude\">\
             <inc kind=\"K8\">E</inc></doc></out>\n"
    );
}

/// `ctxt->xinclude` = 0 — the library default, and what `--xincludestyle`
/// ALONE leaves (xsltutils.c:1536-1542 wipes `xsltSetXIncludeDefault(1)`):
/// the element stays, untouched.
#[test]
fn a_document_load_is_left_alone_without_ctxt_xinclude() {
    let dir = doc_xi_scratch("m30e4e-off");
    assert_eq!(
        run_doc_xi(&dir, crate::parse::XSLT_PARSE_OPTIONS, false),
        "<out><doc xmlns:xi=\"http://www.w3.org/2003/XInclude\">\
             <xi:include href=\"inc.xml\"/></doc></out>\n"
    );
}

/// The RESOURCE is parsed with `ctxt->parserOptions` (:405), so a set without
/// DTDATTR drops its default — the input road keeps the FIXED set instead.
#[test]
fn the_xincluded_resource_uses_the_callers_parse_options() {
    let dir = doc_xi_scratch("m30e4e-opts");
    let opts = crate::parse::ParseOptions {
        dtdattr: false,
        ..crate::parse::XSLT_PARSE_OPTIONS
    };
    assert_eq!(
        run_doc_xi(&dir, opts, true),
        "<out><doc xmlns:xi=\"http://www.w3.org/2003/XInclude\">\
             <inc>E</inc></doc></out>\n"
    );
}

#[test]
fn document_node_set_with_two_arguments_bases_every_node_on_the_second() {
    // functions.c:253-255 — with nargs == 2 the loop pushes a COPY of obj2,
    // so BOTH nodes of the first node-set resolve against `a/` (AC, AD), not
    // against their own `in/` directory (IC, ID). This is `xalan/reluri10`.
    let body = r#"<xsl:template match="/"><out><xsl:for-each select="document(/doc/fnlist/fn, document('a/b1.xml'))"><v><xsl:value-of select="/*/v"/></v></xsl:for-each></out></xsl:template>"#;
    assert_eq!(run_2("m226a-two", body), "ACAD");
}

#[test]
fn document_node_set_with_one_argument_bases_on_the_node_itself() {
    // functions.c:258-260 — with nargs == 1 the loop pushes the node ITSELF,
    // so the base is `a/` (the loaded document that holds `fn`). Unchanged; this is `xalan/reluri11`.
    let body = r#"<xsl:template match="/"><out><xsl:value-of select="document(document('a/b1.xml')/*/fn)/*/v"/></out></xsl:template>"#;
    assert_eq!(run_2("m226a-one", body), "AC");
}

#[test]
fn document_string_with_two_arguments_bases_on_the_second() {
    // The string-first path already read obj2 — unchanged (reluri09).
    let body = r#"<xsl:template match="/"><out><xsl:value-of select="document('c/x.xml', document('a/b1.xml'))/*/v"/></out></xsl:template>"#;
    assert_eq!(run_2("m226a-str2", body), "AC");
}

#[test]
fn document_node_set_with_an_empty_second_argument_bases_on_the_instruction() {
    // functions.c:315-325 — `nodeNr > 0` fails, so the base falls through to
    // `xmlNodeGetBase(tctxt->inst->doc, tctxt->inst)` = the stylesheet's own
    // directory (`SC`), NOT to the first argument's node.
    let body = r#"<xsl:template match="/"><out><xsl:value-of select="document(/doc/fnlist/fn[1], /missing)/*/v"/></out></xsl:template>"#;
    assert_eq!(run_2("m226a-empty2", body), "SC");
}

#[test]
fn document_node_set_two_arguments_lets_an_input_second_argument_win() {
    // The discriminator for "arg 2 wins, not arg 1": the first node lives in
    // `sty/a/` (base AC) but the second argument is an INPUT node, so the base
    // is `in/` and the answer is IC.
    let body = r#"<xsl:template match="/"><out><xsl:value-of select="document(document('a/b1.xml')/*/fn, /doc/other)/*/v"/></out></xsl:template>"#;
    assert_eq!(run_2("m226a-in2", body), "IC");
}

#[test]
fn document_string_with_one_argument_bases_on_the_stylesheet() {
    // No second argument at all → `one_arg_base`. Unchanged.
    let body = r#"<xsl:template match="/"><out><xsl:value-of select="document('c/x.xml')/*/v"/></out></xsl:template>"#;
    assert_eq!(run_2("m226a-str1", body), "SC");
}

#[test]
fn a_failed_document_load_does_not_fail_the_transform() {
    // The single-failure shape (documents/missing-cache). libxslt's
    // `xsltDocumentFunctionLoadDocument` takes `goto out_fragment` when
    // `xsltLoadDocument` returns NULL (functions.c:140-144) — an EMPTY node-set,
    // NO `xsltTransformError`, so `ctxt->state` stays OK, nothing is logged and
    // the result is written. Proof: `third_party/libxslt/tests/documents/
    // missing-cache.out` = `<?xml version="1.0"?>\n<out/>`, exit 0, with
    // `missing-cache.err` holding only the I/O warning.
    //
    // This test used to assert `Cannot resolve URI nope.xml`: that text is the Python wrapper's
    // resolver exception (`xslt.pxi:585-589 _raise_if_stored`), raised by the
    // wrapper the oracle runs in — never by libxslt.
    //
    // The node-set is really EMPTY, not a stand-in document: `not()` is TRUE,
    // which is the branch `third_party/libxslt/tests/documents/test_bad.out`
    // runs ("Can't Open File: foofile.xml").
    let body = r#"<xsl:template match="/"><out><xsl:copy-of select="document('nope.xml')"/><xsl:if test="not(document('nope.xml'))">MISSING</xsl:if></out></xsl:template>"#;
    let out = run_3("one", body).unwrap();
    assert_eq!(ser(&out), "<out>MISSING</out>\n");
}

#[test]
fn several_failed_document_loads_all_yield_empty_node_sets() {
    // An earlier change asked WHICH uri the transform reports when several loads fail (the
    // oracle named the LAST, the Python wrapper's overwritten `_exc_info` slot). There
    // is nothing to report — every failed load pushes an EMPTY node-set and logs
    // nothing (functions.c:140-144), so the run SUCCEEDS and the result is
    // written. `own/several-failed-loads` is the difftest case for it.
    let body = r#"<xsl:template match="/"><out><xsl:copy-of select="document('first.xml')"/><xsl:copy-of select="document('last.xml')"/></out></xsl:template>"#;
    let out = run_3("last", body).unwrap();
    assert_eq!(ser(&out), "<out/>\n");
}

#[test]
fn a_transform_with_no_failed_loads_still_succeeds() {
    // The slot stays empty when every load succeeds — the end-check must not
    // fire. (Control for the two tests above.)
    let dir = attr_scratch("m214n_ok");
    std::fs::write(dir.join("data.xml"), TOP_DOC).unwrap();
    std::fs::write(
            dir.join("style.xsl"),
            format!(
                "<?xml version=\"1.0\"?>\n\
                 <xsl:stylesheet version=\"1.0\" xmlns:xsl=\"{XSLT}\">\n\
                 <xsl:template match=\"/\"><xsl:copy-of select=\"document('data.xml')\"/></xsl:template>\n\
                 </xsl:stylesheet>\n"
            ),
        )
        .unwrap();
    let out = run_attr_scratch(&dir, "<doc/>").unwrap();
    assert_eq!(text_of(&out), "TOP");
}

#[test]
fn a_global_error_with_no_failed_load_keeps_its_own_error() {
    // Control: with the slot EMPTY, the context's error must survive
    // untouched — the new precedence must not swallow unrelated failures.
    let body = concat!(
        r#"<xsl:variable name="b" select="document()"/>"#,
        r#"<xsl:template match="/"><out/></xsl:template>"#,
    );
    let err = run_3("global-error-only", body).unwrap_err();
    let msg = format!("{err}");
    assert!(
        !msg.contains("Cannot resolve URI"),
        "an empty slot must not raise a uri, got {msg}"
    );
}

// --- libxslt evaluates EVERY global; we must not stop at the first ---

#[test]
fn an_erroring_global_first_reports_its_own_error_not_a_later_failed_load() {
    // An ERRORING global declared FIRST, a failing-
    // `document()` global SECOND. libxslt's `xsltEvalGlobalVariables` DISCARDS
    // each failure and keeps walking (variables.c:1346-1356). This code removes the
    // record that made the second global observable, so the transform reports
    // the FIRST global's error.
    //
    // The walk-continuation half of this code is still locked, through a shape that
    // IS observable: a later REJECTION (`a_rejection_in_a_later_global_beats_an_
    // erroring_earlier_one`). Stopping at the first `Err` would skip
    // that global and report `g0`'s arity error instead.
    let body = concat!(
        r#"<xsl:variable name="b" select="document()"/>"#,
        r#"<xsl:variable name="a" select="document('missing.xml')"/>"#,
        r#"<xsl:template match="/"><out/></xsl:template>"#,
    );
    let err = run_3("global-error-then-doc", body).unwrap_err();
    let msg = format!("{err}");
    // The first global's error is reported as libxslt's OWN pair (`Evaluating global variable
    // var/param being computed failed`, TWO spaces — the marker name replaced `elem->name`), not as
    // a quoted name. a probe. The walk-continuation half of this code is still
    // locked through the observable shape below.
    assert!(
        msg.contains("Evaluating global variable  var/param being computed failed"),
        "expected the first global's pair, got {msg}"
    );
    assert!(
        !msg.contains("missing.xml"),
        "a failed load must not be reported, got {msg}"
    );
}

#[test]
fn a_bracket_in_a_path_is_rejected_but_in_a_fragment_is_not() {
    // The asymmetry uri-2.11.9.c:259-261 introduces: the FRAGMENT grammar
    // allows '[' and ']' (xpointer schemes), the PATH grammar does not.
    // Probe: bracket-path → PARSE-FAIL, bracket-frag → the uri PARSES (its load
    // then fails, a DIFFERENT error).
    let msg = err_2("bracket-path", "da[ta.xml");
    assert!(msg.contains("failed to parse URI"), "got {msg}");
    // The same brackets INSIDE a fragment parse — and select through xpointer().
    let body = r#"<xsl:template match="/"><xsl:copy-of select="document('data.xml#xpointer(/data[1])')"/></xsl:template>"#;
    let out = run_4("bracket-frag", body).unwrap();
    assert_eq!(ser(&out), "<data>TOP</data>\n");
}

#[test]
fn a_percent_encoded_space_still_loads_the_file() {
    // CONTROL — the charset check sees the RAW uri, and `%20` IS a pchar
    // (ISA_PCT_ENCODED), so it parses and unescapes to the file whose
    // NAME holds the space. Probe: percent-space-file → OK on both sides.
    let body = r#"<xsl:template match="/"><out><xsl:value-of select="document('da%20ta.xml')"/></out></xsl:template>"#;
    let out = run_4("pct-space", body).unwrap();
    assert_eq!(text_of(&out), "TOP");
}

#[test]
fn a_fragment_with_punctuation_still_selects() {
    // CONTROL — `/`, `(`, `)` and `*` are pchars/sub-delims, so a full
    // `xpointer()` fragment parses and selects. Probe: hash-frag-xpointer →
    // count 1 on both sides.
    let body = r#"<xsl:template match="/"><xsl:copy-of select="document('data.xml#xpointer(/data)')"/></xsl:template>"#;
    let out = run_4("xpointer-frag", body).unwrap();
    assert_eq!(ser(&out), "<data>TOP</data>\n");
}

#[test]
fn a_rejected_uri_is_reported_when_a_later_load_also_fails() {
    // functions.c:297-302 pushes an EMPTY node-set and `goto error` WITHOUT
    // setting `ctxt->error`, so the walk continues and a LATER `document()`
    // still reaches the resolver.
    //
    // Probed G1 (rejection FIRST, failed load SECOND) reported `Cannot resolve URI missing.xml` —
    // that precedence is the Python wrapper's resolver exception (`xslt.pxi:576-580`), not
    // libxslt's. A failed load logs NOTHING, so the only logged event is the rejection.
    let msg = err_3(
        "g1",
        &tpl("concat(document('da ta1.xml'), document('missing.xml'))"),
    );
    assert!(
        msg.contains("failed to parse URI 'da ta1.xml'"),
        "got {msg}"
    );
    assert!(
        !msg.contains("missing.xml"),
        "a failed load must not be reported, got {msg}"
    );
}

#[test]
fn a_failed_load_does_not_outrank_a_rejected_uri_in_either_order() {
    // G2 — the failed load is evaluated FIRST and the rejection SECOND.
    // expected the same answer as G1 because the oracle raised the resolver
    // exception ahead of everything else (xslt.pxi:576-580). A failed
    // load is not an event at all, so in BOTH orders the rejection is the only
    // logged one and the answer is the same for a different reason.
    let msg = err_3(
        "g2",
        &tpl("concat(document('missing.xml'), document('da ta1.xml'))"),
    );
    assert!(
        msg.contains("failed to parse URI 'da ta1.xml'"),
        "got {msg}"
    );
    assert!(!msg.contains("missing.xml"), "got {msg}");
}

#[test]
fn a_rejected_uri_in_a_global_is_reported_even_with_a_later_failed_load() {
    // G4/G6 — the rejection happens while `eval_globals` runs; the `Rc`
    // carries it out of `new` even when a later global errors. The
    // template's failed load logs nothing (functions.c:140-144), so the
    // rejection is the only event and it is what gets reported.
    let body = format!(
        "<xsl:variable name=\"v\" select=\"document('da ta1.xml')\"/>{}",
        tpl("document('missing.xml')")
    );
    let msg = err_3("g4", &body);
    assert!(
        msg.contains("failed to parse URI 'da ta1.xml'"),
        "got {msg}"
    );
    assert!(!msg.contains("missing.xml"), "got {msg}");
    // Without the load failure the global's record is what surfaces.
    let body = "<xsl:variable name=\"v\" select=\"document('da ta1.xml')\"/>\n\
                    <xsl:template match=\"/\"><out/></xsl:template>";
    let msg = err_3("g4b", body);
    assert!(
        msg.contains("failed to parse URI 'da ta1.xml'"),
        "got {msg}"
    );
}

#[test]
fn a_rejection_in_a_later_global_is_reported_when_an_earlier_load_fails() {
    // CONTROL for.14o — the resolver's exception was raised ahead of
    // EVERYTHING (xslt.pxi:576-580), so the load uri beat a rejection that came
    // after it. A failed load is not an event, so g1's rejection is the
    // only one and it is what gets reported.
    let msg = err_3(
        "a6",
        &body_2(&["document('missing.xml')", "document('da ta2.xml')"], "1"),
    );
    assert!(
        msg.contains("failed to parse URI 'da ta2.xml'"),
        "got {msg}"
    );
    assert!(!msg.contains("missing.xml"), "got {msg}");
}

#[test]
fn an_event_after_the_unexpected_entry_beats_it() {
    // The walk goes ON past the site, so whatever is logged AFTER
    // it is the LAST entry the C's log holds and wins — the same rule as the
    // refused write and the zero-segment AVT.
    let mut later = DocFailures::default();
    later.note_unexpected(None, "Unexpected XSLT element 'param'.");
    later.note_parse("da ta.xml", None);
    assert_eq!(
        later.recorded_error(true).unwrap().verbatim(),
        "document() : failed to parse URI 'da ta.xml'"
    );

    let mut earlier = DocFailures::default();
    earlier.note_parse("da ta.xml", None);
    earlier.note_unexpected(None, "Unexpected XSLT element 'param'.");
    assert_eq!(
        earlier.recorded_error(true).unwrap().verbatim(),
        "Unexpected XSLT element 'param'."
    );

    // A message logged AFTER the entry also wins (it competes by seq too).
    let mut msg_later = DocFailures::default();
    msg_later.note_unexpected(None, "Unexpected XSLT element 'param'.");
    msg_later.note_message("MSG", true);
    assert_eq!(msg_later.recorded_error(true).unwrap().verbatim(), "MSG");
}

/// preproc.c:1929-1931 — a local `xsl:param`'s children arm is
/// `style->warnings++`, so the load SUCCEEDS (probe p01: rc 0, `<out>x</out>`).
#[test]
fn a_local_param_children_warning_does_not_reject_the_load() {
    let style = compile(&sheet(
        r#"  <xsl:template match="/"><xsl:param name="p" select="'x'"><a/></xsl:param><out/></xsl:template>"#,
    ));
    // White-box: the ONE line is recorded and NOT fatal.
    let tmpl = style.registry.templates[0].elem;
    let param = style.doc.children(tmpl)[0];
    let mut pending = PendingDiags::default();
    assert!(compile_var(&style.doc, None, param, VarKind::Param, &mut pending).is_some());
    assert_eq!(pending.lines.len(), 1);
    assert!(!pending.lines[0].fatal);
    assert!(pending.lines[0].text.ends_with(
        "XSLT-param: The content should be empty since the attribute 'select' is present."
    ));
    // End to end: the engine build itself succeeds.
    assert!(compile_instructions(&style).is_ok());
}

/// An `xsl:include` is parsed THROUGH the parent style at its element's position (imports.c:265 →
/// xsltParseStylesheetTop), so the included root's key AND its template's block print BEFORE the
/// principal's own template's. Probed.
#[test]
fn engine_start_prints_an_included_roots_payloads_at_the_include_position() {
    let dir = doc_scratch(
        "m216cz3bf24-inc",
        &[
            (
                "inc.xsl",
                r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:key name="k" match="i a" use="@@"/>
  <xsl:template match="i"><o><xsl:value-of select="1+"/></o></xsl:template>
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
    let text = engine_error_in(&dir);
    let key = text.find("'match' pattern").expect("the include's key");
    let inc = text.find("'1+'").expect("the include's template");
    let own = text.find("'a b'").expect("the principal's template");
    assert!(key < inc && inc < own, "{text}");
}

#[test]
fn validate_engine_surfaces_load_failures_and_accepts_a_clean_sheet() {
    // The engine-start walk run with NO transform and NO
    // input. A sheet whose ONLY failure is a bad `xsl:number/@count` must come
    // back as `Err` (libxslt compiles number patterns at parse time, so the
    // judge exits 5 whether or not an input follows); a clean sheet is `Ok`.
    let bad = compile(&sheet(
        r#"<xsl:template match="a"><xsl:number count="c["/></xsl:template>"#,
    ));
    assert!(validate_engine(&bad).is_err());

    let good = compile(&sheet(
        r#"<xsl:template match="a"><xsl:number count="c"/></xsl:template>"#,
    ));
    assert!(validate_engine(&good).is_ok());
}

// The failed-load rows, locked against our probes (probe2-6.py): every row asserted here was SEEN
// on the judge.
#[test]
fn load_failure_rows_are_the_loader_warning_alone() {
    // A LOCAL path leaves NO libxml2 row: 2.11.9's `xmlFileOpen_real`
    // answers NULL through `xmlCheckFilename` without raising anything
    // (xmlIO.c:834-836), so only xsltproc's own loader fallback prints.
    // probe2.py: documents/missing-cache (ten identical rows, one per
    // `document()` call) and documents/test_bad (two).
    assert_eq!(
        load_failure_lines("nope-doc.xml"),
        vec!["warning: failed to load external entity \"nope-doc.xml\"".to_string()]
    );
    // `file:`, https, ftp and an unknown scheme: the same single row, because
    // only the `http://` callback raises. probe3.py `attr-local` /
    // `attr-https` / `attr-ftp`, probe4.py `zzz` / `file-localhost`.
    for uri in [
        "file:///nope/nope.xml",
        "https://example.invalid/x.xml",
        "ftp://example.invalid/x.xml",
        "zzz://example.invalid/x.xml",
    ] {
        assert_eq!(load_failure_lines(uri), vec![loader_warning(uri)], "{uri}");
    }
}

#[test]
fn http_load_failure_rows_match_the_judge() {
    // A hostname IS there, so nanohttp resolves and connects; every failure
    // raises `__xmlIOErr(XML_FROM_HTTP, 0, ...)`, which maps the CRT's
    // `errno` — the stale ENOENT the URI's own `xmlCheckFilename` stat left.
    // probe3.py `attr-http` (DNS fails) and `attr-refused` (connect
    // refused): two different failures, the SAME row. probe4.py `http-twice`.
    assert_eq!(
        load_failure_lines("http://example.invalid/x.xml"),
        vec![
            "error : No such file or directory".to_string(),
            "warning: failed to load external entity \"http://example.invalid/x.xml\"".to_string(),
        ]
    );
    // No hostname: `XML_HTTP_UNKNOWN_HOST` sits outside the `XML_IO_*` range,
    // so `__xmlIOErr`'s `idx = code - XML_IO_UNKNOWN` runs past `IOerr[]` and
    // the guard lands on `IOerr[0]`. probe4.py `http-bare`, probe6.py
    // `http-empty-host` (`http:///x.xml`) and `http-query-only`
    // (`http://?q=1`, where the host stops at the first `?`).
    for uri in ["http://", "http:///x.xml", "http://?q=1"] {
        assert_eq!(
            load_failure_lines(uri),
            vec!["error : Unknown IO error".to_string(), loader_warning(uri)],
            "{uri}"
        );
    }
    // The callback's match is CASE-INSENSITIVE (xmlIO.c:1756-1760) but
    // nanohttp's protocol check is CASE-SENSITIVE (nanohttp.c:1415), so
    // `hTTp://` REACHES the http callback and raises `XML_HTTP_URL_SYNTAX`
    // (:1416) -> the same `IOerr[0]` row. probe4.py
    // `http-uppercase-scheme`.
    assert_eq!(
        http_io_error("hTTp://example.invalid/x.xml"),
        Some("Unknown IO error")
    );
    // A hostname with no path still resolves, so the errno row stands.
    // probe6.py `http-host-no-path` and `http-frag-only` (libxslt strips the
    // fragment before the loader, so both print the bare host).
    assert_eq!(
        http_io_error("http://example.invalid"),
        Some("No such file or directory")
    );
}

// --- The HOST document-LOADER hook (documents.c:372-373) ----------

/// Run `body`'s template with a host loader hook installed. The sheet carries
/// NO extra prefix (a clean sheet — the hook road is the subject, not the
/// serializer's declaration handling), and the seven hook parameters before
/// `doc_loader` are None — the test road carries no other host exchange.
fn run_with_doc_loader(body: &str, hook: HostDocLoaderHook) -> Document {
    let xsl = sheet_ns(
        &format!(r#"<xsl:template match="/">{body}</xsl:template>"#),
        "",
    );
    let style = compile(&xsl);
    let mut doc = src("<r/>");
    apply_stylesheet_with_opts(
        &style,
        &mut doc,
        &[],
        Limits::default(),
        None,
        crate::parse::XSLT_PARSE_OPTIONS,
        false,
        &SecurityPrefs::default(),
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        Some(hook),
        // Nor the EXSLT registration hook.
        None,
    )
    .expect("the run succeeds")
}

/// The hook road end to end: a host loader answers `document()` and the file
/// road never runs — the callback receives the REQUESTED uri and the run's load
/// type (documents.c:372-373), its document joins the fragment arena, and a
/// SECOND call with the same uri hits the docList cache (documents.c:361-370
/// compares doc->URL) without consulting the hook again.
#[test]
fn the_doc_loader_hook_answers_document_loads() {
    let calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let seen = std::sync::Arc::clone(&calls);
    let hook: HostDocLoaderHook =
        std::sync::Arc::new(move |uri: &str, load_type: i32, _from: usize| {
            seen.lock().unwrap().push((uri.to_string(), load_type));
            let mut doc = src("<d>from loader</d>");
            doc.url = Some(uri.to_string());
            Some(doc)
        });
    let out = run_with_doc_loader(
        r#"<out><xsl:copy-of select="document('x.xml')/*"/><xsl:copy-of select="document('x.xml')/*"/></out>"#,
        hook,
    );
    assert_eq!(
        ser(&out),
        "<out><d>from loader</d><d>from loader</d></out>\n"
    );
    // ONE callback for TWO calls: the second hit the cache keyed on the
    // document's OWN url. The load type is the DOCUMENT kind (documents.c:373).
    assert_eq!(
        *calls.lock().unwrap(),
        vec![("x.xml".to_string(), XSLT_LOAD_DOCUMENT)]
    );
}

/// A NULL answer is the load's failure (documents.c:375-376): the node-set is
/// EMPTY and NOTHING is printed — the host loader REPLACED the file road, whose
/// warning rows never run (no `nope.xml` is ever opened). The failed load is
/// not remembered (the RELEASE 1.1.45 loader has no failed-load cache), so the
/// second call asks the hook again.
#[test]
fn a_null_hook_answer_fails_the_load_and_is_not_remembered() {
    let calls = std::sync::Arc::new(std::sync::Mutex::new(0));
    let seen = std::sync::Arc::clone(&calls);
    let hook: HostDocLoaderHook =
        std::sync::Arc::new(move |_uri: &str, _load_type: i32, _from: usize| {
            *seen.lock().unwrap() += 1;
            None
        });
    let out = run_with_doc_loader(
        r#"<out><xsl:copy-of select="document('nope.xml')"/><xsl:if test="not(document('nope.xml'))">MISSING</xsl:if></out>"#,
        hook,
    );
    assert_eq!(ser(&out), "<out>MISSING</out>\n");
    // TWO calls asked the hook — the failure left no cache entry.
    assert_eq!(*calls.lock().unwrap(), 2);
}

/// A document the host loader returned WITHOUT a URL can never match a later
/// request (documents.c:366 — the walk's `doc->URL != NULL` guard): every call
/// asks the hook again, and no cache entry is made.
#[test]
fn a_hook_document_without_a_url_never_caches() {
    let calls = std::sync::Arc::new(std::sync::Mutex::new(0));
    let seen = std::sync::Arc::clone(&calls);
    let hook: HostDocLoaderHook =
        std::sync::Arc::new(move |_uri: &str, _load_type: i32, _from: usize| {
            *seen.lock().unwrap() += 1;
            let mut doc = src("<d>from loader</d>");
            doc.url = None;
            Some(doc)
        });
    let out = run_with_doc_loader(
        r#"<out><xsl:copy-of select="document('x.xml')/*"/><xsl:copy-of select="document('x.xml')/*"/></out>"#,
        hook,
    );
    assert_eq!(
        ser(&out),
        "<out><d>from loader</d><d>from loader</d></out>\n"
    );
    assert_eq!(*calls.lock().unwrap(), 2, "an unstamped URL never matches");
}
