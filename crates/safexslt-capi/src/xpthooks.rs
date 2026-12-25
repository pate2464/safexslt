//! The xpathCtxt lookup hooks — the bodies `xsltNewTransformContext` registers
//! on the mirror's XPath context (transform.c:671-673, through the macros in
//! variables.h:30-35 and functions.h:27-30): `xsltXPathVariableLookup`
//! (variables.c:2269-2374) and `xsltXPathFunctionLookup` (functions.c:62-90).
//!
//! WHEN THEY FIRE: libxml2's OWN XPath engine consults `varLookupFunc`
//! (xpath.c:5049-5054) and `funcLookupFunc` (xpath.c:4902-4908) while it
//! evaluates over a context. Our engine never runs libxml2's evaluator over the
//! mirror — it evaluates on the arena — so the hooks fire only when the HOST
//! evaluates through `ctxt->xpathCtxt` itself. That is the fidelity road this
//! module pins: a host doing that must get the answers the real libxslt's hooks
//! give.
//!
//! WHERE THE ANSWERS COME FROM — the capi's own tables, through the mirror:
//! * A variable: [`crate::xsltfuncs::variable`] asks the running transform, and outside a
//!   run the table of evaluated globals. A missing one is reported.
//! * A function: the C's chain: the context's OWN funcHash FIRST (functions.c:79), the
//!   module registry on a MISS (:81-82). The funcHash counterpart is [`crate::extreg`]'s
//!   context table (the `xsltRegisterExtFunction` road). The unprefixed XSLT functions
//!   (functions.c:1090-1109) are in libxml2's own table: the context registers them.

use core::ffi::c_void;

use crate::libxml2::{XmlChar, XmlXPathContext};
use crate::libxslt::XsltTransformContext;

/// The `varLookupFunc` body — `xsltXPathVariableLookup` (variables.c:2269-2374):
/// the variable road's answer for libxml2's engine evaluating over this context.
///
/// # Safety
///
/// `data` is NULL or the live mirror transform context creation linked as
/// `varLookupData` (variables.h:31-32); `name` and `ns_uri` are NULL or
/// NUL-terminated strings live for the whole call. A non-NULL answer is libxml2
/// memory the caller frees with `xmlXPathFreeObject` (xpath.c:4231-4241).
pub(crate) unsafe extern "C" fn var_lookup(
    data: *mut c_void,
    name: *const XmlChar,
    ns_uri: *const XmlChar,
) -> *mut c_void {
    if data.is_null() || name.is_null() {
        // variables.c:2274-2275 — the C's own guard, before any lookup runs.
        return core::ptr::null_mut();
    }
    // SAFETY: `data` is the live mirror context per the contract above.
    unsafe { crate::xsltfuncs::variable(data.cast::<XsltTransformContext>(), name, ns_uri, true) }
        .cast()
}

