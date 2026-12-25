//! The compiled-pattern exports: `xsltCompilePattern` (pattern.c:2005-2010 —
//! `xsltCompilePatternInternal` with `novar=0`), `xsltTestCompMatchList`
//! (:1131-1145) and `xsltFreeCompMatchList` (:210-219).
//!
//! WHERE THE LIST LIVES: the engine's compiled alternatives ride an opaque Rust
//! `Box` — the host only ever hands the pointer back to
//! [`free_xslt_comp_match_list`], never to libxml2's allocator, so the host's
//! live-block count stays 0. `xsltCompMatchPtr` has no mirror: the host treats
//! it as an opaque pointer (`*mut c_void`).
//!
//! THE COMPILE road copies the host doc IN ([`copyin`]): the engine's pattern
//! compiler walks up from `node` for the ns scope (pattern.c:1895's
//! `xmlGetNsList`) and the failure payload's context line reads the node's
//! URL/line/name (xsltutils.c:687-699). `novar` is 0 here (pattern.c:2009), so
//! `$var` references compile.
//!
//! THE EVAL road asks the running transform when a callback calls. Otherwise it maps the host node through the copy-IN of `node->doc` — the
//! doc a doc node (points at itself, tree.c:1186), an element/text node and an
//! attribute (tree.c:1902) all carry at the SAME `_xmlNode`/`_xmlAttr` offset —
//! and asks a context of its own. The size and the position
//! come from the context's OWN xpathCtxt: a walk keeps them current
//! (transform.c:1996-1997), and outside one there are none (-1, xpath.c:6122-6123).
//!
//! WHAT IS NOT HERE (filed follow-ups):
//! * a `node` at compile time that its document does not have falls back to the arena root —
//!   the C walks up from the real node, so the ns scope would differ;
//! * `$var` before a run finds the stylesheet's variable, which C does not have yet;

use core::ffi::{c_char, c_int, c_void};

use safexslt::pattern::{CompiledPattern, PatOp, compile_pattern, compile_pattern_without_element};
use safexslt::runtime::TransformContext;
use safexslt::tree::{Document, NodeId};

use crate::apply::{XSLT_STATE_STOPPED, c_to_string};
use crate::copyin::{copy_in, copy_in_around, stands_in_document};
use crate::errhook::route_compile_lines;
use crate::libxml2::{XML_ATTRIBUTE_NODE, XML_NAMESPACE_DECL, XmlAttr, XmlChar, XmlDoc, XmlNode};
use crate::libxslt::{XsltStylesheet, XsltTransformContext};

/// A compiled pattern list — the host's opaque `xsltCompMatchPtr`.
struct HostPattern {
    /// The engine's compiled alternatives, in scan order (the C chains them
    /// with `next`, pattern.c:1878-1886).
    comps: Vec<CompiledPattern>,
}

