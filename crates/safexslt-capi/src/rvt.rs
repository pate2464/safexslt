//! Result tree fragments that extension code makes (variables.c:56-496).
//!
//! A fragment is a libxml2 document whose name starts with a space. The extension code
//! registers it with the transform context, which frees it later. libxslt frees a local
//! fragment when the instruction ends that made it. Here that is the end of the callback:
//! by then the engine has its own copy of what the callback returned.

use core::ffi::{c_char, c_int, c_void};

use crate::errhook::{raise_libxml2_text, transform_error};
use crate::libxml2::{
    XML_ELEMENT_NODE, XML_NAMESPACE_DECL, XPATH_NODESET, XPATH_XSLT_TREE, XmlChar, XmlDoc, XmlNode,
    XmlNs, XmlXPathObject, xmlDictReference, xmlFree, xmlFreeDoc, xmlFreeIDTable, xmlFreeNodeList,
    xmlNewDoc, xmlStrdup,
};
use crate::libxslt::XsltTransformContext;

/// What `doc->compression` says about a fragment's owner (xsltInternals.h).
const XSLT_RVT_LOCAL: c_int = 1;
const XSLT_RVT_FUNC_RESULT: c_int = 2;
const XSLT_RVT_GLOBAL: c_int = 3;

/// As many released fragments wait for their next use (variables.c:372).
const CACHED: c_int = 40;

/// The beginning of `_xsltTransformCache` (xsltInternals.h:1644-1646).
#[repr(C)]
pub(crate) struct Cache {
    pub(crate) rvt: *mut XmlDoc,
    pub(crate) nb_rvt: c_int,
}

/// The document behind a `next` pointer: libxslt chains fragments through that field.
unsafe fn next(doc: *mut XmlDoc) -> *mut XmlDoc {
    // SAFETY: the caller passes a live document.
    unsafe { (*doc).next.cast::<XmlDoc>() }
}

/// `xsltCreateRVT` (variables.c:67-103): an empty fragment, a released one if there is one.
///
/// # Safety
///
/// `ctxt` is NULL or a live transform context.
pub unsafe fn create(ctxt: *mut XsltTransformContext) -> *mut XmlDoc {
    if ctxt.is_null() {
        return core::ptr::null_mut();
    }
    // SAFETY: the context is live, its cache block and the documents in it are ours.
    unsafe {
        let cache = (*ctxt).cache.cast::<Cache>();
        if !cache.is_null() && !(*cache).rvt.is_null() {
            let doc = (*cache).rvt;
            (*cache).rvt = next(doc);
            (*doc).next = core::ptr::null_mut();
            (*doc).prev = core::ptr::null_mut();
            if (*cache).nb_rvt > 0 {
                (*cache).nb_rvt -= 1;
            }
            return doc;
        }
        let doc = xmlNewDoc(core::ptr::null());
        if doc.is_null() {
            return doc;
        }
        (*doc).dict = (*ctxt).dict;
        xmlDictReference((*doc).dict);
        (*doc).name = xmlStrdup(c" fake node libxslt".as_ptr().cast::<XmlChar>()).cast::<c_char>();
        (*doc).doc = doc;
        (*doc).parent = core::ptr::null_mut();
        doc
    }
}

/// Which list of the context a fragment goes to.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Lifetime {
    /// `xsltRegisterTmpRVT` (variables.c:120-147).
    Template,
    /// `xsltRegisterLocalRVT` (variables.c:162-199).
    Instruction,
    /// `xsltRegisterPersistRVT` (variables.c:424-436).
    Context,
}

