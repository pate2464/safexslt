//! The user-parameter road: `xsltEvalUserParams`, `xsltQuoteUserParams`,
//! `xsltEvalOneUserParam`, `xsltQuoteOneUserParam`.
//!
//! libxslt stores every parameter a host hands over in `ctxt->globalVars`
//! (variables.c:1660, `xmlHashAddEntry2`) as an `xsltStackElem` whose value is
//! ALREADY computed (variables.c:1640-1653). TWO roads feed it, and both go
//! through the SAME [`xsltProcessUserParamInternal`](variables.c:1459-1667):
//!
//! * the **XPath** road — `xsltEvalUserParams` / `xsltEvalOneUserParam`: the
//!   value is an expression evaluated against the initial context
//!   (variables.c:1559-1617);
//! * the **LITERAL** road — `xsltQuoteUserParams` / `xsltQuoteOneUserParam`:
//!   the value is stored UNCHANGED as a string (variables.c:1648-1650, the
//!   `eval = 0` arm). This is the only road that can carry a value holding BOTH
//!   quote characters, which the XPath road cannot express.
//!
//! The name split (`{uri}name` / `prefix:name`), the "already defined" log and
//! the "do not overwrite variables" check run on BOTH roads; only the evaluation
//! arm differs, so the engine's [`Param::eval`] is the whole difference
//! (safexslt's `eval_one_user_param`).
//!
//! WHERE THE VALUES LIVE. libxslt's hash holds libxml2 `xsltStackElem`s; our
//! engine holds its own `user_params` vector and evaluates it at transform start.
//! So a parameter a host stored here is kept as a [`Param`] in [`PARAMS`], keyed
//! by the HOST's context pointer — the same side-table shape
//! [`crate::stylesheet`]'s registry uses. Nothing here touches libxml2
//! memory, so the host's live-block count is unaffected, and
//! [`crate::context::free_transform_context`] drops the entry where libxslt frees
//! `ctxt->globalVars` (`xsltFreeGlobalVariables`, transform.c:754).
//!
//! ORDER. `xsltApplyStylesheetInternal` evaluates the array the caller passed (transform.c:6019-6021) after the
//! parameters that are on the context already, and the first value of a name stays (hash.c:438-446). So
//! [`crate::apply`] hands these to the engine ahead of the array's own.
//!
//! AT THE CALL libxslt reports what is wrong with a parameter and computes its value, so both happen here, and the
//! engine takes the result over without a message. The expression sees the parameters stored before it, but no
//! global variable, because those are evaluated later.

use std::sync::Mutex;
use std::sync::MutexGuard;

use core::ffi::c_int;

use safexslt::runtime::{Globals, hides_param, split_param_name};
use safexslt::{Before, Param, Value};

use crate::apply::{XSLT_STATE_STOPPED, c_to_string};
use crate::globals;
use crate::libxml2::XmlChar;
use crate::libxslt::XsltTransformContext;

/// The HOST's `xsltTransformContextPtr` → the parameters stored on it, in the
/// order the host stored them (libxslt's hash has no order, but the
/// first-wins-on-duplicate rule makes the order observable).
///
/// A `Vec`, not a `HashMap`: a process creates a handful of contexts, and
/// `Vec::new()` is `const` (stylesheet.rs's reason).
static PARAMS: Mutex<Vec<(usize, Vec<Param>)>> = Mutex::new(Vec::new());

/// Lock the table, surviving a poisoned lock (stylesheet.rs's `registry`).
fn table() -> MutexGuard<'static, Vec<(usize, Vec<Param>)>> {
    match PARAMS.lock() {
        Ok(guard) => guard,
        Err(err) => err.into_inner(),
    }
}

/// Report something about a parameter (`xsltTransformError` without a place).
///
/// # Safety
///
/// `ctxt` is live.
unsafe fn report(ctxt: *mut XsltTransformContext, text: &str) {
    let text = format!("{text}\n");
    // SAFETY: the contract above.
    unsafe {
        crate::errhook::transform_error(
            ctxt,
            (*ctxt).style,
            core::ptr::null_mut(),
            text.as_bytes(),
        );
    }
}

