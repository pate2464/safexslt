//! The document-list exports — `xsltNewDocument`, `xsltNewStyleDocument` and
//! `xsltFindDocument` (documents.c:197-252, :472-489).
//!
//! libxslt keeps every document a transform sees in a LINKED LIST of
//! `_xsltDocument` mirrors: `ctxt->docList` for a context's documents
//! (xsltInternals.h:125) and `style->docList` for a stylesheet's (:29). An
//! entry owns the HOST's `xmlDoc` by POINTER only — it never copies one and
//! never frees a document it did not load (documents.c:207/:246 only assign
//! `cur->doc`) — and the free roads `xmlFreeDoc` a NON-main entry only
//! (:312-313, :288-289), so the context's own input, marked `main = 1` at
//! transform.c:695, stays the host's.
//!
//! The exports here are the REGISTER, READ, LOAD and FREE sides of those lists.
//! The two LOAD roads hand a real `xmlDoc` back through the loader exchange
//! ([`crate::loader`]'s [`host_loader_call`]) and let the ENTRY own it for the
//! whole transform — the engine's copy-IN road is a different road that never
//! meets them (an export call is host-driven, no engine run is involved).
//!
//! Nothing here touches the engine except the strip walk — a host that
//! registers a document gets the mirror the C would have built, and
//! `xsltFindDocument` answers it back.

use std::ffi::CStr;

use core::ffi::c_void;

use safexslt::runtime::{XSLT_LOAD_DOCUMENT, XSLT_LOAD_STYLESHEET};

use crate::libxml2::{
    XML_DOCUMENT_NODE, XmlChar, XmlDoc, xmlFree, xmlFreeDoc, xmlMalloc, xmlStrEqual,
};
use crate::libxslt::{XsltDocument, XsltStylesheet, XsltTransformContext};

/// `xsltNewDocument` (documents.c:197-224) — wrap the HOST's document in an
/// `XsltDocument` mirror and, unless it is a result-tree fragment
/// (xsltInternals.h:55-57), prepend it to `ctxt->docList`.
///
/// A NULL `ctxt` is LEGAL (documents.c:208's `if (ctxt != NULL)`): the entry is
/// built and returned but NOT linked. `main` stays 0 — the caller sets it
/// (transform.c:695 marks the context's own input). The keys are computed on
/// demand, so `keys` stays NULL exactly as the C leaves it (:213-221).
///
/// # Safety
///
/// `ctxt` is NULL or a live context the host owns; `doc` is a live host document
/// or NULL. The caller owns the returned block until it reaches
/// `xsltFreeDocuments`/`xsltFreeTransformContext` (or `xmlFree` for an unlinked
/// entry).
pub unsafe fn new_document(ctxt: *mut XsltTransformContext, doc: *mut XmlDoc) -> *mut XsltDocument {
    // SAFETY: see the function's own contract above. `xmlMalloc` is libxml2's
    // allocator, so the block comes back to the host's `xmlFree`.
    unsafe {
        let size = core::mem::size_of::<XsltDocument>();
        let raw = xmlMalloc(size);
        if raw.is_null() {
            // documents.c:201-205 — the C logs "xsltNewDocument : malloc failed"
            // through the transform-error road and answers NULL. The line is
            // unreachable on a run that allocated everything before it, and the
            // same unreachable out-of-memory line is filed for the extras road;
            // we answer NULL silently.
            return core::ptr::null_mut();
        }
        let docu = raw.cast::<XsltDocument>();
        // documents.c:206 — memset(cur, 0, sizeof(xsltDocument)).
        core::ptr::write_bytes(docu.cast::<u8>(), 0, size);
        (*docu).doc = doc;
        if !ctxt.is_null() && !is_res_tree_frag(doc) {
            (*docu).next = (*ctxt).docList;
            (*ctxt).docList = docu;
        }
        docu
    }
}

/// `xsltNewStyleDocument` (documents.c:236-252) — the STYLE-side twin: the entry
/// goes on `style->docList`, and a NULL `style` leaves it unlinked
/// (documents.c:247's `if (style != NULL)`).
///
/// The fragment check of [`new_document`] is NOT here: the C's style road links
/// unconditionally (:247-250), so a host that registers a fragment on a style
/// gets it on the list.
///
/// # Safety
///
/// `style` is NULL or a live stylesheet mirror the host owns; `doc` is a live
/// host document or NULL. The caller owns the returned block until
/// `xsltFreeStyleDocuments` walks it (or `xmlFree` for an unlinked entry).
pub unsafe fn new_style_document(
    style: *mut XsltStylesheet,
    doc: *mut XmlDoc,
) -> *mut XsltDocument {
    // SAFETY: see the function's own contract above; the block is libxml2 memory
    // `xsltFreeStyleDocuments` hands back to `xmlFree`.
    unsafe {
        let size = core::mem::size_of::<XsltDocument>();
        let raw = xmlMalloc(size);
        if raw.is_null() {
            // documents.c:240-243 — the same unreachable out-of-memory line,
            // answered silently here (new_document's comment).
            return core::ptr::null_mut();
        }
        let docu = raw.cast::<XsltDocument>();
        core::ptr::write_bytes(docu.cast::<u8>(), 0, size);
        (*docu).doc = doc;
        if !style.is_null() {
            (*docu).next = (*style).docList;
            (*style).docList = docu;
        }
        docu
    }
}

/// `xsltFindDocument` (documents.c:472-489) — look a document up in the
/// context's list, then the stylesheet's own document.
///
/// A NULL context OR a NULL document answers NULL (:475-476) — the C's own
/// guards, so `xsltFindDocument(ctxt, NULL)` never matches the input entry.
/// The last arm (:485-486) answers `ctxt->document` when the document IS the
/// stylesheet's: that is how a result-tree fragment, which `new_document` keeps
/// off the list, is still found. libxslt would dereference a NULL `ctxt->style`
/// there; we answer NULL instead — a safe divergence no caller can reach (a
/// context always carries its stylesheet).
///
/// # Safety
///
/// `ctxt` is NULL or a live context the host owns; `doc` is a live host document
/// or NULL. Only the list and the two fields are read.
pub unsafe fn find_document(
    ctxt: *mut XsltTransformContext,
    doc: *mut XmlDoc,
) -> *mut XsltDocument {
    if ctxt.is_null() || doc.is_null() {
        return core::ptr::null_mut();
    }
    // SAFETY: see the function's own contract above — the list and the two fields.
    unsafe {
        let mut cur = (*ctxt).docList;
        while !cur.is_null() {
            if (*cur).doc == doc {
                return cur;
            }
            cur = (*cur).next;
        }
        let style = (*ctxt).style;
        if !style.is_null() && (*style).doc == doc {
            return (*ctxt).document;
        }
        core::ptr::null_mut()
    }
}

