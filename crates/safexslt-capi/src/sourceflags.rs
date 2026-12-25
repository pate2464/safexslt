//! The per-node flags libxslt keeps on a source document's nodes, and their cleanup
//! (xsltutils.c:1915-2050, transform.c:5764-5798).
//!
//! libxslt squeezes four flag bits into spare upper bits of libxml2's own node
//! structures and an id string into their `psvi` member. The five functions are
//! missing from `libxslt.syms`, so Linux and Windows hide them; the real macOS
//! library has no such list and exports them. The bodies compile and are tested
//! everywhere, the C names exist on macOS only.

#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

use core::ffi::{c_int, c_uint, c_void};

use crate::libxml2::{
    XML_ATTRIBUTE_NODE, XML_CDATA_SECTION_NODE, XML_COMMENT_NODE, XML_DOCUMENT_NODE,
    XML_ELEMENT_NODE, XML_ENTITY_REF_NODE, XML_HTML_DOCUMENT_NODE, XML_PI_NODE, XML_TEXT_NODE,
    XmlAttr, XmlDoc, XmlNode,
};
use crate::libxslt::XsltTransformContext;

/// `XSLT_SOURCE_NODE_MASK` (xsltutils.h:261): every flag bit.
const SOURCE_NODE_MASK: c_int = 15;

/// The bit offset of the flags inside `xmlDoc.properties` and `xmlAttr.atype`.
const WIDE_SHIFT: u32 = 27;

/// The bit offset of the flags inside the 16-bit `xmlNode.extra`.
const EXTRA_SHIFT: u32 = 12;

/// The flags of a source node; 0 for a node type that carries none.
///
/// # Safety
///
/// `node` is a live libxml2 node (a document or attribute may be passed as one).
pub unsafe fn get(node: *mut XmlNode) -> c_int {
    // SAFETY: the caller's contract; every cast follows the node's own type tag.
    unsafe {
        match (*node).type_ {
            XML_DOCUMENT_NODE | XML_HTML_DOCUMENT_NODE => {
                (*node.cast::<XmlDoc>()).properties >> WIDE_SHIFT
            }
            // `atype` is an enum without negative values, unsigned for clang.
            XML_ATTRIBUTE_NODE => {
                ((*node.cast::<XmlAttr>()).atype as c_uint >> WIDE_SHIFT) as c_int
            }
            XML_ELEMENT_NODE
            | XML_TEXT_NODE
            | XML_CDATA_SECTION_NODE
            | XML_PI_NODE
            | XML_COMMENT_NODE => c_int::from((*node).extra >> EXTRA_SHIFT),
            _ => 0,
        }
    }
}

/// Set flags on a source node: 0 on success, -1 for a node type that carries none.
///
/// A node of the run's initial document also marks that document for cleanup.
///
/// # Safety
///
/// `ctxt` is a live transform context and `node` a live libxml2 node.
pub unsafe fn set(ctxt: *mut XsltTransformContext, node: *mut XmlNode, flags: c_int) -> c_int {
    // SAFETY: the caller's contract.
    unsafe {
        if (*node).doc.cast::<c_void>() == (*ctxt).initialContextDoc.cast::<c_void>() {
            (*ctxt).sourceDocDirty = 1;
        }
        update(node, |bits| bits | flags as c_uint)
    }
}

/// Clear flags on a source node: 0 on success, -1 for a node type that carries none.
///
/// # Safety
///
/// `node` is a live libxml2 node.
pub unsafe fn clear(node: *mut XmlNode, flags: c_int) -> c_int {
    // SAFETY: the caller's contract.
    unsafe { update(node, |bits| bits & !(flags as c_uint)) }
}