/// Hand a fragment to the context. 0, or -1 without a context or a fragment.
///
/// `ctxt->contextVariable` is always NULL here (the engine keeps its own variables), so
/// the arms that hang a fragment on the variable being computed have nothing to do.
///
/// # Safety
///
/// Both pointers are NULL or live, and the fragment is in no list yet.
pub unsafe fn register(
    ctxt: *mut XsltTransformContext,
    doc: *mut XmlDoc,
    lifetime: Lifetime,
) -> c_int {
    if ctxt.is_null() || doc.is_null() {
        return -1;
    }
    // SAFETY: the contract above.
    unsafe {
        let head = match lifetime {
            Lifetime::Template => &raw mut (*ctxt).tmpRVT,
            Lifetime::Instruction => &raw mut (*ctxt).localRVT,
            Lifetime::Context => &raw mut (*ctxt).persistRVT,
        };
        (*doc).compression = match lifetime {
            Lifetime::Context => XSLT_RVT_GLOBAL,
            Lifetime::Template | Lifetime::Instruction => XSLT_RVT_LOCAL,
        };
        (*doc).prev = core::ptr::null_mut();
        (*doc).next = (*head).cast::<XmlNode>();
        if !(*head).is_null() {
            (**head).prev = doc.cast::<XmlNode>();
        }
        *head = doc;
    }
    0
}

/// `xsltFlagRVTs` (variables.c:270-346): say who owns the fragments behind a value.
///
/// # Safety
///
/// Both pointers are NULL or live, and so are the nodes of the value.
pub unsafe fn flag(ctxt: *mut XsltTransformContext, obj: *mut XmlXPathObject, val: c_int) -> c_int {
    if ctxt.is_null() || obj.is_null() {
        return -1;
    }
    // SAFETY: the contract above.
    unsafe {
        if !matches!((*obj).type_, XPATH_NODESET | XPATH_XSLT_TREE) || (*obj).nodesetval.is_null() {
            return 0;
        }
        let set = &*(*obj).nodesetval;
        for i in 0..usize::try_from(set.nodeNr).unwrap_or(0) {
            let mut node = *set.nodeTab.add(i);
            let mut missing: Option<&[u8]> = None;
            if (*node).type_ == XML_NAMESPACE_DECL {
                // A namespace node of a node-set has its element in `next`.
                node = (*node.cast::<XmlNs>()).next.cast::<XmlNode>();
                if node.is_null() || (*node).type_ != XML_ELEMENT_NODE {
                    missing = Some(b"Internal error in xsltFlagRVTs(): Cannot retrieve the doc of a namespace node.\n");
                }
            }
            if missing.is_none() && (*node).doc.is_null() {
                missing =
                    Some(b"Internal error in xsltFlagRVTs(): Cannot retrieve the doc of a node.\n");
            }
            if let Some(text) = missing {
                transform_error(ctxt, core::ptr::null_mut(), (*ctxt).inst, text);
                return -1;
            }
            let doc = (*node).doc;
            let fragment = !(*doc).name.is_null() && *(*doc).name == b' '.cast_signed();
            if !fragment || (*doc).compression == XSLT_RVT_GLOBAL {
                continue;
            }
            match val {
                XSLT_RVT_LOCAL if (*doc).compression == XSLT_RVT_FUNC_RESULT => {
                    (*doc).compression = XSLT_RVT_LOCAL;
                }
                XSLT_RVT_GLOBAL => {
                    let before = (*doc).compression;
                    (*doc).compression = XSLT_RVT_GLOBAL;
                    if before != XSLT_RVT_LOCAL {
                        raise_libxml2_text(&format!(
                            "xsltFlagRVTs: Invalid transition {before} => GLOBAL\n"
                        ));
                        return -1;
                    }
                }
                XSLT_RVT_FUNC_RESULT => (*doc).compression = val,
                _ => {}
            }
        }
    }
    0
}

/// `xsltReleaseRVT` (variables.c:357-411): empty a fragment and keep it for
/// [`create`], or free it.
///
/// # Safety
///
/// Both pointers are NULL or live; the fragment is in no list, and nobody uses it any more.
pub unsafe fn release(ctxt: *mut XsltTransformContext, doc: *mut XmlDoc) {
    if doc.is_null() {
        return;
    }
    // SAFETY: the contract above.
    unsafe {
        let cache = if ctxt.is_null() {
            core::ptr::null_mut()
        } else {
            (*ctxt).cache.cast::<Cache>()
        };
        if cache.is_null() || (*cache).nb_rvt >= CACHED {
            free(doc);
            return;
        }
        free_private(doc);
        if !(*doc).children.is_null() {
            xmlFreeNodeList((*doc).children);
            (*doc).children = core::ptr::null_mut();
            (*doc).last = core::ptr::null_mut();
        }
        if !(*doc).ids.is_null() {
            xmlFreeIDTable((*doc).ids);
            (*doc).ids = core::ptr::null_mut();
        }
        (*doc).compression = 0;
        (*doc).next = (*cache).rvt.cast::<XmlNode>();
        (*cache).rvt = doc;
        (*cache).nb_rvt += 1;
    }
}

