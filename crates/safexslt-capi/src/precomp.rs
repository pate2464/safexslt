//! Compiled forms of extension elements (`xsltElemPreComp`, extensions.c:1450-1640).
//!
//! A module may register a function that prepares its element while the stylesheet is
//! compiled. What it returns goes to the element's own function at every run. Without one,
//! libxslt makes a plain form. All of them hang on the stylesheet, which frees them.

use core::ffi::{c_int, c_void};

use safexslt::compile::{RootKind, Stylesheet};
use safexslt::tree::{NodeId, NodeKind};

use crate::extreg::ExtElement;
use crate::libxml2::{XML_ELEMENT_NODE, XmlNode, xmlFree, xmlMalloc};
use crate::libxslt::{XsltElemPreComp, XsltStylesheet};
use crate::stylesheet::stylesheet_host_node;

const XSL: &str = "http://www.w3.org/1999/XSL/Transform";
/// `XSLT_FUNC_EXTENSION` (xsltInternals.h:444).
const EXTENSION: c_int = 22;

/// `xsltPreComputeFunction` (extensions.h:134-137).
type PreCompute =
    unsafe extern "C" fn(*mut XsltStylesheet, *mut XmlNode, *mut c_void) -> *mut XsltElemPreComp;
/// `xsltElemPreCompDeallocator` (xsltInternals.h:460).
type Deallocator = unsafe extern "C" fn(*mut XsltElemPreComp);

/// The deallocator of a plain form (extensions.c:1472).
unsafe extern "C" fn free_plain(comp: *mut XsltElemPreComp) {
    // SAFETY: `new_form` allocated it.
    unsafe { xmlFree(comp.cast()) };
}

/// `xsltInitElemPreComp` (extensions.c:1490-1501): fill the common part of a form and hand
/// it to the stylesheet. NULL arguments do nothing here.
///
/// # Safety
///
/// `comp` is NULL or at least as large as the common part, `style` NULL or live.
pub unsafe fn init(
    comp: *mut XsltElemPreComp,
    style: *mut XsltStylesheet,
    inst: *mut XmlNode,
    function: *mut c_void,
    free: *mut c_void,
) {
    if comp.is_null() || style.is_null() {
        return;
    }
    // SAFETY: the contract above.
    unsafe {
        (*comp).type_ = EXTENSION;
        (*comp).func = function;
        (*comp).inst = inst;
        (*comp).free = free;
        (*comp).next = (*style).preComps.cast();
        (*style).preComps = comp.cast();
    }
}

/// `xsltNewElemPreComp` (extensions.c:1515-1533): a plain form. NULL without a stylesheet.
///
/// # Safety
///
/// `style` is NULL or live.
pub unsafe fn new_form(
    style: *mut XsltStylesheet,
    inst: *mut XmlNode,
    function: *mut c_void,
) -> *mut XsltElemPreComp {
    if style.is_null() {
        return core::ptr::null_mut();
    }
    // SAFETY: a fresh block of the right size.
    unsafe {
        let size = core::mem::size_of::<XsltElemPreComp>();
        let comp = xmlMalloc(size).cast::<XsltElemPreComp>();
        if !comp.is_null() {
            core::ptr::write_bytes(comp.cast::<u8>(), 0, size);
            let free = free_plain as *const () as *mut c_void;
            init(comp, style, inst, function, free);
        }
        comp
    }
}

/// `xsltPreComputeExtModuleElement` (extensions.c:1595-1645): the form of an extension
/// element that a module registered, else NULL.
///
/// # Safety
///
/// Both pointers are NULL or live.
pub unsafe fn precompute(style: *mut XsltStylesheet, inst: *mut XmlNode) -> *mut XsltElemPreComp {
    let null = core::ptr::null_mut();
    if style.is_null() || inst.is_null() {
        return null;
    }
    // SAFETY: the contract above; a registered function is live code of the host.
    unsafe {
        if (*inst).type_ != XML_ELEMENT_NODE || (*inst).ns.is_null() {
            return null;
        }
        let (name, uri) = ((*inst).name, (*(*inst).ns).href);
        let Some(ext) = crate::extreg::element(name.cast(), uri.cast()) else {
            return null;
        };
        let ExtElement { precomp, transform } = ext;
        let mut comp = null;
        if !precomp.is_null() {
            let function = std::mem::transmute::<*mut c_void, PreCompute>(precomp);
            comp = function(style, inst, transform);
        }
        if comp.is_null() {
            comp = new_form(style, inst, transform);
        }
        comp
    }
}

