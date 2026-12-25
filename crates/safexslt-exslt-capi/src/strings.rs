//! The EXSLT strings module — the port of libexslt's `strings.c`: the eight
//! XPath functions (`tokenize`, `split`, `encode-uri`, `decode-uri`, `padding`,
//! `align`, `concat`, `replace`) under EXSLT_STRINGS_NAMESPACE, registered into
//! our libxslt.dll by [`crate::exsltStrRegister`] (strings.c:820-846) and five
//! of them into one XPath context by [`crate::exsltStrXpathCtxtRegister`]
//! (strings.c:853-884 — the three that need a transform context stay out).
//!
//! WHERE THE CALLBACKS RUN. Our libxslt.dll's engine answers these names from
//! its OWN EXSLT table, so a transform through it never consults the registry —
//! the entries below are the drop-in's contract, not its road. The registered
//! callbacks run wherever a libxslt that DOES dispatch them meets this library:
//! the unit-test process (its loader picks the real libxslt.dll from PATH, so
//! the callbacks run inside libxml2's own XPath engine) and any host that pairs
//! our `exslt.dll` with the real `libxslt.dll`. The ports are therefore real
//! ports of strings.c, not stubs.
//!
//! WHAT IS IMPORTED AND WHY. The string/UTF-8/buffer helpers, the value-stack
//! pops and the node constructors are libxml2 exports; the registration and the
//! result-tree-fragment helpers are libxslt's; the gate's import check allows
//! their `xml*`/`xslt*` names, so they are imported. The macros (`xmlXPathCheckError`,
//! `xmlXPathSetArityError`, `xmlXPathReturnString`, `xmlXPathReturnEmptyString`,
//! `xmlXPathNodeSetIsEmpty`) are NOT functions — their bodies are ported. The
//! three callbacks that build result tree fragments mutate the popped string IN
//! PLACE (write a NUL, build the token, restore the byte) exactly as the C does,
//! because `xmlNewDocRawNode` copies its content up to that NUL.
//!
//! The imports link through raw-dylib against `libxslt.dll`/`libxml2.dll` on
//! Windows and through `-lxslt`/`-lxml2` elsewhere, so [`register_str`] and
//! [`register_str_xpath_ctxt`] work on every platform.

use core::ffi::{c_char, c_int, c_void};

// The layout mirrors and constants the callbacks read and write, plus the
// value-stack, error and RVT helpers the common module already ports.
use crate::common::{
    set_error, stack_is_node_set, value_pop, value_push, xmlAddChild, xmlFree, xmlXPathFreeObject,
    xmlXPathNewCString, xmlXPathNewNodeSet, xmlXPathPopString, xsltCreateRVT, xsltGenericError,
    xsltGenericErrorContext, xsltRegisterExtModuleFunction, xsltRegisterLocalRVT,
    xsltTransformError, xsltXPathGetTransformContext,
};
use crate::layout::{
    XPATH_EXPRESSION_OK, XPATH_INVALID_ARITY, XPATH_INVALID_TYPE, XPATH_MEMORY_ERROR, XmlNodeSet,
    XmlXPathObject, XmlXPathParserContext,
};

// ---------------------------------------------------------------------------
// The libxml2 imports (the host's libxml2 — the data-exchange surface). The
// names the gate allows: `xml*`, and none of the banned XPath-eval / parse /
// serialize roads.
// ---------------------------------------------------------------------------
#[cfg_attr(windows, link(name = "libxml2", kind = "raw-dylib"))]
#[cfg_attr(not(windows), link(name = "xml2"))]
unsafe extern "C" {
    /// `xmlStrdup` (xmlstring.h:41): a fresh copy of a NUL-terminated string.
    pub(super) fn xmlStrdup(cur: *const c_char) -> *mut c_char;

    /// `xmlStrlen` (xmlstring.h:85): the byte length of a C string.
    pub(super) fn xmlStrlen(str: *const c_char) -> c_int;

    /// `xmlStrcmp` (xmlstring.h:64): byte comparison of two C strings.
    pub(super) fn xmlStrcmp(str1: *const c_char, str2: *const c_char) -> c_int;

    /// `xmlStrEqual` (xmlstring.h:78): equality, NULL-safe.
    pub(super) fn xmlStrEqual(str1: *const c_char, str2: *const c_char) -> c_int;

    /// `xmlStrcat` (xmlstring.h:87): append `add` to `cur` in place, returns `cur`.
    pub(super) fn xmlStrcat(cur: *mut c_char, add: *const c_char) -> *mut c_char;

    /// `xmlStrncasecmp` (xmlstring.h:74): case-insensitive compare of `len` bytes.
    pub(super) fn xmlStrncasecmp(str1: *const c_char, str2: *const c_char, len: c_int) -> c_int;

    /// `xmlStrncmp` (xmlstring.h:67): compare `len` bytes, stops at a NUL.
    pub(super) fn xmlStrncmp(str1: *const c_char, str2: *const c_char, len: c_int) -> c_int;

    /// `xmlUTF8Strsize` (xmlstring.h:114): bytes of the first `chars` UTF-8
    /// characters (never negative; lenient over invalid bytes).
    pub(super) fn xmlUTF8Strsize(utf: *const c_char, chars: c_int) -> c_int;

    /// `xmlUTF8Strlen` (xmlstring.h:130): the character count, -1 for NULL or
    /// invalid UTF-8.
    pub(super) fn xmlUTF8Strlen(utf: *const c_char) -> c_int;

    /// `xmlUTF8Charcmp` (xmlstring.h:134): 0 when the first UTF-8 characters
    /// of the two strings are equal.
    pub(super) fn xmlUTF8Charcmp(utf1: *const c_char, utf2: *const c_char) -> c_int;

    /// `xmlUTF8Strndup` (xmlstring.h:117): a copy of the first `chars` UTF-8
    /// characters, NUL-terminated.
    pub(super) fn xmlUTF8Strndup(utf: *const c_char, chars: c_int) -> *mut c_char;

    /// `xmlCheckUTF8` (xmlstring.h:112): 1 when the string is valid UTF-8.
    pub(super) fn xmlCheckUTF8(utf: *const u8) -> c_int;

    /// `xmlURIEscapeStr` (uri.h:74): percent-escape `str`, keeping `list` raw.
    pub(super) fn xmlURIEscapeStr(str: *const c_char, list: *const c_char) -> *mut c_char;

    /// `xmlURIUnescapeString` (uri.h:77): percent-unescape; `len` 0 = whole
    /// string, `target` NULL = allocate (the caller frees).
    pub(super) fn xmlURIUnescapeString(
        str: *const c_char,
        len: c_int,
        target: *mut c_char,
    ) -> *mut c_char;

    /// `xmlXPathPopBoolean` (xpathInternals.h:104): pop the top value and cast
    /// it to a boolean.
    pub(super) fn xmlXPathPopBoolean(ctxt: *mut XmlXPathParserContext) -> c_int;

    /// `xmlXPathPopNumber` (xpathInternals.h:106): pop the top value and cast
    /// it to a number.
    pub(super) fn xmlXPathPopNumber(ctxt: *mut XmlXPathParserContext) -> f64;

    /// `xmlXPathPopNodeSet` (xpathInternals.h:110): pop the top value and cast
    /// it to a node-set (the caller frees it).
    pub(super) fn xmlXPathPopNodeSet(ctxt: *mut XmlXPathParserContext) -> *mut c_void;

    /// `xmlXPathWrapString` (xpathInternals.h:492): wrap a string in a value
    /// object — the object TAKES OWNERSHIP of the string, no copy.
    pub(super) fn xmlXPathWrapString(val: *mut c_char) -> *mut XmlXPathObject;

    /// `xmlXPathCastNodeToString` (xpath.h:498): a node's string value (the
    /// caller frees it).
    pub(super) fn xmlXPathCastNodeToString(node: *mut c_void) -> *mut c_char;

    /// `xmlXPathFreeNodeSet` (xpath.h:464): free a node-set.
    pub(super) fn xmlXPathFreeNodeSet(ns: *mut c_void);

    /// `xmlXPathNodeSetAddUnique` (xpathInternals.h:506): add a node unless
    /// it is already in the set.
    pub(super) fn xmlXPathNodeSetAddUnique(cur: *mut c_void, val: *mut c_void) -> c_int;

    /// `xmlNewDocRawNode` (tree.h:905): a node in `doc`'s tree with `content`
    /// COPIED up to its NUL — the in-place NUL trick of tokenize/split rides it.
    pub(super) fn xmlNewDocRawNode(
        doc: *mut c_void,
        ns: *mut c_void,
        name: *const c_char,
        content: *const c_char,
    ) -> *mut c_void;

    /// `xmlNewTextLen` (tree.h:869): a text node whose content is the first
    /// `len` bytes of `content`, copied.
    pub(super) fn xmlNewTextLen(content: *const c_char, len: c_int) -> *mut c_void;

    /// `xmlBufferCreate` / `xmlBufferCreateSize` (tree.h:704-706): a buffer.
    pub(super) fn xmlBufferCreate() -> *mut c_void;
    pub(super) fn xmlBufferCreateSize(size: usize) -> *mut c_void;

    /// `xmlBufferSetAllocationScheme` (tree.h): the growth scheme;
    /// `XML_BUFFER_ALLOC_DOUBLEIT` (tree.h:75) is 1.
    pub(super) fn xmlBufferSetAllocationScheme(buf: *mut c_void, scheme: c_int);

    /// `xmlBufferAdd` (tree.h): append `size` bytes (`-1` = up to the NUL);
    /// 0 on success.
    pub(super) fn xmlBufferAdd(buf: *mut c_void, content: *const c_void, size: c_int) -> c_int;

    /// `xmlBufferCat` (tree.c:7739): append a NUL-terminated string.
    pub(super) fn xmlBufferCat(buf: *mut c_void, str: *const c_void) -> c_int;

    /// `xmlBufferContent` (tree.c:7458) / `xmlBufferLength` (tree.c): the
    /// buffer's content pointer and its used length.
    pub(super) fn xmlBufferContent(buf: *mut c_void) -> *mut c_void;
    pub(super) fn xmlBufferLength(buf: *mut c_void) -> c_int;

    /// `xmlBufferDetach` (tree.c:7218): STEAL the content pointer (the buffer
    /// is reset; the caller owns the returned block).
    pub(super) fn xmlBufferDetach(buf: *mut c_void) -> *mut c_char;

    /// `xmlBufferFree` (tree.h:714): free a buffer (NOT its detached content).
    pub(super) fn xmlBufferFree(buf: *mut c_void);

    /// `xmlXPathRegisterNs` (xpathInternals.h:424): bind a prefix to a URI in
    /// one XPath context.
    pub(super) fn xmlXPathRegisterNs(
        ctxt: *mut c_void,
        prefix: *const c_char,
        ns_uri: *const c_char,
    ) -> c_int;

    /// `xmlXPathRegisterFuncNS` (xpathInternals.h:438): register an XPath
    /// function callback under (name, URI) in one XPath context.
    pub(super) fn xmlXPathRegisterFuncNS(
        ctxt: *mut c_void,
        name: *const c_char,
        ns_uri: *const c_char,
        function: Option<unsafe extern "C" fn(*mut XmlXPathParserContext, c_int)>,
    ) -> c_int;
}

