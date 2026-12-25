//! The extension registry — the foundation of the ext-element dispatch and the
//! read side the -d-2-b / -c-2 ride on.
//!
//! libxslt keeps its extension registries as process globals in `extensions.c`:
//! `xsltExtensionsHash` (:93, URI → `_xsltExtModule`) and `xsltElementsHash` (:95,
//! (name, URI) → `_xsltExtElement`) and `xsltFunctionsHash` (:94, (name, URI) → the
//! XPath function callback), all behind `xsltExtMutex` (:98). This module fills the
//! registries the host roads read:
//!
//! * [`register_module`] — `xsltRegisterExtModuleFull` (extensions.c:1286-1325):
//!   the module's init/shutdown + style init/shutdown callbacks, keyed by URI. A
//!   re-registration under the same URI with the SAME init/shutdown answers 0; a
//!   DIFFERENT pairing answers -1 (:1305-1313). NULL URI or NULL initFunc answers
//!   -1 (:1295-1296).
//! * [`register_element`] — `xsltRegisterExtModuleElement` (extensions.c:1661-1692):
//!   the element's precomp + transform callbacks under (name, URI). NULL name/URI/
//!   transform answers -1 (:1669-1670); a valid registration overwrites any existing
//!   entry (`xmlHashUpdateEntry2`, :1685) and answers 0.
//! * [`lookup_element`] — `xsltExtModuleElementLookup` (extensions.c:1736-1767): the
//!   transform callback for (name, URI), or NULL.
//! * [`register_function`] / [`lookup_function`] / [`unregister_function`] —
//!   `xsltRegisterExtModuleFunction` (extensions.c:1423-1441), `xsltExtModuleFunctionLookup`
//!   (:1454-1481) and `xsltUnregisterExtModuleFunction` (:1492-1505): the XPath function
//!   callbacks under (name, URI), the `xsltFunctionsHash` counterparts (:94).
//! * [`register_context_function`] / [`lookup_context_function`] —
//!   `xsltRegisterExtFunction` (extensions.c:622-643): the CTX-LOCAL function
//!   table, one per transform context. Its observable road is the xpath context's
//!   funcHash, which the lookup chain reads FIRST (functions.c:77-82) before the
//!   module registry — `ctxt->extFunctions` itself is write-only.
//! * [`register_context_element`] / [`lookup_context_element`] —
//!   `xsltRegisterExtElement` (extensions.c:655-668): the CTX-LOCAL element table
//!   (`ctxt->extElements`), read as the FIRST arm of `xsltExtElementLookup`
//!   (:1714-1719) before the module registry — the road a host's `XSLTExtension`
//!   registration rides. [`drop_context_exts`] frees BOTH ctx-local tables
//!   (`xsltFreeCtxtExts`, :677-684).
//!
//! WHY GLOBAL AND MUTEX-GUARDED. The registries are libxslt's process globals, and
//! host programs may register from several threads, so they are `static Mutex<Vec>`
//! — the same shape `params.rs` uses. `Vec` (not `HashMap`) because the registries
//! are tiny and a `Vec::new()` is a const initializer (a `HashMap::new()` is not);
//! the linear scan is the same lookup libxslt's hash answers.
//!
//! THE DISPATCH RIDES THESE. The ext-element dispatch (transform.c:2837-2841,
//! `xsltExtElementLookup` at the sequence constructor) is [`crate::hostext`]'s
//! hook: it reads the ctx-local table FIRST (extensions.c:1714-1719) and the
//! module registry second (:1721). The context's OWN `extElements` field stays
//! NULL — the table lives here, keyed by the mirror context pointer, and
//! [`crate::exports::xsltExtElementLookup`] reads it through [`lookup_context_element`].

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};

use core::ffi::{c_char, c_int, c_void};

/// libxslt's `_xsltExtModule` (extensions.c:72-77): the module's four callbacks.
#[derive(Clone, Copy)]
pub struct ExtModule {
    pub init: *mut c_void,
    pub shutdown: *mut c_void,
    pub style_init: *mut c_void,
    pub style_shutdown: *mut c_void,
}

// SAFETY: the fields are C function pointers — code addresses, set once at
// registration and never mutated, so sharing them across threads is sound.
unsafe impl Send for ExtModule {}
unsafe impl Sync for ExtModule {}

/// libxslt's `_xsltExtElement` (extensions.c:88-91): the element's two callbacks.
#[derive(Clone, Copy)]
pub struct ExtElement {
    pub precomp: *mut c_void,
    pub transform: *mut c_void,
}

// SAFETY: C function pointers — code addresses, set once, never mutated.
unsafe impl Send for ExtElement {}
unsafe impl Sync for ExtElement {}

/// `xsltExtensionsHash` (extensions.c:93): (URI, module).
static MODULES: Mutex<Vec<(Vec<u8>, ExtModule)>> = Mutex::new(Vec::new());

/// One `xsltElementsHash` (extensions.c:95) entry: the (name, URI) key and the
/// element. A named struct keeps the registry's type simple — a bare 3-tuple
/// trips clippy's `type_complexity`.
struct ElementEntry {
    name: Vec<u8>,
    uri: Vec<u8>,
    ext: ExtElement,
}

static ELEMENTS: Mutex<Vec<ElementEntry>> = Mutex::new(Vec::new());

/// One `xsltFunctionsHash` (extensions.c:94) entry: the (name, URI) key and the
/// XPath function callback. A named struct keeps the registry's type simple — a
/// bare 3-tuple trips clippy's `type_complexity`.
struct FunctionEntry {
    name: Vec<u8>,
    uri: Vec<u8>,
    function: *mut c_void,
}

// SAFETY: the field is a C function pointer — a code address, set once at
// registration and never mutated, so sharing it across threads is sound.
unsafe impl Send for FunctionEntry {}
unsafe impl Sync for FunctionEntry {}

static FUNCTIONS: Mutex<Vec<FunctionEntry>> = Mutex::new(Vec::new());

/// One `xsltTopLevelsHash` (extensions.c:1869) entry: the (name, URI) key and the
/// top-level callback. libexslt registers exactly ONE top-level name —
/// `func:function` (functions.c:830-832) — and `xsltParseStylesheetTop`'s foreign
/// road looks it up there (xslt.c:6202).
struct TopLevelEntry {
    name: Vec<u8>,
    uri: Vec<u8>,
    function: *mut c_void,
}

// SAFETY: the field is a C function pointer — a code address, set once at
// registration and never mutated, so sharing it across threads is sound.
unsafe impl Send for TopLevelEntry {}
unsafe impl Sync for TopLevelEntry {}