/// Prepare every extension element of a stylesheet and its included files, in document
/// order, as libxslt does while it parses them (preproc.c:2356-2366).
///
/// # Safety
///
/// `style` is the live mirror of `engine`, whose main stylesheet is registered.
pub unsafe fn precompute_all(style: *mut XsltStylesheet, engine: &Stylesheet) {
    if engine.ext_uris.is_empty() || !crate::extreg::has_elements() {
        return;
    }
    // SAFETY: the contract above.
    unsafe {
        file(
            style,
            engine,
            engine.root,
            engine.kind == RootKind::LiteralResult,
        )
    };
}

/// The elements of one file. A template that is the whole file has no declarations.
///
/// # Safety
///
/// As [`precompute_all`].
unsafe fn file(style: *mut XsltStylesheet, engine: &Stylesheet, root: NodeId, literal: bool) {
    let doc = &engine.doc;
    let uri_of = |id: NodeId| {
        let ns = doc.get(id).ns?;
        doc.get(ns).value.as_deref()
    };
    // SAFETY: the contract above.
    unsafe {
        if literal {
            return body(style, engine, root);
        }
        for &child in doc.children(root) {
            let node = doc.get(child);
            if node.kind != NodeKind::Element {
                continue;
            }
            let uri = uri_of(child);
            if uri == Some(XSL) && node.name == "include" {
                let included = engine.included_files.iter().find(|f| f.include == child);
                if let Some(included) = included {
                    let literal = uri_of(included.root) != Some(XSL);
                    file(style, engine, included.root, literal);
                }
            } else if uri == Some(XSL) || uri == Some("http://exslt.org/functions") {
                for &inner in doc.children(child) {
                    body(style, engine, inner);
                }
            }
        }
    }
}

/// `node` and everything below it.
///
/// # Safety
///
/// As [`precompute_all`].
unsafe fn body(style: *mut XsltStylesheet, engine: &Stylesheet, node: NodeId) {
    let doc = &engine.doc;
    let mut todo = vec![node];
    while let Some(id) = todo.pop() {
        let node = doc.get(id);
        if node.kind != NodeKind::Element {
            continue;
        }
        let uri = node.ns.and_then(|ns| doc.get(ns).value.as_deref());
        if let Some(uri) = uri.filter(|uri| engine.ext_uris.iter().any(|known| known == uri)) {
            // SAFETY: the main stylesheet keeps the nodes of all its files; an element
            // that no module knows gets no form.
            unsafe {
                if crate::extreg::knows(&node.name, uri) {
                    let mut main = style;
                    while !(*main).parent.is_null() {
                        main = (*main).parent;
                    }
                    if let Some(host) = stylesheet_host_node(main, id) {
                        let comp = precompute(style, host);
                        (*host).psvi = comp.cast();
                    }
                }
            }
        }
        todo.extend(doc.children(id).iter().rev());
    }
}

/// The form that a run hands to the element's function, NULL when it was not prepared.
///
/// # Safety
///
/// `inst` is NULL or a live extension element of a stylesheet.
pub unsafe fn form_of(inst: *mut XmlNode) -> *mut XsltElemPreComp {
    if inst.is_null() {
        return core::ptr::null_mut();
    }
    // SAFETY: the contract above; only `body` fills the field of an extension element.
    unsafe { (*inst).psvi.cast() }
}

/// `xsltFreeStylePreComps` (preproc.c:1951-1966): free the forms of a stylesheet, each
/// extension's with its own function.
///
/// # Safety
///
/// `style` is NULL or live, and no run uses it any more.
pub unsafe fn free_forms(style: *mut XsltStylesheet) {
    if style.is_null() {
        return;
    }
    // SAFETY: the contract above; every form starts with the common part.
    unsafe {
        let mut comp = (*style).preComps.cast::<XsltElemPreComp>();
        (*style).preComps = core::ptr::null_mut();
        while !comp.is_null() {
            let next = (*comp).next;
            if (*comp).type_ != EXTENSION {
                xmlFree(comp.cast());
            } else if !(*comp).free.is_null() {
                let free = std::mem::transmute::<*mut c_void, Deallocator>((*comp).free);
                free(comp);
            }
            comp = next;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_happens_without_a_stylesheet() {
        let null = core::ptr::null_mut();
        // SAFETY: NULL is allowed everywhere here.
        unsafe {
            assert!(new_form(null, core::ptr::null_mut(), core::ptr::null_mut()).is_null());
            assert!(precompute(null, core::ptr::null_mut()).is_null());
            assert!(form_of(core::ptr::null_mut()).is_null());
            init(
                core::ptr::null_mut(),
                null,
                core::ptr::null_mut(),
                core::ptr::null_mut(),
                core::ptr::null_mut(),
            );
            free_forms(null);
        }
    }
}