/// Rewrite a node's flag bits through `change` and leave the other bits alone.
///
/// # Safety
///
/// `node` is a live libxml2 node.
unsafe fn update(node: *mut XmlNode, change: impl Fn(c_uint) -> c_uint) -> c_int {
    let wide = |field: c_int| -> c_int {
        let field = field as c_uint;
        let low = field & ((1 << WIDE_SHIFT) - 1);
        (low | (change(field >> WIDE_SHIFT) << WIDE_SHIFT)) as c_int
    };
    // SAFETY: the caller's contract; every cast follows the node's own type tag.
    unsafe {
        match (*node).type_ {
            XML_DOCUMENT_NODE | XML_HTML_DOCUMENT_NODE => {
                let doc = node.cast::<XmlDoc>();
                (*doc).properties = wide((*doc).properties);
            }
            XML_ATTRIBUTE_NODE => {
                let attr = node.cast::<XmlAttr>();
                (*attr).atype = wide((*attr).atype);
            }
            XML_ELEMENT_NODE
            | XML_TEXT_NODE
            | XML_CDATA_SECTION_NODE
            | XML_PI_NODE
            | XML_COMMENT_NODE => {
                let extra = (*node).extra;
                let low = extra & ((1 << EXTRA_SHIFT) - 1);
                let high = change(c_uint::from(extra >> EXTRA_SHIFT)) << EXTRA_SHIFT;
                // The C stores the int back into an unsigned short: the cut is its own.
                (*node).extra = low | high as u16;
            }
            _ => return -1,
        }
    }
    0
}

/// The address of a node's `psvi` member; NULL for a node type without a usable one.
///
/// # Safety
///
/// `node` is a live libxml2 node.
pub unsafe fn psvi_ptr(node: *mut XmlNode) -> *mut *mut c_void {
    // SAFETY: the caller's contract; every cast follows the node's own type tag.
    unsafe {
        match (*node).type_ {
            XML_DOCUMENT_NODE | XML_HTML_DOCUMENT_NODE => &raw mut (*node.cast::<XmlDoc>()).psvi,
            XML_ATTRIBUTE_NODE => &raw mut (*node.cast::<XmlAttr>()).psvi,
            XML_ELEMENT_NODE
            | XML_TEXT_NODE
            | XML_CDATA_SECTION_NODE
            | XML_PI_NODE
            | XML_COMMENT_NODE => &raw mut (*node).psvi,
            _ => core::ptr::null_mut(),
        }
    }
}

/// Reset the flags and the `psvi` member of every node of a document.
///
/// # Safety
///
/// `doc` is a live, well-linked libxml2 document.
pub unsafe fn cleanup_doc(doc: *mut XmlDoc) {
    let top = doc.cast::<XmlNode>();
    let mut cur = top;
    // SAFETY: the caller's contract; the walk is the C's own pre-order walk and
    // only follows links of the live tree.
    unsafe {
        loop {
            clear(cur, SOURCE_NODE_MASK);
            let psvi = psvi_ptr(cur);
            if !psvi.is_null() {
                *psvi = core::ptr::null_mut();
            }
            if (*cur).type_ == XML_ELEMENT_NODE {
                let mut attr = (*cur).properties;
                while !attr.is_null() {
                    clear(attr.cast::<XmlNode>(), SOURCE_NODE_MASK);
                    (*attr).psvi = core::ptr::null_mut();
                    attr = (*attr).next;
                }
            }
            // An entity reference's child is the declaration, which the DTD owns.
            if !(*cur).children.is_null() && (*cur).type_ != XML_ENTITY_REF_NODE {
                cur = (*cur).children;
                continue;
            }
            if cur == top {
                return;
            }
            while (*cur).next.is_null() {
                cur = (*cur).parent;
                if cur == top {
                    return;
                }
            }
            cur = (*cur).next;
        }
    }
}

