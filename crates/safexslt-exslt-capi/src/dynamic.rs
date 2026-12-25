//! The EXSLT dynamic module — the port of libexslt's `dynamic.c`:
//! `dyn:evaluate` and `dyn:map`, registered into our libxslt.dll by
//! [`crate::exsltDynRegister`] (dynamic.c:287-296).
//!
//! WHERE THE CALLBACKS RUN. Our libxslt.dll's engine answers `dyn:evaluate`
//! and `dyn:map` from its OWN EXSLT table, so a transform through it never
//! consults the registry — the entries below are the drop-in's contract, not
//! its road. The registered callbacks run wherever a libxslt that DOES
//! dispatch them meets this library: the unit-test process (its loader picks
//! the real libxslt.dll from PATH, so the callbacks run inside libxml2's own
//! XPath engine) and any host that pairs our `exslt.dll` with the real
//! `libxslt.dll`. The ports are therefore real ports of dynamic.c:46-278, not
//! stubs.
//!
//! WHAT IS IMPORTED AND WHY. The registration entry point and the module's
//! helpers are libxslt's exported functions; the value stack's `valuePush` and
//! the generic-error handlers are reused from the common module (same name
//! story — ported or declared without varargs). The evaluation road is the one
//! that differs from the C: the C evaluates the string through libxml2's
//! `xmlXPathEval` / `xmlXPathCtxtCompile` / `xmlXPathCompiledEval` — names this
//! crate may not import (the gate bans libxml2's XPath Eval/Compile roads) —
//! and keeps the evaluated OBJECT (a node-set, fragment, number, boolean or
//! string). So both callbacks first try this library's OWN engine
//! ([`crate::hosteval`]): it evaluates the same string against a copy of the
//! host tree and wraps the answer back into a libxml2 object, so a node-set /
//! boolean / number result stays the object the C keeps (copy-of/for-each over
//! it agree with the real xsltproc) and the road needs NO instruction node, so
//! a `dyn:evaluate`/`dyn:map` inside a top-level variable answers where the C
//! evaluates. Any failure of that road falls back to libxslt's OWN
//! `xsltXPathCompile` + `xsltEvalXPathStringNs` (templates.c:126-179), which
//! answers the result's STRING — identical under value-of/arithmetic/count-of,
//! divergent only when the result is used in a node-set context (the documented
//! limitation func:result's road carries too).
//!
//! The imports link through raw-dylib against `libxslt.dll`/`libxml2.dll` on
//! Windows and through `-lxslt`/`-lxml2` elsewhere, so [`register_dyn`]
//! registers on every platform.

use core::ffi::{c_char, c_int, c_void};

use crate::common::{
    set_error, value_push, xmlFree, xmlXPathFreeObject, xmlXPathNewCString, xmlXPathNewNodeSet,
    xmlXPathPopString, xsltCreateRVT, xsltGenericError, xsltGenericErrorContext,
    xsltRegisterExtModuleFunction, xsltRegisterLocalRVT, xsltTransformError,
    xsltXPathGetTransformContext,
};
// The eval-to-object road for the dynamic module's results.
use crate::hosteval;
use crate::layout::{
    XML_ELEMENT_NODE, XML_NAMESPACE_DECL, XPATH_BOOLEAN, XPATH_EXPRESSION_OK, XPATH_INVALID_ARITY,
    XPATH_NODESET, XPATH_NUMBER, XPATH_STRING, XmlNode, XmlNodeSet, XmlNs, XmlXPathContext,
    XmlXPathObject, XmlXPathParserContext, XsltTransformContext,
};
use core::ffi::CStr;

/// EXSLT_DYNAMIC_NAMESPACE (exslt.h:72).
const DYN_NS: &CStr = c"http://exslt.org/dynamic";

