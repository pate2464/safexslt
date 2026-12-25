//! The small helpers language bindings call directly — the PURE
//! xsltutils.c reads that need no engine reach: `xsltGetNsProp`
//! (xsltutils.c:166-236), `xsltGetUTF8Char`/`Z` (:251-366), `xsltSplitQName`
//! (:804-817) and `xsltGetQNameURI` (:837-896). utils.c pins them:
//! `nsprop 2`, `none (null)`, `qname urn:p loc`, `split p loc`, `split (null)
//! loc`, `utf8 233 len 2`.
//!
//! The host owns every tree that crosses the boundary: libxml2's own
//! allocator builds it and these reads only WALK it through the mirrors
//! ([`crate::libxml2`]), so no arena reach is involved. The four results the
//! host frees are libxml2 memory: `xsltGetNsProp` returns an
//! `xmlNodeListGetString`/`xmlStrdup` copy, `xsltGetQNameURI` re-`xmlStrdup`s
//! `*name` and frees the old one, and `xsltSplitQName` answers a dict-owned
//! pointer the host must NOT free (the dict owns it until `xmlDictFree`).
//!
//! The engine-side utils (`xsltEvalGlobalVariables`, `xsltEvalXPathString`,
//! `xsltEvalXPathPredicate`, `xsltVariableLookup`) and the two-block leak stay
//! with the engine — they ride the engine's own
//! XPath/variable roads, not these pure reads. `xsltDocumentSortFunction` is the ONE exception: it
//! only reorders a host node set through
//! [`document_sort_function`]/[`cmp_nodes`], so it lands here beside the reads.

use core::ffi::{c_int, c_void};

use crate::libxml2::{
    XML_ATTRIBUTE_NODE, XML_ELEMENT_NODE, XML_NAMESPACE_DECL, XmlAttr, XmlChar, XmlNode,
    XmlNodeSet, xmlDictLookup, xmlFree, xmlGetDtdAttrDesc, xmlGetProp, xmlNodeListGetString,
    xmlSearchNs, xmlStrEqual, xmlStrdup, xmlStrndup,
};
use crate::libxslt::XsltStylesheet;

/// libxml2's `XML_XML_NAMESPACE` (tree.h:145-146) — the pointer `xsltGetQNameURI`
/// answers for an `xml:`-prefixed QName. libxslt returns its own static; the
/// BYTES are what a host compares against, so an ours-with-the-same-bytes static
/// is faithful for every reading caller.
static XML_XML_NAMESPACE: &[u8] = b"http://www.w3.org/XML/1998/namespace\0";

/// `xsltGetUTF8Char` (xsltutils.c:251-306) — read one UTF-8 code point from a
/// length-bounded buffer. Returns the value or -1, and writes the bytes used into
/// `*len` (0 on the error arms). The `*len` guards are the C's own (:258-276).
///
/// # Safety
///
/// `utf` is NULL or points at readable bytes; `len` is NULL or a live `int` the
/// caller owns. When `utf` is readable, every byte read below is bounded by the
/// `*len` check that precedes it (the C trusts the same bound).
pub unsafe fn get_utf8_char(utf: *const XmlChar, len: *mut c_int) -> c_int {
    if utf.is_null() || len.is_null() {
        if !len.is_null() {
            // SAFETY: the `len.is_null()` guard above proves `len` is live.
            unsafe { *len = 0 };
        }
        return -1;
    }
    // SAFETY: `len` is live per the guard above.
    let n = unsafe { *len };
    if n < 1 {
        // SAFETY: `len` is live.
        unsafe { *len = 0 };
        return -1;
    }
    // SAFETY: `utf` is readable and `n >= 1`, so `utf[0]` is in bounds.
    let c = unsafe { *utf } as u32;
    if c & 0x80 != 0 {
        if n < 2 {
            // SAFETY: `len` is live.
            unsafe { *len = 0 };
            return -1;
        }
        // SAFETY: `n >= 2`, so `utf[1]` is in bounds.
        let u1 = unsafe { *utf.add(1) } as u32;
        if (u1 & 0xc0) != 0x80 {
            // SAFETY: `len` is live.
            unsafe { *len = 0 };
            return -1;
        }
        if (c & 0xe0) == 0xe0 {
            if n < 3 {
                // SAFETY: `len` is live.
                unsafe { *len = 0 };
                return -1;
            }
            // SAFETY: `n >= 3`, so `utf[2]` is in bounds.
            let u2 = unsafe { *utf.add(2) } as u32;
            if (u2 & 0xc0) != 0x80 {
                // SAFETY: `len` is live.
                unsafe { *len = 0 };
                return -1;
            }
            if (c & 0xf0) == 0xf0 {
                if n < 4 {
                    // SAFETY: `len` is live.
                    unsafe { *len = 0 };
                    return -1;
                }
                // SAFETY: `n >= 4`, so `utf[3]` is in bounds.
                let u3 = unsafe { *utf.add(3) } as u32;
                if (c & 0xf8) != 0xf0 || (u3 & 0xc0) != 0x80 {
                    // SAFETY: `len` is live.
                    unsafe { *len = 0 };
                    return -1;
                }
                // SAFETY: `len` is live.
                unsafe { *len = 4 };
                let mut v = (c & 0x7) << 18;
                v |= (u1 & 0x3f) << 12;
                v |= (u2 & 0x3f) << 6;
                v |= u3 & 0x3f;
                return v as c_int;
            }
            // SAFETY: `len` is live.
            unsafe { *len = 3 };
            let mut v = (c & 0xf) << 12;
            v |= (u1 & 0x3f) << 6;
            v |= u2 & 0x3f;
            return v as c_int;
        }
        // SAFETY: `len` is live.
        unsafe { *len = 2 };
        let mut v = (c & 0x1f) << 6;
        v |= u1 & 0x3f;
        return v as c_int;
    }
    // SAFETY: `len` is live.
    unsafe { *len = 1 };
    c as c_int
}

