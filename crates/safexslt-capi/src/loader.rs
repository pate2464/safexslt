//! The document loader exchange: `xsltSetLoaderFunc` and `xsltDocDefaultLoader`.
//!
//! libxslt reads every document through ONE function pointer (documents.h:86): the file of
//! `xsltParseStylesheetFile` (xslt.c:6786), each import and include (imports.c:163,
//! documents.c:449) and each `document()` load (documents.c:372). A host may put its own
//! function there, and may call the one it found there before.
//!
//! * [`default_loader`] is the library's own function, the initial value of the symbol. It
//!   parses with the engine and hands out a libxml2 document.
//! * While the symbol holds that function, a run installs no hook and the engine reads the
//!   files itself: the same steps without a detour through libxml2 trees.
//! * With a function of the host, [`build`] serves the `document()` loads of a run and
//!   [`StyleLoads`] those of a compilation. The function gets the pointer it gets in C,
//!   because hosts read their own data through it (`ctxt->_private`,
//!   `style->doc->_private`).
//!
//! A document the function returns belongs to libxslt (documents.c:399). The engine works
//! on a copy, but the original stays alive as long as in C, so a callback can be given the
//! host's own nodes ([`crate::foreign`]).
//!
//! A NULL answer is the load's failure (documents.c:375-376), and nothing is printed here.

use safexslt::locks::LockAnyway;
use safexslt::tree::{NumberMap as HashMap, NumberSet as HashSet};
use std::cell::{Cell, RefCell};
use std::ffi::{CStr, CString};
use std::sync::{Arc, Mutex};

use core::ffi::{c_char, c_int, c_void};

use safexslt::runtime::{HostDocLoaderHook, XSLT_LOAD_DOCUMENT, load_default_document};
use safexslt::tree::{Document, NodeId, NodeKind};

use crate::copyout::copy_out_with_dict;
use crate::libxml2::{
    XML_DTD_NODE, XML_ELEMENT_NODE, XmlChar, XmlDoc, XmlNode, xmlAddChild, xmlCreateIntSubset,
    xmlDictCreate, xmlDictFree, xmlDictReference, xmlFreeDoc, xmlFreeNode, xmlStrdup,
    xmlUnlinkNode,
};
use crate::libxslt::{XsltStylesheet, XsltTransformContext};
use crate::pump::PumpEnd;

/// libxslt's `xsltDocLoaderFunc` (documents.h:59-81): the REQUESTED uri, the dictionary, the
/// parser options, the caller's context and the load type; the document back.
type HostDocLoaderFunc =
    unsafe extern "C" fn(*const XmlChar, *mut c_void, c_int, *mut c_void, c_int) -> *mut XmlDoc;

/// `XSLT_LOAD_START` (documents.h:51): the principal stylesheet's own file.
pub(crate) const XSLT_LOAD_START: i32 = 0;

/// A loaded document: the host's, the engine's copy, and both directions of the nodes.
struct Loaded {
    host: *mut XmlDoc,
    document: Document,
    hosts: Vec<*mut XmlNode>,
    back: HashMap<usize, NodeId>,
}

thread_local! {
    /// Whether an engine load is waiting for the answer of a loader on this thread.
    static WAITING: Cell<bool> = const { Cell::new(false) };
    /// What [`default_loader`] parsed for it. A libxml2 tree built by us lacks the
    /// declarations of the DTD, which the engine's own document still has.
    static PARSED: RefCell<Option<Parsed>> = const { RefCell::new(None) };
}

/// The engine's document behind one that [`default_loader`] handed out.
struct Parsed {
    host: usize,
    document: Document,
    hosts: Vec<usize>,
}

/// `xsltDocDefaultLoaderFunc` (documents.c:60-108): open and parse a file. The initial value
/// of `xsltDocDefaultLoader`; hosts call it for what they do not load themselves.
///
/// # Safety
///
/// `uri` is NULL or a NUL-terminated string, `dict` NULL or a live dictionary. The caller
/// owns the answer.
pub(crate) unsafe extern "C" fn default_loader(
    uri: *const XmlChar,
    dict: *mut c_void,
    options: c_int,
    _ctxt: *mut c_void,
    _load_type: c_int,
) -> *mut XmlDoc {
    // SAFETY: the contract above.
    ffi_guard!("xsltDocDefaultLoader", unsafe {
        load_file(uri, dict, options)
    })
}