// ---------------------------------------------------------------------------
// The libxslt imports (our libxslt.dll, raw-dylib on Windows).
// ---------------------------------------------------------------------------
#[cfg_attr(windows, link(name = "libxslt", kind = "raw-dylib"))]
#[cfg_attr(not(windows), link(name = "xslt"))]
unsafe extern "C" {
    /// `xsltPrintErrorContext` (xsltutils.h:149-152): print the context of the
    /// current instruction — dynamic.c:54 calls it on a wrong argument count.
    pub(super) fn xsltPrintErrorContext(ctxt: *mut c_void, style: *mut c_void, node: *mut c_void);

    /// `xsltXPathCompile` (xsltutils.h:252-253): compile a select string
    /// against the stylesheet — in the stylesheet's own XPath context; a NULL
    /// style compiles in a fresh one (xsltutils.c:2549-2594). This is the road
    /// dynamic.c's `xmlXPathCtxtCompile` (dynamic.c:140) takes, a name the gate
    /// bans.
    pub(super) fn xsltXPathCompile(style: *mut c_void, str: *const c_char) -> *mut c_void;

    /// `xsltEvalXPathStringNs` (templates.h:48-52): evaluate a compiled
    /// expression at the transform's current node with a namespace list and
    /// answer its STRING value (the caller frees it; NULL on failure). This is
    /// the road dynamic.c's `xmlXPathEval`/`xmlXPathCompiledEval` take — see
    /// the module doc.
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
    /// `xmlXPathPopNodeSet` (xpath.c:2978-3002): pop the top value as a
    /// node-set — a type error when the value is neither a node-set nor a
    /// result tree fragment; the popped object is freed and the node-set handed
    /// back is the caller's to free. The node-set is opaque (`*mut c_void`),
    /// the shape the math/sets/strings modules declare it under; the map casts
    /// it to [`XmlNodeSet`] to read its fields.
    pub(super) fn xmlXPathPopNodeSet(ctxt: *mut XmlXPathParserContext) -> *mut c_void;

    /// `xmlXPathNodeSetSort` (xpath.h): sort a node-set into document order.
    pub(super) fn xmlXPathNodeSetSort(cur: *mut XmlNodeSet);

    /// `xmlXPathNodeSetAddUnique` (xpath.h): add a node unless the set already
    /// holds it (dynamic.c:211 uses it for the map wrappers). Opaque set and
    /// node, matching the math/strings modules.
    pub(super) fn xmlXPathNodeSetAddUnique(cur: *mut c_void, val: *mut c_void) -> c_int;

    /// `xmlXPathNodeSetAdd` (xpath.h): add a node WITHOUT the uniqueness check
    /// (dynamic.c:194 uses it for the map's node-set arm — a node-set result is
    /// added node by node, duplicates kept). Opaque set and node, matching the
    /// math/strings modules.
    pub(super) fn xmlXPathNodeSetAdd(cur: *mut c_void, val: *mut c_void) -> c_int;

    /// `xmlXPathCastNumberToString` (xpath.h): a number as the string the C's
    /// map number arm wraps (dynamic.c:219); the caller frees it.
    pub(super) fn xmlXPathCastNumberToString(val: f64) -> *mut c_char;

    /// `xmlXPathFreeNodeSet` (xpath.h): free a node-set.
    pub(super) fn xmlXPathFreeNodeSet(ns: *mut c_void);

    /// `xmlXPathFreeCompExpr` (xpath.h): free a compiled expression.
    pub(super) fn xmlXPathFreeCompExpr(comp: *mut c_void);

    /// `xmlNewTextChild` (tree.h): a new element with text content under a
    /// parent, appended at the end (tree.c:2524-2582) — dynamic.c:200/221/240
    /// build the map wrappers with it.
    pub(super) fn xmlNewTextChild(
        parent: *mut XmlNode,
        ns: *mut XmlNs,
        name: *const c_char,
        content: *const c_char,
    ) -> *mut XmlNode;

    /// `xmlNewNs` (tree.h): a new namespace declaration on a node — NULL when
    /// the node is not an element or already carries the prefix (tree.c:733-),
    /// which dynamic.c:206/228/245 stores on the wrapper as-is.
    pub(super) fn xmlNewNs(
        node: *mut XmlNode,
        href: *const c_char,
        prefix: *const c_char,
    ) -> *mut XmlNs;

    /// `xmlStrlen` (xmlstring.h): the length of a C string.
    pub(super) fn xmlStrlen(str: *const c_char) -> c_int;
}

// ---------------------------------------------------------------------------
// The two function callbacks (dynamic.c:46-278).
// ---------------------------------------------------------------------------

