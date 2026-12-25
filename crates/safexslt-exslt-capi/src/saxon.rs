//! The EXSLT saxon module — the port of libexslt's `saxon.c`:
//! `saxon:expression`, `saxon:eval`, `saxon:evaluate`, `saxon:line-number` and
//! `saxon:systemId`, registered into our libxslt.dll by
//! [`crate::exsltSaxonRegister`] (saxon.c:298-318), plus the module's
//! per-transform data (saxon.c:25-51): a hash of compiled expressions, created
//! at the transform's first use and freed at its end, each entry's expression
//! freed with it.
//!
//! WHERE THE CALLBACKS RUN. Our libxslt.dll's engine answers the saxon names
//! from its OWN EXSLT table, so a transform through it never consults the
//! registry — the entries below are the drop-in's contract, not its road. The
//! registered callbacks run wherever a libxslt that DOES dispatch them meets
//! this library: the unit-test process (its loader picks the real libxslt.dll
//! from PATH, so the callbacks run inside libxml2's own XPath engine) and any
//! host that pairs our `exslt.dll` with the real `libxslt.dll`. The ports are
//! therefore real ports of saxon.c:25-318, not stubs.
//!
//! WHAT IS IMPORTED AND WHY. The registration entry points and the module's
//! helpers are libxslt's exported functions; the value stack's `valuePop`/
//! `valuePush` and the error macros are reused from the common module (same
//! name story — ported or declared without varargs). The external-object
//! exchange between `expression` and `eval` is libxml2's OWN: the C's
//! `xmlXPathReturnExternal`/`xmlXPathStackIsExternal` are macros
//! (xpathInternals.h:195-196, 222-223), so the push rides the ported
//! `value_push` over the imported `xmlXPathWrapExternal` (xpath.c:5330-5345 —
//! a value-object constructor, not an eval road) and the pop is the imported
//! `xmlXPathPopExternal` (xpath.c:3014-3031 — it pops the object, clears its
//! `user` field and releases the object, handing the wrapped pointer back;
//! the compiled expression stays owned by the module's hash). The
//! compile/eval road: the C compiles through libxml2's `xmlXPathCtxtCompile`
//! (saxon.c:101) and evaluates through its `xmlXPathCompiledEval` (saxon.c:152)
//! — names this crate may not import — and keeps the evaluated OBJECT (a
//! node-set, fragment, number, boolean or string). `saxon:evaluate()` first
//! tries this library's OWN engine ([`crate::hosteval`]): it evaluates the
//! argument string against a copy of the host tree and wraps the answer back
//! into a libxml2 object, so a node-set / boolean / number result stays the
//! object the C keeps (copy-of/for-each over it agree with the real xsltproc)
//! and the road needs NO instruction node, so a `saxon:evaluate` inside a
//! top-level variable answers where the C evaluates. Any failure of that road
//! falls back to libxslt's OWN `xsltXPathCompile` + `xsltEvalXPathStringNs`
//! (templates.c:126-179), which answers the result's STRING — identical under
//! value-of/arithmetic/count-of, divergent only when the result is used in a
//! node-set context (the documented limitation the dynamic module's road
//! carries too). `saxon:eval()` (called directly on a stored expression) takes
//! the same road through a RECOVERY step: the external object it pops is the
//! compiled expression, which carries no string, so the module's cache is
//! scanned (libxml2's OWN `xmlHashScan`) for the entry whose payload IS that
//! compiled expression and its name (the expression string) feeds the engine
//! road; on any failure it falls back to the string road above.
//!
//! The imports link through raw-dylib against `libxslt.dll`/`libxml2.dll` on
//! Windows and through `-lxslt`/`-lxml2` elsewhere, so [`register_saxon`]
//! registers on every platform.

use core::ffi::{c_char, c_int, c_long, c_void};

use crate::common::{
    set_error, value_pop, value_push, xmlFree, xmlXPathFreeObject, xmlXPathNewCString,
    xmlXPathPopString, xsltGenericError, xsltGenericErrorContext, xsltRegisterExtModuleFunction,
    xsltTransformError, xsltXPathGetTransformContext,
};
// The eval-to-object road for the saxon module's results.
use crate::hosteval;
use crate::layout::{
    XML_ELEMENT_NODE, XML_NAMESPACE_DECL, XPATH_EXPR_ERROR, XPATH_EXPRESSION_OK,
    XPATH_INVALID_ARITY, XPATH_INVALID_TYPE, XPATH_MEMORY_ERROR, XPATH_NODESET, XPATH_STRING,
    XPATH_USERS, XmlNode, XmlNodeSet, XmlNs, XmlXPathContext, XmlXPathObject,
    XmlXPathParserContext, XsltTransformContext,
};
use core::ffi::CStr;

/// SAXON_NAMESPACE (exslt.h:79).
const SAXON_NS: &core::ffi::CStr = c"http://icl.com/saxon";

// ---------------------------------------------------------------------------
// The libxslt imports (our libxslt.dll, raw-dylib on Windows).
// ---------------------------------------------------------------------------
#[cfg_attr(windows, link(name = "libxslt", kind = "raw-dylib"))]
#[cfg_attr(not(windows), link(name = "xslt"))]
unsafe extern "C" {
    /// `xsltRegisterExtModule` (extensions.h:85-87): register the module's
    /// transform-time init/shutdown callbacks under a URI. saxon.c:300-302
    /// calls it with the hash create/free pair.
    pub(super) fn xsltRegisterExtModule(
        uri: *const c_char,
        init: Option<unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_void>,
        shutdown: Option<unsafe extern "C" fn(*mut c_void, *const c_char, *mut c_void)>,
    ) -> c_int;

    /// `xsltGetExtData` (extensions.h:100-101): the module data of one transform
    /// context (runs the module's init the first time; NULL when the context or
    /// the URI is missing or the module is not registered). saxon.c:95-96 asks
    /// for the hash under the calling function's namespace URI.
    pub(super) fn xsltGetExtData(ctxt: *mut c_void, uri: *const c_char) -> *mut c_void;

    /// `xsltXPathCompile` (xsltutils.h:252-253): compile a select string
    /// against the stylesheet — in the stylesheet's own XPath context; a NULL
    /// style compiles in a fresh one (xsltutils.c:2549-2594). This is the road
    /// saxon.c's `xmlXPathCtxtCompile` (saxon.c:101) takes, a name the gate
    /// bans.
    pub(super) fn xsltXPathCompile(style: *mut c_void, str: *const c_char) -> *mut c_void;

    /// `xsltEvalXPathStringNs` (templates.h:48-52): evaluate a compiled
    /// expression at the transform's current node with a namespace list and
    /// answer its STRING value (the caller frees it; NULL on failure). This is
    /// the road saxon.c's `xmlXPathCompiledEval` (saxon.c:152) takes — see the
    /// module doc.
    pub(super) fn xsltEvalXPathStringNs(
        ctxt: *mut c_void,
        comp: *mut c_void,
        ns_nr: c_int,
        ns_list: *mut *mut c_void,
    ) -> *mut c_char;
}

