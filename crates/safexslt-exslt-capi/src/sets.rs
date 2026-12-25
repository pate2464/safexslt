//! The EXSLT sets module — the port of libexslt's `sets.c`: the six XPath
//! functions (`difference`, `intersection`, `distinct`, `has-same-node`,
//! `leading`, `trailing`) under EXSLT_SETS_NAMESPACE, registered into our
//! libxslt.dll by [`crate::exsltSetsRegister`] (sets.c:258-278) and into one
//! XPath context by [`crate::exsltSetsXpathCtxtRegister`] (sets.c:285-320).
//!
//! WHERE THE CALLBACKS RUN. Our libxslt.dll's engine answers these names from
//! its OWN EXSLT table, so a transform through it never consults the registry —
//! the entries below are the drop-in's contract, not its road. The registered
//! callbacks run wherever a libxslt that DOES dispatch them meets this library:
//! the unit-test process (its loader picks the real libxslt.dll from PATH, so
//! the callbacks run inside libxml2's own XPath engine) and any host that pairs
//! our `exslt.dll` with the real `libxslt.dll`. The ports are therefore real
//! ports of sets.c:21-250, not stubs.
//!
//! WHAT IS IMPORTED AND WHY. The six set operations (`xmlXPathDifference`,
//! `xmlXPathIntersection`, `xmlXPathDistinctSorted`, `xmlXPathHasSameNodes`,
//! `xmlXPathNodeLeadingSorted`, `xmlXPathNodeTrailingSorted`) and the node-set /
//! value helpers the callbacks pop, free, wrap and push are libxml2's exported
//! node-set utilities. The gate's import check allows their `xml*` names — they
//! are none of the banned XPath-eval / parse / serialize roads — and sets.c:40-244
//! calls exactly these, so they are imported: the node-sets stay the HOST's own
//! node pointers, handed back in document order. The macros (`xmlXPathCheckError`,
//! `xmlXPathSetArityError`, `xmlXPathNodeSetIsEmpty`, `xmlXPathNodeSetItem`,
//! `xmlXPathReturnNodeSet`, `xmlXPathReturnBoolean`) are NOT functions — their
//! bodies are ported.
//!
//! The imports link through raw-dylib against `libxslt.dll`/`libxml2.dll` on
//! Windows and through `-lxslt`/`-lxml2` elsewhere, so [`register_sets`]
//! registers on every platform.

use core::ffi::{c_char, c_int, c_void};

// The layout mirrors and constants the callbacks read and write, plus the
// value-stack and error helpers the common module already ports.
use crate::common::{set_error, value_push, xsltRegisterExtModuleFunction};
use crate::layout::{
    XPATH_EXPRESSION_OK, XPATH_INVALID_ARITY, XmlNodeSet, XmlXPathObject, XmlXPathParserContext,
};