static TOPLEVELS: Mutex<Vec<TopLevelEntry>> = Mutex::new(Vec::new());

/// The per-context function tables — libxslt's `ctxt->xpathCtxt->funcHash`, one
/// per transform context, keyed here by the MIRROR context pointer (the C key is
/// the context itself; the pointer is its stable handle across the boundary, the
/// shape [`crate::params`]' side table uses). `Vec` (not `HashMap`) for the same
/// reason [`FUNCTIONS`] is: tiny, const-initializable, and a linear scan is the
/// same lookup the hash answers.
static CONTEXT_FUNCTIONS: Mutex<Vec<(usize, Vec<FunctionEntry>)>> = Mutex::new(Vec::new());

/// The per-context element tables — libxslt's `ctxt->extElements`
/// (extensions.c:656-668, `xmlHashAddEntry2`), one per transform context, keyed
/// here by the MIRROR context pointer (the same handle [`CONTEXT_FUNCTIONS`]
/// uses). A host registers its extension elements here (`xsltRegisterExtElement`
/// — the road a host's `XSLTExtension` registration rides), and
/// [`lookup_context_element`] is the first arm of `xsltExtElementLookup`
/// (extensions.c:1714-1719) the dispatch reads.
static CONTEXT_ELEMENTS: Mutex<Vec<(usize, Vec<ElementEntry>)>> = Mutex::new(Vec::new());

/// Read a NUL-terminated C string into owned bytes.
///
/// # Safety
///
/// `p` must be a valid, NUL-terminated C string (non-NULL).
pub(crate) unsafe fn c_bytes(p: *const c_void) -> Vec<u8> {
    // SAFETY: the caller's contract — `p` is a live C string.
    unsafe {
        std::ffi::CStr::from_ptr(p.cast::<c_char>())
            .to_bytes()
            .to_vec()
    }
}

/// `xsltRegisterExtModuleFull` (extensions.c:1286-1325): register a module by URI.
///
/// NULL URI or NULL initFunc answers -1 (:1295-1296). A module already registered
/// under the same URI with the SAME init/shutdown answers 0; a DIFFERENT pairing
/// answers -1 (:1305-1313). A new module is added and answers 0.
///
/// # Safety
///
/// `uri` must be NULL or a valid NUL-terminated C string; the four callback
/// pointers are stored, never dereferenced here.
pub unsafe fn register_module(
    uri: *const c_void,
    init: *mut c_void,
    shutdown: *mut c_void,
    style_init: *mut c_void,
    style_shutdown: *mut c_void,
) -> c_int {
    if uri.is_null() || init.is_null() {
        return -1;
    }
    let uri_bytes = unsafe { c_bytes(uri) };
    let module = ExtModule {
        init,
        shutdown,
        style_init,
        style_shutdown,
    };
    let mut reg = MODULES.lock().unwrap_or_else(PoisonError::into_inner);
    for slot in reg.iter_mut() {
        if slot.0 == uri_bytes {
            // Already registered: 0 iff the init/shutdown pair matches (:1307-1311).
            return if slot.1.init == init && slot.1.shutdown == shutdown {
                0
            } else {
                -1
            };
        }
    }
    reg.push((uri_bytes, module));
    0
}

/// `xsltRegisterExtModuleElement` (extensions.c:1661-1692): register an element's
/// precomp + transform callbacks under (name, URI).
///
/// NULL name/URI/transform answers -1 (:1669-1670). A valid registration overwrites
/// any existing (name, URI) entry (`xmlHashUpdateEntry2`, :1685) and answers 0.
///
/// # Safety
///
/// `name` and `uri` must be NULL or valid NUL-terminated C strings; `precomp` and
/// `transform` are stored, never dereferenced here.
pub unsafe fn register_element(
    name: *const c_void,
    uri: *const c_void,
    precomp: *mut c_void,
    transform: *mut c_void,
) -> c_int {
    if name.is_null() || uri.is_null() || transform.is_null() {
        return -1;
    }
    let name_bytes = unsafe { c_bytes(name) };
    let uri_bytes = unsafe { c_bytes(uri) };
    let ext = ExtElement { precomp, transform };
    let mut reg = ELEMENTS.lock().unwrap_or_else(PoisonError::into_inner);
    for slot in reg.iter_mut() {
        if slot.name == name_bytes && slot.uri == uri_bytes {
            slot.ext = ext;
            return 0;
        }
    }
    reg.push(ElementEntry {
        name: name_bytes,
        uri: uri_bytes,
        ext,
    });
    0
}

/// `xmlHashLookup(xsltExtensionsHash, URI)` (extensions.c:93 + :724): the module
/// registered under a URI, or `None` on a MISS. NULL answers `None`. This is the
/// lookup `xsltStyleGetExtData`'s callers run before firing a module's
/// `styleInitFunc` (extensions.c:583-597, :794-843) and `xsltGetExtData`'s lazy
/// road (extensions.c:896-958) — the module data reads it.
///
/// # Safety
///
/// `uri` must be NULL or a valid NUL-terminated C string.
pub unsafe fn lookup_module(uri: *const c_void) -> Option<ExtModule> {
    if uri.is_null() {
        return None;
    }
    let uri_bytes = unsafe { c_bytes(uri) };
    let reg = MODULES.lock().unwrap_or_else(PoisonError::into_inner);
    for slot in reg.iter() {
        if slot.0 == uri_bytes {
            return Some(slot.1);
        }
    }
    None
}

/// `xsltExtModuleElementLookup` (extensions.c:1736-1767): the transform callback
/// registered under (name, URI), or NULL. NULL name/URI answers NULL (:1740-1741).
///
/// The dynamic-load retry (:1753-1762) is NOT ported: it only fires when the URI
/// names a loadable module on supported platforms, and our build registers every
/// module explicitly, so there is nothing dynamic to load.
///
/// # Safety
///
/// `name` and `uri` must be NULL or valid NUL-terminated C strings.
pub unsafe fn lookup_element(name: *const c_void, uri: *const c_void) -> *mut c_void {
    if name.is_null() || uri.is_null() {
        return core::ptr::null_mut();
    }
    let name_bytes = unsafe { c_bytes(name) };
    let uri_bytes = unsafe { c_bytes(uri) };
    let reg = ELEMENTS.lock().unwrap_or_else(PoisonError::into_inner);
    for slot in reg.iter() {
        if slot.name == name_bytes && slot.uri == uri_bytes {
            return slot.ext.transform;
        }
    }
    core::ptr::null_mut()
}

