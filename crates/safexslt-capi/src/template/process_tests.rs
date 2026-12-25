//! Unit tests of [`super::process_one_node`] and of the trees it brings into a run.

use super::process_one_node;
use crate::apply::XSLT_STATE_STOPPED;
use crate::apply::tests::{input_doc, lock, template_style_doc};
use crate::context::{free_transform_context, new_transform_context};
use crate::copyin::copy_in;
use crate::foreign;
use crate::libxml2::{
    XmlChar, XmlDoc, XmlNode, xmlAddChild, xmlDocSetRootElement, xmlFreeDoc, xmlNewDoc,
    xmlNewDocNode, xmlNewDocText,
};
use crate::libxslt::{XsltStylesheet, XsltTransformContext};
use crate::stylesheet::{free_stylesheet, lookup_engine, parse_stylesheet_doc};
use core::ffi::CStr;
use safexslt::runtime::TransformContext;
use safexslt::serialize::{SaveOptions, serialize_document};

fn cz(s: &CStr) -> *const XmlChar {
    s.as_ptr().cast()
}

/// Run `body` inside a prepared run of a stylesheet whose only template matches `/` and
/// writes `<out/>`; the answer is what the run's result holds afterwards.
fn in_a_run(
    body: impl FnOnce(&TransformContext<'_>, *mut XsltTransformContext, *mut XsltStylesheet),
) -> String {
    let _guard = lock();
    // SAFETY: every document is ours for the whole call, the stylesheet takes its own; the
    // parked run is cleared before anything it points to goes away.
    unsafe {
        let style = parse_stylesheet_doc(template_style_doc());
        let engine = lookup_engine(style).expect("a parsed stylesheet is registered");
        let input = input_doc();
        let (arena_input, _hosts, back) = copy_in(input).expect("copies in").into_parts();
        let ctx = TransformContext::new(&engine, &arena_input).expect("a context builds");
        let ctxt = new_transform_context(style, input);
        crate::live::park_back(&back);
        crate::live::park_context(&ctx);
        body(&ctx, ctxt, style);
        crate::live::clear();
        let out = serialize_document(&ctx.output.borrow(), &SaveOptions::default());
        free_transform_context(ctxt);
        xmlFreeDoc(input);
        free_stylesheet(style);
        String::from_utf8(out).expect("the result is UTF-8")
    }
}

/// `<t>text</t>` in a document of the host's own.
fn own_doc() -> *mut XmlDoc {
    // SAFETY: libxml2 constructors; the caller frees the document.
    unsafe {
        let doc = xmlNewDoc(cz(c"1.0"));
        let root = xmlNewDocNode(doc, core::ptr::null_mut(), cz(c"t"), core::ptr::null());
        xmlDocSetRootElement(doc, root);
        xmlAddChild(root, xmlNewDocText(doc, cz(c"text")));
        doc
    }
}

#[test]
fn null_and_a_stopped_context_process_nothing() {
    let out = in_a_run(|_, ctxt, _| {
        // SAFETY: NULL is allowed; `ctxt` is the live context.
        unsafe {
            process_one_node(
                core::ptr::null_mut(),
                core::ptr::null_mut(),
                core::ptr::null(),
            );
            process_one_node(ctxt, core::ptr::null_mut(), core::ptr::null());
            (*ctxt).state = XSLT_STATE_STOPPED;
            process_one_node(ctxt, (*ctxt).document.cast(), core::ptr::null());
            process_one_node(ctxt, (*(*ctxt).style).doc.cast(), core::ptr::null());
        }
    });
    assert!(!out.contains("<out/>"), "{out}");
}

/// The stylesheet's own tree joins the run once, and its nodes lead back to the host's.
#[test]
fn a_stylesheet_node_is_processed_in_its_own_tree() {
    let out = in_a_run(|ctx, ctxt, style| {
        // SAFETY: the stylesheet and its document are live.
        unsafe {
            let doc = (*style).doc;
            process_one_node(ctxt, doc.cast::<XmlNode>(), core::ptr::null());
            let root = (*doc).children;
            let id = foreign::engine_node(ctx, style, root).expect("a stylesheet node");
            assert_ne!(id.doc, 0, "not the input's number");
            assert_eq!(foreign::engine_node(ctx, style, root), Some(id));
            assert_eq!(foreign::host_node(id), Some(root));
            assert_eq!(foreign::host_doc(id.doc), Some(doc));
        }
    });
    assert!(out.contains("<out/>"), "{out}");
}

/// A document of the host is known only while one of its nodes is processed.
#[test]
fn a_node_of_the_hosts_document_takes_the_built_in_rule() {
    let doc = own_doc();
    let out = in_a_run(|ctx, ctxt, style| {
        // SAFETY: `doc` is live until the end of the test.
        unsafe {
            let root = (*doc).children;
            process_one_node(ctxt, root, core::ptr::null());
            assert_eq!(foreign::engine_node(ctx, style, root), None);
            let mut seen = false;
            foreign::with_engine_node(ctx, style, (*root).children, |id| {
                seen = true;
                assert_eq!(foreign::host_node(id), Some((*root).children));
                assert_eq!(foreign::host_doc(id.doc), Some(doc));
            });
            assert!(seen);
        }
    });
    assert!(out.contains("text"), "{out}");
    // SAFETY: ours, and nothing points into it any more.
    unsafe { xmlFreeDoc(doc) };
}

#[test]
fn a_kept_error_is_taken_once_and_the_first_one_wins() {
    let _guard = crate::apply::tests::lock();
    foreign::note_failure(safexslt::Error::Runtime("first".into()));
    foreign::note_failure(safexslt::Error::Runtime("second".into()));
    assert!(matches!(foreign::take_failure(), Some(safexslt::Error::Runtime(m)) if m == "first"));
    assert!(foreign::take_failure().is_none());
}
