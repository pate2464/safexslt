//! Evaluating an XPath expression to its VALUE OBJECT — the road the C takes
//! with libxml2's `xmlXPathCompiledEval` / `xmlXPathEval`, which keeps the
//! evaluated object (a node-set, a result tree fragment, a number, a boolean or
//! a string). Two callers need it: `func:result`'s select
//! ([`eval_select_to_object`], functions.c:753) and the dynamic module's
//! `dyn:evaluate`/`dyn:map` argument ([`eval_expr_to_object`], dynamic.c:73/187).
//! No C import this crate may make produces that object: libxslt exports no
//! object-returning evaluation, and libxml2's evaluation functions are banned
//! here. So the engine does it: this library carries the XPath engine as a Rust
//! dependency and evaluates the expression against a COPY of the host's tree,
//! then wraps the answer back into a libxml2 object the host's libxslt consumes
//! (the registered callbacks run inside the host's libxslt — the real one or
//! ours — which is what makes the object observable).
//!
//! THE ROAD, step by step:
//! 1. copy the transform's document (`xpathCtxt->doc`) into a safexslt
//!    `Document`, mapping every host node pointer to a `NodeId`; documents the
//!    variables point at that are not the main one (result-tree-fragment
//!    containers, libxslt's `xsltCreateRVT` docs, variables.c:65-102) are
//!    copied lazily, the first time a variable value names one of their nodes;
//! 2. compile the select with our parser (`safexslt-xpath`);
//! 3. evaluate it: the tree is the copy (a `TreeSet` over the main document and
//!    the lazily copied fragments), the prefixes are the precomp's namespace
//!    list, and variables go through libxslt's OWN exported
//!    `xsltXPathVariableLookup` (variables.c:2268 — the hook the XPath
//!    interpreter itself uses: the local stack first, then the global table, the
//!    value copied out);
//! 4. wrap the resulting `Value` back into an `xmlXPathObject`: a node-set
//!    becomes a hand-built node-set of the HOST pointers, a fragment keeps its
//!    `XPATH_XSLT_TREE` shape with the container in `user` (the shape
//!    `xmlXPathNewValueTree` builds, xpath.c:4300-4317, and the shape
//!    `xsltCopyOf` reads for fragments, transform.c:4459-4477).
//!
//! EVERY FAILURE ANSWERS NULL and the caller falls back to the string road —
//! the shape every scalar select answered before this module existed. DOCUMENTED
//! LIMITATION: a select that CALLS an extension function (the engine's function
//! resolver is empty, so such a call fails to resolve) falls back too; the C
//! would have dispatched it through the host's function table. Dispatching is
//! deliberately not done here: it would mean reproducing libxml2's function-call
//! protocol (a parser context, a value stack, the function lookup and its error
//! handling) inside this library, which is outside this eval-to-object road's
//! scope. The fallback answers the correct value under string/number/boolean
//! contexts and diverges only when the result is used in a node-set context.
//!
//! The imports link through raw-dylib on Windows and through `-lxslt`/`-lxml2`
//! elsewhere, like the rest of the crate.

use core::cell::{Cell, RefCell};
use core::ffi::{CStr, c_char, c_int, c_void};
use core::mem;
use std::collections::{BTreeMap, HashMap};
use std::ffi::CString;

use safexslt::tree::{Document, NodeId};
use safexslt_xpath::eval::{
    Context, EvalError, Evaluator, MapResolver, Tree, TreeRegistry, TreeSet, VarResolver,
};
use safexslt_xpath::value::{DocId, PRIMARY_DOC, Value};

use crate::common::{xmlFree, xmlXPathFreeObject, xmlXPathNewCString};
use crate::layout::{
    XML_CDATA_SECTION_NODE, XML_COMMENT_NODE, XML_ELEMENT_NODE, XML_ENTITY_REF_NODE, XML_PI_NODE,
    XML_TEXT_NODE, XPATH_BOOLEAN, XPATH_NODESET, XPATH_NUMBER, XPATH_STRING, XPATH_XSLT_TREE,
    XmlDoc, XmlNode, XmlNodeSet, XmlNs, XmlXPathContext, XmlXPathObject, XsltTransformContext,
};

