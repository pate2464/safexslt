//! Unit tests of `get_profile_information_export` — the `xsltGetProfileInformation`
//! body (xsltutils.c:2441-2527). A sibling of [`super::tests`] so that file stays
//! under the size limit; it reuses that module's hand-built documents and helpers.

use super::tests::{cstr, cz, input_doc, lock, template_style_doc};
use crate::libxml2::{XmlNode, xmlFreeDoc, xmlGetProp};
use crate::stylesheet::{free_stylesheet, parse_stylesheet_doc};
use core::ffi::c_void;

/// A profiling row for the park — the collection's shape (profrows.rs's `row`):
/// the fields `xsltGetProfileInformation` reads (xsltutils.c:2509-2521).
fn prof_row(
    name: Option<&str>,
    m: Option<&str>,
    mode: Option<&str>,
    calls: i64,
    time: i64,
) -> safexslt::profile::ProfRow {
    safexslt::profile::ProfRow {
        name: name.map(str::to_string),
        r#match: m.map(str::to_string),
        mode: mode.map(str::to_string),
        url: Some("style.xsl".to_string()),
        line: 2,
        nb_calls: calls,
        time,
        callers: vec![(None, 1)],
    }
}

/// An element's attribute list as (name, value-or-None) pairs, in tree order —
/// a NULL `children` means the attribute's value is NULL (the `xmlSetProp`
/// value-NULL arm, tree.c:1914), which `xmlGetProp` cannot tell from a missing
/// attribute, so the walk reads the list directly.
///
/// # Safety
///
/// `node` is a live element whose properties are live for the call.
unsafe fn props_of(node: *mut XmlNode) -> Vec<(String, Option<String>)> {
    // SAFETY: covered by the contract — the element, its properties and the
    // value text nodes are live for the whole walk.
    unsafe {
        let mut out = Vec::new();
        let mut attr = (*node).properties;
        while !attr.is_null() {
            let name = cstr((*attr).name);
            let value = if (*attr).children.is_null() {
                None
            } else {
                Some(cstr((*(*attr).children).content))
            };
            out.push((name, value));
            attr = (*attr).next;
        }
        out
    }
}

/// `get_profile_information_export` answers NULL for libxslt's own guards
/// (xsltutils.c:2453-2457): a NULL context, and a live context whose profile
/// bit is still 0 — the guard runs BEFORE the rows table, so even parked rows
/// cannot make an unprofiled context answer a document.
#[test]
fn get_profile_information_answers_null_for_its_guards() {
    let _guard = lock();
    // SAFETY: we own the context for the whole call; NULL is exactly what the
    // contract allows to be rejected.
    unsafe {
        assert!(crate::apply::get_profile_information_export(core::ptr::null_mut()).is_null());
        let style = parse_stylesheet_doc(template_style_doc());
        assert!(!style.is_null());
        let input = input_doc();
        let ctxt = crate::context::new_transform_context(style, input);
        assert!(!ctxt.is_null());
        // Park rows anyway: the `profile` bit guard must still answer NULL.
        crate::profrows::store(ctxt, vec![prof_row(Some("x"), Some("/"), None, 1, 0)]);
        assert!(
            crate::apply::get_profile_information_export(ctxt.cast::<c_void>()).is_null(),
            "the profile-bit guard precedes the rows table"
        );
        crate::context::free_transform_context(ctxt);
        xmlFreeDoc(input);
        free_stylesheet(style);
    }
}

