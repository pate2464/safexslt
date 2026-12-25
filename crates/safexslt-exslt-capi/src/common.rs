//! The EXSLT common module — the port of libexslt's `common.c`: `node-set`,
//! `object-type` and the `exsl:document` element, registered into our
//! libxslt.dll by [`crate::exsltCommonRegister`] (common.c:112-124).
//!
//! WHERE THE CALLBACKS RUN. Our libxslt.dll's engine answers these three names
//! from its OWN EXSLT table, so a transform through it never consults the
//! registry — the entries below are the drop-in's contract, not its road. The
//! registered callbacks run wherever a libxslt that DOES dispatch them meets
//! this library: the unit-test process (its loader picks the real libxslt.dll
//! from PATH, so the callbacks run inside libxml2's own XPath engine) and any
//! host that pairs our `exslt.dll` with the real `libxslt.dll`. The ports are
//! therefore real ports of common.c:17-103, not stubs.
//!
//! WHAT IS IMPORTED AND WHY. The registration entry points and the module's own
//! helpers are libxslt's exported functions; the value-stack `valuePop`/
//! `valuePush` (xpath.c:2824-2886) are exported too, but their names are not
//! importable here (the gate's import check allows only `xml*`/`html*` and
//! `xslt*` names), so their bodies are ported field for field. The element's
//! two callbacks are libxslt's OWN `xsltDocumentComp`/`xsltDocumentElem` —
//! common.c:122-123 passes those pointers, so this crate imports them and
//! hands them through untouched.
//!
//! The imports link through raw-dylib against `libxslt.dll`/`libxml2.dll` on
//! Windows and through `-lxslt`/`-lxml2` elsewhere, so [`register_common`]
//! registers on every platform.

use core::ffi::{c_char, c_int, c_void};

// The layout mirrors and constants the callbacks read and write.
use crate::layout::{
    XPATH_BOOLEAN, XPATH_INVALID_ARITY, XPATH_INVALID_TYPE, XPATH_MAX_STACK_DEPTH,
    XPATH_MEMORY_ERROR, XPATH_NODESET, XPATH_NUMBER, XPATH_STRING, XPATH_USERS, XPATH_XSLT_TREE,
    XSLT_STATE_STOPPED, XmlXPathObject, XmlXPathParserContext, XsltTransformContext,
};

// ---------------------------------------------------------------------------
// The libxslt imports (our libxslt.dll, raw-dylib on Windows).
// ---------------------------------------------------------------------------
#[cfg_attr(windows, link(name = "libxslt", kind = "raw-dylib"))]
#[cfg_attr(not(windows), link(name = "xslt"))]
unsafe extern "C" {
    /// `xsltRegisterExtModuleFunction` (extensions.h:125-129): register an
    /// XPath function callback under (name, URI).
    pub(super) fn xsltRegisterExtModuleFunction(
        name: *const c_char,
        uri: *const c_char,
        function: Option<unsafe extern "C" fn(*mut XmlXPathParserContext, c_int)>,
    ) -> c_int;

    /// `xsltRegisterExtModuleElement` (extensions.h:157-162): register an
    /// element's precomp + transform callbacks under (name, URI). The precomp
    /// takes the element's transform function as its third argument
    /// (xsltPreComputeFunction, extensions.h:141-144).
    pub(super) fn xsltRegisterExtModuleElement(
        name: *const c_char,
        uri: *const c_char,
        precomp: Option<
            unsafe extern "C" fn(
                *mut c_void,
                *mut c_void,
                Option<unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void, *mut c_void)>,
            ) -> *mut c_void,
        >,
        transform: Option<unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void, *mut c_void)>,
    ) -> c_int;

    /// `xsltCreateRVT` (xsltInternals.h:1910-1911): a new result tree
    /// fragment for the transform context (variables.c:65-74 — NULL context
    /// answers NULL).
    pub(super) fn xsltCreateRVT(ctxt: *mut c_void) -> *mut c_void;

    /// `xsltRegisterLocalRVT` (xsltInternals.h:1915-1917): the fragment lives
    /// as long as the transform context.
    pub(super) fn xsltRegisterLocalRVT(ctxt: *mut c_void, rvt: *mut c_void) -> c_int;

    /// `xsltFunctionNodeSet` (extra.c:129-148): libxslt's OWN node-set road —
    /// flips an XSLT_TREE value to a node-set in place; common.c:24 calls it.
    pub(super) fn xsltFunctionNodeSet(ctxt: *mut XmlXPathParserContext, nargs: c_int);

    /// `xsltXPathGetTransformContext` (extensions.c:1405-1410): the transform
    /// context behind an XPath parser context (NULL when it has none).
    pub(super) fn xsltXPathGetTransformContext(ctxt: *mut XmlXPathParserContext) -> *mut c_void;

    /// `xsltTransformError` (xsltutils.h:167-172): the transform's error road.
    /// Variadic; document text goes out as an argument, never as the format.
    pub(super) fn xsltTransformError(
        ctxt: *mut c_void,
        style: *mut c_void,
        node: *mut c_void,
        msg: *const c_char,
        ...
    );

    /// `xsltDocumentComp` (preproc.h:27-30) and `xsltDocumentElem`
    /// (transform.h:91): libxslt's OWN `exsl:document` element callbacks.
    /// common.c:122-123 passes THESE pointers; the declared signatures are the
    /// C's shapes with every pointer opaque — this crate never calls them,
    /// libxslt does, through its own view.
    pub(super) fn xsltDocumentComp(
        style: *mut c_void,
        inst: *mut c_void,
        function: Option<unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void, *mut c_void)>,
    ) -> *mut c_void;
    pub(super) fn xsltDocumentElem(
        ctxt: *mut c_void,
        node: *mut c_void,
        inst: *mut c_void,
        comp: *mut c_void,
    );

    /// `xsltGenericError` / `xsltGenericErrorContext` (xsltutils.h:143-145):
    /// XMLPUBVAR DATA symbols — the handler pointer and its context. The
    /// handler is variadic (xmlerror.h:847-849): text that comes from a
    /// document goes out as the argument of a `"%s"` format, never as the format.
    pub(super) static xsltGenericError: unsafe extern "C" fn(*mut c_void, *const c_char, ...);
    pub(super) static xsltGenericErrorContext: *mut c_void;
}