// ---------------------------------------------------------------------------
// The ported macros and the shared callback shape.
// ---------------------------------------------------------------------------

/// `xmlXPathCheckError` (xpathInternals.h:81): an error was raised.
///
/// # Safety
///
/// `ctxt` must be a live parser context.
unsafe fn check_error(ctxt: *mut XmlXPathParserContext) -> bool {
    // SAFETY: the caller's contract — `ctxt` is a live context; the read is the
    // macro's own field check (xpathInternals.h:81).
    unsafe { (*ctxt).error != XPATH_EXPRESSION_OK }
}

/// `xmlXPathSetArityError` (xpathInternals.h:51) — `xmlXPathSetError`
/// (xpathInternals.h:41): print through libxml2's road, record the arity error.
/// `line` is the C's call site for shape only; libxml2 2.11.9 ignores the
/// file/line arguments (xpath.c:768-771).
///
/// # Safety
///
/// `ctxt` must be a live parser context.
unsafe fn arity_error(ctxt: *mut XmlXPathParserContext, line: c_int) {
    // SAFETY: the caller's contract — `ctxt` is a live context; [`set_error`] is
    // the macro's own two steps (common.rs).
    unsafe { set_error(ctxt, XPATH_INVALID_ARITY, "strings.c", line) }
}

/// `xmlXPathReturnString` (xpathInternals.h:157): push a string onto the
/// stack — `valuePush(ctxt, xmlXPathWrapString(str))`. The object TAKES
/// OWNERSHIP of `val`; nothing is freed here.
///
/// # Safety
///
/// `ctxt` must be a live parser context; `val` must be a live string this
/// function hands to the value object.
unsafe fn return_string(ctxt: *mut XmlXPathParserContext, val: *mut c_char) {
    // SAFETY: the caller's contract — `ctxt` is a live context, `val` is a live
    // string this function hands over; the wrap and the push are the macro's
    // own two steps.
    unsafe {
        value_push(ctxt, xmlXPathWrapString(val));
    }
}

/// `xmlXPathReturnEmptyString` (xpathInternals.h:166): push an empty string
/// onto the stack — `valuePush(ctxt, xmlXPathNewCString(""))`.
///
/// # Safety
///
/// `ctxt` must be a live parser context.
unsafe fn return_empty_string(ctxt: *mut XmlXPathParserContext) {
    // SAFETY: the caller's contract — `ctxt` is a live context; the constructor
    // and the push are the macro's own two steps.
    unsafe {
        value_push(ctxt, xmlXPathNewCString(c"".as_ptr()));
    }
}

/// `xmlXPathNodeSetIsEmpty` (xpath.h:453): the set is NULL, empty, or has no
/// node table.
///
/// # Safety
///
/// `ns` must be NULL or a live node-set.
unsafe fn node_set_is_empty(ns: *mut c_void) -> bool {
    // SAFETY: the caller's contract — `ns` is NULL or a live node-set; the
    // three reads are the macro's own (xpath.h:453-454).
    unsafe {
        if ns.is_null() {
            return true;
        }
        let set = ns.cast::<XmlNodeSet>();
        (*set).nodeNr == 0 || (*set).nodeTab.is_null()
    }
}

/// `XML_BUFFER_ALLOC_DOUBLEIT` (tree.h:75): the buffer doubles on growth.
const BUFFER_DOUBLEIT: c_int = 1;

// ---------------------------------------------------------------------------
// tokenize (strings.c:25-119) — UTF-8-character splitting into an RVT.
// ---------------------------------------------------------------------------