// ---------------------------------------------------------------------------
// The imports (our libxslt.dll and the host's libxml2 — raw-dylib).
// ---------------------------------------------------------------------------
#[cfg_attr(windows, link(name = "libxslt", kind = "raw-dylib"))]
#[cfg_attr(not(windows), link(name = "xslt"))]
unsafe extern "C" {
    /// `xsltXPathVariableLookup` (variables.h; variables.c:2268): the entry
    /// point the XPath interpreter uses when a variable is needed — the local
    /// variable stack first (computed lazily), then the global table; the value
    /// is copied out. This is libxslt's OWN variable road, the same one the C's
    /// `xmlXPathCompiledEval` reaches through the context's lookup hook.
    pub(super) fn xsltXPathVariableLookup(
        ctxt: *mut c_void,
        name: *const c_char,
        ns_uri: *const c_char,
    ) -> *mut XmlXPathObject;
}

#[cfg_attr(windows, link(name = "libxml2", kind = "raw-dylib"))]
#[cfg_attr(not(windows), link(name = "xml2"))]
unsafe extern "C" {
    /// The allocator (XMLPUBVAR DATA symbol, declared `static` like the other
    /// modules' copy) — the wrapped objects and node-sets come from it, so the
    /// host's `xmlXPathFreeObject` frees them with its own allocator.
    pub(super) static xmlMalloc: unsafe extern "C" fn(usize) -> *mut c_void;

    /// `xmlGetNsProp` (tree.h): an attribute's value — the select attribute is
    /// re-read from the instruction node (the precomp stores only the compiled
    /// expression, and the attribute is the same string the precomp compiled).
    pub(super) fn xmlGetNsProp(
        node: *mut c_void,
        name: *const c_char,
        ns: *const c_char,
    ) -> *mut c_char;
}

// ---------------------------------------------------------------------------
// The copy of the host's tree.
// ---------------------------------------------------------------------------

/// A NUL-terminated libxml2 string as a Rust `String` (NULL answers the empty
/// string — the shapes that read a possibly-NULL name or content).
///
/// # Safety
///
/// `p` is NULL or a live NUL-terminated libxml2 string; libxml2 keeps every
/// name and content UTF-8, so the conversion never replaces a byte.
unsafe fn cstr(p: *const c_char) -> String {
    // SAFETY: the caller's contract — `p` is NULL or a live libxml2 string.
    unsafe {
        if p.is_null() {
            String::new()
        } else {
            CStr::from_ptr(p).to_string_lossy().into_owned()
        }
    }
}

/// The host's tree, copied into safexslt `Document`s, with the pointer map.
///
/// The MAIN document (the transform's `xpathCtxt->doc`) is copied at
/// construction under [`PRIMARY_DOC`]; every other document a variable value
/// names (a fragment container) is copied lazily under a fresh id and stored in
/// [`Self::frags`], which is the [`TreeRegistry`] the evaluator's [`TreeSet`]
/// resolves fragment nodes through. All the mutable state is interior, so the
/// variable resolver (which holds only `&self`) can grow the copies mid
/// evaluation — the registry's closure access exists for exactly this.
struct HostEval {
    /// The main document's copy (immutable once built; the evaluator walks it).
    main: Document,
    /// The lazily copied fragment documents, keyed by their [`DocId`].
    frags: RefCell<HashMap<DocId, Document>>,
    /// Host node pointer → the `NodeId` of its copy.
    fwd: RefCell<HashMap<*mut XmlNode, NodeId>>,
    /// Host namespace-declaration pointer → the `NodeId` of its copy (a node's
    /// binding may point at an ANCESTOR's declaration, so the map spans the
    /// whole copy; preorder copies an ancestor before anything bound to it).
    ns_map: RefCell<HashMap<*mut XmlNs, NodeId>>,
    /// The next fragment document id (ids from 1 — 0 is [`PRIMARY_DOC`]).
    next_id: Cell<DocId>,
}

impl TreeRegistry for HostEval {
    fn with_tree<R>(&self, doc: DocId, f: impl FnOnce(&dyn Tree) -> R) -> R {
        // The registry's own borrow: the closure runs tree methods, which never
        // call the variable resolver, so no borrow_mut can race it here.
        let map = self.frags.borrow();
        let d = map
            .get(&doc)
            .expect("every DocId a NodeRef carries is registered before the handle is handed out");
        f(d)
    }
}