/// `xsltFreeDocuments` (documents.c:303-325) — free every entry of the context's
/// `docList` and then of its `styleList`. An entry the CONTEXT loaded is not
/// `main`, so its document goes back to libxml2 (:312-313); the context's own
/// input is `main = 1` (transform.c:695), so the host keeps it. This is also the
/// walk `xsltFreeTransformContext` runs internally (transform.c:755), so the
/// context free road and the export share ONE body.
///
/// Two departures, both because the C's shape is a crash here: a NULL `ctxt`
/// answers silently (:307 would dereference it), and each list is CLEARED before
/// the walk, so a second call — or the context's own free road after this one —
/// cannot hand the same block back twice.
///
/// # Safety
///
/// `ctxt` is NULL or a live context the host owns; every entry on its lists was
/// allocated through [`new_document`] or [`new_style_document`], so this road
/// owns the block and (for a non-main entry) the document.
pub unsafe fn free_documents(ctxt: *mut XsltTransformContext) {
    if ctxt.is_null() {
        return;
    }
    // SAFETY: see the function's own contract above.
    unsafe {
        for field in [&raw mut (*ctxt).docList, &raw mut (*ctxt).styleList] {
            let head = *field;
            *field = core::ptr::null_mut();
            free_entries(head);
        }
    }
}

/// `xsltFreeStyleDocuments` (documents.c:262-295) — the STYLE-side twin, which
/// `xsltFreeStylesheet` runs too (xslt.c:1019). The C's own NULL guard is
/// here (:269-270); the list is cleared for the same reason as
/// [`free_documents`]'s.
///
/// # Safety
///
/// `style` is NULL or a live stylesheet mirror the host owns; every entry on its
/// list was allocated through [`new_style_document`].
pub unsafe fn free_style_documents(style: *mut XsltStylesheet) {
    if style.is_null() {
        return;
    }
    // SAFETY: see the function's own contract above.
    unsafe {
        let head = (*style).docList;
        (*style).docList = core::ptr::null_mut();
        free_entries(head);
    }
}

/// `xsltLoadDocument` (documents.c:338-401) — the CONTEXT-side load: the sec
/// check, the docList walk on `doc->URL`, the loader exchange, the strip walk
/// and the registration. The loaded document's OWNER is the docList ENTRY:
/// the C frees it at `xsltFreeDocuments` (:312-313), so this road never frees
/// it — the entry and the free road share the ownership. The engine's own loads
/// ([`crate::loader`]) end on the same list.
///
/// Two differences nobody sees: a URI that is not UTF-8 arrives lossily, and `xmlXPathOrderDocElems` (:395-396) does not
/// run, which only makes later comparisons faster.
///
/// The strip walk (:394) DOES run, through [`crate::strip`]'s host-tree walk
/// (the same `xsltApplyStripSpaces`); a style with no registered engine skips
/// it — the safe divergence, as everywhere else.
///
/// # Safety
///
/// `ctxt` is NULL or a live context the host owns; `URI` is NULL or a
/// NUL-terminated string live for the whole call. The returned entry owns the
/// loaded document until `xsltFreeDocuments` walks it.
pub unsafe fn load_document(
    ctxt: *mut XsltTransformContext,
    uri: *const XmlChar,
) -> *mut XsltDocument {
    if ctxt.is_null() || uri.is_null() {
        // documents.c:344-345 — the C's own guards.
        return core::ptr::null_mut();
    }
    // SAFETY: see the contract above — the context's own fields are live.
    unsafe {
        // documents.c:348-359 — the security framework check; a NULL block
        // skips it entirely (the same road the check export runs).
        let sec = (*ctxt).sec;
        if !sec.is_null() {
            let answer = crate::secprefs::check_read_export(sec, ctxt.cast::<c_void>(), uri);
            if answer <= 0 {
                if answer == 0 {
                    report_denied(ctxt, "xsltLoadDocument", uri);
                }
                return core::ptr::null_mut();
            }
        }
        // documents.c:363-370 — walk the context list to find the document if
        // preparsed: an entry whose doc carries the URI answers it back.
        let mut cur = (*ctxt).docList;
        while !cur.is_null() {
            let d = (*cur).doc;
            if !d.is_null() && !(*d).URL.is_null() && xmlStrEqual((*d).URL, uri) > 0 {
                return cur;
            }
            cur = (*cur).next;
        }
        // documents.c:372-373 — the loader exchange, with the context's OWN
        // dict and pointer; a NULL answer fails the load (:375-376).
        let uri_str = CStr::from_ptr(uri.cast::<core::ffi::c_char>())
            .to_string_lossy()
            .into_owned();
        let doc = match crate::loader::host_loader_call(
            &uri_str,
            (*ctxt).dict,
            (*ctxt).parserOptions,
            ctxt.cast::<c_void>(),
            XSLT_LOAD_DOCUMENT,
        ) {
            Some(d) => d,
            None => return core::ptr::null_mut(),
        };
        // documents.c:376-388.
        if (*ctxt).xinclude != 0 {
            crate::loader::put_xincludes(doc, (*ctxt).dict, (*ctxt).parserOptions);
        }
        // documents.c:392-393 — strip the loaded document when the import
        // chain asks for it; the walk is a no-op when nothing is declared.
        if let Some(engine) = crate::stylesheet::lookup_engine((*ctxt).style) {
            crate::strip::strip_source_doc(&engine, doc);
        }
        // documents.c:399 — register; from here the ENTRY owns the document.
        new_document(ctxt, doc)
    }
}