/// `exsltStrTokenizeFunction` (strings.c:25-119): `str:tokenize(text,
/// delimiters?)` — split `text` at every UTF-8 character of `delimiters`
/// (default `"\t\r\n "`), one `<token>` element per non-empty token, in a
/// result tree fragment. The popped string is mutated IN PLACE (a NUL written
/// at the cut, the token built, the byte restored) exactly as the C does,
/// because `xmlNewDocRawNode` copies its content up to that NUL.
///
/// # Safety
///
/// `ctxt` must be a live parser context holding one or two string arguments.
unsafe extern "C" fn exslt_str_tokenize_function(ctxt: *mut XmlXPathParserContext, nargs: c_int) {
    // SAFETY: the caller's contract — `ctxt` is the engine's live parser
    // context (or a test's); every step is the C's own in the same order
    // (strings.c:36-118). The in-place writes stay inside the popped string's
    // allocation (`xmlXPathPopString` allocates len+1 bytes; the last write is
    // at the NUL terminator, saving and restoring its 0).
    unsafe {
        if !(1..=2).contains(&nargs) {
            arity_error(ctxt, 37);
            return;
        }

        let delimiters = if nargs == 2 {
            let d = xmlXPathPopString(ctxt);
            if check_error(ctxt) {
                return;
            }
            d
        } else {
            xmlStrdup(c"\t\r\n ".as_ptr().cast::<c_char>())
        };
        if delimiters.is_null() {
            return;
        }

        let str_ = xmlXPathPopString(ctxt);
        if check_error(ctxt) || str_.is_null() {
            xmlFree(delimiters.cast::<c_void>());
            return;
        }

        // Return a result tree fragment (strings.c:57-65).
        let tctxt = xsltXPathGetTransformContext(ctxt);
        if tctxt.is_null() {
            xsltTransformError(
                tctxt,
                core::ptr::null_mut(),
                core::ptr::null_mut(),
                c"exslt:tokenize : internal error tctxt == NULL\n".as_ptr(),
            );
            xmlFree(str_.cast::<c_void>());
            xmlFree(delimiters.cast::<c_void>());
            value_push(ctxt, xmlXPathNewNodeSet(core::ptr::null_mut()));
            return;
        }

        let mut ret: *mut XmlXPathObject = core::ptr::null_mut();
        let container = xsltCreateRVT(tctxt);
        if !container.is_null() {
            xsltRegisterLocalRVT(tctxt, container);
            ret = xmlXPathNewNodeSet(core::ptr::null_mut());
            if !ret.is_null() {
                let nodes = (*ret).nodesetval;
                let mut cur = str_;
                let mut token = str_;
                while *cur != 0 {
                    let clen = xmlUTF8Strsize(cur, 1);
                    if *delimiters == 0 {
                        // Empty delimiter string: every character is a token
                        // (strings.c:72-81). NUL the byte after it, build the
                        // token, restore.
                        let cut = cur.add(clen as usize);
                        let ctmp = *cut;
                        *cut = 0;
                        let node = xmlNewDocRawNode(
                            container,
                            core::ptr::null_mut(),
                            c"token".as_ptr(),
                            cur,
                        );
                        xmlAddChild(container, node);
                        xmlXPathNodeSetAddUnique(nodes, node);
                        *cut = ctmp;
                        token = cut;
                    } else {
                        let mut delimiter = delimiters;
                        while *delimiter != 0 {
                            if xmlUTF8Charcmp(cur, delimiter) == 0 {
                                if cur == token {
                                    // discard empty tokens (strings.c:85-88)
                                    token = cur.add(clen as usize);
                                    break;
                                }
                                *cur = 0; // terminate the token
                                let node = xmlNewDocRawNode(
                                    container,
                                    core::ptr::null_mut(),
                                    c"token".as_ptr(),
                                    token,
                                );
                                xmlAddChild(container, node);
                                xmlXPathNodeSetAddUnique(nodes, node);
                                *cur = *delimiter; // restore the changed byte
                                token = cur.add(clen as usize);
                                break;
                            }
                            delimiter = delimiter.add(xmlUTF8Strsize(delimiter, 1) as usize);
                        }
                    }
                    cur = cur.add(clen as usize);
                }
                if token != cur {
                    // the trailing token (strings.c:101-106)
                    let node = xmlNewDocRawNode(
                        container,
                        core::ptr::null_mut(),
                        c"token".as_ptr(),
                        token,
                    );
                    xmlAddChild(container, node);
                    xmlXPathNodeSetAddUnique(nodes, node);
                }
            }
        }

        // fail: (strings.c:110-118)
        xmlFree(str_.cast::<c_void>());
        xmlFree(delimiters.cast::<c_void>());
        if !ret.is_null() {
            value_push(ctxt, ret);
        } else {
            value_push(ctxt, xmlXPathNewNodeSet(core::ptr::null_mut()));
        }
    }
}

// ---------------------------------------------------------------------------
// split (strings.c:129-225) — BYTE splitting into an RVT.
// ---------------------------------------------------------------------------

/// `exsltStrSplitFunction` (strings.c:129-225): `str:split(text, delimiter?)`
/// — split `text` at every occurrence of `delimiter` (default `" "`), compared
/// CASE-INSENSITIVELY byte by byte (unlike tokenize, which walks UTF-8
/// characters), one `<token>` element per non-empty token, in a result tree
/// fragment. Same in-place NUL trick as tokenize.
///
/// # Safety
///
/// `ctxt` must be a live parser context holding one or two string arguments.
unsafe extern "C" fn exslt_str_split_function(ctxt: *mut XmlXPathParserContext, nargs: c_int) {
    // SAFETY: the caller's contract — `ctxt` is the engine's live parser
    // context (or a test's); every step is the C's own in the same order
    // (strings.c:139-224). The in-place writes stay inside the popped string's
    // allocation; `delimiter_length` is >= 1 in the branch that indexes it.
    unsafe {
        if !(1..=2).contains(&nargs) {
            arity_error(ctxt, 140);
            return;
        }

        let delimiter = if nargs == 2 {
            let d = xmlXPathPopString(ctxt);
            if check_error(ctxt) {
                return;
            }
            d
        } else {
            xmlStrdup(c" ".as_ptr().cast::<c_char>())
        };
        if delimiter.is_null() {
            return;
        }
        let delimiter_length = xmlStrlen(delimiter);

        let str_ = xmlXPathPopString(ctxt);
        if check_error(ctxt) || str_.is_null() {
            xmlFree(delimiter.cast::<c_void>());
            return;
        }

        // Return a result tree fragment (strings.c:161-174). The message says
        // "tokenize" in the C too (strings.c:165) — faithful.
        let tctxt = xsltXPathGetTransformContext(ctxt);
        if tctxt.is_null() {
            xsltTransformError(
                tctxt,
                core::ptr::null_mut(),
                core::ptr::null_mut(),
                c"exslt:tokenize : internal error tctxt == NULL\n".as_ptr(),
            );
            xmlFree(str_.cast::<c_void>());
            xmlFree(delimiter.cast::<c_void>());
            value_push(ctxt, xmlXPathNewNodeSet(core::ptr::null_mut()));
            return;
        }

        let mut ret: *mut XmlXPathObject = core::ptr::null_mut();
        let container = xsltCreateRVT(tctxt);
        if !container.is_null() {
            xsltRegisterLocalRVT(tctxt, container);
            ret = xmlXPathNewNodeSet(core::ptr::null_mut());
            if !ret.is_null() {
                let nodes = (*ret).nodesetval;
                let mut cur = str_;
                let mut token = str_;
                while *cur != 0 {
                    if delimiter_length == 0 {
                        // empty delimiter: every byte but the first of a run
                        // is a token (strings.c:178-188)
                        if cur != token {
                            let tmp = *cur;
                            *cur = 0;
                            let node = xmlNewDocRawNode(
                                container,
                                core::ptr::null_mut(),
                                c"token".as_ptr(),
                                token,
                            );
                            xmlAddChild(container, node);
                            xmlXPathNodeSetAddUnique(nodes, node);
                            *cur = tmp;
                            token = token.add(1);
                        }
                    } else if xmlStrncasecmp(cur, delimiter, delimiter_length) == 0 {
                        if cur == token {
                            // discard empty tokens (strings.c:191-195). The C's
                            // `continue` falls into the for loop's `cur++`, so
                            // the whole advance (dl - 1, then 1) is done here.
                            let end = cur.add(delimiter_length as usize);
                            token = end;
                            cur = end;
                            continue;
                        }
                        *cur = 0; // terminate the token
                        let node = xmlNewDocRawNode(
                            container,
                            core::ptr::null_mut(),
                            c"token".as_ptr(),
                            token,
                        );
                        xmlAddChild(container, node);
                        xmlXPathNodeSetAddUnique(nodes, node);
                        *cur = *delimiter; // restore the changed byte
                        cur = cur.add(delimiter_length as usize - 1);
                        token = cur.add(1);
                    }
                    cur = cur.add(1);
                }
                if token != cur {
                    // the trailing token (strings.c:207-212)
                    let node = xmlNewDocRawNode(
                        container,
                        core::ptr::null_mut(),
                        c"token".as_ptr(),
                        token,
                    );
                    xmlAddChild(container, node);
                    xmlXPathNodeSetAddUnique(nodes, node);
                }
            }
        }

        // fail: (strings.c:216-224)
        xmlFree(str_.cast::<c_void>());
        xmlFree(delimiter.cast::<c_void>());
        if !ret.is_null() {
            value_push(ctxt, ret);
        } else {
            value_push(ctxt, xmlXPathNewNodeSet(core::ptr::null_mut()));
        }
    }
}