/// The C names, which only the macOS library exports.
#[cfg(target_os = "macos")]
#[allow(non_snake_case)]
mod names {
    use super::*;

    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn xsltGetSourceNodeFlags(node: *mut XmlNode) -> c_int {
        // SAFETY: the host passes a live node, as the C requires.
        ffi_guard!("xsltGetSourceNodeFlags", unsafe { get(node) })
    }

    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn xsltSetSourceNodeFlags(
        ctxt: *mut XsltTransformContext,
        node: *mut XmlNode,
        flags: c_int,
    ) -> c_int {
        // SAFETY: the host passes a live context and node, as the C requires.
        ffi_guard!("xsltSetSourceNodeFlags", unsafe { set(ctxt, node, flags) })
    }

    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn xsltClearSourceNodeFlags(node: *mut XmlNode, flags: c_int) -> c_int {
        // SAFETY: the host passes a live node, as the C requires.
        ffi_guard!("xsltClearSourceNodeFlags", unsafe { clear(node, flags) })
    }

    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn xsltGetPSVIPtr(cur: *mut XmlNode) -> *mut *mut c_void {
        // SAFETY: the host passes a live node, as the C requires.
        ffi_guard!("xsltGetPSVIPtr", unsafe { psvi_ptr(cur) })
    }

    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn xsltCleanupSourceDoc(doc: *mut XmlDoc) {
        // SAFETY: the host passes a live document, as the C requires.
        ffi_guard!("xsltCleanupSourceDoc", unsafe { cleanup_doc(doc) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(type_: c_int) -> XmlNode {
        // SAFETY: every field is an integer or a pointer, so zero is a valid value.
        let mut n: XmlNode = unsafe { core::mem::zeroed() };
        n.type_ = type_;
        n
    }

    fn attr() -> XmlAttr {
        // SAFETY: as above.
        let mut a: XmlAttr = unsafe { core::mem::zeroed() };
        a.type_ = XML_ATTRIBUTE_NODE;
        a
    }

    fn doc() -> XmlDoc {
        // SAFETY: as above.
        let mut d: XmlDoc = unsafe { core::mem::zeroed() };
        d.type_ = XML_DOCUMENT_NODE;
        d
    }

    #[test]
    fn flags_live_above_the_bits_libxml2_uses() {
        let _alone = crate::apply::tests::lock();
        let mut n = node(XML_ELEMENT_NODE);
        n.extra = 0x0abc;
        let mut a = attr();
        a.atype = 2; // XML_ATTRIBUTE_ID
        let mut d = doc();
        d.properties = 0x41;
        // SAFETY: the nodes and the context live on this frame.
        unsafe {
            let mut ctxt: XsltTransformContext = core::mem::zeroed();
            ctxt.initialContextDoc = (&raw mut d).cast();
            for p in [&raw mut n, (&raw mut a).cast(), (&raw mut d).cast()] {
                assert_eq!(get(p), 0);
                assert_eq!(set(&mut ctxt, p, 1), 0);
                assert_eq!(set(&mut ctxt, p, 2), 0);
                assert_eq!(get(p), 3);
                assert_eq!(clear(p, 1), 0);
                assert_eq!(get(p), 2);
            }
            // None of the three belongs to the initial document (`doc` is NULL).
            assert_eq!(ctxt.sourceDocDirty, 0);
            n.doc = &raw mut d;
            set(&mut ctxt, &mut n, 1);
            assert_eq!(ctxt.sourceDocDirty, 1);
        }
        assert_eq!(n.extra & 0x0fff, 0x0abc);
        assert_eq!(a.atype & 0x07ff_ffff, 2);
        assert_eq!(d.properties & 0x07ff_ffff, 0x41);
    }

    #[test]
    fn node_types_without_flags_answer_the_error_values() {
        let _alone = crate::apply::tests::lock();
        let mut n = node(XML_ENTITY_REF_NODE);
        // SAFETY: the node lives on this frame.
        unsafe {
            let mut ctxt: XsltTransformContext = core::mem::zeroed();
            assert_eq!(get(&mut n), 0);
            assert_eq!(set(&mut ctxt, &mut n, 1), -1);
            assert_eq!(clear(&mut n, 1), -1);
            assert!(psvi_ptr(&mut n).is_null());
        }
    }

    #[test]
    fn cleanup_resets_every_node_but_not_an_entity_declaration() {
        let _alone = crate::apply::tests::lock();
        // doc -> root(@a) -> [entity reference -> declaration, text]
        let mark = core::ptr::dangling_mut::<c_void>();
        let (mut d, mut root, mut a) = (doc(), node(XML_ELEMENT_NODE), attr());
        let mut declaration = node(XML_ELEMENT_NODE);
        let mut text = node(XML_TEXT_NODE);
        let mut reference = XmlNode {
            parent: &raw mut root,
            children: &raw mut declaration,
            next: &raw mut text,
            ..node(XML_ENTITY_REF_NODE)
        };
        d.children = &raw mut root;
        root.parent = (&raw mut d).cast();
        root.properties = &raw mut a;
        root.children = &raw mut reference;
        text.parent = &raw mut root;
        d.psvi = mark;
        a.psvi = mark;
        a.atype = 2 << 27;
        for n in [&mut root, &mut declaration, &mut text] {
            n.psvi = mark;
            n.extra = 3 << 12;
        }
        // SAFETY: the tree is well linked and lives on this frame.
        unsafe { cleanup_doc(&mut d) };
        assert!(d.psvi.is_null() && a.psvi.is_null() && a.atype == 0);
        assert!(root.psvi.is_null() && root.extra == 0);
        assert!(text.psvi.is_null() && text.extra == 0);
        assert_eq!((declaration.psvi, declaration.extra), (mark, 3 << 12));
    }
}
