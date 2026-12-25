//! The profiling rows' per-context park — the C ABI's road for the two profiling
//! exports (`xsltSaveProfiling`, `xsltGetProfileInformation`).
//!
//! libxslt keeps the profiler counters on the SHARED `xsltTemplate`, so after a
//! profiled run `xsltSaveProfiling(ctxt, FILE *)` and `xsltGetProfileInformation
//! (ctxt)` read them off the context. Our engine builds a fresh `ProfilerState`
//! per run and drops it with the run's context, so the rows a profiled run
//! produced are PARKED here, keyed by the HOST's context pointer — the
//! [`crate::globals`] side-table shape, released on the context free road
//! (`free_transform_context`), because a freed context's pointer could be handed
//! to a NEW context at the same address and inherit the old rows.
//!
//! The rows ride the armed table slot out of the worker (profile.rs
//! `take_rows_slot`) and are stored here on the caller's thread after the join
//! ([`crate::apply`]). A context that was never profiled has no entry, so the
//! exports' `ctxt->profile` guards answer before they ever reach this table.

use std::sync::Mutex;
use std::sync::MutexGuard;

use safexslt::profile::ProfRow;

use crate::libxslt::XsltTransformContext;

/// The HOST's `xsltTransformContextPtr` → its parked rows. A `Vec`, not a
/// `HashMap`: a process creates a handful of contexts, and `Vec::new()` is
/// `const` (globals.rs's reason).
type RowTable = Vec<(usize, Vec<ProfRow>)>;

static ROWS: Mutex<RowTable> = Mutex::new(Vec::new());

/// Lock the table, surviving a poisoned lock (globals.rs's `table`).
fn table() -> MutexGuard<'static, RowTable> {
    match ROWS.lock() {
        Ok(guard) => guard,
        Err(err) => err.into_inner(),
    }
}

/// Park the rows a profiled run produced, keyed by the context pointer. The rows
/// of a second profiled run REPLACE them: they contain the first run's counts already.
///
/// # Safety
///
/// `ctxt` is NULL or a live context the caller owns; it is used only as a key
/// (never dereferenced).
pub unsafe fn store(ctxt: *mut XsltTransformContext, rows: Vec<ProfRow>) {
    if ctxt.is_null() {
        return;
    }
    // No operation here needs an unsafe block: `ctxt` is only cast to a table
    // key, never dereferenced (contract above).
    let mut guard = table();
    match guard.iter().position(|&(key, _)| key == ctxt as usize) {
        Some(i) => guard[i].1 = rows,
        None => guard.push((ctxt as usize, rows)),
    }
}

/// The rows parked for a context — `None` when it was never profiled. CLONED: the
/// table's lock must not cross the export's build (a long libxml2 tree walk).
///
/// # Safety
///
/// `ctxt` is NULL or a live context the caller owns; used only as a key.
pub unsafe fn lookup(ctxt: *mut XsltTransformContext) -> Option<Vec<ProfRow>> {
    if ctxt.is_null() {
        return None;
    }
    // No operation here needs an unsafe block: `ctxt` is only cast to a table
    // key, never dereferenced (contract above).
    let guard = table();
    guard
        .iter()
        .find(|&(key, _)| *key == ctxt as usize)
        .map(|(_, rows)| rows.clone())
}

/// Drop `ctxt`'s entry — the context free road's half (globals.rs's `drop_globals`
/// reason). Called by `free_transform_context` before the struct is memset.
///
/// # Safety
///
/// `ctxt` is NULL or a live context the caller owns; used only as a key.
pub unsafe fn drop_rows(ctxt: *mut XsltTransformContext) {
    if ctxt.is_null() {
        return;
    }
    // No operation here needs an unsafe block: `ctxt` is only cast to a table
    // key, never dereferenced (contract above).
    let mut guard = table();
    if let Some(pos) = guard.iter().position(|&(key, _)| key == ctxt as usize) {
        guard.remove(pos);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apply::tests::lock;
    use crate::context::{free_transform_context, new_transform_context};
    use crate::libxml2::{
        XmlChar, xmlDocSetRootElement, xmlFreeDoc, xmlNewDoc, xmlNewDocNode, xmlNewNs, xmlNewProp,
        xmlSetNs,
    };
    use crate::stylesheet::free_stylesheet;
    use std::ffi::CStr;

    fn cz(s: &CStr) -> *const XmlChar {
        s.as_ptr().cast::<XmlChar>()
    }

    /// A minimal stylesheet document (globals.rs's `style_doc` shape) with one
    /// `match="/"` template. The caller frees the style with `free_stylesheet`.
    fn style_doc() -> *mut crate::libxml2::XmlDoc {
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
            xmlDocSetRootElement(doc, root);
            doc
        }
    }

    fn input_doc() -> *mut crate::libxml2::XmlDoc {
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

    fn row(name: Option<&str>) -> ProfRow {
        ProfRow {
            name: name.map(str::to_string),
            r#match: Some("/".to_string()),
            mode: None,
            url: Some("style.xsl".to_string()),
            line: 2,
            nb_calls: 1,
            time: 0,
            callers: vec![(None, 1)],
        }
    }

    /// Store, look up, and the free road drops the entry — the pointer is gone
    /// from the table, so a NEW context at the same address starts clean.
    #[test]
    fn rows_are_parked_per_context_and_dropped_on_free() {
        let _guard = lock();
        // SAFETY: we own the docs, the style and the context for the whole call.
        unsafe {
            let doc = style_doc();
            let style = crate::stylesheet::parse_stylesheet_doc(doc);
            assert!(!style.is_null());
            let input = input_doc();
            let ctxt = new_transform_context(style, input);
            assert!(!ctxt.is_null());
            store(ctxt, vec![row(None)]);
            let found = lookup(ctxt).expect("the parked rows answer");
            assert_eq!(found.len(), 1);
            // A second store REPLACES (no accumulation — the recorded divergence).
            store(ctxt, vec![row(Some("a")), row(Some("b"))]);
            let found2 = lookup(ctxt).expect("the replaced rows answer");
            assert_eq!(found2.len(), 2);
            // The free road drops the entry.
            free_transform_context(ctxt);
            xmlFreeDoc(input);
            free_stylesheet(style);
            assert!(
                lookup(ctxt).is_none(),
                "the freed context's rows are gone (the pointer may be reused)"
            );
        }
    }

    /// A context that was never profiled answers `None` — the exports' guards run
    /// before this, but the table itself carries nothing for it.
    #[test]
    fn an_unprofiled_context_has_no_rows() {
        let _guard = lock();
        // SAFETY: we own the docs, the style and the context for the whole call.
        unsafe {
            let doc = style_doc();
            let style = crate::stylesheet::parse_stylesheet_doc(doc);
            assert!(!style.is_null());
            let input = input_doc();
            let ctxt = new_transform_context(style, input);
            assert!(!ctxt.is_null());
            assert!(lookup(ctxt).is_none(), "never profiled, no rows");
            free_transform_context(ctxt);
            xmlFreeDoc(input);
            free_stylesheet(style);
        }
    }

    /// The NULL guards: a NULL context stores nothing, looks up nothing and drops
    /// nothing (the exports answer NULL before reaching the table).
    #[test]
    fn the_null_context_is_a_no_op() {
        let _guard = lock();
        // SAFETY: NULL is exactly what the contracts allow to be rejected.
        unsafe {
            store(core::ptr::null_mut(), vec![row(None)]);
            assert!(lookup(core::ptr::null_mut()).is_none());
            drop_rows(core::ptr::null_mut());
        }
    }
}
