//! What a host's own XPath evaluation needs from a running transform.
//!
//! Extension code often evaluates an expression with `ctxt->xpathCtxt`. libxml2 runs it
//! then, and asks the context for variables and for the functions XSLT adds (`key`,
//! `document`, ...). The answers are in the engine, so these functions carry the arguments
//! there and the answer back.

use core::ffi::{CStr, c_int, c_void};
use safexslt::tree::NumberMap as HashMap;

use safexslt::runtime::{Globals, HostParam, TransformContext};
use safexslt::tree::NodeId;
use safexslt::{EvalError, Value};

use crate::hostfn::{push_arg, take_result};
use crate::libxml2::{
    XPATH_INVALID_ARITY, XPATH_INVALID_TYPE, XmlChar, XmlNode, XmlNodeSet, XmlNs, XmlXPathContext,
    XmlXPathObject, XmlXPathParserContext, xmlRealloc, xmlXPathErr, xmlXPathFreeObject,
    xmlXPathRegisterFuncNS,
};
use crate::libxslt::{XsltStackElem, XsltTransformContext};
use crate::pump::on_worker;

/// libxml2's codes for the errors that need no other place here (xpath.h).
const XPATH_EXPR_ERROR: c_int = 7;
const XPATH_UNKNOWN_FUNC_ERROR: c_int = 9;
const XPATH_MEMORY_ERROR: c_int = 15;

/// The shape of an XPath function in C.
type XPathFunction = extern "C" fn(*mut XmlXPathParserContext, c_int);

/// The run `ctxt` belongs to, if it is the one of this thread.
///
/// # Safety
///
/// The answer is only valid while the run waits for the host.
unsafe fn run_of<'a>(ctxt: *mut XsltTransformContext) -> Option<&'a TransformContext<'a>> {
    // SAFETY: the contract above.
    unsafe {
        if crate::live::mirror_ctxt() != Some(ctxt) {
            return None;
        }
        crate::live::live_context()
    }
}

/// Show the host that the engine reported an error (xsltutils.c:770-772).
///
/// # Safety
///
/// `ctxt` is live.
unsafe fn note_error(ctxt: *mut XsltTransformContext) {
    // SAFETY: the contract above.
    unsafe {
        if (*ctxt).state == 0 {
            (*ctxt).state = 1; // XSLT_STATE_ERROR
        }
    }
}

/// A C string as text; NULL is `None`.
///
/// # Safety
///
/// `s` is NULL or a live NUL-terminated string.
unsafe fn text(s: *const XmlChar) -> Option<String> {
    if s.is_null() {
        return None;
    }
    // SAFETY: the contract above.
    let bytes = unsafe { CStr::from_ptr(s.cast()) };
    Some(bytes.to_string_lossy().into_owned())
}

/// A value of the engine as an object the host owns. Its nodes are the host's own ones.
fn to_host(ctx: &TransformContext<'_>, value: &Value) -> *mut XmlXPathObject {
    let node = |id: NodeId| crate::foreign::value_node(ctx, id);
    let none = HashMap::default();
    // No document has this number, so `node` answers for the input's nodes as well.
    // SAFETY: `node` answers live nodes that outlive the callback that asks.
    unsafe { push_arg(value, &[], &none, &none, u32::MAX, &node) }.unwrap_or(core::ptr::null_mut())
}

/// A host's object as a value of the engine.
///
/// # Safety
///
/// `obj` is NULL or a live object, `ctxt` the run's own context.
unsafe fn to_engine(
    ctx: &TransformContext<'_>,
    ctxt: *mut XsltTransformContext,
    obj: *mut XmlXPathObject,
) -> Option<Value> {
    let copies = Default::default();
    let register = |doc| ctx.register_foreign_document(doc);
    // SAFETY: the contract above; the nodes of a live object are live.
    unsafe {
        take_result(obj, &|node| {
            crate::foreign::engine_node(ctx, (*ctxt).style, node)
                .or_else(|| crate::hostfn::foreign_result_node(node, &register, &copies))
        })
    }
}

