//! The SAVE link of the parse → context → apply → save → free chain: `xsltSaveResultToString` +
//! `xsltSaveResultToFile`.
//!
//! The host owns every tree that crosses the boundary, so the save road
//! PULLS the host's result document back into a fresh arena tree with
//! [`copy_content`], serializes it with the VERIFIED serializer
//! ([`safexslt::pipeline::save_result`] — the SAME dispatch the CLI runs, so the
//! two can never drift apart), and writes the bytes into a libxml2 output
//! buffer. We never call `*Dump*` (the gate bans it, and serialization is
//! safexslt's job).
//!
//! The encoder is NULL on every buffer: libxslt resolves one with
//! `xmlFindCharEncodingHandler` for `style->encoding` (xsltutils.c:1794-1804),
//! but our `transcode_output` (verified == libxml2's encoder behaviour)
//! already converted the bytes, so a NULL-encoder buffer holding pre-transcoded
//! bytes is byte-identical. With a NULL encoder `buf->conv` is NULL, so
//! 2.11.9's `xmlOutputBufferGetContent`/`GetSize` — which read `out->buffer`
//! directly — match libxslt's ToString else-branch (xsltutils.c:1897-1908).
//!
//! The DTD of the result document counts, not the ids of the stylesheet: a run has put one there (transform.c:6137-6160),
//! and the host may have changed it or built the whole document.

use core::ffi::{c_char, c_int, c_void};

use std::ffi::CStr;

use safexslt::compile::OutputSettings;
use safexslt::pipeline::{save_result, save_result_serialized};
use safexslt::serialize::{HostDocument, HtmlDoctype};

use crate::copyin::copy_content;
use crate::libxml2::{
    XML_CDATA_SECTION_NODE, XML_COMMENT_NODE, XML_DTD_NODE, XML_ELEMENT_NODE, XML_ENTITY_DECL,
    XML_ENTITY_NODE, XML_ENTITY_REF_NODE, XML_HTML_DOCUMENT_NODE, XML_PI_NODE, XML_TEXT_NODE,
    XmlChar, XmlDoc, XmlDtd, XmlNode, XmlOutputBuffer, xmlAllocOutputBuffer, xmlOutputBufferClose,
    xmlOutputBufferCreateFd, xmlOutputBufferCreateFile, xmlOutputBufferCreateFilename,
    xmlOutputBufferFlush, xmlOutputBufferGetContent, xmlOutputBufferGetSize, xmlOutputBufferWrite,
    xmlStrndup,
};
use crate::libxslt::XsltStylesheet;
use crate::stylesheet::{lookup_engine, next_import};

/// A mirror string (`*mut XmlChar`) as a Rust string; `None` for the NULL pointer
/// libxslt writes for an unset field (xslt.c:1205-1210 leaves them NULL).
///
/// # Safety
///
/// `p` is NULL or points at a NUL-terminated string the stylesheet mirror owns
/// for the whole call (our parse xmlStrdup's it, stylesheet.rs:511-517, or the
/// host set it).
unsafe fn mirror_str(p: *mut XmlChar) -> Option<String> {
    if p.is_null() {
        return None;
    }
    // SAFETY: covered by the contract above.
    unsafe {
        Some(
            CStr::from_ptr(p as *const c_char)
                .to_string_lossy()
                .into_owned(),
        )
    }
}