/// `xsltGetUTF8CharZ` (xsltutils.c:319-366) — the NUL-terminated twin. The C reads
/// the continuation bytes off the string itself (no `*len` bound on the INPUT),
/// so the byte values alone decide how many are read; a malformed string is the
/// caller's contract breach, exactly as in C.
///
/// # Safety
///
/// `utf` is NULL or a NUL-terminated readable string; `len` is NULL or a live
/// `int` the caller owns.
pub unsafe fn get_utf8_char_z(utf: *const XmlChar, len: *mut c_int) -> c_int {
    if utf.is_null() || len.is_null() {
        if !len.is_null() {
            // SAFETY: the `len.is_null()` guard above proves `len` is live.
            unsafe { *len = 0 };
        }
        return -1;
    }
    // SAFETY: `utf` is a NUL-terminated readable string, so `utf[0]` is in bounds.
    let c = unsafe { *utf } as u32;
    if c & 0x80 != 0 {
        // SAFETY: a high first byte means the string carries at least one
        // continuation byte (the C reads it unconditionally).
        let u1 = unsafe { *utf.add(1) } as u32;
        if (u1 & 0xc0) != 0x80 {
            // SAFETY: `len` is live.
            unsafe { *len = 0 };
            return -1;
        }
        if (c & 0xe0) == 0xe0 {
            // SAFETY: a 3-byte lead means the next byte is in the string.
            let u2 = unsafe { *utf.add(2) } as u32;
            if (u2 & 0xc0) != 0x80 {
                // SAFETY: `len` is live.
                unsafe { *len = 0 };
                return -1;
            }
            if (c & 0xf0) == 0xf0 {
                // SAFETY: a 4-byte lead means the next byte is in the string.
                let u3 = unsafe { *utf.add(3) } as u32;
                if (c & 0xf8) != 0xf0 || (u3 & 0xc0) != 0x80 {
                    // SAFETY: `len` is live.
                    unsafe { *len = 0 };
                    return -1;
                }
                // SAFETY: `len` is live.
                unsafe { *len = 4 };
                let mut v = (c & 0x7) << 18;
                v |= (u1 & 0x3f) << 12;
                v |= (u2 & 0x3f) << 6;
                v |= u3 & 0x3f;
                return v as c_int;
            }
            // SAFETY: `len` is live.
            unsafe { *len = 3 };
            let mut v = (c & 0xf) << 12;
            v |= (u1 & 0x3f) << 6;
            v |= u2 & 0x3f;
            return v as c_int;
        }
        // SAFETY: `len` is live.
        unsafe { *len = 2 };
        let mut v = (c & 0x1f) << 6;
        v |= u1 & 0x3f;
        return v as c_int;
    }
    // SAFETY: `len` is live.
    unsafe { *len = 1 };
    c as c_int
}

/// `xsltSplitQName` (xsltutils.c:804-817) — split a QName into prefix + local name,
/// interning BOTH through `dict`. The result and `*prefix` are dict-owned pointers
/// the host must NOT free. A leading `:` or a name with no `:` answers the whole
/// name with `*prefix` NULL (:810-813).
///
/// # Safety
///
/// `dict` is NULL or a live dict; `name` is NULL or a NUL-terminated readable
/// string; `prefix` is a live `const xmlChar **` slot the caller owns (the C writes
/// `*prefix` unconditionally at :808 — a NULL `prefix` would fault in C, so a NULL
/// here is answered NULL as the safe divergence no reachable caller hits).
pub unsafe fn split_q_name(
    dict: *mut c_void,
    name: *const XmlChar,
    prefix: *mut *const XmlChar,
) -> *const XmlChar {
    if prefix.is_null() {
        return core::ptr::null();
    }
    // SAFETY: `prefix` is live per the guard above (xsltutils.c:808).
    unsafe { *prefix = core::ptr::null() };
    if name.is_null() || dict.is_null() {
        return core::ptr::null();
    }
    // SAFETY: `name` is NUL-terminated readable; the walk stops at NUL or ':'.
    if unsafe { *name } == b':' {
        return unsafe { xmlDictLookup(dict, name, -1) };
    }
    let mut len = 0usize;
    loop {
        // SAFETY: `name` is readable; the walk consumes one byte per iteration.
        let ch = unsafe { *name.add(len) };
        if ch == 0 || ch == b':' {
            break;
        }
        len += 1;
    }
    if unsafe { *name.add(len) } == 0 {
        return unsafe { xmlDictLookup(dict, name, -1) };
    }
    // SAFETY: `name` is readable up to `len`; the dict interns the bytes.
    unsafe { *prefix = xmlDictLookup(dict, name, len as c_int) };
    // SAFETY: `name[len] == ':'`, so `&name[len + 1]` is the NUL-terminated local
    // name; the dict interns it.
    unsafe { xmlDictLookup(dict, name.add(len + 1), -1) }
}