/// A variable's value as an object the host frees, NULL if there is none.
/// `xsltXPathVariableLookup` (variables.c:2268-2374) reports a missing one,
/// `xsltVariableLookup` (:1945-1972) does not.
///
/// # Safety
///
/// `ctxt` is NULL or live, the strings NULL or NUL-terminated.
pub unsafe fn variable(
    ctxt: *mut XsltTransformContext,
    name: *const XmlChar,
    uri: *const XmlChar,
    report: bool,
) -> *mut XmlXPathObject {
    if ctxt.is_null() || name.is_null() {
        return core::ptr::null_mut();
    }
    // SAFETY: the contract above.
    on_worker(|| unsafe {
        // Global values the run already has: their fragments stay until the context goes.
        let run = run_of(ctxt);
        let (Some(name_text), uri_text) = (text(name), text(uri)) else {
            return core::ptr::null_mut();
        };
        if let Some(ctx) = run
            && let Some(value) = ctx.host_variable(&name_text, uri_text.as_deref())
        {
            return to_host(ctx, &value);
        }
        let found = crate::globals::variable_lookup(ctxt, name, uri);
        if found.is_null() && run.is_none() {
            evaluate_again(ctxt, &name_text, uri_text.as_deref());
        }
        if !found.is_null() || !report {
            return found.cast();
        }
        let message = match &uri_text {
            Some(uri) => format!("Variable '{{{uri}}}{name_text}' has not been declared.\n"),
            None => format!("Variable '{name_text}' has not been declared.\n"),
        };
        match run {
            Some(ctx) => {
                ctx.host_error(message.trim_end());
                note_error(ctxt);
            }
            None => {
                let inst = (*ctxt).inst;
                let none = core::ptr::null_mut();
                crate::errhook::transform_error(ctxt, none, inst, message.as_bytes());
            }
        }
        core::ptr::null_mut()
    })
}

/// Evaluate a global variable that failed in the run, for its messages: C tries it at every lookup
/// (variables.c:1922-1932).
///
/// # Safety
///
/// `ctxt` is live and not running.
unsafe fn evaluate_again(ctxt: *mut XsltTransformContext, name: &str, uri: Option<&str>) {
    // SAFETY: the contract above.
    unsafe {
        if !crate::globals::were_evaluated(ctxt) {
            return;
        }
        let Some(engine) = crate::stylesheet::lookup_engine((*ctxt).style) else {
            return;
        };
        let declares = |style: &safexslt::compile::Stylesheet| {
            let mut globals = style.globals.iter();
            globals.any(|def| def.name == name && def.ns_uri.as_deref() == uri)
        };
        if !engine.import_chain().into_iter().any(declares) {
            return;
        }
        let params = crate::params::lookup_params(ctxt);
        crate::apply::outside_run(ctxt, &params, Globals::Leave, |ctx, _| {
            ctx.host_variable(name, uri);
        });
    }
}