/// `xsltRegisterExtModuleFunction` (extensions.c:1423-1441): register an XPath
/// function callback under (name, URI).
///
/// NULL name/URI/function answers -1 (:1425-1426). A valid registration OVERWRITES
/// any existing (name, URI) entry (`xmlHashUpdateEntry2`, :1436-1437, whose deallocator
/// is NULL — the C frees nothing) and answers 0; the hash's lazy creation (:1429-1432)
/// only answers -1 on allocation failure, which our `Vec` never does.
///
/// # Safety
///
/// `name` and `uri` must be NULL or valid NUL-terminated C strings; `function` is
/// stored, never dereferenced here.
pub unsafe fn register_function(
    name: *const c_void,
    uri: *const c_void,
    function: *mut c_void,
) -> c_int {
    if name.is_null() || uri.is_null() || function.is_null() {
        return -1;
    }
    let name_bytes = unsafe { c_bytes(name) };
    let uri_bytes = unsafe { c_bytes(uri) };
    let mut reg = FUNCTIONS.lock().unwrap_or_else(PoisonError::into_inner);
    for slot in reg.iter_mut() {
        if slot.name == name_bytes && slot.uri == uri_bytes {
            slot.function = function;
            return 0;
        }
    }
    reg.push(FunctionEntry {
        name: name_bytes,
        uri: uri_bytes,
        function,
    });
    0
}

/// `xsltExtModuleFunctionLookup` (extensions.c:1454-1481): the XPath function
/// callback registered under (name, URI), or NULL. NULL name/URI answers NULL
/// (:1458-1459) — the C's NULL-hash case (:1458) is the same answer as our empty
/// registry, so the two shapes are indistinguishable.
///
/// The dynamic-load retry (:1467-1478) is NOT ported: it only fires when the URI
/// names a loadable module on supported platforms, and our build registers every
/// module explicitly, so there is nothing dynamic to load (the same reason
/// [`lookup_element`] documents).
///
/// # Safety
///
/// `name` and `uri` must be NULL or valid NUL-terminated C strings.
pub unsafe fn lookup_function(name: *const c_void, uri: *const c_void) -> *mut c_void {
    if name.is_null() || uri.is_null() {
        return core::ptr::null_mut();
    }
    let name_bytes = unsafe { c_bytes(name) };
    let uri_bytes = unsafe { c_bytes(uri) };
    let reg = FUNCTIONS.lock().unwrap_or_else(PoisonError::into_inner);
    for slot in reg.iter() {
        if slot.name == name_bytes && slot.uri == uri_bytes {
            return slot.function;
        }
    }
    core::ptr::null_mut()
}

/// `xsltUnregisterExtModuleFunction` (extensions.c:1492-1505): remove the
/// (name, URI) entry. NULL name/URI answers -1 (:1496-1497); the C's NULL-hash case
/// answers -1 too, and `xmlHashRemoveEntry2` answers -1 for a missing entry
/// (hash.c:1140), so a removed entry answers 0 and every other case answers -1.
///
/// # Safety
///
/// `name` and `uri` must be NULL or valid NUL-terminated C strings.
pub unsafe fn unregister_function(name: *const c_void, uri: *const c_void) -> c_int {
    if name.is_null() || uri.is_null() {
        return -1;
    }
    let name_bytes = unsafe { c_bytes(name) };
    let uri_bytes = unsafe { c_bytes(uri) };
    let mut reg = FUNCTIONS.lock().unwrap_or_else(PoisonError::into_inner);
    match reg
        .iter()
        .position(|slot| slot.name == name_bytes && slot.uri == uri_bytes)
    {
        Some(pos) => {
            reg.remove(pos);
            0
        }
        None => -1,
    }
}

/// `xsltUnregisterExtModule` (extensions.c:1355-1371): 0 when the module was there, else -1.
///
/// # Safety
///
/// `uri` is NULL or a NUL-terminated string.
pub unsafe fn unregister_module(uri: *const c_void) -> c_int {
    if uri.is_null() {
        return -1;
    }
    // SAFETY: the contract above.
    let uri = unsafe { c_bytes(uri) };
    let mut reg = MODULES.lock().unwrap_or_else(PoisonError::into_inner);
    let found = reg.iter().position(|slot| slot.0 == uri);
    found.map_or(-1, |at| {
        reg.remove(at);
        0
    })
}

/// `xsltUnregisterExtModuleElement` (extensions.c:1819-1834): 0 when the element was
/// there, else -1.
///
/// # Safety
///
/// `name` and `uri` are NULL or NUL-terminated strings.
pub unsafe fn unregister_element(name: *const c_void, uri: *const c_void) -> c_int {
    if name.is_null() || uri.is_null() {
        return -1;
    }
    // SAFETY: the contract above.
    let (name, uri) = unsafe { (c_bytes(name), c_bytes(uri)) };
    let mut reg = ELEMENTS.lock().unwrap_or_else(PoisonError::into_inner);
    let found = reg
        .iter()
        .position(|slot| slot.name == name && slot.uri == uri);
    found.map_or(-1, |at| {
        reg.remove(at);
        0
    })
}

/// `xsltRegisterExtModuleTopLevel` (extensions.c:1862-1882): register a
/// top-level element's callback under (name, URI).
///
/// NULL name/URI/function answers -1 (:1866-1867). A valid registration
/// OVERWRITES any existing (name, URI) entry (`xmlHashUpdateEntry2`, :1876-1877)
/// and answers 0; the hash's lazy creation (:1869-1872) only answers -1 on
/// allocation failure, which our `Vec` never does.
///
/// # Safety
///
/// `name` and `uri` must be NULL or valid NUL-terminated C strings; `function` is
/// stored, never dereferenced here.
pub unsafe fn register_toplevel(
    name: *const c_void,
    uri: *const c_void,
    function: *mut c_void,
) -> c_int {
    if name.is_null() || uri.is_null() || function.is_null() {
        return -1;
    }
    let name_bytes = unsafe { c_bytes(name) };
    let uri_bytes = unsafe { c_bytes(uri) };
    let mut reg = TOPLEVELS.lock().unwrap_or_else(PoisonError::into_inner);
    for slot in reg.iter_mut() {
        if slot.name == name_bytes && slot.uri == uri_bytes {
            slot.function = function;
            return 0;
        }
    }
    reg.push(TopLevelEntry {
        name: name_bytes,
        uri: uri_bytes,
        function,
    });
    0
}

