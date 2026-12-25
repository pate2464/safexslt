//! The extension-module data road — `style->extInfos` /
//! `ctxt->extInfos` and the four module callbacks around a run.
//!
//! libxslt fires a registered module's callbacks at four points (extensions.c):
//!
//! * **`styleInitFunc(style, URI)`** — at stylesheet parse, the tail of
//!   `xsltRegisterExtPrefix` per registered ext token whose URI carries a module
//!   (:583-597 → `xsltStyleGetExtData` → `xsltStyleInitializeStylesheetModule`
//!   :698-778). The return value lands in `style->extInfos[URI]` — the container
//!   is created even when the callback is NULL (userData stays NULL, :740-757).
//! * **`initFunc(ctxt, URI)`** — at transform-context creation,
//!   `xsltNewTransformContext` → `xsltInitCtxtExts` (transform.c:677 →
//!   extensions.c:1054-1082) scans the style's `extInfos` AND walks the import
//!   chain (`xsltNextImport`, :1069-1076), firing per entry of every style
//!   (`xsltInitCtxtExt` :970-1043: no module or no `initFunc` → skip; already in
//!   `ctxt->extInfos` → skip; the entry is stored EVEN when `initFunc` answers
//!   NULL, :1004-1010). The return value lands in `ctxt->extInfos[URI]`.
//! * **`shutdownFunc(ctxt, URI, data)`** — `xsltShutdownCtxtExts`
//!   (extensions.c:1119-1131), fired at transform.c:6042 (after the walk) and at
//!   transform.c:732 (`xsltFreeTransformContext`, first statement — a no-op once
//!   :6042 ran, because the hash is NULLed). The module comes from the ENTRY
//!   (`data->extModule`), not a re-lookup (:1090-1111).
//! * **`styleShutdownFunc(style, URI, data)`** — `xsltFreeStylesheet` →
//!   `xsltShutdownExts` (xslt.c:1023 → extensions.c:1171-1181), per
//!   `style->extInfos` entry (:1135-1160).
//!
//! The containers: C's `xsltExtData` is a libxml2-allocated `{extModule, extData}`
//! per URI in an `xmlHash` (extensions.c:231-246); the free road releases the
//! CONTAINER only — `extData` is the HOST's and is never freed (:255-265). Ours is
//! a `Box<ExtData>` behind the mirror's `extInfos` field (Rust-allocated, so
//! t.h:28-32's live-block counter never sees it — both sides end level), and the
//! stored `data` pointer is passed back to the shutdown callback untouched.
//!
//! `xsltGetExtData(ctxt, URI)` (exports.rs) is the read side: the stored value
//! when the entry exists, else the LAZY road (:896-958) — module lookup, `initFunc`
//! NULL → NULL, fire, a NULL answer stores NOTHING (:937-938), else the entry is
//! stored and the value returned.
//!
//! The IMPORT chain rides both roads: each imported mirror's OWN container is
//! filled at parse ([`crate::stylesheet::fill_imports`] fires
//! `style_init_all` per imported style, extensions.c:583-597) and
//! [`ctxt_init_all`] walks `xsltNextImport` (:1069-1076) firing every style's
//! entries with the context-side dedup (:995-1002).

use std::ffi::CString;

use core::ffi::c_void;

use safexslt::compile::Stylesheet;

use crate::extreg::{ExtModule, lookup_module};
use crate::libxml2::XmlChar;
use crate::libxslt::{XsltStylesheet, XsltTransformContext};

/// One registered module's data slot — C's `xsltExtData` container
/// (extensions.c:60-66: `extModule` + `extData`), plus the URI the C's hash keys
/// it by. `data` is the HOST's (the callback's return); we never free it.
struct ExtEntry {
    uri: Vec<u8>,
    module: ExtModule,
    data: *mut c_void,
}

/// The container behind a mirror's `extInfos` field — C's `xmlHash` of containers
/// (extensions.c:732-765 / :1000-1010), as ONE owned list. The field is `*mut
/// c_void`; the `Box` below is the only owner and the free roads take it back.
struct ExtData {
    entries: Vec<ExtEntry>,
}

/// `xsltStyleExtInitFunction` (extensions.h:96-99): `void *(xsltStylesheetPtr,
/// const xmlChar *)`.
type StyleExtInit = unsafe extern "C" fn(*mut XsltStylesheet, *const XmlChar) -> *mut c_void;

/// `xsltStyleExtShutdownFunction` (extensions.h:101-105): `void (xsltStylesheetPtr,
/// const xmlChar *, void *)`.
type StyleExtShutdown = unsafe extern "C" fn(*mut XsltStylesheet, *const XmlChar, *mut c_void);

/// `xsltExtInitFunction` (extensions.h:88-91): `void *(xsltTransformContextPtr,
/// const xmlChar *)`.
type CtxtExtInit = unsafe extern "C" fn(*mut XsltTransformContext, *const XmlChar) -> *mut c_void;

/// `xsltExtShutdownFunction` (extensions.h:93-95): `void (xsltTransformContextPtr,
/// const xmlChar *, void *)`.
type CtxtExtShutdown = unsafe extern "C" fn(*mut XsltTransformContext, *const XmlChar, *mut c_void);

/// Read a NUL-terminated C string into owned bytes (extreg.rs's `c_bytes`, the
/// same road — the registries and this module key by the same bytes).
///
/// # Safety
///
/// `p` is a valid, NUL-terminated C string (non-NULL).
unsafe fn c_bytes(p: *const c_void) -> Vec<u8> {
    // SAFETY: the caller's contract — `p` is a live C string.
    unsafe {
        std::ffi::CStr::from_ptr(p.cast::<core::ffi::c_char>())
            .to_bytes()
            .to_vec()
    }
}

