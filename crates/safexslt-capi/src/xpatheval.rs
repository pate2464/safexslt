//! The XPath-eval exports: `xsltEvalXPathString`/`Ns`
//! (templates.c:126-194) and `xsltEvalXPathPredicate` (templates.c:57-110).
//!
//! WHERE THE EXPRESSION COMES FROM. A host hands in an `xmlXPathCompExprPtr` built by libxml2's own `xmlXPathCompile`
//! (utils.c:21-22). [`crate::compexpr`] reads its text, and our engine compiles and evaluates that at `ctxt->node`.
//!
//! THE EVALUATION is the engine's own, and
//! [`TransformContext::eval_host_xpath`] answers the value libxml2's
//! `xmlXPathCompiledEval` would. The INPUT document is a throwaway copy-IN, keyed by the context's
//! `document->doc` — a host that calls this
//! between applies must not disturb the run (globals.rs's reason).
//!
//! THE STATE flips follow the C exactly:
//! * the guard arm (`ctxt == NULL` or `ctxt->inst == NULL`, templates.c:67/136)
//!   answers 0/NULL through `xsltTransformError` — whose own state rule
//!   (xsltutils.c:770-772: ERROR only when the state is still OK) we reproduce.
//! * a NULL comp (or one without a source) answers NULL silently — libxml2's
//!   `xmlXPathCompiledEval(NULL)` returns NULL (xpath.c:11931-11932) — and the
//!   caller sets STOPPED (templates.c:98/:166).
//! * an evaluation failure answers NULL/0 and sets STOPPED (templates.c:98/
//!   :166), no message (the C's `xmlXPathCompiledEval` failure arm has none).
//!
//! Outside a run a context has no position and no size (-1, xpath.c:6122-6123), and only the variables that the host
//! had evaluated.
//!
//! C evaluates also without a current node, where everything relative is empty, and at a node that belongs to no document.
//! `key()` works then too, while C reports an internal error (keys.c:705-711).

#![allow(non_snake_case)] // the params keep libxslt's C names (nsNr, nsList, ...)

use std::collections::BTreeMap;

use core::ffi::{c_char, c_int};

use safexslt::{NO_POSITION, Value, is_position};

use crate::apply::{XSLT_STATE_ERROR, XSLT_STATE_OK, XSLT_STATE_STOPPED, c_to_string};
use crate::compexpr::Source;
use crate::libxml2::{XmlChar, XmlNs, XmlXPathCompExpr, XmlXPathContext, xmlStrdup};
use crate::libxslt::XsltTransformContext;

/// The converted answer of one evaluation: the string road's string or the
/// predicate road's 0/1. The conversion happens INSIDE [`eval_answer`], where
/// the engine context (and its tree view) is still alive.
enum Answer {
    Str(String),
    Pred(c_int),
}

