//! `xsltEvalAttrValueTemplate` — templates.c:412-441.
//!
//! The host-side road the ext-element callback rides (ext_element.c:6-7:
//! `xsltEvalAttrValueTemplate(c, inst, "by", NULL)` reads the instruction's AVT
//! attribute; the caller frees the result with `xmlFree`). The C's
//! shape and where each part lands:
//!
//! * :419-421 — the NULL guards: `ctxt`, `inst` or `name` NULL, or
//!   `inst->type != XML_ELEMENT_NODE` → NULL.
//! * :423-425 — `xsltGetNsProp(inst, name, ns)`: a missing attribute → NULL.
//!   `ns` NULL delegates to `xmlGetProp` (xsltutils.c:165-175, the name-only
//!   read); otherwise the 2-branch URI match.
//! * :433 — `xsltAttrTemplateValueProcessNode(ctxt, expr, inst)`: the runtime
//!   brace scan evaluated at `ctxt->node` (the walk's OWN context node,
//!   templates.c:149/:347) with the stylesheet's gathered prefix map and the
//!   SUSPENDED variable scope — the engine's `eval_attr_template` machinery
//!   (runtime.rs:8657), reached through `TransformContext::
//!   eval_host_attr_template` (the engine half).
//!
//! TWO REACH PROBLEMS, both solved the way [`crate::template`] solves them:
//!
//! * the export takes no style argument — `style` rides `(*ctxt).style`, and
//!   `inst` is a STYLESHEET node, so it goes through the registry's REVERSE
//!   table ([`crate::stylesheet::stylesheet_arena_node`]) to an arena id;
//! * the engine's context is not an argument either: it is the run's OWN,
//!   parked on this thread by the live-context channel. The ext dispatch
//!   and the host's C callback run on the SAME 64 MiB worker as the walk, so the slot is the reach.
//!   No run parked one → NULL (libxslt
//!   would evaluate against a live context; there is none here).
//!
//! The result is `xmlStrdup`'d — libxml2 memory the host frees with `xmlFree`
//! (ext_element.c:7). `Ok(None)` — a missing attribute, or a failed
//! expression whose chunk was skipped (templates.c:350-353) — answers NULL,
//! exactly like the C's `expr == NULL` and NULL `ret` arms.

use std::ffi::{CStr, CString, c_char};

use crate::libxml2::{XML_ELEMENT_NODE, XmlChar, XmlNode, xmlStrdup};
use crate::libxslt::XsltTransformContext;
use crate::stylesheet::stylesheet_arena_node;

/// The C body of `xsltEvalAttrValueTemplate` (exports.rs's export rides this).
///
/// # Safety
///
/// `ctxt` is NULL or a live `xsltTransformContextPtr` the caller owns — libxslt
/// never frees a context it was handed (transform.c:6201-6202), so the caller
/// keeps it and its `style` field is readable for the whole call. `inst` is NULL
/// or a live node of the stylesheet's HOST document, which outlives the call.
/// `name`/`ns` are NULL or NUL-terminated C strings the caller owns for the
/// whole call. A run must have parked its context on THIS thread
/// ([`crate::live`]) — otherwise the body answers NULL without evaluating.
pub unsafe fn eval_attr_value_template(
    ctxt: *mut XsltTransformContext,
    inst: *mut XmlNode,
    name: *const XmlChar,
    ns: *const XmlChar,
) -> *mut XmlChar {
    // templates.c:419-421 — the NULL guards.
    if ctxt.is_null() || inst.is_null() || name.is_null() {
        return core::ptr::null_mut();
    }
    // SAFETY: every pointer above is covered by the contract. `(*inst).type_`
    // and `(*ctxt).style` are live fields of live objects; `name`/`ns` are
    // NUL-terminated C strings the caller owns for the whole call (templates.c:
    // 423 passes them to xsltGetNsProp, which reads them); the parked context
    // is cleared before the run's context dies; the result is xmlStrdup'd
    // libxml2 memory the host frees.
    unsafe {
        // templates.c:420 — `inst->type != XML_ELEMENT_NODE` → NULL.
        if (*inst).type_ != XML_ELEMENT_NODE {
            return core::ptr::null_mut();
        }
        // xsltutils.c:165-175 — `ns == NULL` delegates to xmlGetProp (name-only
        // read, bindings ignored); `to_string_lossy` only borrows.
        let name = CStr::from_ptr(name.cast::<c_char>()).to_string_lossy();
        let ns = if ns.is_null() {
            None
        } else {
            Some(CStr::from_ptr(ns.cast::<c_char>()).to_string_lossy())
        };
        // The run's OWN context: the AVT is evaluated against the suspended
        // walk at `ctxt->node` (templates.c:347 → xsltEvalXPathStringNs). Outside
        // a run there is none.
        let Some(ctx) = crate::live::live_context() else {
            return core::ptr::null_mut();
        };
        // `inst` is a STYLESHEET node: map it through the registry's reverse
        // table (the road). An unregistered style or an unknown node
        // answers NULL — the safe divergence stylesheet_arena_node documents
        // (libxslt would dereference such a pointer and crash; no reachable
        // caller can hit it).
        let Some(inst_id) = stylesheet_arena_node((*ctxt).style, inst) else {
            return core::ptr::null_mut();
        };
        // The engine half: the runtime brace scan at the walk's OWN
        // context node (`ctx.node`, the mirror of `ctxt->node`) with the suspended
        // variable scope. `Ok(None)` — a missing attribute or a failed expression
        // whose chunk was skipped (templates.c:350-353) — is the C's NULL `ret`.
        match ctx.eval_host_attr_template(inst_id, &name, ns.as_deref()) {
            Ok(Some(value)) => match CString::new(value.as_bytes()) {
                Ok(c) => xmlStrdup(c.as_ptr().cast::<XmlChar>()),
                // A NUL inside the result cannot survive a C boundary; libxslt's
                // accumulator is NUL-terminated by construction, so this cannot
                // happen for a real stylesheet.
                Err(_) => core::ptr::null_mut(),
            },
            Ok(None) | Err(_) => core::ptr::null_mut(),
        }
    }
}