/// `xsltGetNsProp` (xsltutils.c:166-236) — the namespace-aware attribute read.
/// `nameSpace` NULL delegates to `xmlGetProp` (:174-175); otherwise the two-branch
/// URI match over the element's properties (:192-210), then the DTD-declaration
/// fallback (:216-234). The answer is libxml2 memory the host frees with `xmlFree`.
///
/// # Safety
///
/// `node` is NULL or a live libxml2 node the caller owns; `name`/`nameSpace` are
/// NULL or NUL-terminated readable strings. The properties/ns/doc fields read
/// below belong to a live tree.
pub unsafe fn get_ns_prop(
    node: *mut XmlNode,
    name: *const XmlChar,
    name_space: *const XmlChar,
) -> *mut XmlChar {
    if node.is_null() {
        return core::ptr::null_mut();
    }
    if name_space.is_null() {
        // SAFETY: `node` is live; `xmlGetProp` walks its properties.
        return unsafe { xmlGetProp(node, name) };
    }
    // SAFETY: `node` is live; `type_`/`properties`/`ns`/`doc` are live fields.
    let n = unsafe { &*node };
    if n.type_ == XML_NAMESPACE_DECL {
        return core::ptr::null_mut();
    }
    let mut prop: *mut XmlAttr = if n.type_ == XML_ELEMENT_NODE {
        n.properties
    } else {
        core::ptr::null_mut()
    };
    while !prop.is_null() {
        // SAFETY: `prop` is a live attribute of the live tree.
        let p = unsafe { &*prop };
        // SAFETY: `p.name`/`name`/`p.ns`/`node->ns` are readable strings/pointers.
        let name_match = unsafe { xmlStrEqual(p.name, name) } != 0;
        let ns_match = ((p.ns.is_null())
            && (!n.ns.is_null())
            // SAFETY: `n.ns` is live when non-NULL.
            && (unsafe { xmlStrEqual((*n.ns).href, name_space) } != 0))
            || ((!p.ns.is_null())
                // SAFETY: `p.ns` is live when non-NULL.
                && (unsafe { xmlStrEqual((*p.ns).href, name_space) } != 0));
        if name_match && ns_match {
            // SAFETY: `n.doc`/`p.children` are live; the list read allocates libxml2
            // memory the host frees.
            let ret = unsafe { xmlNodeListGetString(n.doc, p.children, 1) };
            if ret.is_null() {
                // SAFETY: `xmlStrdup` allocates libxml2 memory the host frees.
                return unsafe { xmlStrdup(c"".as_ptr().cast::<XmlChar>()) };
            }
            return ret;
        }
        prop = p.next;
    }
    // xsltutils.c:216-234 — the DTD-declaration fallback (intSubset only).
    let doc = n.doc;
    if doc.is_null() {
        return core::ptr::null_mut();
    }
    // SAFETY: `doc` is live; `intSubset`/`extSubset` are live fields.
    let d = unsafe { &*doc };
    if d.intSubset.is_null() {
        return core::ptr::null_mut();
    }
    // SAFETY: the DTD lookups read the live intSubset/extSubset tables.
    let mut attr_decl = unsafe { xmlGetDtdAttrDesc(d.intSubset, n.name, name) };
    if attr_decl.is_null() && !d.extSubset.is_null() {
        // SAFETY: `d.extSubset` is live when non-NULL.
        attr_decl = unsafe { xmlGetDtdAttrDesc(d.extSubset, n.name, name) };
    }
    // SAFETY: the `is_null()` guard short-circuits, so the deref only runs when
    // `attr_decl` is live; `prefix` is a live field of the live declaration.
    if attr_decl.is_null() || unsafe { (*attr_decl).prefix.is_null() } {
        return core::ptr::null_mut();
    }
    // SAFETY: `attr_decl->prefix` is a readable string; `xmlSearchNs` walks the tree.
    let ns = unsafe { xmlSearchNs(doc, node, (*attr_decl).prefix) };
    if !ns.is_null() && unsafe { xmlStrEqual((*ns).href, name_space) } != 0 {
        // SAFETY: `defaultValue` is a readable string; `xmlStrdup` allocates memory
        // the host frees.
        return unsafe { xmlStrdup((*attr_decl).defaultValue.cast::<XmlChar>()) };
    }
    core::ptr::null_mut()
}

