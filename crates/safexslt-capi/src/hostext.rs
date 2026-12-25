//! The HOST-EXTENSION hook — the ext-ELEMENT dispatch's CAPI half.
//!
//! libxslt reaches a marked extension element the native EXSLT registry does not
//! know through `xsltExtElementLookup` and calls the registered C callback with
//! `ctxt->insert` exposed (transform.c:2874-2906):
//!
//! ```c
//! ctxt->insert = insert;                        /* :2893 */
//! function(ctxt, contextNode, cur, cur->psvi);  /* :2895 */
//! ctxt->insert = oldInsert;                     /* :2902 */
//! ```
//!
//! The engine cannot do that itself, because it knows nothing of the C library's
//! registries, so `TransformContext` has a [`HostExtHook`] and consults it at exactly
//! that point. This module builds the closure that every run installs:
//!
//! * **resolution** — the same lookup libxslt's dispatch runs
//!   (extensions.c:1706-1724): the ctx-local table [`crate::extreg::
//!   lookup_context_element`] FIRST (keyed by the run's parked mirror context,
//!   :1714-1719 — the road a host's `XSLTExtension` registration rides), then the
//!   module registry [`crate::extreg::lookup_element`] (:1721), both over (the
//!   element's LOCAL name, its ns URI). A MISS in both answers `None`, which
//!   leaves the engine's fallback/error road UNCHANGED.
//! * **the callback's arguments** — libxslt hands the C `ctxt`, `contextNode`,
//!   `cur` and `cur->psvi`. The engine knows arena ids, so each becomes a HOST
//!   pointer here:
//!   * `ctxt` is the run's C-side MIRROR context, parked on this thread
//!     ([`crate::live::park_mirror_ctxt`]). No run parked one → the
//!     dispatch cannot call anything, and `None` keeps the fallback road.
//!   * `contextNode` is the walk's arena context node, mapped through the INPUT
//!     doc's copy-IN FORWARD table — the owned `Arc<Vec<usize>>` capture. A node
//!     the table does not carry (a `document()` fragment's node, or an id outside
//!     the copied input) answers NULL: a recorded divergence, since libxslt's
//!     `ctxt->node` is always a node of the host's own tree.
//!   * `inst` is the STYLE node, mapped through the stylesheet's OWN forward table
//!     ([`stylesheet_host_node`]).
//!   * the 4th argument is `xsltExtMarker` — a STATIC of ours, see [`EXT_MARKER`].
//! * **the exposure** — `(*ctxt).insert` becomes the twin of the engine's CURRENT
//!   insert ([`crate::live::exposed_insert`], the forward road) and is restored
//!   after the call (transform.c:2902). That is the node the callback writes
//!   under (`ext_element.c:5` `xmlNewChild(old = c->insert, ...)`).
//! * **the state sync** — the C's callback returns `void`, so a host that stops
//!   the run (`ext_element.c:12`'s `c->state = XSLT_STATE_STOPPED`) leaves the
//!   state assignment as the ONLY signal. [`TransformContext::note_host_stopped`]
//!   raises the walk's Cell AND the run's FINAL slot state, and the
//!   hook answers `Some(Ok(()))` — the C unwinds NOTHING, it falls into the
//!   `skip_children:` state test (transform.c:2993-3002).
//!
//! The hook IS installed on every run: apply.rs keeps the input's forward
//! table, parks the mirror context and passes both closures (this module's
//! [`build`] and [`build_lookup`]) through the engine's parameters.

use std::ffi::CString;
use std::sync::Arc;

use core::ffi::{c_int, c_void};

use safexslt::Error;
use safexslt::runtime::{HostExtHook, HostExtLookupHook, TransformContext};
use safexslt::tree::NodeId;

use crate::libxml2::XmlNode;
use crate::libxml2::XmlXPathContext;
use crate::libxslt::XsltTransformContext;
use crate::pump::PumpEnd;
use crate::stylesheet::stylesheet_host_node;

/// libxslt's `xsltTransformFunction` (xsltinternals.h:406-409) — the shape of the
/// callback an extension element's registration carries: `void`, four pointer
/// arguments (`ctxt`, `node`, `inst`, `comp`).
type XsltTransformFunction =
    unsafe extern "C" fn(*mut XsltTransformContext, *mut XmlNode, *mut XmlNode, *mut c_void);

/// The 4th argument's stand-in for `xsltExtMarker` (preproc.c:48 —
/// `const xmlChar *xsltExtMarker = (const xmlChar *) "Extension Element"`).
///
/// WHY OUR OWN STATIC AND NOT libxslt's pointer: the real marker lives in
/// libxslt's data segment, so a host callback that COMPARED against it across the
/// DLL boundary would compare against a different address and always miss. The
/// engine's dispatch has ALREADY decided the element is marked (the `psvi ==
/// xsltExtMarker` arm, transform.c:2837), so the value is opaque to every caller:
/// the registered callbacks in the wild ignore it (`ext_element.c`'s `el_wrap`/
/// `el_stop`/`el_data` all take `(void)comp`) or pass it on to
/// `xsltApplyOneTemplate`, whose `templ`/`params` arms are unused. A
/// NUL-terminated string of the same CONTENT is the closest sound value.
static EXT_MARKER: [u8; 18] = *b"Extension Element\0";