// ---------------------------------------------------------------------------
// The libxml2 imports (the host's libxml2 — the data-exchange surface).
// ---------------------------------------------------------------------------
#[cfg_attr(windows, link(name = "libxml2", kind = "raw-dylib"))]
#[cfg_attr(not(windows), link(name = "xml2"))]
unsafe extern "C" {
    /// `xmlHashCreate` (hash.h:106-107): a new hash table — the module's
    /// per-transform compiled-expression cache (saxon.c:28).
    pub(super) fn xmlHashCreate(size: c_int) -> *mut c_void;

    /// `xmlHashLookup` (hash.h:152-153): the entry stored under a name, NULL
    /// when the table or the name is missing (saxon.c:98 looks the expression
    /// string up; a NULL table answers NULL, so an unregistered module's
    /// expression compiles but is never cached).
    pub(super) fn xmlHashLookup(table: *mut c_void, name: *const c_char) -> *mut c_void;

    /// `xmlHashAddEntry` (hash.h:121-123): store an entry under a name — the
    /// table copies the name (hash.c:620), so the caller keeps ownership of
    /// the string it passed (saxon.c:107 caches the freshly compiled
    /// expression under it). A NULL table answers -1.
    pub(super) fn xmlHashAddEntry(
        table: *mut c_void,
        name: *const c_char,
        userdata: *mut c_void,
    ) -> c_int;

    /// `xmlHashFree` (hash.h:111-113): free a table, running the deallocator
    /// on every entry (saxon.c:50 frees the cache at the transform's end, each
    /// entry's compiled expression with it).
    pub(super) fn xmlHashFree(
        table: *mut c_void,
        f: Option<unsafe extern "C" fn(*mut c_void, *const c_char)>,
    );

    /// `xmlHashScan` (hash.h:88, hash.c:911-916): run the scanner on every
    /// entry's payload and name — the recovery road scans the module's cache
    /// for the entry whose payload is the popped compiled expression and takes
    /// its name (the expression string the engine road parses). A NULL table
    /// scans nothing (hash.c:932-935); the scanner cannot stop the walk early,
    /// but a compiled expression sits under exactly one name, so the first
    /// match is the only one.
    pub(super) fn xmlHashScan(
        table: *mut c_void,
        f: Option<unsafe extern "C" fn(*mut c_void, *mut c_void, *const c_char)>,
        data: *mut c_void,
    );

    /// `xmlXPathWrapExternal` (xpath.c:5330-5345): wrap a user pointer in a
    /// value object of type XPATH_USERS — the C's `xmlXPathReturnExternal`
    /// macro's second step (xpathInternals.h:195-196); the push rides the
    /// ported `value_push`.
    pub(super) fn xmlXPathWrapExternal(val: *mut c_void) -> *mut XmlXPathObject;

    /// `xmlXPathPopExternal` (xpath.c:3014-3031): pop the top value as an
    /// external object — a type error when it is not one; the popped object is
    /// released with its `user` field cleared, and the wrapped pointer is handed
    /// back (the caller keeps ownership — here, the module's hash does).
    pub(super) fn xmlXPathPopExternal(ctxt: *mut XmlXPathParserContext) -> *mut c_void;

    /// `xmlXPathFreeCompExpr` (xpath.h): free a compiled expression — the
    /// cache's deallocator (saxon.c:31-35) and the expression callback's
    /// failure roads.
    pub(super) fn xmlXPathFreeCompExpr(comp: *mut c_void);

    /// `xmlXPathNewFloat` (xpathInternals.h:495-496): a number value object —
    /// what `line-number` answers (saxon.c:288).
    pub(super) fn xmlXPathNewFloat(val: f64) -> *mut XmlXPathObject;

    /// `xmlXPathNewString` (xpath.h): a string value object, the string copied —
    /// what `systemId` answers (saxon.c:210-212).
    pub(super) fn xmlXPathNewString(val: *const c_char) -> *mut XmlXPathObject;

    /// `xmlXPathCmpNodes` (xpath.h:467-469): compare two nodes in document
    /// order (-1 when the first precedes the second) — the node-set scan
    /// `line-number` walks to find the first node (saxon.c:258).
    pub(super) fn xmlXPathCmpNodes(node1: *mut c_void, node2: *mut c_void) -> c_int;

    /// `xmlGetLineNo` (tree.h): the line number a node was parsed at (-1 when
    /// it carries none) — what `line-number` answers (saxon.c:286). `long` is
    /// 4 bytes on Windows (LLP64), 8 on Linux; `c_long` tracks both.
    pub(super) fn xmlGetLineNo(node: *mut c_void) -> c_long;
}

// ---------------------------------------------------------------------------
// The module's per-transform data (saxon.c:25-51).
// ---------------------------------------------------------------------------

/// `exsltSaxonInit` (saxon.c:25-29): the module's per-transform data — a hash
/// table (size 1) of compiled expressions, keyed by the expression string.
/// libxslt runs it on the transform's first `saxon:expression` call, through
/// `xsltGetExtData` (extensions.c:896-951).
///
/// # Safety
///
/// `ctxt` and `uri` are whatever libxslt passes (the transform context and the
/// module's URI); neither is read.
unsafe extern "C" fn exslt_saxon_init(_ctxt: *mut c_void, _uri: *const c_char) -> *mut c_void {
    // SAFETY: the caller's contract — libxslt runs this through its own
    // registry; the call is the C's own step (saxon.c:28).
    unsafe { xmlHashCreate(1) }
}

/// `exsltSaxonFreeCompExprEntry` (saxon.c:31-35): the hash's deallocator — free
/// one entry's compiled expression.
///
/// # Safety
///
/// `payload` must be a live compiled expression (or NULL); `name` is unused.
unsafe extern "C" fn exslt_saxon_free_comp_expr_entry(payload: *mut c_void, _name: *const c_char) {
    // SAFETY: the caller's contract — libxml2's `xmlHashFree` hands the
    // deallocator the stored payloads (hash.c:344-345); the free is the C's own
    // step (saxon.c:34).
    unsafe { xmlXPathFreeCompExpr(payload) }
}

/// `exsltSaxonShutdown` (saxon.c:45-51): free the module's per-transform data —
/// the hash, running the deallocator on every cached compiled expression.
/// libxslt runs it at the transform's end.
///
/// # Safety
///
/// `ctxt` and `uri` are unused; `vdata` must be the hash [`exslt_saxon_init`]
/// created (or NULL, which `xmlHashFree` ignores).
unsafe extern "C" fn exslt_saxon_shutdown(
    _ctxt: *mut c_void,
    _uri: *const c_char,
    vdata: *mut c_void,
) {
    // SAFETY: the caller's contract — libxslt runs this through its own
    // registry with the data init created; the free is the C's own step
    // (saxon.c:50).
    unsafe { xmlHashFree(vdata, Some(exslt_saxon_free_comp_expr_entry)) }
}

// ---------------------------------------------------------------------------
// The five function callbacks (saxon.c:77-291).
// ---------------------------------------------------------------------------