/// `xsltGetQNameURI` (xsltutils.c:837-896) — resolve a QName's prefix to its URI,
/// replacing `*name` with the local name (the old value freed). Answers the URI, or
/// NULL when the name is unprefixed/empty or the prefix is unbound. The `xml:` prefix
/// is magical (:874-881) and answers [`XML_XML_NAMESPACE`].
///
/// # Safety
///
/// `node` is NULL or a live libxml2 node; `name` is a live `xmlChar **` slot holding
/// a heap QName the caller owns (the function frees it and stores a fresh copy). The
/// `xsltGenericError` rows the C prints on the no-element/no-prefix arms are the error road's job —
/// the SIDE EFFECTS (free, `*name = NULL`) still land here.
pub unsafe fn get_q_name_uri(node: *mut XmlNode, name: *mut *mut XmlChar) -> *const XmlChar {
    if name.is_null() {
        return core::ptr::null();
    }
    // SAFETY: `name` is live; `*name` is the caller's heap QName or NULL.
    let qname = unsafe { *name };
    if qname.is_null() || unsafe { *qname } == 0 {
        return core::ptr::null();
    }
    if node.is_null() {
        // xsltutils.c:848-855 — no element: free the QName, NULL the slot.
        // SAFETY: `qname` is the caller's heap block; `xmlFree` releases it.
        unsafe { xmlFree(qname.cast::<c_void>()) };
        // SAFETY: `name` is live.
        unsafe { *name = core::ptr::null_mut() };
        return core::ptr::null();
    }
    // SAFETY: `qname` is a readable NUL-terminated string.
    if unsafe { *qname } == b':' {
        return core::ptr::null();
    }
    let mut len = 0usize;
    loop {
        // SAFETY: `qname` is readable; the walk consumes one byte per iteration.
        let ch = unsafe { *qname.add(len) };
        if ch == 0 || ch == b':' {
            break;
        }
        len += 1;
    }
    if unsafe { *qname.add(len) } == 0 {
        return core::ptr::null();
    }
    // xsltutils.c:874-881 — the magical `xml:` prefix. `len == 3` with "xml" means
    // `qname[3] == ':'` (the walk stopped there), so the local name starts at 4.
    if len == 3
        && unsafe { *qname } == b'x'
        && unsafe { *qname.add(1) } == b'm'
        && unsafe { *qname.add(2) } == b'l'
    {
        if unsafe { *qname.add(4) } == 0 {
            return core::ptr::null();
        }
        // SAFETY: `&qname[4]` is the readable local name; `xmlStrdup` allocates memory
        // the host frees; the old `qname` is the caller's heap block.
        unsafe { *name = xmlStrdup(qname.add(4)) };
        // SAFETY: `qname` is the caller's heap block.
        unsafe { xmlFree(qname.cast::<c_void>()) };
        return XML_XML_NAMESPACE.as_ptr().cast::<XmlChar>();
    }
    // xsltutils.c:883 — cut the prefix in place (the ':' becomes the NUL).
    // SAFETY: `qname[len] == ':'`; writing 0 there is the C's own in-place cut.
    unsafe { *qname.add(len) = 0 };
    // SAFETY: `(*node).doc` is live; `qname` is now the NUL-terminated prefix;
    // `xmlSearchNs` walks the live tree.
    let ns = unsafe { xmlSearchNs((*node).doc, node, qname) };
    if ns.is_null() {
        // xsltutils.c:885-892 — unbound prefix: NULL the slot, free the QName.
        // SAFETY: `name` is live; `qname` is the caller's heap block.
        unsafe { *name = core::ptr::null_mut() };
        // SAFETY: `qname` is the caller's heap block.
        unsafe { xmlFree(qname.cast::<c_void>()) };
        return core::ptr::null();
    }
    // SAFETY: `&qname[len + 1]` is the readable local name; `xmlStrdup` allocates
    // memory the host frees; the old `qname` is the caller's heap block.
    unsafe { *name = xmlStrdup(qname.add(len + 1)) };
    // SAFETY: `qname` is the caller's heap block.
    unsafe { xmlFree(qname.cast::<c_void>()) };
    // SAFETY: `ns` is live; `href` is its readable URI (the C returns it verbatim).
    unsafe { (*ns).href }
}

/// `xsltIsBlank` (xslt.c:259-267): 1 for NULL and for a text of blanks only.
///
/// # Safety
///
/// `str` is NULL or a NUL-terminated string.
pub unsafe fn is_blank(str: *const XmlChar) -> c_int {
    if str.is_null() {
        return 1;
    }
    // SAFETY: the contract above.
    let text = unsafe { core::ffi::CStr::from_ptr(str.cast()) };
    let blank = |b: &u8| matches!(b, b' ' | b'\t' | b'\n' | b'\r');
    c_int::from(text.to_bytes().iter().all(blank))
}

/// `xsltGetCNsProp` (xsltutils.c:76-145): [`get_ns_prop`] with the answer in the
/// stylesheet's dictionary, except without a namespace, when the caller frees it.
///
/// # Safety
///
/// The pointers are NULL or live, the strings NUL-terminated.
pub unsafe fn get_c_ns_prop(
    style: *mut XsltStylesheet,
    node: *mut XmlNode,
    name: *const XmlChar,
    name_space: *const XmlChar,
) -> *const XmlChar {
    // SAFETY: the contract above; `value` is ours until it is freed.
    unsafe {
        if node.is_null() || style.is_null() || (*style).dict.is_null() {
            return core::ptr::null();
        }
        let value = get_ns_prop(node, name, name_space);
        if value.is_null() || name_space.is_null() {
            return value;
        }
        let kept = xmlDictLookup((*style).dict, value, -1);
        xmlFree(value.cast::<c_void>());
        kept
    }
}

/// `xsltGetQNameURI2` (xsltutils.c:911-970): [`get_q_name_uri`] for a name in the
/// stylesheet's dictionary. An unbound prefix is reported and counted as an error.
///
/// # Safety
///
/// `style` and `node` are NULL or live; `name` is NULL or a slot with NULL or a
/// NUL-terminated string.
pub unsafe fn get_q_name_uri2(
    style: *mut XsltStylesheet,
    node: *mut XmlNode,
    name: *mut *const XmlChar,
) -> *const XmlChar {
    // SAFETY: the contract above.
    unsafe {
        if name.is_null() || (*name).is_null() || **name == 0 {
            return core::ptr::null();
        }
        let qname = *name;
        let text = core::ffi::CStr::from_ptr(qname.cast()).to_bytes();
        if node.is_null() {
            crate::errhook::raise_libxslt_text(
                &[&b"QName: no element for namespace lookup "[..], text, b"\n"].concat(),
            );
            *name = core::ptr::null();
            return core::ptr::null();
        }
        let Some(colon) = text.iter().position(|&b| b == b':') else {
            return core::ptr::null();
        };
        // The real function reads the dictionary of a NULL stylesheet and crashes.
        let keep = |local: *const XmlChar| {
            if style.is_null() {
                local
            } else {
                xmlDictLookup((*style).dict, local, -1)
            }
        };
        if text.starts_with(b"xml:") {
            if text.len() == 4 {
                return core::ptr::null();
            }
            *name = keep(qname.add(4));
            return XML_XML_NAMESPACE.as_ptr();
        }
        let prefix = xmlStrndup(qname, c_int::try_from(colon).unwrap_or(c_int::MAX));
        let ns = xmlSearchNs((*node).doc, node, prefix);
        xmlFree(prefix.cast::<c_void>());
        if !ns.is_null() {
            *name = keep(qname.add(colon + 1));
            return (*ns).href;
        }
        let prefix = &text[..colon];
        if style.is_null() {
            crate::errhook::raise_libxslt_text(
                &[text, b" : no namespace bound to prefix ", prefix, b"\n"].concat(),
            );
        } else {
            crate::errhook::transform_error(
                core::ptr::null_mut(),
                style,
                node,
                &[&b"No namespace bound to prefix '"[..], prefix, b"'.\n"].concat(),
            );
            (*style).errors += 1;
        }
        *name = core::ptr::null();
        core::ptr::null()
    }
}