impl HostEval {
    /// Copy the host document `doc_ptr` into a fresh [`HostEval`]: the main
    /// document under [`PRIMARY_DOC`], every node mapped, or None when the
    /// document pointer is unusable.
    ///
    /// # Safety
    ///
    /// `doc_ptr` is NULL or a live libxml2 document; its tree is live and
    /// unmodified for the duration of the copy.
    unsafe fn new(doc_ptr: *mut XmlDoc) -> Option<Self> {
        // SAFETY: the caller's contract — `doc_ptr` is a live document; the
        // reads are the copy walk's own.
        unsafe {
            if doc_ptr.is_null() {
                return None;
            }
            let mut eval = HostEval {
                main: Document::with_doc(PRIMARY_DOC),
                frags: RefCell::new(HashMap::new()),
                fwd: RefCell::new(HashMap::new()),
                ns_map: RefCell::new(HashMap::new()),
                next_id: Cell::new(1),
            };
            let root = NodeId::new(PRIMARY_DOC, 0);
            eval.fwd
                .borrow_mut()
                .insert(doc_ptr.cast::<XmlNode>(), root);
            walk(
                &mut eval.main,
                &eval.fwd,
                &eval.ns_map,
                (*doc_ptr).children,
                root,
            );
            Some(eval)
        }
    }

    /// The `NodeId` of a host node's copy, copying the node's DOCUMENT first
    /// when it is not the main one (a fragment container), or None when the
    /// node cannot be mapped.
    ///
    /// # Safety
    ///
    /// `node` is NULL or a live libxml2 node; its document is live.
    unsafe fn map_node(&self, node: *mut XmlNode) -> Option<NodeId> {
        // SAFETY: the caller's contract — `node` is a live node; the map is
        // interior-mutable state this struct owns.
        unsafe {
            if node.is_null() {
                return None;
            }
            if let Some(&id) = self.fwd.borrow().get(&node) {
                return Some(id);
            }
            let doc_ptr = (*node).doc;
            if doc_ptr.is_null() {
                return None;
            }
            self.ensure_doc(doc_ptr)?;
            self.fwd.borrow().get(&node).copied()
        }
    }

    /// The root `NodeId` of `doc_ptr`'s document, copying that document (and
    /// mapping its whole tree) when it is not copied yet.
    ///
    /// # Safety
    ///
    /// `doc_ptr` is NULL or a live libxml2 document (a fragment container has
    /// `doc == itself`, variables.c:97).
    unsafe fn ensure_doc(&self, doc_ptr: *mut XmlDoc) -> Option<NodeId> {
        // SAFETY: the caller's contract — `doc_ptr` is a live document; the
        // copy walk builds a local `Document` and the maps are interior state.
        unsafe {
            let as_node = doc_ptr.cast::<XmlNode>();
            if let Some(&id) = self.fwd.borrow().get(&as_node) {
                return Some(id);
            }
            let id = self.next_id.get();
            self.next_id.set(id + 1);
            let mut doc = Document::with_doc(id);
            let root = NodeId::new(id, 0);
            self.fwd.borrow_mut().insert(as_node, root);
            let children = (*doc_ptr).children;
            walk(&mut doc, &self.fwd, &self.ns_map, children, root);
            self.frags.borrow_mut().insert(id, doc);
            Some(root)
        }
    }
}

