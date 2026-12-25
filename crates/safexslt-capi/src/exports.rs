//! libxslt public-name exports.
//!
//! Every name the real `libxslt.dll` exports gets a stub here so a program linked against
//! libxslt loads against ours. A stub is never "done": it returns libxslt's error value
//! (NULL for pointers, -1 for int) and the real implementation is its own task.
//! A name whose body HAS landed carries its faithful mirror signature instead —
//! see the `// ---- <header>.h ----` section it sits in. The file is
//! hand-maintained: the generator that first made it is untracked scratch and
//! predates the `exports/` split, so re-running it would clobber the tree.
//! Pointer arguments and returns are `*mut/*const c_void` — on the x64 Windows ABI a pointer
//! is a pointer whatever it points at, so the stub is ABI-correct; the faithful mirror types land.

#![allow(non_snake_case)]

use crate::libxml2::{XmlChar, XmlDoc, XmlNode, XmlNs, XmlXPathCompExpr, XmlXPathParserContext};
use crate::libxslt::{XsltDocument, XsltStylesheet, XsltTransformContext};
use core::ffi::{c_char, c_int, c_void};

// The second half of the export table lives in `tail`; re-exporting it
// keeps every `crate::exports::NAME` path working across the split.
pub(crate) mod tail;
pub(crate) use tail::*;

// ---------------------------------------------------------------------------
// Global variables (exported DATA symbols). The host reads and writes these
// through the export table; `const int` ones are read-only. The version string is real
// and the two message handlers point at their default functions, as in C: a host may call them.
// ---------------------------------------------------------------------------
#[unsafe(no_mangle)]
pub static mut xsltMaxDepth: c_int = 3000;

#[unsafe(no_mangle)]
pub static mut xsltMaxVars: c_int = 15000;

#[unsafe(no_mangle)]
pub static mut xsltEngineVersion: *const c_char = c"10145".as_ptr();

#[unsafe(no_mangle)]
pub static xsltLibxsltVersion: c_int = 10145;

#[unsafe(no_mangle)]
pub static xsltLibxmlVersion: c_int = 21109;

#[unsafe(no_mangle)]
pub static mut xsltGenericError: *mut c_void =
    crate::errhook::default_error as *const () as *mut c_void;

#[unsafe(no_mangle)]
pub static mut xsltGenericErrorContext: *mut c_void = core::ptr::null_mut();

#[unsafe(no_mangle)]
pub static mut xsltGenericDebug: *mut c_void =
    crate::errhook::default_debug as *const () as *mut c_void;

#[unsafe(no_mangle)]
pub static mut xsltGenericDebugContext: *mut c_void = core::ptr::null_mut();

#[unsafe(no_mangle)]
pub static mut xsltDocDefaultLoader: *mut c_void =
    crate::loader::default_loader as *const () as *mut c_void;

#[unsafe(no_mangle)]
pub static mut xsltExtMarker: *const c_void = core::ptr::null_mut();

#[unsafe(no_mangle)]
pub static mut xslDebugStatus: c_int = 0;

// ---------------------------------------------------------------------------
// Public functions: stubs returning libxslt's error value, one section
// per public header (alphabetical). A header declared under an #ifdef the
// real 1.1.45 build does not define (xsltStyleStylesheetLevelGetExtData,
// XSLT_REFACTORED) is exported anyway: the real DLL lacks it, and an extra
// export can never fail a loader — it only widens what a host may import.
// ---------------------------------------------------------------------------
// ---- attributes.h ----