/// `exsltDynEvaluateFunction` (dynamic.c:46-86): `dyn:evaluate()` — evaluate
/// the string argument as an XPath expression.
///
/// The C answers the result's OWN type (a node-set stays a node-set), so this
/// callback first tries the engine road ([`crate::hosteval`]), which wraps the
/// evaluated object back into a libxml2 object; on any failure it falls back to
/// the string road, which answers the result's STRING value (identical under
/// value-of/arithmetic/count-of, divergent in a node-set context). An empty
/// string answers an empty node-set (dynamic.c:61-66), and a string that fails
/// to compile or evaluate answers the same empty node-set after printing
/// dynamic.c:80-81.
///
/// # Safety
///
/// `ctxt` must be a live parser context (the engine's own, or a test's); the
/// evaluation road needs a transform context behind it, exactly as dynamic.c
/// assumes.
unsafe extern "C" fn exslt_dyn_evaluate_function(ctxt: *mut XmlXPathParserContext, nargs: c_int) {
    // SAFETY: the caller's contract — `ctxt` is the engine's live parser
    // context (or a test's); every call below is the C's own step in the same
    // order (dynamic.c:51-85).
    unsafe {
        if ctxt.is_null() {
            return;
        }
        if nargs != 1 {
            xsltPrintErrorContext(
                xsltXPathGetTransformContext(ctxt),
                core::ptr::null_mut(),
                core::ptr::null_mut(),
            );
            // "dyn:evalute() : invalid number of args %d\n" (dynamic.c:55-56 —
            // the C's own spelling of "evaluate" is kept: the message is
            // observable). The C's %d prints nargs as a decimal int, the same
            // as the Rust display of a c_int.
            let mut msg = b"dyn:evalute() : invalid number of args ".to_vec();
            msg.extend_from_slice(nargs.to_string().as_bytes());
            msg.push(b'\n');
            msg.push(0);
            xsltGenericError(
                xsltGenericErrorContext,
                c"%s".as_ptr(),
                msg.as_ptr().cast::<c_char>(),
            );
            (*ctxt).error = XPATH_INVALID_ARITY;
            return;
        }
        let str = xmlXPathPopString(ctxt);
        // return an empty node-set if an empty string is passed in
        // (dynamic.c:61-66).
        if str.is_null() || xmlStrlen(str) == 0 {
            if !str.is_null() {
                xmlFree(str.cast::<c_void>());
            }
            value_push(ctxt, xmlXPathNewNodeSet(core::ptr::null_mut()));
            return;
        }
        let xpath = (*ctxt).context.cast::<XmlXPathContext>();
        let tctxt = xsltXPathGetTransformContext(ctxt);
        // The C keeps the evaluated OBJECT (dynamic.c:73 — xmlXPathEval answers
        // the node-set, fragment, number, boolean or string the expression
        // produced). No C import this crate may make produces one, so this
        // library's OWN engine evaluates the same string against a copy of the
        // host tree and wraps the answer back into a libxml2 object. Any
        // failure falls through to the string road below. This road needs NO
        // instruction node, so a dyn:evaluate inside a top-level variable
        // answers here where the string road's xsltEvalXPathStringNs fails on
        // the NULL inst (templates.c:136).
        let expr = CStr::from_ptr(str).to_string_lossy().into_owned();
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
            value_push(ctxt, engine_obj);
            xmlFree(str.cast::<c_void>());
            return;
        }
        // The string road (the fallback). libxslt's OWN xsltXPathCompile +
        // xsltEvalXPathStringNs. The C lifts the recursion guard around the
        // evaluation (dynamic.c:67-76, LIBXML_VERSION >= 20911 — the judge is
        // 2.11.9): recursive evaluation can grow the call stack quickly.
        (*xpath).depth += 5;
        let style = if tctxt.is_null() {
            core::ptr::null_mut()
        } else {
            (*tctxt.cast::<XsltTransformContext>())
                .style
                .cast::<c_void>()
        };
        let comp = xsltXPathCompile(style, str);
        let mut s: *mut c_char = core::ptr::null_mut();
        if !tctxt.is_null() && !comp.is_null() {
            // xsltEvalXPathStringNs stops the walk on a failed eval
            // (templates.c:166); the C's xmlXPathEval leaves the state alone —
            // undo the stop (the same undo func:result's select rides).
            let saved_state = (*tctxt.cast::<XsltTransformContext>()).state;
            s = xsltEvalXPathStringNs(
                tctxt,
                comp,
                (*xpath).nsNr,
                (*xpath).namespaces.cast::<*mut c_void>(),
            );
            if s.is_null() {
                (*tctxt.cast::<XsltTransformContext>()).state = saved_state;
            }
        }
        (*xpath).depth -= 5;
        if !comp.is_null() {
            xmlXPathFreeCompExpr(comp);
        }
        if !s.is_null() {
            let ret = xmlXPathNewCString(s);
            xmlFree(s.cast::<c_void>());
            value_push(ctxt, ret);
        } else {
            // "dyn:evaluate() : unable to evaluate expression '%s'\n"
            // (dynamic.c:80-81). The C's %s stops at the string's first NUL —
            // CStr::from_ptr reads exactly the same bytes. The expression comes from
            // the input, so the message must never be the format itself.
            let mut msg = b"dyn:evaluate() : unable to evaluate expression '".to_vec();
            msg.extend_from_slice(CStr::from_ptr(str).to_bytes());
            msg.extend_from_slice(b"'\n");
            msg.push(0);
            xsltGenericError(
                xsltGenericErrorContext,
                c"%s".as_ptr(),
                msg.as_ptr().cast::<c_char>(),
            );
            value_push(ctxt, xmlXPathNewNodeSet(core::ptr::null_mut()));
        }
        xmlFree(str.cast::<c_void>());
    }
}

/// The `cleanup:` label of exsltDynMapFunction (dynamic.c:268-277): free the
/// compiled expression, the node-set and the string, then push the result.
/// Every failure road of the C jumps here, so the map callback calls this
/// instead of returning directly.
///
/// # Safety
///
/// `ctxt` must be a live parser context; the pointers must be NULL or live
/// allocations this function takes ownership of.
unsafe fn map_cleanup(
    ctxt: *mut XmlXPathParserContext,
    comp: *mut c_void,
    nodeset: *mut XmlNodeSet,
    str: *mut c_char,
    ret: *mut XmlXPathObject,
) {
    // SAFETY: the caller's contract — the frees release the C's own three
    // resources (dynamic.c:270-275) and the push hands the result back
    // (dynamic.c:276).
    unsafe {
        if !comp.is_null() {
            xmlXPathFreeCompExpr(comp);
        }
        if !nodeset.is_null() {
            xmlXPathFreeNodeSet(nodeset.cast::<c_void>());
        }
        if !str.is_null() {
            xmlFree(str.cast::<c_void>());
        }
        value_push(ctxt, ret);
    }
}