// ---------------------------------------------------------------------------
// encode-uri (strings.c:234-275) and decode-uri (strings.c:284-332).
// ---------------------------------------------------------------------------

/// The two safe-character lists `xmlURIEscapeStr` gets (strings.c:270):
/// `escape_all` keeps only the unreserved set; otherwise the reserved ones too.
const URI_SAFE_ALL: &[u8] = b"-_.!~*'()\0";
const URI_SAFE_PARTIAL: &[u8] = b"-_.!~*'();/?:@&=+$,[]\0";

/// `exsltStrEncodeUriFunction` (strings.c:234-275): `str:encode-uri(text,
/// escape_all, encoding?)` — percent-escape `text`; the optional third argument
/// must be exactly "UTF-8" or the answer is the empty string.
///
/// # Safety
///
/// `ctxt` must be a live parser context holding two or three arguments.
unsafe extern "C" fn exslt_str_encode_uri_function(ctxt: *mut XmlXPathParserContext, nargs: c_int) {
    // SAFETY: the caller's contract — `ctxt` is the engine's live parser
    // context (or a test's); every step is the C's own in the same order
    // (strings.c:239-274).
    unsafe {
        if !(2..=3).contains(&nargs) {
            arity_error(ctxt, 240);
            return;
        }

        if nargs >= 3 {
            // check for UTF-8 if encoding was explicitly given (strings.c:244-254)
            let tmp = xmlXPathPopString(ctxt);
            if xmlUTF8Strlen(tmp) != 5 || xmlStrcmp(tmp, c"UTF-8".as_ptr()) != 0 {
                return_empty_string(ctxt);
                xmlFree(tmp.cast::<c_void>());
                return;
            }
            xmlFree(tmp.cast::<c_void>());
        }

        let escape_all = xmlXPathPopBoolean(ctxt);
        let str_ = xmlXPathPopString(ctxt);
        let str_len = xmlUTF8Strlen(str_);

        if str_len <= 0 {
            if str_len < 0 {
                xsltGenericError(
                    xsltGenericErrorContext,
                    c"exsltStrEncodeUriFunction: invalid UTF-8\n".as_ptr(),
                );
            }
            return_empty_string(ctxt);
            xmlFree(str_.cast::<c_void>());
            return;
        }

        let list = if escape_all != 0 {
            URI_SAFE_ALL
        } else {
            URI_SAFE_PARTIAL
        };
        let ret = xmlURIEscapeStr(str_, list.as_ptr().cast::<c_char>());
        return_string(ctxt, ret);

        if !str_.is_null() {
            xmlFree(str_.cast::<c_void>());
        }
    }
}

/// `exsltStrDecodeUriFunction` (strings.c:284-332): `str:decode-uri(encoded,
/// encoding?)` — percent-unescape; the answer must be valid UTF-8 or the empty
/// string is returned (the C discards the whole URI, strings.c:320-321).
///
/// # Safety
///
/// `ctxt` must be a live parser context holding one or two arguments.
unsafe extern "C" fn exslt_str_decode_uri_function(ctxt: *mut XmlXPathParserContext, nargs: c_int) {
    // SAFETY: the caller's contract — `ctxt` is the engine's live parser
    // context (or a test's); every step is the C's own in the same order
    // (strings.c:289-331).
    unsafe {
        if !(1..=2).contains(&nargs) {
            arity_error(ctxt, 290);
            return;
        }

        if nargs >= 2 {
            let tmp = xmlXPathPopString(ctxt);
            if xmlUTF8Strlen(tmp) != 5 || xmlStrcmp(tmp, c"UTF-8".as_ptr()) != 0 {
                return_empty_string(ctxt);
                xmlFree(tmp.cast::<c_void>());
                return;
            }
            xmlFree(tmp.cast::<c_void>());
        }

        let str_ = xmlXPathPopString(ctxt);
        let str_len = xmlUTF8Strlen(str_);

        if str_len <= 0 {
            if str_len < 0 {
                xsltGenericError(
                    xsltGenericErrorContext,
                    c"exsltStrDecodeUriFunction: invalid UTF-8\n".as_ptr(),
                );
            }
            return_empty_string(ctxt);
            xmlFree(str_.cast::<c_void>());
            return;
        }

        let ret = xmlURIUnescapeString(str_, 0, core::ptr::null_mut());
        if xmlCheckUTF8(ret.cast::<u8>()) == 0 {
            return_empty_string(ctxt);
            xmlFree(str_.cast::<c_void>());
            xmlFree(ret.cast::<c_void>());
            return;
        }

        return_string(ctxt, ret);

        if !str_.is_null() {
            xmlFree(str_.cast::<c_void>());
        }
    }
}

// ---------------------------------------------------------------------------
// padding (strings.c:341-412).
// ---------------------------------------------------------------------------

/// `exsltStrPaddingFunction` (strings.c:341-412): `str:padding(number,
/// padding?)` — `padding` repeated until `number` CHARACTERS (default a single
/// space); NaN or a negative number gives the empty string, 100000 the cap.
/// The loop subtracts the padding's CHARACTER count and adds its BYTE count —
/// faithful to the C, correct for multi-byte padding too.
///
/// # Safety
///
/// `ctxt` must be a live parser context holding one or two arguments.
unsafe extern "C" fn exslt_str_padding_function(ctxt: *mut XmlXPathParserContext, nargs: c_int) {
    // SAFETY: the caller's contract — `ctxt` is the engine's live parser
    // context (or a test's); every step is the C's own in the same order
    // (strings.c:348-411). `str_len` is >= 1 whenever the loop runs, so the
    // loop consumes at least one per iteration.
    unsafe {
        if !(1..=2).contains(&nargs) {
            arity_error(ctxt, 349);
            return;
        }

        let mut str_: *mut c_char = core::ptr::null_mut();
        let mut str_len = 0;
        let mut str_size = 0;
        if nargs == 2 {
            str_ = xmlXPathPopString(ctxt);
            str_len = xmlUTF8Strlen(str_);
            str_size = xmlStrlen(str_);
        }

        let floatval = xmlXPathPopNumber(ctxt);

        if str_len <= 0 {
            if str_len < 0 {
                xsltGenericError(
                    xsltGenericErrorContext,
                    c"exsltStrPaddingFunction: invalid UTF-8\n".as_ptr(),
                );
                return_empty_string(ctxt);
                xmlFree(str_.cast::<c_void>());
                return;
            }
            if !str_.is_null() {
                xmlFree(str_.cast::<c_void>());
            }
            str_ = xmlStrdup(c" ".as_ptr().cast::<c_char>());
            str_len = 1;
            str_size = 1;
        }

        let mut number: c_int = if floatval.is_nan() || floatval < 0.0 {
            0
        } else if floatval >= 100000.0 {
            100000
        } else {
            // (int) floatval truncates toward zero; floatval is in [0, 100000)
            floatval as c_int
        };

        if number <= 0 {
            return_empty_string(ctxt);
            xmlFree(str_.cast::<c_void>());
            return;
        }

        let buf = xmlBufferCreateSize(number as usize);
        if buf.is_null() {
            set_error(ctxt, XPATH_MEMORY_ERROR, "strings.c", 392);
            xmlFree(str_.cast::<c_void>());
            return;
        }
        xmlBufferSetAllocationScheme(buf, BUFFER_DOUBLEIT);

        while number >= str_len {
            xmlBufferAdd(buf, str_.cast::<c_void>(), str_size);
            number -= str_len;
        }
        if number > 0 {
            str_size = xmlUTF8Strsize(str_, number);
            xmlBufferAdd(buf, str_.cast::<c_void>(), str_size);
        }

        return_string(ctxt, xmlBufferDetach(buf));
        xmlBufferFree(buf);
        if !str_.is_null() {
            xmlFree(str_.cast::<c_void>());
        }
    }
}