/// The body of [`default_loader`].
///
/// # Safety
///
/// As [`default_loader`].
unsafe fn load_file(uri: *const XmlChar, dict: *mut c_void, options: c_int) -> *mut XmlDoc {
    if uri.is_null() {
        return core::ptr::null_mut();
    }
    // SAFETY: the contract above; everything built here is handed to the caller.
    unsafe {
        let uri = CStr::from_ptr(uri.cast::<c_char>()).to_string_lossy();
        let opts = crate::apply::parse_options_from_bits(options);
        let nonet = opts.nonet;
        let _files = crate::hostio::Installed::here();
        let _errors = crate::errhook::CompileSink::here();
        let Some(document) = load_default_document(&uri, opts, nonet) else {
            return core::ptr::null_mut();
        };
        let Some((host, hosts)) = host_twin(&document, dict) else {
            return core::ptr::null_mut();
        };
        // SAX2.c:998 and parser.c:10900-10907: well-formed, also with namespaces and by the DTD.
        (*host).parseFlags = options;
        (*host).properties = 1 | 2 | 8;
        if WAITING.with(Cell::get) {
            let hosts = hosts.iter().map(|p| *p as usize).collect();
            let parsed = Parsed {
                host: host as usize,
                document,
                hosts,
            };
            PARSED.with(|slot| *slot.borrow_mut() = Some(parsed));
        }
        host
    }
}

/// Put the XIncludes of a document in place (`xmlXIncludeProcessFlags`, documents.c:379).
///
/// # Safety
///
/// `doc` is a live document that nobody else uses, `dict` NULL or a live dictionary.
pub(crate) unsafe fn put_xincludes(doc: *mut XmlDoc, dict: *mut c_void, options: c_int) {
    // SAFETY: the contract above.
    unsafe {
        let Some(mut document) = crate::copyin::copy_content(doc) else {
            return;
        };
        let mut elements = document
            .nodes
            .iter()
            .filter(|n| n.kind == NodeKind::Element);
        if !elements.any(|n| n.name.ends_with("include")) {
            return;
        }
        {
            let _files = crate::hostio::Installed::here();
            let _errors = crate::errhook::CompileSink::here();
            let options = crate::apply::parse_options_from_bits(options);
            safexslt::xinclude::process_loaded(&mut document, options);
        }
        let Some((twin, _)) = host_twin(&document, dict) else {
            return;
        };
        // The document stays, with its DTD: only what stands beside it is exchanged.
        for node in contents(doc) {
            xmlUnlinkNode(node);
            xmlFreeNode(node);
        }
        for node in contents(twin) {
            xmlUnlinkNode(node);
            xmlAddChild(doc.cast::<XmlNode>(), node);
        }
        xmlFreeDoc(twin);
        // One that had none gets a DTD when an included document has one (xinclude.c:1209-1219).
        let root = contents(doc)
            .into_iter()
            .find(|&n| (*n).type_ == XML_ELEMENT_NODE);
        if let Some(root) = root
            && (*doc).intSubset.is_null()
            && document.has_int_subset
        {
            let none = core::ptr::null();
            xmlCreateIntSubset(doc, (*root).name.cast(), none, none);
        }
    }
}

/// The nodes of a document without its DTD.
///
/// # Safety
///
/// `doc` is live.
unsafe fn contents(doc: *mut XmlDoc) -> Vec<*mut XmlNode> {
    let mut nodes = Vec::new();
    // SAFETY: the contract above.
    unsafe {
        let mut node = (*doc).children;
        while !node.is_null() {
            if (*node).type_ != XML_DTD_NODE {
                nodes.push(node);
            }
            node = (*node).next;
        }
    }
    nodes
}