/// `exsltSaxonExpressionFunction` (saxon.c:77-118): `saxon:expression()` — the
/// argument string compiled and stored in the transform's cache, answered as an
/// external object (the compiled expression's pointer) for `saxon:eval` to pop.
///
/// A cached expression is answered from the hash; a fresh one is compiled
/// through libxslt's OWN `xsltXPathCompile` (the C's `xmlXPathCtxtCompile`,
/// saxon.c:101, is a banned import) and cached under the string — the table
/// copies the name, so the string is freed either way (saxon.c:115). A string
/// that fails to compile answers XPATH_EXPR_ERROR; a cache that refuses the
/// entry (a NULL table — no transform context behind it) answers
/// XPATH_MEMORY_ERROR after freeing the expression, exactly as the C does.
///
/// # Safety
///
/// `ctxt` must be a live parser context (the engine's own, or a test's); the
/// cache road needs a transform context behind it, exactly as saxon.c assumes
/// (the C dereferences `tctxt->xpathCtxt` without a check — a NULL transform
/// context crashes there; this road answers its failure branch instead).
unsafe extern "C" fn exslt_saxon_expression_function(
    ctxt: *mut XmlXPathParserContext,
    nargs: c_int,
) {
    // SAFETY: the caller's contract — `ctxt` is the engine's live parser
    // context (or a test's); every call below is the C's own step in the same
    // order (saxon.c:84-117).
    unsafe {
        if nargs != 1 {
            // xmlXPathSetArityError (saxon.c:85).
            set_error(ctxt, XPATH_INVALID_ARITY, "saxon.c", 85);
            return;
        }
        let arg = xmlXPathPopString(ctxt);
        // xmlXPathCheckError || arg == NULL (saxon.c:90): the pop's own error
        // stands, and the type error is recorded over it (saxon.c:91).
        if ((*ctxt).error != XPATH_EXPRESSION_OK) || arg.is_null() {
            set_error(ctxt, XPATH_INVALID_TYPE, "saxon.c", 91);
            return;
        }
        let tctxt = xsltXPathGetTransformContext(ctxt);
        let xpath = (*ctxt).context.cast::<XmlXPathContext>();
        // The cache under the calling function's namespace URI (saxon.c:95-96):
        // the engine stamps `functionURI` before it calls a registered function
        // (xpath.c:13191-13196).
        let hash = xsltGetExtData(tctxt, (*xpath).functionURI);

        let mut ret = xmlHashLookup(hash, arg);
        if ret.is_null() {
            // The C compiles through libxml2's xmlXPathCtxtCompile
            // (saxon.c:101) — a banned import. libxslt's OWN xsltXPathCompile
            // compiles the same string in the stylesheet's XPath context
            // (xsltutils.c:2549-2594).
            let style = if tctxt.is_null() {
                core::ptr::null_mut()
            } else {
                (*tctxt.cast::<XsltTransformContext>())
                    .style
                    .cast::<c_void>()
            };
            ret = xsltXPathCompile(style, arg);
            if ret.is_null() {
                xmlFree(arg.cast::<c_void>());
                // xmlXPathSetError(XPATH_EXPR_ERROR) (saxon.c:104).
                set_error(ctxt, XPATH_EXPR_ERROR, "saxon.c", 104);
                return;
            }
            if xmlHashAddEntry(hash, arg, ret) < 0 {
                xmlXPathFreeCompExpr(ret);
                xmlFree(arg.cast::<c_void>());
                // xmlXPathSetError(XPATH_MEMORY_ERROR) (saxon.c:110).
                set_error(ctxt, XPATH_MEMORY_ERROR, "saxon.c", 110);
                return;
            }
        }

        xmlFree(arg.cast::<c_void>());

        // xmlXPathReturnExternal (saxon.c:117) = valuePush(ctxt,
        // xmlXPathWrapExternal(ret)) (xpathInternals.h:195-196): the compiled
        // expression rides the stack as a user object; the hash keeps ownership.
        value_push(ctxt, xmlXPathWrapExternal(ret));
    }
}

/// The hash-scan result of the recovery road: the popped compiled expression's
/// pointer and the entry name it was cached under (NULL until a match lands).
struct ExprFinder {
    expr: *mut c_void,
    name: *const c_char,
}

/// The [`xmlHashScan`] scanner of the recovery road: record the first entry
/// whose payload IS the popped compiled expression, keeping its name (the
/// expression string). The scan cannot stop early (hash.c:937-961 has no
/// break), but a compiled expression sits under exactly one name — the one
/// [`exslt_saxon_expression_function`] cached it under — so the first match is
/// the only match.
///
/// # Safety
///
/// `data` must be a live [`ExprFinder`]; libxml2 hands the scanner the stored
/// payloads and entry names, which stay live for the scan.
unsafe extern "C" fn saxon_expr_finder(
    payload: *mut c_void,
    data: *mut c_void,
    name: *const c_char,
) {
    // SAFETY: the caller's contract — libxml2's xmlHashScan runs the scanner
    // with the stored payload and the entry's name plus the userData the caller
    // passed; the writes are the finder's own fields.
    unsafe {
        let finder = &mut *(data as *mut ExprFinder);
        if finder.name.is_null() && payload == finder.expr {
            finder.name = name;
        }
    }
}

/// `exsltSaxonEvalFunction` (saxon.c:135-159): `saxon:eval()` — the external
/// object on the stack (a stored expression from `saxon:expression`) popped and
/// evaluated at the current node.
///
/// The top of the stack must be an external object (the C's
/// `xmlXPathStackIsExternal`, saxon.c:145); anything else is a type error. The
/// pop is libxml2's OWN `xmlXPathPopExternal` (saxon.c:150), which hands the
/// compiled expression back without freeing it — the cache owns it. The C
/// evaluates through libxml2's `xmlXPathCompiledEval` (saxon.c:152) — a banned
/// import — which keeps the evaluated OBJECT. This callback first tries the
/// engine road ([`crate::hosteval`]) through a RECOVERY step: the popped object
/// carries no string, so the module's cache is scanned (libxml2's OWN
/// `xmlHashScan`) for the entry whose payload IS that compiled expression, and
/// its name — the expression string — feeds the engine road, which answers the
/// evaluated object (copy-of/for-each over a node-set result agree with the
/// real xsltproc). On any failure it falls back to libxslt's OWN
/// `xsltEvalXPathStringNs` (templates.c:126-179): the same expression at the
/// transform's node with the context's namespaces, answered as a STRING —
/// identical under value-of/arithmetic/count-of, divergent in node-set contexts
/// (the documented limitation). A failed evaluation answers XPATH_EXPR_ERROR
/// (saxon.c:154); the string road stops the walk on failure (templates.c:166),
/// which the port undoes, as the func/dynamic ports do.
///
/// # Safety
///
/// `ctxt` must be a live parser context (the engine's own, or a test's); the
/// string road needs a transform context behind it, exactly as the C's
/// `xmlXPathCompiledEval` needs the evaluation context (a NULL transform context
/// answers the failure branch there; the engine road skips the variable lookup
/// without one, as the C's evaluation does).
unsafe extern "C" fn exslt_saxon_eval_function(ctxt: *mut XmlXPathParserContext, nargs: c_int) {
    // SAFETY: the caller's contract — `ctxt` is the engine's live parser
    // context (or a test's); every call below is the C's own step in the same
    // order (saxon.c:140-158), with the engine road tried before the string
    // road.
    unsafe {
        if nargs != 1 {
            // xmlXPathSetArityError (saxon.c:141).
            set_error(ctxt, XPATH_INVALID_ARITY, "saxon.c", 141);
            return;
        }
        // xmlXPathStackIsExternal (saxon.c:145, xpathInternals.h:222-223): the
        // top of the stack is a user object.
        let value = (*ctxt).value;
        if value.is_null() || (*value).type_ != XPATH_USERS {
            // xmlXPathSetTypeError (saxon.c:146).
            set_error(ctxt, XPATH_INVALID_TYPE, "saxon.c", 146);
            return;
        }
        let expr = xmlXPathPopExternal(ctxt);
        let tctxt = xsltXPathGetTransformContext(ctxt);
        let xpath = (*ctxt).context.cast::<XmlXPathContext>();
        // The engine road first (the C keeps the evaluated object): recover the
        // expression string from the module's cache by scanning for the entry
        // whose payload is the popped compiled expression.
        if !expr.is_null() && !xpath.is_null() {
            let hash = xsltGetExtData(tctxt, (*xpath).functionURI);
            let mut finder = ExprFinder {
                expr,
                name: core::ptr::null(),
            };
            xmlHashScan(
                hash,
                Some(saxon_expr_finder),
                &mut finder as *mut ExprFinder as *mut c_void,
            );
            if !finder.name.is_null() {
                let expr_str = CStr::from_ptr(finder.name).to_string_lossy().into_owned();
                let engine_obj = hosteval::eval_expr_to_object(
                    tctxt,
                    (*xpath).doc,
                    (*xpath).node,
                    (*xpath).namespaces.cast::<*mut c_void>(),
                    (*xpath).nsNr,
                    (*xpath).proximityPosition,
                    (*xpath).contextSize,
                    &expr_str,
                );
                if !engine_obj.is_null() {
                    value_push(ctxt, engine_obj);
                    return;
                }
            }
        }
        let mut s: *mut c_char = core::ptr::null_mut();
        if !tctxt.is_null() && !expr.is_null() {
            // xsltEvalXPathStringNs stops the walk on a failed eval
            // (templates.c:166); the C's xmlXPathCompiledEval leaves the state
            // alone — undo the stop (the same undo the func/dynamic ports ride).
            let saved_state = (*tctxt.cast::<XsltTransformContext>()).state;
            s = xsltEvalXPathStringNs(
                tctxt,
                expr,
                (*xpath).nsNr,
                (*xpath).namespaces.cast::<*mut c_void>(),
            );
            if s.is_null() {
                (*tctxt.cast::<XsltTransformContext>()).state = saved_state;
            }
        }
        if !s.is_null() {
            let ret = xmlXPathNewCString(s);
            xmlFree(s.cast::<c_void>());
            value_push(ctxt, ret);
        } else {
            // xmlXPathSetError(XPATH_EXPR_ERROR) (saxon.c:154).
            set_error(ctxt, XPATH_EXPR_ERROR, "saxon.c", 154);
        }
    }
}