/// The shared road after the guards: copy-IN the input doc, map `ctxt->node`
/// and the in-scope namespace list, build the engine context and evaluate.
/// `is_predicate` picks the conversion: the string road converts to a string
/// (`xmlXPathConvertString`, templates.c:155-156), the predicate road to 0/1
/// (`xmlXPathEvalPredicate`, xpath.c:13955-13974). `Err` = the C's NULL/0 +
/// STOPPED shape (templates.c:98/:166).
///
/// # Safety
///
/// `ctxt` is a live context with a non-NULL `inst` (the guards already ran);
/// `source` is the comp expr's source; `nsList` is NULL or an array of `nsNr`
/// live `xmlNsPtr` the caller owns for the whole call.
unsafe fn eval_answer(
    ctxt: *mut XsltTransformContext,
    source: &Source,
    nsNr: c_int,
    nsList: *mut *mut XmlNs,
    is_predicate: bool,
) -> Result<Answer, ()> {
    // SAFETY: `ctxt` is a live context with a non-NULL `inst` (the guards
    // already ran), so every field read below is valid; `nsList` is NULL or an
    // array of `nsNr` live `xmlNsPtr` the caller owns for the whole call.
    unsafe {
        // Names in a pattern were bound when libxml2 compiled it.
        let ns_map = source.prefixes.clone().or_else(|| ns_list(nsNr, nsList));
        let source = source.text.as_str();
        // During a run the expression sees the run's variables, keys and position.
        if crate::live::mirror_ctxt() == Some(ctxt)
            && let Some(ctx) = crate::live::live_context()
        {
            let node = crate::foreign::engine_node(ctx, (*ctxt).style, (*ctxt).node)
                .unwrap_or_else(|| ctx.node.get());
            return answer(ctx, Some(node), source, ns_map.as_ref(), is_predicate);
        }
        // The document of the XPath context, which a context keeps when its `document` is gone. A throwaway copy-IN,
        // never the transform's.
        let xpath = (*ctxt).xpathCtxt.cast::<XmlXPathContext>();
        let host_doc = if !xpath.is_null() && !(*xpath).doc.is_null() {
            (*xpath).doc
        } else if !(*ctxt).document.is_null() {
            (*(*ctxt).document).doc
        } else {
            core::ptr::null_mut()
        };
        let mut copied = if host_doc.is_null() {
            None
        } else {
            // SAFETY: `host_doc` is the host's live doc the caller owns;
            // copy_in only READS it.
            crate::copyin::copy_in(host_doc)
        };
        let host_node = (*ctxt).node;
        let find = |c: &crate::copyin::CopiedDoc| {
            c.arena_node(host_node)
                .or_else(|| c.arena_attr_node(host_node.cast()))
        };
        let mut known = copied.as_ref().and_then(find);
        if known.is_none()
            && !host_node.is_null()
            && let Some(copied) = &mut copied
            && copied.add_apart(host_node)
        {
            known = find(copied);
        }
        // A node of another tree brings that tree along.
        let other = if known.is_some() || host_node.is_null() {
            None
        } else {
            Some(crate::copyin::copy_in_around(host_node).ok_or(())?)
        };
        let arena = match copied {
            Some(c) => c.into_doc(),
            None => safexslt::tree::Document::new(),
        };
        let engine = match crate::stylesheet::lookup_engine((*ctxt).style) {
            Some(e) => e,
            None => return Err(()),
        };
        // What the expression reports goes to the handlers of the host, as it does in a run.
        let _handlers = crate::errhook::ContextSinks::of(ctxt as usize);
        if !variables_exist(ctxt, source, ns_map.as_ref()) {
            return Err(());
        }
        let ctx = crate::globals::context_outside_run(ctxt, &engine, &arena).ok_or(())?;
        let (size, position) = positions(ctxt);
        ctx.context_size.set(size);
        ctx.proximity_position.set(position);
        let node = match other {
            None => known,
            Some(other) => {
                let local = find(&other).ok_or(())?;
                let tree = ctx.register_foreign_document(other.into_doc());
                Some(safexslt::tree::NodeId::new(tree, local.node))
            }
        };
        answer(&ctx, node, source, ns_map.as_ref(), is_predicate)
    }
}

/// The caller's namespace list as a table; the first entry of a prefix wins
/// (`xmlXPathNsLookup`, xpath.c:5135-5157).
///
/// # Safety
///
/// `list` is NULL or an array of `count` live declarations.
unsafe fn ns_list(count: c_int, list: *mut *mut XmlNs) -> Option<BTreeMap<String, String>> {
    if count <= 0 || list.is_null() {
        return None;
    }
    let mut map = BTreeMap::new();
    for i in 0..usize::try_from(count).unwrap_or(0) {
        // SAFETY: the contract above.
        unsafe {
            let ns = *list.add(i);
            if !ns.is_null() && !(*ns).prefix.is_null() && !(*ns).href.is_null() {
                map.entry(c_to_string((*ns).prefix.cast::<c_char>()))
                    .or_insert_with(|| c_to_string((*ns).href.cast::<c_char>()));
            }
        }
    }
    Some(map)
}

/// Report that the context has no instruction, which makes it fail.
///
/// # Safety
///
/// `ctxt` is live.
unsafe fn no_instruction(ctxt: *mut XsltTransformContext, text: &[u8]) {
    // SAFETY: the contract above.
    unsafe {
        let none = core::ptr::null_mut();
        crate::errhook::transform_error(ctxt, core::ptr::null_mut(), none, text);
        if (*ctxt).state == XSLT_STATE_OK {
            (*ctxt).state = XSLT_STATE_ERROR;
        }
    }
}