/// `xsltGetKey` (keys.c:436-490): the nodes of a key value. The set stays the run's, or the context's after a run.
///
/// # Safety
///
/// As for [`variable`].
pub unsafe fn key(
    ctxt: *mut XsltTransformContext,
    name: *const XmlChar,
    uri: *const XmlChar,
    value: *const XmlChar,
) -> *mut XmlNodeSet {
    if ctxt.is_null() {
        return core::ptr::null_mut();
    }
    // SAFETY: the contract above; the object is ours, and its set moves to the run's list.
    on_worker(|| unsafe {
        let (Some(name), Some(value)) = (text(name), text(value)) else {
            return core::ptr::null_mut();
        };
        let uri = text(uri);
        if let Some(ctx) = run_of(ctxt) {
            let set = key_set(ctx, &name, uri.as_deref(), &value);
            if !set.is_null() {
                crate::foreign::keep_set(set);
            }
            return set;
        }
        if (*ctxt).document.is_null() || (*ctxt).nbKeys == 0 {
            return core::ptr::null_mut();
        }
        let wanted = format!("{name}\0{}\0{value}", uri.as_deref().unwrap_or("\0"));
        if let Some(set) = crate::foreign::known_key_set(ctxt as usize, &wanted) {
            return set;
        }
        let found = crate::apply::outside_run(ctxt, &[], Globals::Leave, |ctx, _| {
            key_set(ctx, &name, uri.as_deref(), &value) as usize
        });
        let set = found.unwrap_or(0) as *mut XmlNodeSet;
        if !set.is_null() {
            crate::foreign::keep_key_set(ctxt as usize, wanted, set);
        }
        set
    })
}

/// The nodes of a key value as a set of the host's, or NULL.
///
/// # Safety
///
/// `ctx` is the context of this thread.
unsafe fn key_set(
    ctx: &TransformContext<'_>,
    name: &str,
    uri: Option<&str>,
    value: &str,
) -> *mut XmlNodeSet {
    let Some(nodes) = ctx.host_key(name, uri, value) else {
        return core::ptr::null_mut();
    };
    let obj = to_host(ctx, &Value::Nodes(nodes));
    if obj.is_null() {
        return core::ptr::null_mut();
    }
    // SAFETY: the object is ours, and its set moves to the caller.
    unsafe {
        let set = core::mem::replace(&mut (*obj).nodesetval, core::ptr::null_mut());
        xmlXPathFreeObject(obj);
        set
    }
}

/// The parameters of a C list, for `xsltProcessOneNode`.
///
/// # Safety
///
/// `elem` is NULL or a live list of parameters with values, `ctxt` the run's own context.
pub(crate) unsafe fn params(
    ctx: &TransformContext<'_>,
    ctxt: *mut XsltTransformContext,
    mut elem: *const XsltStackElem,
) -> Vec<HostParam> {
    let mut out = Vec::new();
    // SAFETY: the contract above.
    unsafe {
        while !elem.is_null() {
            if let Some(name) = text((*elem).name)
                && let Some(value) = to_engine(ctx, ctxt, (*elem).value)
            {
                out.push((name, text((*elem).nameURI), value));
            }
            elem = (*elem).next;
        }
    }
    out
}

/// Take the topmost value off the stack (`valuePop`, xpath.c:2823-2839).
///
/// # Safety
///
/// `pctxt` is a live parser context.
unsafe fn pop(pctxt: *mut XmlXPathParserContext) -> *mut XmlXPathObject {
    // SAFETY: the contract above; `valueTab` holds `valueNr` objects.
    unsafe {
        if (*pctxt).valueNr <= 0 {
            return core::ptr::null_mut();
        }
        (*pctxt).valueNr -= 1;
        let nr = (*pctxt).valueNr as usize;
        let slot = (*pctxt).valueTab.add(nr);
        (*pctxt).value = if nr > 0 {
            *(*pctxt).valueTab.add(nr - 1)
        } else {
            core::ptr::null_mut()
        };
        core::mem::replace(&mut *slot, core::ptr::null_mut())
    }
}

/// Put a value on the stack (`valuePush`, xpath.c:2849-2886). `false` without memory.
///
/// # Safety
///
/// `pctxt` is a live parser context, `obj` a live object that belongs to it from now on.
unsafe fn push(pctxt: *mut XmlXPathParserContext, obj: *mut XmlXPathObject) -> bool {
    // SAFETY: the contract above.
    unsafe {
        if (*pctxt).valueNr >= (*pctxt).valueMax {
            let max = ((*pctxt).valueMax.max(5) as usize) * 2;
            let size = max * size_of::<*mut XmlXPathObject>();
            let tab = xmlRealloc((*pctxt).valueTab.cast(), size);
            if tab.is_null() {
                xmlXPathFreeObject(obj);
                return false;
            }
            (*pctxt).valueTab = tab.cast();
            (*pctxt).valueMax = max as c_int;
        }
        *(*pctxt).valueTab.add((*pctxt).valueNr as usize) = obj;
        (*pctxt).value = obj;
        (*pctxt).valueNr += 1;
    }
    true
}

