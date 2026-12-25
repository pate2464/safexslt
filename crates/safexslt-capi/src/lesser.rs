//! Exports of libxslt that few programs call: attributes of a template, blank text of a
//! tree, the debugger's hooks, the clock and the trace setting.

use core::ffi::{CStr, c_int, c_long, c_void};
use std::sync::Mutex;
use std::sync::atomic::{AtomicI32, AtomicI64, Ordering};
use std::time::Instant;

use crate::libxml2::{
    XML_ATTRIBUTE_NODE, XML_ELEMENT_NODE, XML_TEXT_NODE, XmlAttr, XmlChar, XmlNode, xmlDictLookup,
    xmlFreeNode, xmlFreeNodeList, xmlNewNsProp, xmlNewText, xmlStrEqual, xmlStrdup, xmlUnlinkNode,
};
use crate::libxslt::{XsltStylesheet, XsltTransformContext};

const XSL: &CStr = c"http://www.w3.org/1999/XSL/Transform";
const XML_ENTITY_REF_NODE: c_int = 5;

/// Is this an attribute of XSLT itself, such as `xsl:use-attribute-sets`?
///
/// # Safety
///
/// `attr` is live.
unsafe fn is_xslt(attr: *mut XmlAttr) -> bool {
    // SAFETY: the contract above.
    unsafe {
        let ns = (*attr).ns;
        !ns.is_null() && xmlStrEqual((*ns).href, XSL.as_ptr().cast()) != 0
    }
}

/// An attribute's own text; an empty one has no text node.
///
/// # Safety
///
/// `attr` is live.
unsafe fn raw_value(attr: *mut XmlAttr) -> *const XmlChar {
    // SAFETY: the contract above.
    unsafe {
        let text = (*attr).children;
        if text.is_null() || (*text).content.is_null() {
            c"".as_ptr().cast()
        } else {
            (*text).content
        }
    }
}

/// `xsltAttrTemplateProcess` (templates.c:495-625): copy one attribute of the stylesheet to
/// `target`, with its `{...}` parts evaluated if it stands on a literal result element.
///
/// # Safety
///
/// The pointers are NULL or live.
pub unsafe fn attribute(
    ctxt: *mut XsltTransformContext,
    target: *mut XmlNode,
    attr: *mut XmlAttr,
) -> *mut XmlAttr {
    let null = core::ptr::null_mut();
    if ctxt.is_null() || attr.is_null() || target.is_null() {
        return null;
    }
    // SAFETY: the contract above.
    unsafe {
        if (*target).type_ != XML_ELEMENT_NODE || (*attr).type_ != XML_ATTRIBUTE_NODE {
            return null;
        }
        if is_xslt(attr) {
            return null;
        }
        let same_ns = |other: *mut XmlAttr| match ((*attr).ns.is_null(), (*other).ns.is_null()) {
            (true, true) => true,
            (false, false) => xmlStrEqual((*(*other).ns).href, (*(*attr).ns).href) != 0,
            _ => false,
        };
        let mut copy = (*target).properties;
        while !copy.is_null() && !(xmlStrEqual((*copy).name, (*attr).name) != 0 && same_ns(copy)) {
            copy = (*copy).next;
        }
        let namespace = || {
            if (*attr).ns.is_null() {
                core::ptr::null_mut()
            } else {
                crate::fixup::get_namespace(ctxt, (*attr).parent, (*attr).ns, target)
            }
        };
        if copy.is_null() {
            copy = xmlNewNsProp(target, namespace(), (*attr).name, core::ptr::null());
            if copy.is_null() {
                return null;
            }
        } else {
            xmlFreeNodeList((*copy).children);
            (*copy).children = core::ptr::null_mut();
            (*copy).last = core::ptr::null_mut();
            if !(*copy).ns.is_null() && xmlStrEqual((*(*copy).ns).prefix, (*(*attr).ns).prefix) == 0
            {
                (*copy).ns = namespace();
            }
        }
        let text = xmlNewText(core::ptr::null());
        if !text.is_null() {
            (*copy).children = text;
            (*copy).last = text;
            (*text).parent = copy.cast();
            (*text).doc = (*copy).doc;
            let raw = raw_value(attr);
            let mut value = core::ptr::null_mut();
            if is_literal((*ctxt).style, (*attr).parent) {
                value = crate::avtex::process_value(ctxt, raw, (*attr).parent);
            }
            (*text).content = if value.is_null() {
                xmlStrdup(raw)
            } else {
                value
            };
        }
        copy
    }
}