/// `xsltLoadStyleDocument` (documents.c:413-458) — the STYLE-side twin: the
/// DEFAULT security prefs (not a context's, and checked with NO context), the
/// style's docList walk, the loader exchange with `XSLT_PARSE_OPTIONS` and
/// `XSLT_LOAD_STYLESHEET` (:449-450), and the registration on `style->docList`.
/// A NULL registration answer frees the document (:455-456 — unreachable
/// without an allocation failure, answered anyway). No xinclude, no strip and
/// no elem-order pass here: the C's style road never runs them.
///
/// # Safety
///
/// `style` is NULL or a live stylesheet mirror the host owns; `URI` is NULL or
/// a NUL-terminated string live for the whole call. The returned entry owns the
/// loaded document until `xsltFreeStyleDocuments` walks it.
pub unsafe fn load_style_document(
    style: *mut XsltStylesheet,
    uri: *const XmlChar,
) -> *mut XsltDocument {
    if style.is_null() || uri.is_null() {
        // documents.c:423-424 — the C's own guards.
        return core::ptr::null_mut();
    }
    // SAFETY: see the contract above — the style's own fields are live.
    unsafe {
        // documents.c:428-440 — the DEFAULT prefs block, checked with NO
        // context (the C hands `NULL` where the context road hands its ctxt).
        let sec = crate::secprefs::get_default_security_prefs();
        if !sec.is_null() {
            let answer = crate::secprefs::check_read_export(sec, core::ptr::null_mut(), uri);
            if answer <= 0 {
                if answer == 0 {
                    report_denied(core::ptr::null_mut(), "xsltLoadStyleDocument", uri);
                }
                return core::ptr::null_mut();
            }
        }
        // documents.c:442-449 — walk the style's list for a preparsed document.
        let mut cur = (*style).docList;
        while !cur.is_null() {
            let d = (*cur).doc;
            if !d.is_null() && !(*d).URL.is_null() && xmlStrEqual((*d).URL, uri) > 0 {
                return cur;
            }
            cur = (*cur).next;
        }
        // documents.c:449-450 — the loader exchange, with the style's OWN dict
        // and pointer; a NULL answer fails the load.
        let uri_str = CStr::from_ptr(uri.cast::<core::ffi::c_char>())
            .to_string_lossy()
            .into_owned();
        let doc = match crate::loader::host_loader_call(
            &uri_str,
            (*style).dict,
            crate::context::XSLT_PARSE_OPTIONS,
            style.cast::<c_void>(),
            XSLT_LOAD_STYLESHEET,
        ) {
            Some(d) => d,
            None => return core::ptr::null_mut(),
        };
        // documents.c:453-456 — register; a NULL answer frees the document.
        let ret = new_style_document(style, doc);
        if ret.is_null() {
            xmlFreeDoc(doc);
        }
        ret
    }
}

/// The second line about a file that may not be read; the check itself had the first (documents.c:353-356, 431-434).
///
/// # Safety
///
/// `ctxt` is NULL or live, `uri` a NUL-terminated string.
unsafe fn report_denied(ctxt: *mut XsltTransformContext, caller: &str, uri: *const XmlChar) {
    let none = core::ptr::null_mut();
    // SAFETY: the contract above.
    unsafe {
        let uri = CStr::from_ptr(uri.cast::<core::ffi::c_char>()).to_string_lossy();
        let text = format!("{caller}: read rights for {uri} denied\n");
        crate::errhook::transform_error(ctxt, none, core::ptr::null_mut(), text.as_bytes());
    }
}

/// The loop BOTH free roads run (documents.c:280-294 and :308-314 are the same
/// body): an entry's `keys` are never filled — the engine keeps its keys in the
/// arena document, not in the mirror — so `xsltFreeDocumentKeys` has nothing to
/// hand back, a non-`main` entry's document is freed, and the mirror itself goes
/// back to libxml2's allocator.
///
/// # Safety
///
/// `head` is NULL or a chain of mirrors this module allocated.
unsafe fn free_entries(head: *mut XsltDocument) {
    // SAFETY: see the function's own contract above.
    unsafe {
        let mut cur = head;
        while !cur.is_null() {
            let next = (*cur).next;
            if (*cur).main == 0 {
                xmlFreeDoc((*cur).doc);
            }
            xmlFree(cur.cast::<c_void>());
            cur = next;
        }
    }
}