// ---------------------------------------------------------------------------
// The libxml2 imports (the host's libxml2 — the data-exchange surface).
// ---------------------------------------------------------------------------
#[cfg_attr(windows, link(name = "libxml2", kind = "raw-dylib"))]
#[cfg_attr(not(windows), link(name = "xml2"))]
unsafe extern "C" {
    /// `xmlXPathPopString` (xpath.c:2952-2967): pop the top value and cast it
    /// to a fresh string (the caller frees it).
    pub(super) fn xmlXPathPopString(ctxt: *mut XmlXPathParserContext) -> *mut c_char;

    /// `xmlNewDocText` (tree.h): a text node in the fragment's doc.
    pub(super) fn xmlNewDocText(doc: *mut c_void, content: *const c_char) -> *mut c_void;

    /// `xmlAddChild` (tree.h): append a child node.
    pub(super) fn xmlAddChild(parent: *mut c_void, child: *mut c_void) -> *mut c_void;

    /// `xmlXPathNewNodeSet` (xpath.h): a one-node node-set object.
    pub(super) fn xmlXPathNewNodeSet(node: *mut c_void) -> *mut XmlXPathObject;

    /// `xmlXPathNewCString` (xpath.h): a string object from a C string.
    pub(super) fn xmlXPathNewCString(val: *const c_char) -> *mut XmlXPathObject;

    /// `xmlXPathFreeObject` (xpath.c:5452-5480): free a value object.
    pub(super) fn xmlXPathFreeObject(obj: *mut XmlXPathObject);

    /// `xmlXPatherror` (xpathInternals.h:351-355): the raise behind the
    /// `xmlXPathSetError` macro. libxml2 2.11.9 IGNORES its file/line arguments
    /// (xpath.c:768-771, ATTRIBUTE_UNUSED) and routes through `xmlXPathErr`.
    pub(super) fn xmlXPatherror(
        ctxt: *mut XmlXPathParserContext,
        file: *const c_char,
        line: c_int,
        no: c_int,
    );

    // Free + realloc — XMLPUBVAR DATA symbols (the pointers `xmlMemSetup`
    // reassigns), declared `static` like `safexslt-capi`'s copies.
    pub(super) static xmlFree: unsafe extern "C" fn(*mut c_void);
    pub(super) static xmlRealloc: unsafe extern "C" fn(*mut c_void, usize) -> *mut c_void;
}

// ---------------------------------------------------------------------------
// The value stack — the ported `valuePop`/`valuePush` (xpath.c:2824-2886).
// ---------------------------------------------------------------------------

/// `valuePop` (xpath.c:2824-2839): pop the top value object off the stack.
///
/// The C function is exported but its NAME is not importable here (the gate's
/// import check allows only `xml*`/`html*` and `xslt*` names), so the body is
/// ported: the same field reads and writes, the same answers — NULL on an empty
/// stack, the popped object with its slot cleared otherwise.
///
/// # Safety
///
/// `ctxt` must be NULL or a live parser context whose `valueTab` holds
/// `valueNr` objects.
pub(super) unsafe fn value_pop(ctxt: *mut XmlXPathParserContext) -> *mut XmlXPathObject {
    // SAFETY: the caller's contract — `ctxt` is NULL or a live context whose
    // `valueTab` holds `valueNr` objects; the reads and writes below are the
    // C's own field operations (xpath.c:2828-2838).
    unsafe {
        if ctxt.is_null() || (*ctxt).valueNr <= 0 {
            return core::ptr::null_mut();
        }
        (*ctxt).valueNr -= 1;
        if (*ctxt).valueNr > 0 {
            (*ctxt).value = *(*ctxt).valueTab.add((*ctxt).valueNr as usize - 1);
        } else {
            (*ctxt).value = core::ptr::null_mut();
        }
        let ret = *(*ctxt).valueTab.add((*ctxt).valueNr as usize);
        *(*ctxt).valueTab.add((*ctxt).valueNr as usize) = core::ptr::null_mut();
        ret
    }
}