// ---------------------------------------------------------------------------
// align (strings.c:421-488).
// ---------------------------------------------------------------------------

/// `exsltStrAlignFunction` (strings.c:421-488): `str:align(str, padding,
/// alignment?)` — `str` inside `padding`-length room; `str` longer than the
/// room is truncated to it, `"right"`/`"center"` position it, anything else
/// (including no argument) pads on the right. Character counts, UTF-8 aware.
///
/// # Safety
///
/// `ctxt` must be a live parser context holding two or three arguments.
unsafe extern "C" fn exslt_str_align_function(ctxt: *mut XmlXPathParserContext, nargs: c_int) {
    // SAFETY: the caller's contract — `ctxt` is the engine's live parser
    // context (or a test's); every step is the C's own in the same order
    // (strings.c:426-487).
    unsafe {
        if !(2..=3).contains(&nargs) {
            arity_error(ctxt, 427);
            return;
        }

        let alignment = if nargs == 3 {
            xmlXPathPopString(ctxt)
        } else {
            core::ptr::null_mut()
        };
        let padding = xmlXPathPopString(ctxt);
        let str_ = xmlXPathPopString(ctxt);

        let str_l = xmlUTF8Strlen(str_);
        let padding_l = xmlUTF8Strlen(padding);

        if str_l < 0 || padding_l < 0 {
            xsltGenericError(
                xsltGenericErrorContext,
                c"exsltStrAlignFunction: invalid UTF-8\n".as_ptr(),
            );
            return_empty_string(ctxt);
            xmlFree(str_.cast::<c_void>());
            xmlFree(padding.cast::<c_void>());
            xmlFree(alignment.cast::<c_void>());
            return;
        }

        if str_l == padding_l {
            return_string(ctxt, str_);
            xmlFree(padding.cast::<c_void>());
            xmlFree(alignment.cast::<c_void>());
            return;
        }

        let ret = if str_l > padding_l {
            xmlUTF8Strndup(str_, padding_l)
        } else if xmlStrEqual(alignment, c"right".as_ptr()) != 0 {
            let head = xmlUTF8Strndup(padding, padding_l - str_l);
            xmlStrcat(head, str_)
        } else if xmlStrEqual(alignment, c"center".as_ptr()) != 0 {
            let left = (padding_l - str_l) / 2;
            let head = xmlUTF8Strndup(padding, left);
            let mid = xmlStrcat(head, str_);
            let right_start = xmlUTF8Strsize(padding, left + str_l);
            xmlStrcat(mid, padding.add(right_start as usize))
        } else {
            let str_s = xmlUTF8Strsize(padding, str_l);
            let head = xmlStrdup(str_);
            xmlStrcat(head, padding.add(str_s as usize))
        };

        return_string(ctxt, ret);

        xmlFree(str_.cast::<c_void>());
        xmlFree(padding.cast::<c_void>());
        xmlFree(alignment.cast::<c_void>());
    }
}

// ---------------------------------------------------------------------------
// concat (strings.c:499-544).
// ---------------------------------------------------------------------------

/// `exsltStrConcatFunction` (strings.c:499-544): `str:concat(node-set)` — the
/// concatenation of the node-set's string values; a wrong type raises, an
/// empty set gives the empty string.
///
/// # Safety
///
/// `ctxt` must be a live parser context holding one node-set (or RTF) argument.
unsafe extern "C" fn exslt_str_concat_function(ctxt: *mut XmlXPathParserContext, nargs: c_int) {
    // SAFETY: the caller's contract — `ctxt` is the engine's live parser
    // context (or a test's); every step is the C's own in the same order
    // (strings.c:505-543).
    unsafe {
        if nargs != 1 {
            arity_error(ctxt, 506);
            return;
        }

        if !stack_is_node_set(ctxt) {
            set_error(ctxt, XPATH_INVALID_TYPE, "strings.c", 511);
            return;
        }

        let obj = value_pop(ctxt);
        if node_set_is_empty((*obj).nodesetval) {
            xmlXPathFreeObject(obj);
            return_empty_string(ctxt);
            return;
        }

        let buf = xmlBufferCreate();
        if buf.is_null() {
            set_error(ctxt, XPATH_MEMORY_ERROR, "strings.c", 525);
            xmlXPathFreeObject(obj);
            return;
        }
        xmlBufferSetAllocationScheme(buf, BUFFER_DOUBLEIT);

        let set = (*obj).nodesetval.cast::<XmlNodeSet>();
        for i in 0..(*set).nodeNr as usize {
            let tmp = xmlXPathCastNodeToString(*(*set).nodeTab.add(i));
            xmlBufferCat(buf, tmp.cast::<c_void>());
            if !tmp.is_null() {
                xmlFree(tmp.cast::<c_void>());
            }
        }

        xmlXPathFreeObject(obj);

        return_string(ctxt, xmlBufferDetach(buf));
        xmlBufferFree(buf);
    }
}

// ---------------------------------------------------------------------------
// exsltStrReturnString (strings.c:554-586) and replace (strings.c:596-812).
// ---------------------------------------------------------------------------

/// `exsltStrReturnString` (strings.c:554-586): return `str[0..len]` as a
/// one-node node-set over a text node in a new local result tree fragment.
/// Answers -1 (with a memory error raised) when the fragment, the text node or
/// the object cannot be built.
///
/// # Safety
///
/// `ctxt` must be a live parser context behind a transform context; `str` must
/// be NULL or a live buffer of at least `len` bytes.
unsafe fn return_string_rvt(
    ctxt: *mut XmlXPathParserContext,
    str: *const c_char,
    len: c_int,
) -> c_int {
    // SAFETY: the caller's contract — `ctxt` is a live context, `str` a live
    // buffer; every step is the C's own in the same order (strings.c:558-585).
    // `xmlNewTextLen` copies, so the caller may free `str` afterwards.
    unsafe {
        let tctxt = xsltXPathGetTransformContext(ctxt);
        let container = xsltCreateRVT(tctxt);
        if container.is_null() {
            set_error(ctxt, XPATH_MEMORY_ERROR, "strings.c", 565);
            return -1;
        }
        xsltRegisterLocalRVT(tctxt, container);

        let text_node = xmlNewTextLen(str, len);
        if text_node.is_null() {
            set_error(ctxt, XPATH_MEMORY_ERROR, "strings.c", 572);
            return -1;
        }
        xmlAddChild(container, text_node);

        let ret = xmlXPathNewNodeSet(text_node);
        if ret.is_null() {
            set_error(ctxt, XPATH_MEMORY_ERROR, "strings.c", 579);
            return -1;
        }

        value_push(ctxt, ret);
        0
    }
}