/// Walk the host node list in document order into `doc` (an explicit stack, so
/// a deep tree costs heap, not stack), creating each node with its namespace
/// declarations, attributes and binding before its children, and recording
/// every declaration's copy in `ns_map` (a node's binding may point at an
/// ancestor's declaration; preorder copies an ancestor before anything bound
/// to it). Every COPIED node's host pointer is also recorded in `fwd`, so a
/// node-set result can be mapped back to the host pointers (the engine road
/// hands node sets back by pointer; without the per-node map only document
/// roots would be mappable and every node-set select would fall back).
///
/// A free function, not a method: the callers borrow the destination document
/// and the maps as disjoint fields, which a `&mut self` receiver would forbid.
///
/// # Safety
///
/// `first` is NULL or a live node list head; every node reached is a live
/// libxml2 node of a live tree; `doc`, `fwd` and `ns_map` are not aliased
/// elsewhere.
unsafe fn walk(
    doc: &mut Document,
    fwd: &RefCell<HashMap<*mut XmlNode, NodeId>>,
    ns_map: &RefCell<HashMap<*mut XmlNs, NodeId>>,
    first: *mut XmlNode,
    parent: NodeId,
) {
    // SAFETY: the caller's contract — the walk reads live libxml2 nodes
    // through the layout mirror; `doc` is the destination this call owns.
    unsafe {
        let mut stack: Vec<(*mut XmlNode, NodeId)> = vec![(first, parent)];
        while let Some((node, parent)) = stack.pop() {
            if node.is_null() {
                continue;
            }
            match (*node).type_ {
                XML_ELEMENT_NODE => {
                    let name = cstr((*node).name);
                    let id = doc.new_element(parent, &name);
                    fwd.borrow_mut().insert(node, id);
                    // The element's declarations, in chain order.
                    let mut ns = (*node).nsDef;
                    while !ns.is_null() {
                        let prefix = if (*ns).prefix.is_null() {
                            String::new()
                        } else {
                            cstr((*ns).prefix)
                        };
                        let href = cstr((*ns).href);
                        let nid = doc.add_namespace(id, &prefix, &href);
                        ns_map.borrow_mut().insert(ns, nid);
                        ns = (*ns).next;
                    }
                    // The element's own binding — NULL or a mapped declaration
                    // (the predefined `xml` node is unmapped: the copy answers
                    // "no namespace" for it, a rare corner).
                    let binding = if (*node).ns.is_null() {
                        None
                    } else {
                        ns_map.borrow().get(&(*node).ns).copied()
                    };
                    doc.set_namespace(id, binding);
                    // The attributes, in chain order.
                    let mut attr = (*node).properties.cast::<XmlNode>();
                    while !attr.is_null() {
                        let aname = cstr((*attr).name);
                        let ans = if (*attr).ns.is_null() {
                            None
                        } else {
                            ns_map.borrow().get(&(*attr).ns).copied()
                        };
                        let content = (*attr).content;
                        if content.is_null() {
                            doc.set_ns_attribute_opt(id, &aname, None, ans);
                        } else {
                            doc.set_ns_attribute(id, &aname, &cstr(content), ans);
                        }
                        attr = (*attr).next;
                    }
                    // The children, reversed so the stack pops them in
                    // document order.
                    let mut kids: Vec<*mut XmlNode> = Vec::new();
                    let mut cur = (*node).children;
                    while !cur.is_null() {
                        kids.push(cur);
                        cur = (*cur).next;
                    }
                    for k in kids.iter().rev() {
                        stack.push((*k, id));
                    }
                }
                XML_TEXT_NODE | XML_CDATA_SECTION_NODE => {
                    let id = doc.push_text(parent, &cstr((*node).content));
                    fwd.borrow_mut().insert(node, id);
                }
                XML_ENTITY_REF_NODE => {
                    let id = doc.push_entity_ref(parent, &cstr((*node).name));
                    fwd.borrow_mut().insert(node, id);
                }
                XML_PI_NODE => {
                    let target = cstr((*node).name);
                    let content = (*node).content;
                    let content = if content.is_null() {
                        None
                    } else {
                        Some(cstr(content))
                    };
                    let id = doc.push_pi(parent, &target, content.as_deref());
                    fwd.borrow_mut().insert(node, id);
                }
                XML_COMMENT_NODE => {
                    let id = doc.push_comment(parent, &cstr((*node).content));
                    fwd.borrow_mut().insert(node, id);
                }
                // A document type, an attribute or a namespace node never
                // sits in a children list (libxml2 keeps them in the doc's
                // subsets, `properties` and `nsDef`), so nothing to copy.
                _ => {}
            }
        }
    }
}

// ---------------------------------------------------------------------------
// The variable resolver — libxslt's OWN lookup road.
// ---------------------------------------------------------------------------