/// A libxml2 document for a parsed one, with its URL and lines, and the node each of the
/// engine's nodes became. The caller owns it.
///
/// # Safety
///
/// `dict` is NULL or a live dictionary, which the document then shares.
pub(crate) unsafe fn host_twin(
    document: &Document,
    dict: *mut c_void,
) -> Option<(*mut XmlDoc, Vec<*mut XmlNode>)> {
    // SAFETY: the contract above; everything built here is handed to the caller.
    unsafe {
        // documents.c:70-80: the document shares the caller's dictionary, or has its own.
        let dict = if dict.is_null() {
            xmlDictCreate()
        } else {
            xmlDictReference(dict);
            dict
        };
        let Some(out) = copy_out_with_dict(document, None, dict) else {
            xmlDictFree(dict);
            return None;
        };
        let host = out.doc();
        if let Some(url) = &document.url
            && let Ok(url) = CString::new(url.as_str())
        {
            (*host).URL = xmlStrdup(url.as_ptr().cast::<XmlChar>()) as *const XmlChar;
        }
        for (node, &twin) in document.nodes.iter().zip(out.hosts()) {
            // An attribute has no line, and its record is a shorter one.
            let line = !matches!(node.kind, NodeKind::Root | NodeKind::Attribute);
            if line && !twin.is_null() {
                // The field is 16 bits wide and stops at its maximum (SAX2.c:1703-1711).
                (*twin).line = u16::try_from(node.line).unwrap_or(u16::MAX);
            }
        }
        Some((host, out.hosts().to_vec()))
    }
}

/// `xsltSetLoaderFunc` (documents.c:173-179): store the host's function in the exported
/// symbol; NULL puts the library's own back.
///
/// # Safety
///
/// `f` is NULL or the address of a loader function.
pub unsafe fn set_loader_func(f: *mut c_void) {
    let f = if f.is_null() {
        default_loader as *const () as *mut c_void
    } else {
        f
    };
    // SAFETY: a write to the live symbol, as C does it.
    unsafe {
        *core::ptr::addr_of_mut!(crate::exports::xsltDocDefaultLoader) = f;
    }
}

/// Whether the symbol holds a function of the host. Without one the engine reads the files
/// itself, exactly as [`default_loader`] does.
pub fn host_loader_set() -> bool {
    // SAFETY: a read of the live symbol. A host may also write the symbol directly.
    let f = unsafe { *core::ptr::addr_of!(crate::exports::xsltDocDefaultLoader) };
    !f.is_null() && f != default_loader as *const () as *mut c_void
}

/// The hook that serves the `document()` loads of one run.
///
/// The host's function runs on the thread that entered the transform, with the run's
/// context, its dictionary and its parser options (documents.c:372-373).
pub fn build(opts_bits: c_int, ctxt: usize, pump: Arc<PumpEnd>) -> HostDocLoaderHook {
    Arc::new(move |uri: &str, load_type: i32, _from: usize| {
        let ctxt = ctxt as *mut XsltTransformContext;
        // SAFETY: the run's own context, live for the whole run.
        let dict = unsafe { (*ctxt).dict };
        let answer: Arc<Mutex<Option<Answer>>> = Arc::new(Mutex::new(None));
        let (slot, uri, dict, ctxt_addr) = (
            Arc::clone(&answer),
            uri.to_owned(),
            dict as usize,
            ctxt as usize,
        );
        pump.dispatch(Box::new(move || {
            // SAFETY: the C's own arguments, live while the run waits for this call.
            let got = unsafe {
                call_for_engine(
                    &uri,
                    dict as *mut c_void,
                    opts_bits,
                    ctxt_addr as *mut c_void,
                    load_type,
                )
            };
            *slot.lock_anyway() = got;
        }));
        let answer = answer.lock_anyway().take()?;
        // SAFETY: the document belongs to the run from here on.
        unsafe {
            // documents.c:394-395: the host's tree loses its whitespace too.
            if let Some(engine) = crate::stylesheet::lookup_engine((*ctxt).style) {
                crate::strip::strip_source_doc(&engine, answer.host as *mut XmlDoc);
            }
            let mut loaded = take_in(answer)?;
            // documents.c:399: the context's list frees it at the end.
            if crate::documents::new_document(ctxt, loaded.host).is_null() {
                xmlFreeDoc(loaded.host);
                return Some(loaded.document);
            }
            loaded.document.origin = loaded.host as usize;
            crate::foreign::add_loaded(loaded.host, loaded.hosts, loaded.back);
            Some(loaded.document)
        }
    })
}