/// `xsltCompilePattern` (pattern.c:2005-2010): compile `pattern` against the
/// host doc, with `node` giving the ns scope (pattern.c:1895). The answer is an
/// opaque list the host frees ONLY through [`free_xslt_comp_match_list`], or
/// NULL on every failure road (a NULL pattern, a failing alternative, an empty
/// alternative, a wholly empty pattern).
///
/// # Safety
///
/// `pattern` is NULL or a NUL-terminated string the caller owns for the whole
/// call; `doc` is NULL or a live host doc; `node` is NULL or a live node of a
/// doc the host owns; `style` is NULL or a live stylesheet. A failing road
/// increments `style->errors` when `style` is non-NULL (pattern.c:1919/:1974).
pub unsafe fn compile_xslt_pattern(
    pattern: *const XmlChar,
    doc: *mut XmlDoc,
    node: *mut XmlNode,
    style: *mut XsltStylesheet,
) -> *mut c_void {
    if pattern.is_null() {
        // pattern.c:1837-1841 — a NULL pattern answers NULL without errors++.
        // SAFETY: the contract above.
        unsafe { no_pattern(node) };
        return core::ptr::null_mut();
    }
    // SAFETY: `pattern` is live per the contract above.
    let text = unsafe { c_to_string(pattern.cast::<c_char>()) };
    // The host doc: copy-IN for the ns scope walk and the payload's context. Both start at the node, which may be
    // in another document than `doc` (`xmlGetNsList` reads only the node, tree.c).
    // SAFETY: both are NULL or live per the contract; copy_in only READS.
    let copied = unsafe {
        if node.is_null() {
            copy_in(doc)
        } else {
            copy_in_around(node)
        }
    };
    // doc NULL: `xmlGetNsList(NULL, node)` answers NULL (tree.c), so the ns
    // scope is empty — an empty arena document models that.
    let empty = Document::new();
    let arena: &Document = match copied.as_ref() {
        Some(c) => c.doc(),
        None => &empty,
    };
    // `node` mapped through the copy-IN; a NULL or foreign node falls back to
    // the arena root (the C walks up from the real node — filed follow-up).
    let elem = match copied.as_ref().and_then(|c| c.arena_node(node)) {
        Some(id) => id,
        None => arena.root(),
    };
    let compiled = if node.is_null() {
        compile_pattern_without_element(&text)
    } else {
        compile_pattern(&text, arena, elem, false, None)
    };
    match compiled {
        Ok(Some(comps)) => {
            // The Box is ours; the host hands the pointer back to
            // free_xslt_comp_match_list, which reconstructs it. No libxml2
            // allocation, so the host's live-block count stays 0.
            Box::into_raw(Box::new(HostPattern { comps })) as *mut c_void
        }
        // The EMPTY-alternative road (pattern.c:1873-1877): NULL WITHOUT errors++.
        Ok(None) => {
            // SAFETY: the contract above.
            unsafe { no_pattern(node) };
            core::ptr::null_mut()
        }
        Err(e) => {
            // pattern.c:1916-1920 / :1971-1975 — the failure lines through the
            // GENERIC handler ONLY (ctxt is NULL at compile, so xsltutils.c:
            // 766-777 always takes the generic symbols), then errors++ when the
            // host passed a style.
            let mut payload = e.verbatim().to_string();
            if style.is_null() {
                // Without a stylesheet it is no "compilation error" (xsltutils.c:724-731).
                payload = payload.replace("compilation error: file", "error: file");
            }
            if !payload.is_empty() {
                route_compile_lines(&[payload]);
            }
            if !style.is_null() {
                // SAFETY: `style` is live per the contract above.
                unsafe {
                    (*style).errors += 1;
                }
            }
            core::ptr::null_mut()
        }
    }
}

/// Report that there is no pattern, for the element `node`.
///
/// # Safety
///
/// `node` is NULL or live.
unsafe fn no_pattern(node: *mut XmlNode) {
    let none = core::ptr::null_mut();
    let text = b"xsltCompilePattern : NULL pattern\n";
    // SAFETY: the contract above; without a context the generic handler gets the text.
    unsafe { crate::errhook::transform_error(none, core::ptr::null_mut(), node, text) }
}