/// The style-side init — `xsltRegisterExtPrefix`'s tail (extensions.c:583-597)
/// over the engine's registered URI set ([`Stylesheet::ext_uris`]): per URI with
/// a REGISTERED module, fire `styleInitFunc` and store the container. A URI
/// without a module is skipped entirely (the C calls `xsltStyleGetExtData` only
/// when the module lookup hits, :593-597), so a style with no registered modules
/// leaves `extInfos` NULL — the shape every ordinary parse keeps.
///
/// The container is created even when `styleInitFunc` is NULL (userData stays
/// NULL, extensions.c:740-757), and the ENTRY is stored — the eager context init
/// (:970-1043) still fires `initFunc` for it.
///
/// # Safety
///
/// `style` is a live mirror [`crate::stylesheet::parse_stylesheet_doc`] handed
/// back and not yet freed; `engine` is its compiled stylesheet, live for the call.
/// The callbacks are code addresses the host's registration handed us.
pub unsafe fn style_init_all(style: *mut XsltStylesheet, engine: &Stylesheet) {
    if style.is_null() {
        return;
    }
    for uri in &engine.ext_uris {
        // No namespace name of a parsed document has a NUL inside.
        if let Ok(uri) = CString::new(uri.as_bytes()) {
            // SAFETY: the contract above.
            unsafe { style_ext_data(style, uri.as_ptr().cast()) };
        }
    }
}

/// `xsltStyleGetExtData` (extensions.c:794-843): what the module's `styleInitFunc` returned
/// for this stylesheet. The first question calls it. NULL for an unknown module.
///
/// # Safety
///
/// `style` is NULL or live, `uri` NULL or NUL-terminated.
pub unsafe fn style_ext_data(style: *mut XsltStylesheet, uri: *const c_void) -> *mut c_void {
    if style.is_null() || uri.is_null() {
        return core::ptr::null_mut();
    }
    // SAFETY: the contract above; the callback is live code the host registered.
    unsafe {
        let bytes = c_bytes(uri);
        if let Some(entry) = style_entry(style, &bytes) {
            return entry.data;
        }
        let Some(module) = lookup_module(uri) else {
            return core::ptr::null_mut();
        };
        // The entry exists without a callback too (extensions.c:740-757).
        let data = if module.style_init.is_null() {
            core::ptr::null_mut()
        } else {
            let init = std::mem::transmute::<*mut c_void, StyleExtInit>(module.style_init);
            init(style, uri.cast())
        };
        if (*style).extInfos.is_null() {
            let empty = Box::new(ExtData {
                entries: Vec::new(),
            });
            (*style).extInfos = Box::into_raw(empty).cast();
        }
        let infos = &mut *(*style).extInfos.cast::<ExtData>();
        infos.entries.push(ExtEntry {
            uri: bytes,
            module,
            data,
        });
        data
    }
}

/// `xsltGetExtInfo` (extensions.c:1829-1848): the same without calling anything.
///
/// # Safety
///
/// As [`style_ext_data`].
pub unsafe fn style_ext_info(style: *mut XsltStylesheet, uri: *const c_void) -> *mut c_void {
    if style.is_null() || uri.is_null() {
        return core::ptr::null_mut();
    }
    // SAFETY: the contract above.
    let entry = unsafe { style_entry(style, &c_bytes(uri)) };
    entry.map_or(core::ptr::null_mut(), |entry| entry.data)
}

/// A module's entry in the stylesheet's list.
///
/// # Safety
///
/// `style` is live. The reference must not outlive the next change of the list.
unsafe fn style_entry<'a>(style: *mut XsltStylesheet, uri: &[u8]) -> Option<&'a ExtEntry> {
    // SAFETY: the field is NULL or this module's own list.
    let infos = unsafe { (*style).extInfos.cast::<ExtData>().as_ref() }?;
    infos.entries.iter().find(|entry| entry.uri == uri)
}

/// The style-side shutdown — `xsltShutdownExts` (xslt.c:1023 → extensions.c:
/// 1171-1181): per entry fire `styleShutdownFunc` with the ENTRY's module and the
/// stored userData, then release the container. The userData is the HOST's
/// (:255-265 frees the container only), so it is passed back untouched.
///
/// # Safety
///
/// `style` is NULL or a live mirror `parse_stylesheet_doc` handed back and not
/// yet freed. Calling this twice on the same pointer is a no-op the second time
/// (the field is NULLed), as in C.
pub unsafe fn style_shutdown_all(style: *mut XsltStylesheet) {
    if style.is_null() {
        return;
    }
    // SAFETY: `style` is live (contract above); the field is NULL-or-our own Box.
    unsafe {
        let raw = (*style).extInfos;
        if raw.is_null() {
            return;
        }
        (*style).extInfos = core::ptr::null_mut();
        let data = Box::from_raw(raw.cast::<ExtData>());
        for entry in &data.entries {
            if entry.module.style_shutdown.is_null() {
                continue;
            }
            // The URI bytes came from an XML namespace URI: no interior NUL, so
            // the conversion cannot fail (skip defensively if it ever does).
            let Ok(uri_c) = CString::new(entry.uri.as_slice()) else {
                continue;
            };
            // SAFETY: `style` is the live mirror; `uri_c` is NUL-terminated for
            // the whole call; `entry.data` is the value the host's own callback
            // returned (it keeps ownership); the callback is a code address the
            // host's registration handed us.
            let f: StyleExtShutdown = std::mem::transmute::<usize, StyleExtShutdown>(
                entry.module.style_shutdown as usize,
            );
            f(style, uri_c.as_ptr().cast::<XmlChar>(), entry.data);
        }
        // `data` drops here: the container (Rust-allocated) is released; the
        // userData pointers inside are the HOST's and are never freed (C:
        // extensions.c:255-265).
    }
}