/// The size and the position that the context has. A new one has -1 for both (xpath.c:6122-6123).
///
/// # Safety
///
/// `ctxt` is live.
pub(crate) unsafe fn positions(ctxt: *mut XsltTransformContext) -> (usize, usize) {
    let known = |n: c_int| usize::try_from(n).unwrap_or(NO_POSITION);
    // SAFETY: the contract above; the XPath context belongs to the context.
    unsafe {
        let xpath = (*ctxt).xpathCtxt.cast::<XmlXPathContext>();
        if xpath.is_null() {
            return (NO_POSITION, NO_POSITION);
        }
        (
            known((*xpath).contextSize),
            known((*xpath).proximityPosition),
        )
    }
}

/// Does the context have the variables of the expression? Outside a run the stylesheet's own do not exist before the
/// host had them evaluated (`xsltEvalGlobalVariables`). The first one that is missing is reported.
///
/// # Safety
///
/// `ctxt` is live.
unsafe fn variables_exist(
    ctxt: *mut XsltTransformContext,
    source: &str,
    ns: Option<&BTreeMap<String, String>>,
) -> bool {
    for (prefix, name) in safexslt::runtime::variables_of(source) {
        let uri = match &prefix {
            None => None,
            Some(prefix) => match ns.and_then(|ns| ns.get(prefix)) {
                Some(uri) => std::ffi::CString::new(uri.as_str()).ok(),
                None => return true,
            },
        };
        let Ok(local) = std::ffi::CString::new(name) else {
            return true;
        };
        let uri = uri.as_ref().map_or(core::ptr::null(), |uri| uri.as_ptr());
        // SAFETY: the contract above; the names live for the call, and the answer is ours.
        unsafe {
            let value = crate::xsltfuncs::variable(ctxt, local.as_ptr().cast(), uri.cast(), true);
            if value.is_null() {
                safexslt::runtime::report_xpath_error("Undefined variable");
                return false;
            }
            crate::libxml2::xmlXPathFreeObject(value.cast());
        }
    }
    true
}

/// Evaluate at `node` and convert while the context can still read the nodes' text.
fn answer(
    ctx: &safexslt::runtime::TransformContext<'_>,
    node: Option<safexslt::tree::NodeId>,
    source: &str,
    ns: Option<&BTreeMap<String, String>>,
    is_predicate: bool,
) -> Result<Answer, ()> {
    let value = ctx.eval_host_xpath(node, source, ns).map_err(|_| ())?;
    Ok(if is_predicate {
        Answer::Pred(predicate_truth(&value, ctx.proximity_position.get()))
    } else {
        Answer::Str(value.as_string(&|n| ctx.host_node_string(n)))
    })
}

/// `xmlXPathEvalPredicate` (xpath.c:13955-13974): BOOLEAN → boolval; NUMBER →
/// `floatval == proximityPosition`; NODESET/XSLT_TREE → non-empty; STRING →
/// non-empty; the rest (UNDEFINED, USERS) → 0.
fn predicate_truth(value: &Value, proximity: usize) -> c_int {
    match value {
        Value::Bool(b) => *b as c_int,
        Value::Number(n) => i32::from(is_position(*n, proximity)),
        Value::Nodes(ns) | Value::Rtf(ns) => i32::from(!ns.is_empty()),
        Value::Str(s) => i32::from(!s.is_empty()),
        Value::External(_) => 0,
    }
}

/// `xsltEvalXPathString` (templates.c:192-194) — the plain road: no in-scope
/// namespace list (nsList NULL, nsNr 0), so the C's `xmlXPathNsLookup` falls
/// through to the (always-NULL) nsHash and only the evaluator's `xml` special
/// case answers a prefix.
///
/// # Safety
///
/// `ctxt` is NULL or a live context [`crate::context::new_transform_context`]
/// handed back and not yet freed; `comp` is NULL or a live comp expr the host's
/// libxml2 built and keeps alive. The answer is libxml2 memory (an `xmlStrdup`
/// block) the host frees with `xmlFree`.
pub unsafe fn eval_xslt_xpath_string(
    ctxt: *mut XsltTransformContext,
    comp: *mut XmlXPathCompExpr,
) -> *mut XmlChar {
    // templates.c:193 — the plain road IS the Ns road with 0 / NULL.
    // SAFETY: `ctxt`/`comp` are NULL or live per the contract above; the Ns
    // road's own guards run inside it.
    unsafe { eval_xslt_xpath_string_ns(ctxt, comp, 0, core::ptr::null_mut()) }
}