/// `xsltTestCompMatchList` (pattern.c:1131-1145): test whether `node` matches
/// ANY pattern in the list — the first `1` wins, else `0`; a NULL ctxt or node
/// answers -1, a NULL comp answers 0 (the C's while loop never runs).
///
/// # Safety
///
/// `ctxt` is NULL or a live context [`crate::context::new_transform_context`]
/// handed back and not yet freed; `node` is NULL or a live node of a doc the
/// host owns; `comp` is NULL or a list returned by [`compile_xslt_pattern`] and
/// not yet freed.
pub unsafe fn test_xslt_comp_match_list(
    ctxt: *mut XsltTransformContext,
    node: *mut XmlNode,
    comp: *mut c_void,
) -> c_int {
    if ctxt.is_null() || node.is_null() {
        // pattern.c:1136-1137 — the guard answers -1.
        return -1;
    }
    if comp.is_null() {
        // pattern.c:1138 — the while loop never runs → 0.
        return 0;
    }
    // SAFETY: the contract above; every kind of node has its type at the same place.
    if unsafe { (*node).type_ } == XML_NAMESPACE_DECL {
        // No step matches one, and it is a shorter record without a document (pattern.c:560-1090).
        return 0;
    }
    // SAFETY: `ctxt` and `node` are live per the contract above; `comp` is a
    // live HostPattern the host got from compile_xslt_pattern and keeps.
    unsafe {
        let host = &*(comp as *const HostPattern);
        // In a callback of a run the pattern sees the run's variables and keys.
        let running = crate::pump::on_worker(|| {
            if crate::live::mirror_ctxt() != Some(ctxt) {
                return None;
            }
            let ctx = crate::live::live_context()?;
            let id = crate::foreign::engine_node(ctx, (*ctxt).style, node)?;
            Some(test(ctx, ctxt, id, host))
        });
        if let Some(answer) = running {
            return answer;
        }
        // The node's doc: a doc node's `doc` points at itself (tree.c:1186),
        // an element/text node's at its document, an attribute's at its
        // document (tree.c:1902) — the same offset in _xmlNode/_xmlAttr.
        let copied = copy_in_around(node);
        let relative;
        let host = if stands_in_document(node) {
            host
        } else {
            relative = without_root(host);
            &relative
        };
        let node_id = match (*node).type_ == XML_ATTRIBUTE_NODE {
            true => copied
                .as_ref()
                .and_then(|c| c.arena_attr_node(node.cast::<XmlAttr>())),
            false => copied.as_ref().and_then(|c| c.arena_node(node)),
        };
        let node_id = match node_id {
            Some(id) => id,
            None => return 0,
        };
        let arena = match copied {
            Some(c) => c.into_doc(),
            None => return 0,
        };
        let Some(engine) = crate::stylesheet::lookup_engine((*ctxt).style) else {
            return 0;
        };
        // What the pattern reports goes to the handlers of the host, as it does in a run.
        let _handlers = crate::errhook::ContextSinks::of(ctxt as usize);
        let Some(ctx) = crate::globals::context_outside_run(ctxt, &engine, &arena) else {
            return 0;
        };
        ctx.node.set(node_id);
        test(&ctx, ctxt, node_id, host)
    }
}

/// Test a node the engine has, with the position of the context: a walk keeps it current (transform.c:1996-1997).
///
/// # Safety
///
/// `ctxt` is live.
unsafe fn test(
    ctx: &TransformContext<'_>,
    ctxt: *mut XsltTransformContext,
    node: NodeId,
    host: &HostPattern,
) -> c_int {
    // SAFETY: the contract above.
    unsafe {
        let (size, position) = crate::xpatheval::positions(ctxt);
        let (matches, failed) = ctx.host_pattern_matches(node, &host.comps, size, position);
        if failed {
            // `xsltEvalXPathPredicate` stops the context and answers 0 (templates.c:93-100); the list goes on.
            (*ctxt).state = XSLT_STATE_STOPPED;
        }
        c_int::from(matches)
    }
}

/// The pattern without the alternatives that start at the document, for a node that stands in none: in C the topmost
/// node has no parent then (pattern.c:993-1000).
fn without_root(host: &HostPattern) -> HostPattern {
    let absolute = |comp: &&CompiledPattern| comp.steps.iter().any(|step| step.op == PatOp::Root);
    let comps = host.comps.iter().filter(|comp| !absolute(comp));
    HostPattern {
        comps: comps.cloned().collect(),
    }
}