/// `exsltStrReplaceFunction` (strings.c:596-812): `str:replace(text, search,
/// replace)` — every occurrence of each search string replaced by the matching
/// replace string; the LONGEST search wins at a position, an empty search
/// string inserts its replacement between every character (unless its
/// replacement is also empty). `search`/`replace` may be strings or node-sets;
/// a node-set replace runs out to empty strings.
///
/// # Safety
///
/// `ctxt` must be a live parser context holding three arguments behind a
/// transform context.
unsafe extern "C" fn exslt_str_replace_function(ctxt: *mut XmlXPathParserContext, nargs: c_int) {
    // SAFETY: the caller's contract — `ctxt` is the engine's live parser
    // context (or a test's); every step is the C's own in the same order
    // (strings.c:606-811). The C's single malloc block for the four arrays is
    // modelled with Vecs — the layout is unobservable, only the answers ride.
    unsafe {
        if nargs != 3 {
            arity_error(ctxt, 607);
            return;
        }

        // get replace argument (strings.c:611-619)
        let replace_is_set = stack_is_node_set(ctxt);
        let mut replace_set: *mut c_void = core::ptr::null_mut();
        let mut replace_str: *mut c_char = core::ptr::null_mut();
        if replace_is_set {
            replace_set = xmlXPathPopNodeSet(ctxt);
        } else {
            replace_str = xmlXPathPopString(ctxt);
        }
        if check_error(ctxt) {
            return; // fail_replace: nothing allocated yet
        }

        // get search argument (strings.c:621-633)
        let search_is_set = stack_is_node_set(ctxt);
        let mut search_set: *mut c_void = core::ptr::null_mut();
        let mut search_str: *mut c_char = core::ptr::null_mut();
        let mut n: c_int = 1;
        if search_is_set {
            search_set = xmlXPathPopNodeSet(ctxt);
            n = if search_set.is_null() {
                0
            } else {
                (*search_set.cast::<XmlNodeSet>()).nodeNr
            };
        } else {
            search_str = xmlXPathPopString(ctxt);
        }
        if check_error(ctxt) {
            free_replace_side(replace_is_set, replace_set, replace_str);
            return; // fail_search
        }

        // get string argument (strings.c:635-639)
        let string = xmlXPathPopString(ctxt);
        if check_error(ctxt) {
            free_search_side(search_is_set, search_set, search_str);
            free_replace_side(replace_is_set, replace_set, replace_str);
            return; // fail_string
        }

        // check for empty search node list (strings.c:641-646)
        if n <= 0 {
            return_string_rvt(ctxt, string, xmlStrlen(string));
            xmlFree(string.cast::<c_void>());
            free_search_side(search_is_set, search_set, search_str);
            free_replace_side(replace_is_set, replace_set, replace_str);
            return; // done_empty_search → fail_string → fail_search
        }

        // process arguments (strings.c:648-710): the arrays, with the C's
        // truncation-on-failure shape (OOM-only, unreachable in practice).
        let mut search: Vec<*mut c_char> = Vec::new();
        let mut replace: Vec<*mut c_char> = Vec::new();
        let mut slen: Vec<c_int> = Vec::new();
        let mut rlen: Vec<c_int> = Vec::new();
        let mut i_empty: c_int = -1;
        let mut trunc = n;
        let mut process_failed = false;

        for i in 0..n {
            let s: *mut c_char = if search_is_set {
                let node = *(*search_set.cast::<XmlNodeSet>()).nodeTab.add(i as usize);
                let s = xmlXPathCastNodeToString(node);
                if s.is_null() {
                    trunc = i;
                    process_failed = true;
                    break;
                }
                s
            } else {
                search_str
            };
            search.push(s);

            let sl = xmlStrlen(s);
            slen.push(sl);
            if i_empty < 0 && sl == 0 {
                i_empty = i;
            }

            let r: *mut c_char = if replace_is_set {
                if i < (*replace_set.cast::<XmlNodeSet>()).nodeNr {
                    let node = *(*replace_set.cast::<XmlNodeSet>()).nodeTab.add(i as usize);
                    let r = xmlXPathCastNodeToString(node);
                    if r.is_null() {
                        trunc = i + 1;
                        process_failed = true;
                        break;
                    }
                    r
                } else {
                    core::ptr::null_mut()
                }
            } else if i == 0 {
                replace_str
            } else {
                core::ptr::null_mut()
            };
            replace.push(r);

            rlen.push(if r.is_null() { 0 } else { xmlStrlen(r) });
        }

        if process_failed {
            // fail_process_args (strings.c:775-792): free what was built, then
            // the same tail as every failure road.
            if search_is_set {
                for s in search.iter().take(trunc as usize) {
                    xmlFree((*s).cast::<c_void>());
                }
            }
            if replace_is_set {
                for r in replace.iter().take(trunc as usize) {
                    if !r.is_null() {
                        xmlFree((*r).cast::<c_void>());
                    }
                }
            }
            xmlFree(string.cast::<c_void>());
            free_search_side(search_is_set, search_set, search_str);
            free_replace_side(replace_is_set, replace_set, replace_str);
            return;
        }

        if i_empty >= 0 && rlen[i_empty as usize] == 0 {
            i_empty = -1;
        }

        // replace operation (strings.c:712-771)
        let buf = xmlBufferCreate();
        if buf.is_null() {
            set_error(ctxt, XPATH_MEMORY_ERROR, "strings.c", 716);
            xmlFree(string.cast::<c_void>());
            free_search_side(search_is_set, search_set, search_str);
            free_replace_side(replace_is_set, replace_set, replace_str);
            return; // fail_buffer
        }
        xmlBufferSetAllocationScheme(buf, BUFFER_DOUBLEIT);

        let mut failed = false;
        let mut src = string;
        let mut start = string;
        while *src != 0 && !failed {
            let mut max_len: c_int = 0;
            let mut i_match: c_int = 0;
            for i in 0..n {
                let si = search[i as usize];
                let sl = slen[i as usize];
                if *src == *si && sl > max_len && xmlStrncmp(src, si, sl) == 0 {
                    i_match = i;
                    max_len = sl;
                }
            }

            if max_len == 0 {
                if i_empty >= 0 && start < src {
                    let run = (src as isize - start as isize) as c_int;
                    if xmlBufferAdd(buf, start.cast::<c_void>(), run) != 0
                        || xmlBufferAdd(
                            buf,
                            replace[i_empty as usize].cast::<c_void>(),
                            rlen[i_empty as usize],
                        ) != 0
                    {
                        set_error(ctxt, XPATH_MEMORY_ERROR, "strings.c", 741);
                        failed = true;
                        break;
                    }
                    start = src;
                }
                let clen = xmlUTF8Strsize(src, 1);
                src = src.add(clen as usize);
            } else {
                let run = (src as isize - start as isize) as c_int;
                let bad = (start < src && xmlBufferAdd(buf, start.cast::<c_void>(), run) != 0)
                    || (rlen[i_match as usize] != 0
                        && xmlBufferAdd(
                            buf,
                            replace[i_match as usize].cast::<c_void>(),
                            rlen[i_match as usize],
                        ) != 0);
                if bad {
                    set_error(ctxt, XPATH_MEMORY_ERROR, "strings.c", 755);
                    failed = true;
                    break;
                }
                src = src.add(slen[i_match as usize] as usize);
                start = src;
            }
        }
        if !failed && start < src {
            let run = (src as isize - start as isize) as c_int;
            if xmlBufferAdd(buf, start.cast::<c_void>(), run) != 0 {
                set_error(ctxt, XPATH_MEMORY_ERROR, "strings.c", 765);
                failed = true;
            }
        }

        if !failed {
            return_string_rvt(
                ctxt,
                xmlBufferContent(buf).cast::<c_char>(),
                xmlBufferLength(buf),
            );
        }

        // fail_buffer_add → fail_process_args → ... → fail_replace
        xmlBufferFree(buf);
        if search_is_set {
            for s in &search {
                xmlFree((*s).cast::<c_void>());
            }
        }
        if replace_is_set {
            for r in &replace {
                if !r.is_null() {
                    xmlFree((*r).cast::<c_void>());
                }
            }
        }
        xmlFree(string.cast::<c_void>());
        free_search_side(search_is_set, search_set, search_str);
        free_replace_side(replace_is_set, replace_set, replace_str);
    }
}