/// `xsltExtModuleTopLevelLookup` (extensions.c:1893-1919): the top-level callback
/// registered under (name, URI), or NULL. NULL name/URI answers NULL (:1898-1899).
///
/// The dynamic-load retry (:1907-1916) is NOT ported: it only fires when the URI
/// names a loadable module on supported platforms, and our build registers every
/// module explicitly, so there is nothing dynamic to load (the same reason
/// [`lookup_element`] documents).
///
/// # Safety
///
/// `name` and `uri` must be NULL or valid NUL-terminated C strings.
pub unsafe fn lookup_toplevel(name: *const c_void, uri: *const c_void) -> *mut c_void {
    if name.is_null() || uri.is_null() {
        return core::ptr::null_mut();
    }
    let name_bytes = unsafe { c_bytes(name) };
    let uri_bytes = unsafe { c_bytes(uri) };
    let reg = TOPLEVELS.lock().unwrap_or_else(PoisonError::into_inner);
    for slot in reg.iter() {
        if slot.name == name_bytes && slot.uri == uri_bytes {
            return slot.function;
        }
    }
    core::ptr::null_mut()
}

/// `xsltUnregisterExtModuleTopLevel` (extensions.c:1921-1947): remove the
/// (name, URI) entry. NULL name/URI answers -1; a removed entry answers 0 and a
/// missing entry answers -1 (`xmlHashRemoveEntry2`, hash.c:1140).
///
/// # Safety
///
/// `name` and `uri` must be NULL or valid NUL-terminated C strings.
pub unsafe fn unregister_toplevel(name: *const c_void, uri: *const c_void) -> c_int {
    if name.is_null() || uri.is_null() {
        return -1;
    }
    let name_bytes = unsafe { c_bytes(name) };
    let uri_bytes = unsafe { c_bytes(uri) };
    let mut reg = TOPLEVELS.lock().unwrap_or_else(PoisonError::into_inner);
    match reg
        .iter()
        .position(|slot| slot.name == name_bytes && slot.uri == uri_bytes)
    {
        Some(pos) => {
            reg.remove(pos);
            0
        }
        None => -1,
    }
}

/// `xsltRegisterExtFunction` (extensions.c:622-643): register an XPath function
/// callback under (name, URI) FOR ONE TRANSFORM CONTEXT.
///
/// NULL ctxt/name/URI/function answers -1 (:626-628). The C fills BOTH hashes:
/// `xmlXPathRegisterFuncNS` into `ctxt->xpathCtxt->funcHash` (:631-633 —
/// xpath.c:4817-4834, whose answer is IGNORED here) and `xmlHashAddEntry2` into
/// `ctxt->extFunctions` (:636-638, the table NOTHING reads — written here, freed
/// at :681-682). Only the funcHash shape is observable: the lookup chain reads
/// it FIRST (functions.c:77-82) before the module registry, so this table
/// mirrors the funcHash one. A DUPLICATE (name, URI) in the context answers -1
/// and keeps the OLD callback — `xmlHashAddEntry2` refuses duplicates
/// (hash.c:581/587), unlike the module registry's UpdateEntry2 OVERWRITE; a new
/// entry answers 0.
///
/// # Safety
///
/// `ctxt` is NULL or a live context `xsltNewTransformContext` handed back (its
/// pointer is the table key, never dereferenced here); `name` and `uri` are NULL
/// or valid NUL-terminated C strings; `function` is stored, never dereferenced.
pub unsafe fn register_context_function(
    ctxt: *mut c_void,
    name: *const c_void,
    uri: *const c_void,
    function: *mut c_void,
) -> c_int {
    if ctxt.is_null() || name.is_null() || uri.is_null() || function.is_null() {
        return -1;
    }
    let key = ctxt as usize;
    let name_bytes = unsafe { c_bytes(name) };
    let uri_bytes = unsafe { c_bytes(uri) };
    let mut reg = CONTEXT_FUNCTIONS
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    // The C's duplicate rule: xmlHashAddEntry2 refuses an existing (name, URI)
    // (hash.c:581/587) — the entry keeps its OLD callback and the answer is -1.
    for (k, fns) in reg.iter_mut() {
        if *k == key {
            if fns
                .iter()
                .any(|e| e.name == name_bytes && e.uri == uri_bytes)
            {
                return -1;
            }
            fns.push(FunctionEntry {
                name: name_bytes,
                uri: uri_bytes,
                function,
            });
            return 0;
        }
    }
    reg.push((
        key,
        vec![FunctionEntry {
            name: name_bytes,
            uri: uri_bytes,
            function,
        }],
    ));
    0
}

/// The ctx-local lookup — `xmlHashLookup2(ctxt->funcHash, name, ns_uri)`
/// (functions.c:77-82: the chain reads funcHash BEFORE the module registry),
/// over the context's table. An exact (name, URI) byte match; `None` on a MISS
/// or an unknown context (the C's NULL-hash answer is NULL too, hash.c:826-827).
///
/// The C key is the xpath context's own; the engine cannot read it (rule 2), so
/// the key is the MIRROR transform context pointer the run's hooks captured —
/// the same pointer `xsltRegisterExtFunction` was handed.
pub(crate) fn lookup_context_function(ctxt: usize, name: &[u8], uri: &[u8]) -> Option<*mut c_void> {
    let reg = CONTEXT_FUNCTIONS
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    reg.iter().find(|(k, _)| *k == ctxt).and_then(|(_, fns)| {
        fns.iter()
            .find(|e| e.name == name && e.uri == uri)
            .map(|e| e.function)
    })
}

/// `xsltRegisterExtElement` (extensions.c:655-668): register an extension
/// element's transform callback under (name, URI) FOR ONE TRANSFORM CONTEXT —
/// the `ctxt->extElements` table, the road a host's `XSLTExtension` rides.
///
/// NULL ctxt/name/URI/function answers -1 (:659-661). The C fills the context's
/// hash with `xmlHashAddEntry2` (:666-667), which REFUSES a duplicate (name, URI)
/// (hash.c:581/587 — the entry keeps its OLD callback and the answer is -1),
/// unlike the module registry's UpdateEntry2 OVERWRITE; a new entry answers 0.
/// The hash's lazy creation (:662-665) only answers -1 on allocation failure,
/// which our `Vec` never does.
///
/// # Safety
///
/// `ctxt` is NULL or a live context `xsltNewTransformContext` handed back (its
/// pointer is the table key, never dereferenced here); `name` and `uri` are NULL
/// or valid NUL-terminated C strings; `function` is stored, never dereferenced.
pub unsafe fn register_context_element(
    ctxt: *mut c_void,
    name: *const c_void,
    uri: *const c_void,
    function: *mut c_void,
) -> c_int {
    if ctxt.is_null() || name.is_null() || uri.is_null() || function.is_null() {
        return -1;
    }
    let key = ctxt as usize;
    let name_bytes = unsafe { c_bytes(name) };
    let uri_bytes = unsafe { c_bytes(uri) };
    let mut reg = CONTEXT_ELEMENTS
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    // The C's duplicate rule: xmlHashAddEntry2 refuses an existing (name, URI)
    // (hash.c:581/587) — the entry keeps its OLD callback and the answer is -1.
    for (k, elems) in reg.iter_mut() {
        if *k == key {
            if elems
                .iter()
                .any(|e| e.name == name_bytes && e.uri == uri_bytes)
            {
                return -1;
            }
            elems.push(ElementEntry {
                name: name_bytes,
                uri: uri_bytes,
                ext: ExtElement {
                    precomp: core::ptr::null_mut(),
                    transform: function,
                },
            });
            return 0;
        }
    }
    reg.push((
        key,
        vec![ElementEntry {
            name: name_bytes,
            uri: uri_bytes,
            ext: ExtElement {
                precomp: core::ptr::null_mut(),
                transform: function,
            },
        }],
    ));
    0
}