/// The evaluator's variable resolver: every reference goes through libxslt's
/// exported [`xsltXPathVariableLookup`], the hook the XPath interpreter itself
/// uses, so the value is the transform's own (a local variable computed lazily,
/// a global variable from the table, a parameter from the call scope).
struct HostVars<'a> {
    ctxt: *mut c_void,
    eval: &'a HostEval,
}

impl VarResolver for HostVars<'_> {
    fn lookup(&self, name: &str, ns_uri: Option<&str>) -> Result<Option<Value>, EvalError> {
        // SAFETY: the caller's contract — `self.ctxt` is a live transform
        // context; the C strings are this call's own buffers; the looked-up
        // object is a copy the caller owns (variables.c:2338) and is freed here.
        unsafe {
            let name_c =
                CString::new(name).map_err(|_| EvalError::UndefinedVariable(name.to_string()))?;
            let ns_c = match ns_uri {
                Some(uri) => Some(
                    CString::new(uri)
                        .map_err(|_| EvalError::UndefinedVariable(name.to_string()))?,
                ),
                None => None,
            };
            let ns_ptr = ns_c
                .as_ref()
                .map_or(core::ptr::null(), |c| c.as_ptr().cast::<c_char>());
            let obj = xsltXPathVariableLookup(self.ctxt, name_c.as_ptr().cast::<c_char>(), ns_ptr);
            if obj.is_null() {
                // libxslt already raised the transform error inside the lookup
                // (variables.c:2349-2358); the evaluation fails and the caller
                // falls back to the string road, which raises the same way.
                return Err(EvalError::UndefinedVariable(name.to_string()));
            }
            let value = self.object_to_value(obj);
            xmlXPathFreeObject(obj);
            match value {
                Some(v) => Ok(Some(v)),
                // A node the copy cannot map (an unmapped document) — the
                // evaluation fails and the caller falls back.
                None => Err(EvalError::InvalidType),
            }
        }
    }
}

impl HostVars<'_> {
    /// A looked-up libxml2 object as an engine [`Value`]; None when a node-set
    /// node cannot be mapped into the copy.
    ///
    /// # Safety
    ///
    /// `obj` is a live libxml2 object of a known type.
    unsafe fn object_to_value(&self, obj: *mut XmlXPathObject) -> Option<Value> {
        // SAFETY: the caller's contract — `obj` is a live object; the reads are
        // the type switch's own.
        unsafe {
            match (*obj).type_ {
                XPATH_NODESET => {
                    let set = (*obj).nodesetval.cast::<XmlNodeSet>();
                    if set.is_null() || (*set).nodeNr <= 0 {
                        return Some(Value::Nodes(vec![]));
                    }
                    let mut nodes = Vec::with_capacity((*set).nodeNr as usize);
                    for i in 0..(*set).nodeNr {
                        let p = *(*set).nodeTab.add(i as usize);
                        nodes.push(self.eval.map_node(p.cast::<XmlNode>())?);
                    }
                    Some(Value::Nodes(nodes))
                }
                XPATH_XSLT_TREE => {
                    let set = (*obj).nodesetval.cast::<XmlNodeSet>();
                    if set.is_null() || (*set).nodeNr <= 0 {
                        return Some(Value::Rtf(vec![]));
                    }
                    let p = *(*set).nodeTab;
                    Some(Value::Rtf(vec![self.eval.map_node(p.cast::<XmlNode>())?]))
                }
                XPATH_STRING => Some(Value::Str(cstr((*obj).stringval))),
                XPATH_NUMBER => Some(Value::Number((*obj).floatval)),
                XPATH_BOOLEAN => Some(Value::Bool((*obj).boolval != 0)),
                _ => None,
            }
        }
    }
}

// ---------------------------------------------------------------------------
// The answer: an engine Value wrapped back into a libxml2 object.
// ---------------------------------------------------------------------------