/// Build one of the map's result wrappers (dynamic.c:200-254): a child of the
/// RVT container carrying the exsl namespace, added to the result node-set
/// uniquely. The content is COPIED by `xmlNewTextChild`, so the caller may free
/// it right after (the C frees the number's cast string the same way,
/// dynamic.c:224-225).
///
/// # Safety
///
/// `container` a live RVT document node, `ret` a live result object with a
/// node-set, `name`/`content` NUL-terminated libxml2 strings (content may be
/// NULL — `xmlNewTextChild` then builds the element without text).
unsafe fn map_wrap(
    container: *mut c_void,
    ret: *mut XmlXPathObject,
    name: *const c_char,
    content: *const c_char,
) {
    // SAFETY: the caller's contract — the child is built under the container,
    // its namespace stamped and added uniquely to the result's node-set; the
    // strings are NUL-terminated libxml2 strings.
    unsafe {
        let new_child = xmlNewTextChild(
            container.cast::<XmlNode>(),
            core::ptr::null_mut(),
            name,
            content,
        );
        if !new_child.is_null() {
            (*new_child).ns = xmlNewNs(
                new_child,
                c"http://exslt.org/common".as_ptr(),
                c"exsl".as_ptr(),
            );
            xmlXPathNodeSetAddUnique((*ret).nodesetval, new_child.cast::<c_void>());
        }
    }
}