/// The fail_search arm (strings.c:804-808): free the popped replace side.
///
/// # Safety
///
/// `replace_set` must be NULL or a live node-set; `replace_str` NULL or a live
/// string.
unsafe fn free_replace_side(is_set: bool, set: *mut c_void, s: *mut c_char) {
    // SAFETY: the caller's contract — the pointers are NULL or live; the free
    // roads are libxml2's own.
    unsafe {
        if is_set {
            xmlXPathFreeNodeSet(set);
        } else if !s.is_null() {
            xmlFree(s.cast::<c_void>());
        }
    }
}

/// The fail_string arm (strings.c:798-802): free the popped search side.
///
/// # Safety
///
/// `search_set` must be NULL or a live node-set; `search_str` NULL or a live
/// string.
unsafe fn free_search_side(is_set: bool, set: *mut c_void, s: *mut c_char) {
    // SAFETY: the caller's contract — the pointers are NULL or live; the free
    // roads are libxml2's own.
    unsafe {
        if is_set {
            xmlXPathFreeNodeSet(set);
        } else if !s.is_null() {
            xmlFree(s.cast::<c_void>());
        }
    }
}

// ---------------------------------------------------------------------------
// The registration (strings.c:820-846, 853-884).
// ---------------------------------------------------------------------------

/// EXSLT_STRINGS_NAMESPACE (exslt.h:60): the URI every strings function lives
/// under.
const STRINGS_NS: &core::ffi::CStr = c"http://exslt.org/strings";

/// The eight functions in `exsltStrRegister`'s order (strings.c:822-845).
const STR_FUNCTIONS: [(
    &core::ffi::CStr,
    unsafe extern "C" fn(*mut XmlXPathParserContext, c_int),
); 8] = [
    (c"tokenize", exslt_str_tokenize_function),
    (c"split", exslt_str_split_function),
    (c"encode-uri", exslt_str_encode_uri_function),
    (c"decode-uri", exslt_str_decode_uri_function),
    (c"padding", exslt_str_padding_function),
    (c"align", exslt_str_align_function),
    (c"concat", exslt_str_concat_function),
    (c"replace", exslt_str_replace_function),
];

/// The five functions `exsltStrXpathCtxtRegister` puts in one XPath context
/// (strings.c:861-880) — the three that need a transform context (tokenize,
/// split, replace) stay out, so the module leaves them unregistered there.
const STR_CTX_FUNCTIONS: [(
    &core::ffi::CStr,
    unsafe extern "C" fn(*mut XmlXPathParserContext, c_int),
); 5] = [
    (c"encode-uri", exslt_str_encode_uri_function),
    (c"decode-uri", exslt_str_decode_uri_function),
    (c"padding", exslt_str_padding_function),
    (c"align", exslt_str_align_function),
    (c"concat", exslt_str_concat_function),
];

/// The registration `exsltStrRegister` (strings.c:820-846) makes: the eight
/// functions under EXSLT_STRINGS_NAMESPACE.
pub(super) fn register_str() {
    // SAFETY: the name and the URI are static NUL-terminated strings this crate
    // owns; the callbacks are code addresses stored by the registry, never
    // called through this view.
    unsafe {
        for (name, func) in STR_FUNCTIONS {
            xsltRegisterExtModuleFunction(name.as_ptr(), STRINGS_NS.as_ptr(), Some(func));
        }
    }
}