/// `exsltSaxonEvaluateFunction` (saxon.c:178-187): `saxon:evaluate()` — the
/// shorthand for `saxon:eval(saxon:expression(string))`.
///
/// The C keeps the evaluated OBJECT (saxon.c:152 — `xmlXPathCompiledEval`
/// answers the node-set, fragment, number, boolean or string the expression
/// produced), so this callback first tries the engine road ([`crate::hosteval`]),
/// which evaluates the argument string against a copy of the host tree and wraps
/// the answer back into a libxml2 object; on any failure it falls back to the
/// C's chaining (expression + eval, the string road), which answers the result's
/// STRING value. The engine road needs NO instruction node, so a
/// `saxon:evaluate` inside a top-level variable answers here where the string
/// road's `xsltEvalXPathStringNs` fails on the NULL inst (templates.c:136).
///
/// # Safety
///
/// `ctxt` must be a live parser context (the engine's own, or a test's).
unsafe extern "C" fn exslt_saxon_evaluate_function(ctxt: *mut XmlXPathParserContext, nargs: c_int) {
    // SAFETY: the caller's contract — `ctxt` is the engine's live parser
    // context (or a test's); the engine road peeks the argument string off the
    // stack WITHOUT popping it (the fall-back road's expression pops it), and
    // the two calls below are the C's own steps in the same order
    // (saxon.c:185-186).
    unsafe {
        if nargs != 1 {
            // xmlXPathSetArityError (saxon.c:181).
            set_error(ctxt, XPATH_INVALID_ARITY, "saxon.c", 181);
            return;
        }
        let xpath = (*ctxt).context.cast::<XmlXPathContext>();
        if !xpath.is_null() {
            let top = (*ctxt).value;
            if !top.is_null() && (*top).type_ == XPATH_STRING && !(*top).stringval.is_null() {
                let tctxt = xsltXPathGetTransformContext(ctxt);
                let expr = CStr::from_ptr((*top).stringval)
                    .to_string_lossy()
                    .into_owned();
                let engine_obj = hosteval::eval_expr_to_object(
                    tctxt,
                    (*xpath).doc,
                    (*xpath).node,
                    (*xpath).namespaces.cast::<*mut c_void>(),
                    (*xpath).nsNr,
                    (*xpath).proximityPosition,
                    (*xpath).contextSize,
                    &expr,
                );
                if !engine_obj.is_null() {
                    // The argument string is popped off the stack and freed; the
                    // evaluated object takes its place. The C's expression pops
                    // the string and its eval pops the compiled expression and
                    // pushes the result — net: the string out, the result in.
                    let arg = value_pop(ctxt);
                    if !arg.is_null() {
                        xmlXPathFreeObject(arg);
                    }
                    value_push(ctxt, engine_obj);
                    return;
                }
            }
        }
        // The C's chaining (saxon.c:185-186): expression + eval. The argument
        // string is still on the stack (it was only peeked), so the expression
        // road pops it as the C does; no error check between them — when the
        // expression road fails nothing was pushed and the eval road sees
        // whatever sits below, its own type check answering, as in the C.
        exslt_saxon_expression_function(ctxt, 1);
        exslt_saxon_eval_function(ctxt, 1);
    }
}

/// `exsltSaxonSystemIdFunction` (saxon.c:198-213): `saxon:systemId()` — the
/// document being styled's URI, or the empty string when it carries none.
///
/// # Safety
///
/// `ctxt` must be NULL or a live parser context (the C answers without pushing
/// on a NULL context, saxon.c:201-202).
unsafe extern "C" fn exslt_saxon_system_id_function(
    ctxt: *mut XmlXPathParserContext,
    nargs: c_int,
) {
    // SAFETY: the caller's contract — `ctxt` is NULL or a live parser context;
    // every read below is the C's own step in the same order (saxon.c:201-212).
    unsafe {
        if ctxt.is_null() {
            return;
        }
        if nargs != 0 {
            // xmlXPathSetArityError (saxon.c:204).
            set_error(ctxt, XPATH_INVALID_ARITY, "saxon.c", 204);
            return;
        }
        let xpath = (*ctxt).context.cast::<XmlXPathContext>();
        let doc = if xpath.is_null() {
            core::ptr::null_mut()
        } else {
            (*xpath).doc
        };
        let url = if doc.is_null() {
            core::ptr::null()
        } else {
            (*doc).url
        };
        if !url.is_null() {
            value_push(ctxt, xmlXPathNewString(url));
        } else {
            value_push(ctxt, xmlXPathNewString(c"".as_ptr()));
        }
    }
}