/// `exsltDynMapFunction` (dynamic.c:98-278): `dyn:map()` — evaluate the string
/// argument once per node of the node-set argument and collect the results.
///
/// The C wraps a string result in a `<string>` element (exsl namespace), a
/// number in `<number>`, a boolean in `<boolean>` and adds a node-set result
/// node by node. Each node's result first goes through the engine road
/// ([`crate::hosteval`]), which keeps the evaluated object so all four arms are
/// reachable; on any failure that node falls back to the string road, which
/// answers the result as the string the `<string>` arm would have wrapped. The
/// loop keeps the C's context save/restore (dynamic.c:143-146, 262-265), the
/// namespace-node walk (dynamic.c:170-185) and the per-node position fields
/// (dynamic.c:161-167).
///
/// # Safety
///
/// `ctxt` must be a live parser context holding two argument values; the
/// wrapper road needs a transform context behind it, exactly as dynamic.c
/// assumes.
unsafe extern "C" fn exslt_dyn_map_function(ctxt: *mut XmlXPathParserContext, nargs: c_int) {
    // SAFETY: the caller's contract — `ctxt` is the engine's live parser
    // context (or a test's) holding two arguments; every call below is the C's
    // own step in the same order (dynamic.c:113-276).
    unsafe {
        // The C declares these at the top for its `goto cleanup` label
        // (dynamic.c:101-105); the cleanup helper is called at each failure
        // point instead. `str` is declared at the pop below, past the arity
        // check (the arity road returns before it).
        let mut nodeset: *mut XmlNodeSet = core::ptr::null_mut();
        let mut comp: *mut c_void = core::ptr::null_mut();
        let mut ret: *mut XmlXPathObject = core::ptr::null_mut();

        if nargs != 2 {
            // xmlXPathSetArityError (dynamic.c:114): the raise through libxml2's
            // own road + the code record (xpathInternals.h:41-43).
            set_error(ctxt, XPATH_INVALID_ARITY, "dynamic.c", 114);
            return;
        }
        let str = xmlXPathPopString(ctxt);
        if (*ctxt).error != XPATH_EXPRESSION_OK {
            map_cleanup(ctxt, comp, nodeset, str, ret);
            return;
        }
        nodeset = xmlXPathPopNodeSet(ctxt).cast::<XmlNodeSet>();
        if (*ctxt).error != XPATH_EXPRESSION_OK {
            map_cleanup(ctxt, comp, nodeset, str, ret);
            return;
        }
        ret = xmlXPathNewNodeSet(core::ptr::null_mut());
        if ret.is_null() {
            xsltGenericError(
                xsltGenericErrorContext,
                c"exsltDynMapFunction: ret == NULL\n".as_ptr(),
            );
            map_cleanup(ctxt, comp, nodeset, str, ret);
            return;
        }
        let tctxt = xsltXPathGetTransformContext(ctxt);
        if tctxt.is_null() {
            // dynamic.c:134 passes the (NULL) transform context again.
            xsltTransformError(
                tctxt,
                core::ptr::null_mut(),
                core::ptr::null_mut(),
                c"dyn:map : internal error tctxt == NULL\n".as_ptr(),
            );
            map_cleanup(ctxt, comp, nodeset, str, ret);
            return;
        }
        let tctx = tctxt.cast::<XsltTransformContext>();
        if str.is_null() || xmlStrlen(str) == 0 {
            map_cleanup(ctxt, comp, nodeset, str, ret);
            return;
        }
        // The C compiles through libxml2's xmlXPathCtxtCompile (dynamic.c:140)
        // — a banned import. libxslt's OWN xsltXPathCompile compiles the same
        // string in the stylesheet's XPath context (xsltutils.c:2549-2594).
        comp = xsltXPathCompile((*tctx).style.cast::<c_void>(), str);
        if comp.is_null() {
            map_cleanup(ctxt, comp, nodeset, str, ret);
            return;
        }
        let xpath = (*ctxt).context.cast::<XmlXPathContext>();
        let old_doc = (*xpath).doc;
        let old_node = (*xpath).node;
        let old_context_size = (*xpath).contextSize;
        let old_proximity_position = (*xpath).proximityPosition;

        // since we really don't know we're going to be adding node(s) down the
        // road we create the RVT regardless (dynamic.c:148-151).
        let container = xsltCreateRVT(tctxt);
        if container.is_null() {
            xsltTransformError(
                tctxt,
                core::ptr::null_mut(),
                core::ptr::null_mut(),
                c"dyn:map : internal error container == NULL\n".as_ptr(),
            );
            map_cleanup(ctxt, comp, nodeset, str, ret);
            return;
        }
        xsltRegisterLocalRVT(tctxt, container);
        if !nodeset.is_null() && (*nodeset).nodeNr > 0 {
            xmlXPathNodeSetSort(nodeset);
            (*xpath).contextSize = (*nodeset).nodeNr;
            (*xpath).proximityPosition = 0;
            let node_nr = (*nodeset).nodeNr;
            // The namespaces the context carries: the C evaluates with them
            // untouched, and xsltEvalXPathStringNs swaps a list in and puts the
            // old one back (templates.c:151-152, 176-177) — handing it the
            // context's own list keeps the evaluation on the same namespaces.
            let ns_nr = (*xpath).nsNr;
            let ns_list = (*xpath).namespaces.cast::<*mut c_void>();
            // The expression string — the same for every node. The engine road
            // parses it per node; the string road rides the compiled `comp`.
            let expr_str = CStr::from_ptr(str).to_string_lossy().into_owned();
            let old_tnode = (*tctx).node;
            for i in 0..node_nr {
                let mut cur = (*(*nodeset).nodeTab.add(i as usize)).cast::<XmlNode>();

                (*xpath).proximityPosition += 1;
                // The C sets the evaluation context's node; the road taken here
                // rides the transform's node, which xsltEvalXPathStringNs
                // propagates to the evaluation context (templates.c:149).
                (*tctx).node = cur;

                if (*cur).type_ == XML_NAMESPACE_DECL {
                    // The XPath module sets the owner element of a ns-node on
                    // the ns->next field (dynamic.c:170-175).
                    cur = (*cur.cast::<XmlNs>()).next.cast::<XmlNode>();
                    if cur.is_null() || (*cur).type_ != XML_ELEMENT_NODE {
                        xsltGenericError(
                            xsltGenericErrorContext,
                            c"Internal error in exsltDynMapFunction: Cannot retrieve the doc of a namespace node.\n"
                                .as_ptr(),
                        );
                        continue;
                    }
                    (*xpath).doc = (*cur).doc;
                } else {
                    (*xpath).doc = (*cur).doc;
                }
                // The C keeps the evaluated OBJECT (dynamic.c:187 —
                // xmlXPathCompiledEval answers the node-set, boolean, number or
                // string the expression produced). No C import this crate may
                // make produces one, so this library's OWN engine evaluates the
                // same expression at this node against a copy of the host tree
                // and wraps the answer back into a libxml2 object. Any failure
                // falls through to the string road below. This road needs NO
                // instruction node, so a dyn:map inside a top-level variable
                // answers here where the string road's xsltEvalXPathStringNs
                // fails on the NULL inst (templates.c:136).
                let engine_obj = hosteval::eval_expr_to_object(
                    tctxt,
                    (*cur).doc,
                    cur,
                    ns_list,
                    ns_nr,
                    (*xpath).proximityPosition,
                    (*xpath).contextSize,
                    &expr_str,
                );
                if !engine_obj.is_null() {
                    // The C's switch on the result type (dynamic.c:189-257).
                    match (*engine_obj).type_ {
                        XPATH_NODESET => {
                            // the node-set arm: each node added, duplicates kept
                            let set = (*engine_obj).nodesetval.cast::<XmlNodeSet>();
                            let nr = if set.is_null() { 0 } else { (*set).nodeNr };
                            if nr > 0 {
                                for j in 0..nr as usize {
                                    xmlXPathNodeSetAdd((*ret).nodesetval, *(*set).nodeTab.add(j));
                                }
                            }
                        }
                        XPATH_BOOLEAN => {
                            let content = if (*engine_obj).boolval != 0 {
                                c"true".as_ptr()
                            } else {
                                c"".as_ptr()
                            };
                            map_wrap(container, ret, c"boolean".as_ptr(), content);
                        }
                        XPATH_NUMBER => {
                            let val = xmlXPathCastNumberToString((*engine_obj).floatval);
                            map_wrap(container, ret, c"number".as_ptr(), val);
                            if !val.is_null() {
                                xmlFree(val.cast::<c_void>());
                            }
                        }
                        XPATH_STRING => {
                            map_wrap(container, ret, c"string".as_ptr(), (*engine_obj).stringval);
                        }
                        // fragment / external: the C's default arm drops them.
                        _ => {}
                    }
                    xmlXPathFreeObject(engine_obj);
                } else {
                    // The string road (the fallback). libxslt's OWN
                    // xsltEvalXPathStringNs evaluates the same compiled
                    // expression and answers a STRING, so every result arrives
                    // as the string the C's STRING arm would have wrapped.
                    let saved_state = (*tctx).state;
                    let sub = xsltEvalXPathStringNs(tctxt, comp, ns_nr, ns_list);
                    if !sub.is_null() {
                        // The C's STRING arm (dynamic.c:238-254): a `<string>`
                        // wrapper in the exsl namespace, added uniquely.
                        map_wrap(container, ret, c"string".as_ptr(), sub);
                        xmlFree(sub.cast::<c_void>());
                    } else {
                        // xsltEvalXPathStringNs stopped the walk on a failed
                        // eval (templates.c:166); the C's xmlXPathCompiledEval
                        // leaves the state alone and the loop continues — undo
                        // the stop.
                        (*tctx).state = saved_state;
                    }
                }
            }
            (*tctx).node = old_tnode;
        }
        (*xpath).doc = old_doc;
        (*xpath).node = old_node;
        (*xpath).contextSize = old_context_size;
        (*xpath).proximityPosition = old_proximity_position;
        map_cleanup(ctxt, comp, nodeset, str, ret);
    }
}