/// Wrap a node-set (or fragment) `Value` into an `xmlXPathObject` over the HOST
/// pointers, or NULL when a node cannot be mapped or an allocation fails.
///
/// # Safety
///
/// `nodes` are live host node pointers; the object and the node-set are freshly
/// allocated from the host allocator and the caller owns them.
unsafe fn nodeset_object(nodes: &[*mut XmlNode], rtf: bool) -> Option<*mut XmlXPathObject> {
    // SAFETY: the caller's contract — every pointer is a live host node; the
    // blocks come from the host allocator and are wired field for field like
    // libxml2's own (xpath.c:4300-4317 for the fragment shape).
    unsafe {
        let n = nodes.len();
        let set = xmlMalloc(mem::size_of::<XmlNodeSet>()).cast::<XmlNodeSet>();
        if set.is_null() {
            return None;
        }
        core::ptr::write_bytes(set.cast::<u8>(), 0, mem::size_of::<XmlNodeSet>());
        if n > 0 {
            let tab = xmlMalloc(mem::size_of::<*mut c_void>() * n).cast::<*mut c_void>();
            if tab.is_null() {
                xmlFree(set.cast::<c_void>());
                return None;
            }
            for (i, &p) in nodes.iter().enumerate() {
                *tab.add(i) = p.cast::<c_void>();
            }
            (*set).nodeNr = n as c_int;
            (*set).nodeMax = n as c_int;
            (*set).nodeTab = tab;
        }
        let obj = xmlMalloc(mem::size_of::<XmlXPathObject>()).cast::<XmlXPathObject>();
        if obj.is_null() {
            free_node_set(set);
            return None;
        }
        core::ptr::write_bytes(obj.cast::<u8>(), 0, mem::size_of::<XmlXPathObject>());
        if rtf {
            (*obj).type_ = XPATH_XSLT_TREE;
            // boolval stays 0 — and that is load-bearing: the C's select road
            // answers the variable lookup's COPY, whose XSLT_TREE case falls
            // through to the NODESET case in xmlXPathObjectCopy (the deep-copy
            // block is `#if 0`, xpath.c:5386-5424) and sets boolval 0. That is
            // what keeps xmlXPathFreeObject (xpath.c:5454-5468) on the
            // xmlXPathFreeNodeSet road — freeing the node-set array and NOT
            // the fragment tree, which the transform's RVT list owns. Setting
            // boolval 1 here would free the container under the RVT list.
            // `user` carries the container, as the copy's memcpy does.
            (*obj).user = nodes
                .first()
                .map_or(core::ptr::null_mut(), |&p| p.cast::<c_void>());
        } else {
            (*obj).type_ = XPATH_NODESET;
        }
        (*obj).nodesetval = set.cast::<c_void>();
        Some(obj)
    }
}

/// Free a half-built node-set (the tab first, then the set).
///
/// # Safety
///
/// `set` is a freshly allocated [`XmlNodeSet`] whose `nodeTab` (when non-NULL)
/// was allocated by this road.
unsafe fn free_node_set(set: *mut XmlNodeSet) {
    // SAFETY: the caller's contract — the blocks are ours; xmlFree accepts the
    // host allocator's pointers.
    unsafe {
        if !(*set).nodeTab.is_null() {
            xmlFree((*set).nodeTab.cast::<c_void>());
        }
        xmlFree(set.cast::<c_void>());
    }
}