/// `exsltSaxonLineNumberFunction` (saxon.c:234-291): `saxon:line-number()` and
/// `saxon:line-number([node-set])` — the line number of the context node, or of
/// the first node of the argument node-set in document order.
///
/// With no argument the context node is read (saxon.c:241); with one the top of
/// the stack must be a node-set (saxon.c:246-251 — a transform error and
/// XPATH_INVALID_TYPE otherwise), and the scan picks the first node in document
/// order through libxml2's OWN `xmlXPathCmpNodes` (saxon.c:258). A namespace
/// declaration node is walked to its owner element through the `ns->next` field
/// (saxon.c:271-283 — the XPath module sets the owner there). The answer is a
/// number: the node's line, or -1 when it carries none (a document node does —
/// `xmlGetLineNoInternal` does not descend into one, tree.c:4749-4787).
///
/// # Safety
///
/// `ctxt` must be a live parser context (the engine's own, or a test's).
unsafe extern "C" fn exslt_saxon_line_number_function(
    ctxt: *mut XmlXPathParserContext,
    nargs: c_int,
) {
    // SAFETY: the caller's contract — `ctxt` is the engine's live parser
    // context (or a test's); every call below is the C's own step in the same
    // order (saxon.c:240-290). The transform-error call with `%d` passes nargs
    // as its vararg, exactly as the C does (saxon.c:264-266); the other two
    // calls carry no format specifiers.
    unsafe {
        let mut cur: *mut XmlNode = core::ptr::null_mut();
        let mut obj: *mut XmlXPathObject = core::ptr::null_mut();
        let mut line_no: c_long = -1;

        if nargs == 0 {
            cur = (*(*ctxt).context.cast::<XmlXPathContext>()).node;
        } else if nargs == 1 {
            let value = (*ctxt).value;
            if value.is_null() || (*value).type_ != XPATH_NODESET {
                // "saxon:line-number() : invalid arg expecting a node-set\n"
                // (saxon.c:247-248) + the code record (saxon.c:249).
                xsltTransformError(
                    xsltXPathGetTransformContext(ctxt),
                    core::ptr::null_mut(),
                    core::ptr::null_mut(),
                    c"saxon:line-number() : invalid arg expecting a node-set\n".as_ptr(),
                );
                (*ctxt).error = XPATH_INVALID_TYPE;
                return;
            }
            obj = value_pop(ctxt);
            let nodelist = (*obj).nodesetval.cast::<XmlNodeSet>();
            if !nodelist.is_null() && (*nodelist).nodeNr > 0 {
                cur = *(*nodelist).nodeTab.cast::<*mut XmlNode>();
                for i in 1..(*nodelist).nodeNr {
                    let other = *(*nodelist).nodeTab.add(i as usize);
                    if xmlXPathCmpNodes(cur.cast::<c_void>(), other.cast::<c_void>()) == -1 {
                        cur = other.cast::<XmlNode>();
                    }
                }
            }
        } else {
            // "saxon:line-number() : invalid number of args %d\n"
            // (saxon.c:264-266) + the code record (saxon.c:267).
            xsltTransformError(
                xsltXPathGetTransformContext(ctxt),
                core::ptr::null_mut(),
                core::ptr::null_mut(),
                c"saxon:line-number() : invalid number of args %d\n".as_ptr(),
                nargs,
            );
            (*ctxt).error = XPATH_INVALID_ARITY;
            return;
        }

        if !cur.is_null() && (*cur).type_ == XML_NAMESPACE_DECL {
            // The XPath module sets the owner element of a ns-node on the
            // ns->next field (saxon.c:271-276).
            cur = (*cur.cast::<XmlNs>()).next.cast::<XmlNode>();
            if cur.is_null() || (*cur).type_ != XML_ELEMENT_NODE {
                xsltGenericError(
                    xsltGenericErrorContext,
                    c"Internal error in exsltSaxonLineNumberFunction: Cannot retrieve the doc of a namespace node.\n"
                        .as_ptr(),
                );
                cur = core::ptr::null_mut();
            }
        }

        if !cur.is_null() {
            line_no = xmlGetLineNo(cur.cast::<c_void>());
        }

        value_push(ctxt, xmlXPathNewFloat(line_no as f64));

        xmlXPathFreeObject(obj);
    }
}

// ---------------------------------------------------------------------------
// The registration (saxon.c:298-318).
// ---------------------------------------------------------------------------