/// `valuePush` (xpath.c:2852-2886): push a value object; a NULL value records
/// a memory error, a full stack doubles through `xmlRealloc`.
///
/// Same name story as [`value_pop`]: ported, not imported. The two memory-error
/// arms (stack depth limit, realloc failure) skip the C's `xmlXPathPErrMemory`
/// print — it is static in xpath.c and not exported — but still record the
/// error code; both arms are unreachable from these callbacks (one argument in,
/// one result out — the stack never grows past its first slots).
///
/// # Safety
///
/// `ctxt` must be NULL or a live parser context; `value` must be NULL or a live
/// object this function takes ownership of.
pub(super) unsafe fn value_push(
    ctxt: *mut XmlXPathParserContext,
    value: *mut XmlXPathObject,
) -> c_int {
    // SAFETY: the caller's contract — `ctxt` is NULL or a live context, `value`
    // is NULL or a live object this function takes ownership of; the field
    // operations are the C's own (xpath.c:2855-2885).
    unsafe {
        if ctxt.is_null() {
            return -1;
        }
        if value.is_null() {
            (*ctxt).error = XPATH_MEMORY_ERROR;
            return -1;
        }
        if (*ctxt).valueNr >= (*ctxt).valueMax {
            if (*ctxt).valueMax >= XPATH_MAX_STACK_DEPTH {
                (*ctxt).error = XPATH_MEMORY_ERROR;
                xmlXPathFreeObject(value);
                return -1;
            }
            let tmp = xmlRealloc(
                (*ctxt).valueTab.cast::<c_void>(),
                2 * (*ctxt).valueMax as usize * core::mem::size_of::<*mut XmlXPathObject>(),
            );
            if tmp.is_null() {
                (*ctxt).error = XPATH_MEMORY_ERROR;
                xmlXPathFreeObject(value);
                return -1;
            }
            (*ctxt).valueMax *= 2;
            (*ctxt).valueTab = tmp.cast::<*mut XmlXPathObject>();
        }
        *(*ctxt).valueTab.add((*ctxt).valueNr as usize) = value;
        (*ctxt).value = value;
        let nr = (*ctxt).valueNr;
        (*ctxt).valueNr += 1;
        nr
    }
}

// ---------------------------------------------------------------------------
// The two function callbacks (common.c:17-103).
// ---------------------------------------------------------------------------

/// The `xmlXPathSetError` macro (xpathInternals.h:41-43): print through
/// libxml2's own road, then record the code. The file/line are the C's call
/// site (common.c:20 / common.c:69) for shape only — libxml2 2.11.9's
/// `xmlXPatherror` ignores them (xpath.c:768-771).
///
/// # Safety
///
/// `ctxt` must be NULL or a live parser context.
pub(super) unsafe fn set_error(
    ctxt: *mut XmlXPathParserContext,
    err: c_int,
    file: &str,
    line: c_int,
) {
    // SAFETY: the caller's contract — `ctxt` is NULL or a live context; the
    // raise and the field write are the macro's own two steps
    // (xpathInternals.h:41-43).
    unsafe {
        xmlXPatherror(ctxt, file.as_ptr().cast::<c_char>(), line, err);
        if !ctxt.is_null() {
            (*ctxt).error = err;
        }
    }
}

/// The `xmlXPathStackIsNodeSet` macro (xpathInternals.h:207-210): the top of
/// the stack is a node-set or a result tree.
///
/// # Safety
///
/// `ctxt` must be a live parser context.
pub(super) unsafe fn stack_is_node_set(ctxt: *mut XmlXPathParserContext) -> bool {
    // SAFETY: the caller's contract — `ctxt` is a live context; the reads are
    // the macro's own (xpathInternals.h:207-210).
    unsafe {
        let value = (*ctxt).value;
        !value.is_null() && ((*value).type_ == XPATH_NODESET || (*value).type_ == XPATH_XSLT_TREE)
    }
}

/// The transform context's `inst` node (xsltInternals.h:1680-) — the node
/// `xsltTransformError` prints the message against.
///
/// # Safety
///
/// `tctxt` must be a live transform context (the C's NULL case crashes the same
/// way — common.c:40 reads `tctxt->inst` before any check).
unsafe fn inst_of(tctxt: *mut c_void) -> *mut c_void {
    // SAFETY: the caller's contract — `tctxt` is a live transform context; the
    // read is the field at its pinned offset (xsltInternals.h).
    unsafe {
        (*tctxt.cast::<XsltTransformContext>())
            .inst
            .cast::<c_void>()
    }
}

