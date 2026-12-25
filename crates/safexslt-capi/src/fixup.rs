//! What extension code calls to write to the result itself: text that joins the text
//! before it (transform.c:868-963) and namespace declarations (namespaces.c:300-655).

use core::ffi::{CStr, c_int};

use safexslt::compile::Stylesheet;

use crate::errhook::transform_error;
use crate::libxml2::{
    XML_CDATA_SECTION_NODE, XML_ELEMENT_NODE, XML_NAMESPACE_DECL, XML_TEXT_NODE, XmlChar, XmlNode,
    XmlNs, xmlAddChild, xmlFreeNode, xmlNewCDataBlock, xmlNewNs, xmlNewText, xmlNodeAddContent,
    xmlSearchNs, xmlSearchNsByHref, xmlStrEqual, xmlStringText, xmlStringTextNoenc,
};
use crate::libxslt::XsltTransformContext;
use crate::stylesheet::lookup_engine;

/// Is the element one of `cdata-section-elements`?
///
/// # Safety
///
/// `target` is NULL or a live node.
unsafe fn wants_cdata(style: &Stylesheet, target: *mut XmlNode) -> bool {
    // SAFETY: the contract above; an element's name and namespace are live strings.
    unsafe {
        if target.is_null() || (*target).type_ != XML_ELEMENT_NODE {
            return false;
        }
        let text = |s: *const XmlChar| CStr::from_ptr(s.cast()).to_bytes();
        let name = text((*target).name.cast());
        let ns = (*target).ns;
        let uri = (!ns.is_null() && !(*ns).href.is_null()).then(|| text((*ns).href));
        let listed = &style.output.cdata_section;
        listed
            .iter()
            .any(|(n, u)| n.as_bytes() == name && u.as_ref().map(String::as_bytes) == uri)
    }
}

/// `xsltCopyTextString` (transform.c:881-963): add text to an element of the result.
/// Text of the same kind joins the node before it, which is then the answer.
///
/// # Safety
///
/// The pointers are NULL or live, the string NUL-terminated.
pub unsafe fn copy_text_string(
    ctxt: *mut XsltTransformContext,
    target: *mut XmlNode,
    string: *const XmlChar,
    noescape: bool,
) -> *mut XmlNode {
    if ctxt.is_null() || string.is_null() {
        return core::ptr::null_mut();
    }
    // SAFETY: the contract above.
    unsafe {
        let last = if target.is_null() {
            core::ptr::null_mut()
        } else {
            (*target).last
        };
        let style = lookup_engine((*ctxt).style);
        let xml = (*ctxt).type_ == 0; // XSLT_OUTPUT_XML
        let cdata = xml && style.is_some_and(|style| wants_cdata(&style, target));
        let marker = if noescape {
            xmlStringTextNoenc.as_ptr()
        } else {
            xmlStringText.as_ptr()
        };
        let joins = !last.is_null()
            && if cdata {
                (*last).type_ == XML_CDATA_SECTION_NODE
            } else {
                (*last).type_ == XML_TEXT_NODE && (*last).name.cast::<XmlChar>() == marker
            };
        if joins {
            if *string != 0 {
                xmlNodeAddContent(last, string);
            }
            return last;
        }
        let copy = if cdata {
            let len = CStr::from_ptr(string.cast()).count_bytes();
            let len = c_int::try_from(len).unwrap_or(c_int::MAX);
            xmlNewCDataBlock((*ctxt).output.cast(), string, len)
        } else {
            let text = xmlNewText(string);
            if !text.is_null() {
                (*text).name = marker.cast();
            }
            text
        };
        if copy.is_null() || target.is_null() {
            return copy;
        }
        let added = xmlAddChild(target, copy);
        if added.is_null() {
            xmlFreeNode(copy);
            let text = b"xsltCopyTextString: text copy failed\n";
            transform_error(ctxt, core::ptr::null_mut(), target, text);
        }
        added
    }
}

/// `xsltCopyNamespace` (namespaces.c:792-806): the same declaration on `elem`, or alone.
///
/// # Safety
///
/// Both pointers are NULL or live.
pub unsafe fn copy_namespace(elem: *mut XmlNode, ns: *mut XmlNs) -> *mut XmlNs {
    // SAFETY: the contract above.
    unsafe {
        if ns.is_null() || (*ns).type_ != XML_NAMESPACE_DECL {
            return core::ptr::null_mut();
        }
        let on_element = !elem.is_null() && (*elem).type_ == XML_ELEMENT_NODE;
        let elem = if on_element {
            elem
        } else {
            core::ptr::null_mut()
        };
        xmlNewNs(elem, (*ns).href, (*ns).prefix)
    }
}