/// `get_profile_information_export` (xsltutils.c:2441-2527) builds the
/// `<profile>` doc from the parked rows: one `<template>` child per row in the
/// C's OWN sort order (:2487-2497 — NOT stable: with equal times the LAST
/// maximal element takes the earlier position), `rank` = position + 1, and an
/// UNSET `@match`/`@name`/`@mode` still gets its attribute with a NULL value
/// (the value-NULL arm, tree.c:1914 — readable only by walking `properties`,
/// since `xmlGetProp` cannot tell it from a missing attribute).
#[test]
fn get_profile_information_builds_the_profile_doc_from_the_parked_rows() {
    let _guard = lock();
    // SAFETY: we own the context and every document for the whole call; the
    // returned doc is ours to free; the context's rows drop on the free road.
    unsafe {
        let style = parse_stylesheet_doc(template_style_doc());
        assert!(!style.is_null());
        let input = input_doc();
        let ctxt = crate::context::new_transform_context(style, input);
        assert!(!ctxt.is_null());
        // A profiled run leaves the bit and the parked rows (apply.rs's road).
        (*ctxt).profile = 1;
        // Collection order: A(time 100), B(time 0, 2 calls), C(time 0, 1 call).
        // The sort swaps B and C (equal times → the later row wins the earlier
        // position), giving A, C, B — ranks 1, 2, 3.
        crate::profrows::store(
            ctxt,
            vec![
                prof_row(Some("slow"), Some("/"), None, 1, 100),
                prof_row(None, None, None, 2, 0),
                prof_row(Some("last"), None, Some("m"), 1, 0),
            ],
        );
        let res = crate::apply::get_profile_information_export(ctxt.cast::<c_void>());
        assert!(!res.is_null(), "a profiled context answers the doc");
        let root = (*res).children;
        assert!(!root.is_null());
        assert_eq!(cstr((*root).name), "profile");
        // Three `<template>` children, in the sorted order A, C, B.
        let mut child = (*root).children;
        let mut ranks = Vec::new();
        let mut first_props = Vec::new();
        while !child.is_null() {
            assert_eq!(cstr((*child).name), "template");
            ranks.push(cstr(xmlGetProp(child, cz(c"rank"))));
            if ranks.len() == 1 {
                first_props = props_of(child);
            }
            child = (*child).next;
        }
        assert_eq!(ranks, vec!["1", "2", "3"], "rank = sorted position + 1");
        // A's attributes: rank, match, name, mode (NULL value — the attribute
        // EXISTS), calls, time, average.
        assert_eq!(
            first_props,
            vec![
                ("rank".to_string(), Some("1".to_string())),
                ("match".to_string(), Some("/".to_string())),
                ("name".to_string(), Some("slow".to_string())),
                ("mode".to_string(), None),
                ("calls".to_string(), Some("1".to_string())),
                ("time".to_string(), Some("100".to_string())),
                ("average".to_string(), Some("100".to_string())),
            ],
            "the attribute order and the NULL-valued mode"
        );
        xmlFreeDoc(res);
        crate::context::free_transform_context(ctxt);
        xmlFreeDoc(input);
        free_stylesheet(style);
    }
}

/// A profiled context whose run collected NO rows (nb == 0) still answers the
/// doc — an empty `<profile>` root (xsltutils.c:2506's loop simply does not
/// run); NULL would be the unprofiled answer (:2456-2457), which is not this.
#[test]
fn a_profiled_context_without_rows_answers_an_empty_profile_doc() {
    let _guard = lock();
    // SAFETY: we own the context and every document for the whole call; the
    // returned doc is ours to free.
    unsafe {
        let style = parse_stylesheet_doc(template_style_doc());
        assert!(!style.is_null());
        let input = input_doc();
        let ctxt = crate::context::new_transform_context(style, input);
        assert!(!ctxt.is_null());
        (*ctxt).profile = 1;
        // No rows parked (the run collected none).
        let res = crate::apply::get_profile_information_export(ctxt.cast::<c_void>());
        assert!(!res.is_null(), "profiled answers the doc, empty or not");
        let root = (*res).children;
        assert!(!root.is_null());
        assert_eq!(cstr((*root).name), "profile");
        assert!(
            (*root).children.is_null(),
            "no rows → no <template> children"
        );
        xmlFreeDoc(res);
        crate::context::free_transform_context(ctxt);
        xmlFreeDoc(input);
        free_stylesheet(style);
    }
}