/// The context-side init — `xsltInitCtxtExts` (transform.c:677 → extensions.c:
/// 1054-1082) over the IMPORT CHAIN: the principal's container first, then
/// `xsltNextImport`'s precedence order (:1069-1076 — `style = xsltNextImport
/// (style)` until NULL), firing each style's OWN entries. Per entry skip a NULL
/// `initFunc` (:987-993) or an already-fired URI (:995-1002 — the dedup is
/// against the CONTEXT's entries, so a URI an earlier style already fired is
/// skipped here), else fire `initFunc` and store the entry EVEN when the answer
/// is NULL (:1004-1010).
///
/// # Safety
///
/// `ctxt` is fresh zeroed libxml2 memory of this struct's size (its `extInfos`
/// is NULL); `style` is a live mirror whose container [`style_init_all`] filled
/// (or NULL), and every mirror [`crate::stylesheet::next_import`] reaches along
/// the chain is a live [`fill_imports`] mirror likewise filled (or NULL). The
/// callback is a code address the host's registration handed us.
pub unsafe fn ctxt_init_all(ctxt: *mut XsltTransformContext, style: *mut XsltStylesheet) {
    if ctxt.is_null() || style.is_null() {
        return;
    }
    // SAFETY: see the contract above; the field reads are of live libxml2 memory.
    unsafe {
        let mut entries: Vec<ExtEntry> = Vec::new();
        // extensions.c:1069-1076 — the chain walk: principal → next_import → ...
        let mut cur = style;
        while !cur.is_null() {
            let raw = (*cur).extInfos;
            if raw.is_null() {
                cur = crate::stylesheet::next_import(cur);
                continue;
            }
            let style_data = &*raw.cast::<ExtData>();
            for entry in &style_data.entries {
                if entry.module.init.is_null() {
                    continue;
                }
                if entries.iter().any(|e| e.uri == entry.uri) {
                    continue;
                }
                let Ok(uri_c) = CString::new(entry.uri.as_slice()) else {
                    continue;
                };
                // SAFETY: `ctxt` is the live context the C passes; `uri_c` is
                // NUL-terminated for the whole call; the callback is a code
                // address the host's registration handed us.
                let f: CtxtExtInit =
                    std::mem::transmute::<usize, CtxtExtInit>(entry.module.init as usize);
                let data = f(ctxt, uri_c.as_ptr().cast::<XmlChar>());
                // extensions.c:1004-1010 — the entry is stored even on a NULL
                // answer (the C creates the container either way).
                entries.push(ExtEntry {
                    uri: entry.uri.clone(),
                    module: entry.module,
                    data,
                });
            }
            cur = crate::stylesheet::next_import(cur);
        }
        if entries.is_empty() {
            // The C creates the hash only when the first entry lands (:1017-1021).
            return;
        }
        let boxed = Box::into_raw(Box::new(ExtData { entries }));
        (*ctxt).extInfos = boxed.cast::<c_void>();
    }
}

/// The context-side shutdown — `xsltShutdownCtxtExts` (transform.c:732 →
/// extensions.c:1119-1131): per entry fire `shutdownFunc` with the ENTRY's module
/// and the stored userData (the module comes from the entry, NOT a re-lookup,
/// :1090-1111 — the registry may have changed mid-run), then release the
/// container. A NULL `shutdownFunc` skips (:1102-1105).
///
/// # Safety
///
/// `ctxt` is NULL or a live context `new_transform_context` handed back and not
/// yet freed. Calling this twice on the same pointer is a no-op the second time
/// (the field is NULLed), as in C — that is exactly the transform.c:732-after-
/// :6042 shape.
pub unsafe fn ctxt_shutdown_all(ctxt: *mut XsltTransformContext) {
    if ctxt.is_null() {
        return;
    }
    // SAFETY: `ctxt` is live (contract above); the field is NULL-or-our own Box.
    unsafe {
        let raw = (*ctxt).extInfos;
        if raw.is_null() {
            return;
        }
        (*ctxt).extInfos = core::ptr::null_mut();
        let data = Box::from_raw(raw.cast::<ExtData>());
        for entry in &data.entries {
            if entry.module.shutdown.is_null() {
                continue;
            }
            let Ok(uri_c) = CString::new(entry.uri.as_slice()) else {
                continue;
            };
            // SAFETY: `ctxt` is the live context; `uri_c` is NUL-terminated for
            // the whole call; `entry.data` is the value the host's own callback
            // returned (it keeps ownership); the callback is a code address the
            // host's registration handed us.
            let f: CtxtExtShutdown =
                std::mem::transmute::<usize, CtxtExtShutdown>(entry.module.shutdown as usize);
            f(ctxt, uri_c.as_ptr().cast::<XmlChar>(), entry.data);
        }
        // `data` drops here: the container is released; the userData is the
        // HOST's (C: extensions.c:255-265 frees the container only).
    }
}