/// The loads of one compilation: a stylesheet for the host's function to look at, and the
/// documents it answered. All of it is released when this value is dropped.
pub(crate) struct StyleLoads {
    state: Arc<Mutex<StyleState>>,
}

/// The addresses behind [`StyleLoads`]; the hook has to be `Send`.
struct StyleState {
    style: usize,
    principal: usize,
    docs: Vec<usize>,
}

impl StyleLoads {
    /// Prepare the loads for the stylesheet document `doc`.
    ///
    /// # Safety
    ///
    /// `doc` is a live document that outlives this value.
    pub(crate) unsafe fn new(doc: *mut XmlDoc) -> StyleLoads {
        // SAFETY: an all-zero stylesheet is what `xsltNewStylesheet` starts from, and the
        // dictionary is live. The compiled stylesheet's own struct exists only later.
        let style = unsafe {
            let mut style: Box<XsltStylesheet> = Box::new(core::mem::zeroed());
            style.doc = doc;
            style.dict = (*doc).dict;
            if style.dict.is_null() {
                style.dict = xmlDictCreate();
            } else {
                xmlDictReference(style.dict);
            }
            Box::into_raw(style)
        };
        let state = StyleState {
            style: style as usize,
            principal: doc as usize,
            docs: Vec::new(),
        };
        StyleLoads {
            state: Arc::new(Mutex::new(state)),
        }
    }

    /// The hook for the compiler.
    pub(crate) fn hook(&self) -> HostDocLoaderHook {
        let state = Arc::clone(&self.state);
        Arc::new(move |uri: &str, load_type: i32, from: usize| {
            let (style, doc) = {
                let state = state.lock_anyway();
                (state.style, if from == 0 { state.principal } else { from })
            };
            let style = style as *mut XsltStylesheet;
            // SAFETY: the struct and every document in it live as long as the value this
            // hook came from, which outlives the compilation; the compiler calls it on the
            // thread that entered the library.
            let answer = unsafe {
                // imports.c:252-253: while a document is compiled, `style->doc` names it.
                (*style).doc = doc as *mut XmlDoc;
                let options = crate::context::XSLT_PARSE_OPTIONS;
                call_for_engine(uri, (*style).dict, options, style.cast(), load_type)
            }?;
            // SAFETY: the document is ours from here on.
            let mut loaded = unsafe { take_in(answer) }?;
            let host = loaded.host as usize;
            state.lock_anyway().docs.push(host);
            loaded.document.origin = host;
            Some(loaded.document)
        })
    }
}

impl Drop for StyleLoads {
    fn drop(&mut self) {
        let state = self.state.lock_anyway();
        // SAFETY: made in `new` and in the hook, and released once, here.
        unsafe {
            for &doc in &state.docs {
                xmlFreeDoc(doc as *mut XmlDoc);
            }
            let style = Box::from_raw(state.style as *mut XsltStylesheet);
            xmlDictFree(style.dict);
        }
    }
}

/// A loader's answer on its way to the engine's thread: the host's document, and what
/// [`default_loader`] parsed when the document came from there.
struct Answer {
    host: usize,
    parsed: Option<Parsed>,
}

/// [`host_loader_call`] for the engine, which wants to know what the library's own loader
/// parsed.
///
/// # Safety
///
/// As [`host_loader_call`].
unsafe fn call_for_engine(
    uri: &str,
    dict: *mut c_void,
    opts_bits: c_int,
    ctxt: *mut c_void,
    load_type: i32,
) -> Option<Answer> {
    let outer = WAITING.with(|slot| slot.replace(true));
    // SAFETY: the contract above.
    let host = unsafe { host_loader_call(uri, dict, opts_bits, ctxt, load_type) };
    WAITING.with(|slot| slot.set(outer));
    let parsed = PARSED.with(|slot| slot.borrow_mut().take());
    let host = host? as usize;
    Some(Answer {
        host,
        parsed: parsed.filter(|parsed| parsed.host == host),
    })
}