/// Build the hook the capi installs on every run.
///
/// `input_hosts` is the copied INPUT document's copy-IN FORWARD table as owned
/// `usize`s (the shape — a raw pointer is not `Send`, and the closure rides
/// the deep-stack worker): `input_hosts[i]` is the host `xmlNodePtr` that became
/// arena node `i` of the input, index 0 being the host `xmlDoc` itself (its first
/// fields are a `_xmlNode`'s, tree.h:553).
///
/// `input_doc_id` is that document's [`DocId`] — the guard on the `contextNode`
/// mapping: a node of ANOTHER document (a `document()` fragment) has no host
/// counterpart in this table, and indexing it would hand the callback a FOREIGN
/// pointer. Such a node answers NULL (a recorded divergence).
///
/// The closure captures nothing but these two, so it stays `Send + Sync` (the bound); everything
/// else it reads comes off [`crate::live`]'s parks, which run
/// on the SAME worker thread the hook is consulted from.
pub fn build(input_hosts: Arc<Vec<usize>>, input_doc_id: u32, pump: Arc<PumpEnd>) -> HostExtHook {
    Arc::new(
        move |ctx: &TransformContext<'_>, context_node: NodeId, cur: NodeId, href: &str| {
            let input = (input_hosts.as_slice(), input_doc_id);
            host_ext_dispatch(ctx, input, &pump, context_node, cur, href)
        },
    )
}

/// The SECOND hook: the registry answer [`element-available()`] reads.
///
/// libxslt's `xsltElementAvailableFunction` answers through
/// `xsltExtElementLookup(tctxt, name, nsURI)` (functions.c:983) — the SAME lookup
/// the dispatch runs (extensions.c:1706-1724) — so a HOST-registered element must
/// answer TRUE. The engine cannot read this registry (rule 2), so the answer rides
/// on this closure over [`crate::extreg::lookup_element`], the twin of
/// `xsltExtModuleElementLookup` (extensions.c:1736-1767).
///
/// The closure captures nothing, so it stays `Send + Sync` (the bound); the
/// registry it reads is the capi's own process-global one (the lookup does
/// not read its context).
pub fn build_lookup() -> HostExtLookupHook {
    Arc::new(|name: &str, href: &str| {
        // extensions.c:1714-1719 — the ctx-local table FIRST (the C's lookup reads
        // it before the module registry), keyed by the run's parked mirror context;
        // then :1721 the module registry.
        let in_context = unsafe { crate::live::mirror_ctxt() }
            .map(|c| {
                crate::extreg::lookup_context_element(c as usize, name.as_bytes(), href.as_bytes())
                    .is_some()
            })
            .unwrap_or(false);
        in_context || lookup_transform(name, href).is_some()
    })
}