/// Wrap the evaluated [`Value`] into the object the C's evaluation would have
/// answered, or NULL when a node cannot be mapped or an allocation fails.
///
/// # Safety
///
/// `fwd` is the live host-pointer map of the copy; every node of a node-set or
/// fragment `Value` is mapped in it (the resolver mapped them on the way in).
unsafe fn value_to_object(
    value: &Value,
    fwd: &HashMap<*mut XmlNode, NodeId>,
) -> *mut XmlXPathObject {
    // SAFETY: the caller's contract — the map is the copy's own; the objects
    // are freshly allocated and the caller owns them.
    unsafe {
        let mut rev: HashMap<NodeId, *mut XmlNode> = HashMap::new();
        for (&p, &id) in fwd.iter() {
            rev.insert(id, p);
        }
        match value {
            Value::Nodes(ns) => {
                if ns.is_empty() {
                    let obj = xmlMalloc(mem::size_of::<XmlXPathObject>()).cast::<XmlXPathObject>();
                    if obj.is_null() {
                        return core::ptr::null_mut();
                    }
                    core::ptr::write_bytes(obj.cast::<u8>(), 0, mem::size_of::<XmlXPathObject>());
                    (*obj).type_ = XPATH_NODESET;
                    obj
                } else {
                    let mut ptrs: Vec<*mut XmlNode> = Vec::with_capacity(ns.len());
                    for &n in ns {
                        match rev.get(&n) {
                            Some(&p) => ptrs.push(p),
                            None => return core::ptr::null_mut(),
                        }
                    }
                    match nodeset_object(&ptrs, false) {
                        Some(obj) => obj,
                        None => core::ptr::null_mut(),
                    }
                }
            }
            Value::Rtf(ns) => {
                if ns.is_empty() {
                    let obj = xmlMalloc(mem::size_of::<XmlXPathObject>()).cast::<XmlXPathObject>();
                    if obj.is_null() {
                        return core::ptr::null_mut();
                    }
                    core::ptr::write_bytes(obj.cast::<u8>(), 0, mem::size_of::<XmlXPathObject>());
                    // boolval 0 like every RTF this road answers (the free
                    // road above); the empty set is the degenerate shape.
                    (*obj).type_ = XPATH_XSLT_TREE;
                    obj
                } else {
                    let p = match rev.get(&ns[0]) {
                        Some(&p) => p,
                        None => return core::ptr::null_mut(),
                    };
                    match nodeset_object(&[p], true) {
                        Some(obj) => obj,
                        None => core::ptr::null_mut(),
                    }
                }
            }
            Value::Str(s) => match CString::new(s.as_str()) {
                Ok(c) => xmlXPathNewCString(c.as_ptr().cast::<c_char>()),
                Err(_) => core::ptr::null_mut(),
            },
            Value::Number(n) => {
                let obj = xmlMalloc(mem::size_of::<XmlXPathObject>()).cast::<XmlXPathObject>();
                if obj.is_null() {
                    return core::ptr::null_mut();
                }
                core::ptr::write_bytes(obj.cast::<u8>(), 0, mem::size_of::<XmlXPathObject>());
                (*obj).type_ = XPATH_NUMBER;
                (*obj).floatval = *n;
                obj
            }
            Value::Bool(b) => {
                let obj = xmlMalloc(mem::size_of::<XmlXPathObject>()).cast::<XmlXPathObject>();
                if obj.is_null() {
                    return core::ptr::null_mut();
                }
                core::ptr::write_bytes(obj.cast::<u8>(), 0, mem::size_of::<XmlXPathObject>());
                (*obj).type_ = XPATH_BOOLEAN;
                (*obj).boolval = c_int::from(*b);
                obj
            }
            // The engine never answers an external object from a select.
            Value::External(_) => core::ptr::null_mut(),
        }
    }
}

// ---------------------------------------------------------------------------
// The entry point.
// ---------------------------------------------------------------------------

/// Evaluate a `func:result` select against the host transform and answer the
/// libxml2 object the C's `xmlXPathCompiledEval` (functions.c:753) would have
/// produced — or NULL when this library's engine cannot answer, and the caller
/// falls back to the string road.
///
/// # Safety
///
/// `ctxt` is NULL or a live transform context, `inst` a live `func:result`
/// node, `ns_list`/`ns_nr` the precomp's namespace list (NULL/0 when the
/// element has none). The host tree stays live and unmodified for the call.
pub(super) unsafe fn eval_select_to_object(
    ctxt: *mut c_void,
    inst: *mut c_void,
    ns_list: *mut *mut c_void,
    ns_nr: c_int,
) -> *mut XmlXPathObject {
    // SAFETY: the caller's contract — `ctxt` is a live transform context and
    // `inst` a live node; the select attribute, the document and the context
    // fields are read through the layout mirror; the copy and the evaluation
    // touch no host state (the variable lookup is libxslt's own road).
    unsafe {
        if ctxt.is_null() || inst.is_null() {
            return core::ptr::null_mut();
        }
        let tctx = ctxt.cast::<XsltTransformContext>();
        let xpath_ctxt = (*tctx).xpathCtxt.cast::<XmlXPathContext>();
        if xpath_ctxt.is_null() {
            return core::ptr::null_mut();
        }
        let doc_ptr = (*xpath_ctxt).doc;
        if doc_ptr.is_null() {
            return core::ptr::null_mut();
        }
        // The select string — the same attribute the precomp compiled at
        // stylesheet parse time (functions.c:684-687).
        let sel = xmlGetNsProp(inst, c"select".as_ptr(), core::ptr::null());
        if sel.is_null() {
            return core::ptr::null_mut();
        }
        let sel_str = CStr::from_ptr(sel).to_string_lossy().into_owned();
        xmlFree(sel.cast::<c_void>());
        eval_expr_to_object(
            ctxt,
            doc_ptr,
            (*tctx).node,
            ns_list,
            ns_nr,
            (*xpath_ctxt).proximityPosition,
            (*xpath_ctxt).contextSize,
            &sel_str,
        )
    }
}