/// The engine's copy of a loaded document. The document is freed when it cannot be copied.
///
/// # Safety
///
/// The answer's document is live and belongs to the caller.
unsafe fn take_in(answer: Answer) -> Option<Loaded> {
    let host = answer.host as *mut XmlDoc;
    let Some(parsed) = answer.parsed else {
        // SAFETY: the contract above; the copy only reads.
        let Some(copied) = (unsafe { crate::copyin::copy_in(host) }) else {
            // SAFETY: nobody else knows the document.
            unsafe { xmlFreeDoc(host) };
            return None;
        };
        let (document, hosts, back) = copied.into_parts();
        return Some(Loaded {
            host,
            document,
            hosts,
            back,
        });
    };
    let mut document = parsed.document;
    // Nodes that went away since the document was made (merged text, stripped whitespace)
    // must not be found: libxml2 may have given their memory to another node.
    let mut live = HashSet::from_iter([host as usize]);
    // SAFETY: the document is live.
    unsafe { collect_nodes((*host).children, &mut live) };
    let id = document.root();
    let mut back = HashMap::default();
    let hosts = parsed.hosts.iter().enumerate().map(|(index, &node)| {
        if !live.contains(&node) {
            return core::ptr::null_mut();
        }
        back.insert(node, NodeId::new(id.doc, index as u32));
        node as *mut XmlNode
    });
    let hosts = hosts.collect();
    // SAFETY: the document is live. The host may have given it another name.
    document.url = unsafe {
        let url = (*host).URL;
        (!url.is_null()).then(|| {
            CStr::from_ptr(url.cast::<c_char>())
                .to_string_lossy()
                .into_owned()
        })
    };
    Some(Loaded {
        host,
        document,
        hosts,
        back,
    })
}

/// Add the address of `node`, its following siblings and everything below them.
///
/// # Safety
///
/// `node` is NULL or a live node.
unsafe fn collect_nodes(node: *mut XmlNode, live: &mut HashSet<usize>) {
    let mut open = vec![node];
    while let Some(mut node) = open.pop() {
        while !node.is_null() {
            live.insert(node as usize);
            // SAFETY: the tree is live and nobody changes it meanwhile.
            unsafe {
                // Only an element's children are its own: an entity reference's belong
                // to the declaration.
                if (*node).type_ == XML_ELEMENT_NODE {
                    open.push((*node).children);
                }
                node = (*node).next;
            }
        }
    }
}