/// The hook's body — one ext element, resolved and dispatched exactly the way
/// transform.c:2874-2906 does. Split out of [`build`] so the closure stays a thin
/// adapter and the road reads top to bottom.
fn host_ext_dispatch(
    ctx: &TransformContext<'_>,
    (input_hosts, input_doc_id): (&[usize], u32),
    pump: &PumpEnd,
    context_node: NodeId,
    cur: NodeId,
    href: &str,
) -> Option<Result<(), Error>> {
    // transform.c:2838-2839 — `xsltExtElementLookup(ctxt, cur->name, cur->ns->href)`:
    // the LOCAL name (libxslt splits a QName at parse, and so does our parser) and
    // the element's ns URI, which the engine hands down.
    let name = ctx.style.doc.get(cur).name.clone();
    // Gap (a)'s reader: the run's OWN mirror context, parked on this thread by
    // apply.rs. No run — nothing to hand the callback as `ctxt`, and no context
    // table to read either (registrations only ride the capi).
    // SAFETY: the contract on [`crate::live::mirror_ctxt`] — the pointer was parked
    // by a live run and cleared before its context dies; the hook runs on that same
    // worker thread.
    let mirror = unsafe { crate::live::mirror_ctxt() };
    // extensions.c:1714-1719 — the ctx-local table FIRST (keyed by the mirror
    // context), then :1721 the module registry. A MISS in both answers `None`,
    // which leaves the engine's fallback/error road UNCHANGED.
    let transform = mirror
        .and_then(|c| {
            crate::extreg::lookup_context_element(c as usize, name.as_bytes(), href.as_bytes())
        })
        .or_else(|| lookup_transform(&name, href));
    let ctxt = mirror?;
    // SAFETY: `ctxt` is the run's OWN live mirror context for the whole call —
    // apply.rs owns it on the caller's frame and is blocked in the worker's join
    // (the reasoning); `(*ctxt).insert`/`.state`/`.style` are live fields.
    unsafe {
        let context_node = host_input_node(input_hosts, input_doc_id, context_node);
        let inst = stylesheet_host_node((*ctxt).style, cur).unwrap_or(core::ptr::null_mut());
        // transform.c:2834-2839: an element prepared with the stylesheet brings its function,
        // the others are looked up now.
        let form = crate::precomp::form_of(inst);
        let (transform, form) = if form.is_null() {
            (transform?, ext_marker())
        } else {
            let function = (*form).func;
            ((!function.is_null()).then_some(function)?, form.cast())
        };
        // transform.c:2832-2833 — `oldCurInst = ctxt->inst; ctxt->inst = cur;`. The
        // dispatch sets the mirror's `inst` FIELD to the style node before the
        // callback runs, so a host callback that RE-ENTERS the engine (a host's
        // process_children walks `c_ctxt.inst.children`) reads the extension element
        // off the field instead of dereferencing what a fresh context left NULL.
        let old_inst = (*ctxt).inst;
        (*ctxt).inst = inst;
        // transform.c:2893 — expose the engine's CURRENT insert as `ctxt->insert`.
        // The twin's root IS the doc (hosts[0], tree.h:553), so the top-level
        // insert needs no special case; a `None` (the
        // twin's OOM road) leaves the field as it was — recorded divergence,
        // OOM-only and unobservable.
        // A global variable is computed before the run announces its context.
        crate::live::park_context(ctx);
        let old_insert = (*ctxt).insert;
        let old_output = (*ctxt).output;
        let old_node = (*ctxt).node;
        (*ctxt).node = context_node;
        let xpath = (*ctxt).xpathCtxt.cast::<XmlXPathContext>();
        let old_place = (!xpath.is_null()).then(|| {
            let old = ((*xpath).contextSize, (*xpath).proximityPosition);
            (*xpath).contextSize = ctx.context_size.get() as c_int;
            (*xpath).proximityPosition = ctx.proximity_position.get() as c_int;
            old
        });
        if let Some(doc) = crate::live::exposed_output() {
            (*ctxt).output = doc.cast();
        }
        if let Some(twin) = crate::live::exposed_insert() {
            (*ctxt).insert = twin;
        }
        // transform.c:2895 — the registered callback, with the static marker as
        // the 4th argument (see [`EXT_MARKER`]).
        // SAFETY: `transform` is a code address the host's own registration handed
        // us; `ctxt`/`context_node`/`inst` are NULL-or-live nodes the caller owns;
        // the marker is a static string nobody writes through.
        let function: XsltTransformFunction =
            std::mem::transmute::<usize, XsltTransformFunction>(transform as usize);
        let fragments = crate::rvt::CallScope::enter(ctxt);
        // On the thread that started the transform, as in C: the host's own state (an
        // error handler of libxml2, an interpreter's lock) belongs to that thread.
        let args = (
            ctxt as usize,
            context_node as usize,
            inst as usize,
            form as usize,
        );
        pump.dispatch(Box::new(move || {
            let (ctxt, node, inst, form) = args;
            function(
                ctxt as *mut _,
                node as *mut _,
                inst as *mut _,
                form as *mut _,
            );
        }));
        drop(fragments);
        // transform.c:2902 — restore the walk's insert point. The callback may have
        // MOVED it (`ext_element.c:9`'s `c->insert = old`), and the engine's own
        // insert is untouched by the callback.
        (*ctxt).insert = old_insert;
        (*ctxt).output = old_output;
        (*ctxt).node = old_node;
        if let Some((size, position)) = old_place {
            (*xpath).contextSize = size;
            (*xpath).proximityPosition = position;
        }
        crate::live::sync_insert(ctx);
        // transform.c:2905 — `ctxt->inst = oldCurInst;` — the dispatch restores the
        // inst field it saved before the callback.
        (*ctxt).inst = old_inst;
        // The state sync: the C's callback returns `void`, so `c->state = STOPPED`
        // is the ONLY signal, and the dispatch falls into `skip_children:`'s state
        // test (transform.c:2993-3002) without unwinding anything. `note_host_stopped`
        // raises the walk's Cell AND the run's FINAL slot state; the answer stays
        // `Ok(())` — an `Err` would unwind through `note_transform_error` and flip
        // the state to ERROR, the wrong final state.
        if let Some(err) = crate::foreign::take_failure() {
            return Some(Err(err));
        }
        if (*ctxt).state == crate::apply::XSLT_STATE_STOPPED {
            ctx.note_host_stopped();
        }
    }
    Some(Ok(()))
}

/// `xsltExtModuleElementLookup` over the capi's registry (the lookup does
/// not read its context), or `None` on a MISS — the engine's fallback/error
/// road then runs UNCHANGED (the contract).
///
/// A name or URI carrying an interior NUL cannot be expressed as a C string; no
/// XML name can, so this only guards a foreign value, and it answers `None`.
fn lookup_transform(name: &str, href: &str) -> Option<*mut c_void> {
    let name = CString::new(name).ok()?;
    let uri = CString::new(href).ok()?;
    // SAFETY: both CStrings outlive the call, and the registry only READS them
    // (extreg.rs's `c_bytes` copies the bytes out).
    let found = unsafe {
        crate::extreg::lookup_element(
            name.as_ptr().cast::<c_void>(),
            uri.as_ptr().cast::<c_void>(),
        )
    };
    if found.is_null() { None } else { Some(found) }
}

/// The HOST node an INPUT arena node became — the callback's `contextNode`.
///
/// A node of another tree the host handed in answers through [`crate::foreign`].
/// NULL for one the host never had (a `document()` fragment: its index would
/// collide with the input's), for an index the table does not carry, and for NULL.
fn host_input_node(hosts: &[usize], input_doc_id: u32, id: NodeId) -> *mut XmlNode {
    if id.doc != input_doc_id {
        return crate::foreign::host_node(id).unwrap_or(core::ptr::null_mut());
    }
    match hosts.get(id.node as usize) {
        Some(ptr) => *ptr as *mut XmlNode,
        None => core::ptr::null_mut(),
    }
}