/// Evaluate an XPath expression given as a STRING against the host transform
/// and answer the libxml2 object the C's libxml2 evaluation would have
/// produced — or NULL when this library's engine cannot answer, and the caller
/// falls back to the string road. Unlike [`eval_select_to_object`] the
/// expression is handed in directly (the dynamic module's argument, dynamic.c)
/// and the evaluation context — document, node, namespaces, position — is
/// passed in too, so the engine needs NO instruction node: `dyn:evaluate`/
/// `dyn:map` inside a top-level `xsl:variable` (where the string road's
/// `xsltEvalXPathStringNs` fails on the NULL `inst`, templates.c:136) answer
/// here exactly where the C evaluates. A NULL `tctxt` skips the variable
/// lookup (the C's `xmlXPathEval` has no transform context there either).
///
/// # Safety
///
/// `tctxt` is NULL or a live transform context, `doc_ptr` NULL or a live
/// document, `node` NULL or a live node, `ns_list`/`ns_nr` the namespace list
/// (NULL/0 when the context carries none), `pos`/`size` the position fields.
/// The host tree stays live and unmodified for the call.
// The evaluation context is passed field by field (not read off the host's
// XPath context) so the road never mutates host state; the dynamic module's
// map loop moves the context per node, so the fields travel as arguments.
#[allow(clippy::too_many_arguments)]
pub(super) unsafe fn eval_expr_to_object(
    tctxt: *mut c_void,
    doc_ptr: *mut XmlDoc,
    node: *mut XmlNode,
    ns_list: *mut *mut c_void,
    ns_nr: c_int,
    pos: c_int,
    size: c_int,
    expr: &str,
) -> *mut XmlXPathObject {
    // SAFETY: the caller's contract — `tctxt` a live transform context (or
    // NULL), `doc_ptr`/`node` live or NULL; the context fields are read through
    // the layout mirror; the copy and the evaluation touch no host state (the
    // variable lookup is libxslt's own road).
    unsafe {
        let parsed = match safexslt_xpath::parser::parse(expr) {
            Ok(e) => e,
            Err(_) => return core::ptr::null_mut(),
        };
        let eval = match HostEval::new(doc_ptr) {
            Some(e) => e,
            None => return core::ptr::null_mut(),
        };
        let ctx_node = match eval.map_node(node) {
            Some(n) => n,
            None => return core::ptr::null_mut(),
        };
        // The prefixes: the context's namespace list, in order.
        let mut prefixes = BTreeMap::new();
        if !ns_list.is_null() {
            for i in 0..ns_nr {
                let ns = (*ns_list.add(i as usize)).cast::<XmlNs>();
                if ns.is_null() {
                    continue;
                }
                let prefix = if (*ns).prefix.is_null() {
                    String::new()
                } else {
                    cstr((*ns).prefix)
                };
                prefixes.insert(prefix, cstr((*ns).href));
            }
        }
        let resolver = MapResolver(prefixes);
        let host_vars = HostVars {
            ctxt: tctxt,
            eval: &eval,
        };
        let tree = TreeSet::new(&eval.main, &eval);
        let evaluator = Evaluator {
            tree: &tree,
            prefixes: &resolver,
            vars: if tctxt.is_null() {
                None
            } else {
                Some(&host_vars)
            },
            funcs: None,
            log: None,
        };
        let ctx = Context {
            node: ctx_node,
            proximity_position: if pos > 0 { pos as usize } else { 1 },
            context_size: if size > 0 { size as usize } else { 1 },
        };
        let value = match evaluator.eval(&parsed, &ctx) {
            Ok(v) => v,
            Err(_) => return core::ptr::null_mut(),
        };
        value_to_object(&value, &eval.fwd.borrow())
    }
}