/// `xsltFreeCompMatchList` (pattern.c:210-219): release a list returned by
/// [`compile_xslt_pattern`]; a NULL pointer is a no-op (the C's while loop
/// never runs).
///
/// # Safety
///
/// `comp` is NULL or a list returned by [`compile_xslt_pattern`] that has not
/// been freed yet. It must NEVER be freed through libxml2's allocator — the
/// list is Rust memory.
pub unsafe fn free_xslt_comp_match_list(comp: *mut c_void) {
    if comp.is_null() {
        return;
    }
    // SAFETY: `comp` is a live HostPattern per the contract above; the Box is
    // reconstructed exactly once (the host must not free it twice).
    unsafe {
        drop(Box::from_raw(comp as *mut HostPattern));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::{free_transform_context, new_transform_context};
    use crate::libxml2::{
        xmlAddChild, xmlDocSetRootElement, xmlFreeDoc, xmlNewDoc, xmlNewDocNode, xmlNewDocText,
        xmlNewNs, xmlNewProp, xmlSetNs,
    };
    use crate::stylesheet::{free_stylesheet, parse_stylesheet_doc};
    use std::ffi::CStr;

    fn cz(s: &CStr) -> *const XmlChar {
        s.as_ptr().cast::<XmlChar>()
    }

    /// A minimal `<xsl:stylesheet version='1.0' xmlns:xsl='...'>` with one
    /// `<xsl:template match='/'/>` — the shape the difftest case hands in,
    /// assembled by hand because the parser is banned. The caller
    /// keeps it; parse takes it on success.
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
            let templ = xmlNewDocNode(doc, xsl, cz(c"template"), core::ptr::null());
            assert!(!templ.is_null());
            assert!(!xmlNewProp(templ, cz(c"match"), cz(c"/")).is_null());
            assert!(!xmlAddChild(root, templ).is_null());
            xmlDocSetRootElement(doc, root);
            doc
        }
    }

    /// The difftest case's input document `<a x='1'><b><c>t</c></b></a>`, built
    /// by hand (the parser is banned). Every node carries `doc` (xmlNewDocNode
    /// sets it, tree.c:2429; xmlAddChild re-links it, tree.c:3391-3393; the
    /// attribute gets it from its parent, tree.c:1902). The caller keeps it and
    /// frees it with xmlFreeDoc.
    fn input_doc() -> *mut XmlDoc {
        // SAFETY: we own the doc; the caller frees it.
        unsafe {
            let doc = xmlNewDoc(cz(c"1.0"));
            assert!(!doc.is_null());
            let a = xmlNewDocNode(doc, core::ptr::null_mut(), cz(c"a"), core::ptr::null());
            assert!(!a.is_null());
            assert!(!xmlNewProp(a, cz(c"x"), cz(c"1")).is_null());
            let b = xmlNewDocNode(doc, core::ptr::null_mut(), cz(c"b"), core::ptr::null());
            assert!(!xmlAddChild(a, b).is_null());
            let c = xmlNewDocNode(doc, core::ptr::null_mut(), cz(c"c"), core::ptr::null());
            assert!(!xmlAddChild(b, c).is_null());
            let t = xmlNewDocText(doc, cz(c"t"));
            assert!(!xmlAddChild(c, t).is_null());
            xmlDocSetRootElement(doc, a);
            doc
        }
    }

    /// The judge's own answers (recorded from the real libxslt.dll): per
    /// pattern, the six probes in order — the doc node (`/`), `a`, `b`, `c`,
    /// the text node, and the attribute `@x`.
    const CASES: [(&CStr, [i32; 6]); 10] = [
        (c"/", [1, 0, 0, 0, 0, 0]),
        (c"a", [0, 1, 0, 0, 0, 0]),
        (c"a/b", [0, 0, 1, 0, 0, 0]),
        (c"a//c", [0, 0, 0, 1, 0, 0]),
        (c"b[2]", [0, 0, 0, 0, 0, 0]),
        (c"@x", [0, 0, 0, 0, 0, 1]),
        (c"text()", [0, 0, 0, 0, 1, 0]),
        (c"a|c", [0, 1, 0, 1, 0, 0]),
        (c"b[last()]/c", [0, 0, 0, 1, 0, 0]),
        (c"*", [0, 1, 1, 1, 0, 0]),
    ];

    /// The difftest case's own round trip: every pattern compiles, the six
    /// probes answer the judge's values, and the list frees cleanly.
    #[test]
    fn the_pattern_round_trip_answers_the_judge() {
        let _guard = crate::apply::tests::lock();
        // SAFETY: we own the docs, the style and the context for the whole
        // call; every compiled list is freed before the context dies.
        unsafe {
            let sdoc = style_doc();
            let style = parse_stylesheet_doc(sdoc);
            assert!(!style.is_null());
            let input = input_doc();
            let ctxt = new_transform_context(style, input);
            assert!(!ctxt.is_null());
            let r = (*input).children; // the root element `a`
            assert!(!r.is_null());
            let b = (*r).children; // `b`
            assert!(!b.is_null());
            let c = (*b).children; // `c`
            assert!(!c.is_null());
            let text = (*c).children; // the text node "t"
            assert!(!text.is_null());
            let attr = (*r).properties; // the attribute x="1"
            assert!(!attr.is_null());
            for (pat, want) in CASES {
                let m = compile_xslt_pattern(cz(pat), input, r, style);
                assert!(!m.is_null(), "pattern {:?} must compile", pat);
                assert_eq!(
                    test_xslt_comp_match_list(ctxt, input.cast::<XmlNode>(), m),
                    want[0],
                    "{:?} vs the doc node",
                    pat
                );
                assert_eq!(
                    test_xslt_comp_match_list(ctxt, r, m),
                    want[1],
                    "{:?} vs a",
                    pat
                );
                assert_eq!(
                    test_xslt_comp_match_list(ctxt, b, m),
                    want[2],
                    "{:?} vs b",
                    pat
                );
                assert_eq!(
                    test_xslt_comp_match_list(ctxt, c, m),
                    want[3],
                    "{:?} vs c",
                    pat
                );
                assert_eq!(
                    test_xslt_comp_match_list(ctxt, text, m),
                    want[4],
                    "{:?} vs text",
                    pat
                );
                assert_eq!(
                    test_xslt_comp_match_list(ctxt, attr.cast::<XmlNode>(), m),
                    want[5],
                    "{:?} vs @x",
                    pat
                );
                free_xslt_comp_match_list(m);
            }
            // The failure shape the difftest prints: a NULL answer.
            assert!(compile_xslt_pattern(cz(c"a["), input, r, style).is_null());
            free_transform_context(ctxt);
            xmlFreeDoc(input);
            free_stylesheet(style);
        }
    }

    /// pattern.c:1136-1137 / :1837-1841 — the guards. NULL ctxt or node → -1;
    /// NULL comp with live ctxt+node → 0; a NULL pattern → NULL with errors
    /// UNCHANGED.
    #[test]
    fn the_guards_answer_the_c_shapes() {
        let _guard = crate::apply::tests::lock();
        // SAFETY: NULL is exactly what the contract allows to be rejected; the
        // rest are owned for the whole call.
        unsafe {
            assert_eq!(
                test_xslt_comp_match_list(
                    core::ptr::null_mut(),
                    core::ptr::null_mut(),
                    core::ptr::null_mut()
                ),
                -1
            );
            let sdoc = style_doc();
            let style = parse_stylesheet_doc(sdoc);
            assert!(!style.is_null());
            let input = input_doc();
            let ctxt = new_transform_context(style, input);
            assert!(!ctxt.is_null());
            let r = (*input).children;
            // A live ctxt, a NULL node → -1.
            assert_eq!(
                test_xslt_comp_match_list(ctxt, core::ptr::null_mut(), core::ptr::null_mut()),
                -1
            );
            // A live ctxt+node, a NULL comp → 0 (the C's loop never runs).
            assert_eq!(test_xslt_comp_match_list(ctxt, r, core::ptr::null_mut()), 0);
            // A NULL pattern → NULL, errors unchanged (pattern.c:1837-1841).
            let before = (*style).errors;
            assert!(compile_xslt_pattern(core::ptr::null_mut(), input, r, style).is_null());
            assert_eq!((*style).errors, before);
            // free(NULL) is a no-op (pattern.c:214 — the loop never runs).
            free_xslt_comp_match_list(core::ptr::null_mut());
            free_transform_context(ctxt);
            xmlFreeDoc(input);
            free_stylesheet(style);
        }
    }

    /// The three failure roads move the error count the C's way:
    /// * a failing alternative (pattern.c:1916-1920) → NULL + errors++;
    /// * a wholly empty pattern (:1971-1975) → NULL + errors++;
    /// * an empty alternative (:1873-1877) → NULL WITHOUT errors++.
    #[test]
    fn the_failure_roads_move_the_error_count() {
        let _guard = crate::apply::tests::lock();
        // SAFETY: we own the docs and the style for the whole call.
        unsafe {
            let sdoc = style_doc();
            let style = parse_stylesheet_doc(sdoc);
            assert!(!style.is_null());
            let input = input_doc();
            let r = (*input).children;
            let before = (*style).errors;
            // A failing alternative: NULL + errors++.
            assert!(compile_xslt_pattern(cz(c"a["), input, r, style).is_null());
            assert_eq!((*style).errors, before + 1);
            // A wholly empty pattern: NULL + errors++.
            assert!(compile_xslt_pattern(cz(c""), input, r, style).is_null());
            assert_eq!((*style).errors, before + 2);
            // An empty alternative: NULL WITHOUT errors++.
            assert!(compile_xslt_pattern(cz(c" "), input, r, style).is_null());
            assert_eq!((*style).errors, before + 2);
            xmlFreeDoc(input);
            free_stylesheet(style);
        }
    }
}