/// `tctxt->state = XSLT_STATE_STOPPED` (common.c:42 / common.c:55): the walk
/// must stop.
///
/// # Safety
///
/// `tctxt` must be a live transform context (same NULL story as [`inst_of`]).
unsafe fn stop_transform(tctxt: *mut c_void) {
    // SAFETY: the caller's contract — `tctxt` is a live transform context; the
    // write is the field at its pinned offset (xsltInternals.h).
    unsafe {
        (*tctxt.cast::<XsltTransformContext>()).state = XSLT_STATE_STOPPED;
    }
}

/// `exsltNodeSetFunction` (common.c:17-62): `exsl:node-set()`.
///
/// A node-set or result-tree argument is answered by libxslt's OWN
/// `xsltFunctionNodeSet` (extra.c:129-148) — common.c:23-26 calls it and pushes
/// NOTHING: the value stays on the stack, its type flipped in place. Anything
/// else is the SPEC EXSLT string road (common.c:32-36, "turn a string into a
/// text node"): a new LOCAL result tree fragment, the string as a text node in
/// it, and a one-node node-set pushed back.
///
/// # Safety
///
/// `ctxt` must be a live parser context (the engine's own, or a test's); the
/// string road needs a transform context behind it, exactly as common.c does.
unsafe extern "C" fn exslt_node_set_function(ctxt: *mut XmlXPathParserContext, nargs: c_int) {
    // SAFETY: the caller's contract — `ctxt` is the engine's live parser
    // context (or a test's); every call below is the C's own step in the same
    // order (common.c:18-61), and the string road's transform context comes
    // from the context itself, exactly as common.c:28 does.
    unsafe {
        if nargs != 1 {
            set_error(ctxt, XPATH_INVALID_ARITY, "common.c", 20);
            return;
        }
        if stack_is_node_set(ctxt) {
            xsltFunctionNodeSet(ctxt, nargs);
            return;
        }
        let tctxt = xsltXPathGetTransformContext(ctxt);
        let fragment = xsltCreateRVT(tctxt);
        if fragment.is_null() {
            xsltTransformError(
                tctxt,
                core::ptr::null_mut(),
                inst_of(tctxt),
                c"exsltNodeSetFunction: Failed to create a tree fragment.\n".as_ptr(),
            );
            stop_transform(tctxt);
            return;
        }
        xsltRegisterLocalRVT(tctxt, fragment);

        let strval = xmlXPathPopString(ctxt);
        let txt = xmlNewDocText(fragment, strval);
        xmlAddChild(fragment, txt);
        let obj = xmlXPathNewNodeSet(txt);
        if obj.is_null() {
            xsltTransformError(
                tctxt,
                core::ptr::null_mut(),
                inst_of(tctxt),
                c"exsltNodeSetFunction: Failed to create a node set object.\n".as_ptr(),
            );
            stop_transform(tctxt);
        }
        if !strval.is_null() {
            xmlFree(strval.cast::<c_void>());
        }
        value_push(ctxt, obj);
    }
}

/// `exsltObjectTypeFunction` (common.c:64-103): `exsl:object-type()` — the
/// argument's XPath type as a string.
///
/// # Safety
///
/// `ctxt` must be a live parser context holding one argument value.
unsafe extern "C" fn exslt_object_type_function(ctxt: *mut XmlXPathParserContext, nargs: c_int) {
    // SAFETY: the caller's contract — `ctxt` is the engine's live parser
    // context (or a test's) holding one argument; the pop, the type switch and
    // the push are the C's own steps in the same order (common.c:68-102).
    unsafe {
        if nargs != 1 {
            set_error(ctxt, XPATH_INVALID_ARITY, "common.c", 69);
            return;
        }
        let obj = value_pop(ctxt);
        let ret = match (*obj).type_ {
            XPATH_STRING => xmlXPathNewCString(c"string".as_ptr()),
            XPATH_NUMBER => xmlXPathNewCString(c"number".as_ptr()),
            XPATH_BOOLEAN => xmlXPathNewCString(c"boolean".as_ptr()),
            XPATH_NODESET => xmlXPathNewCString(c"node-set".as_ptr()),
            XPATH_XSLT_TREE => xmlXPathNewCString(c"RTF".as_ptr()),
            XPATH_USERS => xmlXPathNewCString(c"external".as_ptr()),
            _ => {
                xsltGenericError(
                    xsltGenericErrorContext,
                    c"object-type() invalid arg\n".as_ptr(),
                );
                (*ctxt).error = XPATH_INVALID_TYPE;
                xmlXPathFreeObject(obj);
                return;
            }
        };
        xmlXPathFreeObject(obj);
        value_push(ctxt, ret);
    }
}