/// `xsltProcessUserParamInternal` (variables.c:1459-1667) for ONE parameter:
/// the three guards, then the pair stored under the context's key.
///
/// The C's own guard order (:1476-1481): a NULL context is an error, a NULL
/// name or a NULL value is a SUCCESS that stores nothing.
///
/// # Safety
///
/// `ctxt` is NULL or a live context the host owns; `name`/`value` are NULL or
/// NUL-terminated strings live for the whole call.
unsafe fn store_one(
    ctxt: *mut XsltTransformContext,
    name: *const XmlChar,
    value: *const XmlChar,
    eval: bool,
) -> c_int {
    if ctxt.is_null() {
        // variables.c:1476-1477.
        return -1;
    }
    if name.is_null() || value.is_null() {
        // variables.c:1478-1481 — nothing is stored, and 0 is NOT an error.
        return 0;
    }
    // SAFETY: the contract above.
    unsafe {
        let Some(engine) = crate::stylesheet::lookup_engine((*ctxt).style) else {
            return -1;
        };
        let raw = c_to_string(name.cast::<core::ffi::c_char>());
        let value = c_to_string(value.cast::<core::ffi::c_char>());
        let key = split_param_name(&raw, &engine.namespaces);
        if let Some(problem) = &key.problem {
            report(ctxt, problem);
        }
        let (name, uri) = (key.name, key.ns_uri);
        let again = format!("Global parameter {name} already defined");
        let known = globals::is_stored(ctxt, &name, uri.as_deref());
        if known {
            report(ctxt, &again);
        }
        globals::make_hash(ctxt);
        if hides_param(&engine, &name, uri.as_deref()) {
            return 0;
        }
        let before = if eval {
            // The others only matter to an expression that names one.
            let others = if value.contains('$') {
                lookup_params(ctxt)
            } else {
                Vec::new()
            };
            let address = ctxt as usize;
            let has_document = !(*ctxt).initialContextDoc.is_null();
            let answer = crate::apply::outside_run(ctxt, &others, Globals::Leave, |ctx, hosts| {
                let value = ctx.eval_user_param(&value, &name, has_document).ok()?;
                let before = match &value {
                    // Its nodes are the engine's, and those of a run are others.
                    Value::Nodes(nodes) | Value::Rtf(nodes) if !nodes.is_empty() => Before::Checked,
                    value => Before::Known(value.clone()),
                };
                let values = vec![(name.clone(), uri.clone(), value)];
                globals::store(address as *mut XsltTransformContext, ctx, hosts, values);
                Some(before)
            });
            match answer.flatten() {
                Some(before) => before,
                None => {
                    // variables.c:1612-1616.
                    (*ctxt).state = XSLT_STATE_STOPPED;
                    return -1;
                }
            }
        } else {
            globals::store_text(ctxt, &name, uri.as_deref(), &value);
            Before::Known(Value::Str(value.clone()))
        };
        if known {
            report(ctxt, &again);
            return 0;
        }
        let param = Param {
            name: raw,
            value,
            eval,
            before,
        };
        let mut guard = table();
        match guard.iter_mut().find(|(key, _)| *key == ctxt as usize) {
            Some((_, params)) => params.push(param),
            None => guard.push((ctxt as usize, vec![param])),
        }
    }
    0
}

/// `xsltEvalOneUserParam` (variables.c:1749-1755) — the XPath road.
///
/// # Safety
///
/// `ctxt` is NULL or a live context the host owns; `name`/`value` are NULL or
/// NUL-terminated strings live for the whole call.
pub unsafe fn eval_one_user_param(
    ctxt: *mut XsltTransformContext,
    name: *const XmlChar,
    value: *const XmlChar,
) -> c_int {
    // SAFETY: see the contract above.
    unsafe { store_one(ctxt, name, value, true) }
}