/// [`EXT_MARKER`] as the `*mut c_void` libxslt's `cur->psvi` would be.
fn ext_marker() -> *mut c_void {
    // SAFETY: a static NUL-terminated string; the callback treats it as opaque.
    EXT_MARKER.as_ptr() as *mut c_void
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apply::tests::{input_doc, lock};
    use crate::libxml2::{
        XmlChar, XmlDoc, xmlAddChild, xmlDocSetRootElement, xmlNewDoc, xmlNewDocNode, xmlNewNs,
        xmlNewProp, xmlSetNs, xmlStrdup,
    };
    use crate::stylesheet::{free_stylesheet, lookup_engine, parse_stylesheet_doc};
    use safexslt::tree::Document;
    use std::ffi::CStr;
    use std::sync::Mutex;

    /// The tests run the hook on their own thread.
    fn inline_pump() -> Arc<PumpEnd> {
        let (pump, end) = crate::pump::Pump::new();
        pump.set_inline();
        Arc::new(end)
    }

    fn cz(s: &CStr) -> *const XmlChar {
        s.as_ptr() as *const XmlChar
    }

    /// What the host callback saw. Addresses ride as `usize` (a raw pointer is not
    /// `Send`, and the callback runs on whatever thread the dispatch is on).
    static SEEN: Mutex<Vec<usize>> = Mutex::new(Vec::new());
    static SEEN_INSERT: Mutex<Option<usize>> = Mutex::new(None);
    /// The `inst` FIELD the callback saw during the call (transform.c:2833 sets it).
    static SEEN_INST_FIELD: Mutex<Option<usize>> = Mutex::new(None);
    /// Set by the callback that stops the run (the `el_stop` shape).
    static STOP: Mutex<bool> = Mutex::new(false);

    /// `xmlNewChild((*ctxt).insert, NULL, "wrapped", NULL)` — the write the real
    /// `el_wrap` makes (ext_element.c:5) — plus what it saw recorded.
    unsafe extern "C" fn el_wrap(
        ctxt: *mut XsltTransformContext,
        node: *mut XmlNode,
        inst: *mut XmlNode,
        _comp: *mut c_void,
    ) {
        // SAFETY: `ctxt` is the run's live mirror context; `node`/`inst` are
        // NULL-or-live nodes; the registries are process-wide and survive poisoning.
        unsafe {
            SEEN.lock().expect("seen lock").push(ctxt as usize);
            SEEN.lock().expect("seen lock").push(node as usize);
            SEEN.lock().expect("seen lock").push(inst as usize);
            *SEEN_INSERT.lock().expect("seen insert") = Some((*ctxt).insert as usize);
            *SEEN_INST_FIELD.lock().expect("seen inst field") = Some((*ctxt).inst as usize);
            if !(*ctxt).insert.is_null() {
                crate::libxml2::xmlNewChild(
                    (*ctxt).insert,
                    core::ptr::null_mut(),
                    c"wrapped".as_ptr().cast::<XmlChar>(),
                    core::ptr::null(),
                );
            }
        }
    }

    /// A ctx-table callback that writes "ctxwrapped" — distinct from `el_wrap`'s
    /// "wrapped", so a test can tell WHICH registration the dispatch called.
    unsafe extern "C" fn el_ctxwrap(
        ctxt: *mut XsltTransformContext,
        _node: *mut XmlNode,
        _inst: *mut XmlNode,
        _comp: *mut c_void,
    ) {
        // SAFETY: `ctxt` is the run's live mirror context; the registries are
        // process-wide and survive poisoning.
        unsafe {
            if !(*ctxt).insert.is_null() {
                crate::libxml2::xmlNewChild(
                    (*ctxt).insert,
                    core::ptr::null_mut(),
                    c"ctxwrapped".as_ptr().cast::<XmlChar>(),
                    core::ptr::null(),
                );
            }
        }
    }

    /// `el_stop`'s shape (ext_element.c:11-13): the callback writes the STOPPED
    /// state itself and returns `void`.
    unsafe extern "C" fn el_stop(
        ctxt: *mut XsltTransformContext,
        _node: *mut XmlNode,
        _inst: *mut XmlNode,
        _comp: *mut c_void,
    ) {
        // SAFETY: `ctxt` is the run's live mirror context; the flag is a static.
        unsafe {
            *STOP.lock().expect("stop lock") = true;
            (*ctxt).state = crate::apply::XSLT_STATE_STOPPED;
        }
    }

    /// `<xsl:stylesheet version='1.0' xmlns:xsl='…' xmlns:e='urn:e'
    /// extension-element-prefixes='e'><xsl:template match='/'><o><e:wrap/></o>
    /// </xsl:template></xsl:stylesheet>` — the smallest stylesheet carrying a
    /// MARKED extension element. Assembled by hand because the parser is banned.
    fn ext_style_doc() -> *mut XmlDoc {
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
            // The marker: the prefix that makes `e:wrap` an EXTENSION element.
            assert!(!xmlNewProp(root, cz(c"extension-element-prefixes"), cz(c"e")).is_null());
            let e_ns = xmlNewNs(root, cz(c"urn:e"), cz(c"e"));
            assert!(!e_ns.is_null());
            xmlDocSetRootElement(doc, root);
            (*doc).URL = xmlStrdup(cz(c"style.xsl")) as *const XmlChar;
            let tmpl = xmlNewDocNode(doc, xsl, cz(c"template"), core::ptr::null());
            assert!(!tmpl.is_null());
            assert!(!xmlNewProp(tmpl, cz(c"match"), cz(c"/")).is_null());
            assert!(!xmlAddChild(root, tmpl).is_null());
            // The literal result element (NOT xsl-bound) and the ext elements.
            // TWO of them, so the tests never register the SAME (name, URI) key:
            // the registry is process-wide and `cargo test` runs in parallel.
            let o = xmlNewDocNode(doc, core::ptr::null_mut(), cz(c"o"), core::ptr::null());
            assert!(!o.is_null());
            assert!(!xmlAddChild(tmpl, o).is_null());
            let wrap = xmlNewDocNode(doc, e_ns, cz(c"wrap"), core::ptr::null());
            assert!(!wrap.is_null());
            assert!(!xmlAddChild(o, wrap).is_null());
            let stop = xmlNewDocNode(doc, e_ns, cz(c"stop"), core::ptr::null());
            assert!(!stop.is_null());
            assert!(!xmlAddChild(o, stop).is_null());
            doc
        }
    }

    /// A stylesheet carrying the named extension elements under `uri`, with
    /// `extension-element-prefixes` set — parameterized so parallel tests never
    /// share a registry key (the registries are process-wide).
    fn ext_style_doc_named(uri: &str, names: &[&str]) -> *mut XmlDoc {
        // SAFETY: we own the doc; the caller takes it via `parse_stylesheet_doc`.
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
            let uri_c = CString::new(uri).expect("no NUL in a test URI");
            let e_ns = xmlNewNs(root, uri_c.as_ptr().cast::<XmlChar>(), cz(c"e"));
            assert!(!e_ns.is_null());
            xmlDocSetRootElement(doc, root);
            (*doc).URL = xmlStrdup(cz(c"style.xsl")) as *const XmlChar;
            let tmpl = xmlNewDocNode(doc, xsl, cz(c"template"), core::ptr::null());
            assert!(!tmpl.is_null());
            assert!(!xmlNewProp(tmpl, cz(c"match"), cz(c"/")).is_null());
            assert!(!xmlAddChild(root, tmpl).is_null());
            let o = xmlNewDocNode(doc, core::ptr::null_mut(), cz(c"o"), core::ptr::null());
            assert!(!o.is_null());
            assert!(!xmlAddChild(tmpl, o).is_null());
            for name in names {
                let name_c = CString::new(*name).expect("no NUL in a test name");
                let el = xmlNewDocNode(
                    doc,
                    e_ns,
                    name_c.as_ptr().cast::<XmlChar>(),
                    core::ptr::null(),
                );
                assert!(!el.is_null());
                assert!(!xmlAddChild(o, el).is_null());
            }
            doc
        }
    }

    /// The first node named `name` under `parent`, in document order.
    fn find(doc: &Document, parent: NodeId, name: &str) -> Option<NodeId> {
        for &child in doc.children(parent) {
            if doc.get(child).name == name {
                return Some(child);
            }
            if let Some(found) = find(doc, child, name) {
                return Some(found);
            }
        }
        None
    }

    /// Read a NUL-terminated libxml2 string (NULL → empty), lossily.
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
            CStr::from_ptr(p as *const std::ffi::c_char)
                .to_string_lossy()
                .into_owned()
        }
    }

    /// A MISS answers `None` — the element is NOT in the host registry either, so
    /// the engine keeps its fallback/error road UNCHANGED (the contract). Nothing is called and no
    /// park is read.
    #[test]
    fn an_unregistered_element_answers_none_and_calls_nothing() {
        let _guard = lock();
        // SAFETY: every document is ours for the whole test; the stylesheet TAKES
        // the style doc and `free_stylesheet` releases it.
        unsafe {
            let style = parse_stylesheet_doc(ext_style_doc());
            assert!(!style.is_null());
            let engine = lookup_engine(style).expect("a parsed stylesheet is registered");
            let input = Document::new();
            let ctx = TransformContext::new(&engine, &input).expect("a context builds");
            let cur = find(&engine.doc, engine.doc.root(), "wrap")
                .expect("the ext element is in the doc");
            // A URI nothing registers under (the tests share the process-wide
            // registry): the lookup misses whatever the element is called.
            let hook = build(Arc::new(Vec::new()), 0, inline_pump());
            assert!(
                hook(&ctx, ctx.node.get(), cur, "urn:e-unregistered").is_none(),
                "a MISS keeps the engine's own road"
            );
            free_stylesheet(style);
        }
    }

    /// The SECOND hook answers the capi's registry: the name
    /// `element-available()` asks about is TRUE exactly when the dispatch would
    /// find a transform (functions.c:983 → extensions.c:1706-1724). A URI the
    /// host never registered answers false — the engine's native EXSLT road then
    /// decides alone.
    #[test]
    fn the_lookup_hook_answers_the_element_registry() {
        let _guard = lock();
        let name = CString::new("lkwrap").expect("no NUL");
        let uri = CString::new("urn:lookup-hook").expect("no NUL");
        // SAFETY: the registration STORES the stand-in pointer and the lookup only
        // READS it back; nothing is called and nothing is dereferenced. The CStrings
        // outlive the registration (the registry copies the bytes, extreg.rs).
        unsafe {
            assert_eq!(
                crate::extreg::register_element(
                    name.as_ptr().cast::<c_void>(),
                    uri.as_ptr().cast::<c_void>(),
                    core::ptr::null_mut(),
                    0x1234usize as *mut c_void,
                ),
                0
            );
        }
        let hook = build_lookup();
        assert!(
            hook("lkwrap", "urn:lookup-hook"),
            "a registered element is available"
        );
        assert!(!hook("lknope", "urn:lookup-hook"), "an unknown name is not");
        assert!(
            !hook("lkwrap", "urn:other"),
            "another URI does not carry it"
        );
    }

    /// A HIT dispatches: the callback runs with the run's OWN mirror context, the
    /// HOST input node and the HOST style node, and `ctxt->insert` is the twin of
    /// the engine's insert point during the call and restored afterwards.
    #[test]
    fn a_registered_element_dispatches_to_the_host_callback() {
        let _guard = lock();
        // SAFETY: every document is ours for the whole test; the style doc is TAKEN
        // by parse and released by `free_stylesheet`; `ctx` outlives the parks and
        // [`crate::live::clear`] runs before it dies; `ctxt` is ours —
        // libxslt never frees a context it was handed (transform.c:6201-6202).
        unsafe {
            SEEN.lock().expect("seen lock").clear();
            *SEEN_INSERT.lock().expect("seen insert") = None;
            *SEEN_INST_FIELD.lock().expect("seen inst field") = None;
            let style = parse_stylesheet_doc(ext_style_doc());
            assert!(!style.is_null());
            let engine = lookup_engine(style).expect("a parsed stylesheet is registered");
            let host = input_doc();
            assert!(!host.is_null());
            let copied = crate::copyin::copy_in(host).expect("a host doc copies in");
            let (arena_input, hosts, _back) = copied.into_parts();
            let hosts_usize: Vec<usize> = hosts.iter().map(|p| *p as usize).collect();
            let input_doc_id = arena_input.root().doc;
            let ctx = TransformContext::new(&engine, &arena_input).expect("a context builds");
            let ctxt = crate::context::new_transform_context(style, host);
            assert!(!ctxt.is_null());
            // The registration: ("wrap", "urn:e") → `el_wrap` (extensions.c:1661).
            let name = CString::new("wrap").expect("no NUL");
            let uri = CString::new("urn:e").expect("no NUL");
            assert_eq!(
                crate::extreg::register_element(
                    name.as_ptr().cast::<c_void>(),
                    uri.as_ptr().cast::<c_void>(),
                    core::ptr::null_mut(),
                    el_wrap as *const () as *mut c_void,
                ),
                0
            );
            let seam = crate::apply::run_seam(Some("1.0")).expect("the twin builds");
            let handle: safexslt::mirror::MirrorHandle = Arc::new(std::sync::Mutex::new(
                crate::seam::SeamHook::new(Arc::clone(&seam)),
            ));
            ctx.output.borrow_mut().set_mirror(Some(handle));
            crate::live::park_context(&ctx);
            crate::live::park_mirror_ctxt(ctxt);
            crate::live::park_seam(&seam);

            let hook = build(Arc::new(hosts_usize), input_doc_id, inline_pump());
            let cur = find(&engine.doc, engine.doc.root(), "wrap")
                .expect("the ext element is in the doc");
            assert!(
                hook(&ctx, ctx.node.get(), cur, "urn:e").is_some(),
                "a HIT runs the callback"
            );

            let seen = SEEN.lock().expect("seen lock").clone();
            assert_eq!(
                seen,
                vec![
                    ctxt as usize,
                    host as usize,
                    stylesheet_host_node(style, cur).expect("the style node") as usize
                ],
                "the callback got the mirror ctxt, the HOST input node and the HOST style node"
            );
            // transform.c:2833 — the dispatch set the inst FIELD to the style node, so
            // a reentrant host callback (a host's process_children walks
            // `c_ctxt.inst.children`) reads the extension element off it.
            assert_eq!(
                *SEEN_INST_FIELD.lock().expect("seen inst field"),
                Some(stylesheet_host_node(style, cur).expect("the style node") as usize),
                "the inst field is the style node during the call"
            );
            // The insert the callback saw is the twin of the engine's insert point.
            let twin = seam.lock().expect("seam lock").host_node(ctx.insert.get());
            assert_eq!(
                *SEEN_INSERT.lock().expect("seen insert"),
                Some(twin.expect("the twin") as usize)
            );
            // Restored afterwards (transform.c:2902) — the field is NULL again
            // because a fresh context's insert starts NULL.
            assert!(
                (*ctxt).insert.is_null(),
                "ctxt->insert is restored to its entry value"
            );
            // The callback's write landed under the twin — the host's own node, and
            // the pull-back (-c-b-2-b-2's road) is what maps it into the arena.
            let kids = twin_children(twin.expect("the twin"));
            assert_eq!(kids, vec!["wrapped".to_string()]);

            crate::live::clear();
            seam.lock().expect("seam lock").free();
            drop(seam);
            crate::context::free_transform_context(ctxt);
            crate::libxml2::xmlFreeDoc(host);
            free_stylesheet(style);
        }
    }

    /// The state sync: a callback that writes `c->state = XSLT_STATE_STOPPED` makes
    /// the hook answer `Some(Ok(()))` (the C unwinds NOTHING) after raising the
    /// engine's stop. The callback still ran, and the insert was still restored.
    #[test]
    fn a_stopping_callback_answers_ok_and_restores_the_insert() {
        let _guard = lock();
        // SAFETY: as above — every document is ours, `ctxt` is ours, `ctx` outlives
        // the parks and `clear` runs before it dies.
        unsafe {
            *STOP.lock().expect("stop lock") = false;
            let style = parse_stylesheet_doc(ext_style_doc());
            assert!(!style.is_null());
            let engine = lookup_engine(style).expect("a parsed stylesheet is registered");
            let host = input_doc();
            let copied = crate::copyin::copy_in(host).expect("a host doc copies in");
            let (arena_input, hosts, _back) = copied.into_parts();
            let hosts_usize: Vec<usize> = hosts.iter().map(|p| *p as usize).collect();
            let ctx = TransformContext::new(&engine, &arena_input).expect("a context builds");
            let ctxt = crate::context::new_transform_context(style, host);
            assert!(!ctxt.is_null());
            let name = CString::new("stop").expect("no NUL");
            let uri = CString::new("urn:e").expect("no NUL");
            assert_eq!(
                crate::extreg::register_element(
                    name.as_ptr().cast::<c_void>(),
                    uri.as_ptr().cast::<c_void>(),
                    core::ptr::null_mut(),
                    el_stop as *const () as *mut c_void,
                ),
                0
            );
            crate::live::park_context(&ctx);
            crate::live::park_mirror_ctxt(ctxt);

            let hook = build(Arc::new(hosts_usize), arena_input.root().doc, inline_pump());
            let cur = find(&engine.doc, engine.doc.root(), "stop")
                .expect("the ext element is in the doc");
            let answer = hook(&ctx, ctx.node.get(), cur, "urn:e");
            assert!(*STOP.lock().expect("stop lock"), "the callback ran");
            assert!(
                matches!(answer, Some(Ok(()))),
                "the C unwinds NOTHING — the answer stays Ok"
            );
            // The insert is restored even though the callback stopped the run.
            assert!(
                (*ctxt).insert.is_null(),
                "ctxt->insert is restored to its entry value"
            );

            crate::live::clear();
            crate::context::free_transform_context(ctxt);
            crate::libxml2::xmlFreeDoc(host);
            free_stylesheet(style);
        }
    }

    /// The ctx-local table is the dispatch's FIRST arm (extensions.c:1714-1719): an
    /// element registered with `xsltRegisterExtElement` on the run's context
    /// dispatches even though the module registry does not carry it.
    #[test]
    fn a_context_registered_element_dispatches() {
        let _guard = lock();
        // SAFETY: every document is ours for the whole test; `ctxt` is ours; `ctx`
        // outlives the parks and `clear` runs before it dies.
        unsafe {
            SEEN.lock().expect("seen lock").clear();
            *SEEN_INSERT.lock().expect("seen insert") = None;
            let style = parse_stylesheet_doc(ext_style_doc_named("urn:ctxdispatch", &["ctxonly"]));
            assert!(!style.is_null());
            let engine = lookup_engine(style).expect("a parsed stylesheet is registered");
            let host = input_doc();
            assert!(!host.is_null());
            let copied = crate::copyin::copy_in(host).expect("a host doc copies in");
            let (arena_input, hosts, _back) = copied.into_parts();
            let hosts_usize: Vec<usize> = hosts.iter().map(|p| *p as usize).collect();
            let input_doc_id = arena_input.root().doc;
            let ctx = TransformContext::new(&engine, &arena_input).expect("a context builds");
            let ctxt = crate::context::new_transform_context(style, host);
            assert!(!ctxt.is_null());
            // The ctx-local registration: ("ctxonly", "urn:ctxdispatch") → el_ctxwrap.
            let name = CString::new("ctxonly").expect("no NUL");
            let uri = CString::new("urn:ctxdispatch").expect("no NUL");
            assert_eq!(
                crate::extreg::register_context_element(
                    ctxt.cast::<c_void>(),
                    name.as_ptr().cast::<c_void>(),
                    uri.as_ptr().cast::<c_void>(),
                    el_ctxwrap as *const () as *mut c_void,
                ),
                0
            );
            let seam = crate::apply::run_seam(Some("1.0")).expect("the twin builds");
            let handle: safexslt::mirror::MirrorHandle = Arc::new(std::sync::Mutex::new(
                crate::seam::SeamHook::new(Arc::clone(&seam)),
            ));
            ctx.output.borrow_mut().set_mirror(Some(handle));
            crate::live::park_context(&ctx);
            crate::live::park_mirror_ctxt(ctxt);
            crate::live::park_seam(&seam);

            let hook = build(Arc::new(hosts_usize), input_doc_id, inline_pump());
            let cur = find(&engine.doc, engine.doc.root(), "ctxonly")
                .expect("the ext element is in the doc");
            assert!(
                hook(&ctx, ctx.node.get(), cur, "urn:ctxdispatch").is_some(),
                "a ctx-local HIT runs the callback"
            );

            // The write landed under the twin — the ctx callback's, not the module's.
            let twin = seam.lock().expect("seam lock").host_node(ctx.insert.get());
            let kids = twin_children(twin.expect("the twin"));
            assert_eq!(kids, vec!["ctxwrapped".to_string()]);

            crate::live::clear();
            seam.lock().expect("seam lock").free();
            drop(seam);
            // The free road drops the context's tables (extensions.c:677-684).
            crate::context::free_transform_context(ctxt);
            crate::libxml2::xmlFreeDoc(host);
            free_stylesheet(style);
        }
    }

    /// The ctx-local table WINS over the module registry (extensions.c:1714-1721:
    /// the context arm returns first): the same (name, URI) registered in BOTH
    /// dispatches to the CONTEXT callback.
    #[test]
    fn the_context_table_wins_over_the_module_registry() {
        let _guard = lock();
        // SAFETY: every document is ours for the whole test; `ctxt` is ours.
        unsafe {
            SEEN.lock().expect("seen lock").clear();
            *SEEN_INSERT.lock().expect("seen insert") = None;
            let style = parse_stylesheet_doc(ext_style_doc_named("urn:ctxprec", &["both"]));
            assert!(!style.is_null());
            let engine = lookup_engine(style).expect("a parsed stylesheet is registered");
            let host = input_doc();
            assert!(!host.is_null());
            let copied = crate::copyin::copy_in(host).expect("a host doc copies in");
            let (arena_input, hosts, _back) = copied.into_parts();
            let hosts_usize: Vec<usize> = hosts.iter().map(|p| *p as usize).collect();
            let input_doc_id = arena_input.root().doc;
            let ctx = TransformContext::new(&engine, &arena_input).expect("a context builds");
            let ctxt = crate::context::new_transform_context(style, host);
            assert!(!ctxt.is_null());
            let name = CString::new("both").expect("no NUL");
            let uri = CString::new("urn:ctxprec").expect("no NUL");
            let name_ptr = name.as_ptr().cast::<c_void>();
            let uri_ptr = uri.as_ptr().cast::<c_void>();
            // The MODULE registry carries ("both", "urn:ctxprec") → el_wrap ("wrapped").
            assert_eq!(
                crate::extreg::register_element(
                    name_ptr,
                    uri_ptr,
                    core::ptr::null_mut(),
                    el_wrap as *const () as *mut c_void,
                ),
                0
            );
            // The CTX table carries the SAME key → el_ctxwrap ("ctxwrapped").
            assert_eq!(
                crate::extreg::register_context_element(
                    ctxt.cast::<c_void>(),
                    name_ptr,
                    uri_ptr,
                    el_ctxwrap as *const () as *mut c_void,
                ),
                0
            );
            let seam = crate::apply::run_seam(Some("1.0")).expect("the twin builds");
            let handle: safexslt::mirror::MirrorHandle = Arc::new(std::sync::Mutex::new(
                crate::seam::SeamHook::new(Arc::clone(&seam)),
            ));
            ctx.output.borrow_mut().set_mirror(Some(handle));
            crate::live::park_context(&ctx);
            crate::live::park_mirror_ctxt(ctxt);
            crate::live::park_seam(&seam);

            let hook = build(Arc::new(hosts_usize), input_doc_id, inline_pump());
            let cur = find(&engine.doc, engine.doc.root(), "both")
                .expect("the ext element is in the doc");
            assert!(hook(&ctx, ctx.node.get(), cur, "urn:ctxprec").is_some());

            // The CONTEXT callback ran (its write, not the module's).
            let twin = seam.lock().expect("seam lock").host_node(ctx.insert.get());
            let kids = twin_children(twin.expect("the twin"));
            assert_eq!(kids, vec!["ctxwrapped".to_string()]);

            crate::live::clear();
            seam.lock().expect("seam lock").free();
            drop(seam);
            crate::context::free_transform_context(ctxt);
            crate::libxml2::xmlFreeDoc(host);
            free_stylesheet(style);
        }
    }

    /// The lookup hook (what `element-available()` reads) also takes the ctx-local
    /// table FIRST (functions.c:983 → extensions.c:1706-1724): an element the host
    /// registered on the context answers TRUE even outside the module registry.
    #[test]
    fn the_lookup_hook_reads_the_context_table() {
        let _guard = lock();
        // SAFETY: `ctxt` is ours; the parks are cleared before it dies.
        unsafe {
            let style = parse_stylesheet_doc(ext_style_doc_named("urn:ctxlookup", &["lkx"]));
            assert!(!style.is_null());
            let host = input_doc();
            assert!(!host.is_null());
            let ctxt = crate::context::new_transform_context(style, host);
            assert!(!ctxt.is_null());
            let name = CString::new("lkx").expect("no NUL");
            let uri = CString::new("urn:ctxlookup").expect("no NUL");
            assert_eq!(
                crate::extreg::register_context_element(
                    ctxt.cast::<c_void>(),
                    name.as_ptr().cast::<c_void>(),
                    uri.as_ptr().cast::<c_void>(),
                    0x5678usize as *mut c_void,
                ),
                0
            );
            crate::live::park_mirror_ctxt(ctxt);

            let hook = build_lookup();
            assert!(
                hook("lkx", "urn:ctxlookup"),
                "a ctx-registered element is available"
            );
            assert!(!hook("lknope", "urn:ctxlookup"), "an unknown name is not");

            crate::live::clear();
            crate::context::free_transform_context(ctxt);
            crate::libxml2::xmlFreeDoc(host);
            free_stylesheet(style);
        }
    }

    /// The child names of a twin node, in order — the test reads the twin the way
    /// the host's callback does.
    ///
    /// # Safety
    ///
    /// `node` is a live twin node owned by the twin document for the whole call.
    unsafe fn twin_children(node: *mut XmlNode) -> Vec<String> {
        // SAFETY: see the contract above — the chain is owned by the twin doc.
        unsafe {
            let mut out = Vec::new();
            let mut cur = (*node).children;
            while !cur.is_null() {
                out.push(cstr((*cur).name));
                cur = (*cur).next;
            }
            out
        }
    }
}