// ---------------------------------------------------------------------------
// The registration (common.c:112-124).
// ---------------------------------------------------------------------------

/// The three registrations `exsltCommonRegister` (common.c:112-124) makes:
/// `node-set` and `object-type` as XPath functions and `document` as an
/// element, all under EXSLT_COMMON_NAMESPACE (exslt.h:30). The element's two
/// callbacks are libxslt's OWN `xsltDocumentComp`/`xsltDocumentElem` —
/// common.c:122-123 passes those pointers, so they are imported and handed
/// through untouched.
pub(super) fn register_common() {
    // SAFETY: the name/URI are static NUL-terminated strings this crate owns;
    // the callbacks are code addresses — our own two functions and libxslt's
    // own two — stored by the registry, never called through this view.
    unsafe {
        xsltRegisterExtModuleFunction(
            c"node-set".as_ptr(),
            c"http://exslt.org/common".as_ptr(),
            Some(exslt_node_set_function),
        );
        xsltRegisterExtModuleFunction(
            c"object-type".as_ptr(),
            c"http://exslt.org/common".as_ptr(),
            Some(exslt_object_type_function),
        );
        xsltRegisterExtModuleElement(
            c"document".as_ptr(),
            c"http://exslt.org/common".as_ptr(),
            Some(xsltDocumentComp),
            Some(xsltDocumentElem),
        );
    }
}

// ---------------------------------------------------------------------------
// The tests. Every one is Windows-only: the test imports keep the Windows
// raw-dylib form and the test process loads the REAL libxslt.dll from PATH (the
// gate puts third_party/capi/bin there), so the registered callbacks run inside
// libxml2's own XPath engine — the drop-in's real road.
// ---------------------------------------------------------------------------

#[cfg(all(test, windows))]
#[link(name = "libxslt", kind = "raw-dylib")]
unsafe extern "C" {
    pub(super) fn xsltInitGlobals();
    // The registry reads the registration tests pin (extensions.h:130-132,
    // 167-170) — test-only, so they live here, not in the production imports.
    pub(super) fn xsltExtModuleFunctionLookup(
        name: *const c_char,
        uri: *const c_char,
    ) -> *mut c_void;
    pub(super) fn xsltExtModuleElementLookup(
        name: *const c_char,
        uri: *const c_char,
    ) -> *mut c_void;
    pub(super) fn xsltParseStylesheetFile(filename: *const c_char) -> *mut c_void;
    pub(super) fn xsltApplyStylesheet(
        style: *mut c_void,
        doc: *mut c_void,
        params: *mut *const c_char,
    ) -> *mut c_void;
    // The transform that takes an output base URI (transform.h:43-47): the
    // `output` argument becomes the transform's outputFile, the base a nested
    // document element's href resolves against — the document-element end-to-end
    // test uses it to land the written file in a known folder.
    pub(super) fn xsltApplyStylesheetUser(
        style: *mut c_void,
        doc: *mut c_void,
        params: *mut *const c_char,
        output: *const c_char,
        profile: *mut c_void,
        user_ctxt: *mut c_void,
    ) -> *mut c_void;
    pub(super) fn xsltSaveResultToString(
        txt: *mut *mut c_void,
        len: *mut c_int,
        result: *mut c_void,
        style: *mut c_void,
    ) -> c_int;
    pub(super) fn xsltFreeStylesheet(style: *mut c_void);
}

