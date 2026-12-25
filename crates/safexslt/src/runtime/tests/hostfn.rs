//! Unit tests of the HOST-function hooks — the resolver's LAST arm, the twin
//! of libxslt's `xsltExtModuleFunctionLookup` hit (extensions.c:1454-1481),
//! consulted after the funcHash contents miss (functions.c:79-82) and only for
//! a PREFIXED name (functions.c:67-68).

use super::*;
use std::sync::{Arc, Mutex};

/// The hooks answer a HOST-registered name: `f:add(2,3)` runs the call hook,
/// which receives the matched name/URI through the pending slot (the C sets
/// `context->function`/`functionURI` right before the call, xpath.c:13190-
/// :13196) and the pinned instruction node through the context.
#[test]
fn the_host_function_hook_answers_a_registered_name() {
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><o><xsl:value-of select="f:add(2,3)"/></o></xsl:template>"#,
        r#" xmlns:f="urn:f""#,
    );
    let style = compile(&xsl);
    let doc = src("<r/>");
    let mut ctx = TransformContext::new(&style, &doc).unwrap();
    let seen: Arc<Mutex<Vec<(String, String, bool)>>> = Arc::new(Mutex::new(Vec::new()));
    let seen_lookup = Arc::clone(&seen);
    let lookup_hook: HostFnLookupHook = Arc::new(move |name: &str, uri: &str| {
        seen_lookup
            .lock()
            .unwrap()
            .push((name.to_string(), uri.to_string(), false));
        name == "add"
    });
    let seen_call = Arc::clone(&seen);
    let call_hook: HostFnHook = Arc::new(
        move |ctx: &TransformContext<'_>,
              name: &str,
              uri: Option<&str>,
              _state: &FnState,
              args: Vec<Value>| {
            seen_call.lock().unwrap().push((
                name.to_string(),
                uri.unwrap_or("").to_string(),
                ctx.inst_node().is_some(),
            ));
            let mut sum = 0.0;
            for v in &args {
                if let Value::Number(n) = v {
                    sum += n;
                }
            }
            Ok(Value::Number(sum))
        },
    );
    ctx.host_fn_lookup = Some(lookup_hook);
    ctx.host_fn = Some(call_hook);
    ctx.run().unwrap();
    assert_eq!(text_of(&ctx.output.borrow()), "5");
    assert_eq!(
        seen.lock().unwrap().as_slice(),
        &[
            // The membership arm runs first (the lookup), then the call carries
            // the SAME name and URI — and the instruction node IS pinned during
            // the select evaluation (transform.c:2399).
            ("add".to_string(), "urn:f".to_string(), false),
            ("add".to_string(), "urn:f".to_string(), true),
        ],
        "the membership arm answers, then the call runs with the matched name"
    );
}

/// `function-available("f:add")` answers TRUE through the membership hook —
/// the prefixed branch routes through the WHOLE resolver (functions.c:1036-
/// :1040) — and `function-available("f:zz")` stays FALSE: the hook says the
/// registry does not carry it.
#[test]
fn function_available_sees_the_host_registry() {
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><o><xsl:value-of select="function-available('f:add')"/><xsl:text>|</xsl:text><xsl:value-of select="function-available('f:zz')"/></o></xsl:template>"#,
        r#" xmlns:f="urn:f""#,
    );
    let style = compile(&xsl);
    let doc = src("<r/>");
    let mut ctx = TransformContext::new(&style, &doc).unwrap();
    let lookup_hook: HostFnLookupHook = Arc::new(|name: &str, _uri: &str| name == "add");
    let call_hook: HostFnHook = Arc::new(
        |_ctx: &TransformContext<'_>,
         _name: &str,
         _uri: Option<&str>,
         _state: &FnState,
         _args: Vec<Value>| { Ok(Value::Number(0.0)) },
    );
    ctx.host_fn_lookup = Some(lookup_hook);
    ctx.host_fn = Some(call_hook);
    ctx.run().unwrap();
    assert_eq!(text_of(&ctx.output.borrow()), "true|false");
}

/// Without the hooks (every CLI/library run) the host-style name stays
/// UNKNOWN: the call fails exactly as before (xpath.c:13181-13186 — the
/// "not found" line and the raise), and the availability check answers false.
#[test]
fn without_the_hooks_the_host_style_name_stays_unknown() {
    let call = sheet_ns(
        r#"<xsl:template match="/"><o><xsl:value-of select="f:add(2,3)"/></o></xsl:template>"#,
        r#" xmlns:f="urn:f""#,
    );
    assert!(run(&call, "<r/>").is_err());
    let avail = sheet_ns(
        r#"<xsl:template match="/"><o><xsl:value-of select="function-available('f:add')"/></o></xsl:template>"#,
        r#" xmlns:f="urn:f""#,
    );
    let style = compile(&avail);
    let doc = src("<r/>");
    let ctx = TransformContext::new(&style, &doc).unwrap();
    ctx.run().unwrap();
    assert_eq!(text_of(&ctx.output.borrow()), "false");
}

