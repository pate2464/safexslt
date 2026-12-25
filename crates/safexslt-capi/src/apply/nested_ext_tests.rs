//! Unit tests of the NESTED-extension road — an extension element inside another
//! extension element's body (the hosts' `test_extension_element_process_children_with_subextension_element`).
//! A sibling of [`super::tests`] so that file stays under the size limit; it
//! reuses that module's hand-assembled documents and helpers.

use super::tests::{cz, input_doc, lock};
use crate::apply::apply_stylesheets_user;
use crate::context::{free_transform_context, new_transform_context};
use crate::libxml2::{
    XmlChar, XmlDoc, XmlNode, xmlAddChild, xmlDocSetRootElement, xmlFree, xmlFreeDoc, xmlNewDoc,
    xmlNewDocNode, xmlNewNode, xmlNewNs, xmlNewProp, xmlSetNs, xmlStrdup,
};
use crate::libxslt::XsltTransformContext;
use crate::save::save_result_to_string;
use crate::stylesheet::{free_stylesheet, parse_stylesheet_doc};
use core::ffi::{c_int, c_void};
use std::ffi::CString;

/// The NESTED-extension callback's call counter — the host's `callback_call_counter`
/// (a class attribute, incremented before each element is built). A static, reset
/// at the start of the test; the TEST_LOCK keeps parallel runs off it.
static NESTED_COUNTER: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);

/// The nested-extension callback — the host's `MyExt.execute` shape: bump the counter,
/// build `el = etree.Element('MY', n=<counter>)` as a STANDALONE element (a NEW
/// doc with the element as its root — the shape the pull-back's standalone arm
/// handles), `process_children(context, el)` (move the insert to el, run the
/// extension's body, restore), then `output_parent.append(el)` (the insert
/// captured at dispatch time).
///
/// # Safety
///
/// `ctxt` is the run's OWN live mirror context; its `insert` field is live.
/// `inst` is a live style node whose `children` chain belongs to the style doc.
unsafe extern "C" fn rt_nested_cb(
    ctxt: *mut XsltTransformContext,
    node: *mut XmlNode,
    inst: *mut XmlNode,
    _comp: *mut c_void,
) {
    // SAFETY: see the contract above — the insert field is live, the libxml2
    // builders own the nodes they create, and `(*inst).children` is the style
    // node's chain (owned by the style doc for the whole call).
    unsafe {
        use std::sync::atomic::Ordering;
        let n = NESTED_COUNTER.fetch_add(1, Ordering::SeqCst) + 1;
        // el = etree.Element('MY', n=str(n)): a NEW doc, the element its root.
        let el_doc = crate::libxml2::xmlNewDoc(cz(c"1.0"));
        let el = xmlNewNode(core::ptr::null_mut(), cz(c"MY"));
        let val = format!("{}", n);
        let val_c = CString::new(val).expect("no NUL");
        crate::libxml2::xmlNewProp(el, cz(c"n"), val_c.as_ptr().cast::<XmlChar>());
        crate::libxml2::xmlDocSetRootElement(el_doc, el);
        // output_parent wraps the insert captured at dispatch time.
        let old_parent = (*ctxt).insert;
        // process_children(context, el): move the insert to el, run the body, restore.
        let old = (*ctxt).insert;
        (*ctxt).insert = el;
        crate::pump::on_worker(|| {
            crate::template::apply_one_template(ctxt, node, (*inst).children)
        });
        (*ctxt).insert = old;
        // output_parent.append(el).
        if !old_parent.is_null() {
            xmlAddChild(old_parent, el);
        }
    }
}