/// The registrations `exsltSaxonRegister` (saxon.c:298-318) makes: the module
/// (its per-transform hash init/shutdown) and the five functions
/// `expression`, `eval`, `evaluate`, `line-number`, `systemId` as XPath
/// functions, all under SAXON_NAMESPACE (exslt.h:79). saxon.c has no per-context
/// register entry point.
pub(super) fn register_saxon() {
    // SAFETY: the name/URI are static NUL-terminated strings this crate owns;
    // the callbacks are code addresses — our own functions — stored by the
    // registry, never called through this view.
    unsafe {
        xsltRegisterExtModule(
            SAXON_NS.as_ptr(),
            Some(exslt_saxon_init),
            Some(exslt_saxon_shutdown),
        );
        xsltRegisterExtModuleFunction(
            c"expression".as_ptr(),
            SAXON_NS.as_ptr(),
            Some(exslt_saxon_expression_function),
        );
        xsltRegisterExtModuleFunction(
            c"eval".as_ptr(),
            SAXON_NS.as_ptr(),
            Some(exslt_saxon_eval_function),
        );
        xsltRegisterExtModuleFunction(
            c"evaluate".as_ptr(),
            SAXON_NS.as_ptr(),
            Some(exslt_saxon_evaluate_function),
        );
        xsltRegisterExtModuleFunction(
            c"line-number".as_ptr(),
            SAXON_NS.as_ptr(),
            Some(exslt_saxon_line_number_function),
        );
        xsltRegisterExtModuleFunction(
            c"systemId".as_ptr(),
            SAXON_NS.as_ptr(),
            Some(exslt_saxon_system_id_function),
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
    // The registry read the registration test pins (extensions.h:130-132) —
    // test-only, so it lives here, not in the production imports.
    pub(super) fn xsltExtModuleFunctionLookup(
        name: *const c_char,
        uri: *const c_char,
    ) -> *mut c_void;
    pub(super) fn xsltParseStylesheetFile(filename: *const c_char) -> *mut c_void;
    pub(super) fn xsltApplyStylesheet(
        style: *mut c_void,
        doc: *mut c_void,
        params: *mut *const c_char,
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
    // A new element with text content under a parent — the node-set tests build
    // `<i>1</i>` children with it.
    pub(super) fn xmlNewTextChild(
        parent: *mut XmlNode,
        ns: *mut XmlNs,
        name: *const c_char,
        content: *const c_char,
    ) -> *mut XmlNode;
}

#[cfg(all(test, windows))]
use crate::common::xmlAddChild;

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

    /// The full `_xmlXPathContext` size (the layout pin): the hermetic
    /// contexts that carry one allocate it in full.
    const XPATH_CONTEXT_SIZE: usize = 368;

    /// A zero-filled parser context with a one-slot value stack — the shape the
    /// host's own exchange builds and libxml2's `xmlXPathNewParserContext`
    /// leaves (xpath.c:6240-6264). `one` is parked on the stack when present;
    /// `with_context` hangs a zero-filled evaluation context off it (for the
    /// callbacks that read `context->node`/`context->doc`).
    ///
    /// # Safety
    ///
    /// The caller owns the blocks and frees them through [`free_ctxt`].
    #[cfg(windows)]
    unsafe fn hermetic_ctxt(
        one: Option<*mut XmlXPathObject>,
        with_context: bool,
    ) -> *mut XmlXPathParserContext {
        // SAFETY: the caller's contract — this test helper owns the blocks it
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
            if with_context {
                let xpath = xmlMalloc(XPATH_CONTEXT_SIZE).cast::<XmlXPathContext>();
                core::ptr::write_bytes(xpath.cast::<u8>(), 0, XPATH_CONTEXT_SIZE);
                (*ctxt).context = xpath.cast::<c_void>();
            }
            ctxt
        }
    }

    /// Frees a hermetic context's evaluation context, stack and block (the
    /// objects on it are freed by the caller first).
    ///
    /// # Safety
    ///
    /// `ctxt` must be a hermetic block from [`hermetic_ctxt`].
    #[cfg(windows)]
    unsafe fn free_ctxt(ctxt: *mut XmlXPathParserContext) {
        // SAFETY: the caller's contract — `ctxt` is a hermetic block from
        // [`hermetic_ctxt`]; the frees release the evaluation context (when one
        // was hung), the stack and the block.
        unsafe {
            if !(*ctxt).context.is_null() {
                xmlFree((*ctxt).context);
            }
            xmlFree((*ctxt).valueTab.cast::<c_void>());
            xmlFree(ctxt.cast::<c_void>());
        }
    }

    #[cfg(windows)]
    #[test]
    fn saxon_register_fills_the_module_registry() {
        // Serializes against the other registry-touching tests (see the lock).
        let _guard = crate::exslt_reg_lock();
        unsafe {
            register_saxon();
            for name in [
                c"expression".as_ptr(),
                c"eval".as_ptr(),
                c"evaluate".as_ptr(),
                c"line-number".as_ptr(),
                c"systemId".as_ptr(),
            ] {
                assert!(
                    !xsltExtModuleFunctionLookup(name, SAXON_NS.as_ptr()).is_null(),
                    "saxon function not registered"
                );
            }
        }
    }

    #[cfg(windows)]
    #[test]
    fn the_module_data_is_a_hash_that_frees_its_expressions() {
        // Serializes against the other tests that enter libxml2/libxslt.
        let _guard = crate::exslt_reg_lock();
        unsafe {
            // The init builds the cache; an expression compiled and stored under
            // its string is found by lookup; the shutdown frees the table and,
            // through the deallocator, the expression with it (saxon.c:28, 34, 50).
            let hash = exslt_saxon_init(core::ptr::null_mut(), core::ptr::null());
            assert!(!hash.is_null(), "the module data is NULL");
            let comp = xsltXPathCompile(core::ptr::null_mut(), c"1+1".as_ptr());
            assert!(!comp.is_null(), "the expression did not compile");
            assert_eq!(xmlHashAddEntry(hash, c"1+1".as_ptr(), comp), 0);
            assert_eq!(xmlHashLookup(hash, c"1+1".as_ptr()), comp);
            exslt_saxon_shutdown(core::ptr::null_mut(), core::ptr::null(), hash);
        }
    }

    #[cfg(windows)]
    #[test]
    fn the_functions_raise_on_a_wrong_argument_count() {
        // Serializes against the other tests that enter libxml2/libxslt.
        let _guard = crate::exslt_reg_lock();
        unsafe {
            // expression/eval/evaluate/systemId: the arity roads answer before
            // any pop (saxon.c:84-87, 140-143, 180-183, 203-206).
            let ctxt = hermetic_ctxt(None, false);
            exslt_saxon_expression_function(ctxt, 0);
            assert_eq!((*ctxt).error, XPATH_INVALID_ARITY);
            assert_eq!((*ctxt).valueNr, 0);
            free_ctxt(ctxt);

            let ctxt = hermetic_ctxt(None, false);
            exslt_saxon_eval_function(ctxt, 0);
            assert_eq!((*ctxt).error, XPATH_INVALID_ARITY);
            assert_eq!((*ctxt).valueNr, 0);
            free_ctxt(ctxt);

            let ctxt = hermetic_ctxt(None, false);
            exslt_saxon_evaluate_function(ctxt, 2);
            assert_eq!((*ctxt).error, XPATH_INVALID_ARITY);
            assert_eq!((*ctxt).valueNr, 0);
            free_ctxt(ctxt);

            let ctxt = hermetic_ctxt(None, false);
            exslt_saxon_system_id_function(ctxt, 1);
            assert_eq!((*ctxt).error, XPATH_INVALID_ARITY);
            assert_eq!((*ctxt).valueNr, 0);
            free_ctxt(ctxt);

            // line-number with two arguments: the transform error carries the
            // count as its %d (saxon.c:264-267).
            let ctxt = hermetic_ctxt(None, false);
            exslt_saxon_line_number_function(ctxt, 2);
            assert_eq!((*ctxt).error, XPATH_INVALID_ARITY);
            assert_eq!((*ctxt).valueNr, 0);
            free_ctxt(ctxt);
        }
    }

    #[cfg(windows)]
    #[test]
    fn eval_raises_when_the_top_is_not_an_external_object() {
        // Serializes against the other tests that enter libxml2/libxslt.
        let _guard = crate::exslt_reg_lock();
        unsafe {
            // A string on the stack: the C's xmlXPathStackIsExternal fails
            // (saxon.c:145-148), the type error is recorded, nothing is popped.
            let arg = xmlXPathNewCString(c"s".as_ptr());
            let ctxt = hermetic_ctxt(Some(arg), false);
            exslt_saxon_eval_function(ctxt, 1);
            assert_eq!((*ctxt).error, XPATH_INVALID_TYPE);
            assert_eq!((*ctxt).valueNr, 1);
            xmlXPathFreeObject(arg);
            free_ctxt(ctxt);
        }
    }

    #[cfg(windows)]
    #[test]
    fn expression_raises_on_an_empty_stack() {
        // Serializes against the other tests that enter libxml2/libxslt.
        let _guard = crate::exslt_reg_lock();
        unsafe {
            // The pop records its own operand error, and the C's check turns it
            // into the type error (saxon.c:89-93); nothing is pushed.
            let ctxt = hermetic_ctxt(None, false);
            exslt_saxon_expression_function(ctxt, 1);
            assert_eq!((*ctxt).error, XPATH_INVALID_TYPE);
            assert_eq!((*ctxt).valueNr, 0);
            free_ctxt(ctxt);
        }
    }

    #[cfg(windows)]
    #[test]
    fn line_number_raises_on_a_non_node_set_argument() {
        // Serializes against the other tests that enter libxml2/libxslt.
        let _guard = crate::exslt_reg_lock();
        unsafe {
            // A string where a node-set is expected: the transform error prints
            // (saxon.c:247-248) and the type error is recorded (saxon.c:249);
            // nothing is popped or pushed.
            let arg = xmlXPathNewCString(c"s".as_ptr());
            let ctxt = hermetic_ctxt(Some(arg), false);
            exslt_saxon_line_number_function(ctxt, 1);
            assert_eq!((*ctxt).error, XPATH_INVALID_TYPE);
            assert_eq!((*ctxt).valueNr, 1);
            xmlXPathFreeObject(arg);
            free_ctxt(ctxt);
        }
    }

    #[cfg(windows)]
    #[test]
    fn system_id_answers_an_empty_string_without_a_url() {
        // Serializes against the other tests that enter libxml2/libxslt.
        let _guard = crate::exslt_reg_lock();
        unsafe {
            // A context with no document: the C's else-arm pushes the empty
            // string (saxon.c:211-212).
            let ctxt = hermetic_ctxt(None, true);
            exslt_saxon_system_id_function(ctxt, 0);
            assert_eq!((*ctxt).error, XPATH_EXPRESSION_OK);
            let ret = (*ctxt).value;
            assert_eq!(CStr::from_ptr((*ret).stringval).to_str().unwrap(), "");
            xmlXPathFreeObject(ret);
            free_ctxt(ctxt);
        }
    }

    /// The stylesheet the end-to-end test transforms — one whose output the
    /// real xsltproc answered byte-for-byte (2026-12-23). It exercises every road: a number result,
    /// the expression/eval exchange (twice — the second call hits the cache), a string result, a
    /// boolean result (identical under value-of), the node-set line-number scan, the context-node
    /// line-number (the document node carries no line — -1) and the systemId of a document without
    /// a URL.
    #[cfg(windows)]
    const STYLE_XSL: &str = "<?xml version=\"1.0\"?>\n<xsl:stylesheet version=\"1.0\" xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\" xmlns:saxon=\"http://icl.com/saxon\"><xsl:output method=\"xml\"/><xsl:template match=\"/\"><o><a><xsl:value-of select=\"saxon:evaluate('1+2')\"/></a><b><xsl:value-of select=\"saxon:eval(saxon:expression('3*4'))\"/></b><c><xsl:value-of select=\"saxon:eval(saxon:expression('3*4'))\"/></c><d><xsl:value-of select=\"saxon:evaluate('&quot;text&quot;')\"/></d><e><xsl:value-of select=\"saxon:evaluate('true()')\"/></e><f><xsl:value-of select=\"saxon:line-number(/doc/elem)\"/></f><g><xsl:value-of select=\"saxon:line-number(/doc/a | /doc/elem)\"/></g><h><xsl:value-of select=\"saxon:line-number()\"/></h><i>[<xsl:value-of select=\"saxon:systemId()\"/>]</i></o></xsl:template></xsl:stylesheet>\n";

    /// The real xsltproc's stdout bytes for [`STYLE_XSL`] over a document built in memory with
    /// `<a>` at line 3 and `<elem>` at line 4 (recorded 2026-12-23) — with the
    /// systemId field the C's own else-arm answers for a document without a URL (saxon.c:211-212;
    /// the probe's input carried a file URL, the in-memory document does not). The answer both
    /// engines owe.
    #[cfg(windows)]
    const EXPECTED: &[u8] = b"<?xml version=\"1.0\"?>\n<o xmlns:saxon=\"http://icl.com/saxon\"><a>3</a><b>12</b><c>12</c><d>text</d><e>true</e><f>4</f><g>3</g><h>-1</h><i>[]</i></o>\n";

    #[cfg(windows)]
    #[test]
    fn the_saxon_module_transforms_end_to_end() {
        // Serializes against the other registry-touching tests (see the lock).
        let _guard = crate::exslt_reg_lock();
        unsafe {
            xsltInitGlobals();
            register_saxon();

            // The stylesheet path must carry FORWARD slashes: libxslt resolves
            // hrefs as URIs, and a backslash path fails to load (the same
            // hazard the corpus soak hit). The URI is a CString: a Rust String's
            // buffer is NOT NUL-terminated, and libxslt reads it as a C string,
            // running past the end into heap garbage without one.
            let path = std::env::temp_dir()
                .join(format!("safexslt-exslt-saxon-{}.xsl", std::process::id()));
            std::fs::write(&path, STYLE_XSL).unwrap();
            let uri = std::ffi::CString::new(path.to_str().unwrap().replace('\\', "/")).unwrap();
            let style = xsltParseStylesheetFile(uri.as_ptr().cast::<c_char>());
            assert!(!style.is_null(), "the stylesheet did not parse");

            // The document: <doc><a/><elem/></doc>, built in memory. The line
            // numbers the parser would have stamped are written by hand (the
            // layout view exposes them), so the line-number roads have answers
            // to find: <a> at 3, <elem> at 4.
            let doc = xmlNewDoc(c"1.0".as_ptr());
            let root = xmlNewNode(core::ptr::null_mut(), c"doc".as_ptr());
            xmlDocSetRootElement(doc, root);
            let a = xmlNewNode(core::ptr::null_mut(), c"a".as_ptr());
            xmlAddChild(root, a);
            let elem = xmlNewNode(core::ptr::null_mut(), c"elem".as_ptr());
            xmlAddChild(root, elem);
            (*a.cast::<XmlNode>()).line = 3;
            (*elem.cast::<XmlNode>()).line = 4;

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

    /// The node-set-result stylesheet: a `saxon:evaluate` node-set used in `xsl:copy-of`,
    /// `xsl:for-each` and `count` — the shapes the string road answers as strings but the C keeps
    /// as the evaluated object.
    #[cfg(windows)]
    const STYLE_NODESET: &str = "<?xml version=\"1.0\"?><xsl:stylesheet version=\"1.0\" xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\" xmlns:saxon=\"http://icl.com/saxon\"><xsl:output method=\"xml\"/><xsl:template match=\"/\"><o><a><xsl:copy-of select=\"saxon:evaluate('//i')\"/></a><b><xsl:for-each select=\"saxon:evaluate('//i')\"><xsl:value-of select=\"text()\"/>,</xsl:for-each></b><c><xsl:value-of select=\"count(saxon:evaluate('//i'))\"/></c></o></xsl:template></xsl:stylesheet>";

    /// The real xsltproc's stdout bytes for [`STYLE_NODESET`] over
    /// `<r><i>1</i><i>2</i><i>3</i></r>` (recorded 2026-12-23) — the answer both engines owe.
    #[cfg(windows)]
    const EXPECTED_NODESET: &[u8] = b"<?xml version=\"1.0\"?>\n<o xmlns:saxon=\"http://icl.com/saxon\"><a><i>1</i><i>2</i><i>3</i></a><b>1,2,3,</b><c>3</c></o>\n";

    #[cfg(windows)]
    #[test]
    fn the_node_set_evaluate_keeps_the_evaluated_object() {
        // Serializes against the other registry-touching tests (see the lock).
        let _guard = crate::exslt_reg_lock();
        unsafe {
            xsltInitGlobals();
            register_saxon();

            // The stylesheet path must carry FORWARD slashes (the same hazard the
            // scalar end-to-end test hit) and the URI is a NUL-terminated CString.
            let path = std::env::temp_dir().join(format!(
                "safexslt-exslt-saxon-ns-{}.xsl",
                std::process::id()
            ));
            std::fs::write(&path, STYLE_NODESET).unwrap();
            let uri = std::ffi::CString::new(path.to_str().unwrap().replace('\\', "/")).unwrap();
            let style = xsltParseStylesheetFile(uri.as_ptr().cast::<c_char>());
            assert!(!style.is_null(), "the stylesheet did not parse");

            let doc = xmlNewDoc(c"1.0".as_ptr());
            let root = xmlNewNode(core::ptr::null_mut(), c"r".as_ptr());
            xmlDocSetRootElement(doc, root);
            xmlNewTextChild(
                root.cast::<XmlNode>(),
                core::ptr::null_mut(),
                c"i".as_ptr(),
                c"1".as_ptr(),
            );
            xmlNewTextChild(
                root.cast::<XmlNode>(),
                core::ptr::null_mut(),
                c"i".as_ptr(),
                c"2".as_ptr(),
            );
            xmlNewTextChild(
                root.cast::<XmlNode>(),
                core::ptr::null_mut(),
                c"i".as_ptr(),
                c"3".as_ptr(),
            );

            let res = xsltApplyStylesheet(style, doc, core::ptr::null_mut());
            assert!(!res.is_null(), "the transform produced no result");
            let mut txt: *mut c_void = core::ptr::null_mut();
            let mut len: c_int = 0;
            xsltSaveResultToString(&mut txt, &mut len, res, style);
            assert!(len > 0, "the result serialized to nothing");
            let got = std::slice::from_raw_parts(txt.cast::<u8>(), len as usize);
            assert_eq!(got, EXPECTED_NODESET);

            xmlFree(txt);
            xmlFreeDoc(res);
            xmlFreeDoc(doc);
            xsltFreeStylesheet(style);
            std::fs::remove_file(&path).ok();
        }
    }

    /// The node-set-result stylesheet for a DIRECT `saxon:eval` call:
    /// `saxon:eval(saxon:expression('//i'))` used in `xsl:copy-of`, `xsl:for-each` and `count` —
    /// the shapes the string road answered as strings before the recovery road (the cache scan for
    /// the expression string) existed; the `<d>` field keeps a scalar result (the second
    /// `saxon:expression` call hits the cache).
    #[cfg(windows)]
    const STYLE_EVAL_NS: &str = "<?xml version=\"1.0\"?><xsl:stylesheet version=\"1.0\" xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\" xmlns:saxon=\"http://icl.com/saxon\"><xsl:output method=\"xml\"/><xsl:template match=\"/\"><o><a><xsl:copy-of select=\"saxon:eval(saxon:expression('//i'))\"/></a><b><xsl:for-each select=\"saxon:eval(saxon:expression('//i'))\"><xsl:value-of select=\"text()\"/>,</xsl:for-each></b><c><xsl:value-of select=\"count(saxon:eval(saxon:expression('//i')))\"/></c><d><xsl:value-of select=\"saxon:eval(saxon:expression('3*4'))\"/></d></o></xsl:template></xsl:stylesheet>";

    /// The real xsltproc's stdout bytes for [`STYLE_EVAL_NS`] over
    /// `<r><i>1</i><i>2</i><i>3</i></r>` (recorded 2026-12-23) — the answer both engines owe.
    #[cfg(windows)]
    const EXPECTED_EVAL_NS: &[u8] = b"<?xml version=\"1.0\"?>\n<o xmlns:saxon=\"http://icl.com/saxon\"><a><i>1</i><i>2</i><i>3</i></a><b>1,2,3,</b><c>3</c><d>12</d></o>\n";

    #[cfg(windows)]
    #[test]
    fn a_direct_eval_keeps_the_evaluated_object() {
        // Serializes against the other registry-touching tests (see the lock).
        let _guard = crate::exslt_reg_lock();
        unsafe {
            xsltInitGlobals();
            register_saxon();

            // The stylesheet path must carry FORWARD slashes (the same hazard the
            // scalar end-to-end test hit) and the URI is a NUL-terminated CString.
            let path = std::env::temp_dir().join(format!(
                "safexslt-exslt-saxon-evalns-{}.xsl",
                std::process::id()
            ));
            std::fs::write(&path, STYLE_EVAL_NS).unwrap();
            let uri = std::ffi::CString::new(path.to_str().unwrap().replace('\\', "/")).unwrap();
            let style = xsltParseStylesheetFile(uri.as_ptr().cast::<c_char>());
            assert!(!style.is_null(), "the stylesheet did not parse");

            let doc = xmlNewDoc(c"1.0".as_ptr());
            let root = xmlNewNode(core::ptr::null_mut(), c"r".as_ptr());
            xmlDocSetRootElement(doc, root);
            xmlNewTextChild(
                root.cast::<XmlNode>(),
                core::ptr::null_mut(),
                c"i".as_ptr(),
                c"1".as_ptr(),
            );
            xmlNewTextChild(
                root.cast::<XmlNode>(),
                core::ptr::null_mut(),
                c"i".as_ptr(),
                c"2".as_ptr(),
            );
            xmlNewTextChild(
                root.cast::<XmlNode>(),
                core::ptr::null_mut(),
                c"i".as_ptr(),
                c"3".as_ptr(),
            );

            let res = xsltApplyStylesheet(style, doc, core::ptr::null_mut());
            assert!(!res.is_null(), "the transform produced no result");
            let mut txt: *mut c_void = core::ptr::null_mut();
            let mut len: c_int = 0;
            xsltSaveResultToString(&mut txt, &mut len, res, style);
            assert!(len > 0, "the result serialized to nothing");
            let got = std::slice::from_raw_parts(txt.cast::<u8>(), len as usize);
            assert_eq!(got, EXPECTED_EVAL_NS);

            xmlFree(txt);
            xmlFreeDoc(res);
            xmlFreeDoc(doc);
            xsltFreeStylesheet(style);
            std::fs::remove_file(&path).ok();
        }
    }

    /// A `saxon:evaluate` inside a TOP-LEVEL variable: the string road's `xsltEvalXPathStringNs`
    /// needs the instruction node (templates.c:136), NULL while a top-level variable is evaluated,
    /// so it answers the failure branch there; the engine road needs no instruction. Byte-identical
    /// to our probes.
    #[cfg(windows)]
    const STYLE_VAR: &str = "<?xml version=\"1.0\"?><xsl:stylesheet version=\"1.0\" xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\" xmlns:saxon=\"http://icl.com/saxon\"><xsl:output method=\"xml\"/><xsl:variable name=\"v\" select=\"saxon:evaluate('//i')\"/><xsl:template match=\"/\"><o><a><xsl:copy-of select=\"$v\"/></a><b><xsl:value-of select=\"count($v)\"/></b></o></xsl:template></xsl:stylesheet>";

    /// The real xsltproc's stdout bytes for [`STYLE_VAR`] over `<r><i>1</i><i>2</i><i>3</i></r>`
    /// (recorded 2026-12-23).
    #[cfg(windows)]
    const EXPECTED_VAR: &[u8] = b"<?xml version=\"1.0\"?>\n<o xmlns:saxon=\"http://icl.com/saxon\"><a><i>1</i><i>2</i><i>3</i></a><b>3</b></o>\n";

    #[cfg(windows)]
    #[test]
    fn a_top_level_variable_evaluate_answers_the_node_set() {
        // Serializes against the other registry-touching tests (see the lock).
        let _guard = crate::exslt_reg_lock();
        unsafe {
            xsltInitGlobals();
            register_saxon();

            let path = std::env::temp_dir().join(format!(
                "safexslt-exslt-saxon-var-{}.xsl",
                std::process::id()
            ));
            std::fs::write(&path, STYLE_VAR).unwrap();
            let uri = std::ffi::CString::new(path.to_str().unwrap().replace('\\', "/")).unwrap();
            let style = xsltParseStylesheetFile(uri.as_ptr().cast::<c_char>());
            assert!(!style.is_null(), "the stylesheet did not parse");

            let doc = xmlNewDoc(c"1.0".as_ptr());
            let root = xmlNewNode(core::ptr::null_mut(), c"r".as_ptr());
            xmlDocSetRootElement(doc, root);
            xmlNewTextChild(
                root.cast::<XmlNode>(),
                core::ptr::null_mut(),
                c"i".as_ptr(),
                c"1".as_ptr(),
            );
            xmlNewTextChild(
                root.cast::<XmlNode>(),
                core::ptr::null_mut(),
                c"i".as_ptr(),
                c"2".as_ptr(),
            );
            xmlNewTextChild(
                root.cast::<XmlNode>(),
                core::ptr::null_mut(),
                c"i".as_ptr(),
                c"3".as_ptr(),
            );

            let res = xsltApplyStylesheet(style, doc, core::ptr::null_mut());
            assert!(!res.is_null(), "the transform produced no result");
            let mut txt: *mut c_void = core::ptr::null_mut();
            let mut len: c_int = 0;
            xsltSaveResultToString(&mut txt, &mut len, res, style);
            assert!(len > 0, "the result serialized to nothing");
            let got = std::slice::from_raw_parts(txt.cast::<u8>(), len as usize);
            assert_eq!(got, EXPECTED_VAR);

            xmlFree(txt);
            xmlFreeDoc(res);
            xmlFreeDoc(doc);
            xsltFreeStylesheet(style);
            std::fs::remove_file(&path).ok();
        }
    }
}