/// The unprefixed road never reaches the host registry: libxslt's lookup
/// answers NULL for a NULL ns_uri BEFORE the module registry is reached
/// (functions.c:67-68), and a host registration always carries a URI. A
/// membership hook installed for an unprefixed name is never consulted.
#[test]
fn an_unprefixed_name_never_reaches_the_host_registry() {
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><o><xsl:value-of select="add(2,3)"/></o></xsl:template>"#,
        "",
    );
    let style = compile(&xsl);
    let doc = src("<r/>");
    let mut ctx = TransformContext::new(&style, &doc).unwrap();
    let consulted: Arc<Mutex<usize>> = Arc::new(Mutex::new(0));
    let counter = Arc::clone(&consulted);
    let lookup_hook: HostFnLookupHook = Arc::new(move |_name: &str, _uri: &str| {
        *counter.lock().unwrap() += 1;
        true
    });
    let call_hook: HostFnHook = Arc::new(
        |_ctx: &TransformContext<'_>,
         _name: &str,
         _uri: Option<&str>,
         _state: &FnState,
         _args: Vec<Value>| { Ok(Value::Number(0.0)) },
    );
    ctx.host_fn_lookup = Some(lookup_hook);
    ctx.host_fn = Some(call_hook);
    // `add` unprefixed is NOT a core function — the lookup misses the hook
    // arm (unprefixed) and the call fails as an unknown function.
    assert!(ctx.run().is_err());
    assert_eq!(
        *consulted.lock().unwrap(),
        0,
        "the hook was never consulted"
    );
}

/// [`TransformContext::call_site_doc`] — the document a site reading
/// `xpctxt->doc` answers against: the node's OWN document, EXCEPT a namespace
/// node, which keeps the enclosing road's value (the guard every re-point
/// carries, transform.c:5093/:5553, variables.c:860, xpath.c:11645). A
/// fragment's namespace node proves the guard: its OWN document would be the
/// fragment's, but no road installed one yet — the context starts at the
/// input — so the answer is the input's.
#[test]
fn call_site_doc_answers_the_node_document_except_namespace_nodes() {
    let xsl = sheet_ns(r#"<xsl:template match="/"><o/></xsl:template>"#, "");
    let style = compile(&xsl);
    let doc = src("<r/>");
    let ctx = TransformContext::new(&style, &doc).unwrap();
    // The input's own node: its OWN document.
    assert_eq!(ctx.call_site_doc(doc.root()), PRIMARY_DOC);
    // A fragment's plain node: the fragment's id.
    let foreign = src("<fext><leaf>1</leaf></fext>");
    let id = ctx.register_foreign_document(foreign);
    let frag = ctx.fragment_document(id).expect("registered as a fragment");
    let leaf = frag.children(frag.root())[0];
    assert_eq!(ctx.call_site_doc(leaf), id);
    // A fragment's NAMESPACE node: the guard — the enclosing road's value
    // (the input), NOT the node's own document (the fragment).
    let nsdoc = src("<fext xmlns:d='urn:d'/>");
    let nsid = ctx.register_foreign_document(nsdoc);
    let nsfrag = ctx
        .fragment_document(nsid)
        .expect("registered as a fragment");
    let fext = nsfrag.children(nsfrag.root())[0];
    let ns = nsfrag.namespace_declarations(fext)[0];
    assert_eq!(ns.doc, nsid, "the declaration carries the fragment id");
    assert_eq!(
        ctx.call_site_doc(ns),
        PRIMARY_DOC,
        "a namespace node keeps the enclosing road's document"
    );
}

/// The foreign-document road the capi's result mapping runs on: a document the
/// host hands back mid-run joins the fragments under a fresh id, retagged so
/// every node resolves into its own tree, and the ids stay sequential.
#[test]
fn register_foreign_document_joins_the_fragments() {
    let xsl = sheet_ns(r#"<xsl:template match="/"><o/></xsl:template>"#, "");
    let style = compile(&xsl);
    let doc = src("<r/>");
    let ctx = TransformContext::new(&style, &doc).unwrap();
    let foreign = src("<fext><leaf>1</leaf></fext>");
    let id = ctx.register_foreign_document(foreign);
    assert_eq!(id, 1, "the first id after the primary");
    let frag = ctx.fragment_document(id).expect("registered as a fragment");
    assert_eq!(frag.root().doc, id, "retagged into the fragment");
    let leaf = frag.children(frag.root())[0];
    assert_eq!(leaf.doc, id, "the child carries the fragment id");
    let second = ctx.register_foreign_document(src("<g/>"));
    assert_eq!(second, 2, "the ids stay sequential");
    assert_eq!(
        ctx.fragment_document(second).expect("second").root().doc,
        second
    );
}