/// `xsltQuoteOneUserParam` (variables.c:1770-1776) — the LITERAL road.
///
/// # Safety
///
/// `ctxt` is NULL or a live context the host owns; `name`/`value` are NULL or
/// NUL-terminated strings live for the whole call.
pub unsafe fn quote_one_user_param(
    ctxt: *mut XsltTransformContext,
    name: *const XmlChar,
    value: *const XmlChar,
) -> c_int {
    // SAFETY: see the contract above.
    unsafe { store_one(ctxt, name, value, false) }
}

/// The array walk both `xsltEvalUserParams` and `xsltQuoteUserParams` share
/// (variables.c:1685-1699 / 1714-1729): NULL params is a no-op answering 0, and
/// the FIRST failure ends the pass with -1. The array is a NULL-terminated
/// name/value pair list read two entries at a time, so an odd tail's missing
/// value arrives as NULL and [`store_one`] answers 0 for it — the C's own
/// behaviour, and the walk continues.
///
/// # Safety
///
/// `params` is NULL or a NULL-terminated array the caller owns for the whole
/// call; every name/value pointer in it is NUL-terminated C data.
unsafe fn walk(
    ctxt: *mut XsltTransformContext,
    params: *const *const core::ffi::c_char,
    eval: bool,
) -> c_int {
    if params.is_null() {
        // variables.c:1690-1691 / 1720-1721.
        return 0;
    }
    // SAFETY: the array is NULL-terminated at an even index; every pointer read
    // below is live for the whole call (contract above), and `store_one` takes
    // the same guards.
    unsafe {
        let mut i = 0usize;
        loop {
            let name = *params.add(2 * i);
            if name.is_null() {
                break;
            }
            let value = *params.add(2 * i + 1);
            if store_one(ctxt, name.cast::<XmlChar>(), value.cast::<XmlChar>(), eval) != 0 {
                return -1;
            }
            i += 1;
        }
    }
    0
}

/// `xsltEvalUserParams` (variables.c:1684-1699) — evaluate every pair of the
/// array as XPath.
///
/// # Safety
///
/// See [`walk`].
pub unsafe fn eval_user_params(
    ctxt: *mut XsltTransformContext,
    params: *const *const core::ffi::c_char,
) -> c_int {
    // SAFETY: see the contract above.
    unsafe { walk(ctxt, params, true) }
}

/// `xsltQuoteUserParams` (variables.c:1714-1729) — store every pair LITERALLY.
///
/// # Safety
///
/// See [`walk`].
pub unsafe fn quote_user_params(
    ctxt: *mut XsltTransformContext,
    params: *const *const core::ffi::c_char,
) -> c_int {
    // SAFETY: see the contract above.
    unsafe { walk(ctxt, params, false) }
}

/// The parameters a host stored on `ctxt`, in storage order — what
/// [`crate::apply`] hands to the engine ahead of the params array. NULL answers
/// empty (a context we created ourselves carries none).
pub fn lookup_params(ctxt: *mut XsltTransformContext) -> Vec<Param> {
    if ctxt.is_null() {
        return Vec::new();
    }
    // SAFETY: the table is process-wide and [`table`] survives a poisoned lock;
    // the guard is alive for the whole clone.
    table()
        .iter()
        .find(|&&(key, _)| key == ctxt as usize)
        .map(|(_, params)| params.clone())
        .unwrap_or_default()
}