#[unsafe(no_mangle)]
pub extern "C" fn xsltParseStylesheetAttributeSet(_style: *mut c_void, _cur: *mut c_void) {
    ffi_guard!("xsltParseStylesheetAttributeSet", {})
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltFreeAttributeSetsHashes(_style: *mut c_void) {
    ffi_guard!("xsltFreeAttributeSetsHashes", {})
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltApplyAttributeSet(
    _ctxt: *mut c_void,
    _node: *mut c_void,
    _inst: *mut c_void,
    _attributes: *const c_void,
) {
    ffi_guard!("xsltApplyAttributeSet", {})
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltResolveStylesheetAttributeSet(_style: *mut c_void) {
    ffi_guard!("xsltResolveStylesheetAttributeSet", {})
}

// ---- documents.h ----

#[unsafe(no_mangle)]
pub extern "C" fn xsltNewDocument(
    ctxt: *mut XsltTransformContext,
    doc: *mut XmlDoc,
) -> *mut XsltDocument {
    // SAFETY: [`crate::documents::new_document`]'s own contract — the caller keeps `doc`.
    ffi_guard!("xsltNewDocument", unsafe {
        crate::documents::new_document(ctxt, doc)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltLoadDocument(
    ctxt: *mut XsltTransformContext,
    URI: *const XmlChar,
) -> *mut XsltDocument {
    // SAFETY: [`crate::documents::load_document`]'s own contract.
    ffi_guard!("xsltLoadDocument", unsafe {
        crate::documents::load_document(ctxt, URI)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltFindDocument(
    ctxt: *mut XsltTransformContext,
    doc: *mut XmlDoc,
) -> *mut XsltDocument {
    // SAFETY: [`crate::documents::find_document`]'s own contract — NULL ctxt or NULL doc.
    ffi_guard!("xsltFindDocument", unsafe {
        crate::documents::find_document(ctxt, doc)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltFreeDocuments(ctxt: *mut XsltTransformContext) {
    // SAFETY: [`crate::documents::free_documents`]'s own contract — NULL is legal.
    ffi_guard!("xsltFreeDocuments", unsafe {
        crate::documents::free_documents(ctxt)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltLoadStyleDocument(
    style: *mut XsltStylesheet,
    URI: *const XmlChar,
) -> *mut XsltDocument {
    // SAFETY: [`crate::documents::load_style_document`]'s own contract.
    ffi_guard!("xsltLoadStyleDocument", unsafe {
        crate::documents::load_style_document(style, URI)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltNewStyleDocument(
    style: *mut XsltStylesheet,
    doc: *mut XmlDoc,
) -> *mut XsltDocument {
    // SAFETY: [`crate::documents::new_style_document`]'s own contract — the caller keeps `doc`.
    ffi_guard!("xsltNewStyleDocument", unsafe {
        crate::documents::new_style_document(style, doc)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltFreeStyleDocuments(style: *mut XsltStylesheet) {
    // SAFETY: [`crate::documents::free_style_documents`]'s own contract — NULL is legal.
    ffi_guard!("xsltFreeStyleDocuments", unsafe {
        crate::documents::free_style_documents(style)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltSetLoaderFunc(f: *mut c_void) {
    // SAFETY: `f` is NULL or a code address the host's own registration carries;
    // nothing dereferences it here (the engine's document() hook reads the symbol
    // at load time, on the worker thread). documents.c:173-179 — the C resets a
    // NULL to its own default loader function; here a NULL leaves NO hook
    // installed ([`crate::loader::host_loader_set` gates the install per run), so
    // the engine's file road answers instead (the default loader's body,
    // documents.c:66-132, IS that road), and a host that resets with NULL is back
    // on the file road, the same observable output.
    ffi_guard!("xsltSetLoaderFunc", unsafe {
        crate::loader::set_loader_func(f)
    })
}

// ---- extensions.h ----

#[unsafe(no_mangle)]
pub extern "C" fn xsltInitGlobals() {
    ffi_guard!("xsltInitGlobals", {})
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltRegisterExtModule(
    URI: *const c_void,
    initFunc: *mut c_void,
    shutdownFunc: *mut c_void,
) -> c_int {
    // extensions.c:1338-1344 — the 3-arg form is Full with NULL style callbacks.
    // SAFETY: `URI` is NULL or a valid NUL-terminated C string the caller owns;
    // the callbacks are stored, not called here (extensions.c:1286-1325).
    ffi_guard!("xsltRegisterExtModule", unsafe {
        crate::extreg::register_module(
            URI,
            initFunc,
            shutdownFunc,
            core::ptr::null_mut(),
            core::ptr::null_mut(),
        )
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltRegisterExtModuleFull(
    URI: *const c_void,
    initFunc: *mut c_void,
    shutdownFunc: *mut c_void,
    styleInitFunc: *mut c_void,
    styleShutdownFunc: *mut c_void,
) -> c_int {
    // SAFETY: `URI` is NULL or a valid NUL-terminated C string the caller owns;
    // the callbacks are stored, not called here (extensions.c:1286-1325).
    ffi_guard!("xsltRegisterExtModuleFull", unsafe {
        crate::extreg::register_module(
            URI,
            initFunc,
            shutdownFunc,
            styleInitFunc,
            styleShutdownFunc,
        )
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltUnregisterExtModule(URI: *const c_void) -> c_int {
    // SAFETY: `URI` is NULL or a NUL-terminated string.
    ffi_guard!("xsltUnregisterExtModule", unsafe {
        crate::extreg::unregister_module(URI)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltGetExtData(ctxt: *mut c_void, URI: *const c_void) -> *mut c_void {
    // SAFETY: `ctxt` is NULL or a pointer xsltNewTransformContext handed back and
    // not yet freed; `URI` is NULL or a NUL-terminated C string the caller owns for
    // the whole call (extensions.c:896-958 — the read side, which ext_element.c:15 rides).
    ffi_guard!("xsltGetExtData", unsafe {
        crate::extdata::get_ext_data(ctxt.cast::<XsltTransformContext>(), URI)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltStyleGetExtData(
    style: *mut XsltStylesheet,
    URI: *const c_void,
) -> *mut c_void {
    // SAFETY: the pointers are NULL or live, the strings NUL-terminated.
    ffi_guard!("xsltStyleGetExtData", unsafe {
        crate::extdata::style_ext_data(style, URI)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltStyleStylesheetLevelGetExtData(
    style: *mut XsltStylesheet,
    URI: *const c_void,
) -> *mut c_void {
    // SAFETY: the pointers are NULL or live, the strings NUL-terminated.
    ffi_guard!("xsltStyleStylesheetLevelGetExtData", unsafe {
        crate::extdata::style_ext_data(style, URI)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltShutdownCtxtExts(ctxt: *mut c_void) {
    // SAFETY: `ctxt` is NULL or a live context (extensions.h:229 — a host may call
    // it directly; `xsltFreeTransformContext` already runs it, and a second run is a
    // no-op because the field is NULLed, extensions.c:1119-1131).
    ffi_guard!("xsltShutdownCtxtExts", unsafe {
        crate::extdata::ctxt_shutdown_all(ctxt.cast::<XsltTransformContext>())
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltShutdownExts(style: *mut c_void) {
    // SAFETY: `style` is NULL or a live stylesheet mirror (extensions.h:116 — a host
    // may call it directly; `xsltFreeStylesheet` already runs it, and a second run is
    // a no-op because the field is NULLed, extensions.c:1171-1181).
    ffi_guard!("xsltShutdownExts", unsafe {
        crate::extdata::style_shutdown_all(style.cast::<XsltStylesheet>())
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltXPathGetTransformContext(ctxt: *mut c_void) -> *mut c_void {
    // extensions.c:1405-1410 — the transform context IS the parser context's OWN
    // xpath context's `extra` field. The host ext-FUNCTION exchange writes the
    // run's mirror context there before the call (`crate::hostfn`), so a host
    // callback reads it back through this export. The C's two NULL guards answer
    // NULL; so do these.
    ffi_guard!("xsltXPathGetTransformContext", {
        if ctxt.is_null() {
            return core::ptr::null_mut();
        }
        // SAFETY: `ctxt` is a live parser context (the exchange built it for the
        // callback, or a host holds one); `context` is NULL or a live xpath context;
        // `extra` is NULL or the live mirror transform context. Two reads, no more.
        unsafe {
            let pctxt = ctxt.cast::<XmlXPathParserContext>();
            let xpath = (*pctxt).context;
            if xpath.is_null() {
                return core::ptr::null_mut();
            }
            (*xpath).extra
        }
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltRegisterExtModuleFunction(
    name: *const c_void,
    URI: *const c_void,
    function: *mut c_void,
) -> c_int {
    // SAFETY: `name` and `URI` are NULL or valid NUL-terminated C strings the
    // caller owns for the whole call; the callback is stored, never called here
    // (extensions.c:1423-1441).
    ffi_guard!("xsltRegisterExtModuleFunction", unsafe {
        crate::extreg::register_function(name, URI, function)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltExtModuleFunctionLookup(
    name: *const c_void,
    URI: *const c_void,
) -> *mut c_void {
    // SAFETY: `name` and `URI` are NULL or valid NUL-terminated C strings.
    ffi_guard!("xsltExtModuleFunctionLookup", unsafe {
        crate::extreg::lookup_function(name, URI)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltUnregisterExtModuleFunction(
    name: *const c_void,
    URI: *const c_void,
) -> c_int {
    // SAFETY: `name` and `URI` are NULL or valid NUL-terminated C strings.
    ffi_guard!("xsltUnregisterExtModuleFunction", unsafe {
        crate::extreg::unregister_function(name, URI)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltNewElemPreComp(
    style: *mut XsltStylesheet,
    inst: *mut XmlNode,
    function: *mut c_void,
) -> *mut c_void {
    // SAFETY: the pointers are NULL or live, the strings NUL-terminated.
    ffi_guard!("xsltNewElemPreComp", unsafe {
        crate::precomp::new_form(style, inst, function).cast()
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltInitElemPreComp(
    comp: *mut c_void,
    style: *mut XsltStylesheet,
    inst: *mut XmlNode,
    function: *mut c_void,
    freeFunc: *mut c_void,
) {
    // SAFETY: the pointers are NULL or live, the strings NUL-terminated.
    ffi_guard!("xsltInitElemPreComp", unsafe {
        crate::precomp::init(comp.cast(), style, inst, function, freeFunc)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltRegisterExtModuleElement(
    name: *const c_void,
    URI: *const c_void,
    precomp: *mut c_void,
    transform: *mut c_void,
) -> c_int {
    // SAFETY: `name` and `URI` are NULL or valid NUL-terminated C strings the
    // caller owns; the callbacks are stored, not called here (extensions.c:1661-1692).
    ffi_guard!("xsltRegisterExtModuleElement", unsafe {
        crate::extreg::register_element(name, URI, precomp, transform)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltExtElementLookup(
    ctxt: *mut c_void,
    name: *const c_void,
    URI: *const c_void,
) -> *mut c_void {
    // extensions.c:1706-1724 — the ctxt->extElements arm (:1714-1719) FIRST, then
    // the module registry (:1721). The context's table lives in [`crate::extreg`],
    // keyed by the mirror context pointer the host was handed.
    // SAFETY: `name` and `URI` are NULL or valid NUL-terminated C strings;
    // `ctxt` is NULL or a live mirror context pointer — never dereferenced here,
    // it is only the table key.
    ffi_guard!("xsltExtElementLookup", unsafe {
        if name.is_null() || URI.is_null() {
            // :1711-1712 — a NULL name or URI answers NULL.
            return core::ptr::null_mut();
        }
        if !ctxt.is_null() {
            let name_bytes = crate::extreg::c_bytes(name);
            let uri_bytes = crate::extreg::c_bytes(URI);
            if let Some(found) =
                crate::extreg::lookup_context_element(ctxt as usize, &name_bytes, &uri_bytes)
            {
                return found;
            }
        }
        crate::extreg::lookup_element(name, URI)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltExtModuleElementLookup(
    name: *const c_void,
    URI: *const c_void,
) -> *mut c_void {
    // SAFETY: `name` and `URI` are NULL or valid NUL-terminated C strings.
    ffi_guard!("xsltExtModuleElementLookup", unsafe {
        crate::extreg::lookup_element(name, URI)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltExtModuleElementPreComputeLookup(
    name: *const c_void,
    URI: *const c_void,
) -> *mut c_void {
    // SAFETY: the pointers are NULL or live, the strings NUL-terminated.
    ffi_guard!("xsltExtModuleElementPreComputeLookup", unsafe {
        crate::extreg::element(name, URI).map_or(core::ptr::null_mut(), |ext| ext.precomp)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltUnregisterExtModuleElement(name: *const c_void, URI: *const c_void) -> c_int {
    // SAFETY: both are NULL or NUL-terminated strings.
    ffi_guard!("xsltUnregisterExtModuleElement", unsafe {
        crate::extreg::unregister_element(name, URI)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltRegisterExtModuleTopLevel(
    name: *const c_void,
    URI: *const c_void,
    function: *mut c_void,
) -> c_int {
    // SAFETY: `name` and `URI` are NULL or valid NUL-terminated C strings; the
    // callback is stored, never dereferenced (extensions.c:1862-1882).
    ffi_guard!("xsltRegisterExtModuleTopLevel", unsafe {
        crate::extreg::register_toplevel(name, URI, function)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltExtModuleTopLevelLookup(
    name: *const c_void,
    URI: *const c_void,
) -> *mut c_void {
    // SAFETY: `name` and `URI` are NULL or valid NUL-terminated C strings
    // (extensions.c:1893-1919).
    ffi_guard!("xsltExtModuleTopLevelLookup", unsafe {
        crate::extreg::lookup_toplevel(name, URI)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltUnregisterExtModuleTopLevel(
    name: *const c_void,
    URI: *const c_void,
) -> c_int {
    // SAFETY: `name` and `URI` are NULL or valid NUL-terminated C strings
    // (extensions.c:1921-1947).
    ffi_guard!("xsltUnregisterExtModuleTopLevel", unsafe {
        crate::extreg::unregister_toplevel(name, URI)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltRegisterExtFunction(
    ctxt: *mut c_void,
    name: *const c_void,
    URI: *const c_void,
    function: *mut c_void,
) -> c_int {
    // extensions.c:622-643 — the ctx-local registration; its observable road is
    // the xpath context's funcHash (the lookup chain reads it FIRST,
    // functions.c:77-82), which [`crate::extreg`]'s per-context table mirrors.
    // SAFETY: `ctxt` is NULL or a live context xsltNewTransformContext handed
    // back and not yet freed (its pointer is the table key, never dereferenced);
    // `name`/`URI` are NULL or NUL-terminated C strings the caller owns for the
    // whole call; `function` is a stored callback, never called here.
    ffi_guard!("xsltRegisterExtFunction", unsafe {
        crate::extreg::register_context_function(ctxt, name, URI, function)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltRegisterExtElement(
    ctxt: *mut c_void,
    name: *const c_void,
    URI: *const c_void,
    function: *mut c_void,
) -> c_int {
    // extensions.c:655-668 — the ctx-local registration; the table lives in
    // [`crate::extreg`], keyed by the mirror context pointer, and
    // [`xsltExtElementLookup`]'s first arm (:1714-1719) reads it.
    // SAFETY: `ctxt` is NULL or a live context xsltNewTransformContext handed
    // back and not yet freed (its pointer is the table key, never dereferenced);
    // `name`/`URI` are NULL or NUL-terminated C strings the caller owns for the
    // whole call; `function` is a stored callback, never called here.
    ffi_guard!("xsltRegisterExtElement", unsafe {
        crate::extreg::register_context_element(ctxt, name, URI, function)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltRegisterExtPrefix(
    _style: *mut c_void,
    _prefix: *const c_void,
    _URI: *const c_void,
) -> c_int {
    ffi_guard!("xsltRegisterExtPrefix", -1)
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltCheckExtPrefix(style: *mut XsltStylesheet, URI: *const XmlChar) -> c_int {
    // SAFETY: the pointers are NULL or live, the strings NUL-terminated.
    ffi_guard!("xsltCheckExtPrefix", unsafe {
        c_int::from(crate::xsltfuncs::is_extension(style, URI, false))
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltCheckExtURI(style: *mut XsltStylesheet, URI: *const XmlChar) -> c_int {
    // SAFETY: the pointers are NULL or live, the strings NUL-terminated.
    ffi_guard!("xsltCheckExtURI", unsafe {
        c_int::from(crate::xsltfuncs::is_extension(style, URI, true))
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltInitCtxtExts(ctxt: *mut c_void) -> c_int {
    // A new context has called its modules already.
    ffi_guard!("xsltInitCtxtExts", if ctxt.is_null() { -1 } else { 0 })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltFreeCtxtExts(_ctxt: *mut c_void) {
    ffi_guard!("xsltFreeCtxtExts", {})
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltFreeExts(_style: *mut c_void) {
    ffi_guard!("xsltFreeExts", {})
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltPreComputeExtModuleElement(
    style: *mut XsltStylesheet,
    inst: *mut XmlNode,
) -> *mut c_void {
    // SAFETY: the pointers are NULL or live, the strings NUL-terminated.
    ffi_guard!("xsltPreComputeExtModuleElement", unsafe {
        crate::precomp::precompute(style, inst).cast()
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltGetExtInfo(style: *mut XsltStylesheet, URI: *const c_void) -> *mut c_void {
    // SAFETY: the pointers are NULL or live, the strings NUL-terminated.
    ffi_guard!("xsltGetExtInfo", unsafe {
        crate::extdata::style_ext_info(style, URI)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltRegisterTestModule() {
    ffi_guard!("xsltRegisterTestModule", {
        crate::extreg::register_test_module()
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltDebugDumpExtensions(output: *mut c_void) {
    // SAFETY: the host hands in NULL, which is standard output, or a live `FILE *`.
    ffi_guard!("xsltDebugDumpExtensions", unsafe {
        crate::hostio::write_file(output, &crate::extreg::registered_names())
    })
}

// ---- extra.h ----

#[unsafe(no_mangle)]
pub extern "C" fn xsltFunctionNodeSet(ctxt: *mut XmlXPathParserContext, nargs: c_int) {
    // SAFETY: `ctxt` is NULL or the live parser context of a function call.
    ffi_guard!("xsltFunctionNodeSet", unsafe {
        crate::hostfn::node_set_function(ctxt, nargs)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltDebug(
    _ctxt: *mut c_void,
    _node: *mut c_void,
    _inst: *mut c_void,
    _comp: *mut c_void,
) {
    ffi_guard!("xsltDebug", {})
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltRegisterExtras(_ctxt: *mut c_void) {
    ffi_guard!("xsltRegisterExtras", {})
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltRegisterAllExtras() {
    ffi_guard!("xsltRegisterAllExtras", {})
}

// ---- functions.h ----

#[unsafe(no_mangle)]
pub extern "C" fn xsltXPathFunctionLookup(
    vctxt: *mut c_void,
    name: *const XmlChar,
    ns_uri: *const XmlChar,
) -> *mut c_void {
    // SAFETY: the pointers are NULL or live, the strings NUL-terminated.
    ffi_guard!("xsltXPathFunctionLookup", unsafe {
        crate::hostfn::xpath_function_lookup(vctxt.cast(), name, ns_uri)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltDocumentFunction(ctxt: *mut XmlXPathParserContext, nargs: c_int) {
    // SAFETY: the pointers are NULL or live, the strings NUL-terminated.
    ffi_guard!("xsltDocumentFunction", unsafe {
        crate::xsltfuncs::call(ctxt, nargs, "document")
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltKeyFunction(ctxt: *mut XmlXPathParserContext, nargs: c_int) {
    // SAFETY: the pointers are NULL or live, the strings NUL-terminated.
    ffi_guard!("xsltKeyFunction", unsafe {
        crate::xsltfuncs::call(ctxt, nargs, "key")
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltUnparsedEntityURIFunction(ctxt: *mut XmlXPathParserContext, nargs: c_int) {
    // SAFETY: the pointers are NULL or live, the strings NUL-terminated.
    ffi_guard!("xsltUnparsedEntityURIFunction", unsafe {
        crate::xsltfuncs::call(ctxt, nargs, "unparsed-entity-uri")
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltFormatNumberFunction(ctxt: *mut XmlXPathParserContext, nargs: c_int) {
    // SAFETY: the pointers are NULL or live, the strings NUL-terminated.
    ffi_guard!("xsltFormatNumberFunction", unsafe {
        crate::xsltfuncs::call(ctxt, nargs, "format-number")
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltGenerateIdFunction(ctxt: *mut XmlXPathParserContext, nargs: c_int) {
    // SAFETY: the pointers are NULL or live, the strings NUL-terminated.
    ffi_guard!("xsltGenerateIdFunction", unsafe {
        crate::xsltfuncs::call(ctxt, nargs, "generate-id")
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltSystemPropertyFunction(ctxt: *mut XmlXPathParserContext, nargs: c_int) {
    // SAFETY: the pointers are NULL or live, the strings NUL-terminated.
    ffi_guard!("xsltSystemPropertyFunction", unsafe {
        crate::xsltfuncs::call(ctxt, nargs, "system-property")
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltElementAvailableFunction(ctxt: *mut XmlXPathParserContext, nargs: c_int) {
    // SAFETY: the pointers are NULL or live, the strings NUL-terminated.
    ffi_guard!("xsltElementAvailableFunction", unsafe {
        crate::xsltfuncs::call(ctxt, nargs, "element-available")
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltFunctionAvailableFunction(ctxt: *mut XmlXPathParserContext, nargs: c_int) {
    // SAFETY: the pointers are NULL or live, the strings NUL-terminated.
    ffi_guard!("xsltFunctionAvailableFunction", unsafe {
        crate::xsltfuncs::call(ctxt, nargs, "function-available")
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltRegisterAllFunctions(ctxt: *mut c_void) {
    // SAFETY: the pointers are NULL or live, the strings NUL-terminated.
    ffi_guard!("xsltRegisterAllFunctions", unsafe {
        crate::xsltfuncs::register_all(ctxt)
    })
}

// ---- imports.h ----

#[unsafe(no_mangle)]
pub extern "C" fn xsltParseStylesheetImport(_style: *mut c_void, _cur: *mut c_void) -> c_int {
    ffi_guard!("xsltParseStylesheetImport", -1)
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltParseStylesheetInclude(_style: *mut c_void, _cur: *mut c_void) -> c_int {
    ffi_guard!("xsltParseStylesheetInclude", -1)
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltNextImport(style: *mut XsltStylesheet) -> *mut XsltStylesheet {
    // SAFETY: `style` is NULL or a live stylesheet mirror the caller owns —
    // the principal xsltParseStylesheetDoc handed back, or one of the
    // import tree's mirrors (imports.c:290-310). NULL in, NULL out.
    ffi_guard!("xsltNextImport", unsafe {
        crate::stylesheet::next_import(style)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltNeedElemSpaceHandling(ctxt: *mut XsltTransformContext) -> c_int {
    // SAFETY: the pointers are NULL or live, the strings NUL-terminated.
    ffi_guard!("xsltNeedElemSpaceHandling", unsafe {
        c_int::from(crate::strip::is_needed(ctxt))
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltFindElemSpaceHandling(
    ctxt: *mut XsltTransformContext,
    node: *mut XmlNode,
) -> c_int {
    // SAFETY: the pointers are NULL or live, the strings NUL-terminated.
    ffi_guard!("xsltFindElemSpaceHandling", unsafe {
        c_int::from(crate::strip::is_stripped(ctxt, node))
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltFindTemplate(
    _ctxt: *mut c_void,
    _name: *const c_void,
    _nameURI: *const c_void,
) -> *mut c_void {
    ffi_guard!("xsltFindTemplate", core::ptr::null_mut())
}

// ---- keys.h ----

#[unsafe(no_mangle)]
pub extern "C" fn xsltAddKey(
    _style: *mut c_void,
    _name: *const c_void,
    _nameURI: *const c_void,
    _match: *const c_void,
    _use: *const c_void,
    _inst: *mut c_void,
) -> c_int {
    ffi_guard!("xsltAddKey", -1)
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltGetKey(
    ctxt: *mut XsltTransformContext,
    name: *const XmlChar,
    nameURI: *const XmlChar,
    value: *const XmlChar,
) -> *mut c_void {
    // SAFETY: the pointers are NULL or live, the strings NUL-terminated.
    ffi_guard!("xsltGetKey", unsafe {
        crate::xsltfuncs::key(ctxt, name, nameURI, value).cast()
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltInitCtxtKeys(_ctxt: *mut c_void, _doc: *mut c_void) {
    ffi_guard!("xsltInitCtxtKeys", {})
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltFreeKeys(_style: *mut c_void) {
    ffi_guard!("xsltFreeKeys", {})
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltFreeDocumentKeys(_doc: *mut c_void) {
    ffi_guard!("xsltFreeDocumentKeys", {})
}

// ---- namespaces.h ----

#[unsafe(no_mangle)]
pub extern "C" fn xsltNamespaceAlias(_style: *mut c_void, _node: *mut c_void) {
    ffi_guard!("xsltNamespaceAlias", {})
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltGetNamespace(
    ctxt: *mut XsltTransformContext,
    cur: *mut XmlNode,
    ns: *mut XmlNs,
    out: *mut XmlNode,
) -> *mut XmlNs {
    // SAFETY: the pointers are NULL or live, the strings NUL-terminated.
    ffi_guard!("xsltGetNamespace", unsafe {
        crate::fixup::get_namespace(ctxt, cur, ns, out)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltGetPlainNamespace(
    ctxt: *mut XsltTransformContext,
    cur: *mut XmlNode,
    ns: *mut XmlNs,
    out: *mut XmlNode,
) -> *mut XmlNs {
    // The same as xsltGetNamespace (namespaces.c:672-676).
    // SAFETY: the pointers are NULL or live, the strings NUL-terminated.
    ffi_guard!("xsltGetPlainNamespace", unsafe {
        crate::fixup::get_namespace(ctxt, cur, ns, out)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltGetSpecialNamespace(
    ctxt: *mut XsltTransformContext,
    cur: *mut XmlNode,
    URI: *const XmlChar,
    prefix: *const XmlChar,
    out: *mut XmlNode,
) -> *mut XmlNs {
    // SAFETY: the pointers are NULL or live, the strings NUL-terminated.
    ffi_guard!("xsltGetSpecialNamespace", unsafe {
        crate::fixup::get_special_namespace(ctxt, cur, URI, prefix, out)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltCopyNamespace(
    _ctxt: *mut XsltTransformContext,
    elem: *mut XmlNode,
    ns: *mut XmlNs,
) -> *mut XmlNs {
    // SAFETY: the pointers are NULL or live, the strings NUL-terminated.
    ffi_guard!("xsltCopyNamespace", unsafe {
        crate::fixup::copy_namespace(elem, ns)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltCopyNamespaceList(
    ctxt: *mut XsltTransformContext,
    node: *mut XmlNode,
    cur: *mut XmlNs,
) -> *mut XmlNs {
    // SAFETY: the pointers are NULL or live, the strings NUL-terminated.
    ffi_guard!("xsltCopyNamespaceList", unsafe {
        crate::fixup::copy_namespace_list(ctxt, node, cur)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltFreeNamespaceAliasHashes(_style: *mut c_void) {
    ffi_guard!("xsltFreeNamespaceAliasHashes", {})
}

// ---- pattern.h ----

#[unsafe(no_mangle)]
pub extern "C" fn xsltCompilePattern(
    pattern: *const XmlChar,
    doc: *mut XmlDoc,
    node: *mut XmlNode,
    style: *mut XsltStylesheet,
    _runtime: *mut XsltTransformContext,
) -> *mut c_void {
    // SAFETY: the caller owns `pattern` (NULL or a NUL-terminated string),
    // `doc` (NULL or a live document), `node` (NULL or a live node) and
    // `style` (NULL or a live stylesheet) for the whole call. The answer is an
    // opaque list the host frees ONLY through xsltFreeCompMatchList, never
    // through libxml2's allocator (pattern.c:2005-2010).
    ffi_guard!("xsltCompilePattern", unsafe {
        crate::pattern::compile_xslt_pattern(pattern, doc, node, style)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltFreeCompMatchList(comp: *mut c_void) {
    // SAFETY: `comp` is NULL or a list xsltCompilePattern returned that has not
    // been freed yet (pattern.c:210-219).
    ffi_guard!("xsltFreeCompMatchList", unsafe {
        crate::pattern::free_xslt_comp_match_list(comp)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltTestCompMatchList(
    ctxt: *mut XsltTransformContext,
    node: *mut XmlNode,
    comp: *mut c_void,
) -> c_int {
    // SAFETY: `ctxt` is NULL or a live context, `node` is NULL or a live node
    // of a doc the caller owns, `comp` is NULL or a list xsltCompilePattern
    // returned and not yet freed (pattern.c:1131-1145).
    ffi_guard!("xsltTestCompMatchList", unsafe {
        crate::pattern::test_xslt_comp_match_list(ctxt, node, comp)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltCompMatchClearCache(_ctxt: *mut c_void, _comp: *mut c_void) {
    ffi_guard!("xsltCompMatchClearCache", {})
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltNormalizeCompSteps(
    _payload: *mut c_void,
    _data: *mut c_void,
    _name: *const c_void,
) {
    ffi_guard!("xsltNormalizeCompSteps", {})
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltAddTemplate(
    _style: *mut c_void,
    _cur: *mut c_void,
    _mode: *const c_void,
    _modeURI: *const c_void,
) -> c_int {
    ffi_guard!("xsltAddTemplate", -1)
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltGetTemplate(
    _ctxt: *mut c_void,
    _node: *mut c_void,
    _style: *mut c_void,
) -> *mut c_void {
    ffi_guard!("xsltGetTemplate", core::ptr::null_mut())
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltFreeTemplateHashes(_style: *mut c_void) {
    ffi_guard!("xsltFreeTemplateHashes", {})
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltCleanupTemplates(_style: *mut c_void) {
    ffi_guard!("xsltCleanupTemplates", {})
}

// ---- preproc.h ----

#[unsafe(no_mangle)]
pub extern "C" fn xsltDocumentComp(
    _style: *mut c_void,
    _inst: *mut c_void,
    _function: *mut c_void,
) -> *mut c_void {
    ffi_guard!("xsltDocumentComp", core::ptr::null_mut())
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltStylePreCompute(_style: *mut c_void, _inst: *mut c_void) {
    ffi_guard!("xsltStylePreCompute", {})
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltFreeStylePreComps(style: *mut XsltStylesheet) {
    // SAFETY: the pointers are NULL or live, the strings NUL-terminated.
    ffi_guard!("xsltFreeStylePreComps", unsafe {
        crate::precomp::free_forms(style)
    })
}

// ---- security.h ---- (the bodies are [`crate::secprefs`])

/// `xsltNewSecurityPrefs` (security.c:73-89) — a zeroed five-slot block.
#[unsafe(no_mangle)]
pub extern "C" fn xsltNewSecurityPrefs() -> *mut c_void {
    // SAFETY: the body allocates via libxml2's allocator and zeroes the block;
    // the host frees it with `xsltFreeSecurityPrefs`.
    ffi_guard!("xsltNewSecurityPrefs", unsafe {
        crate::secprefs::new_security_prefs()
    })
}

/// `xsltFreeSecurityPrefs` (security.c:95-101) — NULL-safe `xmlFree`.
#[unsafe(no_mangle)]
pub extern "C" fn xsltFreeSecurityPrefs(sec: *mut c_void) {
    // SAFETY: `sec` is NULL or a block `xsltNewSecurityPrefs` handed back and not
    // yet freed (secprefs::free_security_prefs's contract).
    ffi_guard!("xsltFreeSecurityPrefs", unsafe {
        crate::secprefs::free_security_prefs(sec)
    })
}

/// `xsltSetSecurityPrefs` (security.c:112-134) — store the callback in the
/// option's slot; -1 on a NULL block or an unknown option, else 0.
#[unsafe(no_mangle)]
pub extern "C" fn xsltSetSecurityPrefs(
    sec: *mut c_void,
    option: c_int,
    func: *mut c_void,
) -> c_int {
    // SAFETY: `sec` is NULL or a live block; `func` is NULL or a live callback we
    // store verbatim and never call or free (secprefs::set_security_prefs).
    ffi_guard!("xsltSetSecurityPrefs", unsafe {
        crate::secprefs::set_security_prefs(sec, option, func)
    })
}

/// `xsltGetSecurityPrefs` (security.c:142-162) — the stored callback, verbatim.
#[unsafe(no_mangle)]
pub extern "C" fn xsltGetSecurityPrefs(sec: *mut c_void, option: c_int) -> *mut c_void {
    // SAFETY: `sec` is NULL or a live block; we only read one stored pointer
    // (secprefs::get_security_prefs).
    ffi_guard!("xsltGetSecurityPrefs", unsafe {
        crate::secprefs::get_security_prefs(sec, option)
    })
}

/// `xsltSetDefaultSecurityPrefs` (security.c:167-170) — the application-wide
/// default block; NULL clears it.
#[unsafe(no_mangle)]
pub extern "C" fn xsltSetDefaultSecurityPrefs(sec: *mut c_void) {
    ffi_guard!(
        "xsltSetDefaultSecurityPrefs",
        crate::secprefs::set_default_security_prefs(sec)
    )
}

/// `xsltGetDefaultSecurityPrefs` (security.c:180-183) — the current default.
#[unsafe(no_mangle)]
pub extern "C" fn xsltGetDefaultSecurityPrefs() -> *mut c_void {
    ffi_guard!(
        "xsltGetDefaultSecurityPrefs",
        crate::secprefs::get_default_security_prefs()
    )
}

/// `xsltSetCtxtSecurityPrefs` (security.c:194-200) — attach the block to a
/// context (`ctxt->sec = sec`); -1 on a NULL context, else 0.
#[unsafe(no_mangle)]
pub extern "C" fn xsltSetCtxtSecurityPrefs(sec: *mut c_void, ctxt: *mut c_void) -> c_int {
    // SAFETY: `ctxt` is NULL or a live context; `sec` is stored verbatim and the
    // context never takes it (secprefs::set_ctxt_security_prefs).
    ffi_guard!("xsltSetCtxtSecurityPrefs", unsafe {
        crate::secprefs::set_ctxt_security_prefs(sec, ctxt)
    })
}

/// `xsltSecurityAllow` (security.c:214-220) — always allows; returns 1.
#[unsafe(no_mangle)]
pub extern "C" fn xsltSecurityAllow(
    sec: *mut c_void,
    ctxt: *mut c_void,
    value: *const c_void,
) -> c_int {
    ffi_guard!(
        "xsltSecurityAllow",
        crate::secprefs::security_allow(sec, ctxt, value)
    )
}

/// `xsltSecurityForbid` (security.c:231-237) — always refuses; returns 0.
#[unsafe(no_mangle)]
pub extern "C" fn xsltSecurityForbid(
    sec: *mut c_void,
    ctxt: *mut c_void,
    value: *const c_void,
) -> c_int {
    ffi_guard!(
        "xsltSecurityForbid",
        crate::secprefs::security_forbid(sec, ctxt, value)
    )
}

/// `xsltCheckWrite` (security.c:351-405) — the write check answered through the
/// block the HOST passed (the `sec` argument, not the parked run's): the URI
/// parse, the file/network dispatch and the mkdir walk ride the engine's
/// `check_write_ctx_asked` (the same road the run-time hook uses). A NULL URL
/// answers -1 — the C would dereference it (xmlStrstr), so that is a recorded
/// safe divergence; the refusal lines print on stderr WITHOUT the C's
/// `runtime error:` context line (the engine's road, as on the hook road —
/// no test calls the export).
#[unsafe(no_mangle)]
pub extern "C" fn xsltCheckWrite(
    sec: *mut c_void,
    ctxt: *mut c_void,
    URL: *const XmlChar,
) -> c_int {
    // SAFETY: [`crate::secprefs::check_write_export`]'s own contract.
    ffi_guard!("xsltCheckWrite", unsafe {
        crate::secprefs::check_write_export(sec, ctxt, URL)
    })
}

/// `xsltCheckRead` (security.c:418-478) — the read check through the block the
/// HOST passed: the "://"-split, the URI parse and the slot dispatch ride the
/// engine's `check_read`. A NULL URL answers -1 (the C dereferences it —
/// recorded safe divergence); the refusal lines print on stderr without the
/// C's context line (the engine's road, as on the hook road).
#[unsafe(no_mangle)]
pub extern "C" fn xsltCheckRead(sec: *mut c_void, ctxt: *mut c_void, URL: *const XmlChar) -> c_int {
    // SAFETY: [`crate::secprefs::check_read_export`]'s own contract.
    ffi_guard!("xsltCheckRead", unsafe {
        crate::secprefs::check_read_export(sec, ctxt, URL)
    })
}

// ---- templates.h ----

/// templates.c:57-110, the host's XPath predicate eval at
/// `ctxt->node`; the body is [`crate::xpatheval::eval_xslt_xpath_predicate`]
/// (utils.c:22 pins it: `$g > 4` → `pred 1`). NOTE the argument order: `nsList`
/// FIRST, then `nsNr` (templates.h:24-27) — the OPPOSITE of
/// `xsltEvalXPathStringNs`. The faithful mirror signature for the three
/// pointers the body reads.
#[unsafe(no_mangle)]
pub extern "C" fn xsltEvalXPathPredicate(
    ctxt: *mut XsltTransformContext,
    comp: *mut XmlXPathCompExpr,
    nsList: *mut *mut XmlNs,
    nsNr: c_int,
) -> c_int {
    // SAFETY: `ctxt` is NULL or a live context xsltNewTransformContext handed
    // back and not yet freed (libxslt never frees one it was handed,
    // transform.c:6201-6202); `comp` is NULL or a live comp expr the host's
    // libxml2 built and keeps alive for the whole call; `nsList` is NULL or an
    // array of `nsNr` live `xmlNsPtr` the caller owns for the whole call.
    ffi_guard!("xsltEvalXPathPredicate", unsafe {
        crate::pump::on_worker(|| {
            crate::xpatheval::eval_xslt_xpath_predicate(ctxt, comp, nsList, nsNr)
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltEvalTemplateString(
    ctxt: *mut XsltTransformContext,
    contextNode: *mut XmlNode,
    inst: *mut XmlNode,
) -> *mut XmlChar {
    // SAFETY: the pointers are NULL or live, the strings NUL-terminated.
    ffi_guard!("xsltEvalTemplateString", unsafe {
        crate::pump::on_worker(|| crate::template::eval_template_string(ctxt, contextNode, inst))
    })
}

/// templates.c:412-441, the host's AVT read of one instruction
/// attribute; the body is [`crate::avtex::eval_attr_value_template`] (ext_element.c:6-7
/// rides it: `by="{$v + 1}"` → "8", the result freed by the caller with
/// xmlFree). The faithful mirror signature for the three
/// pointers the body reads.
#[unsafe(no_mangle)]
pub extern "C" fn xsltEvalAttrValueTemplate(
    ctxt: *mut XsltTransformContext,
    node: *mut XmlNode,
    name: *const XmlChar,
    ns: *const XmlChar,
) -> *mut XmlChar {
    // SAFETY: `ctxt` is NULL or a live context xsltNewTransformContext handed
    // back and not yet freed (libxslt never frees one it was handed,
    // transform.c:6201-6202); `node` is NULL or a live node of the stylesheet's
    // HOST document, which outlives the call; `name`/`ns` are NULL or
    // NUL-terminated C strings the caller owns for the whole call (templates.c:
    // 419-423 — the C passes them straight to xsltGetNsProp, which reads them).
    // The result is libxml2 memory the host frees.
    ffi_guard!("xsltEvalAttrValueTemplate", unsafe {
        crate::pump::on_worker(|| crate::avtex::eval_attr_value_template(ctxt, node, name, ns))
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltEvalStaticAttrValueTemplate(
    style: *mut XsltStylesheet,
    node: *mut XmlNode,
    name: *const XmlChar,
    ns: *const XmlChar,
    found: *mut c_int,
) -> *const XmlChar {
    // SAFETY: the pointers are NULL or live, the strings NUL-terminated.
    ffi_guard!("xsltEvalStaticAttrValueTemplate", unsafe {
        crate::lesser::static_value(style, node, name, ns, found)
    })
}

/// templates.c:192-194, the plain road (no in-scope namespace
/// list); the body is [`crate::xpatheval::eval_xslt_xpath_string`] (utils.c:21
/// pins it: `concat($g, name(/*))` → `eval 5r`). The faithful mirror signature. The result is
/// libxml2 memory the host frees with `xmlFree`.
#[unsafe(no_mangle)]
pub extern "C" fn xsltEvalXPathString(
    ctxt: *mut XsltTransformContext,
    comp: *mut XmlXPathCompExpr,
) -> *mut XmlChar {
    // SAFETY: `ctxt` is NULL or a live context the host owns; `comp` is NULL or
    // a live comp expr the host's libxml2 built and keeps alive for the whole
    // call. The result is libxml2 memory the host frees.
    ffi_guard!("xsltEvalXPathString", unsafe {
        crate::pump::on_worker(|| crate::xpatheval::eval_xslt_xpath_string(ctxt, comp))
    })
}

/// templates.c:126-179, the Ns road: the expression evaluated at
/// `ctxt->node` with the caller's in-scope namespace list. The body is
/// [`crate::xpatheval::eval_xslt_xpath_string_ns`]. NOTE the argument order:
/// `nsNr` FIRST, then `nsList` (templates.h:49-52). The faithful mirror
/// signature. The result is libxml2 memory the host frees with
/// `xmlFree`.
#[unsafe(no_mangle)]
pub extern "C" fn xsltEvalXPathStringNs(
    ctxt: *mut XsltTransformContext,
    comp: *mut XmlXPathCompExpr,
    nsNr: c_int,
    nsList: *mut *mut XmlNs,
) -> *mut XmlChar {
    // SAFETY: `ctxt` is NULL or a live context the host owns; `comp` is NULL or
    // a live comp expr; `nsList` is NULL or an array of `nsNr` live `xmlNsPtr`
    // the caller owns for the whole call. The result is libxml2 memory the host
    // frees.
    ffi_guard!("xsltEvalXPathStringNs", unsafe {
        crate::pump::on_worker(|| {
            crate::xpatheval::eval_xslt_xpath_string_ns(ctxt, comp, nsNr, nsList)
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltTemplateProcess(_ctxt: *mut c_void, _node: *mut c_void) -> *mut c_void {
    ffi_guard!("xsltTemplateProcess", core::ptr::null_mut())
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltAttrListTemplateProcess(
    ctxt: *mut XsltTransformContext,
    target: *mut XmlNode,
    cur: *mut crate::libxml2::XmlAttr,
) -> *mut crate::libxml2::XmlAttr {
    // SAFETY: the pointers are NULL or live, the strings NUL-terminated.
    ffi_guard!("xsltAttrListTemplateProcess", unsafe {
        crate::pump::on_worker(|| crate::lesser::attributes(ctxt, target, cur))
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltAttrTemplateProcess(
    ctxt: *mut XsltTransformContext,
    target: *mut XmlNode,
    attr: *mut crate::libxml2::XmlAttr,
) -> *mut crate::libxml2::XmlAttr {
    // SAFETY: the pointers are NULL or live, the strings NUL-terminated.
    ffi_guard!("xsltAttrTemplateProcess", unsafe {
        crate::pump::on_worker(|| crate::lesser::attribute(ctxt, target, attr))
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltAttrTemplateValueProcess(
    ctxt: *mut XsltTransformContext,
    attr: *const XmlChar,
) -> *mut XmlChar {
    // SAFETY: the pointers are NULL or live, the strings NUL-terminated.
    ffi_guard!("xsltAttrTemplateValueProcess", unsafe {
        crate::pump::on_worker(|| crate::avtex::process_value(ctxt, attr, core::ptr::null_mut()))
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xsltAttrTemplateValueProcessNode(
    ctxt: *mut XsltTransformContext,
    str: *const XmlChar,
    node: *mut XmlNode,
) -> *mut XmlChar {
    // SAFETY: the pointers are NULL or live, the strings NUL-terminated.
    ffi_guard!("xsltAttrTemplateValueProcessNode", unsafe {
        crate::pump::on_worker(|| crate::avtex::process_value(ctxt, str, node))
    })
}

#[cfg(test)]
mod tests;