/// `<xsl:stylesheet version='1.0' xmlns:xsl='…' xmlns:e='urn:rn1'
/// extension-element-prefixes='e'><xsl:template match='/'>
/// <e:myext><A><e:myext><B/></e:myext></A></e:myext></xsl:template>
/// </xsl:stylesheet>` — the NESTED extension shape (the failing hosts test).
fn rt_nested_style_doc() -> *mut XmlDoc {
    // SAFETY: we own the doc; `parse_stylesheet_doc` takes it on success.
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
        assert!(!xmlNewProp(root, cz(c"extension-element-prefixes"), cz(c"e")).is_null());
        let e_ns = xmlNewNs(root, cz(c"urn:rn1"), cz(c"e"));
        assert!(!e_ns.is_null());
        xmlDocSetRootElement(doc, root);
        (*doc).URL = xmlStrdup(cz(c"style.xsl")) as *const XmlChar;
        let tmpl = xmlNewDocNode(doc, xsl, cz(c"template"), core::ptr::null());
        assert!(!tmpl.is_null());
        assert!(!xmlNewProp(tmpl, cz(c"match"), cz(c"/")).is_null());
        assert!(!xmlAddChild(root, tmpl).is_null());
        let outer = xmlNewDocNode(doc, e_ns, cz(c"myext"), core::ptr::null());
        assert!(!xmlAddChild(tmpl, outer).is_null());
        let a = xmlNewDocNode(doc, core::ptr::null_mut(), cz(c"A"), core::ptr::null());
        assert!(!xmlAddChild(outer, a).is_null());
        let inner = xmlNewDocNode(doc, e_ns, cz(c"myext"), core::ptr::null());
        assert!(!xmlAddChild(a, inner).is_null());
        let b = xmlNewDocNode(doc, core::ptr::null_mut(), cz(c"B"), core::ptr::null());
        assert!(!xmlAddChild(inner, b).is_null());
        doc
    }
}

/// The nested-extension pin, through a REAL run on the hosts' road (a user
/// context + a ctx-local registration): the outer callback's standalone MY pulls
/// back under the root, the inner one under `<A>`, and the flush re-parents both
/// — the result is `<MYn="1"><A><MYn="2"><B/></MY></A></MY>`.
#[test]
fn a_nested_extension_element_reconstructs_the_expected_tree() {
    let _guard = lock();
    // SAFETY: we own every document for the whole call; the style doc is TAKEN
    // by parse and released by `free_stylesheet`; the input is ours; the context
    // is ours — libxslt never frees one it was handed (transform.c:6201-6202),
    // so `free_transform_context` below releases it.
    unsafe {
        NESTED_COUNTER.store(0, std::sync::atomic::Ordering::SeqCst);
        let style = parse_stylesheet_doc(rt_nested_style_doc());
        assert!(!style.is_null());
        let input = input_doc();
        assert!(!input.is_null());
        let ctxt = new_transform_context(style, input);
        assert!(!ctxt.is_null());
        let name = CString::new("myext").expect("no NUL");
        let uri = CString::new("urn:rn1").expect("no NUL");
        assert_eq!(
            crate::extreg::register_context_element(
                ctxt.cast::<c_void>(),
                name.as_ptr().cast::<c_void>(),
                uri.as_ptr().cast::<c_void>(),
                rt_nested_cb as *const () as *mut c_void,
            ),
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
        assert!(!res.is_null(), "the nested extension runs");
        let mut txt: *mut XmlChar = core::ptr::null_mut();
        let mut len: c_int = 0;
        assert_eq!(save_result_to_string(&mut txt, &mut len, res, style), 0);
        let n = usize::try_from(len).expect("a non-negative length");
        let bytes = std::slice::from_raw_parts(txt as *const u8, n).to_vec();
        xmlFree(txt.cast::<c_void>());
        let actual = std::str::from_utf8(&bytes)
            .expect("the result is UTF-8")
            .to_string();
        assert_eq!(
            actual, "<?xml version=\"1.0\"?>\n<MY n=\"1\"><A><MY n=\"2\"><B/></MY></A></MY>\n",
            "the nested extension reconstructs the expected tree"
        );
        xmlFreeDoc(res);
        free_transform_context(ctxt);
        xmlFreeDoc(input);
        free_stylesheet(style);
    }
}