// ---------------------------------------------------------------------------
// The libxml2 imports (the host's libxml2 — the data-exchange surface). The
// names the gate allows: `xml*`, and none of the banned XPath-eval / parse /
// serialize roads.
// ---------------------------------------------------------------------------
#[cfg_attr(windows, link(name = "libxml2", kind = "raw-dylib"))]
#[cfg_attr(not(windows), link(name = "xml2"))]
unsafe extern "C" {
    /// `xmlXPathPopNodeSet` (xpath.c:2979-3002): pop the top value and hand its
    /// node-set back. The value object is released, but the node-set is NOT
    /// freed — the caller owns it.
    pub(super) fn xmlXPathPopNodeSet(ctxt: *mut XmlXPathParserContext) -> *mut c_void;

    /// `xmlXPathFreeNodeSet` (xpath.h): free a node-set.
    pub(super) fn xmlXPathFreeNodeSet(ns: *mut c_void);

    /// `xmlXPathWrapNodeSet` (xpathInternals.h): wrap a node-set in a value
    /// object (the set is not copied).
    pub(super) fn xmlXPathWrapNodeSet(ns: *mut c_void) -> *mut XmlXPathObject;

    /// `xmlXPathNewBoolean` (xpath.c:5217): a boolean value object.
    pub(super) fn xmlXPathNewBoolean(val: c_int) -> *mut XmlXPathObject;

    /// `xmlXPathDifference` (xpath.c:4409-4433): the nodes of `nodes1` that are
    /// not in `nodes2`; answers `nodes1` itself when `nodes2` is empty.
    pub(super) fn xmlXPathDifference(nodes1: *mut c_void, nodes2: *mut c_void) -> *mut c_void;

    /// `xmlXPathIntersection` (xpath.c:4447-4470): the nodes present in both
    /// node-sets.
    pub(super) fn xmlXPathIntersection(nodes1: *mut c_void, nodes2: *mut c_void) -> *mut c_void;

    /// `xmlXPathDistinctSorted` (xpath.c:4483-4519): the nodes of a
    /// document-order set with repeated string values removed.
    pub(super) fn xmlXPathDistinctSorted(nodes: *mut c_void) -> *mut c_void;

    /// `xmlXPathHasSameNodes` (xpath.c:4554-4569): true when the two sets share
    /// ANY node — libxml2's own semantics, not the spec's "the same nodes".
    pub(super) fn xmlXPathHasSameNodes(nodes1: *mut c_void, nodes2: *mut c_void) -> c_int;

    /// `xmlXPathNodeLeadingSorted` (xpath.c:4584-4609): the nodes of a
    /// document-order set that precede `node`.
    pub(super) fn xmlXPathNodeLeadingSorted(nodes: *mut c_void, node: *mut c_void) -> *mut c_void;

    /// `xmlXPathNodeTrailingSorted` (xpath.c:4690-): the nodes of a
    /// document-order set that follow `node`.
    pub(super) fn xmlXPathNodeTrailingSorted(nodes: *mut c_void, node: *mut c_void) -> *mut c_void;

    /// `xmlXPathRegisterNs` (xpathInternals.h): bind a prefix to a URI in one
    /// XPath context.
    pub(super) fn xmlXPathRegisterNs(
        ctxt: *mut c_void,
        prefix: *const c_char,
        ns_uri: *const c_char,
    ) -> c_int;

    /// `xmlXPathRegisterFuncNS` (xpathInternals.h): register an XPath function
    /// callback under (name, URI) in one XPath context.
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
/// The file/line are the C's call site for shape only; libxml2 2.11.9 ignores
/// them (xpath.c:768-771).
///
/// # Safety
///
/// `ctxt` must be a live parser context.
unsafe fn arity_error(ctxt: *mut XmlXPathParserContext) {
    // SAFETY: the caller's contract — `ctxt` is a live context; [`set_error`] is
    // the macro's own two steps (common.rs).
    unsafe { set_error(ctxt, XPATH_INVALID_ARITY, "sets.c", 0) }
}

/// `xmlXPathNodeSetIsEmpty` (xpath.h:453-454): the set is NULL, empty or has no
/// node table.
///
/// # Safety
///
/// `ns` must be NULL or a live node-set.
unsafe fn node_set_is_empty(ns: *mut c_void) -> bool {
    // SAFETY: the caller's contract — `ns` is NULL or a live node-set; the reads
    // are the macro's own (xpath.h:453-454).
    unsafe {
        if ns.is_null() {
            return true;
        }
        let set = ns.cast::<XmlNodeSet>();
        (*set).nodeNr == 0 || (*set).nodeTab.is_null()
    }
}

/// `xmlXPathNodeSetItem` (xpath.h:440-443): the node at `index`, or NULL when the
/// index is out of range.
///
/// # Safety
///
/// `ns` must be NULL or a live node-set.
unsafe fn node_set_item(ns: *mut c_void, index: c_int) -> *mut c_void {
    // SAFETY: the caller's contract — `ns` is NULL or a live node-set; the bounds
    // checks and the read are the macro's own (xpath.h:440-443).
    unsafe {
        if ns.is_null() || index < 0 {
            return core::ptr::null_mut();
        }
        let set = ns.cast::<XmlNodeSet>();
        if index >= (*set).nodeNr {
            return core::ptr::null_mut();
        }
        *(*set).nodeTab.add(index as usize)
    }
}

/// `xmlXPathReturnNodeSet` (xpathInternals.h:176-177): push a node-set onto the
/// stack — `valuePush(ctxt, xmlXPathWrapNodeSet(ns))`. The set is NOT freed here;
/// the stack (ultimately libxml2's free road) owns it.
///
/// # Safety
///
/// `ctxt` must be a live parser context; `ns` must be a live node-set this
/// function takes ownership of.
unsafe fn return_node_set(ctxt: *mut XmlXPathParserContext, ns: *mut c_void) {
    // SAFETY: the caller's contract — `ctxt` is a live context, `ns` is a live
    // set this function takes ownership of; the wrap and the push are the
    // macro's own two steps.
    unsafe {
        value_push(ctxt, xmlXPathWrapNodeSet(ns));
    }
}

/// `xmlXPathReturnBoolean` (xpathInternals.h:121-122): push a boolean onto the
/// stack — `valuePush(ctxt, xmlXPathNewBoolean(val))`.
///
/// # Safety
///
/// `ctxt` must be a live parser context.
unsafe fn return_boolean(ctxt: *mut XmlXPathParserContext, val: c_int) {
    // SAFETY: the caller's contract — `ctxt` is a live context; the constructor
    // and the push are the macro's own two steps.
    unsafe {
        value_push(ctxt, xmlXPathNewBoolean(val));
    }
}

/// The two-node-set preamble difference/intersection/has-same-node/leading/
/// trailing share (sets.c:25-38 and its twins): a wrong arity raises, then the
/// two arguments pop (second first, the C's order). `None` from the error check
/// means "returned early"; the popped sets are the caller's to free.
///
/// # Safety
///
/// `ctxt` must be a live parser context.
unsafe fn pop_two_node_sets(
    ctxt: *mut XmlXPathParserContext,
    nargs: c_int,
) -> Option<(*mut c_void, *mut c_void)> {
    // SAFETY: the caller's contract — `ctxt` is a live context; the arity check,
    // the two pops and the error checks are the C's own steps in the same order.
    unsafe {
        if nargs != 2 {
            arity_error(ctxt);
            return None;
        }
        let arg2 = xmlXPathPopNodeSet(ctxt);
        if check_error(ctxt) {
            return None;
        }
        let arg1 = xmlXPathPopNodeSet(ctxt);
        if check_error(ctxt) {
            xmlXPathFreeNodeSet(arg2);
            return None;
        }
        Some((arg1, arg2))
    }
}

// ---------------------------------------------------------------------------
// The six function callbacks (sets.c:21-250).
// ---------------------------------------------------------------------------

/// `sets:difference` (sets.c:21-47): the nodes of the first set not in the
/// second. When the second is empty the first set is handed back as-is (its
/// block is NOT freed); otherwise the first is freed and the result kept.
///
/// # Safety
///
/// `ctxt` must be a live parser context.
unsafe extern "C" fn exslt_sets_difference_function(
    ctxt: *mut XmlXPathParserContext,
    nargs: c_int,
) {
    // SAFETY: the caller's contract — `ctxt` is a live context; every step is the
    // C's own (sets.c:25-46).
    unsafe {
        let (arg1, arg2) = match pop_two_node_sets(ctxt, nargs) {
            Some(pair) => pair,
            None => return,
        };
        let ret = xmlXPathDifference(arg1, arg2);
        if ret != arg1 {
            xmlXPathFreeNodeSet(arg1);
        }
        xmlXPathFreeNodeSet(arg2);
        return_node_set(ctxt, ret);
    }
}

/// `sets:intersection` (sets.c:56-81): the nodes present in both sets. Both
/// arguments are freed; the result is kept.
///
/// # Safety
///
/// `ctxt` must be a live parser context.
unsafe extern "C" fn exslt_sets_intersection_function(
    ctxt: *mut XmlXPathParserContext,
    nargs: c_int,
) {
    // SAFETY: the caller's contract — `ctxt` is a live context; every step is the
    // C's own (sets.c:60-80).
    unsafe {
        let (arg1, arg2) = match pop_two_node_sets(ctxt, nargs) {
            Some(pair) => pair,
            None => return,
        };
        let ret = xmlXPathIntersection(arg1, arg2);
        xmlXPathFreeNodeSet(arg1);
        xmlXPathFreeNodeSet(arg2);
        return_node_set(ctxt, ret);
    }
}

/// `sets:distinct` (sets.c:90-124): the nodes of a document-order set with
/// repeated string values removed. The argument's `boolval`/`user` are lifted off
/// the top value before the pop (the pop releases that object) and carried onto
/// the wrapped result.
///
/// # Safety
///
/// `ctxt` must be a live parser context.
unsafe extern "C" fn exslt_sets_distinct_function(ctxt: *mut XmlXPathParserContext, nargs: c_int) {
    // SAFETY: the caller's contract — `ctxt` is a live context; every step is the
    // C's own (sets.c:97-123).
    unsafe {
        if nargs != 1 {
            arity_error(ctxt);
            return;
        }
        let mut boolval = 0;
        let mut user = core::ptr::null_mut();
        let top = (*ctxt).value;
        if !top.is_null() {
            boolval = (*top).boolval;
            user = (*top).user;
            (*top).boolval = 0;
            (*top).user = core::ptr::null_mut();
        }
        let ns = xmlXPathPopNodeSet(ctxt);
        if check_error(ctxt) {
            return;
        }
        let ret = xmlXPathDistinctSorted(ns);
        if ret != ns {
            xmlXPathFreeNodeSet(ns);
        }
        let obj = xmlXPathWrapNodeSet(ret);
        if !obj.is_null() {
            (*obj).user = user;
            (*obj).boolval = boolval;
        }
        value_push(ctxt, obj);
    }
}

/// `sets:has-same-node` (sets.c:133-160): true when the two sets share ANY node
/// (libxml2's own semantics). Both arguments are freed; the boolean is pushed.
///
/// # Safety
///
/// `ctxt` must be a live parser context.
unsafe extern "C" fn exslt_sets_has_same_nodes_function(
    ctxt: *mut XmlXPathParserContext,
    nargs: c_int,
) {
    // SAFETY: the caller's contract — `ctxt` is a live context; every step is the
    // C's own (sets.c:139-159).
    unsafe {
        let (arg1, arg2) = match pop_two_node_sets(ctxt, nargs) {
            Some(pair) => pair,
            None => return,
        };
        let ret = xmlXPathHasSameNodes(arg1, arg2);
        xmlXPathFreeNodeSet(arg1);
        xmlXPathFreeNodeSet(arg2);
        return_boolean(ctxt, ret);
    }
}

/// `sets:leading` (sets.c:169-205): the nodes of the first set that precede the
/// first node of the second. An empty second set hands the first back as-is (its
/// block is NOT freed); otherwise both are freed and the result kept.
///
/// # Safety
///
/// `ctxt` must be a live parser context.
unsafe extern "C" fn exslt_sets_leading_function(ctxt: *mut XmlXPathParserContext, nargs: c_int) {
    // SAFETY: the caller's contract — `ctxt` is a live context; every step is the
    // C's own (sets.c:173-204).
    unsafe {
        let (arg1, arg2) = match pop_two_node_sets(ctxt, nargs) {
            Some(pair) => pair,
            None => return,
        };
        if node_set_is_empty(arg2) {
            return_node_set(ctxt, arg1);
            xmlXPathFreeNodeSet(arg2);
            return;
        }
        let ret = xmlXPathNodeLeadingSorted(arg1, node_set_item(arg2, 0));
        xmlXPathFreeNodeSet(arg1);
        xmlXPathFreeNodeSet(arg2);
        return_node_set(ctxt, ret);
    }
}

/// `sets:trailing` (sets.c:214-250): the nodes of the first set that follow the
/// first node of the second. Same empty-second-set arm as leading.
///
/// # Safety
///
/// `ctxt` must be a live parser context.
unsafe extern "C" fn exslt_sets_trailing_function(ctxt: *mut XmlXPathParserContext, nargs: c_int) {
    // SAFETY: the caller's contract — `ctxt` is a live context; every step is the
    // C's own (sets.c:218-249).
    unsafe {
        let (arg1, arg2) = match pop_two_node_sets(ctxt, nargs) {
            Some(pair) => pair,
            None => return,
        };
        if node_set_is_empty(arg2) {
            return_node_set(ctxt, arg1);
            xmlXPathFreeNodeSet(arg2);
            return;
        }
        let ret = xmlXPathNodeTrailingSorted(arg1, node_set_item(arg2, 0));
        xmlXPathFreeNodeSet(arg1);
        xmlXPathFreeNodeSet(arg2);
        return_node_set(ctxt, ret);
    }
}

// ---------------------------------------------------------------------------
// The registration (sets.c:258-320).
// ---------------------------------------------------------------------------

const SETS_NS: &core::ffi::CStr = c"http://exslt.org/sets";

/// The six functions in `exsltSetsRegister`'s order (sets.c:260-277). Both entry
/// points register the SAME six — the sets module has no context-unsafe member,
/// unlike strings.
const SETS_FUNCTIONS: [(
    &core::ffi::CStr,
    unsafe extern "C" fn(*mut XmlXPathParserContext, c_int),
); 6] = [
    (c"difference", exslt_sets_difference_function),
    (c"intersection", exslt_sets_intersection_function),
    (c"distinct", exslt_sets_distinct_function),
    (c"has-same-node", exslt_sets_has_same_nodes_function),
    (c"leading", exslt_sets_leading_function),
    (c"trailing", exslt_sets_trailing_function),
];

/// The registration `exsltSetsRegister` (sets.c:258-278) makes: the six
/// functions under EXSLT_SETS_NAMESPACE.
pub(super) fn register_sets() {
    // SAFETY: the names and the URI are static NUL-terminated strings this crate
    // owns; the callbacks are code addresses stored by the registry, never
    // called through this view.
    unsafe {
        for (name, func) in SETS_FUNCTIONS {
            xsltRegisterExtModuleFunction(name.as_ptr(), SETS_NS.as_ptr(), Some(func));
        }
    }
}

/// The registration `exsltSetsXpathCtxtRegister` (sets.c:285-320) makes: the
/// prefix bound to EXSLT_SETS_NAMESPACE and the six functions registered in one
/// XPath context, for use OUTSIDE XSLT. Answers 0 when all succeed, -1 when the
/// context or prefix is missing or any registration fails.
pub(super) fn register_sets_xpath_ctxt(ctxt: *mut c_void, prefix: *const c_char) -> c_int {
    {
        // SAFETY: the caller's contract — `ctxt` is NULL or a live XPath context,
        // `prefix` is NULL or a live C string; the registrations store the
        // callback pointers, never call them.
        unsafe {
            if ctxt.is_null() || prefix.is_null() {
                return -1;
            }
            if xmlXPathRegisterNs(ctxt, prefix, SETS_NS.as_ptr()) != 0 {
                return -1;
            }
            for (name, func) in SETS_FUNCTIONS {
                if xmlXPathRegisterFuncNS(ctxt, name.as_ptr(), SETS_NS.as_ptr(), Some(func)) != 0 {
                    return -1;
                }
            }
            0
        }
    }
}

// ---------------------------------------------------------------------------
// The tests. Every one is Windows-only: the test imports keep the Windows
// raw-dylib form and the test process loads the REAL libxslt.dll from PATH (the
// gate puts third_party/capi/bin there), so the registered callbacks run inside
// libxml2's own XPath engine — the drop-in's real road.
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
use crate::common::{
    xmlAddChild, xmlDocSetRootElement, xmlFree, xmlFreeDoc, xmlMalloc, xmlNewDoc, xmlNewNode,
    xsltApplyStylesheet, xsltExtModuleFunctionLookup, xsltFreeStylesheet, xsltInitGlobals,
    xsltParseStylesheetFile, xsltSaveResultToString,
};

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn sets_register_fills_the_module_registry() {
        // Serializes against the other registry-touching tests (see the lock).
        let _guard = crate::exslt_reg_lock();
        unsafe {
            register_sets();
            for (name, _) in SETS_FUNCTIONS {
                assert!(
                    !xsltExtModuleFunctionLookup(name.as_ptr(), SETS_NS.as_ptr()).is_null(),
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
<xsl:stylesheet version=\"1.0\" xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\" xmlns:s=\"http://exslt.org/sets\">\n\
  <xsl:output method=\"xml\"/>\n\
  <xsl:template match=\"/\">\n\
    <o>\n\
      <a><xsl:value-of select=\"count(s:distinct(//i))\"/></a>\n\
      <b><xsl:value-of select=\"count(s:difference(//i, //i[1]))\"/></b>\n\
      <c><xsl:value-of select=\"string(s:intersection(//i, //i[2]))\"/></c>\n\
      <d><xsl:value-of select=\"s:has-same-node(//i, //i[1])\"/></d>\n\
      <e><xsl:value-of select=\"count(s:leading(//i, //i[3]))\"/></e>\n\
      <f><xsl:value-of select=\"count(s:trailing(//i, //i[1]))\"/></f>\n\
    </o>\n\
  </xsl:template>\n\
</xsl:stylesheet>\n";

    /// The real xsltproc's stdout bytes for [`STYLE_XSL`] over `<r><i>3</i><i>10</i><i>3</i></r>`
    /// (recorded 2026-12-23) — the answer both engines owe. `has-same-node` is true because
    /// libxml2's own road answers "shares any node", not "the same nodes" (xpath.c:4550-4568).
    #[cfg(windows)]
    const EXPECTED: &[u8] = b"<?xml version=\"1.0\"?>\n\
<o xmlns:s=\"http://exslt.org/sets\"><a>2</a><b>2</b><c>10</c><d>true</d><e>2</e><f>2</f></o>\n";

    #[cfg(windows)]
    #[test]
    fn the_sets_module_transforms_end_to_end() {
        // Serializes against the other registry-touching tests (see the lock).
        let _guard = crate::exslt_reg_lock();
        unsafe {
            xsltInitGlobals();
            register_sets();

            // The stylesheet path must carry FORWARD slashes: libxslt resolves
            // hrefs as URIs, and a backslash path fails to load. The URI is a
            // CString: a Rust String's buffer is NOT NUL-terminated, and libxslt
            // reads it as a C string, running past the end into heap garbage.
            let path = std::env::temp_dir()
                .join(format!("safexslt-exslt-sets-{}.xsl", std::process::id()));
            std::fs::write(&path, STYLE_XSL).unwrap();
            let uri = std::ffi::CString::new(path.to_str().unwrap().replace('\\', "/")).unwrap();
            let style = xsltParseStylesheetFile(uri.as_ptr().cast::<c_char>());
            assert!(!style.is_null(), "the stylesheet did not parse");

            // The input: <r><i>3</i><i>10</i><i>3</i></r>.
            let doc = xmlNewDoc(c"1.0".as_ptr());
            let root = xmlNewNode(core::ptr::null_mut(), c"r".as_ptr());
            xmlDocSetRootElement(doc, root);
            for text in [c"3".as_ptr(), c"10".as_ptr(), c"3".as_ptr()] {
                let i = xmlNewNode(core::ptr::null_mut(), c"i".as_ptr());
                xmlAddChild(i, xmlNewText(text));
                xmlAddChild(root, i);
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
            // A missing context or prefix answers -1 (sets.c:288-289).
            assert_eq!(
                register_sets_xpath_ctxt(core::ptr::null_mut(), c"s".as_ptr()),
                -1
            );
            assert_eq!(
                register_sets_xpath_ctxt(
                    xmlXPathNewContext(core::ptr::null_mut()),
                    core::ptr::null()
                ),
                -1
            );

            let ctxt = xmlXPathNewContext(core::ptr::null_mut());
            assert!(!ctxt.is_null());
            assert_eq!(register_sets_xpath_ctxt(ctxt, c"s".as_ptr()), 0);
            // The lookup only reads the context's own table (xpath.c:4893-4915),
            // so the global registry the other tests fill does not interfere.
            // All six are reachable per context (sets.c:293-316).
            for (name, _) in SETS_FUNCTIONS {
                assert!(
                    !xmlXPathFunctionLookupNS(ctxt, name.as_ptr(), SETS_NS.as_ptr()).is_null(),
                    "{} is not registered per context",
                    name.to_str().unwrap()
                );
            }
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
    fn the_functions_raise_on_a_wrong_argument_count() {
        // Serializes against the other tests that enter libxml2/libxslt.
        let _guard = crate::exslt_reg_lock();
        unsafe {
            // difference with one argument: arity (sets.c:25-28).
            let ctxt = hermetic_ctxt(None);
            exslt_sets_difference_function(ctxt, 1);
            assert_eq!((*ctxt).error, XPATH_INVALID_ARITY);
            assert_eq!((*ctxt).valueNr, 0);
            free_ctxt(ctxt);

            // distinct with two arguments: arity (sets.c:97-100).
            let ctxt = hermetic_ctxt(None);
            exslt_sets_distinct_function(ctxt, 2);
            assert_eq!((*ctxt).error, XPATH_INVALID_ARITY);
            assert_eq!((*ctxt).valueNr, 0);
            free_ctxt(ctxt);

            // trailing with three arguments: arity (sets.c:218-221).
            let ctxt = hermetic_ctxt(None);
            exslt_sets_trailing_function(ctxt, 3);
            assert_eq!((*ctxt).error, XPATH_INVALID_ARITY);
            assert_eq!((*ctxt).valueNr, 0);
            free_ctxt(ctxt);
        }
    }
}