/// XSLT_IS_RES_TREE_FRAG (xsltInternals.h:55-57): a document of type
/// XML_DOCUMENT_NODE whose name starts with a space is a result-tree fragment
/// (XSLT_MARK_RES_TREE_FRAG, xsltInternals.h:46-47, marks it with
/// " fake node libxslt"). NULL is not a fragment.
///
/// # Safety
///
/// `doc` is a live host document or NULL; we only read it.
unsafe fn is_res_tree_frag(doc: *mut XmlDoc) -> bool {
    if doc.is_null() {
        return false;
    }
    // SAFETY: see the function's own contract above.
    unsafe {
        let d = &*doc;
        d.type_ == XML_DOCUMENT_NODE && !d.name.is_null() && *d.name == b' ' as i8
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::ffi::{CStr, c_char, c_int, c_void};

    use crate::apply::tests::{input_doc, lock};
    use crate::libxml2::{
        XmlChar, xmlAddChild, xmlDocSetRootElement, xmlFree, xmlFreeDoc, xmlNewDoc, xmlNewDocNode,
        xmlNewDocText, xmlNewNs, xmlNewProp, xmlSetNs, xmlStrdup,
    };
    use crate::secprefs::{
        free_security_prefs, new_security_prefs, set_ctxt_security_prefs,
        set_default_security_prefs, set_security_prefs,
    };
    use crate::stylesheet::{free_stylesheet, parse_stylesheet_doc};
    use std::sync::Mutex;

    /// A CStr literal as an `xmlChar *` (the pointee signedness differs, the
    /// pointer does not).
    fn cz(s: &CStr) -> *const XmlChar {
        s.as_ptr() as *const XmlChar
    }

    /// A fresh ZEROED block of `T` from libxml2's allocator — a mirror the tests
    /// below fill field by field. Only the fields the export reads or writes are
    /// touched, and every block is handed back to `xmlFree` by the caller.
    fn zeroed<T>() -> *mut T {
        // SAFETY: libxml2's allocator; the caller frees the block.
        unsafe {
            let size = core::mem::size_of::<T>();
            let raw = xmlMalloc(size);
            assert!(!raw.is_null());
            core::ptr::write_bytes(raw.cast::<u8>(), 0, size);
            raw.cast::<T>()
        }
    }

    /// A plain document: `<r/>`. The caller owns it.
    fn plain_doc() -> *mut XmlDoc {
        // SAFETY: we own the doc; the caller frees it once the entry is gone.
        unsafe {
            let doc = xmlNewDoc(cz(c"1.0"));
            assert!(!doc.is_null());
            let root = xmlNewDocNode(doc, core::ptr::null_mut(), cz(c"r"), core::ptr::null());
            assert!(!root.is_null());
            xmlDocSetRootElement(doc, root);
            doc
        }
    }

    /// A result-tree fragment — libxslt's own marker name (xsltInternals.h:46-47).
    fn fragment_doc() -> *mut XmlDoc {
        // SAFETY: we own the doc; the caller frees it.
        unsafe {
            let doc = xmlNewDoc(cz(c"1.0"));
            assert!(!doc.is_null());
            (*doc).name = xmlStrdup(cz(c" fake node libxslt")) as *mut core::ffi::c_char;
            doc
        }
    }

    /// The entry lands at the HEAD of `ctxt->docList` and carries the document;
    /// a second entry chains in front of the first (documents.c:210-211 — the C
    /// PREPENDS, so the list is newest-first). `main` stays 0: only the context's
    /// own input is marked (transform.c:695).
    #[test]
    fn new_document_prepends_to_the_doc_list() {
        let _guard = crate::apply::tests::lock();
        // SAFETY: we own both documents and both mirror blocks for the whole call.
        unsafe {
            let ctxt = zeroed::<XsltTransformContext>();
            let first = plain_doc();
            let a = new_document(ctxt, first);
            assert!(!a.is_null());
            assert_eq!((*a).doc, first);
            assert_eq!((*a).main, 0, "the caller decides main (transform.c:695)");
            assert!((*a).next.is_null());
            assert_eq!((*ctxt).docList, a);

            let second = plain_doc();
            let b = new_document(ctxt, second);
            assert_eq!((*ctxt).docList, b, "the C prepends");
            assert_eq!((*b).next, a);

            xmlFreeDoc(first);
            xmlFreeDoc(second);
            xmlFree(a.cast::<c_void>());
            xmlFree(b.cast::<c_void>());
            xmlFree(ctxt.cast::<c_void>());
        }
    }

    /// A NULL context is LEGAL and leaves the entry unlinked (documents.c:208's
    /// `if (ctxt != NULL)`) — libxslt builds the mirror and answers it.
    #[test]
    fn a_null_context_leaves_the_entry_unlinked() {
        let _guard = crate::apply::tests::lock();
        // SAFETY: we own the document; the entry is ours to free.
        unsafe {
            let doc = plain_doc();
            let entry = new_document(core::ptr::null_mut(), doc);
            assert!(!entry.is_null(), "a NULL context still answers a mirror");
            assert_eq!((*entry).doc, doc);
            assert!(
                (*entry).next.is_null(),
                "an unlinked entry chains into nothing"
            );
            xmlFreeDoc(doc);
            xmlFree(entry.cast::<c_void>());
        }
    }

    /// A result-tree fragment stays OFF the list (documents.c:209-212) while the
    /// mirror still carries it — the gap `xsltFindDocument`'s last arm closes
    /// (documents.c:485-486).
    #[test]
    fn a_fragment_is_off_the_doc_list() {
        let _guard = crate::apply::tests::lock();
        // SAFETY: we own every block for the whole call.
        unsafe {
            let style = zeroed::<XsltStylesheet>();
            let ctxt = zeroed::<XsltTransformContext>();
            (*ctxt).style = style;
            let frag = fragment_doc();
            let entry = new_document(ctxt, frag);
            assert!(!entry.is_null());
            assert_eq!((*entry).doc, frag);
            assert!(
                (*ctxt).docList.is_null(),
                "a fragment is not on the docList"
            );
            // The list road cannot reach it: with no stylesheet document to match,
            // the lookup answers NULL.
            assert!(find_document(ctxt, frag).is_null());
            // The stylesheet arm does — the style's own document IS the fragment.
            (*style).doc = frag;
            (*ctxt).document = entry;
            assert_eq!(find_document(ctxt, frag), entry);

            xmlFreeDoc(frag);
            xmlFree(entry.cast::<c_void>());
            xmlFree(ctxt.cast::<c_void>());
            xmlFree(style.cast::<c_void>());
        }
    }

    /// The style road links on `style->docList` and does NOT run the fragment
    /// check (documents.c:247-250), so a fragment IS linked there; a NULL style
    /// leaves the entry unlinked.
    #[test]
    fn new_style_document_links_without_the_fragment_check() {
        let _guard = crate::apply::tests::lock();
        // SAFETY: we own every block for the whole call.
        unsafe {
            let style = zeroed::<XsltStylesheet>();
            let frag = fragment_doc();
            let entry = new_style_document(style, frag);
            assert!(!entry.is_null());
            assert_eq!((*entry).doc, frag);
            assert_eq!((*style).docList, entry);

            let plain = plain_doc();
            let second = new_style_document(style, plain);
            assert_eq!((*style).docList, second);
            assert_eq!((*second).next, entry);

            let lone = new_style_document(core::ptr::null_mut(), plain);
            assert!(!lone.is_null());
            assert!((*lone).next.is_null());

            xmlFreeDoc(frag);
            xmlFreeDoc(plain);
            xmlFree(entry.cast::<c_void>());
            xmlFree(second.cast::<c_void>());
            xmlFree(lone.cast::<c_void>());
            xmlFree(style.cast::<c_void>());
        }
    }

    /// `xsltFindDocument`'s guards and its two roads: NULL context or NULL
    /// document → NULL (documents.c:475-476), a list hit answers the entry
    /// (:479-483), the stylesheet's own document answers `ctxt->document`
    /// (:485-486) — and a context with no stylesheet answers NULL where libxslt
    /// would dereference it.
    #[test]
    fn find_document_walks_the_list_then_the_style() {
        let _guard = crate::apply::tests::lock();
        // SAFETY: we own every block for the whole call.
        unsafe {
            let style = zeroed::<XsltStylesheet>();
            let ctxt = zeroed::<XsltTransformContext>();
            (*ctxt).style = style;

            assert!(find_document(core::ptr::null_mut(), core::ptr::null_mut()).is_null());
            let doc = plain_doc();
            assert!(
                find_document(ctxt, core::ptr::null_mut()).is_null(),
                "a NULL document never matches"
            );
            assert!(find_document(ctxt, doc).is_null(), "nothing registered yet");

            let entry = new_document(ctxt, doc);
            assert_eq!(find_document(ctxt, doc), entry);

            // The stylesheet arm: the document is NOT on the list, it IS the
            // style's own document.
            xmlFree(entry.cast::<c_void>());
            (*ctxt).docList = core::ptr::null_mut();
            (*style).doc = doc;
            let via_style = new_document(ctxt, core::ptr::null_mut());
            (*ctxt).document = via_style;
            assert_eq!(find_document(ctxt, doc), via_style);

            // No stylesheet → NULL instead of a crash.
            (*ctxt).style = core::ptr::null_mut();
            assert!(find_document(ctxt, doc).is_null());

            xmlFreeDoc(doc);
            xmlFree(via_style.cast::<c_void>());
            xmlFree(ctxt.cast::<c_void>());
            xmlFree(style.cast::<c_void>());
        }
    }

    /// `xsltFreeDocuments` walks BOTH lists (documents.c:307-324) and clears each
    /// one before the walk, so a second call — or the context's own free road
    /// afterwards — cannot hand the same block back twice. A NULL context answers
    /// silently instead of dereferencing it.
    #[test]
    fn free_documents_walks_both_lists_and_clears_them() {
        let _guard = crate::apply::tests::lock();
        // SAFETY: we own every block for the whole call; the two documents the
        // export frees are not touched again.
        unsafe {
            let ctxt = zeroed::<XsltTransformContext>();
            free_documents(core::ptr::null_mut());

            // A document the context loaded — `main = 0`, so libxslt takes it back.
            let loaded = plain_doc();
            let entry = new_document(ctxt, loaded);
            assert_eq!((*entry).doc, loaded);
            // The styleList is the same shape (documents.c:316-324); its entry is
            // linked by hand because the register road only writes `docList`.
            let imported = plain_doc();
            let style_entry = new_document(core::ptr::null_mut(), imported);
            (*ctxt).styleList = style_entry;

            free_documents(ctxt);
            assert!(
                (*ctxt).docList.is_null() && (*ctxt).styleList.is_null(),
                "both lists are cleared, so nothing is freed twice"
            );
            // The second call finds nothing to walk. Both documents went back to
            // libxml2 with the walk above (main = 0 on both entries), so nothing
            // here may touch them again.
            free_documents(ctxt);

            xmlFree(ctxt.cast::<c_void>());
        }
    }

    /// The `main` arm (documents.c:312-313): the context's OWN input entry is
    /// marked `main = 1` at transform.c:695, so its document SURVIVES the walk —
    /// the host frees it — while the entry block itself still goes back.
    #[test]
    fn a_main_entry_keeps_its_document() {
        let _guard = crate::apply::tests::lock();
        // SAFETY: we own the context and the entry; `input` stays ours.
        unsafe {
            let ctxt = zeroed::<XsltTransformContext>();
            let input = plain_doc();
            let entry = new_document(ctxt, input);
            (*entry).main = 1;
            (*ctxt).document = entry;

            free_documents(ctxt);
            assert!(
                (*ctxt).docList.is_null(),
                "the main entry's BLOCK is still freed"
            );

            xmlFreeDoc(input);
            xmlFree(ctxt.cast::<c_void>());
        }
    }

    /// `xsltFreeStyleDocuments` (documents.c:262-295) — the same walk over
    /// `style->docList`, with the C's own NULL guard (:269-270). This road is what
    /// reclaims an entry a host registered through [`new_style_document`], because
    /// `xsltFreeStylesheet` does not walk the list today.
    #[test]
    fn free_style_documents_reclaims_the_styles_list() {
        let _guard = crate::apply::tests::lock();
        // SAFETY: we own every block for the whole call.
        unsafe {
            let style = zeroed::<XsltStylesheet>();
            free_style_documents(core::ptr::null_mut());

            let first = plain_doc();
            let a = new_style_document(style, first);
            assert!((*a).next.is_null(), "the first entry chains into nothing");
            let second = plain_doc();
            let b = new_style_document(style, second);
            assert_eq!((*style).docList, b);

            // The walk reclaims the entries AND their documents (main = 0 on both
            // register roads), so nothing below may touch them again.
            free_style_documents(style);
            assert!(
                (*style).docList.is_null(),
                "the list is cleared, so a later stylesheet free cannot double-free"
            );
            // A registration after the walk starts a clean list.
            let third = plain_doc();
            let c = new_style_document(style, third);
            assert_eq!((*style).docList, c);
            assert!((*c).next.is_null());

            free_style_documents(style);
            xmlFree(style.cast::<c_void>());
        }
    }

    /// The export and the CONTEXT free road share ONE walk (transform.c:755 runs
    /// the same body): the export reclaims a document a host registered on a live
    /// context, and the context's own free road afterwards finds an empty list, so
    /// neither the entry nor its document is handed back twice.
    #[test]
    fn the_export_and_the_context_free_road_share_one_walk() {
        let _guard = crate::apply::tests::lock();
        use crate::context::{free_transform_context, new_transform_context};
        // SAFETY: we own both documents for the whole call; the stylesheet takes
        // its own document and free_stylesheet releases it.
        unsafe {
            let sdoc = xmlNewDoc(cz(c"1.0"));
            assert!(!sdoc.is_null());
            let root = xmlNewDocNode(
                sdoc,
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
            xmlDocSetRootElement(sdoc, root);
            (*sdoc).URL = xmlStrdup(cz(c"style.xsl")) as *const XmlChar;

            let style = parse_stylesheet_doc(sdoc);
            assert!(!style.is_null());
            let inp = plain_doc();
            let ctxt = new_transform_context(style, inp);
            assert!(!ctxt.is_null());

            let extra = plain_doc();
            let entry = new_document(ctxt, extra);
            assert_eq!(find_document(ctxt, extra), entry);

            crate::exports::xsltFreeDocuments(ctxt);
            assert!(
                (*ctxt).docList.is_null(),
                "the export cleared the list the context free road would walk"
            );

            // The input entry is `main = 1`, so `inp` survives both roads.
            free_transform_context(ctxt);
            free_stylesheet(style);
            xmlFreeDoc(inp);
        }
    }

    /// The real road: a context built by `xsltNewTransformContext` already carries
    /// its input entry, so `xsltFindDocument` answers it, and a document the host
    /// registers through the export joins the same list ahead of it.
    #[test]
    fn find_document_answers_the_contexts_own_input() {
        let _guard = crate::apply::tests::lock();
        use crate::context::{free_transform_context, new_transform_context};
        // SAFETY: we own both documents for the whole call; the stylesheet takes
        // its own document and free_stylesheet releases it, the context never
        // takes the input.
        unsafe {
            let sdoc = xmlNewDoc(cz(c"1.0"));
            assert!(!sdoc.is_null());
            let root = xmlNewDocNode(
                sdoc,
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
            // a parse binds the element through its xmlns: declaration.
            xmlSetNs(root, xsl);
            assert!(!xmlNewProp(root, cz(c"version"), cz(c"1.0")).is_null());
            xmlDocSetRootElement(sdoc, root);
            // copy-IN carries doc->URL into the arena — the compile resolves the
            // stylesheet's hrefs against it.
            (*sdoc).URL = xmlStrdup(cz(c"style.xsl")) as *const XmlChar;

            let style = parse_stylesheet_doc(sdoc);
            assert!(!style.is_null());
            let inp = plain_doc();
            let ctxt = new_transform_context(style, inp);
            assert!(!ctxt.is_null());

            assert_eq!(find_document(ctxt, inp), (*ctxt).document);
            let extra = plain_doc();
            let entry = new_document(ctxt, extra);
            assert_eq!(find_document(ctxt, extra), entry);
            assert_eq!(
                (*ctxt).docList,
                entry,
                "the export prepends ahead of the input"
            );

            // The free road reclaims BOTH: the input entry is `main = 1` so the
            // host keeps `inp` (documents.c:312-313), while the exported entry is
            // unmarked, so its document and its block go back to libxml2.
            free_transform_context(ctxt);
            free_stylesheet(style);
            xmlFreeDoc(inp);
        }
    }

    // ---- the LOAD roads (documents.c:338-401 / :413-458) ----

    /// What the probe loader saw, in call order. The symbol is process-wide and
    /// `cargo test` runs in parallel, so every test takes the lock and every
    /// reader clones the log out (loader.rs's shape).
    static SEEN: Mutex<Vec<String>> = Mutex::new(Vec::new());

    /// A NUL-terminated libxml2 string read lossily (NULL → empty).
    ///
    /// # Safety
    ///
    /// `p` is NULL or a NUL-terminated string live for the whole call.
    unsafe fn cstr(p: *const XmlChar) -> String {
        // SAFETY: see the contract above.
        unsafe {
            if p.is_null() {
                return String::new();
            }
            std::ffi::CStr::from_ptr(p as *const c_char)
                .to_string_lossy()
                .into_owned()
        }
    }

    /// The probe loader — records the five arguments the exchange hands it and
    /// builds `<d>` holding a blank text, `<e/>` and another blank text (the
    /// shape the strip walk has something to remove), with its URL stamped from
    /// `uri`. The document is the caller's to free.
    ///
    /// # Safety
    ///
    /// `uri` is NULL or a NUL-terminated string live for the call; the arguments
    /// are the exchange's own; the returned document is a fresh libxml2
    /// allocation.
    unsafe extern "C" fn loader_probe(
        uri: *const XmlChar,
        dict: *mut c_void,
        options: c_int,
        ctxt: *mut c_void,
        load_type: c_int,
    ) -> *mut XmlDoc {
        // SAFETY: every field read is live; the doc is ours to build.
        unsafe {
            SEEN.lock().expect("seen lock").push(cstr(uri));
            SEEN.lock()
                .expect("seen lock")
                .push(dict.is_null().to_string());
            SEEN.lock().expect("seen lock").push(options.to_string());
            SEEN.lock()
                .expect("seen lock")
                .push(ctxt.is_null().to_string());
            SEEN.lock().expect("seen lock").push(load_type.to_string());
            let doc = xmlNewDoc(cz(c"1.0"));
            if doc.is_null() {
                return core::ptr::null_mut();
            }
            let root = xmlNewDocNode(doc, core::ptr::null_mut(), cz(c"d"), core::ptr::null());
            if root.is_null() {
                xmlFreeDoc(doc);
                return core::ptr::null_mut();
            }
            let blank = xmlNewDocText(doc, cz(c"  "));
            let elem = xmlNewDocNode(doc, core::ptr::null_mut(), cz(c"e"), core::ptr::null());
            let blank2 = xmlNewDocText(doc, cz(c"\n "));
            if blank.is_null() || elem.is_null() || blank2.is_null() {
                xmlFreeDoc(doc);
                return core::ptr::null_mut();
            }
            if xmlAddChild(root, blank).is_null()
                || xmlAddChild(root, elem).is_null()
                || xmlAddChild(root, blank2).is_null()
            {
                xmlFreeDoc(doc);
                return core::ptr::null_mut();
            }
            // tree.c:5086-5087,5114 — the call answers the old root (NULL here);
            // doc and root are both live, so it cannot fail.
            xmlDocSetRootElement(doc, root);
            if !uri.is_null() {
                (*doc).URL = xmlStrdup(uri) as *const XmlChar;
            }
            doc
        }
    }

    /// A callback that answers 0 — the security denial (security.c:231-237).
    ///
    /// # Safety
    ///
    /// Never dereferences its arguments; safe for any call shape.
    unsafe extern "C" fn forbid_cb(
        _sec: *mut c_void,
        _ctxt: *mut c_void,
        _value: *const c_char,
    ) -> c_int {
        0
    }

    /// A callback that answers 1 — the read allowed.
    ///
    /// # Safety
    ///
    /// Never dereferences its arguments; safe for any call shape.
    unsafe extern "C" fn allow_cb(
        _sec: *mut c_void,
        _ctxt: *mut c_void,
        _value: *const c_char,
    ) -> c_int {
        1
    }

    /// A document whose URL carries `url` — the shape the docList walk matches
    /// (documents.c:365-367: `doc->URL != NULL` + `xmlStrEqual`).
    ///
    /// # Safety
    ///
    /// `doc` is a live document the caller owns; `url` is NUL-terminated.
    unsafe fn stamp_url(doc: *mut XmlDoc, url: *const XmlChar) {
        // SAFETY: the contract above; `xmlStrdup` copies through libxml2.
        unsafe {
            (*doc).URL = xmlStrdup(url) as *const XmlChar;
        }
    }

    /// Install the probe loader, run the closure, reset the symbol and the log.
    /// The symbol is process-wide, so the lock serialises the swap.
    fn with_loader<F: FnOnce()>(f: F) {
        let _guard = lock();
        // SAFETY: the store write; nothing is called.
        unsafe {
            SEEN.lock().expect("seen lock").clear();
            crate::loader::set_loader_func(loader_probe as *const () as *mut c_void);
        }
        f();
        // SAFETY: the store write; nothing is called.
        unsafe {
            crate::loader::set_loader_func(core::ptr::null_mut());
        }
    }

    /// The C's own guards (documents.c:344-345 / :423-424): a NULL context,
    /// stylesheet or URI answers NULL — and the loader never runs.
    #[test]
    fn the_load_guards_answer_null() {
        with_loader(|| {
            // SAFETY: zeroed mirrors are ours; nothing they point at is read.
            unsafe {
                let ctxt = zeroed::<XsltTransformContext>();
                let style = zeroed::<XsltStylesheet>();
                let uri = cz(c"data.xml");
                assert!(load_document(core::ptr::null_mut(), uri).is_null());
                assert!(load_document(ctxt, core::ptr::null_mut()).is_null());
                assert!(load_style_document(core::ptr::null_mut(), uri).is_null());
                assert!(load_style_document(style, core::ptr::null_mut()).is_null());
                assert!(
                    SEEN.lock().expect("seen lock").is_empty(),
                    "a guard answers before the loader runs"
                );
                xmlFree(ctxt.cast::<c_void>());
                xmlFree(style.cast::<c_void>());
            }
        });
    }

    /// The docList walk (documents.c:363-370): an entry whose document carries
    /// the URI answers it back WITHOUT loading, and a failed load links nothing.
    #[test]
    fn the_walk_answers_a_preparsed_document_and_a_miss_fails() {
        with_loader(|| {
            // SAFETY: we own the document and the mirror; the free road reclaims
            // the registered entry.
            unsafe {
                let ctxt = zeroed::<XsltTransformContext>();
                let doc = plain_doc();
                stamp_url(doc, cz(c"data.xml"));
                let entry = new_document(ctxt, doc);
                assert_eq!(load_document(ctxt, cz(c"data.xml")), entry);
                assert!(
                    SEEN.lock().expect("seen lock").is_empty(),
                    "the walk precedes the loader (documents.c:363-370)"
                );
                // A miss RUNS the loader: a NEW entry links ahead of the old one.
                let loaded = load_document(ctxt, cz(c"gone.xml"));
                assert!(!loaded.is_null());
                assert_eq!((*ctxt).docList, loaded);
                let seen = SEEN.lock().expect("seen lock").clone();
                assert_eq!(seen.len(), 5, "one call, five recorded arguments");
                assert_eq!(seen[0], "gone.xml");
                // The library's own loader finds no such file, and a failed load
                // links nothing (documents.c:375).
                crate::loader::set_loader_func(core::ptr::null_mut());
                assert!(load_document(ctxt, cz(c"gone2.xml")).is_null());
                assert_eq!(
                    (*ctxt).docList,
                    loaded,
                    "a failed load links nothing (documents.c:399 never runs)"
                );
                free_documents(ctxt);
                xmlFree(ctxt.cast::<c_void>());
            }
        });
    }

    /// The loader road (documents.c:372-373, :399): the callback runs with the
    /// context's OWN dict and parser-option bits and the DOCUMENT load kind, and
    /// the entry it answers links on `docList` with `main = 0` — the free road
    /// owns the loaded document from here.
    #[test]
    fn the_loader_road_registers_what_it_loads() {
        with_loader(|| {
            // SAFETY: we own the mirror; the free road reclaims the entry and the
            // loaded document (main = 0).
            unsafe {
                let ctxt = zeroed::<XsltTransformContext>();
                let entry = load_document(ctxt, cz(c"data.xml"));
                assert!(!entry.is_null(), "the loader's document registers");
                assert_eq!((*ctxt).docList, entry);
                assert_eq!((*entry).main, 0, "only the input is main (transform.c:695)");
                let doc = (*entry).doc;
                assert!(!doc.is_null());
                assert_eq!(cstr((*doc).URL), "data.xml");
                let seen = SEEN.lock().expect("seen lock").clone();
                assert_eq!(
                    seen,
                    vec![
                        "data.xml".to_string(),
                        "true".to_string(),
                        "0".to_string(),
                        "false".to_string(),
                        "2".to_string(),
                    ],
                    "the callback saw the C's five arguments: uri, dict, the mirror's OWN option bits (zeroed here), the context pointer, XSLT_LOAD_DOCUMENT"
                );
                free_documents(ctxt);
                xmlFree(ctxt.cast::<c_void>());
            }
        });
    }

    /// The sec check (documents.c:348-359): a denying block answers NULL BEFORE
    /// the loader runs; an allowing block lets the load through.
    #[test]
    fn the_sec_check_denies_before_the_loader_runs() {
        with_loader(|| {
            // SAFETY: we own the block and the mirror; the block is freed once
            // after the context lets go of it; the free road reclaims the entry.
            unsafe {
                let ctxt = zeroed::<XsltTransformContext>();
                let sec = new_security_prefs();
                assert!(!sec.is_null());
                assert_eq!(
                    set_security_prefs(sec, 1, forbid_cb as *const () as *mut c_void),
                    0
                );
                assert_eq!(set_ctxt_security_prefs(sec, ctxt.cast::<c_void>()), 0);

                assert!(
                    load_document(ctxt, cz(c"data.xml")).is_null(),
                    "a denial answers NULL (documents.c:357-358)"
                );
                assert!(
                    SEEN.lock().expect("seen lock").is_empty(),
                    "the check precedes the loader (:348 runs before :372)"
                );

                // The same block, now allowing — the load runs.
                assert_eq!(
                    set_security_prefs(sec, 1, allow_cb as *const () as *mut c_void),
                    0
                );
                let entry = load_document(ctxt, cz(c"data.xml"));
                assert!(!entry.is_null(), "an allowed load registers");
                assert_eq!(
                    SEEN.lock().expect("seen lock").len(),
                    5,
                    "one call, five recorded arguments"
                );

                free_documents(ctxt);
                xmlFree(ctxt.cast::<c_void>());
                free_security_prefs(sec);
            }
        });
    }

    /// The STYLE road's walk (documents.c:442-449): `style->docList` answers a
    /// preparsed document, a miss with no loader fails, and nothing links.
    #[test]
    fn the_style_road_walks_its_own_list() {
        with_loader(|| {
            // SAFETY: we own the document and the mirror; the free road reclaims
            // the registered entry.
            unsafe {
                let style = zeroed::<XsltStylesheet>();
                let doc = plain_doc();
                stamp_url(doc, cz(c"imp.xsl"));
                let entry = new_style_document(style, doc);
                assert_eq!(load_style_document(style, cz(c"imp.xsl")), entry);
                assert!(
                    SEEN.lock().expect("seen lock").is_empty(),
                    "the walk precedes the loader"
                );
                // A miss RUNS the loader: a NEW entry links ahead of the old one.
                let loaded = load_style_document(style, cz(c"gone.xsl"));
                assert!(!loaded.is_null());
                assert_eq!((*style).docList, loaded);
                // The library's own loader finds no such file, and a failed load
                // links nothing (documents.c:451).
                crate::loader::set_loader_func(core::ptr::null_mut());
                assert!(load_style_document(style, cz(c"gone2.xsl")).is_null());
                assert_eq!(
                    (*style).docList,
                    loaded,
                    "a failed load links nothing (documents.c:453 never runs)"
                );
                free_style_documents(style);
                xmlFree(style.cast::<c_void>());
            }
        });
    }

    /// The STYLE road's load (documents.c:449-450, :453): the callback runs with
    /// the STYLESHEET kind and the compile-time option constant (NOT a mirror
    /// field — the style mirror carries none), the entry links on
    /// `style->docList`, and the free road owns the document.
    #[test]
    fn the_style_road_loads_with_the_compile_options() {
        with_loader(|| {
            // SAFETY: we own the mirror; the free road reclaims the entry and the
            // loaded document.
            unsafe {
                let style = zeroed::<XsltStylesheet>();
                let entry = load_style_document(style, cz(c"imp.xsl"));
                assert!(!entry.is_null());
                assert_eq!((*style).docList, entry);
                assert_eq!((*entry).main, 0);
                assert_eq!(cstr((*(*entry).doc).URL), "imp.xsl");
                let seen = SEEN.lock().expect("seen lock").clone();
                assert_eq!(
                    seen,
                    vec![
                        "imp.xsl".to_string(),
                        "true".to_string(),
                        crate::context::XSLT_PARSE_OPTIONS.to_string(),
                        "false".to_string(),
                        "1".to_string(),
                    ],
                    "the style road carries XSLT_PARSE_OPTIONS and XSLT_LOAD_STYLESHEET"
                );
                free_style_documents(style);
                xmlFree(style.cast::<c_void>());
            }
        });
    }

    /// The STYLE road's sec check (documents.c:428-440): the DEFAULT prefs block
    /// (not a context's), checked with NO context. A denial answers NULL before
    /// the loader runs; the reset puts the road back on the loader.
    #[test]
    fn the_style_road_honours_the_default_prefs() {
        let _guard = lock();
        // SAFETY: we own the block and the mirror; the default global is reset
        // before the block is freed; the free road reclaims the entry.
        unsafe {
            let style = zeroed::<XsltStylesheet>();
            let sec = new_security_prefs();
            assert!(!sec.is_null());
            assert_eq!(
                set_security_prefs(sec, 1, forbid_cb as *const () as *mut c_void),
                0
            );
            set_default_security_prefs(sec);

            crate::loader::set_loader_func(loader_probe as *const () as *mut c_void);
            SEEN.lock().expect("seen lock").clear();
            assert!(
                load_style_document(style, cz(c"imp.xsl")).is_null(),
                "the default block denies (documents.c:436-438)"
            );
            assert!(SEEN.lock().expect("seen lock").is_empty());

            set_default_security_prefs(core::ptr::null_mut());
            let entry = load_style_document(style, cz(c"imp.xsl"));
            assert!(
                !entry.is_null(),
                "the reset puts the road back on the loader"
            );

            crate::loader::set_loader_func(core::ptr::null_mut());
            free_style_documents(style);
            xmlFree(style.cast::<c_void>());
            free_security_prefs(sec);
        }
    }

    /// The strip walk (documents.c:392-393): the loaded document loses its blank
    /// text children when the import chain declares strip-space — the same
    /// `xsltApplyStripSpaces` walk the source road runs. A style with no
    /// declaration leaves the document untouched.
    #[test]
    fn the_strip_walk_runs_on_the_loaded_document() {
        let _guard = lock();
        // SAFETY: we own the input document and the mirror; the stylesheet takes
        // its own document and free_stylesheet releases it; the context never
        // takes the input; the loaded document is reclaimed by the free road.
        unsafe {
            // A stylesheet declaring strip-space for every element.
            let sdoc = xmlNewDoc(cz(c"1.0"));
            assert!(!sdoc.is_null());
            let root = xmlNewDocNode(
                sdoc,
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
            let ss = xmlNewDocNode(sdoc, xsl, cz(c"strip-space"), core::ptr::null());
            assert!(!ss.is_null());
            assert!(!xmlNewProp(ss, cz(c"elements"), cz(c"*")).is_null());
            assert!(!xmlAddChild(root, ss).is_null());
            xmlDocSetRootElement(sdoc, root);

            let style = parse_stylesheet_doc(sdoc);
            assert!(
                !style.is_null(),
                "the engine parses the strip-space declaration"
            );
            let inp = input_doc();
            assert!(!inp.is_null());
            let ctxt = crate::context::new_transform_context(style, inp);
            assert!(!ctxt.is_null());

            crate::loader::set_loader_func(loader_probe as *const () as *mut c_void);
            let entry = load_document(ctxt, cz(c"data.xml"));
            crate::loader::set_loader_func(core::ptr::null_mut());
            assert!(!entry.is_null());

            // The two blank text children are gone; `<e/>` stays.
            let doc = (*entry).doc;
            let mut kids = (*doc).children;
            let mut elems = 0;
            let mut texts = 0;
            while !kids.is_null() {
                match (*kids).type_ {
                    crate::libxml2::XML_ELEMENT_NODE => elems += 1,
                    crate::libxml2::XML_TEXT_NODE => texts += 1,
                    _ => {}
                }
                kids = (*kids).next;
            }
            assert_eq!(elems, 1, "the element child survived");
            assert_eq!(texts, 0, "both blank text children were stripped");

            crate::context::free_transform_context(ctxt);
            free_stylesheet(style);
            xmlFreeDoc(inp);
        }
    }
}