/// The `funcLookupFunc` body — `xsltXPathFunctionLookup` (functions.c:62-90):
/// the function road's answer for libxml2's engine evaluating over this context.
///
/// # Safety
///
/// `data` is NULL or the live mirror XPath context creation linked as
/// `funcLookupData` (functions.h:28-30); `name` and `ns_uri` are NULL or
/// NUL-terminated strings live for the whole call. The answer is a stored code
/// address, never called here.
pub(crate) unsafe extern "C" fn func_lookup(
    data: *mut c_void,
    name: *const XmlChar,
    ns_uri: *const XmlChar,
) -> *mut c_void {
    if data.is_null() || name.is_null() || ns_uri.is_null() {
        // functions.c:67-68 — the C's own guard.
        return core::ptr::null_mut();
    }
    // The C's chain reads the context's OWN funcHash first (functions.c:79);
    // ours is the context table keyed by the mirror transform context, which
    // `extra` links (variables.h:35 — creation sets it). A context whose link
    // was cleared skips the context arm — the module registry still answers.
    // SAFETY: `data` is the live XPath context per the contract; `extra` is the
    // mirror context or NULL.
    let ctxt = unsafe { (*data.cast::<XmlXPathContext>()).extra };
    if !ctxt.is_null() {
        // SAFETY: `name`/`ns_uri` are live NUL-terminated C strings per the
        // contract; `c_bytes` only reads them and the table only compares.
        let name_bytes = unsafe { crate::extreg::c_bytes(name.cast::<c_void>()) };
        let uri_bytes = unsafe { crate::extreg::c_bytes(ns_uri.cast::<c_void>()) };
        if let Some(found) =
            crate::extreg::lookup_context_function(ctxt as usize, &name_bytes, &uri_bytes)
        {
            return found;
        }
    }
    // functions.c:81-82 — the module registry on a MISS (extensions.c:1454-1481;
    // the lookup does not read its context).
    // SAFETY: `name`/`ns_uri` are live C strings per the contract; the registry
    // only reads them.
    unsafe { crate::extreg::lookup_function(name.cast::<c_void>(), ns_uri.cast::<c_void>()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::libxml2::{
        XPATH_NUMBER, XmlDoc, XmlXPathObject, xmlAddChild, xmlDocSetRootElement, xmlFree,
        xmlFreeDoc, xmlHashCreate, xmlNewDoc, xmlNewDocNode, xmlNewNs, xmlNewProp, xmlSetNs,
        xmlStrdup,
    };
    use crate::libxslt::XsltStylesheet;
    use std::ffi::CStr;

    /// A CStr literal as an `xmlChar *` (the pointee signedness differs, the
    /// pointer does not).
    fn cz(s: &CStr) -> *const XmlChar {
        s.as_ptr().cast::<XmlChar>()
    }

    /// A stand-in code address: the registries only STORE and return pointers,
    /// nothing calls them (extreg.rs's test shape).
    fn sp(v: usize) -> *mut c_void {
        v as *mut c_void
    }

    /// A stylesheet document with the `xsl` prefix bound and `version='1.0'`
    /// (context.rs's `style_doc` shape, assembled by hand because the parser is
    /// banned for us). The caller appends the body with `add_elem`.
    fn style_doc() -> *mut XmlDoc {
        // SAFETY: we own the doc; parse_stylesheet_doc takes it on success and
        // free_stylesheet releases it.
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
            (*doc).URL = xmlStrdup(cz(c"style.xsl")) as *const XmlChar;
            doc
        }
    }

    /// Append one `xsl`-namespace child element to the stylesheet root with the
    /// given attribute pairs (globals.rs's `add_elem` shape).
    fn add_elem(doc: *mut XmlDoc, name: &CStr, attrs: &[(&CStr, &CStr)]) {
        // SAFETY: the doc and its root are live; libxml2 builds the node.
        unsafe {
            let root = (*doc).children;
            let xsl = (*root).ns;
            assert!(!xsl.is_null());
            let elem = xmlNewDocNode(doc, xsl, cz(name), core::ptr::null());
            assert!(!elem.is_null());
            for (k, v) in attrs {
                assert!(!xmlNewProp(elem, cz(k), cz(v)).is_null());
            }
            assert!(!xmlAddChild(root, elem).is_null());
        }
    }

    /// A minimal input document `<r/>` — the caller keeps it.
    fn input_doc() -> *mut XmlDoc {
        // SAFETY: we own the doc; the caller frees it after the context is gone.
        unsafe {
            let doc = xmlNewDoc(cz(c"1.0"));
            assert!(!doc.is_null());
            let root = xmlNewDocNode(doc, core::ptr::null_mut(), cz(c"r"), core::ptr::null());
            assert!(!root.is_null());
            xmlDocSetRootElement(doc, root);
            doc
        }
    }

    /// A context over a fresh style + input, plus the two pointers the caller
    /// must free at the end: the input doc and the style (the context never
    /// takes them). The lock serialises creation against the default-global
    /// round-trip test (context.rs's pattern: transform.c:699 reads the global
    /// at creation).
    fn fresh_context() -> (*mut XsltTransformContext, *mut XmlDoc, *mut XsltStylesheet) {
        // SAFETY: we own the docs for the whole call; the stylesheet takes the
        // style doc and free_stylesheet releases it, the context never takes
        // the input doc.
        unsafe {
            let _guard = crate::secprefs::DEFAULT_PREFS_LOCK
                .lock()
                .expect("default prefs lock");
            let doc = style_doc();
            let style = crate::stylesheet::parse_stylesheet_doc(doc);
            assert!(!style.is_null());
            let input = input_doc();
            let ctxt = crate::context::new_transform_context(style, input);
            assert!(!ctxt.is_null());
            (ctxt, input, style)
        }
    }

    #[test]
    fn the_lookup_guards_are_libxlts_own() {
        let _guard = crate::apply::tests::lock();
        // variables.c:2274-2275 / functions.c:67-68 — the guards answer NULL
        // before any lookup runs, so a NULL data/name/URI never dereferences.
        let (ctxt, input, style) = fresh_context();
        // SAFETY: we own the context, the input doc and the style for the
        // whole call; the teardown at the end releases all three.
        unsafe {
            // NULL data answers NULL on both roads without dereferencing.
            assert!(var_lookup(core::ptr::null_mut(), cz(c"g"), core::ptr::null()).is_null());
            assert!(func_lookup(core::ptr::null_mut(), cz(c"f"), cz(c"u")).is_null());
            let xpath = (*ctxt).xpathCtxt as *mut XmlXPathContext;
            // A real context, a NULL name (or URI) still answers NULL.
            assert!(
                var_lookup(ctxt.cast::<c_void>(), core::ptr::null(), core::ptr::null()).is_null()
            );
            assert!(func_lookup(xpath.cast::<c_void>(), core::ptr::null(), cz(c"u")).is_null());
            assert!(func_lookup(xpath.cast::<c_void>(), cz(c"f"), core::ptr::null()).is_null());
            crate::context::free_transform_context(ctxt);
            crate::stylesheet::free_stylesheet(style);
            xmlFreeDoc(input);
        }
    }

    #[test]
    fn var_lookup_routes_to_the_globals_table() {
        let _alone = crate::apply::tests::lock();
        // The hit: a computed global answers through the SAME object the
        // xsltVariableLookup export builds (globals.rs's utils.c round-trip
        // shape). The miss answers NULL — the C's "not been declared" line and
        // the state flip are the filed follow-up.
        let _guard = crate::secprefs::DEFAULT_PREFS_LOCK
            .lock()
            .expect("default prefs lock");
        // SAFETY: we own the docs, the style and the context for the whole
        // call; the teardown at the end releases all three.
        unsafe {
            let doc = style_doc();
            add_elem(doc, c"variable", &[(c"name", c"g"), (c"select", c"5")]);
            add_elem(doc, c"template", &[(c"match", c"/")]);
            let style = crate::stylesheet::parse_stylesheet_doc(doc);
            assert!(!style.is_null());
            let input = input_doc();
            let ctxt = crate::context::new_transform_context(style, input);
            assert!(!ctxt.is_null());
            let hash = xmlHashCreate(20);
            assert!(!hash.is_null());
            (*ctxt).globalVars = hash;
            assert_eq!(crate::globals::eval_global_variables(ctxt), 0);
            // variables.h:31-32 — the data IS the mirror context; the hook
            // answers the computed global's object.
            let o = var_lookup(ctxt.cast::<c_void>(), cz(c"g"), core::ptr::null());
            assert!(!o.is_null(), "the computed global must answer");
            let obj = o.cast::<XmlXPathObject>();
            assert_eq!((*obj).type_, XPATH_NUMBER);
            assert_eq!((*obj).floatval, 5.0);
            // A NUMBER block owns nothing else (xpath.c:4231-4241), so xmlFree
            // is the whole free.
            xmlFree(o);
            // A MISS answers NULL (the C's line + state flip are filed).
            assert!(var_lookup(ctxt.cast::<c_void>(), cz(c"h"), core::ptr::null()).is_null());
            crate::context::free_transform_context(ctxt);
            crate::stylesheet::free_stylesheet(style);
            xmlFreeDoc(input);
        }
    }

    #[test]
    fn func_lookup_reads_the_context_table_first_then_the_registry() {
        let _guard = crate::apply::tests::lock();
        // functions.c:79-82 — the context's OWN table FIRST, the module registry
        // on a MISS. The context table is keyed through `extra` (variables.h:35),
        // which creation links to the mirror context — so this also pins that
        // link: a NULL `extra` would skip the context arm and answer `mod_fn`.
        let (ctxt, input, style) = fresh_context();
        // SAFETY: we own the context, the input doc and the style for the whole
        // call; the teardown at the end releases all three.
        unsafe {
            let xpath = (*ctxt).xpathCtxt as *mut XmlXPathContext;
            let name_ptr = cz(c"xh-mod") as *const c_void;
            let uri_ptr = cz(c"urn:xh") as *const c_void;
            let mod_fn = sp(0x9001);
            let ctx_fn = sp(0x9002);
            // Module-only registration: the registry answers (functions.c:81-82).
            assert_eq!(
                crate::extreg::register_function(name_ptr, uri_ptr, mod_fn),
                0
            );
            assert_eq!(
                func_lookup(xpath.cast::<c_void>(), cz(c"xh-mod"), cz(c"urn:xh")),
                mod_fn
            );
            // The context's OWN table wins for the same key (functions.c:79).
            assert_eq!(
                crate::extreg::register_context_function(
                    ctxt.cast::<c_void>(),
                    name_ptr,
                    uri_ptr,
                    ctx_fn
                ),
                0
            );
            assert_eq!(
                func_lookup(xpath.cast::<c_void>(), cz(c"xh-mod"), cz(c"urn:xh")),
                ctx_fn
            );
            // A MISS answers NULL on both roads.
            assert!(
                func_lookup(xpath.cast::<c_void>(), cz(c"xh-none"), cz(c"urn:xh-none")).is_null()
            );
            // The context's free road drops its table entry; the registry entry
            // goes back through the unregister road (the registry is global).
            assert_eq!(crate::extreg::unregister_function(name_ptr, uri_ptr), 0);
            crate::context::free_transform_context(ctxt);
            crate::stylesheet::free_stylesheet(style);
            xmlFreeDoc(input);
        }
    }
}