/// Is this a literal result element? Only their attributes are value templates; those of an
/// extension element are its own affair (xslt.c:5030-5052).
///
/// # Safety
///
/// `style` is NULL or live, `element` NULL or live.
unsafe fn is_literal(style: *mut XsltStylesheet, element: *mut XmlNode) -> bool {
    // SAFETY: the contract above.
    unsafe {
        if element.is_null() || (*element).ns.is_null() || (*(*element).ns).href.is_null() {
            return true;
        }
        let uri = CStr::from_ptr((*(*element).ns).href.cast());
        let Some(engine) = crate::stylesheet::lookup_engine(style) else {
            return false;
        };
        let known = |known: &String| known.as_bytes() == uri.to_bytes();
        uri != XSL && !engine.ext_uris.iter().any(known)
    }
}

/// `xsltAttrListTemplateProcess` (templates.c:644-850): [`attribute`] for a whole list. The
/// answer is the first attribute of `target`. Attribute sets are not applied.
///
/// # Safety
///
/// As [`attribute`].
pub unsafe fn attributes(
    ctxt: *mut XsltTransformContext,
    target: *mut XmlNode,
    first: *mut XmlAttr,
) -> *mut XmlAttr {
    if ctxt.is_null() || target.is_null() || first.is_null() {
        return core::ptr::null_mut();
    }
    // SAFETY: the contract above.
    unsafe {
        if (*target).type_ != XML_ELEMENT_NODE {
            return core::ptr::null_mut();
        }
        let mut attr = first;
        while !attr.is_null() {
            attribute(ctxt, target, attr);
            attr = (*attr).next;
        }
        (*target).properties
    }
}

/// `xsltEvalStaticAttrValueTemplate` (templates.c:458-483): an attribute's value when it has
/// no `{`, kept in the stylesheet's dictionary. `found` tells whether the attribute exists.
///
/// # Safety
///
/// The pointers are NULL or live, the strings NUL-terminated.
pub unsafe fn static_value(
    style: *mut XsltStylesheet,
    inst: *mut XmlNode,
    name: *const XmlChar,
    ns: *const XmlChar,
    found: *mut c_int,
) -> *const XmlChar {
    let null = core::ptr::null();
    if style.is_null() || inst.is_null() || name.is_null() {
        return null;
    }
    // SAFETY: the contract above.
    unsafe {
        if (*inst).type_ != XML_ELEMENT_NODE {
            return null;
        }
        let value = crate::exports::xsltGetNsProp(inst.cast(), name.cast(), ns.cast());
        if !found.is_null() {
            *found = c_int::from(!value.is_null());
        }
        if value.is_null() {
            return null;
        }
        let bytes = CStr::from_ptr(value.cast()).to_bytes();
        let is_template = safexslt::attrvt::is_template(&String::from_utf8_lossy(bytes));
        let kept = if is_template {
            null
        } else {
            xmlDictLookup((*style).dict, value.cast(), -1)
        };
        crate::libxml2::xmlFree(value.cast());
        kept
    }
}

