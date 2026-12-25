//! `xsltApplyOneTemplate` — transform.c:3316-3348.
//!
//! The one libxslt entry point that runs a SEQUENCE CONSTRUCTOR outside the
//! template-apply walk: `xsl:apply-templates`'s inline body (templates.c:247),
//! an `xsl:variable`'s tree (variables.c:987/:1222) and libexslt's
//! `func:function` / `func:result` (functions.c:444/:791). Every call site hands
//! in `ctxt->node` as the context node and NULL for `templ`/`params`.
//!
//! The C's shape and where each part lands:
//!
//! * `if ((ctxt == NULL) || (list == NULL)) return;` (:3317-3318) — the guards.
//! * `CHECK_STOPPED` (xsltInternals.h:1811, `ctxt->state == XSLT_STATE_STOPPED`)
//!   — the mirror field's half; the engine checks its OWN stopped flag inside
//!   `TransformContext::apply_sequence_constructor`, so a stopped run writes
//!   nothing either way.
//! * the `params` push/pop arm (:3320-3331) — **DEAD in libxslt 1.1.45**: every
//!   caller passes NULL and transform.c:3321-3326's own comment says bug 381319
//!   removed the logic. Not ported.
//! * `xsltApplySequenceConstructor(ctxt, contextNode, list, templ)` (:3344) —
//!   [`TransformContext::apply_one_template`], writing at
//!   `ctxt->insert` and depth-managed exactly like the C. `templ` is
//!   `ATTRIBUTE_UNUSED`; the caller owns `ctxt->insert` (templates.c:240-250 and
//!   functions.c:789-793 save and restore it around the call) and our engine's
//!   `process_sequence` does the same save/restore internally.
//!
//! TWO REACH PROBLEMS, both solved by [`crate::live`]:
//!
//! * the export takes NO style argument, so `style` is read off `(*ctxt).style`
//!   and resolved through [`lookup_engine`] — an unregistered pointer answers
//!   nothing, the safe divergence that road documents;
//! * the engine's context is not an argument either: it is the run's OWN, parked
//!   on this thread by the live-context channel. The ext dispatch and the
//!   host's C callback run on the SAME 64 MiB worker as the walk, so
//!   the slot is the reach. No run parked one → nothing to apply into.
//!
//! `contextNode` is a HOST node of the copied INPUT, and the engine only knows
//! arena ids, so it goes through the parked copy-IN reverse table (gap (b)). A
//! node the table does not know falls back to the engine's OWN current node —
//! which IS the walk's context node, the very value libxslt hands in.
//!
//! THE MOVED INSERT (the road): the host callback may move
//! `ctxt->insert` to a twin node it created (`c->insert = w`,
//! ext_element.c:9), so the body does not run at the engine's own insert — it
//! runs at the node [`crate::live::pull_back_result`] maps the mirror's insert
//! back to, and the engine's insert is restored to the walk's point
//! afterwards. A NULL or unmappable insert falls back to the engine's own
//! insert — the walk's point, where the C's top-level insert lives.

use crate::apply::XSLT_STATE_STOPPED;
use crate::libxml2::{XmlChar, XmlNode};
use crate::libxslt::{XsltStackElem, XsltTransformContext};
use crate::stylesheet::{host_sequence_body, lookup_engine};
use safexslt::runtime::TransformContext;
use safexslt::tree::NodeId;