/// `xsltGetExtData` (extensions.c:896-958) — the read side ext_element.c:15 rides:
/// the stored value when the entry exists, else the LAZY road — module lookup
/// (NULL module → NULL, :919-926), NULL `initFunc` → NULL (:927-928), fire, a
/// NULL answer stores NOTHING (:937-938), else the entry is stored (:940-950) and
/// the value returned.
///
/// One recorded divergence, OOM-only and unobservable: C creates the hash even
/// when the module lookup then MISSES (:903-907), leaving an empty non-NULL
/// `extInfos`; we create nothing until the first stored entry. No host reads the
/// field, so the shape is unobservable.
///
/// # Safety
///
/// `ctxt` is NULL or a live context (the field may be NULL or our own Box — a
/// lazy store may run on the deep-stack worker while the caller's frame is blocked
/// in the join, so no other thread touches it); `uri` is NULL or a NUL-terminated
/// C string the caller owns for the whole call.
pub unsafe fn get_ext_data(ctxt: *mut XsltTransformContext, uri: *const c_void) -> *mut c_void {
    if ctxt.is_null() || uri.is_null() {
        // extensions.c:899-901.
        return core::ptr::null_mut();
    }
    // SAFETY: see the contract above.
    unsafe {
        let uri_bytes = c_bytes(uri);
        let raw = (*ctxt).extInfos;
        if !raw.is_null() {
            let data = &*raw.cast::<ExtData>();
            if let Some(entry) = data.entries.iter().find(|e| e.uri == uri_bytes) {
                // extensions.c:908-915 — the stored value, entry exists or not.
                return entry.data;
            }
        }
        // The lazy road (:917-956): the module registry, then `initFunc`.
        let Some(module) = lookup_module(uri) else {
            return core::ptr::null_mut();
        };
        if module.init.is_null() {
            return core::ptr::null_mut();
        }
        // SAFETY: `ctxt` is the live context; `uri` is NUL-terminated for the
        // whole call; the callback is a code address the host's registration
        // handed us.
        let f: CtxtExtInit = std::mem::transmute::<usize, CtxtExtInit>(module.init as usize);
        let ext_data = f(ctxt, uri.cast::<XmlChar>());
        if ext_data.is_null() {
            // :937-938 — a NULL answer stores NOTHING.
            return core::ptr::null_mut();
        }
        // :940-950 — store the entry; the field is NULL-or-our own Box.
        let mut entries = if raw.is_null() {
            Vec::new()
        } else {
            let mut data = Box::from_raw(raw.cast::<ExtData>());
            core::mem::take(&mut data.entries)
        };
        entries.push(ExtEntry {
            uri: uri_bytes,
            module,
            data: ext_data,
        });
        let boxed = Box::into_raw(Box::new(ExtData { entries }));
        (*ctxt).extInfos = boxed.cast::<c_void>();
        ext_data
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apply::tests::{input_doc, lock, template_style_doc};
    use crate::libxml2::{
        xmlAddChild, xmlDocSetRootElement, xmlFreeDoc, xmlNewDoc, xmlNewDocNode, xmlNewNs,
        xmlNewProp, xmlSetNs, xmlStrdup,
    };
    use crate::stylesheet::{free_stylesheet, parse_stylesheet_doc};
    use std::ffi::CStr;
    use std::sync::Mutex;

    fn cz(s: &CStr) -> *const XmlChar {
        s.as_ptr() as *const XmlChar
    }

    /// What the callbacks saw — addresses ride as `usize` (a raw pointer is not
    /// `Send`; the callbacks run on whatever thread the road is on). The format is
    /// `"<kind> <uri> <data>"`, the data the pointer's bytes spelled out (the test
    /// callbacks return static strings).
    static SEEN: Mutex<Vec<String>> = Mutex::new(Vec::new());

    /// `m_init`'s shape (ext_element.c:17): answer a static string. The record
    /// carries the RETURN value, so the assertion sees what the caller stores.
    unsafe extern "C" fn t_init(
        _ctxt: *mut XsltTransformContext,
        uri: *const XmlChar,
    ) -> *mut c_void {
        // SAFETY: `ctxt` is the live context; `uri` is NUL-terminated; the flag is
        // a static.
        unsafe {
            let data = c"adata".as_ptr() as *mut c_void;
            record("init", uri, data);
            data
        }
    }

    /// `m_shut`'s shape (ext_element.c:18): record the userData it was handed.
    unsafe extern "C" fn t_shut(
        _ctxt: *mut XsltTransformContext,
        uri: *const XmlChar,
        data: *mut c_void,
    ) {
        // SAFETY: `ctxt` is the live context; `uri`/`data` are NUL-terminated or
        // NULL; the flag is a static.
        unsafe {
            record("shutdown", uri, data);
        }
    }

    /// `s_init`'s shape (ext_element.c:19). The record carries the RETURN value.
    unsafe extern "C" fn t_style_init(
        _style: *mut XsltStylesheet,
        uri: *const XmlChar,
    ) -> *mut c_void {
        // SAFETY: `style` is the live mirror; `uri` is NUL-terminated.
        unsafe {
            let data = c"sdata".as_ptr() as *mut c_void;
            record("style init", uri, data);
            data
        }
    }

    /// `s_shut`'s shape (ext_element.c:20).
    unsafe extern "C" fn t_style_shut(
        _style: *mut XsltStylesheet,
        uri: *const XmlChar,
        data: *mut c_void,
    ) {
        // SAFETY: `style` is the live mirror; `uri`/`data` are NUL-terminated or NULL.
        unsafe {
            record("style shutdown", uri, data);
        }
    }

    /// Record `"<kind> <uri> <data-as-bytes>"`.
    ///
    /// # Safety
    ///
    /// `uri` is NUL-terminated or NULL; `data` is NULL or a NUL-terminated string
    /// the test's own callbacks returned (statics).
    unsafe fn record(kind: &str, uri: *const XmlChar, data: *mut c_void) {
        // SAFETY: see the contract above.
        unsafe {
            let uri = if uri.is_null() {
                String::new()
            } else {
                CStr::from_ptr(uri as *const core::ffi::c_char)
                    .to_string_lossy()
                    .into_owned()
            };
            let data = if data.is_null() {
                String::new()
            } else {
                CStr::from_ptr(data as *const core::ffi::c_char)
                    .to_string_lossy()
                    .into_owned()
            };
            SEEN.lock()
                .expect("seen lock")
                .push(format!("{kind} {uri} {data}"));
        }
    }

    /// A stylesheet whose root declares the ext token bound to `urn:<tag>` — the
    /// shape `xsltRegisterExtPrefix`'s tail fires for. The tag keeps every test's
    /// URI distinct (the registry is process-wide and `cargo test` runs in
    /// parallel).
    fn ext_style_doc(tag: &str) -> *mut crate::libxml2::XmlDoc {
        // SAFETY: we own the doc; `parse_stylesheet_doc` takes it on success.
        unsafe {
            let doc = template_style_doc();
            let root = (*doc).children;
            let uri = CString::new(format!("urn:{tag}")).unwrap();
            let pfx = CString::new(format!("t{tag}")).unwrap();
            let ns = xmlNewNs(
                root,
                uri.as_ptr().cast::<XmlChar>(),
                pfx.as_ptr().cast::<XmlChar>(),
            );
            assert!(!ns.is_null());
            assert!(
                !xmlNewProp(
                    root,
                    cz(c"extension-element-prefixes"),
                    pfx.as_ptr().cast::<XmlChar>()
                )
                .is_null()
            );
            doc
        }
    }

    /// Register the four test callbacks under `urn:<tag>`; answers the registration
    /// code.
    fn register(tag: &str) {
        // SAFETY: the URI/name strings are NUL-terminated CStrings owned by the
        // caller's frame for the whole call; the callbacks are code addresses.
        unsafe {
            let uri = CString::new(format!("urn:{tag}")).unwrap();
            assert_eq!(
                crate::extreg::register_module(
                    uri.as_ptr().cast::<c_void>(),
                    t_init as *const () as *mut c_void,
                    t_shut as *const () as *mut c_void,
                    t_style_init as *const () as *mut c_void,
                    t_style_shut as *const () as *mut c_void,
                ),
                0
            );
        }
    }

    /// The whole road on a real parse + context: `style init` fires at parse,
    /// `init` at context creation, `xsltGetExtData` answers the stored value,
    /// `shutdown` at context free and `style shutdown` at stylesheet free — the
    /// ext_element.c shape (its :17-20 callbacks), pinned end to end.
    #[test]
    fn the_module_callbacks_fire_around_a_parse_and_run() {
        let _guard = lock();
        // SAFETY: every document is ours for the whole test; the style doc is TAKEN
        // by parse and released by `free_stylesheet`; `ctxt` is ours.
        unsafe {
            SEEN.lock().expect("seen lock").clear();
            register("m44b-full");
            let style = parse_stylesheet_doc(ext_style_doc("m44b-full"));
            assert!(!style.is_null());
            // The parse fired the style-side init (extensions.c:583-597).
            assert_eq!(
                SEEN.lock().expect("seen lock").clone(),
                vec!["style init urn:m44b-full sdata".to_string()],
                "styleInitFunc fired at parse with the style pointer and the URI"
            );
            // The container is on the mirror's field (the field, now filled).
            assert!(
                !(*style).extInfos.is_null(),
                "extInfos carries the module container"
            );
            let input = input_doc();
            let ctxt = crate::context::new_transform_context(style, input);
            assert!(!ctxt.is_null());
            // The context creation fired initFunc (transform.c:677).
            assert_eq!(
                SEEN.lock().expect("seen lock").clone(),
                vec![
                    "style init urn:m44b-full sdata".to_string(),
                    "init urn:m44b-full adata".to_string(),
                ],
                "initFunc fired at context creation"
            );
            // xsltGetExtData answers the stored value WITHOUT re-firing.
            let uri = CString::new("urn:m44b-full").unwrap();
            let got = get_ext_data(ctxt, uri.as_ptr().cast::<c_void>());
            assert_eq!(
                CStr::from_ptr(got as *const core::ffi::c_char)
                    .to_string_lossy()
                    .into_owned(),
                "adata"
            );
            assert_eq!(
                SEEN.lock().expect("seen lock").len(),
                2,
                "the stored entry answers without re-firing initFunc"
            );
            // The context free fires shutdownFunc with the stored userData
            // (transform.c:732 → extensions.c:1119-1131).
            crate::context::free_transform_context(ctxt);
            assert_eq!(
                SEEN.lock().expect("seen lock").clone(),
                vec![
                    "style init urn:m44b-full sdata".to_string(),
                    "init urn:m44b-full adata".to_string(),
                    "shutdown urn:m44b-full adata".to_string(),
                ],
                "shutdownFunc fired at context free with the initFunc's answer"
            );
            // The stylesheet free fires styleShutdownFunc with ITS userData
            // (xslt.c:1023 → extensions.c:1171-1181).
            free_stylesheet(style);
            assert_eq!(
                SEEN.lock().expect("seen lock").clone(),
                vec![
                    "style init urn:m44b-full sdata".to_string(),
                    "init urn:m44b-full adata".to_string(),
                    "shutdown urn:m44b-full adata".to_string(),
                    "style shutdown urn:m44b-full sdata".to_string(),
                ],
                "styleShutdownFunc fired at stylesheet free"
            );
            xmlFreeDoc(input);
        }
    }

    /// The LAZY road of `xsltGetExtData` (extensions.c:917-956): a context whose
    /// `extInfos` is NULL (the shape a host-supplied context has — transform.c:
    /// 5868-5871 never runs `xsltInitCtxtExts` for one) fires `initFunc` on first
    /// read, stores the entry and answers it; a second read answers WITHOUT
    /// re-firing; the stored entry still shuts down at context free.
    #[test]
    fn get_ext_data_fires_lazily_and_stores_the_answer() {
        let _guard = lock();
        // SAFETY: every document is ours; `ctxt` is ours — libxslt never frees a
        // context it was handed (transform.c:6201-6202).
        unsafe {
            SEEN.lock().expect("seen lock").clear();
            register("m44b-lazy");
            // A style with NO ext token: its `ext_uris` is empty, so the eager init
            // stores nothing and the context's `extInfos` stays NULL — the host-
            // context shape, without needing a user_ctxt road.
            let style = parse_stylesheet_doc(template_style_doc());
            assert!(!style.is_null());
            assert!((*style).extInfos.is_null(), "no ext token: no container");
            let input = input_doc();
            let ctxt = crate::context::new_transform_context(style, input);
            assert!(!ctxt.is_null());
            assert!((*ctxt).extInfos.is_null(), "the eager init stored nothing");
            let uri = CString::new("urn:m44b-lazy").unwrap();
            let got = get_ext_data(ctxt, uri.as_ptr().cast::<c_void>());
            assert_eq!(
                CStr::from_ptr(got as *const core::ffi::c_char)
                    .to_string_lossy()
                    .into_owned(),
                "adata"
            );
            assert_eq!(
                SEEN.lock().expect("seen lock").clone(),
                vec!["init urn:m44b-lazy adata".to_string()],
                "the lazy road fired initFunc once on a NULL extInfos"
            );
            let again = get_ext_data(ctxt, uri.as_ptr().cast::<c_void>());
            assert_eq!(again, got, "the stored entry answers the second read");
            assert_eq!(
                SEEN.lock().expect("seen lock").len(),
                1,
                "the second read did NOT re-fire"
            );
            // The lazily-stored entry still shuts down at context free.
            crate::context::free_transform_context(ctxt);
            assert_eq!(
                SEEN.lock().expect("seen lock").clone(),
                vec![
                    "init urn:m44b-lazy adata".to_string(),
                    "shutdown urn:m44b-lazy adata".to_string(),
                ],
                "the lazy entry shuts down with the context"
            );
            xmlFreeDoc(input);
            free_stylesheet(style);
        }
    }

    /// A MISS answers NULL and fires nothing (extensions.c:919-926): a URI no
    /// module is registered under, and a NULL ctxt/URI.
    #[test]
    fn get_ext_data_answers_null_for_a_miss_and_nulls() {
        let _guard = lock();
        // SAFETY: every document is ours; `ctxt` is ours.
        unsafe {
            SEEN.lock().expect("seen lock").clear();
            register("m44b-miss");
            let style = parse_stylesheet_doc(ext_style_doc("m44b-miss"));
            assert!(!style.is_null());
            let input = input_doc();
            let ctxt = crate::context::new_transform_context(style, input);
            assert!(!ctxt.is_null());
            let uri = CString::new("urn:m44b-unregistered").unwrap();
            assert!(
                get_ext_data(ctxt, uri.as_ptr().cast::<c_void>()).is_null(),
                "an unregistered URI answers NULL"
            );
            assert!(get_ext_data(core::ptr::null_mut(), uri.as_ptr().cast::<c_void>()).is_null());
            assert!(get_ext_data(ctxt, core::ptr::null()).is_null());
            assert_eq!(
                SEEN.lock().expect("seen lock").len(),
                2,
                "a MISS fires nothing beyond the parse's style init and the eager init"
            );
            crate::context::free_transform_context(ctxt);
            xmlFreeDoc(input);
            free_stylesheet(style);
        }
    }

    /// A stylesheet with NO registered module leaves `extInfos` NULL — the shape every ordinary
    /// parse keeps (extensions.c:732-736 runs only after the
    /// module lookup hits), so the eager init and both shutdowns are no-ops.
    #[test]
    fn an_unregistered_ext_prefix_leaves_ext_infos_null() {
        let _guard = lock();
        // SAFETY: every document is ours.
        unsafe {
            SEEN.lock().expect("seen lock").clear();
            let style = parse_stylesheet_doc(ext_style_doc("m44b-none"));
            assert!(!style.is_null());
            assert!(
                (*style).extInfos.is_null(),
                "no module under the URI: extInfos stays NULL"
            );
            let input = input_doc();
            let ctxt = crate::context::new_transform_context(style, input);
            assert!(!ctxt.is_null());
            assert!((*ctxt).extInfos.is_null(), "the eager init stored nothing");
            crate::context::free_transform_context(ctxt);
            xmlFreeDoc(input);
            free_stylesheet(style);
            assert!(
                SEEN.lock().expect("seen lock").is_empty(),
                "no callback fired"
            );
        }
    }

    /// Write an imported stylesheet file `<href>` into `dir`, carrying the ext
    /// token `urn:<tag>` bound to the prefix `t<tag>` — the shape an imported
    /// style's OWN `xsltRegisterExtPrefix` tail fires for (xslt.c:6488 on the
    /// imported style).
    fn write_import_file(dir: &std::path::Path, href: &str, tag: &str) {
        let body = format!(
            "<xsl:stylesheet version='1.0' xmlns:xsl='http://www.w3.org/1999/XSL/Transform' xmlns:t{tag}='urn:{tag}' extension-element-prefixes='t{tag}'><xsl:template match='/'><o/></xsl:template></xsl:stylesheet>"
        );
        std::fs::write(dir.join(href), body).unwrap();
    }

    /// A principal doc carrying the ext token `urn:<tag>` (prefix `t<tag>`) AND
    /// one `xsl:import` element per `(href, _)` pair — the imports come FIRST,
    /// because `xsltParseStylesheetTop`'s import loop stops at the first
    /// non-import element (a later import is "misplaced", xslt.c:6215-6217).
    /// The doc's URL points at `dir` so the hrefs resolve there (copy-IN carries
    /// doc->URL; the engine's import road resolves against it).
    fn ext_import_doc(
        tag: &str,
        imports: &[(&str, &str)],
        dir: &std::path::Path,
    ) -> *mut crate::libxml2::XmlDoc {
        // SAFETY: we own the doc until parse takes it.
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
            let uri = CString::new(format!("urn:{tag}")).unwrap();
            let pfx = CString::new(format!("t{tag}")).unwrap();
            let ns = xmlNewNs(
                root,
                uri.as_ptr().cast::<XmlChar>(),
                pfx.as_ptr().cast::<XmlChar>(),
            );
            assert!(!ns.is_null());
            assert!(
                !xmlNewProp(
                    root,
                    cz(c"extension-element-prefixes"),
                    pfx.as_ptr().cast::<XmlChar>()
                )
                .is_null()
            );
            for (href, _) in imports {
                let imp_node = xmlNewDocNode(doc, xsl, cz(c"import"), core::ptr::null());
                assert!(!imp_node.is_null());
                let h = CString::new(*href).unwrap();
                assert!(!xmlNewProp(imp_node, cz(c"href"), h.as_ptr().cast::<XmlChar>()).is_null());
                assert!(!xmlAddChild(root, imp_node).is_null());
            }
            let tmpl = xmlNewDocNode(doc, xsl, cz(c"template"), core::ptr::null());
            assert!(!tmpl.is_null());
            assert!(!xmlNewProp(tmpl, cz(c"match"), cz(c"/")).is_null());
            assert!(!xmlAddChild(root, tmpl).is_null());
            xmlDocSetRootElement(doc, root);
            let url = dir.join("style.xsl").to_string_lossy().replace('\\', "/");
            let curl = CString::new(url.as_str()).unwrap();
            (*doc).URL = xmlStrdup(curl.as_ptr() as *const XmlChar) as *const XmlChar;
            doc
        }
    }

    /// The IMPORT chain, end to end: the principal's `styleInitFunc` fires
    /// BEFORE the imported style's (xslt.c:6488 before :6498 → imports.c:171),
    /// the imported mirror carries its OWN container, context creation fires
    /// `initFunc` for BOTH styles (principal first — extensions.c:1069-1076),
    /// both entries answer through the stored containers, both shut down with
    /// the context, and the stylesheet free fires both `styleShutdownFunc`s
    /// (the principal's at xslt.c:1023, the imported style's through the
    /// :1051-1052 list free).
    #[test]
    fn the_import_chain_fires_the_module_callbacks() {
        let _guard = lock();
        let dir = std::env::temp_dir().join("safexslt-test-m44ce-chain");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        write_import_file(&dir, "imp.xsl", "m44cei");
        // SAFETY: every document is ours for the whole test; the style doc is
        // TAKEN by parse and released by `free_stylesheet`; `ctxt` is ours.
        unsafe {
            SEEN.lock().expect("seen lock").clear();
            register("m44cep");
            register("m44cei");
            let style =
                parse_stylesheet_doc(ext_import_doc("m44cep", &[("imp.xsl", "m44cei")], &dir));
            assert!(
                !style.is_null(),
                "a stylesheet with an ext-carrying import parses"
            );
            assert_eq!(
                SEEN.lock().expect("seen lock").clone(),
                vec![
                    "style init urn:m44cep sdata".to_string(),
                    "style init urn:m44cei sdata".to_string(),
                ],
                "the principal's styleInitFunc fires before the imported style's"
            );
            let imp = (*style).imports;
            assert!(!imp.is_null(), "the import mirror exists");
            assert!(
                !(*style).extInfos.is_null(),
                "the principal's container is filled"
            );
            assert!(
                !(*imp).extInfos.is_null(),
                "the imported style carries its OWN container"
            );
            let input = input_doc();
            let ctxt = crate::context::new_transform_context(style, input);
            assert!(!ctxt.is_null());
            assert_eq!(
                SEEN.lock().expect("seen lock").clone(),
                vec![
                    "style init urn:m44cep sdata".to_string(),
                    "style init urn:m44cei sdata".to_string(),
                    "init urn:m44cep adata".to_string(),
                    "init urn:m44cei adata".to_string(),
                ],
                "initFunc fired for both styles, principal first"
            );
            let up = CString::new("urn:m44cep").unwrap();
            let ui = CString::new("urn:m44cei").unwrap();
            let gp = get_ext_data(ctxt, up.as_ptr().cast::<c_void>());
            let gi = get_ext_data(ctxt, ui.as_ptr().cast::<c_void>());
            assert_eq!(
                CStr::from_ptr(gp as *const core::ffi::c_char)
                    .to_string_lossy()
                    .into_owned(),
                "adata"
            );
            assert_eq!(
                CStr::from_ptr(gi as *const core::ffi::c_char)
                    .to_string_lossy()
                    .into_owned(),
                "adata"
            );
            assert_eq!(
                SEEN.lock().expect("seen lock").len(),
                4,
                "the stored entries answer without re-firing"
            );
            crate::context::free_transform_context(ctxt);
            assert_eq!(
                SEEN.lock().expect("seen lock").clone(),
                vec![
                    "style init urn:m44cep sdata".to_string(),
                    "style init urn:m44cei sdata".to_string(),
                    "init urn:m44cep adata".to_string(),
                    "init urn:m44cei adata".to_string(),
                    "shutdown urn:m44cep adata".to_string(),
                    "shutdown urn:m44cei adata".to_string(),
                ],
                "both context entries shut down with the context"
            );
            free_stylesheet(style);
            assert_eq!(
                SEEN.lock().expect("seen lock").clone(),
                vec![
                    "style init urn:m44cep sdata".to_string(),
                    "style init urn:m44cei sdata".to_string(),
                    "init urn:m44cep adata".to_string(),
                    "init urn:m44cei adata".to_string(),
                    "shutdown urn:m44cep adata".to_string(),
                    "shutdown urn:m44cei adata".to_string(),
                    "style shutdown urn:m44cep sdata".to_string(),
                    "style shutdown urn:m44cei sdata".to_string(),
                ],
                "the principal's styleShutdownFunc fires before the imported style's"
            );
            xmlFreeDoc(input);
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    /// The context-side dedup (extensions.c:995-1002): a URI an earlier style
    /// already fired is SKIPPED for the later styles — `initFunc` fires ONCE
    /// across the chain even when both styles carry the URI, while each style's
    /// OWN container still fires its `styleInitFunc` (C: separate hashes per
    /// style, extensions.c:732-765) and shuts down separately.
    #[test]
    fn the_chain_dedups_a_uri_an_earlier_style_already_fired() {
        let _guard = lock();
        let dir = std::env::temp_dir().join("safexslt-test-m44ce-dup");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        write_import_file(&dir, "imp.xsl", "m44ced");
        // SAFETY: every document is ours for the whole test.
        unsafe {
            SEEN.lock().expect("seen lock").clear();
            // ONE module under the URI BOTH styles carry.
            register("m44ced");
            let style =
                parse_stylesheet_doc(ext_import_doc("m44ced", &[("imp.xsl", "m44ced")], &dir));
            assert!(!style.is_null());
            assert_eq!(
                SEEN.lock().expect("seen lock").clone(),
                vec![
                    "style init urn:m44ced sdata".to_string(),
                    "style init urn:m44ced sdata".to_string(),
                ],
                "styleInitFunc fires per style (separate containers)"
            );
            let input = input_doc();
            let ctxt = crate::context::new_transform_context(style, input);
            assert!(!ctxt.is_null());
            assert_eq!(
                SEEN.lock().expect("seen lock").clone(),
                vec![
                    "style init urn:m44ced sdata".to_string(),
                    "style init urn:m44ced sdata".to_string(),
                    "init urn:m44ced adata".to_string(),
                ],
                "initFunc fires once across the chain (the dedup)"
            );
            let uri = CString::new("urn:m44ced").unwrap();
            let got = get_ext_data(ctxt, uri.as_ptr().cast::<c_void>());
            assert_eq!(
                CStr::from_ptr(got as *const core::ffi::c_char)
                    .to_string_lossy()
                    .into_owned(),
                "adata"
            );
            crate::context::free_transform_context(ctxt);
            let seen = SEEN.lock().expect("seen lock").clone();
            assert_eq!(
                seen.iter().filter(|s| s.starts_with("shutdown ")).count(),
                1,
                "the context holds ONE entry, so shutdown fires once"
            );
            free_stylesheet(style);
            let seen = SEEN.lock().expect("seen lock").clone();
            assert_eq!(
                seen.iter()
                    .filter(|s| s.starts_with("style shutdown "))
                    .count(),
                2,
                "each style's OWN container shuts down separately"
            );
            xmlFreeDoc(input);
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    /// The two orders the C's own roads produce: the STYLE side fires in
    /// DOCUMENT order (`fill_imports` walks `engine.imports` forward — the C's
    /// top-level walk, xslt.c:6498), the CONTEXT side fires in `xsltNextImport`
    /// PRECEDENCE order (principal → the head import — the LAST declared — then
    /// back through `next`; extensions.c:1075).
    #[test]
    fn the_chain_walk_fires_in_precedence_order() {
        let _guard = lock();
        let dir = std::env::temp_dir().join("safexslt-test-m44ce-order");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        write_import_file(&dir, "b.xsl", "m44ceb");
        write_import_file(&dir, "c.xsl", "m44cec");
        // SAFETY: every document is ours for the whole test.
        unsafe {
            SEEN.lock().expect("seen lock").clear();
            register("m44ceo");
            register("m44ceb");
            register("m44cec");
            let style = parse_stylesheet_doc(ext_import_doc(
                "m44ceo",
                &[("b.xsl", "m44ceb"), ("c.xsl", "m44cec")],
                &dir,
            ));
            assert!(!style.is_null());
            assert_eq!(
                SEEN.lock().expect("seen lock").clone(),
                vec![
                    "style init urn:m44ceo sdata".to_string(),
                    "style init urn:m44ceb sdata".to_string(),
                    "style init urn:m44cec sdata".to_string(),
                ],
                "the imported styles' styleInitFunc fire in document order"
            );
            let input = input_doc();
            let ctxt = crate::context::new_transform_context(style, input);
            assert!(!ctxt.is_null());
            assert_eq!(
                SEEN.lock().expect("seen lock").clone(),
                vec![
                    "style init urn:m44ceo sdata".to_string(),
                    "style init urn:m44ceb sdata".to_string(),
                    "style init urn:m44cec sdata".to_string(),
                    "init urn:m44ceo adata".to_string(),
                    "init urn:m44cec adata".to_string(),
                    "init urn:m44ceb adata".to_string(),
                ],
                "initFunc fires principal → c → b (xsltNextImport precedence)"
            );
            crate::context::free_transform_context(ctxt);
            xmlFreeDoc(input);
            free_stylesheet(style);
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}