/// The ctx-local element lookup — `xmlHashLookup2(ctxt->extElements, name, uri)`
/// (extensions.c:1714-1719: the FIRST arm of `xsltExtElementLookup`, read before
/// the module registry). An exact (name, URI) byte match; `None` on a MISS or an
/// unknown context (the C's NULL-table answer is NULL too, :1714).
///
/// The C key is the context's own; the engine cannot read it (rule 2), so the key
/// is the MIRROR transform context pointer the run's hooks captured — the same
/// pointer `xsltRegisterExtElement` was handed.
pub(crate) fn lookup_context_element(ctxt: usize, name: &[u8], uri: &[u8]) -> Option<*mut c_void> {
    let reg = CONTEXT_ELEMENTS
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    reg.iter().find(|(k, _)| *k == ctxt).and_then(|(_, elems)| {
        elems
            .iter()
            .find(|e| e.name == name && e.uri == uri)
            .map(|e| e.ext.transform)
    })
}

/// The context's free road — `xsltFreeCtxtExts` (transform.c:756 →
/// extensions.c:677-684: `xmlHashFree(ctxt->extElements, NULL)` AND
/// `xmlHashFree(ctxt->extFunctions, NULL)`) plus `xmlXPathFreeContext`'s funcHash
/// free (transform.c:734-737): BOTH of the context's tables go, so a LATER
/// context the allocator hands the SAME address starts empty — the C's fresh
/// context's funcHash carries only the unprefixed XSLT registrations
/// (functions.c:1090-1107), which the engine answers natively. An unknown context
/// or NULL answers silently.
pub(crate) fn drop_context_exts(ctxt: *mut c_void) {
    if ctxt.is_null() {
        return;
    }
    let key = ctxt as usize;
    let mut fns = CONTEXT_FUNCTIONS
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    fns.retain(|(k, _)| *k != key);
    let mut elems = CONTEXT_ELEMENTS
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    elems.retain(|(k, _)| *k != key);
}

/// The stand-in callback every registration marker carries. libxslt stores the
/// host's C callback and dispatches it on a call, but a REGISTERED EXSLT name is
/// answered from the engine's OWN table (the resolver's EXSLT arms and the static
/// extras) BEFORE the host registry is reached — so this pointer is only ever
/// stored and returned by a lookup, never called.
extern "C" fn exslt_marker() {}

/// Registers every EXSLT name into the registry — the state a host reaches after
/// calling libexslt's `exsltRegisterAll` (exslt.c:20-34), which registers all nine
/// modules. The engine answers a registered EXSLT name from its own table, so the
/// callbacks stored here are markers (see [`exslt_marker`]): the per-run
/// registration gate looks them up, and a hit keeps the engine's native function.
/// Idempotent — a re-registration overwrites the same (name, URI) entry
/// (`xmlHashUpdateEntry2`, extensions.c:1436-1437 / :1685).
pub fn register_all_exslt() {
    for entry in safexslt::extensions::exslt_registrations() {
        let name = std::ffi::CString::new(entry.name).expect("an EXSLT name has no NUL");
        let uri = std::ffi::CString::new(entry.uri).expect("an EXSLT URI has no NUL");
        // SAFETY: `name`/`uri` are live NUL-terminated strings for the whole call,
        // and the registry only reads them (`c_bytes` copies the bytes out). The
        // marker is a non-null stand-in that is stored and returned, never called.
        unsafe {
            match entry.kind {
                safexslt::extensions::ExsltRegKind::Element => {
                    register_element(
                        name.as_ptr().cast::<c_void>(),
                        uri.as_ptr().cast::<c_void>(),
                        core::ptr::null_mut(),
                        exslt_marker as *mut c_void,
                    );
                }
                safexslt::extensions::ExsltRegKind::TopLevel => {
                    register_toplevel(
                        name.as_ptr().cast::<c_void>(),
                        uri.as_ptr().cast::<c_void>(),
                        exslt_marker as *mut c_void,
                    );
                }
                safexslt::extensions::ExsltRegKind::Function => {
                    register_function(
                        name.as_ptr().cast::<c_void>(),
                        uri.as_ptr().cast::<c_void>(),
                        exslt_marker as *mut c_void,
                    );
                }
            }
        }
    }
}

/// Did the host ask for libxslt's test module? The engine has `libxslt:test` in any case, so only the list of
/// names depends on it.
static TEST_MODULE: AtomicBool = AtomicBool::new(false);

/// `xsltRegisterTestModule` (extensions.c:2262-2277).
pub fn register_test_module() {
    TEST_MODULE.store(true, Ordering::Relaxed);
}

/// The list that `xsltDebugDumpExtensions` prints (extensions.c:2367-2403), in the order of registration. libxslt's
/// own order is another one in every process.
pub fn registered_names() -> Vec<u8> {
    let line = |uri: &[u8], name: &[u8]| [b"{", uri, b"}", name, b"\n"].concat();
    let functions = FUNCTIONS.lock().unwrap_or_else(PoisonError::into_inner);
    let functions: Vec<_> = functions.iter().map(|e| line(&e.uri, &e.name)).collect();
    let toplevels = TOPLEVELS.lock().unwrap_or_else(PoisonError::into_inner);
    let toplevels: Vec<_> = toplevels.iter().map(|e| line(&e.uri, &e.name)).collect();
    let elements = ELEMENTS.lock().unwrap_or_else(PoisonError::into_inner);
    let elements: Vec<_> = elements.iter().map(|e| line(&e.uri, &e.name)).collect();
    let modules = MODULES.lock().unwrap_or_else(PoisonError::into_inner);
    let modules: Vec<_> = modules
        .iter()
        .map(|(uri, _)| [uri, &b"\n"[..]].concat())
        .collect();
    let mut text = b"Registered XSLT Extensions\n--------------------------\n".to_vec();
    let test = TEST_MODULE.load(Ordering::Relaxed);
    for (blank, what, mut lines, of_test) in [
        (
            "",
            "extension functions",
            functions,
            "{http://xmlsoft.org/XSLT/}test\n",
        ),
        ("\n", "top-level extension elements", toplevels, ""),
        (
            "\n",
            "instruction extension elements",
            elements,
            "{http://xmlsoft.org/XSLT/}test\n",
        ),
        (
            "\n",
            "extension modules",
            modules,
            "http://xmlsoft.org/XSLT/\n",
        ),
    ] {
        if test && !of_test.is_empty() {
            lines.push(of_test.into());
        }
        let title = if lines.is_empty() {
            format!("{blank}No registered {what}\n")
        } else {
            format!("{blank}Registered {what}:\n")
        };
        text.extend_from_slice(title.as_bytes());
        text.extend(lines.concat());
    }
    text
}

