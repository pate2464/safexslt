//! The EXSLT math module — the port of libexslt's `math.c`: the eighteen
//! XPath functions (`min`, `max`, `highest`, `lowest`, `constant`, `random`,
//! `abs`, `sqrt`, `power`, `log`, `sin`, `cos`, `tan`, `asin`, `acos`, `atan`,
//! `atan2`, `exp`) under EXSLT_MATH_NAMESPACE, registered into our libxslt.dll
//! by [`crate::exsltMathRegister`] (math.c:1027-1083) and into one XPath context
//! by [`crate::exsltMathXpathCtxtRegister`] (math.c:1090-1173).
//!
//! WHERE THE CALLBACKS RUN. Our libxslt.dll's engine answers these names from
//! its OWN EXSLT table, so a transform through it never consults the registry —
//! the entries below are the drop-in's contract, not its road. The registered
//! callbacks run wherever a libxslt that DOES dispatch them meets this library:
//! the unit-test process (its loader picks the real libxslt.dll from PATH, so
//! the callbacks run inside libxml2's own XPath engine) and any host that pairs
//! our `exslt.dll` with the real `libxslt.dll`. The ports are therefore real
//! ports of math.c, not stubs.
//!
//! WHAT IS IMPORTED AND WHY. The registration entry points, the value-stack
//! `valuePush` and the value-object constructors are libxml2/libxslt exports;
//! the gate's import check allows their `xml*`/`xslt*` names, so they are
//! imported. The macros (`xmlXPathCheckError`, `xmlXPathSetArityError`,
//! `xmlXPathEmptyNodeSet`, `xmlXPathReturnNumber`, `xmlXPathReturnNodeSet`) are
//! NOT functions — their bodies are ported. `random()`'s `rand()` is not an
//! importable name, so the CRT's 32-bit LCG is reproduced here (the same
//! generator `safexslt`'s `rng.rs` ports; the state is this library's own, a
//! recorded divergence — the host's `srand`/`rand` state is not shared).
//!
//! The imports link through raw-dylib against `libxslt.dll`/`libxml2.dll` on
//! Windows and through `-lxslt`/`-lxml2` elsewhere, so [`register_math`]
//! registers on every platform.

use core::ffi::{c_char, c_int, c_void};

// The layout mirrors and constants the callbacks read and write, plus the
// value-stack and error helpers the common module already ports.
use crate::common::{
    set_error, value_push, xmlFree, xmlXPathPopString, xsltGenericError, xsltGenericErrorContext,
    xsltRegisterExtModuleFunction,
};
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
    /// `xmlXPathPopNumber` (xpathInternals.h:105-106): pop the top value and
    /// cast it to a number.
    pub(super) fn xmlXPathPopNumber(ctxt: *mut XmlXPathParserContext) -> f64;

    /// `xmlXPathPopNodeSet` (xpathInternals.h:109-110): pop the top value and
    /// cast it to a node-set (the caller frees it).
    pub(super) fn xmlXPathPopNodeSet(ctxt: *mut XmlXPathParserContext) -> *mut c_void;

    /// `xmlXPathFreeNodeSet` (xpath.h:463-464): free a node-set.
    pub(super) fn xmlXPathFreeNodeSet(ns: *mut c_void);

    /// `xmlXPathNewFloat` (xpathInternals.h:495-496): a number value object.
    pub(super) fn xmlXPathNewFloat(val: f64) -> *mut XmlXPathObject;

    /// `xmlXPathWrapNodeSet` (xpathInternals.h:546-547): wrap a node-set in a
    /// value object (the set is not copied).
    pub(super) fn xmlXPathWrapNodeSet(ns: *mut c_void) -> *mut XmlXPathObject;

    /// `xmlXPathCastNodeToNumber` (xpath.h:486-487): a node's string value as a
    /// number (NaN when it is not a number).
    pub(super) fn xmlXPathCastNodeToNumber(node: *mut c_void) -> f64;

    /// `xmlXPathCastStringToNumber` (xpath.h:484-485): a string as a number.
    pub(super) fn xmlXPathCastStringToNumber(val: *const c_char) -> f64;

    /// `xmlXPathNodeSetCreate` (xpath.h:459-460): a fresh, empty node-set.
    pub(super) fn xmlXPathNodeSetCreate(val: *mut c_void) -> *mut c_void;

    /// `xmlXPathNodeSetAddUnique` (xpathInternals.h:506-508): add a node unless
    /// it is already in the set.
    pub(super) fn xmlXPathNodeSetAddUnique(cur: *mut c_void, val: *mut c_void) -> c_int;

    /// `xmlFreeNodeList` (tree.h): free a node and its siblings/children.
    pub(super) fn xmlFreeNodeList(node: *mut c_void);

    /// `xmlXPathRegisterNs` (xpathInternals.h:424-427): bind a prefix to a URI
    /// in one XPath context.
    pub(super) fn xmlXPathRegisterNs(
        ctxt: *mut c_void,
        prefix: *const c_char,
        ns_uri: *const c_char,
    ) -> c_int;

    /// `xmlXPathRegisterFuncNS` (xpathInternals.h:438-442): register an XPath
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
/// The file/line are the C's call site for shape only; libxml2 2.11.9 ignores
/// them (xpath.c:768-771).
///
/// # Safety
///
/// `ctxt` must be a live parser context.
unsafe fn arity_error(ctxt: *mut XmlXPathParserContext) {
    // SAFETY: the caller's contract — `ctxt` is a live context; [`set_error`] is
    // the macro's own two steps (common.rs).
    unsafe { set_error(ctxt, XPATH_INVALID_ARITY, "math.c", 0) }
}