#[cfg(all(test, windows))]
#[link(name = "libxml2", kind = "raw-dylib")]
unsafe extern "C" {
    // The allocator the hermetic contexts build with (XMLPUBVAR DATA symbol) —
    // test-only, so it lives here, not in the production imports.
    pub(super) static xmlMalloc: unsafe extern "C" fn(usize) -> *mut c_void;
    pub(super) fn xmlNewDoc(version: *const c_char) -> *mut c_void;
    pub(super) fn xmlNewNode(doc: *mut c_void, name: *const c_char) -> *mut c_void;
    pub(super) fn xmlDocSetRootElement(doc: *mut c_void, node: *mut c_void) -> *mut c_void;
    pub(super) fn xmlFreeDoc(doc: *mut c_void);
    pub(super) fn xmlXPathNewFloat(val: f64) -> *mut XmlXPathObject;
    pub(super) fn xmlXPathNewBoolean(val: c_int) -> *mut XmlXPathObject;
    pub(super) fn xmlXPathNewString(val: *const c_char) -> *mut XmlXPathObject;
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use crate::layout::XPATH_EXPRESSION_OK;
    use core::ffi::CStr;

    /// The full `_xmlXPathParserContext` size (xpath.h:387-404): the hermetic
    /// contexts allocate it in full so every field a libxml2 road reads sits
    /// inside the block, even though the [`XmlXPathParserContext`] view stops
    /// at `valueTab`.
    const PARSER_CONTEXT_SIZE: usize = 88;

    /// A zero-filled parser context with a one-slot value stack — the shape the
    /// host's own exchange builds and libxml2's `xmlXPathNewParserContext`
    /// leaves (xpath.c:6240-6264). `one` is parked on the stack when present.
    ///
    /// # Safety
    ///
    /// The caller owns the block and frees it through [`free_ctxt`].
    #[cfg(windows)]
    unsafe fn hermetic_ctxt(one: Option<*mut XmlXPathObject>) -> *mut XmlXPathParserContext {
        // SAFETY: the caller's contract — this test helper owns the block it
        // allocates and frees through [`free_ctxt`]; the writes are the field
        // setup `xmlXPathNewParserContext` leaves (xpath.c:6240-6264).
        unsafe {
            let ctxt = xmlMalloc(PARSER_CONTEXT_SIZE).cast::<XmlXPathParserContext>();
            core::ptr::write_bytes(ctxt.cast::<u8>(), 0, PARSER_CONTEXT_SIZE);
            let tab = xmlMalloc(core::mem::size_of::<*mut XmlXPathObject>())
                .cast::<*mut XmlXPathObject>();
            core::ptr::write_bytes(
                tab.cast::<u8>(),
                0,
                core::mem::size_of::<*mut XmlXPathObject>(),
            );
            (*ctxt).valueTab = tab;
            (*ctxt).valueMax = 1;
            if let Some(obj) = one {
                *tab = obj;
                (*ctxt).valueNr = 1;
                (*ctxt).value = obj;
            }
            ctxt
        }
    }

    /// Frees a hermetic context's stack and block (the objects on it are freed
    /// by the caller first).
    ///
    /// # Safety
    ///
    /// `ctxt` must be a hermetic block from [`hermetic_ctxt`].
    #[cfg(windows)]
    unsafe fn free_ctxt(ctxt: *mut XmlXPathParserContext) {
        // SAFETY: the caller's contract — `ctxt` is a hermetic block from
        // [`hermetic_ctxt`]; the frees release the stack and the block.
        unsafe {
            xmlFree((*ctxt).valueTab.cast::<c_void>());
            xmlFree(ctxt.cast::<c_void>());
        }
    }

    #[cfg(windows)]
    #[test]
    fn exslt_common_register_fills_the_module_registry() {
        // Serializes against the other registry-touching tests (see the lock).
        let _guard = crate::exslt_reg_lock();
        unsafe {
            register_common();
            assert!(
                !xsltExtModuleFunctionLookup(
                    c"node-set".as_ptr(),
                    c"http://exslt.org/common".as_ptr()
                )
                .is_null()
            );
            assert!(
                !xsltExtModuleFunctionLookup(
                    c"object-type".as_ptr(),
                    c"http://exslt.org/common".as_ptr()
                )
                .is_null()
            );
            let elem = xsltExtModuleElementLookup(
                c"document".as_ptr(),
                c"http://exslt.org/common".as_ptr(),
            );
            assert!(!elem.is_null());
            // The element's transform is libxslt's OWN function — the pointer
            // common.c:123 passes, not one of ours. Compare the registered
            // address with the imported function's address.
            let elem_fn: unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void, *mut c_void) =
                xsltDocumentElem;
            assert_eq!(elem as usize, elem_fn as usize);
        }
    }

    #[cfg(windows)]
    #[test]
    fn object_type_answers_the_value_types() {
        // Serializes against the other tests that enter libxml2/libxslt: their
        // lazy global init races a concurrent stylesheet parse.
        let _guard = crate::exslt_reg_lock();
        unsafe {
            // string, number, boolean, node-set — objects the host's own
            // constructors build; the callback frees each popped argument.
            let cases: [(*mut XmlXPathObject, &str); 4] = [
                (xmlXPathNewString(c"s".as_ptr()), "string"),
                (xmlXPathNewFloat(1.5), "number"),
                (xmlXPathNewBoolean(1), "boolean"),
                (xmlXPathNewNodeSet(core::ptr::null_mut()), "node-set"),
            ];
            for (obj, expected) in cases {
                let ctxt = hermetic_ctxt(Some(obj));
                exslt_object_type_function(ctxt, 1);
                assert_eq!((*ctxt).error, XPATH_EXPRESSION_OK);
                let ret = (*ctxt).value;
                assert_eq!(CStr::from_ptr((*ret).stringval).to_str().unwrap(), expected);
                xmlXPathFreeObject(ret);
                free_ctxt(ctxt);
            }
            // RTF: a hand-built object — libxml2's free road handles the
            // zero-filled XSLT_TREE shape (nodesetval NULL, boolval 0).
            let rtf = xmlMalloc(core::mem::size_of::<XmlXPathObject>()).cast::<XmlXPathObject>();
            core::ptr::write_bytes(rtf.cast::<u8>(), 0, core::mem::size_of::<XmlXPathObject>());
            (*rtf).type_ = XPATH_XSLT_TREE;
            let ctxt = hermetic_ctxt(Some(rtf));
            exslt_object_type_function(ctxt, 1);
            assert_eq!((*ctxt).error, XPATH_EXPRESSION_OK);
            assert_eq!(
                CStr::from_ptr((*(*ctxt).value).stringval).to_str().unwrap(),
                "RTF"
            );
            xmlXPathFreeObject((*ctxt).value);
            free_ctxt(ctxt);
        }
    }

    #[cfg(windows)]
    #[test]
    fn object_type_raises_on_an_invalid_argument_type() {
        // Serializes against the other tests that enter libxml2/libxslt.
        let _guard = crate::exslt_reg_lock();
        unsafe {
            let bogus = xmlMalloc(core::mem::size_of::<XmlXPathObject>()).cast::<XmlXPathObject>();
            core::ptr::write_bytes(
                bogus.cast::<u8>(),
                0,
                core::mem::size_of::<XmlXPathObject>(),
            );
            (*bogus).type_ = 99; // no XPath type carries this; the C's default arm fires
            let ctxt = hermetic_ctxt(Some(bogus));
            exslt_object_type_function(ctxt, 1);
            // The default arm prints through the generic error, records the
            // type error and frees the argument — nothing is pushed back.
            assert_eq!((*ctxt).error, XPATH_INVALID_TYPE);
            assert_eq!((*ctxt).valueNr, 0);
            free_ctxt(ctxt);
        }
    }

    #[cfg(windows)]
    #[test]
    fn the_two_functions_raise_on_a_wrong_argument_count() {
        // Serializes against the other tests that enter libxml2/libxslt.
        let _guard = crate::exslt_reg_lock();
        unsafe {
            let ctxt = hermetic_ctxt(None);
            exslt_node_set_function(ctxt, 2);
            assert_eq!((*ctxt).error, XPATH_INVALID_ARITY);
            assert_eq!((*ctxt).valueNr, 0);
            free_ctxt(ctxt);

            let ctxt = hermetic_ctxt(None);
            exslt_object_type_function(ctxt, 0);
            assert_eq!((*ctxt).error, XPATH_INVALID_ARITY);
            assert_eq!((*ctxt).valueNr, 0);
            free_ctxt(ctxt);
        }
    }

    /// The stylesheet the end-to-end test transforms — one whose output
    /// the real xsltproc answered.
    #[cfg(windows)]
    const STYLE_XSL: &str = "<?xml version=\"1.0\"?>\n\
<xsl:stylesheet version=\"1.0\" xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\" xmlns:ex=\"http://exslt.org/common\">\n\
  <xsl:output method=\"xml\"/>\n\
  <xsl:template match=\"/\">\n\
    <out>\n\
      <xsl:variable name=\"rtf\"><q>1</q><q>2</q></xsl:variable>\n\
      <a><xsl:value-of select=\"count(ex:node-set($rtf)/q)\"/></a>\n\
      <b><xsl:value-of select=\"ex:node-set('hello')\"/></b>\n\
      <c><xsl:value-of select=\"ex:object-type('s')\"/></c>\n\
      <d><xsl:value-of select=\"ex:object-type(93.7)\"/></d>\n\
      <e><xsl:value-of select=\"ex:object-type(true())\"/></e>\n\
      <f><xsl:value-of select=\"ex:object-type(/*)\"/></f>\n\
      <g><xsl:value-of select=\"ex:object-type($rtf)\"/></g>\n\
    </out>\n\
  </xsl:template>\n\
</xsl:stylesheet>\n";

    /// The real xsltproc's stdout bytes for [`STYLE_XSL`] over `<r/>` (recorded 2026-12-22) —
    /// the answer both engines owe.
    #[cfg(windows)]
    const EXPECTED: &[u8] = b"<?xml version=\"1.0\"?>\n\
<out xmlns:ex=\"http://exslt.org/common\"><a>2</a><b>hello</b><c>string</c><d>number</d><e>boolean</e><f>node-set</f><g>RTF</g></out>\n";

    #[cfg(windows)]
    #[test]
    fn the_common_module_transforms_end_to_end() {
        // Serializes against the other registry-touching tests (see the lock).
        let _guard = crate::exslt_reg_lock();
        unsafe {
            xsltInitGlobals();
            register_common();

            // The stylesheet path must carry FORWARD slashes: libxslt resolves
            // hrefs as URIs, and a backslash path fails to load (the same
            // hazard the corpus soak hit). The URI is a CString: a Rust String's
            // buffer is NOT NUL-terminated, and libxslt reads it as a C string,
            // running past the end into heap garbage without one.
            let path = std::env::temp_dir()
                .join(format!("safexslt-exslt-common-{}.xsl", std::process::id()));
            std::fs::write(&path, STYLE_XSL).unwrap();
            let uri = std::ffi::CString::new(path.to_str().unwrap().replace('\\', "/")).unwrap();
            let style = xsltParseStylesheetFile(uri.as_ptr().cast::<c_char>());
            assert!(!style.is_null(), "the stylesheet did not parse");

            let doc = xmlNewDoc(c"1.0".as_ptr());
            let root = xmlNewNode(core::ptr::null_mut(), c"r".as_ptr());
            xmlDocSetRootElement(doc, root);

            let res = xsltApplyStylesheet(style, doc, core::ptr::null_mut());
            assert!(!res.is_null(), "the transform produced no result");
            let mut txt: *mut c_void = core::ptr::null_mut();
            let mut len: c_int = 0;
            xsltSaveResultToString(&mut txt, &mut len, res, style);
            assert!(len > 0, "the result serialized to nothing");
            let got = std::slice::from_raw_parts(txt.cast::<u8>(), len as usize);
            assert_eq!(got, EXPECTED);

            xmlFree(txt);
            xmlFreeDoc(res);
            xmlFreeDoc(doc);
            xsltFreeStylesheet(style);
            std::fs::remove_file(&path).ok();
        }
    }

    /// The stylesheet the document-element end-to-end test transforms — our probes (the real
    /// xsltproc answered on it). Two things make `ex:document` the registered extension element
    /// instead of a literal result element: the common namespace, and the
    /// `extension-element-prefixes` declaration naming it — without that declaration libxslt copies
    /// the element into the result and writes no file (probe-confirmed, 2026-12-23).
    #[cfg(windows)]
    const STYLE_DOC: &str = "<?xml version=\"1.0\"?>\n\
<xsl:stylesheet version=\"1.0\" xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\"\n\
    xmlns:ex=\"http://exslt.org/common\"\n\
    extension-element-prefixes=\"ex\">\n\
  <xsl:template match=\"/\">\n\
    <o><ex:document href=\"out.xml\">written</ex:document></o>\n\
  </xsl:template>\n\
</xsl:stylesheet>\n";

    /// The bytes the real xsltproc wrote to `out.xml` for [`STYLE_DOC`] (recorded 2026-12-23) —
    /// the file the common module's `document` element owes when only that module is registered.
    #[cfg(windows)]
    const EXPECTED_DOC: &[u8] = b"<?xml version=\"1.0\"?>\nwritten\n";

    /// The `exsl:document` element works end to end when a program registers ONLY
    /// the common module: the element is consumed (the result is `<o/>`), and its
    /// content is written to the href'd file. This is the common module's
    /// document element end to end, deferred from its first port.
    #[cfg(windows)]
    #[test]
    fn the_document_element_transforms_end_to_end() {
        // Serializes against the other registry-touching tests (see the lock).
        let _guard = crate::exslt_reg_lock();
        unsafe {
            xsltInitGlobals();
            // ONLY the common module is registered — the document element must
            // work from it alone.
            register_common();

            let work =
                std::env::temp_dir().join(format!("safexslt-exslt-doc-{}", std::process::id()));
            std::fs::create_dir_all(&work).unwrap();
            // The stylesheet path must carry FORWARD slashes: libxslt resolves
            // hrefs as URIs. The URI is a CString: a Rust String's buffer is NOT
            // NUL-terminated, and libxslt reads it as a C string.
            let style_path = work.join("style.xsl");
            std::fs::write(&style_path, STYLE_DOC).unwrap();
            let uri =
                std::ffi::CString::new(style_path.to_str().unwrap().replace('\\', "/")).unwrap();
            let style = xsltParseStylesheetFile(uri.as_ptr().cast::<c_char>());
            assert!(!style.is_null(), "the stylesheet did not parse");

            let doc = xmlNewDoc(c"1.0".as_ptr());
            let root = xmlNewNode(core::ptr::null_mut(), c"r".as_ptr());
            xmlDocSetRootElement(doc, root);

            // The output base is the work folder as a file URI, with a trailing
            // slash so the relative href resolves INTO it (not beside it): the
            // transform's outputFile becomes that base, so ex:document's
            // href="out.xml" lands in work.
            let base = format!("file:///{}", work.to_str().unwrap().replace('\\', "/"));
            let base_c = std::ffi::CString::new(base + "/").unwrap();
            let res = xsltApplyStylesheetUser(
                style,
                doc,
                core::ptr::null_mut(),
                base_c.as_ptr(),
                core::ptr::null_mut(),
                core::ptr::null_mut(),
            );
            assert!(!res.is_null(), "the transform produced no result");

            let out_path = work.join("out.xml");
            let got = std::fs::read(&out_path);
            assert!(
                got.is_ok(),
                "ex:document did not write out.xml: {:?}",
                got.err()
            );
            assert_eq!(got.unwrap(), EXPECTED_DOC);

            xmlFreeDoc(res);
            xmlFreeDoc(doc);
            xsltFreeStylesheet(style);
            std::fs::remove_dir_all(&work).ok();
        }
    }
}