/// `xsltApplyStripSpaces` (transform.c:5652-5735): remove the blank text below `node` that
/// the stylesheet's `xsl:strip-space` names.
///
/// # Safety
///
/// Both pointers are NULL or live.
pub unsafe fn strip_spaces(ctxt: *mut XsltTransformContext, node: *mut XmlNode) {
    // SAFETY: the contract above; a removed node is a leaf, and nobody visits it again.
    unsafe {
        let mut current = node;
        while !current.is_null() {
            if (*current).type_ == XML_ELEMENT_NODE
                && crate::strip::is_stripped(ctxt, current)
                && !crate::strip::is_kept(current)
            {
                let mut child = (*current).children;
                while !child.is_null() {
                    let next = (*child).next;
                    if is_blank(child) {
                        xmlUnlinkNode(child);
                        xmlFreeNode(child);
                    }
                    child = next;
                }
            }
            if !(*current).children.is_null() && (*current).type_ != XML_ENTITY_REF_NODE {
                current = (*current).children;
                continue;
            }
            // Up to the first ancestor with something after it, but not above `node`.
            while current != node && (*current).next.is_null() {
                current = (*current).parent;
                if current.is_null() {
                    return;
                }
            }
            if current == node {
                return;
            }
            current = (*current).next;
        }
    }
}

/// Text of white space only (`IS_BLANK_NODE`, xsltutils.h:85-87).
///
/// # Safety
///
/// `node` is live.
unsafe fn is_blank(node: *mut XmlNode) -> bool {
    // SAFETY: the contract above.
    unsafe {
        if (*node).type_ != XML_TEXT_NODE {
            return false;
        }
        let text = (*node).content;
        let blank = |b: &u8| matches!(b, b' ' | b'\t' | b'\n' | b'\r');
        text.is_null() || CStr::from_ptr(text.cast()).to_bytes().iter().all(blank)
    }
}

/// The hooks a debugger installed, as addresses: handler, call begins, call ends.
static HOOKS: Mutex<[usize; 3]> = Mutex::new([0; 3]);
/// `xslDebugStatus` (xsltutils.c:2617).
static STATUS: AtomicI32 = AtomicI32::new(0);
/// `xsltDefaultTrace` (transform.c:118); -1 is all of it.
static TRACE: AtomicI32 = AtomicI32::new(-1);

fn hook(index: usize) -> Option<*mut c_void> {
    let hooks = HOOKS.lock().unwrap_or_else(|err| err.into_inner());
    Some(hooks[index] as *mut c_void).filter(|p| !p.is_null())
}

/// `xsltSetDebuggerCallbacks` (xsltutils.c:2659-2674): keep the three hooks. The run itself
/// does not call them, only the exports below do.
///
/// # Safety
///
/// `block` is NULL or points to `count` function pointers.
pub unsafe fn set_hooks(count: c_int, block: *const c_void) -> c_int {
    if block.is_null() || count != 3 {
        return -1;
    }
    // SAFETY: the contract above.
    let hooks = unsafe { *block.cast::<[usize; 3]>() };
    *HOOKS.lock().unwrap_or_else(|err| err.into_inner()) = hooks;
    0
}

/// `xslHandleDebugger` (xsltutils.c:2687-2693): call the debugger's handler, if there is one.
///
/// # Safety
///
/// The installed hook must accept the arguments.
pub unsafe fn handle(node: *mut c_void, at: *mut c_void, templ: *mut c_void, ctxt: *mut c_void) {
    type Handler = unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void, *mut c_void);
    if let Some(function) = hook(0) {
        // SAFETY: the host installed it with this signature.
        unsafe { std::mem::transmute::<*mut c_void, Handler>(function)(node, at, templ, ctxt) }
    }
}

/// `xslAddCall` (xsltutils.c:2704-2710): tell the debugger that a template begins.
///
/// # Safety
///
/// The installed hook must accept the arguments.
pub unsafe fn add_call(templ: *mut c_void, source: *mut c_void) -> c_int {
    type Add = unsafe extern "C" fn(*mut c_void, *mut c_void) -> c_int;
    hook(1).map_or(0, |function| {
        // SAFETY: the host installed it with this signature.
        unsafe { std::mem::transmute::<*mut c_void, Add>(function)(templ, source) }
    })
}