/// One of the functions XSLT adds to XPath, called by libxml2 or by extension code
/// (`xsltKeyFunction`, `xsltDocumentFunction`, ..., functions.c).
///
/// # Safety
///
/// `pctxt` is NULL or the live parser context of the call, with `nargs` values.
pub unsafe fn call(pctxt: *mut XmlXPathParserContext, nargs: c_int, name: &str) {
    // SAFETY: the contract above.
    unsafe {
        if pctxt.is_null() || (*pctxt).context.is_null() {
            return;
        }
        let xpath = (*pctxt).context;
        let ctxt = (*xpath).extra.cast::<XsltTransformContext>();
        let error = on_worker(|| {
            if ctxt.is_null() {
                return Some((XPATH_UNKNOWN_FUNC_ERROR, true));
            }
            if let Some(ctx) = run_of(ctxt) {
                return call_with(ctx, pctxt, nargs, name);
            }
            // The functions belong to the context, which has them before its run and after it.
            let parser = pctxt as usize;
            crate::apply::outside_run(ctxt, &[], Globals::Leave, |ctx, _| {
                call_with(ctx, parser as *mut XmlXPathParserContext, nargs, name)
            })
            .unwrap_or(Some((XPATH_UNKNOWN_FUNC_ERROR, true)))
        });
        match error {
            Some((code, true)) => xmlXPathErr(pctxt, code),
            Some((code, false)) => (*pctxt).error = code,
            None => {}
        }
    }
}

/// Call one of the functions with a context of the engine. The answer is an error of libxml2, and whether it has to be
/// reported.
///
/// # Safety
///
/// As for [`call`]; `ctx` is the context of this thread.
unsafe fn call_with(
    ctx: &TransformContext<'_>,
    pctxt: *mut XmlXPathParserContext,
    nargs: c_int,
    name: &str,
) -> Option<(c_int, bool)> {
    // SAFETY: the contract above.
    unsafe {
        let xpath = (*pctxt).context;
        let ctxt = (*xpath).extra.cast::<XsltTransformContext>();
        let mut args = Vec::new();
        for _ in 0..nargs {
            let obj = pop(pctxt);
            args.push(to_engine(ctx, ctxt, obj));
            xmlXPathFreeObject(obj);
        }
        args.reverse();
        let Some(args) = args.into_iter().collect::<Option<Vec<Value>>>() else {
            return Some((XPATH_INVALID_TYPE, true));
        };
        let node = crate::foreign::engine_node(ctx, (*ctxt).style, (*xpath).node)
            .unwrap_or_else(|| ctx.node.get());
        match ctx.call_xslt_function(name, node, prefixes(xpath), &args) {
            Ok(value) => {
                let obj = to_host(ctx, &value);
                (obj.is_null() || !push(pctxt, obj)).then_some((XPATH_MEMORY_ERROR, true))
            }
            // The function has already reported it.
            Err(EvalError::TransformError(_)) => {
                note_error(ctxt);
                Some((XPATH_INVALID_TYPE, false))
            }
            Err(EvalError::InvalidArity) => Some((XPATH_INVALID_ARITY, true)),
            Err(EvalError::InvalidType) => Some((XPATH_INVALID_TYPE, true)),
            Err(_) => Some((XPATH_EXPR_ERROR, true)),
        }
    }
}