// ---------------------------------------------------------------------------
// The registration (dynamic.c:287-296).
// ---------------------------------------------------------------------------

/// The two registrations `exsltDynRegister` (dynamic.c:287-296) makes:
/// `evaluate` and `map` as XPath functions under EXSLT_DYNAMIC_NAMESPACE
/// (exslt.h:72). dynamic.c has no per-context register entry point.
pub(super) fn register_dyn() {
    // SAFETY: the name/URI are static NUL-terminated strings this crate owns;
    // the callbacks are code addresses — our own two functions — stored by the
    // registry, never called through this view.
    unsafe {
        xsltRegisterExtModuleFunction(
            c"evaluate".as_ptr(),
            DYN_NS.as_ptr(),
            Some(exslt_dyn_evaluate_function),
        );
        xsltRegisterExtModuleFunction(
            c"map".as_ptr(),
            DYN_NS.as_ptr(),
            Some(exslt_dyn_map_function),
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
    // The allocator the hermetic context builds with (XMLPUBVAR DATA symbol) —
    // test-only, so it lives here, not in the production imports.
    pub(super) static xmlMalloc: unsafe extern "C" fn(usize) -> *mut c_void;
    pub(super) fn xmlNewDoc(version: *const c_char) -> *mut c_void;
    pub(super) fn xmlNewNode(doc: *mut c_void, name: *const c_char) -> *mut c_void;
    pub(super) fn xmlDocSetRootElement(doc: *mut c_void, node: *mut c_void) -> *mut c_void;
    pub(super) fn xmlFreeDoc(doc: *mut c_void);
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    /// The full `_xmlXPathParserContext` size (xpath.h:387-404): the hermetic
    /// contexts allocate it in full so every field a libxml2 road reads sits
    /// inside the block, even though the [`XmlXPathParserContext`] view stops
    /// at `valueTab`.
    const PARSER_CONTEXT_SIZE: usize = 88;

    /// A zero-filled parser context with an empty value stack — the shape the
    /// host's own exchange builds and libxml2's `xmlXPathNewParserContext`
    /// leaves (xpath.c:6240-6264). The arity roads answer before any pop, so
    /// no argument values are needed.
    ///
    /// # Safety
    ///
    /// The caller owns the block and frees it through [`free_ctxt`].
    #[cfg(windows)]
    unsafe fn hermetic_ctxt() -> *mut XmlXPathParserContext {
        // SAFETY: the caller's contract — this test helper owns the block it
        // allocates and frees through [`free_ctxt`]; the writes are the field
        // setup `xmlXPathNewParserContext` leaves (xpath.c:6240-6264).
        unsafe {
            let ctxt = xmlMalloc(PARSER_CONTEXT_SIZE).cast::<XmlXPathParserContext>();
            core::ptr::write_bytes(ctxt.cast::<u8>(), 0, PARSER_CONTEXT_SIZE);
            ctxt
        }
    }

    /// Frees a hermetic context's block.
    ///
    /// # Safety
    ///
    /// `ctxt` must be a hermetic block from [`hermetic_ctxt`].
    #[cfg(windows)]
    unsafe fn free_ctxt(ctxt: *mut XmlXPathParserContext) {
        // SAFETY: the caller's contract — `ctxt` is a hermetic block from
        // [`hermetic_ctxt`]; the free releases the block.
        unsafe {
            xmlFree(ctxt.cast::<c_void>());
        }
    }

    #[cfg(windows)]
    #[test]
    fn dyn_register_fills_the_module_registry() {
        // Serializes against the other registry-touching tests (see the lock).
        let _guard = crate::exslt_reg_lock();
        unsafe {
            register_dyn();
            assert!(!xsltExtModuleFunctionLookup(c"evaluate".as_ptr(), DYN_NS.as_ptr()).is_null());
            assert!(!xsltExtModuleFunctionLookup(c"map".as_ptr(), DYN_NS.as_ptr()).is_null());
        }
    }

    #[cfg(windows)]
    #[test]
    fn the_two_functions_raise_on_a_wrong_argument_count() {
        // Serializes against the other tests that enter libxml2/libxslt.
        let _guard = crate::exslt_reg_lock();
        unsafe {
            // dyn:evaluate() with no argument: the C prints the error context
            // and the arity message, records XPATH_INVALID_ARITY, pushes
            // nothing (dynamic.c:53-58).
            let ctxt = hermetic_ctxt();
            exslt_dyn_evaluate_function(ctxt, 0);
            assert_eq!((*ctxt).error, XPATH_INVALID_ARITY);
            assert_eq!((*ctxt).valueNr, 0);
            free_ctxt(ctxt);

            // dyn:map() with one argument: xmlXPathSetArityError (dynamic.c:114).
            let ctxt = hermetic_ctxt();
            exslt_dyn_map_function(ctxt, 1);
            assert_eq!((*ctxt).error, XPATH_INVALID_ARITY);
            assert_eq!((*ctxt).valueNr, 0);
            free_ctxt(ctxt);
        }
    }

    /// The stylesheet the end-to-end test transforms — one whose output
    /// the real xsltproc answered.
    #[cfg(windows)]
    const STYLE_XSL: &str = "<?xml version=\"1.0\"?><xsl:stylesheet version=\"1.0\" xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\" xmlns:dyn=\"http://exslt.org/dynamic\"><xsl:output method=\"xml\"/><xsl:template match=\"/\"><o><a><xsl:value-of select=\"dyn:evaluate('1+2')\"/></a><b>[<xsl:value-of select=\"dyn:evaluate('')\"/>]</b><c><xsl:value-of select=\"dyn:evaluate('&quot;abc&quot;')\"/></c><d><xsl:value-of select=\"dyn:evaluate('count(//i)')\"/></d><e><xsl:value-of select=\"dyn:map(//i, 'name()')\"/></e><f><xsl:value-of select=\"count(dyn:map(//i, 'name()'))\"/></f><g>[<xsl:value-of select=\"dyn:map(//i, '')\"/>]</g><h>[<xsl:value-of select=\"dyn:evaluate('1+')\"/>]</h></o></xsl:template></xsl:stylesheet>\n";

    /// The real xsltproc's stdout bytes for [`STYLE_XSL`] over `<r><i>1</i><i>2</i><i>3</i></r>`
    /// (recorded 2026-12-23) — the answer both engines owe.
    #[cfg(windows)]
    const EXPECTED: &[u8] = b"<?xml version=\"1.0\"?>\n<o xmlns:dyn=\"http://exslt.org/dynamic\"><a>3</a><b>[]</b><c>abc</c><d>3</d><e>i</e><f>3</f><g>[]</g><h>[]</h></o>\n";

    #[cfg(windows)]
    #[test]
    fn the_dynamic_module_transforms_end_to_end() {
        // Serializes against the other registry-touching tests (see the lock).
        let _guard = crate::exslt_reg_lock();
        unsafe {
            xsltInitGlobals();
            register_dyn();

            // The stylesheet path must carry FORWARD slashes: libxslt resolves
            // hrefs as URIs, and a backslash path fails to load (the same
            // hazard the corpus soak hit). The URI is a CString: a Rust String's
            // buffer is NOT NUL-terminated, and libxslt reads it as a C string,
            // running past the end into heap garbage without one.
            let path = std::env::temp_dir()
                .join(format!("safexslt-exslt-dynamic-{}.xsl", std::process::id()));
            std::fs::write(&path, STYLE_XSL).unwrap();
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
            assert_eq!(got, EXPECTED);

            xmlFree(txt);
            xmlFreeDoc(res);
            xmlFreeDoc(doc);
            xsltFreeStylesheet(style);
            std::fs::remove_file(&path).ok();
        }
    }

    /// The node-set-result stylesheet: a `dyn:evaluate` node-set used in `xsl:copy-of` and
    /// `xsl:for-each`, and a `dyn:map` node-set / boolean / number result used in `xsl:copy-of` —
    /// the shapes the string road answers as strings but the C keeps as the evaluated object.
    #[cfg(windows)]
    const STYLE_NODESET: &str = "<?xml version=\"1.0\"?><xsl:stylesheet version=\"1.0\" xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\" xmlns:dyn=\"http://exslt.org/dynamic\"><xsl:output method=\"xml\"/><xsl:template match=\"/\"><o><a><xsl:copy-of select=\"dyn:evaluate('//i')\"/></a><b><xsl:for-each select=\"dyn:evaluate('//i')\"><xsl:value-of select=\"text()\"/>,</xsl:for-each></b><c><xsl:value-of select=\"count(dyn:evaluate('//i'))\"/></c><d><xsl:copy-of select=\"dyn:map(//i, 'name()')\"/></d><e><xsl:copy-of select=\"dyn:map(//i, 'string-length(name()) &gt; 0')\"/></e><f><xsl:copy-of select=\"dyn:map(//i, 'count(*)')\"/></f></o></xsl:template></xsl:stylesheet>";

    /// The real xsltproc's stdout bytes for [`STYLE_NODESET`] over
    /// `<r><i>1</i><i>2</i><i>3</i></r>` (recorded 2026-12-23) — the answer both engines owe.
    #[cfg(windows)]
    const EXPECTED_NODESET: &[u8] = b"<?xml version=\"1.0\"?>\n<o xmlns:dyn=\"http://exslt.org/dynamic\"><a><i>1</i><i>2</i><i>3</i></a><b>1,2,3,</b><c>3</c><d><exsl:string xmlns:exsl=\"http://exslt.org/common\">i</exsl:string><exsl:string xmlns:exsl=\"http://exslt.org/common\">i</exsl:string><exsl:string xmlns:exsl=\"http://exslt.org/common\">i</exsl:string></d><e><exsl:boolean xmlns:exsl=\"http://exslt.org/common\">true</exsl:boolean><exsl:boolean xmlns:exsl=\"http://exslt.org/common\">true</exsl:boolean><exsl:boolean xmlns:exsl=\"http://exslt.org/common\">true</exsl:boolean></e><f><exsl:number xmlns:exsl=\"http://exslt.org/common\">0</exsl:number><exsl:number xmlns:exsl=\"http://exslt.org/common\">0</exsl:number><exsl:number xmlns:exsl=\"http://exslt.org/common\">0</exsl:number></f></o>\n";

    #[cfg(windows)]
    #[test]
    fn the_node_set_results_keep_the_evaluated_object() {
        // Serializes against the other registry-touching tests (see the lock).
        let _guard = crate::exslt_reg_lock();
        unsafe {
            xsltInitGlobals();
            register_dyn();

            // The stylesheet path must carry FORWARD slashes (the same hazard the
            // scalar end-to-end test hit) and the URI is a NUL-terminated CString.
            let path = std::env::temp_dir()
                .join(format!("safexslt-exslt-dyn-ns-{}.xsl", std::process::id()));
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

    /// A `dyn:evaluate` inside a TOP-LEVEL variable: the string road's `xsltEvalXPathStringNs`
    /// needs the instruction node (templates.c:136), NULL while a top-level variable is evaluated,
    /// so it answers the failure branch there; the engine road needs no instruction. Byte-identical
    /// to our probes.
    #[cfg(windows)]
    const STYLE_VAR: &str = "<?xml version=\"1.0\"?><xsl:stylesheet version=\"1.0\" xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\" xmlns:dyn=\"http://exslt.org/dynamic\"><xsl:output method=\"xml\"/><xsl:variable name=\"v\" select=\"dyn:evaluate('//i')\"/><xsl:template match=\"/\"><o><a><xsl:copy-of select=\"$v\"/></a><b><xsl:value-of select=\"count($v)\"/></b></o></xsl:template></xsl:stylesheet>";

    /// The real xsltproc's stdout bytes for [`STYLE_VAR`] over `<r><i>1</i><i>2</i><i>3</i></r>`
    /// (recorded 2026-12-23).
    #[cfg(windows)]
    const EXPECTED_VAR: &[u8] = b"<?xml version=\"1.0\"?>\n<o xmlns:dyn=\"http://exslt.org/dynamic\"><a><i>1</i><i>2</i><i>3</i></a><b>3</b></o>\n";

    #[cfg(windows)]
    #[test]
    fn a_top_level_variable_evaluate_answers_the_node_set() {
        // Serializes against the other registry-touching tests (see the lock).
        let _guard = crate::exslt_reg_lock();
        unsafe {
            xsltInitGlobals();
            register_dyn();

            let path = std::env::temp_dir()
                .join(format!("safexslt-exslt-dyn-var-{}.xsl", std::process::id()));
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