/// `xsltAttrTemplateValueProcessNode` (templates.c:276-392): a text with `{...}` parts,
/// evaluated at the run's current node. NULL outside a run.
///
/// # Safety
///
/// The pointers are NULL or live, the string NUL-terminated.
pub unsafe fn process_value(
    ctxt: *mut XsltTransformContext,
    text: *const XmlChar,
    inst: *mut XmlNode,
) -> *mut XmlChar {
    if ctxt.is_null() || text.is_null() {
        return core::ptr::null_mut();
    }
    // SAFETY: the contract above; the run's context lives as long as the run.
    unsafe {
        let Some(ctx) = crate::live::live_context() else {
            return core::ptr::null_mut();
        };
        let text = CStr::from_ptr(text.cast::<c_char>()).to_string_lossy();
        if text.is_empty() {
            return xmlStrdup(c"".as_ptr().cast::<XmlChar>());
        }
        let inst = stylesheet_arena_node((*ctxt).style, inst);
        ctx.eval_host_avt(&text, inst)
            .map_or(core::ptr::null_mut(), |value| owned(&value))
    }
}

/// A copy in libxml2's memory, which the host frees.
pub(crate) fn owned(value: &str) -> *mut XmlChar {
    let text = CString::new(value).unwrap_or_default();
    // SAFETY: a NUL-terminated string.
    unsafe { xmlStrdup(text.as_ptr().cast::<XmlChar>()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::libxml2::{
        xmlDocSetRootElement, xmlFreeDoc, xmlNewDoc, xmlNewDocNode, xmlNewDocText,
    };

    /// templates.c:419-421 — the NULL guards and the element-type test answer
    /// NULL without touching anything else: no run parked, no registry hit, no
    /// read past the guard. The happy road is pinned by the REAL-run test in
    /// `crate::apply::tests` (`a_host_avt_read_answers_the_suspended_walks_value`).
    #[test]
    fn the_c_guards_answer_null() {
        let _alone = crate::apply::tests::lock();
        // SAFETY: NULL is the C's own shape for "nothing to evaluate" — the body
        // returns before any read. The stand-in ctxt (0x1000) is NEVER
        // dereferenced: the type check answers before `(*ctxt).style` is read,
        // and the text node below is a real libxml2 node whose type_ reads fine.
        unsafe {
            let null_ctxt = core::ptr::null_mut::<XsltTransformContext>();
            let null_node = core::ptr::null_mut::<XmlNode>();
            assert!(
                eval_attr_value_template(
                    null_ctxt,
                    null_node,
                    core::ptr::null(),
                    core::ptr::null(),
                )
                .is_null()
            );
            assert!(
                eval_attr_value_template(
                    null_ctxt,
                    null_node,
                    c"by".as_ptr().cast::<XmlChar>(),
                    core::ptr::null(),
                )
                .is_null()
            );
            // The name guard with stand-in ctxt/inst: the combined guard answers
            // before ANY read, so neither pointer is dereferenced.
            assert!(
                eval_attr_value_template(
                    0x1000 as *mut XsltTransformContext,
                    0x2000 as *mut XmlNode,
                    core::ptr::null(),
                    core::ptr::null(),
                )
                .is_null()
            );
            // A NON-element instruction (templates.c:420): a text node's type_
            // is XML_TEXT_NODE, so the body answers NULL before the live-context
            // read. The doc is ours for the whole test.
            let doc = xmlNewDoc(c"1.0".as_ptr().cast::<XmlChar>());
            assert!(!doc.is_null());
            let root = xmlNewDocNode(
                doc,
                core::ptr::null_mut(),
                c"r".as_ptr().cast::<XmlChar>(),
                core::ptr::null(),
            );
            assert!(!root.is_null());
            // xmlDocSetRootElement returns the PREVIOUS root (NULL here); the
            // call itself sets `root` as the document element.
            xmlDocSetRootElement(doc, root);
            let text = xmlNewDocText(doc, c"t".as_ptr().cast::<XmlChar>());
            assert!(!text.is_null());
            assert!(
                eval_attr_value_template(
                    0x1000 as *mut XsltTransformContext,
                    text.cast::<XmlNode>(),
                    c"by".as_ptr().cast::<XmlChar>(),
                    core::ptr::null(),
                )
                .is_null()
            );
            xmlFreeDoc(doc);
        }
    }
}