/// Releases the local fragments of one callback when it goes out of scope.
pub(crate) struct CallScope {
    ctxt: *mut XsltTransformContext,
    before: *mut XmlDoc,
    _values: crate::frags::Using,
}

impl CallScope {
    /// Remember which fragments were there before the callback.
    ///
    /// # Safety
    ///
    /// `ctxt` is a live transform context and outlives the scope.
    pub(crate) unsafe fn enter(ctxt: *mut XsltTransformContext) -> CallScope {
        // SAFETY: the contract above.
        let before = unsafe { (*ctxt).localRVT };
        CallScope {
            ctxt,
            before,
            _values: crate::frags::Using::start(),
        }
    }
}

impl Drop for CallScope {
    /// `xsltReleaseLocalRVTs` (transform.c:2266-2301).
    fn drop(&mut self) {
        // SAFETY: the context is live; the documents in front of `before` belong to the
        // callback that ended. The walk also stops at the list's end, for a callback
        // that freed the whole list itself.
        unsafe {
            let ctxt = self.ctxt;
            let mut cur = (*ctxt).localRVT;
            if cur == self.before {
                return;
            }
            let mut kept = Vec::new();
            while !cur.is_null() && cur != self.before {
                let following = next(cur);
                match (*cur).compression {
                    XSLT_RVT_GLOBAL => {
                        register(ctxt, cur, Lifetime::Context);
                    }
                    XSLT_RVT_FUNC_RESULT => kept.push(cur),
                    _ => release(ctxt, cur),
                }
                cur = following;
            }
            (*ctxt).localRVT = cur;
            if !cur.is_null() {
                (*cur).prev = core::ptr::null_mut();
            }
            for doc in kept {
                register(ctxt, doc, Lifetime::Instruction);
                (*doc).compression = XSLT_RVT_FUNC_RESULT;
            }
        }
    }
}

/// `xsltFreeRVTs` (variables.c:447-496): free the fragments of all three lists.
///
/// # Safety
///
/// `ctxt` is NULL or a live transform context; nobody uses its fragments any more.
pub unsafe fn free_all(ctxt: *mut XsltTransformContext) {
    if ctxt.is_null() {
        return;
    }
    // SAFETY: the contract above; each list is cut off before its documents go.
    unsafe {
        for head in [
            &raw mut (*ctxt).localRVT,
            &raw mut (*ctxt).tmpRVT,
            &raw mut (*ctxt).persistRVT,
        ] {
            free_list(core::mem::replace(&mut *head, core::ptr::null_mut()));
        }
    }
}

/// Free the released fragments (`xsltTransformCacheFree`, transform.c:491-502).
///
/// # Safety
///
/// `cache` is the live cache block of a context.
pub(crate) unsafe fn free_cached(cache: *mut c_void) {
    // SAFETY: the contract above.
    unsafe {
        let cache = cache.cast::<Cache>();
        free_list(core::mem::replace(&mut (*cache).rvt, core::ptr::null_mut()));
        (*cache).nb_rvt = 0;
    }
}

unsafe fn free_list(mut doc: *mut XmlDoc) {
    // SAFETY: the callers own the whole list.
    unsafe {
        while !doc.is_null() {
            let following = next(doc);
            free(doc);
            doc = following;
        }
    }
}

unsafe fn free(doc: *mut XmlDoc) {
    // SAFETY: the callers own the document.
    unsafe {
        free_private(doc);
        xmlFreeDoc(doc);
    }
}