/// The C body of `xsltApplyOneTemplate` (exports.rs's export rides this).
///
/// # Safety
///
/// `ctxt` is NULL or a live `xsltTransformContextPtr` the caller owns — libxslt
/// never frees a context it was handed (transform.c:6201-6202), so the caller
/// keeps it and its `state`/`style` fields are readable for the whole call.
/// `context_node` and `list` are NULL or live nodes of documents that outlive the
/// call. `templ`/`params` are not read (see the module note), so the export may
/// pass anything for them. A run must have parked its context and input table on
/// THIS thread ([`crate::live`]) — otherwise the body answers without applying.
pub unsafe fn apply_one_template(
    ctxt: *mut XsltTransformContext,
    context_node: *mut XmlNode,
    list: *mut XmlNode,
) {
    // transform.c:3317-3318 — the two NULL guards: no context, nothing to run.
    if ctxt.is_null() || list.is_null() {
        return;
    }
    // SAFETY: every pointer above is covered by the contract. `(*ctxt).state` and
    // `(*ctxt).style` are live fields of a live context; `list` and the nodes
    // reachable from it belong to the caller's documents; the parked context and
    // table are cleared before either dies.
    unsafe {
        // CHECK_STOPPED (xsltInternals.h:1811) — a stopped context runs nothing.
        if (*ctxt).state == XSLT_STATE_STOPPED {
            return;
        }
        // Gap (a): the style rides the CONTEXT, not the argument list. An
        // unregistered stylesheet answers nothing (lookup_engine's contract).
        if lookup_engine((*ctxt).style).is_none() {
            return;
        }
        // The run's OWN context, parked on this thread by the sink. Outside a run
        // there is none.
        let Some(ctx) = crate::live::live_context() else {
            return;
        };
        // The -c-b-1 road: the declaration element's DIRECT children, each mapped
        // through the stylesheet's own reverse table; an unknown sibling is
        // SKIPPED (it cannot be a copied declaration's child).
        let body = host_sequence_body((*ctxt).style, list);
        // Gap (b)'s reader: a HOST input node through the parked copy-IN table,
        // else the engine's own current node.
        let node = crate::foreign::engine_node(ctx, (*ctxt).style, context_node)
            .unwrap_or_else(|| ctx.node.get());
        // The host may have MOVED `ctxt->insert` — the ext element callback
        // writes `c->insert = w` (ext_element.c:9) — and the C runs the body AT
        // `ctxt->insert` (transform.c:3344 → :2375 `oldInsert = insert =
        // ctxt->insert`). Map it back through the seam (the road): an already-mapped twin returns
        // its existing id, a HOST-created
        // one pulls back under its arena parent. A NULL insert (a fresh context,
        // memset) or one the seam cannot map falls back to the engine's OWN
        // insert — the walk's point, which is where the C's own top-level
        // insert lives (the twin's root IS the doc, hosts[0]).
        let old_insert = ctx.insert.get();
        if !(*ctxt).insert.is_null()
            && let Some(id) = crate::live::pull_back_result(ctx, (*ctxt).insert)
        {
            ctx.insert.set(id);
        }
        crate::live::sync_insert(ctx);
        // The engine half: the sequence constructor at the
        // mapped insert. The C is `void`, so the run learns of a failure after the callback. The C's sequence
        // constructor restores `ctxt->insert` to its entry value (:3043), so
        // the engine's own insert is restored here — the walk's point; the
        // caller (the host callback) restores `c->insert` itself
        // (ext_element.c:9), which is the MIRROR's field, not the engine's.
        let r = ctx.apply_one_template(node, &body);
        ctx.insert.set(old_insert);
        if let Err(err) = r {
            // A terminating `xsl:message`, or an error: the callback must not process anything further.
            crate::foreign::note_failure(err);
            (*ctxt).state = XSLT_STATE_STOPPED;
        }
    }
}

/// The C body of `xsltProcessOneNode` (transform.c:2115): apply the template that
/// matches `node`, or the built-in rule, writing at `ctxt->insert`.
///
/// # Safety
///
/// `ctxt` is NULL or the live context of a run that is calling back into the host on
/// this thread or waiting for it; `node` is NULL or a live node; `params` is NULL or a
/// live list of parameters with values.
pub unsafe fn process_one_node(
    ctxt: *mut XsltTransformContext,
    node: *mut XmlNode,
    params: *const XsltStackElem,
) {
    if ctxt.is_null() || node.is_null() {
        return;
    }
    // SAFETY: the contract above; the parked context lives as long as the run.
    unsafe {
        if (*ctxt).state == XSLT_STATE_STOPPED || lookup_engine((*ctxt).style).is_none() {
            return;
        }
        let Some(ctx) = crate::live::live_context() else {
            return;
        };
        let old_insert = ctx.insert.get();
        if !(*ctxt).insert.is_null()
            && let Some(id) = crate::live::pull_back_result(ctx, (*ctxt).insert)
        {
            ctx.insert.set(id);
        }
        crate::live::sync_insert(ctx);
        let params = crate::xsltfuncs::params(ctx, ctxt, params);
        crate::foreign::with_engine_node(ctx, (*ctxt).style, node, |id| {
            if let Err(err) = ctx.process_node(id, params) {
                crate::foreign::note_failure(err);
                // A callback that goes on must not process anything further.
                (*ctxt).state = XSLT_STATE_STOPPED;
            }
        });
        ctx.insert.set(old_insert);
    }
}

/// The run, its node and its instruction behind a callback's pointers.
///
/// # Safety
///
/// The pointers are NULL or live, and `ctxt` is the run's own context.
unsafe fn in_run<'a>(
    ctxt: *mut XsltTransformContext,
    node: *mut XmlNode,
    inst: *mut XmlNode,
) -> Option<(&'a TransformContext<'a>, NodeId, NodeId)> {
    if ctxt.is_null() || node.is_null() || inst.is_null() {
        return None;
    }
    // SAFETY: the contract above.
    unsafe {
        let ctx = crate::live::live_context()?;
        let node = crate::foreign::engine_node(ctx, (*ctxt).style, node)?;
        let inst = crate::stylesheet::stylesheet_arena_node((*ctxt).style, inst)?;
        Some((ctx, node, inst))
    }
}