/// One call of the loader in the symbol, with the C's five arguments (documents.c:372-373);
/// its document back, which the caller owns. `None` for a NULL symbol or a NULL answer.
///
/// # Safety
///
/// `dict` and `ctxt_void` are NULL or live for the call; the symbol holds a loader function.
pub(crate) unsafe fn host_loader_call(
    uri: &str,
    dict: *mut c_void,
    opts_bits: c_int,
    ctxt_void: *mut c_void,
    load_type: i32,
) -> Option<*mut XmlDoc> {
    // SAFETY: a read of the live symbol.
    let loader = unsafe { *core::ptr::addr_of!(crate::exports::xsltDocDefaultLoader) };
    if loader.is_null() {
        return None;
    }
    let uri_c = CString::new(uri).ok()?;
    let options = if load_type == XSLT_LOAD_DOCUMENT {
        opts_bits
    } else {
        crate::context::XSLT_PARSE_OPTIONS
    };
    // SAFETY: the symbol holds a function of this type, ours or the one the host stored.
    let doc = unsafe {
        let function = std::mem::transmute::<usize, HostDocLoaderFunc>(loader as usize);
        function(
            uri_c.as_ptr().cast::<XmlChar>(),
            dict,
            options,
            ctxt_void,
            load_type,
        )
    };
    (!doc.is_null()).then_some(doc)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apply::tests::lock;
    use crate::libxml2::{
        xmlAddChild, xmlDocSetRootElement, xmlNewDoc, xmlNewDocNode, xmlNewDocText,
    };
    use safexslt::runtime::XSLT_LOAD_STYLESHEET;

    /// What the probe callbacks saw, in call order. The symbol is process-wide
    /// and `cargo test` runs in parallel, so every test takes the lock and
    /// every reader clones the log out.
    static SEEN: Mutex<Vec<String>> = Mutex::new(Vec::new());

    fn cz(s: &std::ffi::CStr) -> *const XmlChar {
        s.as_ptr() as *const XmlChar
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
            std::ffi::CStr::from_ptr(p as *const core::ffi::c_char)
                .to_string_lossy()
                .into_owned()
        }
    }

    /// The probe loader — records the five arguments the exchange hands it and
    /// builds `<d>from loader</d>` with its URL stamped, the shape loader.c's
    /// `load` takes (its `xmlReadMemory` carries the uri as the document's URL).
    /// The document is the caller's to free (the ownership arm).
    ///
    /// # Safety
    ///
    /// `uri` is a NUL-terminated string live for the call; the arguments are the
    /// exchange's own; the returned document is a fresh libxml2 allocation.
    unsafe extern "C" fn loader_probe(
        uri: *const XmlChar,
        dict: *mut c_void,
        options: c_int,
        ctxt: *mut c_void,
        load_type: c_int,
    ) -> *mut XmlDoc {
        // SAFETY: every field read is live; the doc is ours to build and hand back.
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
            build_d_doc(uri)
        }
    }

    /// The same, WITHOUT stamping the URL — the document the docList walk can
    /// never match (documents.c:366's `doc->URL != NULL` guard).
    ///
    /// # Safety
    ///
    /// As [`loader_probe`].
    unsafe extern "C" fn loader_no_url(
        _uri: *const XmlChar,
        _dict: *mut c_void,
        _options: c_int,
        _ctxt: *mut c_void,
        _load_type: c_int,
    ) -> *mut XmlDoc {
        // SAFETY: the doc is ours to build and hand back.
        unsafe { build_d_doc(core::ptr::null()) }
    }

    /// A callback that answers NULL — the load's failure (documents.c:326-327).
    ///
    /// # Safety
    ///
    /// As [`loader_probe`].
    unsafe extern "C" fn loader_null(
        _uri: *const XmlChar,
        _dict: *mut c_void,
        _options: c_int,
        _ctxt: *mut c_void,
        _load_type: c_int,
    ) -> *mut XmlDoc {
        core::ptr::null_mut()
    }

    /// `<d>from loader</d>` with `URL` stamped from `uri` when it is non-NULL.
    ///
    /// # Safety
    ///
    /// `uri` is NULL or a NUL-terminated string live for the call.
    unsafe fn build_d_doc(uri: *const XmlChar) -> *mut XmlDoc {
        // SAFETY: every constructor allocates through libxml2; every block is
        // NULL-checked and freed on failure.
        unsafe {
            let doc = xmlNewDoc(cz(c"1.0"));
            if doc.is_null() {
                return core::ptr::null_mut();
            }
            let root = xmlNewDocNode(doc, core::ptr::null_mut(), cz(c"d"), core::ptr::null());
            if root.is_null() {
                xmlFreeDoc(doc);
                return core::ptr::null_mut();
            }
            let text = xmlNewDocText(doc, cz(c"from loader"));
            if text.is_null() {
                xmlFreeDoc(doc);
                return core::ptr::null_mut();
            }
            if xmlAddChild(root, text).is_null() {
                xmlFreeDoc(doc);
                return core::ptr::null_mut();
            }
            // tree.c:5086-5087,5114 — the call ANSWERS the old root (NULL for a
            // freshly built document), so its return says nothing about success;
            // doc and root are both live here, so it cannot fail.
            xmlDocSetRootElement(doc, root);
            if !uri.is_null() {
                (*doc).URL = xmlStrdup(uri) as *const XmlChar;
            }
            doc
        }
    }

    /// Run `f` with the hook of a run whose context is all zeroes, and release what the
    /// context's list owns afterwards.
    fn with_run_hook(opts_bits: c_int, f: impl FnOnce(&HostDocLoaderHook)) {
        let (pump, end) = crate::pump::Pump::new();
        pump.set_inline();
        // SAFETY: all-zero is a valid empty context, and it outlives the hook.
        unsafe {
            let mut ctxt: Box<XsltTransformContext> = Box::new(core::mem::zeroed());
            let raw: *mut XsltTransformContext = &mut *ctxt;
            f(&build(opts_bits, raw as usize, Arc::new(end)));
            crate::documents::free_documents(raw);
        }
        crate::foreign::clear();
    }

    /// NULL puts the library's own function back (documents.c:175-176); anything else is
    /// stored as it is.
    #[test]
    fn a_null_resets_the_symbol_to_the_own_loader() {
        let _guard = lock();
        let own = default_loader as *const () as usize;
        // SAFETY: only the symbol is written; nothing is called.
        unsafe {
            let symbol = core::ptr::addr_of!(crate::exports::xsltDocDefaultLoader);
            assert_eq!(symbol.read() as usize, own, "the initial value");
            set_loader_func(0x1234usize as *mut c_void);
            assert_eq!(symbol.read() as usize, 0x1234);
            set_loader_func(core::ptr::null_mut());
            assert_eq!(symbol.read() as usize, own);
        }
    }

    /// `host_loader_set` reports the symbol — the gate [`crate::apply`] reads at
    /// the START of a run: NULL → false (NO hook installed, the engine's file
    /// road answers), a stored callback → true.
    #[test]
    fn host_loader_set_reports_the_symbol() {
        let _guard = lock();
        // SAFETY: the store write; nothing is called.
        unsafe {
            set_loader_func(core::ptr::null_mut());
            assert!(!host_loader_set(), "NULL means no host loader");
            set_loader_func(loader_probe as *const () as *mut c_void);
            assert!(host_loader_set(), "a stored callback means a host loader");
            // Reset — back on the file road.
            set_loader_func(core::ptr::null_mut());
            assert!(!host_loader_set());
        }
    }

    /// The callback runs with the C's own arguments — the REQUESTED uri (before
    /// any catalog resolution), the context, the run's option bits, the load
    /// type — and its document comes back as the engine's arena tree, its url
    /// the host doc's URL (the cache key, documents.c:361-370). A STYLESHEET
    /// load carries the compile-time constant instead (imports.c:163-164).
    #[test]
    fn the_callback_loads_and_copies_in() {
        let _guard = lock();
        // SAFETY: every document is ours for the whole call; the store write;
        // nothing else is dereferenced.
        unsafe {
            SEEN.lock().expect("seen lock").clear();
            set_loader_func(loader_probe as *const () as *mut c_void);
        }
        let mut answer = None;
        with_run_hook(1234, |hook| {
            answer = hook("data.xml", XSLT_LOAD_DOCUMENT, 0)
        });
        let doc = answer.expect("the loader answers");
        assert_ne!(doc.origin, 0, "the host's document can be found again");
        assert_eq!(doc.url.as_deref(), Some("data.xml"));
        // The tree: the root's one child is <d> holding the text.
        let kids = doc.children(doc.root());
        assert_eq!(kids.len(), 1);
        assert_eq!(doc.get(kids[0]).name, "d");
        let text = doc.children(kids[0]);
        assert_eq!(text.len(), 1);
        assert_eq!(doc.get(text[0]).value.as_deref(), Some("from loader"));
        let seen = SEEN.lock().expect("seen lock").clone();
        assert_eq!(
            seen,
            vec![
                "data.xml".to_string(),
                "true".to_string(),
                "1234".to_string(),
                "false".to_string(),
                "2".to_string(),
            ],
            "the callback saw the C's own five arguments"
        );
        // The STYLESHEET kind carries the compile-time constant, not the run's
        // bits (imports.c:163-164 — the import road arrives with the next step).
        SEEN.lock().expect("seen lock").clear();
        // SAFETY: the principal document outlives the loads, and is freed after them.
        let doc2 = unsafe {
            let principal = xmlNewDoc(cz(c"1.0"));
            let loads = StyleLoads::new(principal);
            let answer = loads.hook()("mem/imp.xsl", XSLT_LOAD_STYLESHEET, 0);
            drop(loads);
            xmlFreeDoc(principal);
            answer.expect("the loader answers")
        };
        assert_eq!(doc2.url.as_deref(), Some("mem/imp.xsl"));
        let seen = SEEN.lock().expect("seen lock").clone();
        assert_eq!(
            seen[2],
            crate::context::XSLT_PARSE_OPTIONS.to_string(),
            "a stylesheet load carries XSLT_PARSE_OPTIONS"
        );
        // SAFETY: the store write; nothing is called.
        unsafe {
            set_loader_func(core::ptr::null_mut());
        }
    }

    /// A callback that answers NULL fails the load (documents.c:375-376): the
    /// hook answers None — nothing printed, the file road's warning rows never
    /// run — and there is no host document to free.
    #[test]
    fn a_null_callback_answer_fails_the_load() {
        let _guard = lock();
        // SAFETY: the store write; nothing is called.
        unsafe {
            set_loader_func(loader_null as *const () as *mut c_void);
        }
        with_run_hook(0, |hook| {
            assert!(hook("gone.xml", XSLT_LOAD_DOCUMENT, 0).is_none())
        });
        // SAFETY: the store write; nothing is called.
        unsafe {
            set_loader_func(core::ptr::null_mut());
        }
    }

    /// A callback whose document carries NO URL: the arena document's url stays
    /// None, so the engine gives it no cache entry and the next request asks
    /// the hook again (documents.c:366's `doc->URL != NULL` guard).
    #[test]
    fn a_document_without_a_url_has_no_cache_key() {
        let _guard = lock();
        // SAFETY: the store write; nothing is called.
        unsafe {
            set_loader_func(loader_no_url as *const () as *mut c_void);
        }
        let mut answer = None;
        with_run_hook(0, |hook| answer = hook("data.xml", XSLT_LOAD_DOCUMENT, 0));
        let doc = answer.expect("the loader answers");
        assert_eq!(doc.url, None, "an unstamped URL stays None");
        // SAFETY: the store write; nothing is called.
        unsafe {
            set_loader_func(core::ptr::null_mut());
        }
    }

    /// The library's own loader: a libxml2 document with its URL, lines and a dictionary, and
    /// the engine gets what was parsed, with the DTD's declarations.
    #[test]
    fn the_own_loader_reads_a_file() {
        let _guard = lock();
        let path = std::env::temp_dir().join("safexslt-own-loader.xml");
        let text = "<!DOCTYPE a [<!ATTLIST b id ID #IMPLIED>]>\n<a>\n<b id='x'/></a>";
        std::fs::write(&path, text).expect("a temporary file");
        let name = path.to_string_lossy().replace('\\', "/");
        // SAFETY: the symbol holds our own loader; every document is freed once.
        unsafe {
            let none = core::ptr::null_mut();
            let options = crate::context::XSLT_PARSE_OPTIONS;
            let doc = host_loader_call(&name, none, options, none, XSLT_LOAD_START)
                .expect("the file loads");
            assert!((*(*doc).URL) != 0 && !(*doc).dict.is_null());
            assert_eq!((*(*doc).children).type_, crate::libxml2::XML_DTD_NODE);
            let root = (*(*doc).children).next;
            assert_eq!((cstr((*root).name).as_str(), (*root).line), ("a", 2));
            assert!(PARSED.with(|slot| slot.borrow().is_none()), "nobody waits");
            xmlFreeDoc(doc);

            let answer = call_for_engine(&name, none, options, none, XSLT_LOAD_START)
                .expect("the file loads");
            let loaded = take_in(answer).expect("a document");
            assert!(
                loaded.document.get_id("x").is_some(),
                "the declared ID is known"
            );
            let root = (*(*loaded.host).children).next;
            let id = loaded.back[&(root as usize)];
            assert_eq!(loaded.document.get(id).name, "a");
            assert_eq!(loaded.hosts[id.node as usize], root);
            xmlFreeDoc(loaded.host);
        }
        std::fs::remove_file(&path).expect("our own file");
    }

    /// A node that is gone from the tree by the time the engine takes it in is not found.
    #[test]
    fn a_removed_node_has_no_counterpart() {
        let _guard = lock();
        // SAFETY: the document is ours; nothing is dereferenced through the stale address.
        unsafe {
            let host = build_d_doc(core::ptr::null());
            let copied = crate::copyin::copy_in(host).expect("a document");
            let (document, hosts, _) = copied.into_parts();
            let mut hosts: Vec<usize> = hosts.iter().map(|p| *p as usize).collect();
            let text = hosts.iter().rposition(|&p| p != 0).expect("the text");
            hosts[text] = 0x1234;
            let parsed = Parsed {
                host: host as usize,
                document,
                hosts,
            };
            let answer = Answer {
                host: host as usize,
                parsed: Some(parsed),
            };
            let loaded = take_in(answer).expect("a document");
            assert!(loaded.hosts[text].is_null());
            assert!(!loaded.back.contains_key(&0x1234));
            assert!(loaded.back.contains_key(&((*host).children as usize)));
            xmlFreeDoc(host);
        }
    }
}