/// libxslt keeps an `xsltDocument` for `key()` behind this field and frees it as a block.
unsafe fn free_private(doc: *mut XmlDoc) {
    // SAFETY: the callers own the document and what hangs on it.
    unsafe {
        if !(*doc)._private.is_null() {
            xmlFree((*doc)._private);
            (*doc)._private = core::ptr::null_mut();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::{free_transform_context, new_transform_context};

    /// Run `body` with a fresh context.
    fn with_context(body: impl FnOnce(*mut XsltTransformContext)) {
        let _alone = crate::apply::tests::lock();
        // SAFETY: the stylesheet, the input and the context live for the whole call.
        unsafe {
            let sheet = crate::apply::tests::template_style_doc();
            let style = crate::stylesheet::parse_stylesheet_doc(sheet);
            assert!(!style.is_null());
            let input = crate::apply::tests::input_doc();
            let ctxt = new_transform_context(style, input);
            assert!(!ctxt.is_null());
            body(ctxt);
            free_transform_context(ctxt);
            xmlFreeDoc(input);
            crate::stylesheet::free_stylesheet(style);
        }
    }

    #[test]
    fn a_released_fragment_comes_back_empty() {
        with_context(|ctxt| {
            // SAFETY: the context is live and the fragments are ours.
            unsafe {
                assert!(create(core::ptr::null_mut()).is_null());
                let doc = create(ctxt);
                assert_eq!((*doc).dict, (*ctxt).dict);
                (*doc).compression = XSLT_RVT_LOCAL;
                release(ctxt, doc);
                let again = create(ctxt);
                assert_eq!(again, doc);
                assert_eq!((*again).compression, 0);
                assert!((*again).children.is_null());
                release(core::ptr::null_mut(), again);
                release(ctxt, core::ptr::null_mut());
            }
        });
    }

    #[test]
    fn no_more_than_forty_fragments_wait() {
        with_context(|ctxt| {
            // SAFETY: as above.
            unsafe {
                let docs: Vec<_> = (0..CACHED + 5).map(|_| create(ctxt)).collect();
                for doc in docs {
                    release(ctxt, doc);
                }
                assert_eq!((*(*ctxt).cache.cast::<Cache>()).nb_rvt, CACHED);
            }
        });
    }

    #[test]
    fn a_callback_keeps_only_what_its_flags_say() {
        with_context(|ctxt| {
            // SAFETY: as above.
            unsafe {
                let older = create(ctxt);
                assert_eq!(register(ctxt, older, Lifetime::Instruction), 0);
                let scope = CallScope::enter(ctxt);
                let docs = [create(ctxt), create(ctxt), create(ctxt)];
                for doc in docs {
                    register(ctxt, doc, Lifetime::Instruction);
                }
                (*docs[0]).compression = XSLT_RVT_GLOBAL;
                (*docs[1]).compression = XSLT_RVT_FUNC_RESULT;
                drop(scope);
                assert_eq!((*ctxt).persistRVT, docs[0]);
                assert_eq!((*ctxt).localRVT, docs[1]);
                assert_eq!((*docs[1]).compression, XSLT_RVT_FUNC_RESULT);
                assert_eq!(next(docs[1]), older);
                assert!(next(older).is_null());
                assert_eq!((*(*ctxt).cache.cast::<Cache>()).rvt, docs[2]);
                // A callback that frees everything itself leaves nothing to release.
                let scope = CallScope::enter(ctxt);
                free_all(ctxt);
                drop(scope);
                assert!((*ctxt).localRVT.is_null());
            }
        });
    }

    #[test]
    fn registering_needs_a_context_and_a_fragment() {
        with_context(|ctxt| {
            // SAFETY: NULL is allowed.
            unsafe {
                let none = core::ptr::null_mut();
                assert_eq!(register(ctxt, none, Lifetime::Template), -1);
                assert_eq!(register(core::ptr::null_mut(), none, Lifetime::Context), -1);
                assert_eq!(flag(ctxt, core::ptr::null_mut(), XSLT_RVT_LOCAL), -1);
            }
        });
    }
}