/// `xsltEvalTemplateString` (templates.c:209-254): the text that the content of `inst`
/// makes at `node`. NULL without content or outside a run.
///
/// # Safety
///
/// The pointers are NULL or live, and `ctxt` is the run's own context.
pub unsafe fn eval_template_string(
    ctxt: *mut XsltTransformContext,
    node: *mut XmlNode,
    inst: *mut XmlNode,
) -> *mut XmlChar {
    // SAFETY: the contract above.
    unsafe {
        let Some((ctx, node, inst)) = in_run(ctxt, node, inst) else {
            return core::ptr::null_mut();
        };
        match ctx.host_template_string(node, inst) {
            Ok(Some(text)) => crate::avtex::owned(&text),
            Ok(None) => core::ptr::null_mut(),
            Err(err) => {
                crate::foreign::note_failure(err);
                (*ctxt).state = XSLT_STATE_STOPPED;
                core::ptr::null_mut()
            }
        }
    }
}

/// `xsltMessage` (xsltutils.c:491-529): write the text of `inst` to the error handler
/// and stop the run for `terminate="yes"`.
///
/// # Safety
///
/// The pointers are NULL or live, and `ctxt` is the run's own context.
pub unsafe fn message(ctxt: *mut XsltTransformContext, node: *mut XmlNode, inst: *mut XmlNode) {
    // SAFETY: the contract above.
    unsafe {
        if let Some((ctx, node, inst)) = in_run(ctxt, node, inst)
            && let Err(err) = ctx.host_message(node, inst)
        {
            crate::foreign::note_failure(err);
            (*ctxt).state = XSLT_STATE_STOPPED;
        }
    }
}