/// The prefixes the host gave its expression; the first entry of a prefix wins.
///
/// # Safety
///
/// `xpath` is a live context whose list has `nsNr` entries.
unsafe fn prefixes(xpath: *mut XmlXPathContext) -> Vec<(String, String)> {
    // SAFETY: the contract above.
    unsafe {
        let list: *mut *mut XmlNs = (*xpath).namespaces;
        let count = if list.is_null() { 0 } else { (*xpath).nsNr };
        let entries = (0..usize::try_from(count).unwrap_or(0)).filter_map(|i| {
            let ns = *list.add(i);
            if ns.is_null() {
                return None;
            }
            Some((text((*ns).prefix)?, text((*ns).href)?))
        });
        let mut out: Vec<(String, String)> = Vec::new();
        for (prefix, href) in entries {
            if out.iter().all(|(known, _)| *known != prefix) {
                out.push((prefix, href));
            }
        }
        out
    }
}

/// `xsltRegisterAllFunctions` (functions.c:1090-1109).
///
/// # Safety
///
/// `xpath` is NULL or a live XPath context.
pub unsafe fn register_all(xpath: *mut c_void) {
    use crate::exports as x;
    let all: [(&CStr, XPathFunction); 9] = [
        (c"current", current),
        (c"document", x::xsltDocumentFunction),
        (c"key", x::xsltKeyFunction),
        (c"unparsed-entity-uri", x::xsltUnparsedEntityURIFunction),
        (c"format-number", x::xsltFormatNumberFunction),
        (c"generate-id", x::xsltGenerateIdFunction),
        (c"system-property", x::xsltSystemPropertyFunction),
        (c"element-available", x::xsltElementAvailableFunction),
        (c"function-available", x::xsltFunctionAvailableFunction),
    ];
    if xpath.is_null() {
        return;
    }
    for (name, function) in all {
        let code = function as *const () as *mut c_void;
        // SAFETY: the contract above; libxml2 copies the name.
        unsafe {
            xmlXPathRegisterFuncNS(xpath, name.as_ptr().cast(), core::ptr::null(), code);
        }
    }
}

/// `current()`, which libxslt does not export (functions.c:792-803).
extern "C" fn current(pctxt: *mut XmlXPathParserContext, nargs: c_int) {
    // SAFETY: libxml2 calls it with the parser context of the call.
    ffi_guard!("current", unsafe { call(pctxt, nargs, "current") })
}

/// `xsltCheckExtPrefix` and `xsltCheckExtURI` (extensions.c:1185-1262): does the stylesheet
/// declare an extension namespace with this prefix, or with this name?
///
/// # Safety
///
/// `style` is NULL or a live stylesheet, `wanted` NULL or NUL-terminated.
pub unsafe fn is_extension(
    style: *mut crate::libxslt::XsltStylesheet,
    wanted: *const XmlChar,
    by_uri: bool,
) -> bool {
    // SAFETY: the contract above; the document lives as long as the stylesheet.
    unsafe {
        let Some(engine) = crate::stylesheet::lookup_engine(style) else {
            return false;
        };
        let wanted = text(wanted);
        if !by_uri {
            let wanted = wanted.as_deref().unwrap_or("#default");
            return engine.extension_prefixes.iter().any(|p| p == wanted);
        }
        let doc = (*style).doc;
        let (Some(wanted), false) = (wanted, doc.is_null()) else {
            return false;
        };
        let mut root: *mut XmlNode = (*doc).children;
        while !root.is_null() && (*root).type_ != crate::libxml2::XML_ELEMENT_NODE {
            root = (*root).next;
        }
        engine.extension_prefixes.iter().any(|prefix| {
            let name = std::ffi::CString::new(prefix.as_str()).unwrap_or_default();
            let name = if prefix == "#default" {
                core::ptr::null()
            } else {
                name.as_ptr().cast()
            };
            let ns = crate::libxml2::xmlSearchNs(doc, root, name);
            !ns.is_null() && text((*ns).href).as_ref() == Some(&wanted)
        })
    }
}