/// `xsltCopyNamespaceList` (namespaces.c:691-778): copy the declarations `node` does not
/// have in scope yet, after `xsl:namespace-alias`. The first new one is the answer.
///
/// # Safety
///
/// The pointers are NULL or live.
pub unsafe fn copy_namespace_list(
    ctxt: *mut XsltTransformContext,
    node: *mut XmlNode,
    mut cur: *mut XmlNs,
) -> *mut XmlNs {
    let mut first: *mut XmlNs = core::ptr::null_mut();
    // SAFETY: the contract above.
    unsafe {
        let node = if !node.is_null() && (*node).type_ == XML_ELEMENT_NODE {
            node
        } else {
            core::ptr::null_mut()
        };
        let style = (!ctxt.is_null())
            .then(|| lookup_engine((*ctxt).style))
            .flatten();
        let same = |a, b| xmlStrEqual(a, b) != 0;
        let mut last: *mut XmlNs = core::ptr::null_mut();
        while !cur.is_null() && (*cur).type_ == XML_NAMESPACE_DECL {
            let ns = cur;
            cur = (*cur).next;
            let (href, prefix) = ((*ns).href, (*ns).prefix);
            if !node.is_null() {
                let own = (*node).ns;
                if !own.is_null() && same((*own).prefix, prefix) && same((*own).href, href) {
                    continue;
                }
                let known = xmlSearchNs((*node).doc, node, prefix);
                if !known.is_null() && same((*known).href, href) {
                    continue;
                }
            }
            if same(
                href,
                c"http://www.w3.org/1999/XSL/Transform".as_ptr().cast(),
            ) {
                continue;
            }
            // Only the aliases of the main stylesheet count here.
            let alias = (!href.is_null())
                .then(|| CStr::from_ptr(href.cast()).to_string_lossy())
                .zip(style.as_ref())
                .and_then(|(from, style)| style.ns_aliases.get(from.as_ref()).cloned());
            let copy = match alias {
                Some(None) => continue,
                Some(Some(to)) => {
                    let to = std::ffi::CString::new(to).unwrap_or_default();
                    xmlNewNs(node, to.as_ptr().cast(), prefix)
                }
                None => xmlNewNs(node, href, prefix),
            };
            if last.is_null() {
                first = copy;
            } else {
                (*last).next = copy;
            }
            last = copy;
        }
    }
    first
}

/// `xsltGetNamespace` (namespaces.c:615-655): the declaration in the result for a
/// namespace of the stylesheet, after `xsl:namespace-alias`.
///
/// # Safety
///
/// The pointers are NULL or live.
pub unsafe fn get_namespace(
    ctxt: *mut XsltTransformContext,
    inst: *mut XmlNode,
    ns: *mut XmlNs,
    out: *mut XmlNode,
) -> *mut XmlNs {
    if ns.is_null() || ctxt.is_null() || inst.is_null() || out.is_null() {
        return core::ptr::null_mut();
    }
    // SAFETY: the contract above.
    unsafe {
        let mut uri = (*ns).href;
        let mut prefix = (*ns).prefix;
        let alias = (!uri.is_null())
            .then(|| CStr::from_ptr(uri.cast()).to_string_lossy())
            .zip(lookup_engine((*ctxt).style))
            .and_then(|(from, style)| alias_of(&style, &from));
        let replaced = match alias {
            Some(Some(to)) => std::ffi::CString::new(to).ok(),
            Some(None) => {
                uri = core::ptr::null();
                prefix = core::ptr::null();
                None
            }
            None => None,
        };
        if let Some(to) = &replaced {
            uri = to.as_ptr().cast::<XmlChar>();
        }
        get_special_namespace(ctxt, inst, uri, prefix, out)
    }
}

/// The alias of a namespace, from the stylesheet with the highest precedence that has one.
fn alias_of(style: &Stylesheet, from: &str) -> Option<Option<String>> {
    let chain = style.import_chain();
    chain
        .iter()
        .find_map(|style| style.ns_aliases.get(from).cloned())
}