/// `xmlXPathCmpNodes` (libxml2 2.11.9 xpath.c:2410-2544) — the document-order
/// comparison [`document_sort_function`] sorts with. The contract is the C's own
/// doc comment (:2406-2407): `-2` on error (a NULL, or two nodes with no common
/// root), `0` for the same node, **`1` when the FIRST comes EARLIER** in document
/// order, `-1` when it comes later. Every arm below reads that way — the sibling
/// test `node1 == node2->prev → 1` (:2454-2455), the ancestor walk that returns 1
/// when `node1` is a parent on the way up from `node2` (:2480-2484), and the final
/// "is `node2` in `node1`'s next chain → 1" (:2540-2542).
///
/// Ported VERBATIM — we are a drop-in replacement, so whatever libxml2 answers for
/// a pair is what we answer.
///
/// The TWO `XML_NODE_SORT_VALUE` speedups (:2459-2475 and :2522-2538) are SKIPPED:
/// they read `node->extra`, which libxslt itself writes for its source-node
/// bookkeeping (xsltutils.c:1921-1946), and the generic path below settles every
/// pair the speedup would with the same answer.
///
/// # Safety
///
/// `a`/`b` are NULL or live libxml2 nodes the caller owns for the whole call.
/// Every read below is a field of a node the caller handed us, exactly the reads
/// the C makes; the walks stop at a NULL `parent`/`next`/`prev` the way it does.
fn cmp_nodes(a: *mut XmlNode, b: *mut XmlNode) -> c_int {
    // SAFETY: covered by the contract above; nothing is read before the guards.
    unsafe {
        // xpath.c:2416-2417 — a NULL answers the error code.
        if a.is_null() || b.is_null() {
            return -2;
        }
        // xpath.c:2421-2422 — the trivial case.
        if a == b {
            return 0;
        }
        let mut attr1 = 0;
        let mut attr2 = 0;
        let mut attr_node1: *mut XmlAttr = core::ptr::null_mut();
        let mut attr_node2: *mut XmlAttr = core::ptr::null_mut();
        let mut n1 = a;
        let mut n2 = b;
        // xpath.c:2423-2432 — an attribute compares through its ELEMENT; the
        // attribute itself is kept for the same-parent arm below. `_xmlAttr` and
        // `_xmlNode` agree on `type`/`parent`/`prev`/`next` (they diverge only at
        // offset 80), so the cast reads the right fields.
        if (*n1).type_ == XML_ATTRIBUTE_NODE {
            attr1 = 1;
            attr_node1 = n1.cast::<XmlAttr>();
            n1 = (*n1).parent;
        }
        if (*n2).type_ == XML_ATTRIBUTE_NODE {
            attr2 = 1;
            attr_node2 = n2.cast::<XmlAttr>();
            n2 = (*n2).parent;
        }
        // xpath.c:2433-2450 — the same node (or the same element) arm.
        if n1 == n2 {
            if attr1 == attr2 {
                if attr1 != 0 {
                    // "not required, but we keep attributes in order" (:2435).
                    let mut cur = (*attr_node2).prev.cast::<XmlNode>();
                    while !cur.is_null() {
                        if cur == attr_node1.cast::<XmlNode>() {
                            return 1;
                        }
                        cur = (*cur).prev;
                    }
                    return -1;
                }
                return 0;
            }
            if attr2 == 1 {
                return 1;
            }
            return -1;
        }
        // xpath.c:2451-2453 — a namespace declaration answers 1.
        if (*n1).type_ == XML_NAMESPACE_DECL || (*n2).type_ == XML_NAMESPACE_DECL {
            return 1;
        }
        // xpath.c:2454-2457 — the two sibling shortcuts.
        if n1 == (*n2).prev {
            return 1;
        }
        if n1 == (*n2).next {
            return -1;
        }
        // xpath.c:2477-2490 — the depth to the root; `root` ends up as node2's
        // top-most ancestor and `cur` as node1's.
        let mut depth2 = 0;
        let mut cur = n2;
        loop {
            let parent = (*cur).parent;
            if parent.is_null() {
                break;
            }
            if parent == n1 {
                // node1 is node2's parent → node1 comes first.
                return 1;
            }
            depth2 += 1;
            cur = parent;
        }
        let root = cur;
        let mut depth1 = 0;
        cur = n1;
        loop {
            let parent = (*cur).parent;
            if parent.is_null() {
                break;
            }
            if parent == n2 {
                return -1;
            }
            depth1 += 1;
            cur = parent;
        }
        // xpath.c:2491-2496 — distinct documents (or distinct entities).
        if root != cur {
            return -2;
        }
        // xpath.c:2497-2514 — climb to the nearest common ancestor. The C's loop
        // condition dereferences both nodes; the guard below keeps that read from
        // running on a NULL after the depth lowering (the C's own :2512-2513).
        while depth1 > depth2 {
            depth1 -= 1;
            n1 = (*n1).parent;
        }
        while depth2 > depth1 {
            depth2 -= 1;
            n2 = (*n2).parent;
        }
        loop {
            let p1 = (*n1).parent;
            let p2 = (*n2).parent;
            if p1 == p2 {
                break;
            }
            n1 = p1;
            n2 = p2;
            if n1.is_null() || n2.is_null() {
                return -2;
            }
        }
        // xpath.c:2515-2521 — the sibling tests at the common parent.
        if n1 == (*n2).prev {
            return 1;
        }
        if n1 == (*n2).next {
            return -1;
        }
        // xpath.c:2540-2543 — walk node1's next chain looking for node2.
        let mut cur = (*n1).next;
        while !cur.is_null() {
            if cur == n2 {
                return 1;
            }
            cur = (*cur).next;
        }
        -1
    }
}