/// `xsltCleanupGlobals` (extensions.c:2313-2334): forget everything hosts registered for all
/// transformations. Their code may be unloaded next.
pub fn unregister_all() {
    TEST_MODULE.store(false, Ordering::Relaxed);
    MODULES
        .lock()
        .unwrap_or_else(|err| err.into_inner())
        .clear();
    ELEMENTS
        .lock()
        .unwrap_or_else(|err| err.into_inner())
        .clear();
    FUNCTIONS
        .lock()
        .unwrap_or_else(|err| err.into_inner())
        .clear();
    TOPLEVELS
        .lock()
        .unwrap_or_else(|err| err.into_inner())
        .clear();
}

/// Does any module have an element? Asked before a stylesheet is searched for them.
pub fn has_elements() -> bool {
    let guard = ELEMENTS.lock().unwrap_or_else(|err| err.into_inner());
    !guard.is_empty()
}

/// Did a module register this element?
pub fn knows(name: &str, uri: &str) -> bool {
    let guard = ELEMENTS.lock().unwrap_or_else(|err| err.into_inner());
    guard
        .iter()
        .any(|e| e.name == name.as_bytes() && e.uri == uri.as_bytes())
}

/// Both functions a module registered for an element.
///
/// # Safety
///
/// Both strings are NULL or NUL-terminated.
pub unsafe fn element(name: *const c_void, uri: *const c_void) -> Option<ExtElement> {
    if name.is_null() || uri.is_null() {
        return None;
    }
    // SAFETY: the contract above.
    let (name, uri) = unsafe { (c_bytes(name), c_bytes(uri)) };
    let guard = ELEMENTS.lock().unwrap_or_else(|err| err.into_inner());
    let found = guard.iter().find(|e| e.name == name && e.uri == uri)?;
    Some(found.ext)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Distinct non-null stand-ins for the C callbacks. Registration STORES them and
    // lookup returns them; nothing is ever CALLED and no pointer is ever
    // dereferenced, so distinct non-null values are enough.
    fn sp(v: usize) -> *mut c_void {
        v as *mut c_void
    }

    fn cstr(s: &str) -> std::ffi::CString {
        std::ffi::CString::new(s).expect("no NUL in a test string")
    }

    #[test]
    fn module_registration_guards_and_duplicates() {
        let _alone = crate::apply::tests::lock();
        // SAFETY: the URIs are valid NUL-terminated C strings; the callbacks are
        // stand-in addresses that are only stored and returned, never called.
        unsafe {
            let init_a = sp(0x1000);
            let init_b = sp(0x2000);
            let shut_a = sp(0x3000);
            // NULL URI / NULL initFunc → -1 (extensions.c:1295-1296).
            assert_eq!(
                register_module(
                    core::ptr::null(),
                    init_a,
                    shut_a,
                    core::ptr::null_mut(),
                    core::ptr::null_mut()
                ),
                -1
            );
            assert_eq!(
                register_module(
                    cstr("urn:extreg-nullinit").as_ptr() as *const c_void,
                    core::ptr::null_mut(),
                    shut_a,
                    core::ptr::null_mut(),
                    core::ptr::null_mut()
                ),
                -1
            );

            let uri = cstr("urn:extreg-mod");
            let uri_ptr = uri.as_ptr() as *const c_void;
            // A new module answers 0.
            assert_eq!(
                register_module(
                    uri_ptr,
                    init_a,
                    shut_a,
                    core::ptr::null_mut(),
                    core::ptr::null_mut()
                ),
                0
            );
            // The SAME init/shutdown re-registration answers 0 (:1307-1309).
            assert_eq!(
                register_module(
                    uri_ptr,
                    init_a,
                    shut_a,
                    core::ptr::null_mut(),
                    core::ptr::null_mut()
                ),
                0
            );
            // A DIFFERENT init answers -1 (:1310-1311).
            assert_eq!(
                register_module(
                    uri_ptr,
                    init_b,
                    shut_a,
                    core::ptr::null_mut(),
                    core::ptr::null_mut()
                ),
                -1
            );
        }
    }

    #[test]
    fn element_registration_guards_and_lookup() {
        let _alone = crate::apply::tests::lock();
        // SAFETY: the name/URI strings are valid NUL-terminated C strings; the
        // callbacks are stand-in addresses that are only stored and returned.
        unsafe {
            let transform_w = sp(0x4000);
            let name = cstr("wrap");
            let uri = cstr("urn:extreg-elem");
            let name_ptr = name.as_ptr() as *const c_void;
            let uri_ptr = uri.as_ptr() as *const c_void;
            // NULL name / URI / transform → -1 (extensions.c:1669-1670).
            assert_eq!(
                register_element(
                    core::ptr::null(),
                    uri_ptr,
                    core::ptr::null_mut(),
                    transform_w
                ),
                -1
            );
            assert_eq!(
                register_element(
                    name_ptr,
                    core::ptr::null(),
                    core::ptr::null_mut(),
                    transform_w
                ),
                -1
            );
            assert_eq!(
                register_element(
                    name_ptr,
                    uri_ptr,
                    core::ptr::null_mut(),
                    core::ptr::null_mut()
                ),
                -1
            );
            // A valid registration answers 0 and the lookup returns the transform.
            assert_eq!(
                register_element(name_ptr, uri_ptr, core::ptr::null_mut(), transform_w),
                0
            );
            assert_eq!(lookup_element(name_ptr, uri_ptr), transform_w);
            // An unregistered (name, URI) and any NULL answer NULL (:1740-1741).
            assert_eq!(
                lookup_element(cstr("nope").as_ptr() as *const c_void, uri_ptr),
                core::ptr::null_mut()
            );
            assert_eq!(
                lookup_element(core::ptr::null(), uri_ptr),
                core::ptr::null_mut()
            );
            assert_eq!(
                lookup_element(name_ptr, core::ptr::null()),
                core::ptr::null_mut()
            );
        }
    }

    /// The function registry answers the C's guards, the OVERWRITE re-registration
    /// (`xmlHashUpdateEntry2`, extensions.c:1436) and the remove-then-miss answers
    /// (`unregister 0 -1`, extensions.c:1492-1505 + hash.c:1140).
    #[test]
    fn function_registration_guards_overwrite_and_removal() {
        let _alone = crate::apply::tests::lock();
        // SAFETY: the name/URI strings are valid NUL-terminated C strings; the
        // callbacks are stand-in addresses that are only stored and returned.
        unsafe {
            let fn_a = sp(0x9000);
            let fn_b = sp(0xA000);
            let name = cstr("fadd");
            let uri = cstr("urn:extreg-fn");
            let name_ptr = name.as_ptr() as *const c_void;
            let uri_ptr = uri.as_ptr() as *const c_void;
            // NULL name / URI / function → -1 (extensions.c:1425-1426).
            assert_eq!(register_function(core::ptr::null(), uri_ptr, fn_a), -1);
            assert_eq!(register_function(name_ptr, core::ptr::null(), fn_a), -1);
            assert_eq!(
                register_function(name_ptr, uri_ptr, core::ptr::null_mut()),
                -1
            );
            // A new registration answers 0 and the lookup returns the callback.
            assert_eq!(register_function(name_ptr, uri_ptr, fn_a), 0);
            assert_eq!(lookup_function(name_ptr, uri_ptr), fn_a);
            // The SAME key re-registers with a DIFFERENT callback: OVERWRITE (:1436).
            assert_eq!(register_function(name_ptr, uri_ptr, fn_b), 0);
            assert_eq!(lookup_function(name_ptr, uri_ptr), fn_b);
            // An unregistered (name, URI) and any NULL answer NULL (:1458-1459).
            assert_eq!(
                lookup_function(cstr("fnope").as_ptr() as *const c_void, uri_ptr),
                core::ptr::null_mut()
            );
            assert_eq!(
                lookup_function(name_ptr, cstr("urn:other").as_ptr() as *const c_void),
                core::ptr::null_mut()
            );
            assert_eq!(
                lookup_function(core::ptr::null(), uri_ptr),
                core::ptr::null_mut()
            );
            assert_eq!(
                lookup_function(name_ptr, core::ptr::null()),
                core::ptr::null_mut()
            );
            // Removal answers 0 once, then -1 for the miss (:1496-1497, hash.c:1140).
            assert_eq!(unregister_function(name_ptr, uri_ptr), 0);
            assert_eq!(unregister_function(name_ptr, uri_ptr), -1);
            assert_eq!(unregister_function(core::ptr::null(), uri_ptr), -1);
            assert_eq!(unregister_function(name_ptr, core::ptr::null()), -1);
            // The removed entry is gone from the lookup.
            assert_eq!(lookup_function(name_ptr, uri_ptr), core::ptr::null_mut());
        }
    }

    /// The top-level registry (`xsltTopLevelsHash`, extensions.c:1862-1947) answers
    /// the C's guards, the OVERWRITE re-registration (:1876) and the remove-then-miss
    /// answers. `func:function` is the one name libexslt puts here.
    #[test]
    fn toplevel_registration_guards_overwrite_and_removal() {
        let _alone = crate::apply::tests::lock();
        // SAFETY: the name/URI strings are valid NUL-terminated C strings; the
        // callback is a stand-in address that is only stored and returned.
        unsafe {
            let fn_a = sp(0xC000);
            let fn_b = sp(0xD000);
            let name = cstr("function");
            let uri = cstr("urn:extreg-toplevel");
            let name_ptr = name.as_ptr() as *const c_void;
            let uri_ptr = uri.as_ptr() as *const c_void;
            // NULL name / URI / function → -1 (extensions.c:1866-1867).
            assert_eq!(register_toplevel(core::ptr::null(), uri_ptr, fn_a), -1);
            assert_eq!(register_toplevel(name_ptr, core::ptr::null(), fn_a), -1);
            assert_eq!(
                register_toplevel(name_ptr, uri_ptr, core::ptr::null_mut()),
                -1
            );
            // A new registration answers 0 and the lookup returns the callback.
            assert_eq!(register_toplevel(name_ptr, uri_ptr, fn_a), 0);
            assert_eq!(lookup_toplevel(name_ptr, uri_ptr), fn_a);
            // The SAME key re-registers with a DIFFERENT callback: OVERWRITE (:1876).
            assert_eq!(register_toplevel(name_ptr, uri_ptr, fn_b), 0);
            assert_eq!(lookup_toplevel(name_ptr, uri_ptr), fn_b);
            // An unregistered (name, URI) and any NULL answer NULL (:1898-1899).
            assert_eq!(
                lookup_toplevel(cstr("nope").as_ptr() as *const c_void, uri_ptr),
                core::ptr::null_mut()
            );
            assert_eq!(
                lookup_toplevel(name_ptr, core::ptr::null()),
                core::ptr::null_mut()
            );
            // Removal answers 0 once, then -1 for the miss.
            assert_eq!(unregister_toplevel(name_ptr, uri_ptr), 0);
            assert_eq!(unregister_toplevel(name_ptr, uri_ptr), -1);
            assert_eq!(unregister_toplevel(core::ptr::null(), uri_ptr), -1);
            // The removed entry is gone from the lookup.
            assert_eq!(lookup_toplevel(name_ptr, uri_ptr), core::ptr::null_mut());
        }
    }

    /// The ctx-local table (`xsltRegisterExtFunction`, extensions.c:622-643)
    /// answers the C's guards, the ADD-not-OVERWRITE duplicate rule
    /// (hash.c:581/587 — unlike the module registry's OVERWRITE), the
    /// per-context isolation and the free road's removal. The context pointers
    /// are stand-in keys, never dereferenced.
    #[test]
    fn context_function_registration_guards_duplicates_and_removal() {
        let _alone = crate::apply::tests::lock();
        // SAFETY: the name/URI strings are valid NUL-terminated C strings; the
        // callbacks are stand-in addresses that are only stored and returned.
        unsafe {
            let fn_a = sp(0xB000);
            let fn_b = sp(0xC000);
            let ctxt = 0xDEAD0001usize as *mut c_void;
            let other = 0xDEAD0002usize as *mut c_void;
            let name = cstr("cfadd");
            let uri = cstr("urn:ctxfn");
            let name_ptr = name.as_ptr() as *const c_void;
            let uri_ptr = uri.as_ptr() as *const c_void;
            // NULL ctxt / name / URI / function → -1 (extensions.c:626-628).
            assert_eq!(
                register_context_function(core::ptr::null_mut(), name_ptr, uri_ptr, fn_a),
                -1
            );
            assert_eq!(
                register_context_function(ctxt, core::ptr::null(), uri_ptr, fn_a),
                -1
            );
            assert_eq!(
                register_context_function(ctxt, name_ptr, core::ptr::null(), fn_a),
                -1
            );
            assert_eq!(
                register_context_function(ctxt, name_ptr, uri_ptr, core::ptr::null_mut()),
                -1
            );
            // A new registration answers 0 and the lookup returns the callback.
            assert_eq!(register_context_function(ctxt, name_ptr, uri_ptr, fn_a), 0);
            assert_eq!(
                lookup_context_function(ctxt as usize, name.as_bytes(), uri.as_bytes()),
                Some(fn_a)
            );
            // A DUPLICATE (name, URI) in the SAME context answers -1 and keeps
            // the OLD callback (hash.c:581/587 — AddEntry2 refuses duplicates).
            assert_eq!(register_context_function(ctxt, name_ptr, uri_ptr, fn_b), -1);
            assert_eq!(
                lookup_context_function(ctxt as usize, name.as_bytes(), uri.as_bytes()),
                Some(fn_a)
            );
            // Another context's table is independent (the C key is the context).
            assert_eq!(register_context_function(other, name_ptr, uri_ptr, fn_b), 0);
            assert_eq!(
                lookup_context_function(other as usize, name.as_bytes(), uri.as_bytes()),
                Some(fn_b)
            );
            // A MISS, a wrong URI and an unknown context answer None.
            assert_eq!(
                lookup_context_function(ctxt as usize, b"cfnope", uri.as_bytes()),
                None
            );
            assert_eq!(
                lookup_context_function(ctxt as usize, name.as_bytes(), b"urn:other"),
                None
            );
            assert_eq!(
                lookup_context_function(0xDEAD0003, name.as_bytes(), uri.as_bytes()),
                None
            );
            // The free road drops the whole table; NULL and unknown keys are silent.
            drop_context_exts(ctxt);
            assert_eq!(
                lookup_context_function(ctxt as usize, name.as_bytes(), uri.as_bytes()),
                None
            );
            drop_context_exts(core::ptr::null_mut());
            drop_context_exts(other);
            assert_eq!(
                lookup_context_function(other as usize, name.as_bytes(), uri.as_bytes()),
                None
            );
        }
    }

    /// The ctx-local element table (`xsltRegisterExtElement`, extensions.c:655-668)
    /// answers the C's guards, the ADD-not-OVERWRITE duplicate rule
    /// (hash.c:581/587 — unlike the module registry's OVERWRITE), the per-context
    /// isolation, and the free road's removal of BOTH tables. The context pointers
    /// are stand-in keys, never dereferenced.
    #[test]
    fn context_element_registration_guards_duplicates_and_removal() {
        let _alone = crate::apply::tests::lock();
        // SAFETY: the name/URI strings are valid NUL-terminated C strings; the
        // callbacks are stand-in addresses that are only stored and returned.
        unsafe {
            let cb_a = sp(0xE000);
            let cb_b = sp(0xF000);
            let ctxt = 0xBEEF0001usize as *mut c_void;
            let other = 0xBEEF0002usize as *mut c_void;
            let name = cstr("xel_wrap");
            let uri = cstr("urn:ctxelem");
            let name_ptr = name.as_ptr() as *const c_void;
            let uri_ptr = uri.as_ptr() as *const c_void;
            // NULL ctxt / name / URI / function → -1 (extensions.c:659-661).
            assert_eq!(
                register_context_element(core::ptr::null_mut(), name_ptr, uri_ptr, cb_a),
                -1
            );
            assert_eq!(
                register_context_element(ctxt, core::ptr::null(), uri_ptr, cb_a),
                -1
            );
            assert_eq!(
                register_context_element(ctxt, name_ptr, core::ptr::null(), cb_a),
                -1
            );
            assert_eq!(
                register_context_element(ctxt, name_ptr, uri_ptr, core::ptr::null_mut()),
                -1
            );
            // A new registration answers 0 and the lookup returns the callback.
            assert_eq!(register_context_element(ctxt, name_ptr, uri_ptr, cb_a), 0);
            assert_eq!(
                lookup_context_element(ctxt as usize, name.as_bytes(), uri.as_bytes()),
                Some(cb_a)
            );
            // A DUPLICATE (name, URI) in the SAME context answers -1 and keeps
            // the OLD callback (hash.c:581/587 — AddEntry2 refuses duplicates).
            assert_eq!(register_context_element(ctxt, name_ptr, uri_ptr, cb_b), -1);
            assert_eq!(
                lookup_context_element(ctxt as usize, name.as_bytes(), uri.as_bytes()),
                Some(cb_a)
            );
            // Another context's table is independent (the C key is the context).
            assert_eq!(register_context_element(other, name_ptr, uri_ptr, cb_b), 0);
            assert_eq!(
                lookup_context_element(other as usize, name.as_bytes(), uri.as_bytes()),
                Some(cb_b)
            );
            // A MISS, a wrong URI and an unknown context answer None.
            assert_eq!(
                lookup_context_element(ctxt as usize, b"xelnope", uri.as_bytes()),
                None
            );
            assert_eq!(
                lookup_context_element(ctxt as usize, name.as_bytes(), b"urn:other"),
                None
            );
            assert_eq!(
                lookup_context_element(0xBEEF0003, name.as_bytes(), uri.as_bytes()),
                None
            );
            // The free road drops BOTH tables (xsltFreeCtxtExts, extensions.c:677-684);
            // a later context at the SAME address starts empty.
            register_context_function(ctxt, name_ptr, uri_ptr, cb_a);
            drop_context_exts(ctxt);
            assert_eq!(
                lookup_context_element(ctxt as usize, name.as_bytes(), uri.as_bytes()),
                None
            );
            assert_eq!(
                lookup_context_function(ctxt as usize, name.as_bytes(), uri.as_bytes()),
                None
            );
            drop_context_exts(core::ptr::null_mut());
            drop_context_exts(other);
            assert_eq!(
                lookup_context_element(other as usize, name.as_bytes(), uri.as_bytes()),
                None
            );
        }
    }
}