/// `xsltEvalXPathStringNs` (templates.c:126-179) — the expression evaluated at
/// `ctxt->node` with the caller's in-scope namespace list.
///
/// # Safety
///
/// `ctxt` is NULL or a live context the host owns; `comp` is NULL or a live
/// comp expr; `nsList` is NULL or an array of `nsNr` live `xmlNsPtr` the caller
/// owns for the whole call. The answer is libxml2 memory the host frees with
/// `xmlFree`.
pub unsafe fn eval_xslt_xpath_string_ns(
    ctxt: *mut XsltTransformContext,
    comp: *mut XmlXPathCompExpr,
    nsNr: c_int,
    nsList: *mut *mut XmlNs,
) -> *mut XmlChar {
    if ctxt.is_null() {
        // templates.c:136-140 — the guard; `xsltTransformError(NULL)` does
        // nothing (xsltutils.c:763-764), so NULL answers NULL, no state change.
        return core::ptr::null_mut();
    }
    // SAFETY: `ctxt` is live per the contract above.
    unsafe {
        if (*ctxt).inst.is_null() {
            // templates.c:136-140.
            no_instruction(ctxt, b"xsltEvalXPathStringNs: No context or instruction\n");
            return core::ptr::null_mut();
        }
        let source = match crate::compexpr::source(comp) {
            Some(s) => s,
            None => {
                // A NULL comp (or one without a source): libxml2's
                // `xmlXPathCompiledEval(NULL)` answers NULL silently
                // (xpath.c:11931-11932) → templates.c:166 STOPPED.
                (*ctxt).state = XSLT_STATE_STOPPED;
                return core::ptr::null_mut();
            }
        };
        match eval_answer(ctxt, &source, nsNr, nsList, false) {
            Ok(Answer::Str(s)) => {
                // The C STEALS the object's stringval (templates.c:158-159); the
                // host frees it with `xmlFree` (utils.c:21). `xmlStrdup` stops at
                // the first NUL, so the Vec carries its own NUL (the -b-2-a
                // lesson: an unterminated pointer reads past the allocation).
                let mut bytes: Vec<u8> = s.bytes().take_while(|&b| b != 0).collect();
                bytes.push(0);
                // `bytes` is a NUL-terminated buffer we own; `xmlStrdup` copies
                // it into libxml2 memory the host frees. The call is
                // already inside the enclosing `unsafe` block.
                xmlStrdup(bytes.as_ptr().cast::<XmlChar>())
            }
            // Dead: `is_predicate` is false, so `Answer::Pred` never arrives.
            Ok(Answer::Pred(_)) => core::ptr::null_mut(),
            Err(_) => {
                // templates.c:165-167 — NULL result → STOPPED, no message.
                (*ctxt).state = XSLT_STATE_STOPPED;
                core::ptr::null_mut()
            }
        }
    }
}