/// The registration `exsltStrXpathCtxtRegister` (strings.c:853-884) makes: the
/// prefix bound to EXSLT_STRINGS_NAMESPACE and the five context-safe functions
/// registered in one XPath context, for use OUTSIDE XSLT. Answers 0 when all
/// succeed, -1 when the context or prefix is missing or any registration fails.
pub(super) fn register_str_xpath_ctxt(ctxt: *mut c_void, prefix: *const c_char) -> c_int {
    {
        // SAFETY: the caller's contract — `ctxt` is NULL or a live XPath context,
        // `prefix` is NULL or a live C string; the registrations store the
        // callback pointers, never call them.
        unsafe {
            if ctxt.is_null() || prefix.is_null() {
                return -1;
            }
            if xmlXPathRegisterNs(ctxt, prefix, STRINGS_NS.as_ptr()) != 0 {
                return -1;
            }
            for (name, func) in STR_CTX_FUNCTIONS {
                if xmlXPathRegisterFuncNS(ctxt, name.as_ptr(), STRINGS_NS.as_ptr(), Some(func)) != 0
                {
                    return -1;
                }
            }
            0
        }
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(all(test, windows))]
#[link(name = "libxml2", kind = "raw-dylib")]
unsafe extern "C" {
    // A text node for the end-to-end test's input document — test-only.
    pub(super) fn xmlNewText(content: *const c_char) -> *mut c_void;
    // A real XPath context, for the per-context registration test — test-only.
    pub(super) fn xmlXPathNewContext(doc: *mut c_void) -> *mut c_void;
    pub(super) fn xmlXPathFunctionLookupNS(
        ctxt: *mut c_void,
        name: *const c_char,
        ns_uri: *const c_char,
    ) -> *mut c_void;
    pub(super) fn xmlXPathFreeContext(ctxt: *mut c_void);
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    // The document builders and the transform roads live in the common module's
    // test-only imports; the names already in scope through `super::*` (the
    // value-stack, free and RVT helpers) are not repeated here.
    use crate::common::{
        xmlDocSetRootElement, xmlFreeDoc, xmlMalloc, xmlNewDoc, xmlNewNode, xmlXPathNewString,
        xsltApplyStylesheet, xsltExtModuleFunctionLookup, xsltFreeStylesheet, xsltInitGlobals,
        xsltParseStylesheetFile, xsltSaveResultToString,
    };

    #[cfg(windows)]
    #[test]
    fn str_register_fills_the_module_registry() {
        // Serializes against the other registry-touching tests (see the lock).
        let _guard = crate::exslt_reg_lock();
        unsafe {
            register_str();
            for (name, _) in STR_FUNCTIONS {
                assert!(
                    !xsltExtModuleFunctionLookup(name.as_ptr(), STRINGS_NS.as_ptr()).is_null(),
                    "{} is not registered",
                    name.to_str().unwrap()
                );
            }
        }
    }

    /// The stylesheet the end-to-end test transforms — one whose output
    /// the real xsltproc answered.
    #[cfg(windows)]
    const STYLE_XSL: &str = "<?xml version=\"1.0\"?>\n\
<xsl:stylesheet version=\"1.0\" xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\" xmlns:s=\"http://exslt.org/strings\">\n\
  <xsl:output method=\"xml\"/>\n\
  <xsl:template match=\"/\">\n\
    <o>\n\
      <a><xsl:value-of select=\"count(s:tokenize('a,b,c', ','))\"/></a>\n\
      <b><xsl:value-of select=\"s:tokenize('a,b,c', ',')\"/></b>\n\
      <c><xsl:value-of select=\"count(s:tokenize('abc', ''))\"/></c>\n\
      <d><xsl:value-of select=\"count(s:split('a-b--c', '-'))\"/></d>\n\
      <e><xsl:value-of select=\"s:split('AbC', 'b')\"/></e>\n\
      <f><xsl:value-of select=\"s:encode-uri('a b/c?d=e', true())\"/></f>\n\
      <g><xsl:value-of select=\"s:encode-uri('a b/c?d=e', false())\"/></g>\n\
      <h><xsl:value-of select=\"s:decode-uri('a%20b%2Fc%3Fd%3De')\"/></h>\n\
      <i><xsl:value-of select=\"s:padding(7)\"/></i>\n\
      <j><xsl:value-of select=\"s:padding(7, 'ab')\"/></j>\n\
      <k><xsl:value-of select=\"s:align('x', '-----')\"/></k>\n\
      <l><xsl:value-of select=\"s:align('x', '-----', 'right')\"/></l>\n\
      <m><xsl:value-of select=\"s:align('x', '-----', 'center')\"/></m>\n\
      <n><xsl:value-of select=\"s:concat(//t)\"/></n>\n\
      <p><xsl:value-of select=\"s:replace('abcabc', 'b', 'X')\"/></p>\n\
      <q><xsl:value-of select=\"s:replace('abcabc', 'b', '')\"/></q>\n\
      <r><xsl:value-of select=\"s:replace('abab', //t, //i)\"/></r>\n\
    </o>\n\
  </xsl:template>\n\
</xsl:stylesheet>\n";

    /// The real xsltproc's stdout bytes for [`STYLE_XSL`] over
    /// `<r><t>a</t><t>b</t><i>3</i><i>10</i></r>` (recorded 2026-12-23) — the answer both
    /// engines owe.
    #[cfg(windows)]
    const EXPECTED: &[u8] = b"<?xml version=\"1.0\"?>\n\
<o xmlns:s=\"http://exslt.org/strings\"><a>3</a><b>a</b><c>3</c><d>3</d><e>A</e><f>a%20b%2Fc%3Fd%3De</f><g>a%20b/c?d=e</g><h>a b/c?d=e</h><i>       </i><j>abababa</j><k>x----</k><l>----x</l><m>--x--</m><n>ab</n><p>aXcaXc</p><q>acac</q><r>310310</r></o>\n";

    #[cfg(windows)]
    #[test]
    fn the_strings_module_transforms_end_to_end() {
        // Serializes against the other registry-touching tests (see the lock).
        let _guard = crate::exslt_reg_lock();
        unsafe {
            xsltInitGlobals();
            register_str();

            // The stylesheet path must carry FORWARD slashes: libxslt resolves
            // hrefs as URIs, and a backslash path fails to load. The URI is a
            // CString: a Rust String's buffer is NOT NUL-terminated, and libxslt
            // reads it as a C string, running past the end into heap garbage.
            let path =
                std::env::temp_dir().join(format!("safexslt-exslt-str-{}.xsl", std::process::id()));
            std::fs::write(&path, STYLE_XSL).unwrap();
            let uri = std::ffi::CString::new(path.to_str().unwrap().replace('\\', "/")).unwrap();
            let style = xsltParseStylesheetFile(uri.as_ptr().cast::<c_char>());
            assert!(!style.is_null(), "the stylesheet did not parse");

            // The input: <r><t>a</t><t>b</t><i>3</i><i>10</i></r>.
            let doc = xmlNewDoc(c"1.0".as_ptr());
            let root = xmlNewNode(core::ptr::null_mut(), c"r".as_ptr());
            xmlDocSetRootElement(doc, root);
            for (name, text) in [
                (c"t".as_ptr(), c"a".as_ptr()),
                (c"t".as_ptr(), c"b".as_ptr()),
                (c"i".as_ptr(), c"3".as_ptr()),
                (c"i".as_ptr(), c"10".as_ptr()),
            ] {
                let child = xmlNewNode(core::ptr::null_mut(), name);
                xmlAddChild(child, xmlNewText(text));
                xmlAddChild(root, child);
            }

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

    #[cfg(windows)]
    #[test]
    fn the_xpath_ctxt_register_binds_the_prefix_and_functions() {
        // Serializes against the other tests that enter libxml2/libxslt.
        let _guard = crate::exslt_reg_lock();
        unsafe {
            // A missing context or prefix answers -1 (strings.c:856-857).
            assert_eq!(
                register_str_xpath_ctxt(core::ptr::null_mut(), c"s".as_ptr()),
                -1
            );
            assert_eq!(
                register_str_xpath_ctxt(
                    xmlXPathNewContext(core::ptr::null_mut()),
                    core::ptr::null()
                ),
                -1
            );

            let ctxt = xmlXPathNewContext(core::ptr::null_mut());
            assert!(!ctxt.is_null());
            assert_eq!(register_str_xpath_ctxt(ctxt, c"s".as_ptr()), 0);
            // The lookup only reads the context's own table (xpath.c:4893-4915),
            // so the global registry the other tests fill does not interfere.
            // The five context-safe functions are reachable (strings.c:861-880)...
            assert!(
                !xmlXPathFunctionLookupNS(ctxt, c"encode-uri".as_ptr(), STRINGS_NS.as_ptr())
                    .is_null()
            );
            assert!(
                !xmlXPathFunctionLookupNS(ctxt, c"decode-uri".as_ptr(), STRINGS_NS.as_ptr())
                    .is_null()
            );
            assert!(
                !xmlXPathFunctionLookupNS(ctxt, c"padding".as_ptr(), STRINGS_NS.as_ptr()).is_null()
            );
            assert!(
                !xmlXPathFunctionLookupNS(ctxt, c"align".as_ptr(), STRINGS_NS.as_ptr()).is_null()
            );
            assert!(
                !xmlXPathFunctionLookupNS(ctxt, c"concat".as_ptr(), STRINGS_NS.as_ptr()).is_null()
            );
            // ...and the three that need a transform context are NOT registered
            // per context (strings.c:861-880 lists only the five).
            assert!(
                xmlXPathFunctionLookupNS(ctxt, c"tokenize".as_ptr(), STRINGS_NS.as_ptr()).is_null()
            );
            assert!(
                xmlXPathFunctionLookupNS(ctxt, c"split".as_ptr(), STRINGS_NS.as_ptr()).is_null()
            );
            assert!(
                xmlXPathFunctionLookupNS(ctxt, c"replace".as_ptr(), STRINGS_NS.as_ptr()).is_null()
            );
            xmlXPathFreeContext(ctxt);
        }
    }

    /// The full `_xmlXPathParserContext` size (xpath.h:387-404): the hermetic
    /// contexts allocate it in full so every field a libxml2 road reads sits
    /// inside the block. Duplicated from the common module's test helpers,
    /// which are private to that module.
    #[cfg(windows)]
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
    fn the_functions_raise_on_a_wrong_argument_count_or_type() {
        // Serializes against the other tests that enter libxml2/libxslt.
        let _guard = crate::exslt_reg_lock();
        unsafe {
            // tokenize with no argument: arity (strings.c:36-40).
            let ctxt = hermetic_ctxt(None);
            exslt_str_tokenize_function(ctxt, 0);
            assert_eq!((*ctxt).error, XPATH_INVALID_ARITY);
            assert_eq!((*ctxt).valueNr, 0);
            free_ctxt(ctxt);

            // encode-uri with one argument: arity (strings.c:239-243).
            let ctxt = hermetic_ctxt(None);
            exslt_str_encode_uri_function(ctxt, 1);
            assert_eq!((*ctxt).error, XPATH_INVALID_ARITY);
            assert_eq!((*ctxt).valueNr, 0);
            free_ctxt(ctxt);

            // concat with two arguments: arity (strings.c:505-509).
            let ctxt = hermetic_ctxt(None);
            exslt_str_concat_function(ctxt, 2);
            assert_eq!((*ctxt).error, XPATH_INVALID_ARITY);
            assert_eq!((*ctxt).valueNr, 0);
            free_ctxt(ctxt);

            // concat with a string instead of a node-set: type (strings.c:510-514).
            // The raise happens before the pop, so the object stays on the stack
            // and the test frees it.
            let str_obj = xmlXPathNewString(c"abc".as_ptr());
            assert!(!str_obj.is_null());
            let ctxt = hermetic_ctxt(Some(str_obj));
            exslt_str_concat_function(ctxt, 1);
            assert_eq!((*ctxt).error, XPATH_INVALID_TYPE);
            assert_eq!((*ctxt).valueNr, 1);
            xmlXPathFreeObject(str_obj);
            free_ctxt(ctxt);
        }
    }
}