/// `xsltDocumentSortFunction` (xsltutils.c:987-1008) — reorder the host's node
/// set into document order, IN PLACE. The C's own loop (:998-1007): for every
/// `i`, scan every `j > i` and swap whenever `j` comes BEFORE `i`; a NULL list or
/// fewer than two nodes is a no-op (:992-996).
///
/// The comparison is [`cmp_nodes`], the very function libxslt calls at :1000 —
/// libxml2's own node-order road, so the answer is libxslt's by construction.
///
/// # Safety
///
/// `list` is NULL or a live `_xmlNodeSet` the caller owns for the whole call, with
/// `nodeNr` entries in `nodeTab`. Only `nodeNr` and the array are touched; the
/// nodes themselves are only READ through [`cmp_nodes`].
pub unsafe fn document_sort_function(list: *mut XmlNodeSet) {
    // SAFETY: `list` is NULL or live per the contract; the NULL guard precedes
    // every read below.
    unsafe {
        if list.is_null() {
            // xsltutils.c:992-993.
            return;
        }
        let len = (*list).nodeNr;
        if len <= 1 {
            // xsltutils.c:994-996.
            return;
        }
        // `len >= 2` here, so the cast to usize is exact; the C's own bounds are
        // `i < len - 1` and `j < len` (:998-999).
        let n = len as usize;
        let mut i = 0;
        while i + 1 < n {
            let mut j = i + 1;
            while j < n {
                // SAFETY: `nodeTab` holds `nodeNr` entries and `i`/`j` stay below it.
                let a = *(*list).nodeTab.add(i);
                let b = *(*list).nodeTab.add(j);
                if cmp_nodes(a, b) == -1 {
                    *(*list).nodeTab.add(i) = b;
                    *(*list).nodeTab.add(j) = a;
                }
                j += 1;
            }
            i += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::libxml2::{
        XmlDoc, xmlAddChild, xmlDictCreate, xmlDictFree, xmlDocSetRootElement, xmlFreeDoc,
        xmlNewDoc, xmlNewDocNode, xmlNewDocText, xmlNewNs, xmlNewNsProp, xmlNewProp, xmlStrdup,
    };
    use std::ffi::CStr;

    fn cz(s: &CStr) -> *const XmlChar {
        s.as_ptr().cast::<XmlChar>()
    }

    fn cs(ptr: *const XmlChar) -> Vec<u8> {
        if ptr.is_null() {
            return Vec::new();
        }
        // SAFETY: the pointer is a NUL-terminated string the test owns for the call.
        unsafe { CStr::from_ptr(ptr.cast::<std::ffi::c_char>()) }
            .to_bytes()
            .to_vec()
    }

    /// utils.c:8-9 — `xsltGetNsProp(r, "a", "urn:p")` finds the prefixed attribute
    /// ("2"), the unprefixed `a="1"` is NOT it (its ns is NULL and `r` carries no
    /// ns of its own), and a missing name answers NULL.
    #[test]
    fn get_ns_prop_matches_the_utils_case() {
        let _alone = crate::apply::tests::lock();
        // SAFETY: the test owns the doc for the whole call; libxml2 builds and frees it.
        unsafe {
            let doc = xmlNewDoc(cz(c"1.0"));
            assert!(!doc.is_null());
            let r = xmlNewDocNode(doc, core::ptr::null_mut(), cz(c"r"), core::ptr::null());
            assert!(!r.is_null());
            xmlDocSetRootElement(doc, r);
            let pns = xmlNewNs(r, cz(c"urn:p"), cz(c"p"));
            assert!(!pns.is_null());
            xmlNewProp(r, cz(c"a"), cz(c"1")); // unprefixed a="1"
            xmlNewNsProp(r, pns, cz(c"a"), cz(c"2")); // p:a="2"
            let got = get_ns_prop(r, cz(c"a"), cz(c"urn:p"));
            assert_eq!(cs(got), b"2");
            xmlFree(got.cast::<c_void>());
            // The miss arm: no attribute named "zz" in urn:p.
            assert!(get_ns_prop(r, cz(c"zz"), cz(c"urn:p")).is_null());
            // nameSpace NULL delegates to xmlGetProp (xsltutils.c:174-175) — the
            // name-only read finds the unprefixed a="1".
            let plain = get_ns_prop(r, cz(c"a"), core::ptr::null());
            assert_eq!(cs(plain), b"1");
            xmlFree(plain.cast::<c_void>());
            // A non-element node answers NULL (:177-182 — only elements carry props).
            let txt = xmlNewDocText(doc, cz(c"t"));
            assert!(get_ns_prop(txt, cz(c"a"), cz(c"urn:p")).is_null());
            xmlFreeDoc(doc);
        }
    }

    /// utils.c:10 — `xsltGetQNameURI(r, &"p:loc")` answers "urn:p" and rewrites the
    /// slot to the local name "loc"; an unprefixed name answers NULL untouched.
    #[test]
    fn get_q_name_uri_matches_the_utils_case() {
        let _alone = crate::apply::tests::lock();
        // SAFETY: the test owns the doc and the QName for the whole call.
        unsafe {
            let doc = xmlNewDoc(cz(c"1.0"));
            let r = xmlNewDocNode(doc, core::ptr::null_mut(), cz(c"r"), core::ptr::null());
            xmlDocSetRootElement(doc, r);
            let pns = xmlNewNs(r, cz(c"urn:p"), cz(c"p"));
            assert!(!pns.is_null());
            let mut qname = xmlStrdup(cz(c"p:loc"));
            assert!(!qname.is_null());
            let uri = get_q_name_uri(r, &mut qname);
            assert_eq!(cs(uri), b"urn:p");
            assert_eq!(cs(qname), b"loc");
            xmlFree(qname.cast::<c_void>());
            // Unprefixed: NULL, slot untouched (utils.c:868-869).
            let mut plain = xmlStrdup(cz(c"loc"));
            assert!(get_q_name_uri(r, &mut plain).is_null());
            assert_eq!(cs(plain), b"loc");
            xmlFree(plain.cast::<c_void>());
            // Empty QName: NULL (:846-847).
            let mut empty = xmlStrdup(cz(c""));
            assert!(get_q_name_uri(r, &mut empty).is_null());
            xmlFree(empty.cast::<c_void>());
            xmlFreeDoc(doc);
        }
    }

    /// utils.c:11-12 — `xsltSplitQName(dict, "p:loc", &p)` → "loc"/"p"; an unprefixed
    /// name → "loc"/NULL. The results are dict-owned (the test must not free them).
    #[test]
    fn split_q_name_matches_the_utils_case() {
        let _alone = crate::apply::tests::lock();
        // SAFETY: the test owns the dict and the names for the whole call.
        unsafe {
            let dict = xmlDictCreate();
            assert!(!dict.is_null());
            let mut prefix: *const XmlChar = core::ptr::null();
            let q = split_q_name(dict, cz(c"p:loc"), &mut prefix);
            assert_eq!(cs(q), b"loc");
            assert_eq!(cs(prefix), b"p");
            let mut prefix2: *const XmlChar = core::ptr::null();
            let q2 = split_q_name(dict, cz(c"loc"), &mut prefix2);
            assert_eq!(cs(q2), b"loc");
            assert!(prefix2.is_null());
            // A leading ':' answers the whole name with NULL prefix (:810-811).
            let mut prefix3: *const XmlChar = core::ptr::null();
            let q3 = split_q_name(dict, cz(c":lead"), &mut prefix3);
            assert_eq!(cs(q3), b":lead");
            assert!(prefix3.is_null());
            xmlDictFree(dict);
        }
    }

    /// utils.c:13 — `xsltGetUTF8Char("\xC3\xA9z", &3)` → 233, len 2; the error arms
    /// answer -1 and zero the length.
    #[test]
    fn get_utf8_char_matches_the_utils_case() {
        let _alone = crate::apply::tests::lock();
        // SAFETY: the test owns the byte buffer and the len slot.
        unsafe {
            let buf = [0xC3u8, 0xA9, b'z'];
            let mut len = 3i32;
            assert_eq!(get_utf8_char(buf.as_ptr().cast::<XmlChar>(), &mut len), 233);
            assert_eq!(len, 2);
            // 1-byte code.
            let mut len = 3i32;
            assert_eq!(get_utf8_char(b"A".as_ptr().cast::<XmlChar>(), &mut len), 65);
            assert_eq!(len, 1);
            // Guards: NULL utf / NULL len / *len < 1.
            assert_eq!(get_utf8_char(core::ptr::null(), &mut len), -1);
            let mut l0 = 0i32;
            assert_eq!(get_utf8_char(buf.as_ptr().cast::<XmlChar>(), &mut l0), -1);
            assert_eq!(l0, 0);
            assert_eq!(
                get_utf8_char(buf.as_ptr().cast::<XmlChar>(), core::ptr::null_mut()),
                -1
            );
        }
    }

    /// `<r>` with the given child element names appended in order.
    fn doc_with(children: &[&CStr]) -> (*mut XmlDoc, *mut XmlNode) {
        // SAFETY: the test owns the doc for the whole call; libxml2 builds it.
        unsafe {
            let doc = xmlNewDoc(cz(c"1.0"));
            assert!(!doc.is_null());
            let r = xmlNewDocNode(doc, core::ptr::null_mut(), cz(c"r"), core::ptr::null());
            assert!(!r.is_null());
            xmlDocSetRootElement(doc, r);
            for name in children {
                let child = xmlNewDocNode(doc, core::ptr::null_mut(), cz(name), core::ptr::null());
                assert!(!child.is_null());
                assert_ne!(xmlAddChild(r, child), core::ptr::null_mut());
            }
            (doc, r)
        }
    }

    /// utils.c:14-16 — the case's own shape: `/r/*` over `<r><z/><y/><x/></r>` is
    /// [z, y, x], the test swaps slots 0 and 2 (→ [x, y, z]) and sorts. The judge
    /// answers `x y z z y x ` — the second half is DOCUMENT order, which is what
    /// [`document_sort_function`] must restore.
    #[test]
    fn document_sort_function_restores_document_order() {
        let _alone = crate::apply::tests::lock();
        // SAFETY: the test owns the doc and the stack array for the whole call.
        unsafe {
            let (doc, r) = doc_with(&[c"z", c"y", c"x"]);
            let z = (*r).children;
            let y = (*z).next;
            let x = (*y).next;
            assert!(!z.is_null() && !y.is_null() && !x.is_null());
            let mut tab: [*mut XmlNode; 3] = [z, y, x];
            // utils.c:14 — the test's own swap of slots 0 and 2.
            tab.swap(0, 2);
            let mut set = XmlNodeSet {
                nodeNr: 3,
                nodeMax: 3,
                nodeTab: tab.as_mut_ptr(),
            };
            document_sort_function(&mut set);
            let names: Vec<Vec<u8>> = (0..3).map(|i| cs((*(*set.nodeTab.add(i))).name)).collect();
            assert_eq!(
                names,
                vec![
                    c"z".to_bytes().to_vec(),
                    c"y".to_bytes().to_vec(),
                    c"x".to_bytes().to_vec()
                ]
            );
            xmlFreeDoc(doc);
        }
    }

    /// xsltutils.c:992-996 — a NULL list, an empty one and a single-node one are
    /// no-ops (nothing is read, nothing is written).
    #[test]
    fn document_sort_function_guards_are_no_ops() {
        let _alone = crate::apply::tests::lock();
        // SAFETY: NULL is the C's own shape for "nothing to sort"; the two sets
        // below have `nodeNr` 0 and 1, so the guards answer before any read.
        unsafe {
            document_sort_function(core::ptr::null_mut());
            let mut one: [*mut XmlNode; 1] = [core::ptr::null_mut()];
            let mut set1 = XmlNodeSet {
                nodeNr: 1,
                nodeMax: 1,
                nodeTab: one.as_mut_ptr(),
            };
            document_sort_function(&mut set1);
            let mut set0 = XmlNodeSet {
                nodeNr: 0,
                nodeMax: 0,
                nodeTab: core::ptr::null_mut(),
            };
            document_sort_function(&mut set0);
            assert_eq!(set1.nodeNr, 1);
            assert_eq!(set0.nodeNr, 0);
        }
    }

    /// [`cmp_nodes`]'s own answers over a small tree — the four shapes the sort
    /// rides: siblings, an ancestor over a descendant, the same node, and two
    /// nodes with no common root.
    #[test]
    fn cmp_nodes_answers_document_order() {
        let _alone = crate::apply::tests::lock();
        // SAFETY: the tests own both docs for the whole call.
        unsafe {
            let (doc, r) = doc_with(&[c"z", c"y", c"x"]);
            let z = (*r).children;
            let y = (*z).next;
            let x = (*y).next;
            // Siblings: z is first, so it comes EARLIER (xpath.c:2454-2457).
            assert_eq!(cmp_nodes(z, y), 1);
            assert_eq!(cmp_nodes(y, z), -1);
            assert_eq!(cmp_nodes(y, x), 1);
            // An ancestor comes before its descendant (:2480-2484).
            assert_eq!(cmp_nodes(r, z), 1);
            assert_eq!(cmp_nodes(z, r), -1);
            // The last child is after the first.
            assert_eq!(cmp_nodes(x, z), -1);
            assert_eq!(cmp_nodes(z, x), 1);
            // The same node, and a NULL (:2416-2422).
            assert_eq!(cmp_nodes(z, z), 0);
            assert_eq!(cmp_nodes(core::ptr::null_mut(), z), -2);
            // Two documents: no common root → -2 (:2491-2496).
            let (doc2, r2) = doc_with(&[c"q"]);
            assert_eq!(cmp_nodes(z, (*r2).children), -2);
            xmlFreeDoc(doc);
            xmlFreeDoc(doc2);
        }
    }

    /// The same-parent ATTRIBUTE arm (:2433-2450): two attributes of one element
    /// compare through the element and then through the property list — the first
    /// one is found in the second's `prev` chain, so it answers EARLIER.
    #[test]
    fn cmp_nodes_keeps_attributes_in_order() {
        let _alone = crate::apply::tests::lock();
        // SAFETY: the test owns the doc for the whole call.
        unsafe {
            let doc = xmlNewDoc(cz(c"1.0"));
            let r = xmlNewDocNode(doc, core::ptr::null_mut(), cz(c"r"), core::ptr::null());
            xmlDocSetRootElement(doc, r);
            let pns = xmlNewNs(r, cz(c"urn:p"), cz(c"p"));
            assert!(!pns.is_null());
            let first = xmlNewProp(r, cz(c"a"), cz(c"1"));
            let second = xmlNewNsProp(r, pns, cz(c"a"), cz(c"2"));
            assert!(!first.is_null() && !second.is_null());
            assert_eq!(
                cmp_nodes(first.cast::<XmlNode>(), second.cast::<XmlNode>()),
                1
            );
            assert_eq!(
                cmp_nodes(second.cast::<XmlNode>(), first.cast::<XmlNode>()),
                -1
            );
            // An attribute against its own element's other child: the attribute
            // compares through the element (:2426/:2430), and the element is the
            // child's parent, so it comes EARLIER (:2480-2484).
            let kid = xmlNewDocNode(doc, core::ptr::null_mut(), cz(c"k"), core::ptr::null());
            xmlAddChild(r, kid);
            assert_eq!(cmp_nodes(first.cast::<XmlNode>(), kid), 1);
            xmlFreeDoc(doc);
        }
    }

    #[test]
    fn blanks_are_the_four_of_xml() {
        // SAFETY: NULL and literal strings.
        unsafe {
            assert_eq!(is_blank(core::ptr::null()), 1);
            assert_eq!(is_blank(cz(c" \t\r\n")), 1);
            assert_eq!(is_blank(cz(c" x")), 0);
            assert_eq!(is_blank(cz(c"\x0b")), 0);
        }
    }

    #[test]
    fn a_name_without_a_slot_or_text_has_no_uri() {
        let none = core::ptr::null_mut();
        let mut name = core::ptr::null();
        // SAFETY: NULL is allowed everywhere.
        unsafe {
            assert!(get_q_name_uri2(none, core::ptr::null_mut(), core::ptr::null_mut()).is_null());
            assert!(get_q_name_uri2(none, core::ptr::null_mut(), &mut name).is_null());
            assert!(get_c_ns_prop(none, core::ptr::null_mut(), name, name).is_null());
        }
    }
}