/// `xsltGetSpecialNamespace` (namespaces.c:318-590): find or make a declaration for a
/// prefix and a namespace on an element of the result.
///
/// # Safety
///
/// The pointers are NULL or live, the strings NUL-terminated.
pub unsafe fn get_special_namespace(
    ctxt: *mut XsltTransformContext,
    inst: *mut XmlNode,
    uri: *const XmlChar,
    prefix: *const XmlChar,
    target: *mut XmlNode,
) -> *mut XmlNs {
    let none = core::ptr::null_mut();
    if ctxt.is_null() || target.is_null() {
        return none;
    }
    // SAFETY: the contract above; parents and declarations of a live element are live.
    unsafe {
        if (*target).type_ != XML_ELEMENT_NODE {
            return none;
        }
        let parent = (*target).parent;
        let under_element = !parent.is_null() && (*parent).type_ == XML_ELEMENT_NODE;
        let doc = (*target).doc;
        let same = |a, b| xmlStrEqual(a, b) != 0;
        let mut declared = (*target).nsDef;
        while !declared.is_null() && !same((*declared).prefix, prefix) {
            declared = (*declared).next;
        }
        if prefix.is_null() && (uri.is_null() || *uri == 0) {
            if !declared.is_null() {
                let href = (*declared).href;
                if !href.is_null() && *href != 0 {
                    let bytes = |s: *const XmlChar| CStr::from_ptr(s.cast()).to_bytes();
                    let text = [
                        &b"Namespace normalization error: Cannot undeclare the default \
                          namespace, since the default namespace '"[..],
                        bytes(href),
                        b"' is already declared on the result element '",
                        bytes((*target).name.cast()),
                        b"'.\n",
                    ];
                    transform_error(ctxt, core::ptr::null_mut(), inst, &text.concat());
                }
                return none;
            }
            if under_element && !(*parent).ns.is_null() {
                let ns = xmlSearchNs(doc, parent, core::ptr::null());
                if !ns.is_null() && !(*ns).href.is_null() && *(*ns).href != 0 {
                    xmlNewNs(target, c"".as_ptr().cast(), core::ptr::null());
                }
            }
            return none;
        }
        if same(prefix, c"xml".as_ptr().cast()) {
            return xmlSearchNs(doc, target, prefix);
        }
        if !declared.is_null() {
            if same((*declared).href, uri) {
                return declared;
            }
            let ns = xmlSearchNsByHref(doc, target, uri);
            if !ns.is_null() {
                return ns;
            }
            return declare_new_prefix(ctxt, inst, uri, prefix, target);
        }
        if under_element {
            let ns = (*parent).ns;
            if !ns.is_null() && same((*ns).prefix, prefix) && same((*ns).href, uri) {
                return ns;
            }
            let ns = xmlSearchNs(doc, parent, prefix);
            if !ns.is_null() {
                if same((*ns).href, uri) {
                    return ns;
                }
                // A new declaration must not change what an attribute's prefix means.
                let mut attr = (*target).properties;
                while !attr.is_null() {
                    if !(*attr).ns.is_null() && same((*(*attr).ns).prefix, prefix) {
                        let ns = xmlSearchNsByHref(doc, target, uri);
                        if !ns.is_null() {
                            return ns;
                        }
                        return declare_new_prefix(ctxt, inst, uri, prefix, target);
                    }
                    attr = (*attr).next;
                }
            }
        }
        xmlNewNs(target, uri, prefix)
    }
}

/// The last resort: `prefix_1`, `prefix_2`, ... until one is free (namespaces.c:553-580).
///
/// # Safety
///
/// As for [`get_special_namespace`], with a live `target`.
unsafe fn declare_new_prefix(
    ctxt: *mut XsltTransformContext,
    inst: *mut XmlNode,
    uri: *const XmlChar,
    prefix: *const XmlChar,
    target: *mut XmlNode,
) -> *mut XmlNs {
    // SAFETY: the contract above.
    unsafe {
        let base = if prefix.is_null() {
            &b"ns"[..]
        } else {
            CStr::from_ptr(prefix.cast()).to_bytes()
        };
        for counter in 1..1000 {
            // The C buffer has 30 bytes and cuts a longer name.
            let mut name = [base, format!("_{counter}").as_bytes()].concat();
            name.truncate(29);
            name.push(0);
            if xmlSearchNs((*target).doc, target, name.as_ptr()).is_null() {
                return xmlNewNs(target, uri, name.as_ptr());
            }
        }
        let text = b"Internal error in xsltAcquireResultInScopeNs(): Failed to compute a unique \
                     ns-prefix for the generated element";
        transform_error(ctxt, core::ptr::null_mut(), inst, text);
        core::ptr::null_mut()
    }
}