/// `xslDropCall` (xsltutils.c:2718-2723): tell the debugger that a template ended.
///
/// # Safety
///
/// The installed hook is live code.
pub unsafe fn drop_call() {
    if let Some(function) = hook(2) {
        // SAFETY: the host installed it with this signature.
        unsafe { std::mem::transmute::<*mut c_void, unsafe extern "C" fn()>(function)() }
    }
}

/// `xsltGetDebuggerStatus` (xsltutils.c:2611).
pub fn status() -> c_int {
    STATUS.load(Ordering::Relaxed)
}

/// `xsltSetDebuggerStatus` (xsltutils.c:2594).
pub fn set_status(value: c_int) {
    STATUS.store(value, Ordering::Relaxed);
}

/// `xsltDebugGetDefaultTrace` (transform.c:142).
pub fn trace() -> c_int {
    TRACE.load(Ordering::Relaxed)
}

/// `xsltDebugSetDefaultTrace` (transform.c:130).
pub fn set_trace(value: c_int) {
    TRACE.store(value, Ordering::Relaxed);
}

/// When the clock was asked first.
static STARTED: Mutex<Option<Instant>> = Mutex::new(None);
/// What `xsltCalibrateAdjust` added up.
static ADJUSTED: AtomicI64 = AtomicI64::new(0);

/// `xsltTimestamp` (xsltutils.c:1828-1935): hundred-thousandths of a second since the first
/// question, which is answered with 0.
pub fn timestamp() -> c_long {
    let mut started = STARTED.lock().unwrap_or_else(|err| err.into_inner());
    let Some(start) = *started else {
        *started = Some(Instant::now());
        return 0;
    };
    let ticks = start.elapsed().as_micros() as i64 / 10;
    (ticks - ADJUSTED.load(Ordering::Relaxed)) as c_long
}

/// `xsltCalibrateAdjust` (xsltutils.c:1946): time that the clock shall leave out.
pub fn adjust(delta: c_long) {
    ADJUSTED.fetch_add(i64::from(delta), Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hooks_are_kept_and_called() {
        unsafe extern "C" fn add(_: *mut c_void, _: *mut c_void) -> c_int {
            7
        }
        let null = core::ptr::null_mut();
        let block = [0usize, add as *const () as usize, 0];
        // SAFETY: a block of three function pointers with the right signatures.
        unsafe {
            assert_eq!(set_hooks(3, core::ptr::null()), -1);
            assert_eq!(set_hooks(2, block.as_ptr().cast()), -1);
            assert_eq!(set_hooks(3, block.as_ptr().cast()), 0);
            assert_eq!(add_call(null, null), 7);
            handle(null, null, null, null);
            drop_call();
            let empty = [0usize; 3];
            assert_eq!(set_hooks(3, empty.as_ptr().cast()), 0);
            assert_eq!(add_call(null, null), 0);
        }
    }

    #[test]
    fn the_clock_starts_at_the_first_question() {
        timestamp();
        let first = timestamp();
        assert!(first >= 0 && timestamp() >= first);
    }

    #[test]
    fn null_arguments_do_nothing() {
        let null = core::ptr::null_mut();
        // SAFETY: NULL is allowed everywhere here.
        unsafe {
            assert!(attribute(null, core::ptr::null_mut(), core::ptr::null_mut()).is_null());
            assert!(attributes(null, core::ptr::null_mut(), core::ptr::null_mut()).is_null());
            strip_spaces(null, core::ptr::null_mut());
            let name = c"a".as_ptr().cast();
            let none = core::ptr::null_mut();
            assert!(
                static_value(
                    core::ptr::null_mut(),
                    none,
                    name,
                    core::ptr::null(),
                    core::ptr::null_mut()
                )
                .is_null()
            );
        }
    }
}