#[cfg(test)]
mod process_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apply::tests::{input_doc, lock, template_style_doc};
    use crate::context::{free_transform_context, new_transform_context};
    use crate::copyin::copy_in;
    use crate::libxml2::{
        XmlChar, XmlDoc, xmlAddChild, xmlDocSetRootElement, xmlFreeDoc, xmlNewChild, xmlNewDoc,
        xmlNewDocNode, xmlNewNs, xmlNewProp, xmlNewText, xmlSetNs, xmlStrdup,
    };
    use crate::libxslt::XsltStylesheet;
    use crate::stylesheet::{free_stylesheet, parse_stylesheet_doc};
    use safexslt::mirror::MirrorHandle;
    use safexslt::runtime::TransformContext;
    use safexslt::serialize::{SaveOptions, serialize_document};

    /// The child names of a twin node, in order — the test reads the twin the
    /// way the host's callback does.
    ///
    /// SAFETY: `node` is a live twin node the test owns for the whole call.
    unsafe fn kid_names(node: *mut XmlNode) -> Vec<String> {
        // SAFETY: see the contract above — the chain is owned by the twin doc.
        unsafe {
            let mut out = Vec::new();
            let mut cur = (*node).children;
            while !cur.is_null() {
                out.push(
                    std::ffi::CStr::from_ptr((*cur).name.cast::<std::ffi::c_char>())
                        .to_string_lossy()
                        .into_owned(),
                );
                cur = (*cur).next;
            }
            out
        }
    }

    /// The two guards (transform.c:3317-3318): a NULL context or a NULL `list`
    /// answers without touching anything. Nothing is parked on this thread, so
    /// even a live pair has nothing to apply into.
    #[test]
    fn the_null_guards_answer_without_applying() {
        let _alone = crate::apply::tests::lock();
        // SAFETY: NULL is exactly what the contract allows; the guards return
        // before any field of either pointer is read.
        unsafe {
            apply_one_template(
                core::ptr::null_mut(),
                core::ptr::null_mut(),
                core::ptr::null_mut(),
            );
        }
    }

    /// The whole road end to end: a registered stylesheet, a copied input, the
    /// run's OWN parked context and the parked reverse table — and the
    /// declaration's body lands in the RUN's result tree at `ctxt->insert`.
    ///
    /// `list` is the `<xsl:template>`'s FIRST CHILD (templates.c:247 `inst->
    /// children`), so the -c-b-1 road walks it and its siblings; `contextNode` is
    /// the host INPUT root, mapped through the parked table (gap (b)'s reader).
    #[test]
    fn the_body_lands_in_the_runs_result_tree() {
        let _guard = lock();
        // SAFETY: we own every document for the whole test; the stylesheet TAKES
        // the style doc and `free_stylesheet` releases it; the input is
        // ours; the context is ours — libxslt never frees one it was handed
        // (transform.c:6201-6202), so `free_transform_context` below releases it.
        // `ctx` outlives the park, and [`crate::live::clear`] runs before it dies. The style's
        // registry entry keeps `back` alive for the walk.
        unsafe {
            let style = parse_stylesheet_doc(template_style_doc());
            assert!(!style.is_null());
            let engine = lookup_engine(style).expect("a parsed stylesheet is registered");
            let input = input_doc();
            assert!(!input.is_null());
            let copied = copy_in(input).expect("a host doc copies in");
            let (arena_input, _hosts, back) = copied.into_parts();
            let ctx = TransformContext::new(&engine, &arena_input).expect("a context builds");
            let ctxt = new_transform_context(style, input);
            assert!(!ctxt.is_null());
            // The `<out/>` inside the stylesheet's `<xsl:template>`: doc → root →
            // template → its first child.
            let sdoc = (*style).doc;
            let list = (*(*(*sdoc).children).children).children;
            assert!(!list.is_null(), "the template carries a body");
            crate::live::park_back(&back);
            crate::live::park_context(&ctx);
            apply_one_template(ctxt, (*input).children, list);
            crate::live::clear();
            let out = ctx.output.borrow();
            let root = out.root();
            assert_eq!(
                std::str::from_utf8(&serialize_document(&out, &SaveOptions::default()))
                    .expect("the result is UTF-8"),
                "<?xml version=\"1.0\"?>\n<out/>\n",
                "the declaration's body ran at ctxt->insert"
            );
            assert_eq!(
                out.get(root).children.len(),
                1,
                "one literal result element"
            );
            drop(out);
            free_transform_context(ctxt);
            xmlFreeDoc(input);
            free_stylesheet(style);
        }
    }

    /// `CHECK_STOPPED` (xsltInternals.h:1811) and gap (a): a STOPPED context and
    /// an UNREGISTERED style both answer WITHOUT applying — the result tree stays
    /// empty either way.
    #[test]
    fn a_stopped_context_and_an_unregistered_style_apply_nothing() {
        let _guard = lock();
        // SAFETY: as above — every document is ours, the style doc is TAKEN by
        // parse and released by `free_stylesheet`, and `ctx` outlives the park.
        // The bogus style pointer is only cast to a usize for the registry lookup
        // (`lookup_engine` never dereferences it) and is put back before the
        // context is freed.
        unsafe {
            let style = parse_stylesheet_doc(template_style_doc());
            assert!(!style.is_null());
            let engine = lookup_engine(style).expect("a parsed stylesheet is registered");
            let input = input_doc();
            let copied = copy_in(input).expect("a host doc copies in");
            let (arena_input, _hosts, back) = copied.into_parts();
            let ctx = TransformContext::new(&engine, &arena_input).expect("a context builds");
            let ctxt = new_transform_context(style, input);
            assert!(!ctxt.is_null());
            let sdoc = (*style).doc;
            let list = (*(*(*sdoc).children).children).children;
            let context_node = (*input).children;
            crate::live::park_back(&back);
            crate::live::park_context(&ctx);
            // CHECK_STOPPED — the body never runs.
            (*ctxt).state = crate::apply::XSLT_STATE_STOPPED;
            apply_one_template(ctxt, context_node, list);
            // Gap (a) — an unregistered style answers nothing either.
            (*ctxt).state = 0;
            (*ctxt).style = core::ptr::dangling_mut::<XsltStylesheet>();
            apply_one_template(ctxt, context_node, list);
            let out = ctx.output.borrow();
            let root = out.root();
            assert_eq!(
                out.get(root).children.len(),
                0,
                "a stopped context and an unregistered style apply nothing"
            );
            drop(out);
            (*ctxt).style = style;
            free_transform_context(ctxt);
            xmlFreeDoc(input);
            free_stylesheet(style);
        }
    }

    /// The road END TO END: the host moves `ctxt->insert` to a
    /// node it created in the twin (the ext element callback's `c->insert = w`,
    /// ext_element.c:5-9) and calls the export — the body PULLS BACK under the
    /// pulled-back node in the arena result, lands under its twin in the mirror,
    /// and the engine's own insert is restored to the walk's point.
    #[test]
    fn a_host_moved_insert_runs_the_body_under_the_pulled_back_node() {
        let _guard = lock();
        // SAFETY: every document is ours for the whole test; the stylesheet TAKES
        // the style doc and `free_stylesheet` releases it; the input is
        // ours; the context is ours — libxslt never frees one it was handed
        // (transform.c:6201-6202), so `free_transform_context` below releases it.
        // `ctx` outlives the park and [`crate::live::clear`] runs before it dies. The seam is freed
        // after every read of the twin (the contract); `w` is a node of the twin doc, freed with
        // it.
        unsafe {
            let style = parse_stylesheet_doc(template_style_doc());
            assert!(!style.is_null());
            let engine = lookup_engine(style).expect("a parsed stylesheet is registered");
            let input = input_doc();
            assert!(!input.is_null());
            let copied = copy_in(input).expect("a host doc copies in");
            let (arena_input, _hosts, back) = copied.into_parts();
            let ctx = TransformContext::new(&engine, &arena_input).expect("a context builds");
            let ctxt = new_transform_context(style, input);
            assert!(!ctxt.is_null());
            // The mirror rides the run's OWN result tree — attached after
            // creation the way the run road does (runtime.rs:5674).
            let seam = crate::apply::run_seam(Some("1.0")).expect("the twin builds");
            let handle: MirrorHandle = std::sync::Arc::new(std::sync::Mutex::new(
                crate::seam::SeamHook::new(std::sync::Arc::clone(&seam)),
            ));
            ctx.output.borrow_mut().set_mirror(Some(handle));
            // The fill: one element under the root — its twin exists from here,
            // and the walk's insert point is it.
            let root = ctx.output.borrow().root();
            let out_id = ctx.output.borrow_mut().new_element(root, "out");
            crate::live::park_seam(&seam);
            crate::live::park_context(&ctx);
            crate::live::park_back(&back);
            ctx.insert.set(out_id);
            // The FORWARD exposure: the host callback reads `c->insert` — the
            // twin of the walk's insert point.
            let t_out = crate::live::exposed_insert().expect("the mapped insert exposes");
            // The HOST road: `xmlNewChild` under the exposed insert — the twin
            // node the ext element callback creates (ext_element.c:5).
            let w = xmlNewChild(
                t_out,
                core::ptr::null_mut(),
                c"wrapped".as_ptr().cast::<XmlChar>(),
                core::ptr::null(),
            );
            assert!(!w.is_null());
            // The callback moves the mirror's insert and calls the export.
            (*ctxt).insert = w;
            let sdoc = (*style).doc;
            let list = (*(*(*sdoc).children).children).children;
            assert!(!list.is_null(), "the template carries a body");
            apply_one_template(ctxt, (*input).children, list);
            crate::live::clear();
            // The engine's insert is RESTORED to the walk's point — the C's
            // sequence constructor restored `ctxt->insert` to its entry value.
            assert_eq!(ctx.insert.get(), out_id);
            // The arena result: `wrapped` pulled back under `out`, the body's
            // `<out/>` under it.
            let ser = serialize_document(&ctx.output.borrow(), &SaveOptions::default());
            assert_eq!(
                std::str::from_utf8(&ser).expect("the result is UTF-8"),
                "<?xml version=\"1.0\"?>\n<out><wrapped><out/></wrapped></out>\n",
                "the body ran under the pulled-back node"
            );
            // The twin: `wrapped` under the exposed insert, and the MIRRORED
            // body under `wrapped` — the mirror fired during the body run, so
            // no second twin of it was built (the registration).
            assert_eq!(kid_names(t_out), vec!["wrapped".to_string()]);
            assert_eq!(kid_names(w), vec!["out".to_string()]);
            // SAFETY: terminal call — every hook has finished; the twin doc (with
            // `w` and the mirrored body) is released by libxml2's own free road.
            seam.lock().expect("seam lock").free();
            drop(seam);
            free_transform_context(ctxt);
            xmlFreeDoc(input);
            free_stylesheet(style);
        }
    }

    /// The STANDALONE-insert road end to end: the host callback moves
    /// `ctxt->insert` to a node of its OWN foreign document — the
    /// process_children shape (the standalone element before the append) —
    /// and calls the export. The body pulls back DETACHED (the host has not
    /// moved it into the result yet), runs under it, and the engine's insert is
    /// restored to the walk's point; once the host appends the node under the
    /// result the flush re-parents it, and the serialized result carries the
    /// body under the host's node.
    #[test]
    fn a_standalone_foreign_insert_runs_the_body_under_its_pulled_back_node() {
        let _guard = lock();
        // SAFETY: every document is ours for the whole test; the stylesheet TAKES
        // the style doc and `free_stylesheet` releases it; the input is ours; the
        // context is ours — libxslt never frees one it was handed
        // (transform.c:6201-6202), so `free_transform_context` below releases it.
        // The foreign doc is ours — `xmlFreeDoc` releases it once the node has
        // moved into the twin tree. `ctx` outlives the park and [`crate::live::clear`]
        // runs before it dies. The seam is freed after every read of the twin.
        unsafe {
            let style = parse_stylesheet_doc(template_style_doc());
            assert!(!style.is_null());
            let engine = lookup_engine(style).expect("a parsed stylesheet is registered");
            let input = input_doc();
            assert!(!input.is_null());
            let copied = copy_in(input).expect("a host doc copies in");
            let (arena_input, _hosts, back) = copied.into_parts();
            let ctx = TransformContext::new(&engine, &arena_input).expect("a context builds");
            let ctxt = new_transform_context(style, input);
            assert!(!ctxt.is_null());
            let seam = crate::apply::run_seam(Some("1.0")).expect("the twin builds");
            let handle: MirrorHandle = std::sync::Arc::new(std::sync::Mutex::new(
                crate::seam::SeamHook::new(std::sync::Arc::clone(&seam)),
            ));
            ctx.output.borrow_mut().set_mirror(Some(handle));
            // The fill: one element under the root — the walk's insert point.
            let root = ctx.output.borrow().root();
            let out_id = ctx.output.borrow_mut().new_element(root, "out");
            crate::live::park_seam(&seam);
            crate::live::park_context(&ctx);
            crate::live::park_back(&back);
            ctx.insert.set(out_id);
            let t_out = crate::live::exposed_insert().expect("the mapped insert exposes");
            // The HOST road: a standalone element of its OWN foreign document —
            // the process_children shape (the element the callback builds before
            // the append): parent NULL, the foreign doc owns it.
            let fdoc = xmlNewDoc(c"1.0".as_ptr().cast::<XmlChar>());
            assert!(!fdoc.is_null());
            let my = xmlNewDocNode(
                fdoc,
                core::ptr::null_mut(),
                c"MY".as_ptr().cast::<XmlChar>(),
                core::ptr::null(),
            );
            assert!(!my.is_null());
            // The callback moves the mirror's insert to the standalone node and
            // calls the export.
            (*ctxt).insert = my;
            let sdoc = (*style).doc;
            let list = (*(*(*sdoc).children).children).children;
            assert!(!list.is_null(), "the template carries a body");
            apply_one_template(ctxt, (*input).children, list);
            crate::live::clear();
            // The engine's insert is RESTORED to the walk's point.
            assert_eq!(ctx.insert.get(), out_id);
            // The standalone node pulled back DETACHED — the host has not moved
            // it into the result yet, so it is NOT part of the result.
            let my_id = seam
                .lock()
                .expect("seam lock")
                .arena_node(my)
                .expect("the standalone node pulls back");
            assert_eq!(ctx.output.borrow().get(my_id).parent, None);
            assert!(!ctx.output.borrow().children(out_id).contains(&my_id));
            // The MIRRORED body under MY — the mirror fired during the body run,
            // so no second twin was built (the registration).
            assert_eq!(kid_names(my), vec!["out".to_string()]);
            // The walk's point is UNTOUCHED: the body did not land under `out`.
            assert_eq!(kid_names(t_out), Vec::<String>::new());
            // The host appends the node under the result (the callback's
            // `output_parent.append(el)`); the flush re-parents the arena node,
            // and the serialized result carries the body under the host's node.
            assert!(!xmlAddChild(t_out, my).is_null());
            seam.lock()
                .expect("seam lock")
                .flush(&mut ctx.output.borrow_mut());
            let ser = serialize_document(&ctx.output.borrow(), &SaveOptions::default());
            assert_eq!(
                std::str::from_utf8(&ser).expect("the result is UTF-8"),
                "<?xml version=\"1.0\"?>\n<out><MY><out/></MY></out>\n",
                "the body ran under the host's standalone node"
            );
            // SAFETY: terminal calls — the foreign doc is EMPTY (the node moved
            // into the twin tree), and the twin doc (with `my` and the mirrored
            // body) is released by libxml2's own free road.
            xmlFreeDoc(fdoc);
            seam.lock().expect("seam lock").free();
            drop(seam);
            free_transform_context(ctxt);
            xmlFreeDoc(input);
            free_stylesheet(style);
        }
    }

    /// `<xsl:stylesheet version='1.0'><xsl:template match='/'><TEXT/><out/></xsl:template></xsl:stylesheet>`
    /// — a text child BEFORE the literal result element, the shape a stylesheet
    /// takes on the host's re-entry road. `text` is the text node's content: blank
    /// formatting whitespace, or real text.
    fn text_then_out_style_doc(text: &str) -> *mut XmlDoc {
        // SAFETY: we own the doc; `parse_stylesheet_doc` takes it on success.
        unsafe {
            let doc = xmlNewDoc(c"1.0".as_ptr().cast::<XmlChar>());
            assert!(!doc.is_null());
            let root = xmlNewDocNode(
                doc,
                core::ptr::null_mut(),
                c"stylesheet".as_ptr().cast::<XmlChar>(),
                core::ptr::null(),
            );
            assert!(!root.is_null());
            let xsl = xmlNewNs(
                root,
                c"http://www.w3.org/1999/XSL/Transform"
                    .as_ptr()
                    .cast::<XmlChar>(),
                c"xsl".as_ptr().cast::<XmlChar>(),
            );
            assert!(!xsl.is_null());
            xmlSetNs(root, xsl);
            assert!(
                !xmlNewProp(
                    root,
                    c"version".as_ptr().cast::<XmlChar>(),
                    c"1.0".as_ptr().cast::<XmlChar>()
                )
                .is_null()
            );
            xmlDocSetRootElement(doc, root);
            (*doc).URL = xmlStrdup(c"style.xsl".as_ptr().cast::<XmlChar>()) as *const XmlChar;
            let tmpl = xmlNewDocNode(
                doc,
                xsl,
                c"template".as_ptr().cast::<XmlChar>(),
                core::ptr::null(),
            );
            assert!(!tmpl.is_null());
            assert!(
                !xmlNewProp(
                    tmpl,
                    c"match".as_ptr().cast::<XmlChar>(),
                    c"/".as_ptr().cast::<XmlChar>()
                )
                .is_null()
            );
            assert!(!xmlAddChild(root, tmpl).is_null());
            // The text child before the literal element.
            let ctext = std::ffi::CString::new(text).expect("the test text has no NUL");
            let text_node = xmlNewText(ctext.as_ptr().cast::<XmlChar>());
            assert!(!text_node.is_null());
            assert!(!xmlAddChild(tmpl, text_node).is_null());
            let out = xmlNewDocNode(
                doc,
                core::ptr::null_mut(),
                c"out".as_ptr().cast::<XmlChar>(),
                core::ptr::null(),
            );
            assert!(!out.is_null());
            assert!(!xmlAddChild(tmpl, out).is_null());
            doc
        }
    }

    /// A BLANK text child of the declaration does NOT land under the standalone
    /// insert — the host's `process_children` re-entry road. libxslt's stylesheet
    /// preprocessor strips whitespace-only text nodes from the stylesheet tree
    /// (xslt.c:3402-3425), so the C sequence constructor never sees them; the body
    /// [`crate::stylesheet::host_sequence_body`] builds must match that, or the
    /// whitespace lands under the host's node — and before an `xsl:attribute` it
    /// makes the attribute see a non-empty target and fail the run. Pins the
    /// detached-text skip.
    #[test]
    fn blank_text_of_the_declaration_does_not_land_under_the_standalone_insert() {
        let _guard = lock();
        // SAFETY: every document is ours for the whole test; the stylesheet TAKES
        // the style doc and `free_stylesheet` releases it; the input is ours; the
        // context is ours; `ctx` outlives the park and [`crate::live::clear`] runs
        // before it dies. The foreign doc is ours. The seam is freed after reads.
        unsafe {
            let style = parse_stylesheet_doc(text_then_out_style_doc("\n  "));
            assert!(!style.is_null());
            let engine = lookup_engine(style).expect("a parsed stylesheet is registered");
            let input = input_doc();
            assert!(!input.is_null());
            let copied = copy_in(input).expect("a host doc copies in");
            let (arena_input, _hosts, back) = copied.into_parts();
            let ctx = TransformContext::new(&engine, &arena_input).expect("a context builds");
            let ctxt = new_transform_context(style, input);
            assert!(!ctxt.is_null());
            let seam = crate::apply::run_seam(Some("1.0")).expect("the twin builds");
            let handle: MirrorHandle = std::sync::Arc::new(std::sync::Mutex::new(
                crate::seam::SeamHook::new(std::sync::Arc::clone(&seam)),
            ));
            ctx.output.borrow_mut().set_mirror(Some(handle));
            let root = ctx.output.borrow().root();
            let out_id = ctx.output.borrow_mut().new_element(root, "out");
            crate::live::park_seam(&seam);
            crate::live::park_context(&ctx);
            crate::live::park_back(&back);
            ctx.insert.set(out_id);
            let t_out = crate::live::exposed_insert().expect("the mapped insert exposes");
            let fdoc = xmlNewDoc(c"1.0".as_ptr().cast::<XmlChar>());
            assert!(!fdoc.is_null());
            let my = xmlNewDocNode(
                fdoc,
                core::ptr::null_mut(),
                c"MY".as_ptr().cast::<XmlChar>(),
                core::ptr::null(),
            );
            assert!(!my.is_null());
            (*ctxt).insert = my;
            let sdoc = (*style).doc;
            let list = (*(*(*sdoc).children).children).children;
            assert!(!list.is_null(), "the template carries a body");
            apply_one_template(ctxt, (*input).children, list);
            crate::live::clear();
            // The host appends the node under the result; the flush re-parents.
            assert!(!xmlAddChild(t_out, my).is_null());
            seam.lock()
                .expect("seam lock")
                .flush(&mut ctx.output.borrow_mut());
            let ser = serialize_document(&ctx.output.borrow(), &SaveOptions::default());
            let ser_str = std::str::from_utf8(&ser).expect("the result is UTF-8");
            // The blank text did NOT land under MY — the body skipped it, so the
            // result carries only the literal element.
            assert_eq!(
                ser_str, "<?xml version=\"1.0\"?>\n<out><MY><out/></MY></out>\n",
                "the blank text of the declaration stays out of the result"
            );
            xmlFreeDoc(fdoc);
            seam.lock().expect("seam lock").free();
            drop(seam);
            free_transform_context(ctxt);
            xmlFreeDoc(input);
            free_stylesheet(style);
        }
    }

    /// Real (non-blank) text in the declaration DOES land under the standalone
    /// insert — the body's skip only drops what the preprocessor detached.
    /// libxslt's preprocessor keeps non-blank text (xslt.c:3412-3416 strips only
    /// blanks), so the body carries it and the engine writes it under the host's
    /// node. Guards the skip against over-reaching.
    #[test]
    fn real_text_of_the_declaration_lands_under_the_standalone_insert() {
        let _guard = lock();
        // SAFETY: as above — every document is ours; the style doc is TAKEN by
        // parse and released by `free_stylesheet`; the foreign doc is ours; `ctx`
        // outlives the park and [`crate::live::clear`] runs before it dies.
        unsafe {
            let style = parse_stylesheet_doc(text_then_out_style_doc("hi"));
            assert!(!style.is_null());
            let engine = lookup_engine(style).expect("a parsed stylesheet is registered");
            let input = input_doc();
            assert!(!input.is_null());
            let copied = copy_in(input).expect("a host doc copies in");
            let (arena_input, _hosts, back) = copied.into_parts();
            let ctx = TransformContext::new(&engine, &arena_input).expect("a context builds");
            let ctxt = new_transform_context(style, input);
            assert!(!ctxt.is_null());
            let seam = crate::apply::run_seam(Some("1.0")).expect("the twin builds");
            let handle: MirrorHandle = std::sync::Arc::new(std::sync::Mutex::new(
                crate::seam::SeamHook::new(std::sync::Arc::clone(&seam)),
            ));
            ctx.output.borrow_mut().set_mirror(Some(handle));
            let root = ctx.output.borrow().root();
            let out_id = ctx.output.borrow_mut().new_element(root, "out");
            crate::live::park_seam(&seam);
            crate::live::park_context(&ctx);
            crate::live::park_back(&back);
            ctx.insert.set(out_id);
            let t_out = crate::live::exposed_insert().expect("the mapped insert exposes");
            let fdoc = xmlNewDoc(c"1.0".as_ptr().cast::<XmlChar>());
            assert!(!fdoc.is_null());
            let my = xmlNewDocNode(
                fdoc,
                core::ptr::null_mut(),
                c"MY".as_ptr().cast::<XmlChar>(),
                core::ptr::null(),
            );
            assert!(!my.is_null());
            (*ctxt).insert = my;
            let sdoc = (*style).doc;
            let list = (*(*(*sdoc).children).children).children;
            assert!(!list.is_null(), "the template carries a body");
            apply_one_template(ctxt, (*input).children, list);
            crate::live::clear();
            assert!(!xmlAddChild(t_out, my).is_null());
            seam.lock()
                .expect("seam lock")
                .flush(&mut ctx.output.borrow_mut());
            let ser = serialize_document(&ctx.output.borrow(), &SaveOptions::default());
            assert_eq!(
                std::str::from_utf8(&ser).expect("the result is UTF-8"),
                "<?xml version=\"1.0\"?>\n<out><MY>hi<out/></MY></out>\n",
                "the real text lands under the host's standalone node"
            );
            xmlFreeDoc(fdoc);
            seam.lock().expect("seam lock").free();
            drop(seam);
            free_transform_context(ctxt);
            xmlFreeDoc(input);
            free_stylesheet(style);
        }
    }
}