/// Drop `ctxt`'s entry — `xsltFreeGlobalVariables` (transform.c:754) frees
/// libxslt's `ctxt->globalVars`, and this is our half of it. Without it a freed
/// context's pointer could be handed to a NEW context at the same address and
/// inherit the old parameters.
pub fn drop_params(ctxt: *mut XsltTransformContext) {
    if ctxt.is_null() {
        return;
    }
    // SAFETY: the table is process-wide and [`table`] survives a poisoned lock.
    let mut guard = table();
    if let Some(pos) = guard.iter().position(|&(key, _)| key == ctxt as usize) {
        guard.remove(pos);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apply::apply_stylesheets_user;
    use crate::apply::tests::lock;
    use crate::context::{free_transform_context, new_transform_context};
    use crate::libxml2::{
        XML_ELEMENT_NODE, XML_TEXT_NODE, xmlAddChild, xmlDocSetRootElement, xmlFreeDoc, xmlNewDoc,
        xmlNewDocNode, xmlNewNs, xmlNewProp, xmlSetNs,
    };
    use crate::stylesheet::{free_stylesheet, parse_stylesheet_doc};
    use std::ffi::{CStr, CString};

    fn cz(s: &CStr) -> *const XmlChar {
        s.as_ptr() as *const XmlChar
    }

    /// `<xsl:stylesheet version='1.0'><xsl:param name='a'/><xsl:template
    /// match='/'><out><xsl:value-of select='$a'/></out></xsl:template>
    /// </xsl:stylesheet>` — assembled by hand because the parser is banned.
    fn param_style_doc() -> *mut crate::libxml2::XmlDoc {
        // SAFETY: we own the doc; parse_stylesheet_doc takes it on success.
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
            xmlDocSetRootElement(doc, root);
            (*doc).URL = crate::libxml2::xmlStrdup(cz(c"style.xsl")) as *const XmlChar;
            let param = xmlNewDocNode(doc, xsl, cz(c"param"), core::ptr::null());
            assert!(!param.is_null());
            assert!(!xmlNewProp(param, cz(c"name"), cz(c"a")).is_null());
            assert!(!xmlAddChild(root, param).is_null());
            let tmpl = xmlNewDocNode(doc, xsl, cz(c"template"), core::ptr::null());
            assert!(!tmpl.is_null());
            assert!(!xmlNewProp(tmpl, cz(c"match"), cz(c"/")).is_null());
            assert!(!xmlAddChild(root, tmpl).is_null());
            let out = xmlNewDocNode(doc, core::ptr::null_mut(), cz(c"out"), core::ptr::null());
            assert!(!out.is_null());
            assert!(!xmlAddChild(tmpl, out).is_null());
            let vo = xmlNewDocNode(doc, xsl, cz(c"value-of"), core::ptr::null());
            assert!(!vo.is_null());
            assert!(!xmlNewProp(vo, cz(c"select"), cz(c"$a")).is_null());
            assert!(!xmlAddChild(out, vo).is_null());
            doc
        }
    }

    /// A minimal input document `<r/>`.
    fn input_doc() -> *mut crate::libxml2::XmlDoc {
        // SAFETY: we own the doc; the caller frees it.
        unsafe {
            let doc = xmlNewDoc(cz(c"1.0"));
            assert!(!doc.is_null());
            let root = xmlNewDocNode(doc, core::ptr::null_mut(), cz(c"r"), core::ptr::null());
            assert!(!root.is_null());
            xmlDocSetRootElement(doc, root);
            doc
        }
    }

    /// The text of a host document's FIRST element's first text child — the
    /// walk skips a DTD/comment/PI child first, because the result document may
    /// carry one ahead of the root element (the DTD child).
    ///
    /// # Safety
    ///
    /// `doc` is a live host document.
    unsafe fn root_text(doc: *mut crate::libxml2::XmlDoc) -> String {
        // SAFETY: the doc is live and we only read it.
        unsafe {
            let elem = first_of_type((*doc).children, XML_ELEMENT_NODE);
            assert!(!elem.is_null(), "the result has an element");
            let text = first_of_type((*elem).children, XML_TEXT_NODE);
            assert!(!text.is_null(), "the element carries text");
            let content = (*text).content;
            assert!(!content.is_null());
            CStr::from_ptr(content as *const core::ffi::c_char)
                .to_string_lossy()
                .into_owned()
        }
    }

    /// The first node in `cur`'s sibling chain with libxml2's `type`, or NULL.
    ///
    /// # Safety
    ///
    /// Every node in the chain is live.
    unsafe fn first_of_type(
        cur: *mut crate::libxml2::XmlNode,
        ty: core::ffi::c_int,
    ) -> *mut crate::libxml2::XmlNode {
        // SAFETY: see the contract above.
        unsafe {
            let mut node = cur;
            while !node.is_null() && (*node).type_ != ty {
                node = (*node).next;
            }
            node
        }
    }

    #[test]
    fn the_guards_are_libxlts_own() {
        let _guard = lock();
        // SAFETY: NULL is exactly what the contract allows to be rejected.
        unsafe {
            let name = CString::new("a").unwrap();
            let value = CString::new("1").unwrap();
            // variables.c:1476-1477 — a NULL context is an error.
            assert_eq!(
                eval_one_user_param(
                    core::ptr::null_mut(),
                    cz(name.as_c_str()),
                    cz(value.as_c_str())
                ),
                -1
            );
            assert_eq!(
                quote_one_user_param(
                    core::ptr::null_mut(),
                    cz(name.as_c_str()),
                    cz(value.as_c_str())
                ),
                -1
            );
            // variables.c:1690-1691 / 1720-1721 — NULL params is a no-op.
            assert_eq!(
                eval_user_params(core::ptr::null_mut(), core::ptr::null()),
                0
            );
            assert_eq!(
                quote_user_params(core::ptr::null_mut(), core::ptr::null()),
                0
            );
        }
    }

    #[test]
    fn a_null_name_or_value_stores_nothing() {
        let _guard = lock();
        // SAFETY: we own the context for the whole call and free it at the end.
        unsafe {
            let style_doc = param_style_doc();
            let style = parse_stylesheet_doc(style_doc);
            assert!(!style.is_null());
            let input = input_doc();
            let ctxt = new_transform_context(style, input);
            assert!(!ctxt.is_null());
            let name = CString::new("a").unwrap();
            let value = CString::new("1").unwrap();
            // variables.c:1478-1481 — a NULL name or value is a SUCCESS that
            // stores nothing, so the table stays empty for this context.
            assert_eq!(
                eval_one_user_param(ctxt, core::ptr::null(), cz(value.as_c_str())),
                0
            );
            assert_eq!(
                eval_one_user_param(ctxt, cz(name.as_c_str()), core::ptr::null()),
                0
            );
            assert!(lookup_params(ctxt).is_empty());
            free_transform_context(ctxt);
            xmlFreeDoc(input);
            free_stylesheet(style);
        }
    }

    #[test]
    fn the_two_roads_keep_the_value_and_the_flag() {
        let _guard = lock();
        // SAFETY: we own the context for the whole call and free it at the end.
        unsafe {
            let style_doc = param_style_doc();
            let style = parse_stylesheet_doc(style_doc);
            assert!(!style.is_null());
            let input = input_doc();
            let ctxt = new_transform_context(style, input);
            assert!(!ctxt.is_null());
            let aname = CString::new("a").unwrap();
            let aval = CString::new("it's \"both\"").unwrap();
            let nname = CString::new("n").unwrap();
            // The XPath road evaluates at the call, so the value must
            // be a SOUND expression ("2*21"); a broken one answers -1 (pinned in
            // `a_broken_expression_flips_the_state_and_stores_nothing`).
            let nval = CString::new("2*21").unwrap();
            // variables.c:1770-1776 — the LITERAL road.
            assert_eq!(
                quote_one_user_param(ctxt, cz(aname.as_c_str()), cz(aval.as_c_str())),
                0
            );
            // variables.c:1749-1755 — the XPath road.
            assert_eq!(
                eval_one_user_param(ctxt, cz(nname.as_c_str()), cz(nval.as_c_str())),
                0
            );
            let params = lookup_params(ctxt);
            assert_eq!(params.len(), 2, "storage order is kept");
            assert_eq!(params[0].name, "a");
            assert_eq!(params[0].value, "it's \"both\"");
            assert!(!params[0].eval, "the quoting road is literal");
            assert_eq!(params[1].name, "n");
            assert_eq!(params[1].value, "2*21");
            assert!(params[1].eval, "the eval road evaluates");
            // The table's entry is gone with the context (transform.c:754).
            free_transform_context(ctxt);
            xmlFreeDoc(input);
            free_stylesheet(style);
        }
    }

    #[test]
    fn a_broken_expression_flips_the_state_and_stores_nothing() {
        let _guard = lock();
        // SAFETY: we own the context for the whole call and free it at the end.
        unsafe {
            let style_doc = param_style_doc();
            let style = parse_stylesheet_doc(style_doc);
            assert!(!style.is_null());
            let input = input_doc();
            let ctxt = new_transform_context(style, input);
            assert!(!ctxt.is_null());
            let name = CString::new("a").unwrap();
            let broken = CString::new("1+").unwrap();
            // variables.c:1612-1616 — a broken expression answers -1 and flips
            // the state to STOPPED (xsltInternals.h:1676), BEFORE anything is
            // stored.
            assert_eq!(
                eval_one_user_param(ctxt, cz(name.as_c_str()), cz(broken.as_c_str())),
                -1
            );
            assert_eq!((*ctxt).state, XSLT_STATE_STOPPED);
            assert!(lookup_params(ctxt).is_empty());
            // The LITERAL road does not evaluate (:1648-1650): the same name
            // stores fine afterwards, value kept UNCHANGED.
            let value = CString::new("<raw>").unwrap();
            assert_eq!(
                quote_one_user_param(ctxt, cz(name.as_c_str()), cz(value.as_c_str())),
                0
            );
            let params = lookup_params(ctxt);
            assert_eq!(params.len(), 1);
            assert_eq!(params[0].name, "a");
            assert_eq!(params[0].value, "<raw>");
            assert!(!params[0].eval);
            free_transform_context(ctxt);
            xmlFreeDoc(input);
            free_stylesheet(style);
        }
    }

    #[test]
    fn the_array_forms_walk_pairs() {
        let _guard = lock();
        // SAFETY: we own the context and the C strings for the whole call.
        unsafe {
            let style_doc = param_style_doc();
            let style = parse_stylesheet_doc(style_doc);
            assert!(!style.is_null());
            let input = input_doc();
            let ctxt = new_transform_context(style, input);
            assert!(!ctxt.is_null());
            let a = CString::new("a").unwrap();
            let av = CString::new("'lit'").unwrap();
            let z = CString::new("{urn:p}z").unwrap();
            let zv = CString::new("ns").unwrap();
            let null = core::ptr::null::<core::ffi::c_char>();
            let arr: [*const core::ffi::c_char; 5] =
                [a.as_ptr(), av.as_ptr(), z.as_ptr(), zv.as_ptr(), null];
            // variables.c:1714-1729 — every pair stored LITERALLY.
            assert_eq!(quote_user_params(ctxt, arr.as_ptr()), 0);
            let params = lookup_params(ctxt);
            assert_eq!(params.len(), 2);
            assert_eq!(params[0].name, "a");
            assert_eq!(params[1].name, "{urn:p}z");
            assert!(params.iter().all(|p| !p.eval));
            free_transform_context(ctxt);
            xmlFreeDoc(input);
            free_stylesheet(style);
        }
    }

    #[test]
    fn a_literal_param_reaches_the_result_through_a_host_context() {
        let _guard = lock();
        // SAFETY: we own every document and the context for the whole call; the
        // stylesheet takes the style doc and free_stylesheet releases
        // it; the input and result docs are ours to free.
        unsafe {
            let style_doc = param_style_doc();
            let style = parse_stylesheet_doc(style_doc);
            assert!(!style.is_null());
            let input = input_doc();
            let ctxt = new_transform_context(style, input);
            assert!(!ctxt.is_null());
            // The value holds BOTH quote characters — the XPath road cannot
            // express it, the literal road can (params.c:5).
            let name = CString::new("a").unwrap();
            let value = CString::new("it's \"both\"").unwrap();
            assert_eq!(
                quote_one_user_param(ctxt, cz(name.as_c_str()), cz(value.as_c_str())),
                0
            );
            let res = apply_stylesheets_user(
                style,
                input,
                core::ptr::null(),
                core::ptr::null(),
                core::ptr::null_mut(),
                ctxt,
            );
            assert!(!res.is_null(), "the quoted parameter must run");
            assert_eq!(root_text(res), "it's \"both\"");
            xmlFreeDoc(res);
            free_transform_context(ctxt);
            xmlFreeDoc(input);
            free_stylesheet(style);
        }
    }

    #[test]
    fn an_earlier_stored_param_resolves_in_a_later_expression() {
        let _guard = lock();
        // SAFETY: we own the context for the whole call and free it at the end.
        unsafe {
            let style_doc = param_style_doc();
            let style = parse_stylesheet_doc(style_doc);
            assert!(!style.is_null());
            let input = input_doc();
            let ctxt = new_transform_context(style, input);
            assert!(!ctxt.is_null());
            let a = CString::new("a").unwrap();
            let av = CString::new("2*21").unwrap();
            assert_eq!(
                eval_one_user_param(ctxt, cz(a.as_c_str()), cz(av.as_c_str())),
                0
            );
            // transform.c:671-672 — the C's param-evaluation context carries
            // the variable lookup, so `$a` resolves against the param stored
            // above: the SECOND answers 0 and the state stays OK.
            let b = CString::new("b").unwrap();
            let bv = CString::new("$a + 1").unwrap();
            assert_eq!(
                eval_one_user_param(ctxt, cz(b.as_c_str()), cz(bv.as_c_str())),
                0
            );
            assert_eq!((*ctxt).state, crate::apply::XSLT_STATE_OK);
            let params = lookup_params(ctxt);
            assert_eq!(params.len(), 2, "both params are stored");
            assert_eq!(params[1].name, "b");
            assert_eq!(params[1].value, "$a + 1");
            assert!(params[1].eval);
            free_transform_context(ctxt);
            xmlFreeDoc(input);
            free_stylesheet(style);
        }
    }

    #[test]
    fn a_chained_reference_resolves() {
        let _guard = lock();
        // SAFETY: we own the context for the whole call and free it at the end.
        unsafe {
            let style_doc = param_style_doc();
            let style = parse_stylesheet_doc(style_doc);
            assert!(!style.is_null());
            let input = input_doc();
            let ctxt = new_transform_context(style, input);
            assert!(!ctxt.is_null());
            // Each param references the one BEFORE it — the resolver
            // re-evaluates the chain (the C's hash holds every earlier
            // computed value, variables.c:1652).
            let a = CString::new("a").unwrap();
            let av = CString::new("2*21").unwrap();
            let b = CString::new("b").unwrap();
            let bv = CString::new("$a * 2").unwrap();
            let c = CString::new("c").unwrap();
            let cv = CString::new("$b + 1").unwrap();
            assert_eq!(
                eval_one_user_param(ctxt, cz(a.as_c_str()), cz(av.as_c_str())),
                0
            );
            assert_eq!(
                eval_one_user_param(ctxt, cz(b.as_c_str()), cz(bv.as_c_str())),
                0
            );
            assert_eq!(
                eval_one_user_param(ctxt, cz(c.as_c_str()), cz(cv.as_c_str())),
                0
            );
            assert_eq!((*ctxt).state, crate::apply::XSLT_STATE_OK);
            free_transform_context(ctxt);
            xmlFreeDoc(input);
            free_stylesheet(style);
        }
    }

    #[test]
    fn a_literal_param_resolves_as_a_string() {
        let _guard = lock();
        // SAFETY: we own the context for the whole call and free it at the end.
        unsafe {
            let style_doc = param_style_doc();
            let style = parse_stylesheet_doc(style_doc);
            assert!(!style.is_null());
            let input = input_doc();
            let ctxt = new_transform_context(style, input);
            assert!(!ctxt.is_null());
            // variables.c:1770-1776 — the LITERAL road stores the value
            // verbatim, and the XPath road reads it as a STRING (:1648-1650 —
            // `elem->value = xmlXPathNewString(value)`).
            let s = CString::new("s").unwrap();
            let sv = CString::new("hello").unwrap();
            assert_eq!(
                quote_one_user_param(ctxt, cz(s.as_c_str()), cz(sv.as_c_str())),
                0
            );
            let b = CString::new("b").unwrap();
            let bv = CString::new("concat($s, '!')").unwrap();
            assert_eq!(
                eval_one_user_param(ctxt, cz(b.as_c_str()), cz(bv.as_c_str())),
                0
            );
            assert_eq!((*ctxt).state, crate::apply::XSLT_STATE_OK);
            free_transform_context(ctxt);
            xmlFreeDoc(input);
            free_stylesheet(style);
        }
    }

    #[test]
    fn a_namespaced_param_does_not_match_an_unprefixed_reference() {
        let _guard = lock();
        // SAFETY: we own the context for the whole call and free it at the end.
        unsafe {
            let style_doc = param_style_doc();
            let style = parse_stylesheet_doc(style_doc);
            assert!(!style.is_null());
            let input = input_doc();
            let ctxt = new_transform_context(style, input);
            assert!(!ctxt.is_null());
            // variables.c:1495-1506 — the `{uri}name` form stores the URI.
            let za = CString::new("{urn:p}a").unwrap();
            let zv = CString::new("1").unwrap();
            assert_eq!(
                eval_one_user_param(ctxt, cz(za.as_c_str()), cz(zv.as_c_str())),
                0
            );
            // The C's hash key is (name, href): an unprefixed `$a` looks up
            // ("a", NULL) and misses it — the reference fails, the state flips
            // to STOPPED (:1612-1616) and nothing is stored.
            let b = CString::new("b").unwrap();
            let bv = CString::new("$a + 1").unwrap();
            assert_eq!(
                eval_one_user_param(ctxt, cz(b.as_c_str()), cz(bv.as_c_str())),
                -1
            );
            assert_eq!((*ctxt).state, XSLT_STATE_STOPPED);
            assert_eq!(
                lookup_params(ctxt).len(),
                1,
                "the failed param stores nothing"
            );
            free_transform_context(ctxt);
            xmlFreeDoc(input);
            free_stylesheet(style);
        }
    }

    #[test]
    fn a_declared_global_does_not_resolve_at_param_time() {
        let _guard = lock();
        // SAFETY: we own the context for the whole call and free it at the end.
        unsafe {
            let style_doc = param_style_doc();
            let style = parse_stylesheet_doc(style_doc);
            assert!(!style.is_null());
            let input = input_doc();
            let ctxt = new_transform_context(style, input);
            assert!(!ctxt.is_null());
            // The stylesheet declares `<xsl:param name='a'/>` — a DECLARED
            // global. Declarations are not in the hash until
            // `xsltEvalGlobalVariables` runs (variables.c:1288-1339), so `$a`
            // at param time misses even though the stylesheet declares it.
            let b = CString::new("b").unwrap();
            let bv = CString::new("$a + 1").unwrap();
            assert_eq!(
                eval_one_user_param(ctxt, cz(b.as_c_str()), cz(bv.as_c_str())),
                -1
            );
            assert_eq!((*ctxt).state, XSLT_STATE_STOPPED);
            assert!(lookup_params(ctxt).is_empty());
            free_transform_context(ctxt);
            xmlFreeDoc(input);
            free_stylesheet(style);
        }
    }
}