/// `xsltEvalXPathPredicate` (templates.c:57-110) — the expression evaluated at
/// `ctxt->node` and converted to a 0/1 predicate truth (`xmlXPathEvalPredicate`,
/// xpath.c:13955-13974). NOTE the argument order: `nsList` FIRST, then `nsNr`
/// (templates.h:24-27) — the OPPOSITE of `xsltEvalXPathStringNs`.
///
/// # Safety
///
/// `ctxt` is NULL or a live context the host owns; `comp` is NULL or a live
/// comp expr; `nsList` is NULL or an array of `nsNr` live `xmlNsPtr` the caller
/// owns for the whole call.
pub unsafe fn eval_xslt_xpath_predicate(
    ctxt: *mut XsltTransformContext,
    comp: *mut XmlXPathCompExpr,
    nsList: *mut *mut XmlNs,
    nsNr: c_int,
) -> c_int {
    if ctxt.is_null() {
        // templates.c:67-71 — the guard; `xsltTransformError(NULL)` does
        // nothing (xsltutils.c:763-764), so 0 answers 0, no state change.
        return 0;
    }
    // SAFETY: `ctxt` is live per the contract above.
    unsafe {
        if (*ctxt).inst.is_null() {
            // templates.c:67-71.
            no_instruction(ctxt, b"xsltEvalXPathPredicate: No context or instruction\n");
            return 0;
        }
        let source = match crate::compexpr::source(comp) {
            Some(s) => s,
            None => {
                // templates.c:93-100 — NULL comp → `xmlXPathCompiledEval(NULL)`
                // answers NULL silently → STOPPED, ret 0.
                (*ctxt).state = XSLT_STATE_STOPPED;
                return 0;
            }
        };
        match eval_answer(ctxt, &source, nsNr, nsList, true) {
            Ok(Answer::Pred(v)) => v,
            // Dead: `is_predicate` is true, so `Answer::Str` never arrives.
            Ok(Answer::Str(_)) => 0,
            Err(_) => {
                // templates.c:93-100 — NULL result → STOPPED, ret 0.
                (*ctxt).state = XSLT_STATE_STOPPED;
                0
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::{free_transform_context, new_transform_context};
    use crate::libxml2::{
        XmlDoc, xmlAddChild, xmlDocSetRootElement, xmlFree, xmlFreeDoc, xmlMalloc, xmlNewDoc,
        xmlNewDocNode, xmlNewNs, xmlNewProp, xmlSetNs,
    };
    use crate::stylesheet::{free_stylesheet, parse_stylesheet_doc};
    use core::ffi::c_void;
    use std::ffi::CStr;

    fn cz(s: &CStr) -> *const XmlChar {
        s.as_ptr().cast::<XmlChar>()
    }

    /// A minimal `<xsl:stylesheet version='1.0' xmlns:xsl='...'>` doc with one
    /// `xsl:variable name='g' select='5'/>` — the globals.rs shape, assembled by
    /// hand because the parser is banned. Returns the doc; the
    /// caller keeps it (parse takes it on success, free_stylesheet releases it).
    fn style_doc() -> *mut XmlDoc {
        // SAFETY: we own the doc; parse_stylesheet_doc takes it on success.
        unsafe {
            let doc = xmlNewDoc(cz(c"1.0"));
            assert!(!doc.is_null());
            let root = xmlNewDocNode(
                doc,
                core::ptr::null_mut(),
                cz(c"stylesheet"),
                core::ptr::null(),
            );
            assert!(!root.is_null());
            let xsl = xmlNewNs(
                root,
                cz(c"http://www.w3.org/1999/XSL/Transform"),
                cz(c"xsl"),
            );
            assert!(!xsl.is_null());
            xmlSetNs(root, xsl);
            assert!(!xmlNewProp(root, cz(c"version"), cz(c"1.0")).is_null());
            let var = xmlNewDocNode(doc, xsl, cz(c"variable"), core::ptr::null());
            assert!(!var.is_null());
            assert!(!xmlNewProp(var, cz(c"name"), cz(c"g")).is_null());
            assert!(!xmlNewProp(var, cz(c"select"), cz(c"5")).is_null());
            assert!(!xmlAddChild(root, var).is_null());
            let templ = xmlNewDocNode(doc, xsl, cz(c"template"), core::ptr::null());
            assert!(!templ.is_null());
            assert!(!xmlNewProp(templ, cz(c"match"), cz(c"/")).is_null());
            assert!(!xmlAddChild(root, templ).is_null());
            xmlDocSetRootElement(doc, root);
            (*doc).URL = xmlStrdup(cz(c"style.xsl")) as *const XmlChar;
            doc
        }
    }

    /// A minimal input document `<r/>` — the caller KEEPS it.
    fn input_doc() -> *mut XmlDoc {
        // SAFETY: we own the doc; the caller frees it.
        unsafe {
            let doc = xmlNewDoc(cz(c"1.0"));
            assert!(!doc.is_null());
            let root = xmlNewDocNode(doc, core::ptr::null_mut(), cz(c"r"), core::ptr::null());
            assert!(!root.is_null());
            xmlDocSetRootElement(doc, root);
            doc
        }
    }

    /// A hand-built comp expr carrying `source` as its `expr` field — the shape
    /// libxml2's `xmlXPathCompile` produces (xpath.c:14247 stores the source).
    /// The parser/compile roads are banned for us, so the test stands in for the
    /// host's compile; the REAL pin is the difftest case (utils.c compiles with
    /// the real libxml2). The block is libxml2 memory; the caller frees it.
    fn fake_comp(source: &CStr) -> *mut XmlXPathCompExpr {
        // SAFETY: xmlMalloc is libxml2's allocator; the block is
        // zeroed then `expr` is set to an xmlStrdup'd source.
        unsafe {
            let size = core::mem::size_of::<XmlXPathCompExpr>();
            let raw = xmlMalloc(size).cast::<XmlXPathCompExpr>();
            assert!(!raw.is_null());
            core::ptr::write_bytes(raw.cast::<u8>(), 0, size);
            (*raw).expr = xmlStrdup(source.as_ptr().cast::<XmlChar>());
            raw
        }
    }

    /// utils.c:21-22's own shape: a stylesheet with `$g=5`, a context over
    /// `<r/>`, `c->node = r`, `c->inst = <stylesheet root>`; then
    /// `concat($g, name(/*))` → "5r" and `$g > 4` → 1.
    #[test]
    fn the_utils_round_trip_answers_the_judge() {
        let _guard = crate::apply::tests::lock();
        // SAFETY: we own the docs, the style and the context for the whole
        // call; the stylesheet takes the style doc.
        unsafe {
            let sdoc = style_doc();
            let style = parse_stylesheet_doc(sdoc);
            assert!(!style.is_null());
            let input = input_doc();
            let ctxt = new_transform_context(style, input);
            assert!(!ctxt.is_null());
            let r = (*input).children; // the input root element
            assert!(!r.is_null());
            // Before the host has them evaluated there is no $g.
            crate::globals::make_hash(ctxt);
            assert_eq!(crate::globals::eval_global_variables(ctxt), 0);
            (*ctxt).node = r;
            (*ctxt).inst = (*sdoc).children; // the stylesheet root, non-NULL
            // utils.c:21 — `eval 5r`.
            let e = fake_comp(c"concat($g, name(/*))");
            let v = eval_xslt_xpath_string(ctxt, e);
            assert!(!v.is_null(), "the string road must answer");
            assert_eq!(
                CStr::from_ptr(v.cast::<c_char>()).to_bytes(),
                b"5r",
                "concat($g, name(/*)) = 5 + r"
            );
            xmlFree(v.cast::<c_void>());
            // utils.c:22 — `pred 1`.
            let e2 = fake_comp(c"$g > 4");
            assert_eq!(
                eval_xslt_xpath_predicate(ctxt, e2, core::ptr::null_mut(), 0),
                1
            );
            // The state stays OK (a successful eval does not flip it).
            assert_eq!((*ctxt).state, XSLT_STATE_OK);
            free_comp(e);
            free_comp(e2);
            free_transform_context(ctxt);
            xmlFreeDoc(input);
            free_stylesheet(style);
        }
    }

    /// Free a hand-built comp expr: the `expr` string, then the block (the shape
    /// `xmlXPathFreeCompExpr` runs — xpath.c:14255-14260).
    fn free_comp(comp: *mut XmlXPathCompExpr) {
        // SAFETY: the block and its `expr` came from libxml2's allocator.
        unsafe {
            if !(*comp).expr.is_null() {
                xmlFree((*comp).expr.cast::<c_void>());
            }
            xmlFree(comp.cast::<c_void>());
        }
    }

    /// templates.c:67/136 — the guards. A NULL context answers 0/NULL with NO
    /// state change (`xsltTransformError(NULL)` is a no-op). A context whose
    /// `inst` is NULL flips the state to ERROR (only when still OK) and answers
    /// 0/NULL.
    #[test]
    fn the_guards_are_libxlts_own() {
        let _guard = crate::apply::tests::lock();
        // SAFETY: NULL is exactly what the contract allows to be rejected.
        unsafe {
            assert!(eval_xslt_xpath_string(core::ptr::null_mut(), core::ptr::null_mut()).is_null());
            assert_eq!(
                eval_xslt_xpath_predicate(
                    core::ptr::null_mut(),
                    core::ptr::null_mut(),
                    core::ptr::null_mut(),
                    0
                ),
                0
            );
            // A context with a NULL `inst`: the guard fires.
            let sdoc = style_doc();
            let style = parse_stylesheet_doc(sdoc);
            assert!(!style.is_null());
            let input = input_doc();
            let ctxt = new_transform_context(style, input);
            assert!(!ctxt.is_null());
            assert!((*ctxt).inst.is_null()); // new_transform_context leaves inst NULL
            let e = fake_comp(c"1");
            assert!(eval_xslt_xpath_string(ctxt, e).is_null());
            assert_eq!((*ctxt).state, XSLT_STATE_ERROR);
            assert_eq!(
                eval_xslt_xpath_predicate(ctxt, e, core::ptr::null_mut(), 0),
                0
            );
            // The state was already ERROR, so a second guard does NOT re-flip
            // (xsltutils.c:770-772: only when still OK).
            assert_eq!((*ctxt).state, XSLT_STATE_ERROR);
            free_comp(e);
            free_transform_context(ctxt);
            xmlFreeDoc(input);
            free_stylesheet(style);
        }
    }

    /// A NULL comp (or one without a source) answers the STOPPED shape: NULL/0
    /// and `state = STOPPED` (templates.c:98/:166 — `xmlXPathCompiledEval(NULL)`
    /// answers NULL silently).
    #[test]
    fn a_null_comp_stops_the_context() {
        let _guard = crate::apply::tests::lock();
        // SAFETY: we own the docs, the style and the context for the whole call.
        unsafe {
            let sdoc = style_doc();
            let style = parse_stylesheet_doc(sdoc);
            assert!(!style.is_null());
            let input = input_doc();
            let ctxt = new_transform_context(style, input);
            assert!(!ctxt.is_null());
            (*ctxt).node = (*input).children;
            (*ctxt).inst = (*sdoc).children;
            assert!(eval_xslt_xpath_string(ctxt, core::ptr::null_mut()).is_null());
            assert_eq!((*ctxt).state, XSLT_STATE_STOPPED);
            assert_eq!(
                eval_xslt_xpath_predicate(ctxt, core::ptr::null_mut(), core::ptr::null_mut(), 0),
                0
            );
            assert_eq!((*ctxt).state, XSLT_STATE_STOPPED);
            free_transform_context(ctxt);
            xmlFreeDoc(input);
            free_stylesheet(style);
        }
    }

    /// The Ns road resolves a prefix through the caller's list (the plain road
    /// leaves the resolver EMPTY — `style->nsHash` is always NULL).
    #[test]
    fn the_ns_list_is_the_only_prefix_source() {
        let _guard = crate::apply::tests::lock();
        // SAFETY: we own the docs, the style and the context for the whole call.
        unsafe {
            let sdoc = style_doc();
            let style = parse_stylesheet_doc(sdoc);
            assert!(!style.is_null());
            let input = input_doc();
            let ctxt = new_transform_context(style, input);
            assert!(!ctxt.is_null());
            (*ctxt).node = (*input).children;
            (*ctxt).inst = (*sdoc).children;
            // A declaration the expression's prefix resolves through.
            let p = xmlNewNs((*input).children, cz(c"urn:p"), cz(c"p"));
            assert!(!p.is_null());
            let mut list = [p];
            let e = fake_comp(c"count(//p:a)");
            // The plain road: the resolver is EMPTY, so `p:a` is unbound → the
            // expression fails → NULL + STOPPED.
            assert!(eval_xslt_xpath_string(ctxt, e).is_null());
            assert_eq!((*ctxt).state, XSLT_STATE_STOPPED);
            // The Ns road: the list answers the prefix (no p:a element, so the
            // count is 0 — a resolved prefix, not an error).
            let v = eval_xslt_xpath_string_ns(ctxt, e, 1, list.as_mut_ptr());
            assert!(!v.is_null(), "the Ns road must resolve the prefix");
            assert_eq!(
                CStr::from_ptr(v.cast::<c_char>()).to_bytes(),
                b"0",
                "count(//p:a) = 0 (no p:a element)"
            );
            xmlFree(v.cast::<c_void>());
            free_comp(e);
            free_transform_context(ctxt);
            xmlFreeDoc(input);
            free_stylesheet(style);
        }
    }
}