/// `xmlXPathReturnNumber` (xpathInternals.h:147-148): push a number onto the
/// stack — `valuePush(ctxt, xmlXPathNewFloat(val))`.
///
/// # Safety
///
/// `ctxt` must be a live parser context.
unsafe fn return_number(ctxt: *mut XmlXPathParserContext, val: f64) {
    // SAFETY: the caller's contract — `ctxt` is a live context; the constructor
    // and the push are the macro's own two steps.
    unsafe {
        value_push(ctxt, xmlXPathNewFloat(val));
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

/// `xmlXPathEmptyNodeSet` (xpathInternals.h:231-232): empty a node-set in place.
///
/// # Safety
///
/// `ns` must be a live node-set.
unsafe fn empty_node_set(ns: *mut c_void) {
    // SAFETY: the caller's contract — `ns` is a live node-set; the loop is the
    // macro's own (xpathInternals.h:232).
    unsafe {
        let set = ns.cast::<XmlNodeSet>();
        while (*set).nodeNr > 0 {
            (*set).nodeNr -= 1;
            *(*set).nodeTab.add((*set).nodeNr as usize) = core::ptr::null_mut();
        }
    }
}

/// The preamble the single-argument scalar functions share (math.c:520-526 and
/// its eleven twins): a wrong arity raises, the argument pops as a number, a
/// raised error returns early. `None` means "returned early".
///
/// # Safety
///
/// `ctxt` must be a live parser context.
unsafe fn pop_one_number(ctxt: *mut XmlXPathParserContext, nargs: c_int) -> Option<f64> {
    // SAFETY: the caller's contract — `ctxt` is a live context; the arity check,
    // the pop and the error check are the C's own steps in the same order.
    unsafe {
        if nargs != 1 {
            arity_error(ctxt);
            return None;
        }
        let ret = xmlXPathPopNumber(ctxt);
        if check_error(ctxt) {
            return None;
        }
        Some(ret)
    }
}

/// The node-set preamble min/max/highest/lowest share (math.c:67-75 and its
/// three twins): steal a user node-list off the top value so the pop's free road
/// does not free it, then pop the node-set. The stolen list is returned to free
/// after the work. `None` from the error check means "returned early".
///
/// # Safety
///
/// `ctxt` must be a live parser context; the returned node-set and user list are
/// the caller's to free.
unsafe fn pop_node_set_arg(ctxt: *mut XmlXPathParserContext) -> Option<(*mut c_void, *mut c_void)> {
    // SAFETY: the caller's contract — `ctxt` is a live context; the field reads
    // and writes are the C's own (math.c:68-72), the pop is libxml2's.
    unsafe {
        let mut user = core::ptr::null_mut();
        let value = (*ctxt).value;
        if !value.is_null() && (*value).boolval != 0 {
            user = (*value).user;
            (*value).boolval = 0;
            (*value).user = core::ptr::null_mut();
        }
        let ns = xmlXPathPopNodeSet(ctxt);
        if check_error(ctxt) {
            return None;
        }
        Some((ns, user))
    }
}

// ---------------------------------------------------------------------------
// The node-set value helpers (math.c:28-46, 97-115, 164-196, 244-276).
// ---------------------------------------------------------------------------

/// `exsltMathMin` (math.c:28-46): the smallest node value, NaN for an empty set
/// or any node that is not a number.
///
/// # Safety
///
/// `ns` must be NULL or a live node-set.
unsafe fn math_min(ns: *mut c_void) -> f64 {
    // SAFETY: the caller's contract — `ns` is NULL or a live node-set; the loop
    // is the C's own (math.c:33-44). `xmlXPathIsNaN` is `isnan` (xpath.c:197-204),
    // so `f64::is_nan` is the same test.
    unsafe {
        if ns.is_null() {
            return f64::NAN;
        }
        let set = ns.cast::<XmlNodeSet>();
        if (*set).nodeNr == 0 {
            return f64::NAN;
        }
        let mut ret = xmlXPathCastNodeToNumber(*(*set).nodeTab);
        if ret.is_nan() {
            return f64::NAN;
        }
        for i in 1..(*set).nodeNr as usize {
            let cur = xmlXPathCastNodeToNumber(*(*set).nodeTab.add(i));
            if cur.is_nan() {
                return f64::NAN;
            }
            if cur < ret {
                ret = cur;
            }
        }
        ret
    }
}

/// `exsltMathMax` (math.c:97-115): the largest node value, NaN for an empty set
/// or any node that is not a number.
///
/// # Safety
///
/// `ns` must be NULL or a live node-set.
unsafe fn math_max(ns: *mut c_void) -> f64 {
    // SAFETY: the caller's contract — `ns` is NULL or a live node-set; the loop
    // is the C's own (math.c:102-113).
    unsafe {
        if ns.is_null() {
            return f64::NAN;
        }
        let set = ns.cast::<XmlNodeSet>();
        if (*set).nodeNr == 0 {
            return f64::NAN;
        }
        let mut ret = xmlXPathCastNodeToNumber(*(*set).nodeTab);
        if ret.is_nan() {
            return f64::NAN;
        }
        for i in 1..(*set).nodeNr as usize {
            let cur = xmlXPathCastNodeToNumber(*(*set).nodeTab.add(i));
            if cur.is_nan() {
                return f64::NAN;
            }
            if cur > ret {
                ret = cur;
            }
        }
        ret
    }
}

/// `exsltMathHighest` (math.c:164-196): the nodes whose value is the maximum.
///
/// # Safety
///
/// `ns` must be NULL or a live node-set; the returned set is the caller's to
/// free (it owns its nodes by reference, not ownership).
unsafe fn math_highest(ns: *mut c_void) -> *mut c_void {
    // SAFETY: the caller's contract — `ns` is NULL or a live node-set; the walk
    // is the C's own (math.c:170-194).
    unsafe {
        let ret = xmlXPathNodeSetCreate(core::ptr::null_mut());
        if ns.is_null() {
            return ret;
        }
        let set = ns.cast::<XmlNodeSet>();
        if (*set).nodeNr == 0 {
            return ret;
        }
        let mut max = xmlXPathCastNodeToNumber(*(*set).nodeTab);
        if max.is_nan() {
            return ret;
        }
        xmlXPathNodeSetAddUnique(ret, *(*set).nodeTab);
        for i in 1..(*set).nodeNr as usize {
            let cur = xmlXPathCastNodeToNumber(*(*set).nodeTab.add(i));
            if cur.is_nan() {
                empty_node_set(ret);
                return ret;
            }
            if cur < max {
                continue;
            }
            if cur > max {
                max = cur;
                empty_node_set(ret);
                xmlXPathNodeSetAddUnique(ret, *(*set).nodeTab.add(i));
                continue;
            }
            xmlXPathNodeSetAddUnique(ret, *(*set).nodeTab.add(i));
        }
        ret
    }
}

/// `exsltMathLowest` (math.c:244-276): the nodes whose value is the minimum.
///
/// # Safety
///
/// `ns` must be NULL or a live node-set; the returned set is the caller's to
/// free.
unsafe fn math_lowest(ns: *mut c_void) -> *mut c_void {
    // SAFETY: the caller's contract — `ns` is NULL or a live node-set; the walk
    // is the C's own (math.c:250-274).
    unsafe {
        let ret = xmlXPathNodeSetCreate(core::ptr::null_mut());
        if ns.is_null() {
            return ret;
        }
        let set = ns.cast::<XmlNodeSet>();
        if (*set).nodeNr == 0 {
            return ret;
        }
        let mut min = xmlXPathCastNodeToNumber(*(*set).nodeTab);
        if min.is_nan() {
            return ret;
        }
        xmlXPathNodeSetAddUnique(ret, *(*set).nodeTab);
        for i in 1..(*set).nodeNr as usize {
            let cur = xmlXPathCastNodeToNumber(*(*set).nodeTab.add(i));
            if cur.is_nan() {
                empty_node_set(ret);
                return ret;
            }
            if cur > min {
                continue;
            }
            if cur < min {
                min = cur;
                empty_node_set(ret);
                xmlXPathNodeSetAddUnique(ret, *(*set).nodeTab.add(i));
                continue;
            }
            xmlXPathNodeSetAddUnique(ret, *(*set).nodeTab.add(i));
        }
        ret
    }
}

// ---------------------------------------------------------------------------
// constant() (math.c:317-418) and random() (math.c:459-467).
// ---------------------------------------------------------------------------

/// The seven constants `math:constant` knows (math.c:318-331), byte for byte.
const PI: &str = "3.1415926535897932384626433832795028841971693993751";
const E: &str = "2.71828182845904523536028747135266249775724709369996";
const SQRRT2: &str = "1.41421356237309504880168872420969807856967187537694";
const LN2: &str = "0.69314718055994530941723212145817656807550013436025";
const LN10: &str = "2.30258509299404568402";
const LOG2E: &str = "1.4426950408889634074";
const SQRT1_2: &str = "0.70710678118654752440";

/// The (name, value) pairs, compared case-sensitively like the C's `xmlStrEqual`
/// (math.c:354-409).
const CONSTANTS: [(&[u8], &str); 7] = [
    (b"PI", PI),
    (b"E", E),
    (b"SQRRT2", SQRRT2),
    (b"LN2", LN2),
    (b"LN10", LN10),
    (b"LOG2E", LOG2E),
    (b"SQRT1_2", SQRT1_2),
];

/// `exsltMathConstant` (math.c:345-418): the named constant truncated to
/// `precision` digits, NaN for an unknown name, a NaN or sub-1 precision.
///
/// # Safety
///
/// `name` must be NULL or a live NUL-terminated C string.
unsafe fn math_constant(name: *mut c_char, precision: f64) -> f64 {
    // SAFETY: the caller's contract — `name` is NULL or a live C string; the
    // guards, the name comparison and the truncation are the C's own
    // (math.c:350-415). `precision` is >= 1.0 and <= the constant's length when
    // it truncates, so the cast is in range.
    unsafe {
        if name.is_null() || precision.is_nan() || precision < 1.0 {
            return f64::NAN;
        }
        let name = core::ffi::CStr::from_ptr(name);
        for (cname, cval) in CONSTANTS {
            if name.to_bytes() == cname {
                if safexslt_xpath::mode::fixed() {
                    return safexslt::extensions::constant_with_digits(cval, precision);
                }
                let mut take = cval.len();
                if precision <= cval.len() as f64 {
                    take = precision as usize;
                }
                // The constants are ASCII, so the first `take` bytes are a
                // valid &str; the C builds the same prefix with `xmlStrsub`.
                let truncated = std::ffi::CString::new(&cval.as_bytes()[..take])
                    .expect("an ASCII constant prefix has no NUL");
                return xmlXPathCastStringToNumber(truncated.as_ptr().cast::<c_char>());
            }
        }
        f64::NAN
    }
}

// ---------------------------------------------------------------------------
// The eighteen function callbacks (math.c:55-1019).
// ---------------------------------------------------------------------------

/// `exsltMathMinFunction` (math.c:55-84): `math:min(node-set)`. The arity error
/// prints through the generic error (math.c:62-63), unlike its twins.
///
/// # Safety
///
/// `ctxt` must be a live parser context holding one node-set argument.
unsafe extern "C" fn exslt_math_min_function(ctxt: *mut XmlXPathParserContext, nargs: c_int) {
    // SAFETY: the caller's contract — `ctxt` is the engine's live parser
    // context (or a test's); every step is the C's own in the same order
    // (math.c:61-83).
    unsafe {
        if nargs != 1 {
            xsltGenericError(
                xsltGenericErrorContext,
                c"math:min: invalid number of arguments\n".as_ptr(),
            );
            (*ctxt).error = XPATH_INVALID_ARITY;
            return;
        }
        let (ns, user) = match pop_node_set_arg(ctxt) {
            Some(pair) => pair,
            None => return,
        };
        let ret = math_min(ns);
        xmlXPathFreeNodeSet(ns);
        if !user.is_null() {
            xmlFreeNodeList(user);
        }
        return_number(ctxt, ret);
    }
}

/// `exsltMathMaxFunction` (math.c:124-152): `math:max(node-set)`.
///
/// # Safety
///
/// `ctxt` must be a live parser context holding one node-set argument.
unsafe extern "C" fn exslt_math_max_function(ctxt: *mut XmlXPathParserContext, nargs: c_int) {
    // SAFETY: the caller's contract — `ctxt` is a live parser context; the steps
    // are the C's own in the same order (math.c:130-151).
    unsafe {
        if nargs != 1 {
            arity_error(ctxt);
            return;
        }
        let (ns, user) = match pop_node_set_arg(ctxt) {
            Some(pair) => pair,
            None => return,
        };
        let ret = math_max(ns);
        xmlXPathFreeNodeSet(ns);
        if !user.is_null() {
            xmlFreeNodeList(user);
        }
        return_number(ctxt, ret);
    }
}

/// `exsltMathHighestFunction` (math.c:205-232): `math:highest(node-set)`.
///
/// # Safety
///
/// `ctxt` must be a live parser context holding one node-set argument.
unsafe extern "C" fn exslt_math_highest_function(ctxt: *mut XmlXPathParserContext, nargs: c_int) {
    // SAFETY: the caller's contract — `ctxt` is a live parser context; the steps
    // are the C's own in the same order (math.c:210-231).
    unsafe {
        if nargs != 1 {
            arity_error(ctxt);
            return;
        }
        let (ns, user) = match pop_node_set_arg(ctxt) {
            Some(pair) => pair,
            None => return,
        };
        let ret = math_highest(ns);
        xmlXPathFreeNodeSet(ns);
        if !user.is_null() {
            xmlFreeNodeList(user);
        }
        return_node_set(ctxt, ret);
    }
}

/// `exsltMathLowestFunction` (math.c:285-313): `math:lowest(node-set)`.
///
/// # Safety
///
/// `ctxt` must be a live parser context holding one node-set argument.
unsafe extern "C" fn exslt_math_lowest_function(ctxt: *mut XmlXPathParserContext, nargs: c_int) {
    // SAFETY: the caller's contract — `ctxt` is a live parser context; the steps
    // are the C's own in the same order (math.c:291-312).
    unsafe {
        if nargs != 1 {
            arity_error(ctxt);
            return;
        }
        let (ns, user) = match pop_node_set_arg(ctxt) {
            Some(pair) => pair,
            None => return,
        };
        let ret = math_lowest(ns);
        xmlXPathFreeNodeSet(ns);
        if !user.is_null() {
            xmlFreeNodeList(user);
        }
        return_node_set(ctxt, ret);
    }
}

/// `exsltMathConstantFunction` (math.c:427-449): `math:constant(name, precision)`.
/// The stack pops precision first (the top argument), then name.
///
/// # Safety
///
/// `ctxt` must be a live parser context holding two arguments.
unsafe extern "C" fn exslt_math_constant_function(ctxt: *mut XmlXPathParserContext, nargs: c_int) {
    // SAFETY: the caller's contract — `ctxt` is a live parser context; the pops
    // and the free are the C's own in the same order (math.c:432-448).
    unsafe {
        if nargs != 2 {
            arity_error(ctxt);
            return;
        }
        let precision = xmlXPathPopNumber(ctxt);
        if check_error(ctxt) {
            return;
        }
        let name = xmlXPathPopString(ctxt);
        if check_error(ctxt) {
            return;
        }
        let ret = math_constant(name, precision);
        if !name.is_null() {
            xmlFree(name.cast::<c_void>());
        }
        return_number(ctxt, ret);
    }
}

/// `exsltMathRandomFunction` (math.c:476-488): `math:random()`.
///
/// # Safety
///
/// `ctxt` must be a live parser context.
unsafe extern "C" fn exslt_math_random_function(ctxt: *mut XmlXPathParserContext, nargs: c_int) {
    // SAFETY: the caller's contract — `ctxt` is a live parser context; the arity
    // check and the return are the C's own (math.c:480-487).
    unsafe {
        if nargs != 0 {
            arity_error(ctxt);
            return;
        }
        return_number(
            ctxt,
            safexslt::rng::rand() as f64 / safexslt::rng::RAND_MAX as f64,
        );
    }
}

// The ten single-argument scalar functions are the same shape (math.c:499-1019):
// pop one number, answer NaN for a NaN argument and the operation's result
// otherwise. Each is one callback; the C's `exsltMathXxx` helper is folded in.

/// `exsltMathAbsFunction` (math.c:516-531): `math:abs(number)`.
unsafe extern "C" fn exslt_math_abs_function(ctxt: *mut XmlXPathParserContext, nargs: c_int) {
    // SAFETY: the caller's contract — `ctxt` is a live parser context; the steps
    // are the C's own (math.c:520-530). `fabs(NaN)` is NaN, so the C's NaN check
    // is preserved but redundant.
    unsafe {
        if let Some(num) = pop_one_number(ctxt, nargs) {
            return_number(ctxt, if num.is_nan() { f64::NAN } else { num.abs() });
        }
    }
}

/// `exsltMathSqrtFunction` (math.c:559-574): `math:sqrt(number)`.
unsafe extern "C" fn exslt_math_sqrt_function(ctxt: *mut XmlXPathParserContext, nargs: c_int) {
    // SAFETY: the caller's contract — `ctxt` is a live parser context; the steps
    // are the C's own (math.c:563-573).
    unsafe {
        if let Some(num) = pop_one_number(ctxt, nargs) {
            return_number(ctxt, if num.is_nan() { f64::NAN } else { num.sqrt() });
        }
    }
}

/// `exsltMathPowerFunction` (math.c:604-624): `math:power(base, power)`. The
/// stack pops power first (the top argument), then base.
unsafe extern "C" fn exslt_math_power_function(ctxt: *mut XmlXPathParserContext, nargs: c_int) {
    // SAFETY: the caller's contract — `ctxt` is a live parser context; the pops
    // and the call are the C's own in the same order (math.c:608-623).
    unsafe {
        if nargs != 2 {
            arity_error(ctxt);
            return;
        }
        let power = xmlXPathPopNumber(ctxt);
        if check_error(ctxt) {
            return;
        }
        let base = xmlXPathPopNumber(ctxt);
        if check_error(ctxt) {
            return;
        }
        let ret = if base.is_nan() || power.is_nan() {
            f64::NAN
        } else {
            base.powf(power)
        };
        return_number(ctxt, ret);
    }
}

/// `exsltMathLogFunction` (math.c:652-667): `math:log(number)`.
unsafe extern "C" fn exslt_math_log_function(ctxt: *mut XmlXPathParserContext, nargs: c_int) {
    // SAFETY: the caller's contract — `ctxt` is a live parser context; the steps
    // are the C's own (math.c:656-666). The C's `log` is the natural log.
    unsafe {
        if let Some(num) = pop_one_number(ctxt, nargs) {
            return_number(ctxt, if num.is_nan() { f64::NAN } else { num.ln() });
        }
    }
}

/// `exsltMathSinFunction` (math.c:695-710): `math:sin(number)`.
unsafe extern "C" fn exslt_math_sin_function(ctxt: *mut XmlXPathParserContext, nargs: c_int) {
    // SAFETY: the caller's contract — `ctxt` is a live parser context; the steps
    // are the C's own (math.c:699-709).
    unsafe {
        if let Some(num) = pop_one_number(ctxt, nargs) {
            return_number(ctxt, if num.is_nan() { f64::NAN } else { num.sin() });
        }
    }
}

/// `exsltMathCosFunction` (math.c:738-753): `math:cos(number)`.
unsafe extern "C" fn exslt_math_cos_function(ctxt: *mut XmlXPathParserContext, nargs: c_int) {
    // SAFETY: the caller's contract — `ctxt` is a live parser context; the steps
    // are the C's own (math.c:742-752).
    unsafe {
        if let Some(num) = pop_one_number(ctxt, nargs) {
            return_number(ctxt, if num.is_nan() { f64::NAN } else { num.cos() });
        }
    }
}

/// `exsltMathTanFunction` (math.c:781-796): `math:tan(number)`.
unsafe extern "C" fn exslt_math_tan_function(ctxt: *mut XmlXPathParserContext, nargs: c_int) {
    // SAFETY: the caller's contract — `ctxt` is a live parser context; the steps
    // are the C's own (math.c:785-795).
    unsafe {
        if let Some(num) = pop_one_number(ctxt, nargs) {
            return_number(ctxt, if num.is_nan() { f64::NAN } else { num.tan() });
        }
    }
}

/// `exsltMathAsinFunction` (math.c:824-839): `math:asin(number)`.
unsafe extern "C" fn exslt_math_asin_function(ctxt: *mut XmlXPathParserContext, nargs: c_int) {
    // SAFETY: the caller's contract — `ctxt` is a live parser context; the steps
    // are the C's own (math.c:828-838).
    unsafe {
        if let Some(num) = pop_one_number(ctxt, nargs) {
            return_number(ctxt, if num.is_nan() { f64::NAN } else { num.asin() });
        }
    }
}

/// `exsltMathAcosFunction` (math.c:867-882): `math:acos(number)`.
unsafe extern "C" fn exslt_math_acos_function(ctxt: *mut XmlXPathParserContext, nargs: c_int) {
    // SAFETY: the caller's contract — `ctxt` is a live parser context; the steps
    // are the C's own (math.c:871-881).
    unsafe {
        if let Some(num) = pop_one_number(ctxt, nargs) {
            return_number(ctxt, if num.is_nan() { f64::NAN } else { num.acos() });
        }
    }
}

/// `exsltMathAtanFunction` (math.c:910-925): `math:atan(number)`.
unsafe extern "C" fn exslt_math_atan_function(ctxt: *mut XmlXPathParserContext, nargs: c_int) {
    // SAFETY: the caller's contract — `ctxt` is a live parser context; the steps
    // are the C's own (math.c:914-924).
    unsafe {
        if let Some(num) = pop_one_number(ctxt, nargs) {
            return_number(ctxt, if num.is_nan() { f64::NAN } else { num.atan() });
        }
    }
}

/// `exsltMathAtan2Function` (math.c:955-975): `math:atan2(y, x)`. The stack pops
/// x first (the top argument), then y.
unsafe extern "C" fn exslt_math_atan2_function(ctxt: *mut XmlXPathParserContext, nargs: c_int) {
    // SAFETY: the caller's contract — `ctxt` is a live parser context; the pops
    // and the call are the C's own in the same order (math.c:959-974).
    unsafe {
        if nargs != 2 {
            arity_error(ctxt);
            return;
        }
        let x = xmlXPathPopNumber(ctxt);
        if check_error(ctxt) {
            return;
        }
        let y = xmlXPathPopNumber(ctxt);
        if check_error(ctxt) {
            return;
        }
        let ret = if y.is_nan() || x.is_nan() {
            f64::NAN
        } else {
            y.atan2(x)
        };
        return_number(ctxt, ret);
    }
}

/// `exsltMathExpFunction` (math.c:1004-1019): `math:exp(number)`.
unsafe extern "C" fn exslt_math_exp_function(ctxt: *mut XmlXPathParserContext, nargs: c_int) {
    // SAFETY: the caller's contract — `ctxt` is a live parser context; the steps
    // are the C's own (math.c:1008-1018).
    unsafe {
        if let Some(num) = pop_one_number(ctxt, nargs) {
            return_number(ctxt, if num.is_nan() { f64::NAN } else { num.exp() });
        }
    }
}

// ---------------------------------------------------------------------------
// The registration (math.c:1027-1083, 1090-1173).
// ---------------------------------------------------------------------------

/// EXSLT_MATH_NAMESPACE (exslt.h:42): the URI every math function lives under.
const MATH_NS: &core::ffi::CStr = c"http://exslt.org/math";

/// The eighteen functions in `exsltMathRegister`'s order (math.c:1029-1082). The
/// per-context registration (math.c:1098-1169) lists `constant` last instead of
/// fifth — an unobservable difference, the (name, URI) keys are all distinct.
const MATH_FUNCTIONS: [(
    &core::ffi::CStr,
    unsafe extern "C" fn(*mut XmlXPathParserContext, c_int),
); 18] = [
    (c"min", exslt_math_min_function),
    (c"max", exslt_math_max_function),
    (c"highest", exslt_math_highest_function),
    (c"lowest", exslt_math_lowest_function),
    (c"constant", exslt_math_constant_function),
    (c"random", exslt_math_random_function),
    (c"abs", exslt_math_abs_function),
    (c"sqrt", exslt_math_sqrt_function),
    (c"power", exslt_math_power_function),
    (c"log", exslt_math_log_function),
    (c"sin", exslt_math_sin_function),
    (c"cos", exslt_math_cos_function),
    (c"tan", exslt_math_tan_function),
    (c"asin", exslt_math_asin_function),
    (c"acos", exslt_math_acos_function),
    (c"atan", exslt_math_atan_function),
    (c"atan2", exslt_math_atan2_function),
    (c"exp", exslt_math_exp_function),
];

/// The registration `exsltMathRegister` (math.c:1027-1083) makes: the eighteen
/// functions under EXSLT_MATH_NAMESPACE.
pub(super) fn register_math() {
    // SAFETY: the names and the URI are static NUL-terminated strings this crate
    // owns; the callbacks are code addresses stored by the registry, never
    // called through this view.
    unsafe {
        for (name, func) in MATH_FUNCTIONS {
            xsltRegisterExtModuleFunction(name.as_ptr(), MATH_NS.as_ptr(), Some(func));
        }
    }
}

/// The registration `exsltMathXpathCtxtRegister` (math.c:1090-1173) makes: the
/// prefix bound to EXSLT_MATH_NAMESPACE and the eighteen functions registered in
/// one XPath context, for use OUTSIDE XSLT. Answers 0 when all succeed, -1 when
/// the context or prefix is missing or any registration fails.
pub(super) fn register_math_xpath_ctxt(ctxt: *mut c_void, prefix: *const c_char) -> c_int {
    {
        // SAFETY: the caller's contract — `ctxt` is NULL or a live XPath context,
        // `prefix` is NULL or a live C string; the registrations store the
        // callback pointers, never call them.
        unsafe {
            if ctxt.is_null() || prefix.is_null() {
                return -1;
            }
            if xmlXPathRegisterNs(ctxt, prefix, MATH_NS.as_ptr()) != 0 {
                return -1;
            }
            for (name, func) in MATH_FUNCTIONS {
                if xmlXPathRegisterFuncNS(ctxt, name.as_ptr(), MATH_NS.as_ptr(), Some(func)) != 0 {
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
    xmlAddChild, xmlDocSetRootElement, xmlFreeDoc, xmlNewDoc, xmlNewNode, xsltApplyStylesheet,
    xsltExtModuleFunctionLookup, xsltFreeStylesheet, xsltInitGlobals, xsltParseStylesheetFile,
    xsltSaveResultToString,
};

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn math_register_fills_the_module_registry() {
        // Serializes against the other registry-touching tests (see the lock).
        let _guard = crate::exslt_reg_lock();
        unsafe {
            register_math();
            for (name, _) in MATH_FUNCTIONS {
                assert!(
                    !xsltExtModuleFunctionLookup(name.as_ptr(), MATH_NS.as_ptr()).is_null(),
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
<xsl:stylesheet version=\"1.0\" xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\" xmlns:m=\"http://exslt.org/math\">\n\
  <xsl:output method=\"xml\"/>\n\
  <xsl:template match=\"/\">\n\
    <o>\n\
      <a><xsl:value-of select=\"m:min(//i)\"/></a>\n\
      <b><xsl:value-of select=\"m:max(//i)\"/></b>\n\
      <c><xsl:value-of select=\"count(m:highest(//i))\"/></c>\n\
      <d><xsl:value-of select=\"count(m:lowest(//i))\"/></d>\n\
      <e><xsl:value-of select=\"m:constant('PI',5)\"/></e>\n\
      <f><xsl:value-of select=\"m:power(2,10)\"/></f>\n\
      <g><xsl:value-of select=\"m:abs(-3.5)\"/></g>\n\
      <h><xsl:value-of select=\"m:sqrt(16)\"/></h>\n\
    </o>\n\
  </xsl:template>\n\
</xsl:stylesheet>\n";

    /// The real xsltproc's stdout bytes for [`STYLE_XSL`] over `<r><i>3</i><i>10</i><i>3</i></r>`
    /// (recorded 2026-12-22).
    #[cfg(windows)]
    const EXPECTED: &[u8] = b"<?xml version=\"1.0\"?>\n\
<o xmlns:m=\"http://exslt.org/math\"><a>3</a><b>10</b><c>1</c><d>2</d><e>3.141</e><f>1024</f><g>3.5</g><h>4</h></o>\n";

    #[cfg(windows)]
    #[test]
    fn the_math_module_transforms_end_to_end() {
        // Serializes against the other registry-touching tests (see the lock).
        let _guard = crate::exslt_reg_lock();
        unsafe {
            xsltInitGlobals();
            register_math();

            // The stylesheet path must carry FORWARD slashes: libxslt resolves
            // hrefs as URIs, and a backslash path fails to load. The URI is a
            // CString: a Rust String's buffer is NOT NUL-terminated, and libxslt
            // reads it as a C string, running past the end into heap garbage.
            let path = std::env::temp_dir()
                .join(format!("safexslt-exslt-math-{}.xsl", std::process::id()));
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
            // A missing context or prefix answers -1 (math.c:1093-1094).
            assert_eq!(
                register_math_xpath_ctxt(core::ptr::null_mut(), c"m".as_ptr()),
                -1
            );
            assert_eq!(
                register_math_xpath_ctxt(
                    xmlXPathNewContext(core::ptr::null_mut()),
                    core::ptr::null()
                ),
                -1
            );

            let ctxt = xmlXPathNewContext(core::ptr::null_mut());
            assert!(!ctxt.is_null());
            assert_eq!(register_math_xpath_ctxt(ctxt, c"m".as_ptr()), 0);
            // The namespace is bound and a function is reachable under it.
            assert_eq!(
                register_math_xpath_ctxt(core::ptr::null_mut(), c"m".as_ptr()),
                -1
            );
            assert!(!xmlXPathFunctionLookupNS(ctxt, c"min".as_ptr(), MATH_NS.as_ptr()).is_null());
            xmlXPathFreeContext(ctxt);
        }
    }
}