/// A three-state output flag (`-1` unset / `0` no / `1` yes) as an `Option<bool>`.
///
/// libxslt's `XSLT_GET_IMPORT_INT` (imports.h) treats `-1` as "unset" and walks
/// the import chain; `0`/`1` are the only valid values (the compile validates
/// them, xslt.c:1277-1293). Any other value answers `None` — unreachable for a
/// mirror our parse filled (stylesheet.rs:519-521) or a host following the spec.
fn tri_mirror(v: c_int) -> Option<bool> {
    match v {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

/// The output settings of a stylesheet (`XSLT_GET_IMPORT_PTR` and `XSLT_GET_IMPORT_INT`, imports.h:27-46): each is the
/// first one that is set in the stylesheet and its imports. They are read from the host's structures, because a host may
/// change or reset them after the stylesheet was compiled. The namespace of the method is the stylesheet's own.
///
/// # Safety
///
/// `style` is NULL or a live stylesheet.
pub(crate) unsafe fn composed_output(style: *mut XsltStylesheet) -> OutputSettings {
    let mut output = lookup_engine(style)
        .map(|engine| engine.effective_output())
        .unwrap_or_default();
    let mut chain = Vec::new();
    let mut next = style;
    while !next.is_null() {
        chain.push(next);
        // SAFETY: the imports live as long as the stylesheet.
        next = unsafe { next_import(next) };
    }
    let text = |field: fn(&XsltStylesheet) -> *mut XmlChar| {
        // SAFETY: as above; the field is NULL or a string of the stylesheet.
        chain
            .iter()
            .find_map(|&style| unsafe { mirror_str(field(&*style)) })
    };
    let flag = |field: fn(&XsltStylesheet) -> c_int| {
        // SAFETY: as above.
        let mut values = chain.iter().map(|&style| unsafe { field(&*style) });
        tri_mirror(values.find(|&value| value != -1)?)
    };
    output.method = text(|style| style.method.cast());
    output.encoding = text(|style| style.encoding.cast());
    output.version = text(|style| style.version.cast());
    output.doctype_public = text(|style| style.doctypePublic.cast());
    output.doctype_system = text(|style| style.doctypeSystem.cast());
    output.indent = flag(|style| style.indent);
    output.omit_xml_declaration = flag(|style| style.omitXmlDeclaration);
    output.standalone = flag(|style| style.standalone);
    // SAFETY: as above.
    output.method_uri = chain
        .first()
        .and_then(|&style| unsafe { mirror_str((*style).methodURI) });
    output
}

/// The declaration version (xsltutils.c:1665-1670): the RESULT document's own
/// `version` field, `"1.0"` when NULL. libxslt's transform sets it to
/// `style->version` via `xmlNewDoc` (transform.c:5986); a host-built result doc
/// may carry its own.
///
/// # Safety
///
/// `result` is a live document the caller owns.
unsafe fn decl_version(result: *mut XmlDoc) -> String {
    // SAFETY: `result` is live; `version` is NULL or a NUL-terminated string the
    // doc owns.
    unsafe {
        let v = (*result).version;
        if v.is_null() {
            "1.0".to_string()
        } else {
            CStr::from_ptr(v as *const c_char)
                .to_string_lossy()
                .into_owned()
        }
    }
}

/// The methodURI gate (xsltutils.c:1578-1584): the PRINCIPAL's OWN `methodURI`/
/// `method`, read DIRECTLY (NOT the import chain — :1578-1580 are plain field
/// reads, before the `XSLT_GET_IMPORT` walk at :1588). A prefixed method that is
/// not `"xhtml"` is "unknown output method" → nothing written. An import-only
/// prefixed method does NOT trip it (the principal's field is NULL), and
/// method `"xhtml"` never trips it.
///
/// # Safety
///
/// `style` is NULL or a live mirror the caller owns.
unsafe fn method_uri_gate(style: *mut XsltStylesheet) -> bool {
    // SAFETY: the mirror pointers are NULL or live strings.
    let refused = unsafe {
        mirror_str((*style).methodURI).is_some()
            && mirror_str((*style).method).as_deref() != Some("xhtml")
    };
    if refused {
        crate::errhook::raise_libxslt_text(b"xsltSaveResultTo : unknown output method\n");
    }
    refused
}

/// What the serializer reads off the document itself.
///
/// # Safety
///
/// `result` is a live document.
unsafe fn host_document(result: *mut XmlDoc) -> HostDocument {
    let mut host = HostDocument::default();
    // SAFETY: the contract above.
    unsafe {
        host.encoding = mirror_str((*result).encoding.cast_mut());
        let subset = (*result).intSubset;
        if !subset.is_null() {
            host.subset = Some(HtmlDoctype {
                name: mirror_str((*subset).name.cast_mut()).unwrap_or_default(),
                public: mirror_str((*subset).ExternalID.cast_mut()),
                system: mirror_str((*subset).SystemID.cast_mut()),
            });
        }
        let (mut child, mut before) = ((*result).children, 0);
        while !child.is_null() {
            match (*child).type_ {
                XML_DTD_NODE => {
                    let text = crate::dtdtext::dtd_text(child.cast::<XmlDtd>());
                    host.doctypes.push((before, text));
                }
                XML_ELEMENT_NODE
                | XML_TEXT_NODE
                | XML_CDATA_SECTION_NODE
                | XML_ENTITY_REF_NODE
                | XML_PI_NODE
                | XML_COMMENT_NODE => before += 1,
                _ => {}
            }
            child = (*child).next;
        }
    }
    host
}

/// The text method (xsltutils.c:1616-1655): the walk also goes into a DTD, where an entity can have text.
///
/// # Safety
///
/// `result` and `style` are live.
unsafe fn all_text(result: *mut XmlDoc, style: *mut XsltStylesheet) -> Vec<u8> {
    let mut out = Vec::new();
    // SAFETY: the contract above.
    unsafe {
        let mut cur = (*result).children;
        while !cur.is_null() {
            if (*cur).type_ == XML_TEXT_NODE && !(*cur).content.is_null() {
                out.extend_from_slice(CStr::from_ptr((*cur).content.cast()).to_bytes());
            }
            // The children of a text node or a comment are never set, and the first fields of a DTD and its
            // declarations are those of a node.
            let child = (*cur).children;
            if !child.is_null()
                && !matches!(
                    (*child).type_,
                    XML_ENTITY_DECL | XML_ENTITY_REF_NODE | XML_ENTITY_NODE
                )
            {
                cur = child;
                continue;
            }
            while (*cur).next.is_null() {
                cur = (*cur).parent;
                if cur.is_null() || core::ptr::eq(cur.cast(), (*style).doc) {
                    return out;
                }
            }
            cur = (*cur).next;
        }
    }
    out
}

/// The settings for saving `result`: without a method, the type of the document decides (xsltutils.c:1592-1593).
///
/// # Safety
///
/// `result` and `style` are live.
unsafe fn save_settings(result: *mut XmlDoc, style: *mut XsltStylesheet) -> OutputSettings {
    // SAFETY: the contract above.
    let (mut output, kind) = unsafe { (composed_output(style), (*result).type_) };
    if output.method.is_none() && kind == XML_HTML_DOCUMENT_NODE {
        output.method = Some(String::from("html"));
    }
    output
}

/// xsltutils.c:1574-1575 — the first child is a DTD with no sibling (the
/// "empty result" shape `xsltSaveResultTo` answers 0 for).
///
/// # Safety
///
/// `children` is a live node list head the caller owns.
unsafe fn dtd_only(children: *mut XmlNode) -> bool {
    // SAFETY: `children` is live.
    unsafe { (*children).type_ == XML_DTD_NODE && (*children).next.is_null() }
}

/// The shared core — `xsltSaveResultTo` (xsltutils.c:1563-1725) down to the
/// parts our architecture carries. Pull the host result back into the arena,
/// serialize with the verified serializer, write the bytes into `buf`. Returns
/// the bytes written (libxslt's `buf->written - base`, :1724) or -1.
///
/// # Safety
///
/// `buf` is a live output buffer, `result` a live document, `style` a live mirror
/// — all owned by the caller for the whole call.
unsafe fn save_into_buffer(
    buf: *mut c_void,
    result: *mut XmlDoc,
    style: *mut XsltStylesheet,
) -> c_int {
    // xsltutils.c:1571-1572 — NULL guards.
    if buf.is_null() || result.is_null() || style.is_null() {
        return -1;
    }
    // SAFETY: `result`/`style`/`buf` are live (covered by the contract).
    unsafe {
        // xsltutils.c:1573-1576 — an EMPTY result writes ZERO bytes: no children,
        // or a DTD-only child with no sibling.
        let children = (*result).children;
        if children.is_null() {
            return 0;
        }
        let output = save_settings(result, style);
        if dtd_only(children) {
            // The buffer's encoder has written its byte order mark by then (xmlIO.c:2390).
            let mark = safexslt::serialize::transcode_output(b"", output.encoding.as_deref());
            xmlOutputBufferWrite(buf, mark.len() as c_int, mark.as_ptr().cast::<c_char>());
            return 0;
        }
        if method_uri_gate(style) {
            return -1;
        }
        // Pull the host result back into the arena and serialize with the
        // VERIFIED serializer. copy-IN only READS the doc.
        let bytes = if output.method.as_deref() == Some("text") {
            safexslt::serialize::transcode_output(
                &all_text(result, style),
                output.encoding.as_deref(),
            )
        } else {
            let Some(mut copied) = copy_content(result) else {
                return -1;
            };
            let version = decl_version(result);
            let host = Some(host_document(result));
            save_result(&mut copied, &output, &version, host)
        };
        // xsltutils.c:1623/1724 — write the bytes; WriteString's return is
        // ignored by libxslt, and a fresh NULL-encoder buffer accepts everything,
        // so the bytes written ARE the return value.
        xmlOutputBufferWrite(buf, bytes.len() as c_int, bytes.as_ptr().cast::<c_char>());
        bytes.len() as c_int
    }
}

/// `xsltSaveResultTo` (xsltutils.c:1563-1725) — the BUFFER form: the caller's own
/// `_xmlOutputBuffer`. Unlike [`save_into_buffer`] (the transcode road for
/// ToFile/ToFilename/ToFd/ToString, whose buffers WE create NULL-encoded), this
/// writes the serializer's bytes UNTRANSCODED into the CALLER's buffer: libxslt's
/// `xmlNodeDumpOutput` writes the tree's UTF-8 and `xmlOutputBufferWrite` transcodes
/// only when the buffer carries an encoder — so the caller's buffer does the
/// transcoding, and pre-transcoding here would double it. The return is
/// `buf->written - base` (xsltutils.c:1586/1724), read AFTER the flush because
/// `written` only advances through the write-callback path (xmlIO.c:2655); a MEMORY
/// buffer never advances it, so the buf form answers 0 for one — libxslt's own
/// behavior. We do NOT close the buffer (the caller does — files.c:16).
///
/// # Safety
///
/// `buf` is a live output buffer the CALLER owns (and closes), `result` a live
/// document, `style` a live mirror.
pub unsafe fn save_result_to(
    buf: *mut c_void,
    result: *mut XmlDoc,
    style: *mut XsltStylesheet,
) -> c_int {
    // xsltutils.c:1571-1572 — NULL guards.
    if buf.is_null() || result.is_null() || style.is_null() {
        return -1;
    }
    // SAFETY: `buf`/`result`/`style` are live (contract above).
    unsafe {
        // xsltutils.c:1573-1576 — an EMPTY result writes ZERO bytes: no children, or
        // a DTD-only child with no sibling.
        let children = (*result).children;
        if children.is_null() || dtd_only(children) {
            return 0;
        }
        if method_uri_gate(style) {
            return -1;
        }
        // xsltutils.c:1586 — `base` is what was already written.
        let out = buf.cast::<XmlOutputBuffer>();
        let base = (*out).written;
        // Pull the host result back into the arena and serialize WITHOUT
        // transcoding — the caller's buffer transcodes when it carries an encoder.
        let output = save_settings(result, style);
        let bytes = if output.method.as_deref() == Some("text") {
            all_text(result, style)
        } else {
            let Some(mut copied) = copy_content(result) else {
                return -1;
            };
            let version = decl_version(result);
            let host = Some(host_document(result));
            save_result_serialized(&mut copied, &output, &version, host)
        };
        xmlOutputBufferWrite(buf, bytes.len() as c_int, bytes.as_ptr().cast::<c_char>());
        // xsltutils.c:1623/1724 — flush at the end of the arm; `written` counts only
        // what reached the I/O channel, so the return reads it AFTER the flush.
        xmlOutputBufferFlush(buf);
        (*out).written - base
    }
}

/// `xsltSaveResultToString` (xsltutils.c:1867-1912).
///
/// # Safety
///
/// `doc_txt_ptr`/`doc_txt_len` are out-parameters the caller owns (it frees the
/// string with `xmlFree`); `result` is a live document and `style` a pointer
/// `xsltParseStylesheetDoc` handed back and not yet freed.
pub unsafe fn save_result_to_string(
    doc_txt_ptr: *mut *mut XmlChar,
    doc_txt_len: *mut c_int,
    result: *mut XmlDoc,
    style: *mut XsltStylesheet,
) -> c_int {
    // libxslt writes `*doc_txt_ptr`/`*doc_txt_len` FIRST (:1873-1874) with NO
    // NULL guard — a NULL `result` would crash at :1875 (`result->children`). We
    // guard instead: a safe divergence the harness pins (-1 for the all-NULL
    // call, exports.rs's stub test). NULL out-params are rejected the same way.
    if doc_txt_ptr.is_null() || doc_txt_len.is_null() || result.is_null() || style.is_null() {
        return -1;
    }
    // SAFETY: the out-params are live writable slots the caller owns; `result`/
    // `style`/`buf` are live.
    unsafe {
        *doc_txt_ptr = core::ptr::null_mut();
        *doc_txt_len = 0;
        // xsltutils.c:1875-1876 — an EMPTY result: ptr stays NULL, len 0, return
        // 0. (NOTE: unlike SaveResultTo this has NO DTD-only check — a DTD-only
        // result falls into the buffer path and yields an EMPTY string.
        // Unreachable for us: copy-OUT never creates DTD nodes.)
        if (*result).children.is_null() {
            return 0;
        }
        // xsltutils.c:1878-1889 — a NULL-encoder buffer (transcode_output
        // replaces libxslt's encoder).
        let buf = xmlAllocOutputBuffer(core::ptr::null_mut());
        if buf.is_null() {
            return -1;
        }
        // xsltutils.c:1892 — the save's return is DISCARDED.
        save_into_buffer(buf, result, style);
        // xsltutils.c:1893-1909 — with a NULL encoder `buf->conv` is NULL, so
        // libxslt's else-branch reads `buf->buffer`; 2.11.9's GetContent/GetSize
        // read `out->buffer` directly — identical.
        let len = xmlOutputBufferGetSize(buf) as c_int;
        let content = xmlOutputBufferGetContent(buf);
        // SAFETY: `content` points at the buffer's NUL-terminated content for
        // `len` bytes; xmlStrndup copies it into a fresh allocation the caller
        // owns (frees with xmlFree).
        let ptr = xmlStrndup(content, len);
        *doc_txt_ptr = ptr;
        *doc_txt_len = len;
        // xsltutils.c:1910 — Close's return is discarded.
        xmlOutputBufferClose(buf);
        0
    }
}

/// `xsltSaveResultToFile` (xsltutils.c:1782-1811).
///
/// # Safety
///
/// `file` is NULL or a live `FILE *` the caller owns — NOT closed by us
/// (xsltutils.c:1778); `result` is a live document and `style` a pointer
/// `xsltParseStylesheetDoc` handed back and not yet freed.
pub unsafe fn save_result_to_file(
    file: *mut c_void,
    result: *mut XmlDoc,
    style: *mut XsltStylesheet,
) -> c_int {
    // xsltutils.c:1788-1789 — NULL guards.
    if file.is_null() || result.is_null() || style.is_null() {
        return -1;
    }
    // SAFETY: `file`/`result`/`style`/`buf` are live.
    unsafe {
        // xsltutils.c:1790-1791 — an EMPTY result returns 0 WITHOUT creating the
        // file/buffer. (NOTE: no DTD-only check here either — a DTD-only result
        // falls through and creates an EMPTY file. Unreachable for us.)
        if (*result).children.is_null() {
            return 0;
        }
        // xsltutils.c:1793-1804 — a NULL-encoder buffer (transcode_output
        // replaces libxslt's encoder). The FILE * rides through as
        // c_void (no mirror, like apply's `profile`).
        let buf = xmlOutputBufferCreateFile(file, core::ptr::null_mut());
        if buf.is_null() {
            return -1;
        }
        // xsltutils.c:1808 — the save's return is DISCARDED.
        save_into_buffer(buf, result, style);
        // xsltutils.c:1809-1810 — Close returns the bytes written to the FILE.
        xmlOutputBufferClose(buf)
    }
}

/// `xsltSaveResultToFilename` (xsltutils.c:1739-1766).
///
/// # Safety
///
/// `url` is NULL or a NUL-terminated path the caller owns; `result`/`style` as above. libxml2
/// creates the file; we do not close it beyond the buffer.
pub unsafe fn save_result_to_filename(
    url: *const c_char,
    result: *mut XmlDoc,
    style: *mut XsltStylesheet,
    compression: c_int,
) -> c_int {
    // xsltutils.c:1745-1746 — NULL guards.
    if url.is_null() || result.is_null() || style.is_null() {
        return -1;
    }
    // SAFETY: `url`/`result`/`style` are live (contract above).
    unsafe {
        // xsltutils.c:1748-1749 — an EMPTY result returns 0 WITHOUT creating the file
        // (NOTE: no DTD-only check here — a DTD-only result falls through and creates
        // an EMPTY file; unreachable for us, copy-OUT never creates DTD nodes).
        if (*result).children.is_null() {
            return 0;
        }
        // xsltutils.c:1755 — a NULL-encoder buffer (transcode_output replaces
        // libxslt's `xmlFindCharEncodingHandler` resolver).
        let buf = xmlOutputBufferCreateFilename(url, core::ptr::null_mut(), compression);
        if buf.is_null() {
            return -1;
        }
        // xsltutils.c:1762 — the save's return is DISCARDED.
        save_into_buffer(buf, result, style);
        // xsltutils.c:1764-1765 — Close returns the bytes written to the file.
        xmlOutputBufferClose(buf)
    }
}

/// `xsltSaveResultToFd` (xsltutils.c:1825-1852).
///
/// # Safety
///
/// `fd` is a file descriptor the caller owns (NOT closed by us beyond the buffer —
/// files.c:17 fcloses it); `result`/`style` as above.
pub unsafe fn save_result_to_fd(
    fd: c_int,
    result: *mut XmlDoc,
    style: *mut XsltStylesheet,
) -> c_int {
    // xsltutils.c:1831-1832 — fd < 0 or NULL result/style answers -1.
    if fd < 0 || result.is_null() || style.is_null() {
        return -1;
    }
    // SAFETY: `result`/`style` are live; `fd` is a valid descriptor (contract above).
    unsafe {
        // xsltutils.c:1834-1835 — an EMPTY result returns 0 WITHOUT writing.
        if (*result).children.is_null() {
            return 0;
        }
        // xsltutils.c:1841 — a NULL-encoder buffer (transcode_output replaces
        // libxslt's resolver).
        let buf = xmlOutputBufferCreateFd(fd, core::ptr::null_mut());
        if buf.is_null() {
            return -1;
        }
        // xsltutils.c:1848 — the save's return is DISCARDED.
        save_into_buffer(buf, result, style);
        // xsltutils.c:1850-1851 — Close returns the bytes written.
        xmlOutputBufferClose(buf)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apply::tests::lock;
    use crate::libxml2::{
        xmlAddChild, xmlDocSetRootElement, xmlFreeDoc, xmlNewDoc, xmlNewDocNode, xmlNewNs,
        xmlNewProp, xmlSetNs, xmlStrdup,
    };
    use crate::stylesheet::{free_stylesheet, parse_stylesheet_doc};

    fn cz(s: &CStr) -> *const XmlChar {
        s.as_ptr() as *const XmlChar
    }

    /// `<xsl:stylesheet version='1.0'><xsl:template match='/'><out/></xsl:template>
    /// </xsl:stylesheet>` — the smallest stylesheet that transforms to a known
    /// result (`<out/>`), assembled by hand because the parser is banned (gate).
    fn template_style_doc() -> *mut XmlDoc {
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
            (*doc).URL = xmlStrdup(cz(c"style.xsl")) as *const XmlChar;
            let tmpl = xmlNewDocNode(doc, xsl, cz(c"template"), core::ptr::null());
            assert!(!tmpl.is_null());
            assert!(!xmlNewProp(tmpl, cz(c"match"), cz(c"/")).is_null());
            assert!(!xmlAddChild(root, tmpl).is_null());
            let out = xmlNewDocNode(doc, core::ptr::null_mut(), cz(c"out"), core::ptr::null());
            assert!(!out.is_null());
            assert!(!xmlAddChild(tmpl, out).is_null());
            doc
        }
    }

    /// A minimal input document `<r/>`.
    fn input_doc() -> *mut XmlDoc {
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

    /// The bytes a host string holds (NULL → None).
    unsafe fn string_bytes(ptr: *mut XmlChar) -> Option<Vec<u8>> {
        if ptr.is_null() {
            return None;
        }
        // SAFETY: the pointer is a NUL-terminated string the caller owns.
        unsafe { Some(CStr::from_ptr(ptr as *const c_char).to_bytes().to_vec()) }
    }

    #[test]
    fn save_string_writes_the_xml_declaration_and_tree() {
        let _guard = lock();
        // SAFETY: we own every document for the whole call; the stylesheet takes
        // the style doc and free_stylesheet releases it; the input and
        // result docs are ours to free; the out-string is ours to free.
        unsafe {
            let style_doc = template_style_doc();
            let style = parse_stylesheet_doc(style_doc);
            assert!(!style.is_null());
            let input = input_doc();
            let res = crate::apply::apply_stylesheets(style, input, core::ptr::null());
            assert!(!res.is_null());
            let mut ptr: *mut XmlChar = core::ptr::null_mut();
            let mut len: c_int = -1;
            let rc = save_result_to_string(&mut ptr, &mut len, res, style);
            assert_eq!(rc, 0);
            assert_eq!(len, 29);
            assert_eq!(
                string_bytes(ptr),
                Some(b"<?xml version=\"1.0\"?>\n<out/>\n".to_vec())
            );
            // The xmlStrndup'd string is left to the process exit (a one-shot test
            // leak; xmlFree is not among our imports and the corpus manages its own).
            xmlFreeDoc(res);
            xmlFreeDoc(input);
            free_stylesheet(style);
        }
    }

    #[test]
    fn save_string_on_an_empty_result_answers_null_ptr_and_zero_len() {
        let _guard = lock();
        // SAFETY: an empty result doc (no root) has NULL children; the stylesheet
        // is a live registered mirror; the out-params are ours.
        unsafe {
            let style_doc = template_style_doc();
            let style = parse_stylesheet_doc(style_doc);
            assert!(!style.is_null());
            let empty = xmlNewDoc(cz(c"1.0"));
            assert!(!empty.is_null());
            let mut ptr: *mut XmlChar = core::ptr::null_mut();
            let mut len: c_int = -1;
            let rc = save_result_to_string(&mut ptr, &mut len, empty, style);
            assert_eq!(rc, 0);
            assert!(ptr.is_null());
            assert_eq!(len, 0);
            xmlFreeDoc(empty);
            free_stylesheet(style);
        }
    }

    #[test]
    fn save_string_rejects_null_arguments() {
        let _guard = lock();
        // SAFETY: NULL is exactly what the contract allows to be rejected.
        unsafe {
            let style_doc = template_style_doc();
            let style = parse_stylesheet_doc(style_doc);
            assert!(!style.is_null());
            let input = input_doc();
            let res = crate::apply::apply_stylesheets(style, input, core::ptr::null());
            assert!(!res.is_null());
            let mut ptr: *mut XmlChar = core::ptr::null_mut();
            let mut len: c_int = 0;
            assert_eq!(
                save_result_to_string(&mut ptr, &mut len, core::ptr::null_mut(), style),
                -1
            );
            assert_eq!(
                save_result_to_string(core::ptr::null_mut(), &mut len, res, style),
                -1
            );
            assert_eq!(
                save_result_to_string(&mut ptr, core::ptr::null_mut(), res, style),
                -1
            );
            xmlFreeDoc(res);
            xmlFreeDoc(input);
            free_stylesheet(style);
        }
    }

    #[test]
    fn save_file_rejects_null_arguments_and_an_empty_result() {
        let _guard = lock();
        // SAFETY: NULL is exactly what the contract allows to be rejected; the
        // empty-result and result/style-NULL paths all return before the FILE is
        // ever touched.
        unsafe {
            let style_doc = template_style_doc();
            let style = parse_stylesheet_doc(style_doc);
            assert!(!style.is_null());
            let input = input_doc();
            let res = crate::apply::apply_stylesheets(style, input, core::ptr::null());
            assert!(!res.is_null());
            // A non-null, aligned, never-dereferenced stand-in for a FILE *: every
            // case below returns before xmlOutputBufferCreateFile sees it.
            let dummy: *mut c_void = core::ptr::dangling_mut::<c_void>();
            // NULL file -> -1.
            assert_eq!(save_result_to_file(core::ptr::null_mut(), res, style), -1);
            // NULL result / style -> -1 (the dummy file is never dereferenced).
            assert_eq!(save_result_to_file(dummy, core::ptr::null_mut(), style), -1);
            assert_eq!(save_result_to_file(dummy, res, core::ptr::null_mut()), -1);
            // An empty result -> 0 WITHOUT creating the file (the children check
            // returns before xmlOutputBufferCreateFile).
            let empty = xmlNewDoc(cz(c"1.0"));
            assert!(!empty.is_null());
            assert_eq!(save_result_to_file(dummy, empty, style), 0);
            xmlFreeDoc(empty);
            xmlFreeDoc(res);
            xmlFreeDoc(input);
            free_stylesheet(style);
        }
    }

    #[test]
    fn save_buf_writes_and_answers_written_minus_base() {
        let _guard = lock();
        // SAFETY: we own every document for the whole call; the stylesheet takes the
        // style doc and free_stylesheet releases it; the buffers are ours to close.
        unsafe {
            let style_doc = template_style_doc();
            let style = parse_stylesheet_doc(style_doc);
            assert!(!style.is_null());
            let input = input_doc();
            let res = crate::apply::apply_stylesheets(style, input, core::ptr::null());
            assert!(!res.is_null());
            // A MEMORY buffer: no write callback, so `written` never advances and the
            // buf form answers 0 (libxslt's own behavior, xmlIO.c:2403-2487).
            let mem = xmlAllocOutputBuffer(core::ptr::null_mut());
            assert!(!mem.is_null());
            assert_eq!(save_result_to(mem, res, style), 0);
            xmlOutputBufferClose(mem);
            // A FILE buffer: `written` advances through the flush, so the return is the
            // bytes written, and they land in the file UNTRANSCODED (ASCII here).
            let path = std::env::temp_dir().join("safexslt-test-m43f-buf.xml");
            let cpath = std::ffi::CString::new(path.to_str().unwrap()).unwrap();
            let file = xmlOutputBufferCreateFilename(cpath.as_ptr(), core::ptr::null_mut(), 0);
            assert!(!file.is_null());
            let n = save_result_to(file, res, style);
            assert_eq!(n, 29);
            // save_result_to does NOT close the buffer (the caller does); the bytes sit
            // in the FILE*'s stdio buffer until Close fclose's it, so close BEFORE read.
            xmlOutputBufferClose(file);
            assert_eq!(
                std::fs::read(&path).unwrap(),
                b"<?xml version=\"1.0\"?>\n<out/>\n"
            );
            let _ = std::fs::remove_file(&path);
            xmlFreeDoc(res);
            xmlFreeDoc(input);
            free_stylesheet(style);
        }
    }

    #[test]
    fn save_buf_rejects_null_arguments_and_an_empty_result() {
        let _guard = lock();
        // SAFETY: NULL is exactly what the contract allows to be rejected; the
        // empty-result path returns before the buffer is ever dereferenced.
        unsafe {
            let style_doc = template_style_doc();
            let style = parse_stylesheet_doc(style_doc);
            assert!(!style.is_null());
            let input = input_doc();
            let res = crate::apply::apply_stylesheets(style, input, core::ptr::null());
            assert!(!res.is_null());
            // A non-null, aligned, never-dereferenced stand-in for a buffer *.
            let dummy: *mut c_void = core::ptr::dangling_mut::<c_void>();
            assert_eq!(save_result_to(core::ptr::null_mut(), res, style), -1);
            assert_eq!(save_result_to(dummy, core::ptr::null_mut(), style), -1);
            assert_eq!(save_result_to(dummy, res, core::ptr::null_mut()), -1);
            // An empty result -> 0 (no children) WITHOUT touching the buffer.
            let empty = xmlNewDoc(cz(c"1.0"));
            assert!(!empty.is_null());
            assert_eq!(save_result_to(dummy, empty, style), 0);
            xmlFreeDoc(empty);
            xmlFreeDoc(res);
            xmlFreeDoc(input);
            free_stylesheet(style);
        }
    }

    #[test]
    fn save_filename_writes_the_file_and_rejects_bad_arguments() {
        let _guard = lock();
        // SAFETY: we own every document; the temp paths are ours.
        unsafe {
            let style_doc = template_style_doc();
            let style = parse_stylesheet_doc(style_doc);
            assert!(!style.is_null());
            let input = input_doc();
            let res = crate::apply::apply_stylesheets(style, input, core::ptr::null());
            assert!(!res.is_null());
            // NULL url / result / style -> -1.
            assert_eq!(
                save_result_to_filename(core::ptr::null_mut(), res, style, 0),
                -1
            );
            assert_eq!(
                save_result_to_filename(c"o.xml".as_ptr(), core::ptr::null_mut(), style, 0),
                -1
            );
            assert_eq!(
                save_result_to_filename(c"o.xml".as_ptr(), res, core::ptr::null_mut(), 0),
                -1
            );
            // A real file: the bytes written, and the file holds them.
            let path = std::env::temp_dir().join("safexslt-test-m43f-name.xml");
            let cpath = std::ffi::CString::new(path.to_str().unwrap()).unwrap();
            assert_eq!(save_result_to_filename(cpath.as_ptr(), res, style, 0), 29);
            assert_eq!(
                std::fs::read(&path).unwrap(),
                b"<?xml version=\"1.0\"?>\n<out/>\n"
            );
            let _ = std::fs::remove_file(&path);
            // An empty result -> 0 WITHOUT creating the file.
            let empty = xmlNewDoc(cz(c"1.0"));
            assert!(!empty.is_null());
            let missing = std::env::temp_dir().join("safexslt-test-m43f-empty.xml");
            let cmissing = std::ffi::CString::new(missing.to_str().unwrap()).unwrap();
            assert_eq!(
                save_result_to_filename(cmissing.as_ptr(), empty, style, 0),
                0
            );
            assert!(!missing.exists());
            xmlFreeDoc(empty);
            // A bad dir -> -1 (CreateFilename fails).
            let bad = std::ffi::CString::new("no/such/dir/x.xml").unwrap();
            assert_eq!(save_result_to_filename(bad.as_ptr(), res, style, 0), -1);
            xmlFreeDoc(res);
            xmlFreeDoc(input);
            free_stylesheet(style);
        }
    }

    #[test]
    fn save_fd_rejects_bad_arguments() {
        let _guard = lock();
        // SAFETY: NULL is exactly what the contract allows to be rejected; the real fd
        // path is exercised by the capi/files difftest (o4.xml).
        unsafe {
            let style_doc = template_style_doc();
            let style = parse_stylesheet_doc(style_doc);
            assert!(!style.is_null());
            assert_eq!(save_result_to_fd(-1, core::ptr::null_mut(), style), -1);
            assert_eq!(save_result_to_fd(0, core::ptr::null_mut(), style), -1);
            assert_eq!(
                save_result_to_fd(0, core::ptr::null_mut(), core::ptr::null_mut()),
                -1
            );
            free_stylesheet(style);
        }
    }

    #[test]
    fn tri_mirror_maps_the_three_states() {
        assert_eq!(tri_mirror(-1), None);
        assert_eq!(tri_mirror(0), Some(false));
        assert_eq!(tri_mirror(1), Some(true));
        assert_eq!(tri_mirror(7), None);
    }

    #[test]
    fn composed_output_prefers_the_mirror_over_the_engine() {
        let _guard = lock();
        // SAFETY: the style is a live registered mirror; a host override lands on
        // the mirror and wins over the engine's compiled output.
        unsafe {
            let style_doc = template_style_doc();
            let style = parse_stylesheet_doc(style_doc);
            assert!(!style.is_null());
            // The default stylesheet carries no method/indent: the mirror leaves
            // them unset and the engine's compiled output (also unset) answers.
            let out = composed_output(style);
            assert_eq!(out.method, None);
            assert_eq!(out.indent, None);
            // A host override (style_fields.c's pattern) wins.
            (*style).method = xmlStrdup(cz(c"text"));
            (*style).indent = 0;
            let out = composed_output(style);
            assert_eq!(out.method.as_deref(), Some("text"));
            assert_eq!(out.indent, Some(false));
            free_stylesheet(style);
        }
    }
}
