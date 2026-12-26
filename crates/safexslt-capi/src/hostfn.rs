//! The HOST ext-FUNCTION exchange — the capi half of the value road.
//!
//! libxslt reaches a host-registered extension FUNCTION through the XPath
//! engine's FUNC op (xpath.c:13133-13200): the arguments are evaluated into
//! `valueTab[frame..frame+nargs-1]` FIRST, then `context->function` /
//! `functionURI` are set around the call (:13190-13196), the C callback runs
//! (`func(ctxt, nargs)`) and pops its arguments through libxml2's own
//! `valuePop` (:2824-2839) / Return* macros (xpathInternals.h:121-186),
//! pushing exactly ONE result. After the call the engine checks
//! `error == XPATH_EXPRESSION_OK && valueNr == frame + 1` (:13197-13199) —
//! anything else is XPATH_STACK_ERROR.
//!
//! The engine cannot run that protocol itself, because only this crate talks to C, so
//! `TransformContext` has a `HostFnHook` and consults it at exactly that point (the resolver's LAST arm,
//! functions.c:67-68 — PREFIXED names only). This module is the EXCHANGE, in
//! two halves — the conversion ([`push_arg`]/[`take_result`]) and the call
//! ([`build`]/[`build_lookup`]):
//!
//! * `push_arg` builds the value-stack object one argument becomes — libxml2
//!   constructors for the scalars, `NodeSetCreate` + `NodeSetAdd` +
//!   `WrapNodeSet` for a node set, each node mapped through the INPUT doc's
//!   copy-IN FORWARD table (the same mapping the ext-ELEMENT dispatch runs for
//!   its `contextNode`, [`crate::hostext`]). A node of ANOTHER document (a
//!   `document()` fragment, an RTF) has no counterpart there — the loader freed
//!   the host doc after the copy-in — so the caller's resolver answers it from
//!   a copy of the fragment's OWN document, one copy per DocId for the call
//!   (the ARGUMENT twin of [`foreign_result_node`], whose copies die after the
//!   callback and the result have read them: a host that keeps a node past the
//!   call copies it itself — PHP's xsltprocessor.c copies every non-main node
//!   with `xmlDocCopyNode`). A fragment argument additionally carries the
//!   `XPATH_XSLT_TREE` type libxslt stores for one (variables.c:997): a host
//!   reads that type to walk a fragment's children instead of treating its
//!   container as a plain document node.
//! * `take_result` reads the object the callback pushed back into engine
//!   `Value` shape, each node mapped through the input's REVERSE table; a node
//!   the table does not carry (a document the run never saw) is mapped through
//!   a copy of its OWN document registered as a fragment of the run
//!   ([`foreign_result_node`]) — libxslt keeps such nodes live and serialises
//!   them straight (xpath.c:84-91).
//!
//! The CALL half ([`build`]/[`build_lookup`], installed on EVERY capi run by
//! [`crate::apply`]) runs the protocol the FUNC op runs around the callback
//! (xpath.c:13133-13200):
//!
//! * the parser context — `xmlMalloc` + zero-fill, the shape C's
//!   `xmlXPathNewParserContext` leaves (xpath.c:6240-6264): `error` 0,
//!   `base`/`cur` NULL (a raise's `str1 = xmlStrdup(base)` answers NULL for it,
//!   xmlstring.c:72), and the value stack — TEN slots like C's evaluation
//!   context (:6250-6258), `valueNr`/`value` tracked exactly like the pushes
//!   and pops the callback's own macros do (:2824-2886);
//! * the context fields — the run's OWN xpath context (the real libxml2
//!   allocation `new_transform_context` built, transform.c:636-646: the
//!   callback reads and libxml2's raise writes THROUGH it at libxml2's own
//!   offsets, so it is never mirrored) gets `node`/`doc`/`contextSize`/
//!   `proximityPosition` (templates.c:143-177) and `function`/`functionURI`
//!   (xpath.c:13189-13196) and `extra` = the mirror transform context (the
//!   road `xsltXPathGetTransformContext` reads, extensions.c:1405-1410) — all
//!   saved, set and restored around the call; the mirror's OWN `inst` is the
//!   engine's pinned instruction node (transform.c:2399) copied across through
//!   the stylesheet's copy-IN table. The `node`/`doc` pair is the CONTEXT node
//!   the callback reads: an INPUT node rides the forward tables, a FOREIGN
//!   (fragment) node rides the SAME per-DocId fragment copy an argument's node
//!   rides, and `doc` follows it (a host compares the pair — a node of another
//!   document than the context's is "document-external" to it);
//! * the call — the callback through the transmuted pointer (the
//!   [`crate::hostext`] precedent);
//! * the answers — `pctxt->error` → an `EvalError` that prints NOTHING from our
//!   channel (a host raise prints through the HOST's libxml2 inside the
//!   callback: `xmlXPathSetError` routes through `xmlXPathErr`, xpath.c:768-771),
//!   `valueNr != 1` with no error → [`EvalError::StackError`] (xpath.c:13197-
//!   13199 — the FUNC op's own raise, whose line libxml2 DOES write), and the
//!   result object → [`Value`] through [`take_result`];
//! * the frees — every live stack slot, the tab (which `valuePush` may have
//!   REALLOC'd) and the struct, the shape `xmlXPathFreeParserContext` runs
//!   (xpath.c:6277-6285), so the live-block counter stays level.

use safexslt::tree::NumberMap as HashMap;
use std::cell::RefCell;
use std::ffi::{CStr, CString};
use std::ops::Deref;
use std::sync::Arc;

use core::ffi::{c_char, c_int, c_void};

use safexslt::Value;
use safexslt::runtime::{HostFnHook, HostFnLookupHook, TransformContext};
use safexslt::tree::{Document, NodeId};
use safexslt::{EvalError, FnState};

use crate::libxml2::{
    XPATH_BOOLEAN, XPATH_EXPRESSION_OK, XPATH_INVALID_ARITY, XPATH_INVALID_TYPE, XPATH_NODESET,
    XPATH_NUMBER, XPATH_STRING, XPATH_XSLT_TREE, XmlChar, XmlNode, XmlNodeSet, XmlXPathContext,
    XmlXPathObject, XmlXPathParserContext, xmlFree, xmlHashLookup2, xmlMalloc, xmlXPathNewBoolean,
    xmlXPathNewFloat, xmlXPathNewString, xmlXPathNodeSetAdd, xmlXPathNodeSetCreate,
    xmlXPathWrapNodeSet,
};
use crate::pump::PumpEnd;

/// The HOST node an INPUT arena node became — an argument's node pointer.
///
/// The THREE copy-IN forward tables are consulted in order: an ATTRIBUTE or a
/// NAMESPACE-DECLARATION id is in copy-IN's SECOND side table and NOT in the node
/// table (copy_IN's walk returns early for those kinds, so `hosts` never carries
/// them), so `attrs`/`nss` are checked FIRST; a node id falls through to `hosts`.
/// libxslt stores an attribute in a node-set as the attribute's OWN pointer
/// (`_xmlAttr` shares `_xmlNode`'s first 80 bytes, so it is a valid `xmlNodePtr`
/// for the shared prefix, xpath.c:305-310) — the cast below is that shape. A
/// namespace node is a DUPLICATED `xmlNs` in libxml2's own node-sets
/// (xpath.c:3480-3505), which the exchange cannot mint, so the DECLARATION
/// pointer is the closest shape and the duplication is a recorded divergence.
///
/// NULL for a node of another document (a `document()` fragment: its index
/// would collide with the input's) — [`push_arg`]'s node-set arm answers such
/// nodes through its resolver instead — and for an id no table carries. Same
/// mapping the ext-ELEMENT dispatch runs for its `contextNode`
/// ([`crate::hostext`]'s `host_input_node`, node table only — a contextNode is
/// never an attribute or declaration).
pub(crate) fn host_input_node(
    hosts: &[usize],
    attrs: &HashMap<NodeId, usize>,
    nss: &HashMap<NodeId, usize>,
    input_doc_id: u32,
    id: NodeId,
) -> *mut XmlNode {
    if id.doc != input_doc_id {
        return core::ptr::null_mut();
    }
    if let Some(ptr) = attrs.get(&id) {
        return *ptr as *mut XmlNode;
    }
    if let Some(ptr) = nss.get(&id) {
        return *ptr as *mut XmlNode;
    }
    match hosts.get(id.node as usize) {
        Some(ptr) => *ptr as *mut XmlNode,
        None => core::ptr::null_mut(),
    }
}

/// A constructor's answer: NULL is libxml2's OOM shape (xpath.c:5191-5215).
fn non_null(ptr: *mut XmlXPathObject) -> Option<*mut XmlXPathObject> {
    if ptr.is_null() { None } else { Some(ptr) }
}

/// The node set one argument's nodes become.
///
/// The INPUT's own nodes cross through the three copy-IN FORWARD tables; a node
/// of ANOTHER document (a `document()` fragment, an RTF) has no counterpart
/// there — the loader freed the host doc after the copy-in — so `foreign`
/// answers it from a copy of the fragment's own document. A node neither road
/// carries is SKIPPED, like an id no table carries. NULL is the OOM shape.
///
/// # Safety
///
/// As [`push_arg`]: the forward tables are live for the whole run, and
/// `foreign` answers a live node of a document the caller owns and keeps alive
/// for the whole call.
unsafe fn arg_node_set(
    nodes: &[NodeId],
    hosts: &[usize],
    attrs: &HashMap<NodeId, usize>,
    nss: &HashMap<NodeId, usize>,
    input_doc_id: u32,
    foreign: &dyn Fn(NodeId) -> Option<*mut XmlNode>,
) -> Option<*mut XmlNodeSet> {
    // SAFETY: the set builders allocate through libxml2, and every node pointer
    // comes from the tables or the resolver under their contracts above.
    unsafe {
        let set = xmlXPathNodeSetCreate(core::ptr::null_mut());
        if set.is_null() {
            return None;
        }
        for id in nodes {
            let host = if id.doc == input_doc_id {
                host_input_node(hosts, attrs, nss, input_doc_id, *id)
            } else {
                foreign(*id).unwrap_or(core::ptr::null_mut())
            };
            if !host.is_null() {
                // SAFETY: NodeSetAdd appends `host` (a live node, attribute or
                // declaration of the input, or a live node of the caller's
                // fragment copy) to the fresh set; xpath.c:3688-3700.
                xmlXPathNodeSetAdd(set, host);
            }
        }
        Some(set)
    }
}

/// Build the value-stack object one argument becomes.
///
/// The FUNC op evaluates the arguments into `valueTab[frame..]` BEFORE the call
/// (xpath.c:13139-13151) and the host callback pops them through its own
/// `valuePop` (xpath.c:2824-2839) — the objects below are exactly what those
/// pops read. Scalars go through libxml2's own constructors (`xmlXPathNewFloat`
/// xpath.c:5191, `NewBoolean` :5217, `NewString` :5243 — strdups its argument,
/// so a borrowed CString is safe); a node set is built with `NodeSetCreate` +
/// `NodeSetAdd` (xpath.c:3688 — appends, a duplicate is skipped) and wrapped
/// with `xmlXPathWrapNodeSet` (xpath.c:4363 — takes ownership of the set and
/// frees it itself on OOM, :4369, so no arm leaks).
///
/// A `Value::Rtf` builds the SAME node set — its fragment's nodes have no
/// counterpart in the input's table either, so `foreign` answers them from a
/// copy of the fragment's own document — but wraps it as an `XPATH_XSLT_TREE`
/// object with `boolval` 0, the shape libxslt stores and copies for a fragment
/// (variables.c:997/:1006, xpath.c:5386-5423). `xmlXPathStackIsNodeSet` accepts
/// both types (xpathInternals.h:207-210), so a `PopNodeSet` callback reads it
/// the same.
///
/// `foreign` resolves a node of ANOTHER document (a `document()` fragment or
/// an RTF): the caller copies the fragment's document in (cached per DocId)
/// and answers the node's host pointer, or `None` when the document cannot be
/// copied. A node the resolver does not answer is SKIPPED, like an id no table
/// carries.
///
/// `None` answers what the exchange cannot represent: an interior-NUL string
/// (recorded divergence — libxslt would carry the NUL through `xmlStrdup`), a
/// `Value::External` (no host object shape; recorded divergence), or an OOM
/// from libxml2's allocator.
///
/// # Safety
///
/// `hosts`/`attrs`/`nss` are the input's three copy-IN FORWARD tables, live for
/// the whole run; every pointer they carry is a live host object (`xmlNodePtr`,
/// `xmlAttrPtr`, `xmlNsPtr`). `foreign` answers a live node of a document the
/// CALLER owns and keeps alive for the whole call. The returned object is
/// libxml2 memory: the caller pushes it onto the parser context's stack and
/// frees it (directly, or through the host's own pops + the context's cache)
/// with `xmlXPathFreeObject` (xpath.c:5452-5482).
pub unsafe fn push_arg(
    value: &Value,
    hosts: &[usize],
    attrs: &HashMap<NodeId, usize>,
    nss: &HashMap<NodeId, usize>,
    input_doc_id: u32,
    foreign: &dyn Fn(NodeId) -> Option<*mut XmlNode>,
) -> Option<*mut XmlXPathObject> {
    // SAFETY: each arm calls libxml2's own constructor or set builder; every
    // block they return is NULL-checked, and the node pointers come from the
    // forward table (the contract above).
    unsafe {
        match value {
            Value::Bool(b) => non_null(xmlXPathNewBoolean(*b as c_int)),
            Value::Number(n) => non_null(xmlXPathNewFloat(*n)),
            Value::Str(s) => {
                let cstr = CString::new(s.as_str()).ok()?;
                non_null(xmlXPathNewString(cstr.as_ptr() as *const XmlChar))
            }
            Value::Nodes(nodes) => {
                let set = arg_node_set(nodes, hosts, attrs, nss, input_doc_id, foreign)?;
                non_null(xmlXPathWrapNodeSet(set))
            }
            // A result tree fragment crosses as libxslt CARRIES it: an
            // XPATH_XSLT_TREE object over the fragment's container node —
            // `xmlXPathNewValueTree` (variables.c:997) — with `boolval` 0
            // (:1006, "This stops older libxml2 versions from freeing the nodes
            // in the tree"). The variable lookup hands the callback a COPY of
            // that object and the copy keeps the shape (xpath.c:5386 falls
            // through to the NODESET case, which only rebuilds the nodeTab
            // array and sets `boolval = 0`).
            //
            // The TYPE is what a host reads to tell a fragment from a plain
            // node-set: as a NODESET the container is just an ordinary document
            // node, and a host that walks a node-set's ELEMENTS finds nothing
            // under it — the fragment arrives empty. `boolval` stays 0 (the
            // memset above), so a free takes the node-set road and leaves the
            // fragment copies alone (xpath.c:5454-5468).
            Value::Rtf(nodes) => {
                let set = arg_node_set(nodes, hosts, attrs, nss, input_doc_id, foreign)?;
                let obj = xmlXPathWrapNodeSet(set);
                if obj.is_null() {
                    return None;
                }
                (*obj).type_ = XPATH_XSLT_TREE;
                // xmlXPathNewValueTree (xpath.c:4147-4149) puts the tree there too.
                if !(*set).nodeTab.is_null() {
                    (*obj).user = (*(*set).nodeTab).cast();
                }
                Some(obj)
            }
            Value::External(_) => None,
        }
    }
}

/// Read the object the callback pushed back into engine `Value` shape.
///
/// The callback's result sits at `valueTab[0]` after the call (the host's
/// Return* macros push exactly one object, xpathInternals.h:121-186); the
/// caller frees the object itself with `xmlXPathFreeObject` afterwards, so this
/// only READS. NUMBER/BOOLEAN/STRING map straight across; a NODESET — and an
/// XSLT_TREE, which `xmlXPathStackIsNodeSet` accepts beside it
/// (xpathInternals.h:207-210) — maps through `back`, the input's REVERSE
/// table: each entry becomes the arena node it was copied FROM, in `nodeTab`
/// order (libxml2 does not sort a node set here; the sort lives in the string
/// cast, xpath.c:5717-5724).
///
/// `None` answers what the exchange cannot represent: XPATH_UNDEFINED,
/// XPATH_USERS and the XPointer types (no engine value; recorded divergence),
/// or a NULL object. A NULL `stringval` reads as the empty string (the cast's
/// own shape, xpath.c:5761-5768). A node `back` cannot carry is SKIPPED: the
/// caller's `back` already covers a foreign document's nodes through
/// [`foreign_result_node`], so what is left is an attribute node or a node
/// whose document cannot be copied.
///
/// # Safety
///
/// `obj` is NULL or a live libxml2-allocated object whose type and payload are
/// consistent. `back` maps live host nodes to arena ids and is not mutated
/// through the call.
pub unsafe fn take_result(
    obj: *mut XmlXPathObject,
    back: &dyn Fn(*mut XmlNode) -> Option<NodeId>,
) -> Option<Value> {
    // SAFETY: the contract above; the object is the caller's to free.
    unsafe {
        if obj.is_null() {
            return None;
        }
        match (*obj).type_ {
            XPATH_NUMBER => Some(Value::Number((*obj).floatval)),
            XPATH_BOOLEAN => Some(Value::Bool((*obj).boolval != 0)),
            XPATH_STRING => {
                let s = (*obj).stringval;
                if s.is_null() {
                    Some(Value::Str(String::new()))
                } else {
                    Some(Value::Str(
                        CStr::from_ptr(s as *const c_char)
                            .to_string_lossy()
                            .into_owned(),
                    ))
                }
            }
            XPATH_NODESET | XPATH_XSLT_TREE => {
                let set = (*obj).nodesetval;
                let mut out = Vec::new();
                if !set.is_null() {
                    // SAFETY: the set is the object's own payload; `nodeTab`
                    // carries `nodeNr` live node pointers (xpath.h:84-91).
                    let nr = (*set).nodeNr;
                    for i in 0..nr {
                        let node = *(*set).nodeTab.add(i as usize);
                        if node.is_null() {
                            continue;
                        }
                        if let Some(id) = back(node) {
                            out.push(id);
                        }
                    }
                }
                // A tree stays one: no path can start at it.
                if (*obj).type_ == XPATH_XSLT_TREE && matches!(out[..], [root] if root.node == 0) {
                    return Some(Value::Rtf(out));
                }
                Some(Value::Nodes(out))
            }
            _ => None,
        }
    }
}

/// One foreign document's registration: the fragment id its copy joined the
/// run under, plus the copy's REVERSE table (host pointer → arena node, with
/// the copy's ORIGINAL `PRIMARY_DOC` tags — every answer stamps the registered
/// id on the node index only).
pub(crate) type ForeignReg = (u32, HashMap<usize, NodeId>);

/// The per-call cache of [`ForeignReg`]s, by the host document pointer.
pub(crate) type ForeignCache = RefCell<HashMap<usize, ForeignReg>>;

/// The host node of a node outside the input: the host's own one for a tree the host handed
/// in, else one of a copy.
pub(crate) fn fragment_host_node(ctx: &TransformContext<'_>, id: NodeId) -> Option<*mut XmlNode> {
    crate::foreign::host_node(id).or_else(|| crate::frags::host_node(ctx, id))
}

/// The result node a callback returned that the parked INPUT table does not
/// carry — a node of a document the run never saw.
///
/// libxslt keeps such nodes live in the engine and serialises them straight
/// (the node-set object holds raw `xmlNodePtr`, xpath.c:84-91 and :2925-3002);
/// our arena resolves a [`NodeId`] only into a REGISTERED tree, so the node's
/// document is copied in ([`crate::copyin::copy_in`]) and registered as a
/// fragment of the run through `register` (the engine's
/// [`TransformContext::register_foreign_document`]), and the node is answered
/// as its arena counterpart. The HOST owns the document and keeps it alive for
/// the whole call — this road never frees it.
///
/// `cache` remembers one registration per host document: a node-set carrying
/// many nodes of the SAME foreign document must not copy it once per node. The
/// cached tables carry the copy's ORIGINAL `PRIMARY_DOC` tags, so every answer
/// takes the node index only and stamps the registered id on it.
///
/// `None` for a node whose document cannot be read or copied — the exchange
/// drops it, the recorded divergence this road replaces for live documents.
///
/// # Safety
///
/// `node` is a live libxml2 node the host keeps alive for the whole call (the
/// host's own node list holds every node it pushed back until the transform
/// ends); `register` runs the engine's fragment registration on the live run.
pub(crate) fn foreign_result_node(
    node: *mut XmlNode,
    register: &dyn Fn(Document) -> u32,
    cache: &ForeignCache,
) -> Option<NodeId> {
    // SAFETY: see the contract above — `node` is live, and `doc` is its owning
    // document's pointer (`_xmlNode`'s first field, tree.h:491-510).
    let host_doc = unsafe { (*node).doc };
    if host_doc.is_null() {
        return None;
    }
    let key = host_doc as usize;
    if let Some((id, back)) = cache.borrow().get(&key) {
        let local = back.get(&(node as usize)).copied()?;
        return Some(NodeId::new(*id, local.node));
    }
    // SAFETY: `host_doc` is the live document `node` belongs to; `copy_in` only
    // READS it (the host owns the tree and frees it, never this road).
    let copied = unsafe { crate::copyin::copy_in(host_doc) }?;
    let local = copied.arena_node(node)?;
    let (doc, _hosts, back) = copied.into_parts();
    let id = register(doc);
    cache.borrow_mut().insert(key, (id, back));
    Some(NodeId::new(id, local.node))
}

// ---------------------------------------------------------------------------
// The CALL + the INSTALL — the hooks `crate::apply` puts on every capi run.
// ---------------------------------------------------------------------------

/// libxslt's `xmlXPathFunction` (xpath.h:186-190) — the shape of the callback a
/// host's registration carries: `void`, the parser context, the argument count.
/// The transmute below is the [`crate::hostext`] precedent: Rust cannot declare
/// the host's C function type across the DLL boundary without it.
type HostXPathFunction = unsafe extern "C" fn(*mut XmlXPathParserContext, c_int);

/// The value stack's initial slots — C's evaluation context allocates TEN
/// (xpath.c:6250-6258, and `xmlXPathRunEval`'s lazy road :13869-13878 the
/// same); a callback whose pushes exceed them makes libxml2's own `valuePush`
/// realloc the tab (:2864-2881), which stays ours to free.
const STACK_SLOTS: usize = 10;

/// Build the CALL hook the capi installs on every run.
///
/// The captures are the INPUT doc's THREE copy-IN FORWARD tables as owned
/// `usize`s (the node table plus the attribute and namespace-declaration tables
/// — a raw pointer is not `Send`, and the closure rides the deep-stack worker)
/// and its `DocId` — the node table is the same [`crate::hostext::build`]
/// carries, the other two are what let an argument node-set carry an attribute
/// or declaration across the boundary — plus the run's OWN mirror context
/// pointer, the key of the ctx-local function table (the C's funcHash is the
/// context's own; the hooks are built per run for that run's context), and the
/// run's [`Pump`]: the callback call itself crosses to the CALLER's thread
/// (libxslt calls a registered function on the thread that entered the
/// transform), while everything around it stays on the worker.
/// Everything else the body reads comes off [`crate::live`]'s parks (the mirror
/// context, the reverse table), which are read on the worker thread the hook is
/// consulted from — before the dispatch and after it — so the closure stays
/// `Send + Sync`.
pub fn build(
    input_hosts: Arc<Vec<usize>>,
    attr_hosts: impl Deref<Target = HashMap<NodeId, usize>> + Send + Sync + 'static,
    ns_hosts: impl Deref<Target = HashMap<NodeId, usize>> + Send + Sync + 'static,
    input_doc_id: u32,
    ctxt_ptr: usize,
    pump: Arc<PumpEnd>,
) -> HostFnHook {
    Arc::new(
        move |ctx: &TransformContext<'_>,
              name: &str,
              uri: Option<&str>,
              state: &FnState,
              args: Vec<Value>| {
            host_fn_call(
                ctx,
                &input_hosts,
                &attr_hosts,
                &ns_hosts,
                input_doc_id,
                ctxt_ptr,
                &pump,
                name,
                uri,
                state,
                args,
            )
        },
    )
}

/// The SECOND hook: the registry answer `function-available("f:add")` reads.
///
/// libxslt's `xsltFunctionAvailableFunction` (functions.c:1005-1047) routes a
/// prefixed name through the whole resolver, whose LAST arm is the same lookup
/// the call runs (extensions.c:1454-1481) — so a HOST-registered name must
/// answer TRUE. The closure captures the run's mirror context pointer (the
/// ctx-local table's key), so it stays `Send + Sync`; the registries it reads
/// are the capi's own process-global ones.
pub fn build_lookup(ctxt_ptr: usize) -> HostFnLookupHook {
    Arc::new(move |name: &str, uri: &str| lookup_fn_any(ctxt_ptr, name, uri).is_some())
}

/// The lookup the resolver's LAST arm runs — the C's chain: the context's
/// funcHash FIRST (functions.c:77-82 — `xmlHashLookup2(ctxt->funcHash, name,
/// ns_uri)`), the module registry only on a MISS (functions.c:81-82). The
/// ctx-local table is the context's OWN (`xsltRegisterExtFunction`,
/// extensions.c:622-643); its key is the mirror context pointer, captured at
/// build time — the hooks are built per run for that run's context.
fn lookup_fn_any(ctxt_ptr: usize, name: &str, uri: &str) -> Option<*mut c_void> {
    if let Some(found) =
        crate::extreg::lookup_context_function(ctxt_ptr, name.as_bytes(), uri.as_bytes())
    {
        return Some(found);
    }
    // The host may also register a function directly with libxml2.
    let ctxt = ctxt_ptr as *mut crate::libxslt::XsltTransformContext;
    let c_name = CString::new(name).ok()?;
    let c_uri = CString::new(uri).ok()?;
    // SAFETY: the hooks live as long as the run of this context (0 in tests).
    let own = unsafe {
        if ctxt.is_null() || (*ctxt).xpathCtxt.is_null() {
            core::ptr::null_mut()
        } else {
            let xpath = (*ctxt).xpathCtxt.cast::<XmlXPathContext>();
            xmlHashLookup2(
                (*xpath).funcHash,
                c_name.as_ptr().cast(),
                c_uri.as_ptr().cast(),
            )
        }
    };
    if !own.is_null() {
        return Some(own);
    }
    lookup_fn(name, uri)
}

/// `xsltExtModuleFunctionLookup` over the capi's registry (extensions.c:1454
/// -1481 — the lookup does not read its context), or `None` on a MISS.
///
/// A name or URI carrying an interior NUL cannot be expressed as a C string;
/// the resolver's names come from the parser, so this only guards a foreign
/// value and answers `None`.
fn lookup_fn(name: &str, uri: &str) -> Option<*mut c_void> {
    let name = CString::new(name).ok()?;
    let uri = CString::new(uri).ok()?;
    // SAFETY: both CStrings outlive the call, and the registry only READS them
    // (extreg.rs copies the bytes out).
    let found = unsafe {
        crate::extreg::lookup_function(
            name.as_ptr().cast::<c_void>(),
            uri.as_ptr().cast::<c_void>(),
        )
    };
    if found.is_null() { None } else { Some(found) }
}

/// The hook's body — one host function, dispatched exactly the way the FUNC op
/// runs it (xpath.c:13133-13200). Split out of [`build`] so the closure stays a
/// thin adapter and the road reads top to bottom. The ten arguments are the
/// hook's captures (the THREE forward tables, the doc id, the context pointer)
/// plus the engine's call shape — the same threading the C's dispatch carries
/// (the context, the name/URI pair, the evaluated args).
#[allow(clippy::too_many_arguments)]
fn host_fn_call(
    ctx: &TransformContext<'_>,
    input_hosts: &[usize],
    attr_hosts: &HashMap<NodeId, usize>,
    ns_hosts: &HashMap<NodeId, usize>,
    input_doc_id: u32,
    ctxt_ptr: usize,
    pump: &PumpEnd,
    name: &str,
    uri: Option<&str>,
    state: &FnState,
    args: Vec<Value>,
) -> Result<Value, EvalError> {
    // The callback the registries carry — the SAME lookup libxslt's dispatch
    // runs (the context's funcHash FIRST, functions.c:77-82, then the module
    // registry, extensions.c:1454-1481). The engine consults the hook only
    // while the membership hook ([`build_lookup`], the same two tables) answered
    // true, so a MISS and a NULL URI are unreachable; the defensive answers keep
    // the shape (the engine's own `HostFn::call` answers the same variant).
    let uri = match uri {
        Some(u) => u,
        None => return Err(EvalError::UnknownFunction(String::new())),
    };
    let transform = match lookup_fn_any(ctxt_ptr, name, uri) {
        Some(t) => t,
        None => return Err(EvalError::UnknownFunction(String::new())),
    };
    // The run's OWN mirror context (parked by apply.rs on this worker) — the
    // callback reaches it through `xsltXPathGetTransformContext`
    // (extensions.c:1405-1410, `ctxt->context->extra`).
    // SAFETY: [`crate::live::mirror_ctxt`]'s contract — parked by a live run,
    // cleared before its context dies; the hook runs on that same worker.
    let ctxt = match unsafe { crate::live::mirror_ctxt() } {
        Some(c) => c,
        None => return Err(EvalError::InvalidType),
    };
    // The run's OWN xpath context — the real libxml2 allocation
    // `new_transform_context` built over the HOST's doc (transform.c:636-646).
    // The callback reads its fields and libxml2's raise writes THROUGH it at
    // libxml2's own offsets (`xmlXPathErr`'s `lastError`, xpath.c:734-742), so
    // it is never mirrored — only the fields below are saved, set, restored.
    // SAFETY: `ctxt` is the run's OWN live mirror context for the whole call
    // (apply.rs owns it on the caller's frame, blocked in the worker's join);
    // `xpathCtxt` is the live context `new_transform_context` built.
    let xpath = unsafe { (*ctxt).xpathCtxt as *mut XmlXPathContext };
    if xpath.is_null() {
        // Unreachable: a context that built answers a live xpath context.
        return Err(EvalError::InvalidType);
    }

    // The callback may hold nodes of the copies until its result has been read.
    let _copies = crate::frags::Using::start();
    let foreign = |id: NodeId| fragment_host_node(ctx, id);
    let frag_doc =
        |doc: u32| crate::foreign::host_doc(doc).or_else(|| crate::frags::host_doc(ctx, doc));

    // The argument objects FIRST — every one built before the parser context
    // exists, so an unrepresentable argument frees what was built and NEVER
    // calls: the C's parameter-error shape (xpath.c:13150-13159 — a NULL tab
    // slot answers XPATH_INVALID_OPERAND without the call). `push_arg`'s None
    // arms are the recorded divergences (interior-NUL string, External, OOM).
    let mut objs: Vec<*mut XmlXPathObject> = Vec::with_capacity(args.len());
    for arg in &args {
        // SAFETY: [`push_arg`]'s contract — the forward tables are live for the
        // run, and `foreign`'s copies live for the whole call.
        match unsafe {
            push_arg(
                arg,
                input_hosts,
                attr_hosts,
                ns_hosts,
                input_doc_id,
                &foreign,
            )
        } {
            Some(obj) => objs.push(obj),
            None => {
                // SAFETY: the built objects are ours; each owns exactly what it fills.
                for obj in &objs {
                    unsafe { crate::libxml2::xmlXPathFreeObject(*obj) };
                }
                return Err(EvalError::InvalidType);
            }
        }
    }

    // The parser context — xmlMalloc + zero-fill, the shape C's
    // `xmlXPathNewParserContext` leaves (xpath.c:6240-6264). The tab gets at
    // least C's ten slots and never fewer than the arguments, so the callback's
    // pushes never overflow the block before `valuePush`'s own realloc.
    // SAFETY: the contract above — `objs` are live libxml2 objects the caller
    // owns; on `Err` the blocks built inside are freed and the objs are freed
    // here (the caller owns them).
    let pctxt = match unsafe { build_pctxt(&objs, xpath) } {
        Ok(p) => p,
        Err(()) => {
            for obj in &objs {
                unsafe { crate::libxml2::xmlXPathFreeObject(*obj) };
            }
            return Err(EvalError::InvalidType);
        }
    };

    // The context fields the callback reads — saved, set, restored exactly
    // where C sets them: the position pair (templates.c:143-177), the function
    // pair (xpath.c:13189-13196) and `extra` (the road
    // `xsltXPathGetTransformContext` reads). The CStrings back the function
    // name/URI pointers and stay alive across the call.
    // SAFETY: `xpath` is the run's live xpath context for the whole call; the
    // mirror context `ctxt` is the run's OWN, owned by apply.rs on the caller's
    // frame, blocked in the worker's join.
    let old_node = unsafe { (*xpath).node };
    let old_doc = unsafe { (*xpath).doc };
    let old_size = unsafe { (*xpath).contextSize };
    let old_pos = unsafe { (*xpath).proximityPosition };
    let old_func = unsafe { (*xpath).function };
    let old_funcuri = unsafe { (*xpath).functionURI };
    let old_extra = unsafe { (*xpath).extra };
    let old_inst = unsafe { (*ctxt).inst };
    let old_current = unsafe { (*ctxt).node };
    let old_insert = unsafe { (*ctxt).insert };
    let old_output = unsafe { (*ctxt).output };
    // The CONTEXT node and its document — the pair the callback reads. A host
    // compares them: a node of another document than the context's is
    // "document-external" to it (it raises). libxslt hands the callback
    // `xpctxt->node` — the engine's [`FnState::node`] — and the doc it
    // installed for it (transform.c:5090-5096 apply-templates, :5553-5556
    // for-each, variables.c:860-862 a local variable, libxml2 2.11.9 xpath.c:
    // 11636-11647 a predicate candidate: the node's OWN document, EXCEPT a
    // namespace node keeps the enclosing road's — [`TransformContext::
    // call_site_doc`] answers that). An INPUT node rides the forward tables;
    // a FOREIGN node rides the SAME fragment copy an argument's node rides,
    // and the doc field follows it.
    let ctx_doc_id = ctx.call_site_doc(state.node);
    let ctx_node = if state.node.doc == input_doc_id {
        host_input_node(input_hosts, attr_hosts, ns_hosts, input_doc_id, state.node)
    } else {
        foreign(state.node).unwrap_or(core::ptr::null_mut())
    };
    let at = ctx.node.get();
    let current = if at.doc == input_doc_id {
        host_input_node(input_hosts, attr_hosts, ns_hosts, input_doc_id, at)
    } else {
        foreign(at).unwrap_or(core::ptr::null_mut())
    };
    let ctx_doc = if ctx_doc_id != input_doc_id {
        frag_doc(ctx_doc_id)
    } else {
        None
    };
    let name_c = match CString::new(name) {
        Ok(c) => c,
        // Unreachable: the resolver's names come from the parser.
        Err(_) => {
            unsafe { free_pctxt(pctxt) };
            return Err(EvalError::InvalidType);
        }
    };
    let uri_c = match CString::new(uri) {
        Ok(c) => c,
        Err(_) => {
            unsafe { free_pctxt(pctxt) };
            return Err(EvalError::InvalidType);
        }
    };
    unsafe {
        (*xpath).node = ctx_node;
        // The doc field: the INPUT's is the context's OWN (built over it,
        // transform.c:636), so it stays; a FOREIGN document rides the fragment
        // copy, and a doc the copy cannot answer leaves the field untouched —
        // the node is NULL with it, and a host raises "no context node".
        if let Some(doc) = ctx_doc {
            (*xpath).doc = doc;
        }
        (*xpath).contextSize = state.context_size as c_int;
        (*xpath).proximityPosition = state.proximity_position as c_int;
        (*xpath).function = name_c.as_ptr().cast::<XmlChar>();
        (*xpath).functionURI = uri_c.as_ptr().cast::<XmlChar>();
        (*xpath).extra = ctxt.cast::<c_void>();
        // `ctxt->node` is the node of the instruction, not the one of a predicate.
        (*ctxt).node = current;
        // The mirror's `inst` — transform.c:2399: the sequence constructor pins
        // `ctxt->inst` to the instruction it walks; the engine pins its own
        // (`TransformContext::inst`) and the copy runs through the stylesheet's
        // OWN copy-IN table, the same mapping the ext-ELEMENT dispatch uses.
        // Nothing else in the capi writes the field (a fresh context leaves it
        // NULL, context.rs:252), so the restore lands it back exactly.
        // A function can write to the result too, at the place the run has reached.
        // (A global variable is computed before the run announces its context.)
        crate::live::park_context(ctx);
        if let Some(doc) = crate::live::exposed_output() {
            (*ctxt).output = doc.cast();
        }
        if let Some(twin) = crate::live::exposed_insert() {
            (*ctxt).insert = twin;
        }
        if let Some(inst) = ctx.inst_node() {
            (*ctxt).inst = crate::stylesheet::stylesheet_host_node((*ctxt).style, inst)
                .unwrap_or(core::ptr::null_mut());
        }
    }

    // SAFETY: the context outlives this call.
    let _fragments = unsafe { crate::rvt::CallScope::enter(ctxt) };

    // The callback — the transmuted code address (the [`crate::hostext`]
    // precedent).
    // SAFETY: `transform` is a code address the host's own registration handed
    // us; `pctxt` is ours (built above, freed below); the count is the stack's.
    let function: HostXPathFunction =
        unsafe { std::mem::transmute::<usize, HostXPathFunction>(transform as usize) };
    // The call CROSSES to the caller's thread through the pump: libxslt calls a
    // registered function on the thread that entered the transform, and a host
    // that checks its own thread (PHP's stack limit) rejects one from any other.
    // The job carries only the code address and the arguments as `usize`s (a raw
    // pointer is not `Send`); everything the callback reads was set above and is
    // read back below, so the channel's send/recv ordering is the only sync the
    // two threads need.
    let pctxt_ptr = pctxt as usize;
    let argc = args.len() as c_int;
    pump.dispatch(Box::new(move || unsafe {
        function(pctxt_ptr as *mut XmlXPathParserContext, argc)
    }));
    // SAFETY: the run's own context; no expression borrows the result document.
    unsafe { crate::live::sync_insert(ctx) };
    // An expression has no way to carry the error, so it only ends the run.
    // SAFETY: the run's own context.
    let stopped = unsafe { (*ctxt).state } == crate::apply::XSLT_STATE_STOPPED;
    if crate::foreign::take_failure().is_some() || stopped {
        ctx.note_host_stopped();
    }

    // Restore every field the call touched.
    unsafe {
        (*xpath).node = old_node;
        (*xpath).doc = old_doc;
        (*xpath).contextSize = old_size;
        (*xpath).proximityPosition = old_pos;
        (*xpath).function = old_func;
        (*xpath).functionURI = old_funcuri;
        (*xpath).extra = old_extra;
        (*ctxt).node = old_current;
        (*ctxt).inst = old_inst;
        (*ctxt).insert = old_insert;
        (*ctxt).output = old_output;
    }

    // The answers — the tab the callback left (valuePush may have REALLOC'd it,
    // so the free reads the field, not the original pointer).
    let nr = unsafe { (*pctxt).valueNr };
    let error = unsafe { (*pctxt).error };
    if error != XPATH_EXPRESSION_OK {
        // A host raise — `xmlXPathSetError` prints NOTHING itself: the macro
        // routes through `xmlXPathErr`, whose line goes out the HOST's own
        // `xmlGenericError` INSIDE the callback (xpath.c:768-771), so our
        // channel prints nothing and the transform fails on the code alone.
        unsafe { free_pctxt(pctxt) };
        return Err(map_error(error));
    }
    if nr != 1 {
        // xpath.c:13197-13199 — the FUNC op's own check: exactly one push back
        // (frame + 1), else XPATH_STACK_ERROR — raised through `XP_ERROR0`, so
        // libxml2 DOES write its line ("Stack usage error") and the engine
        // prints it through the same variant.
        unsafe { free_pctxt(pctxt) };
        return Err(EvalError::StackError);
    }
    // The result RIDES THE LIVE SLOT: `take_result` only READS it and
    // `free_pctxt` releases every live slot `[0..valueNr)` — the result among
    // them — so nothing frees it twice. (C's FUNC op pops the result off the
    // stack before the context is freed, xpath.c:13197-13200, so C's own
    // `xmlXPathFreeParserContext` never sees it either.)
    let result = unsafe { *(*pctxt).valueTab.add(0) };
    // A node-set can carry nodes of a document the run never saw (the host's
    // own documents): the parked input table does not carry them, so each is
    // mapped through a copy of its OWN document registered as a fragment of the
    // run — one registration per document, cached for the call. This also covers
    // a node the callback pushed back out of the ARGUMENT-side fragment copies
    // ([`frags`]): they are still alive here and are freed just below.
    let foreign_results: ForeignCache = RefCell::new(HashMap::default());
    let value = unsafe {
        take_result(result, &|node: *mut XmlNode| -> Option<NodeId> {
            if let Some(id) = crate::foreign::engine_node(ctx, (*ctxt).style, node) {
                return Some(id);
            }
            // SAFETY: `node` is live for the whole call — the host's node list
            // holds every node it pushed back until the transform ends; `ctx`
            // is the live run this hook runs on.
            foreign_result_node(node, &|d| ctx.register_local_document(d), &foreign_results)
        })
    };
    unsafe { free_pctxt(pctxt) };
    match value {
        Some(v) => Ok(v),
        // The exchange cannot represent the pushed type (XPATH_UNDEFINED,
        // XPATH_USERS, the XPointer types, NULL) — the recorded divergence.
        None => Err(EvalError::InvalidType),
    }
}

/// `xsltFunctionNodeSet` (extra.c:128-147): a fragment becomes a node-set, in place.
///
/// # Safety
///
/// `pctxt` is NULL or the live parser context of a function call.
pub unsafe fn node_set_function(pctxt: *mut XmlXPathParserContext, nargs: c_int) {
    if pctxt.is_null() {
        return;
    }
    // SAFETY: the contract above; `extra` is the transform context of the run.
    unsafe {
        let value = (*pctxt).value;
        let failure = if nargs != 1 {
            Some((
                XPATH_INVALID_ARITY,
                &b"node-set() : expects one result-tree arg\n"[..],
            ))
        } else if value.is_null() || !matches!((*value).type_, XPATH_XSLT_TREE | XPATH_NODESET) {
            Some((
                XPATH_INVALID_TYPE,
                &b"node-set() invalid arg expecting a result tree\n"[..],
            ))
        } else {
            (*value).type_ = XPATH_NODESET;
            None
        };
        if let Some((code, text)) = failure {
            let xpath = (*pctxt).context;
            let ctxt = if xpath.is_null() {
                core::ptr::null_mut()
            } else {
                (*xpath)
                    .extra
                    .cast::<crate::libxslt::XsltTransformContext>()
            };
            crate::errhook::transform_error(
                ctxt,
                core::ptr::null_mut(),
                core::ptr::null_mut(),
                text,
            );
            (*pctxt).error = code;
        }
    }
}

/// `xsltXPathFunctionLookup` (functions.c:61-90): the functions of the context, then the
/// registered modules.
///
/// # Safety
///
/// `xpath` is NULL or a live XPath context, the strings NULL or NUL-terminated.
pub unsafe fn xpath_function_lookup(
    xpath: *mut XmlXPathContext,
    name: *const XmlChar,
    uri: *const XmlChar,
) -> *mut c_void {
    if xpath.is_null() || name.is_null() || uri.is_null() {
        return core::ptr::null_mut();
    }
    // SAFETY: the contract above.
    unsafe {
        let own = xmlHashLookup2((*xpath).funcHash, name, uri);
        if own.is_null() {
            crate::extreg::lookup_function(name.cast(), uri.cast())
        } else {
            own
        }
    }
}

/// Build the parser context over the argument objects: xmlMalloc + zero-fill
/// (the shape `xmlXPathNewParserContext` leaves, xpath.c:6240-6264) and the
/// value stack — at least C's ten slots, never fewer than the arguments — with
/// `valueNr`/`value` tracked exactly like the pushes the engine's own ARG step
/// leaves behind (xpath.c:13139-13151). On success the tab OWNS `objs`.
/// `Err(())` answers an OOM, with every block it built released; `objs` stay
/// the caller's to free.
///
/// # Safety
///
/// `objs` are live libxml2 objects the caller owns for the whole call.
unsafe fn build_pctxt(
    objs: &[*mut XmlXPathObject],
    xpath: *mut XmlXPathContext,
) -> Result<*mut XmlXPathParserContext, ()> {
    // SAFETY: the blocks are fresh libxml2 allocations of the mirrors' own
    // sizes, zero-filled before any field is read.
    unsafe {
        let slots = STACK_SLOTS.max(objs.len());
        let size = core::mem::size_of::<XmlXPathParserContext>();
        let raw = xmlMalloc(size);
        if raw.is_null() {
            return Err(());
        }
        let pctxt = raw.cast::<XmlXPathParserContext>();
        core::ptr::write_bytes(pctxt.cast::<u8>(), 0, size);
        let tab_size = slots * core::mem::size_of::<*mut XmlXPathObject>();
        let tab_raw = xmlMalloc(tab_size);
        if tab_raw.is_null() {
            xmlFree(pctxt.cast::<c_void>());
            return Err(());
        }
        let tab = tab_raw.cast::<*mut XmlXPathObject>();
        core::ptr::write_bytes(tab.cast::<u8>(), 0, tab_size);
        for (i, obj) in objs.iter().enumerate() {
            *tab.add(i) = *obj;
        }
        (*pctxt).context = xpath;
        (*pctxt).valueTab = tab;
        (*pctxt).valueNr = objs.len() as c_int;
        (*pctxt).valueMax = slots as c_int;
        (*pctxt).value = if objs.is_empty() {
            core::ptr::null_mut()
        } else {
            *tab.add(objs.len() - 1)
        };
        Ok(pctxt)
    }
}

/// Free the parser context's leftovers — every live slot `[0..valueNr)`, the
/// tab (its CURRENT pointer: `valuePush` may have realloc'd it) and the struct:
/// the shape `xmlXPathFreeParserContext` runs (xpath.c:6277-6285), minus the
/// release-to-cache arm, which is unobservable (the slots are freed either way;
/// the callback's own pops already released what they took).
///
/// # Safety
///
/// `pctxt` is the exchange's own context, live for the whole call.
unsafe fn free_pctxt(pctxt: *mut XmlXPathParserContext) {
    // SAFETY: the contract above; the slots are the stack's own.
    unsafe {
        let tab = (*pctxt).valueTab;
        let nr = (*pctxt).valueNr;
        if !tab.is_null() {
            for i in 0..nr.max(0) {
                let obj = *tab.add(i as usize);
                if !obj.is_null() {
                    crate::libxml2::xmlXPathFreeObject(obj);
                }
            }
            xmlFree(tab.cast::<c_void>());
        }
        xmlFree(pctxt.cast::<c_void>());
    }
}

/// A host raise's code → the engine variant. The two codes the engine carries
/// silent twins for map straight across; EVERY other code answers the silent
/// catch-all — a host raise prints through the HOST's libxml2 inside the
/// callback (`xmlXPathSetError` → `xmlXPathErr` → `xmlGenericError`,
/// xpath.c:768-771), so our channel prints NOTHING. The engine has no variant
/// for the host's other codes; the choice is unobservable because every
/// candidate fails the transform without a line of its own.
fn map_error(code: c_int) -> EvalError {
    match code {
        XPATH_INVALID_ARITY => EvalError::InvalidArity,
        _ => EvalError::InvalidType,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apply::tests::{input_doc, lock, template_style_doc};
    use crate::libxml2::{
        XPATH_INVALID_TYPE, XPATH_UNDEFINED, XPATH_USERS, XmlDoc, xmlAddChild,
        xmlDocSetRootElement, xmlFreeDoc, xmlFreeNode, xmlNewDoc, xmlNewDocNode, xmlNewDocText,
        xmlNewNode, xmlNewNs, xmlNewNsProp, xmlNewProp, xmlSetNs, xmlStrdup, xmlXPathFreeNodeSet,
        xmlXPathFreeObject,
    };
    use crate::libxslt::XsltTransformContext;
    use crate::stylesheet::{free_stylesheet, lookup_engine, parse_stylesheet_doc};
    use std::sync::Mutex;

    fn cz(s: &CStr) -> *const XmlChar {
        s.as_ptr() as *const XmlChar
    }

    /// The pump argument of a test-built hook: INLINE mode — the test thread
    /// runs the hook synchronously, so there is no worker to cross to and no
    /// server on the channel; the callback runs where it stands.
    fn inline_pump() -> Arc<PumpEnd> {
        let (pump, end) = crate::pump::Pump::new();
        pump.set_inline();
        Arc::new(end)
    }

    /// A foreign-document resolver that answers NOTHING — the tables-only shape
    /// the pre-fragment tests pinned (a foreign node is then SKIPPED).
    fn no_foreign(_id: NodeId) -> Option<*mut XmlNode> {
        None
    }

    /// The host doc `copied` built — freed when the test ends (the stored host
    /// pointers dangle after, exactly like the copy-in tests note).
    struct HostDoc(*mut XmlDoc);

    impl Drop for HostDoc {
        fn drop(&mut self) {
            // SAFETY: we own the doc; xmlFreeDoc frees the tree (tree.c:1253).
            unsafe {
                xmlFreeDoc(self.0);
            }
        }
    }

    /// `<r><i>1a</i><i>2</i><i>3</i></r>` copied in: the host doc (the test
    /// frees it), the arena doc, the FORWARD table as `usize`s, the REVERSE
    /// table and the three `<i>` NodeIds.
    ///
    /// # Safety
    ///
    /// The host doc is ours for the whole closure and outlives every assertion.
    unsafe fn copied() -> (
        HostDoc,
        safexslt::tree::Document,
        Vec<usize>,
        HashMap<usize, NodeId>,
        Vec<NodeId>,
    ) {
        // SAFETY: we own the doc; the copy only reads it.
        unsafe {
            let doc = xmlNewDoc(cz(c"1.0"));
            assert!(!doc.is_null());
            let root = xmlNewDocNode(doc, core::ptr::null_mut(), cz(c"r"), core::ptr::null());
            assert!(!root.is_null());
            xmlDocSetRootElement(doc, root);
            for text in [c"1a", c"2", c"3"] {
                let i = xmlNewDocNode(doc, core::ptr::null_mut(), cz(c"i"), core::ptr::null());
                assert!(!i.is_null());
                let t = xmlNewDocText(doc, cz(text));
                assert!(!t.is_null());
                assert!(!xmlAddChild(i, t).is_null());
                assert!(!xmlAddChild(root, i).is_null());
            }
            let copied = crate::copyin::copy_in(doc).expect("a host doc copies in");
            let (arena, hosts, back) = copied.into_parts();
            let hosts_usize: Vec<usize> = hosts.iter().map(|p| *p as usize).collect();
            // The arena's node 0 is the synthetic document root (the copy-IN
            // registers the host `xmlDoc` there); "r" is its child.
            let r = arena.children(arena.root())[0];
            let kids = arena.children(r).to_vec();
            assert_eq!(kids.len(), 3, "three <i> children");
            (HostDoc(doc), arena, hosts_usize, back, kids)
        }
    }

    /// The scalars ride libxml2's constructors: the object carries the type tag
    /// and the payload the host's Pop functions read (xpath.c:2925-3002).
    #[test]
    fn push_arg_builds_the_scalar_objects() {
        let _alone = crate::apply::tests::lock();
        let (_doc, arena, hosts, _back, _kids) = unsafe { copied() };
        let doc_id = arena.root().doc;
        // SAFETY: the constructors allocate through libxml2; every block is
        // freed here (the objects own exactly what they fill).
        unsafe {
            let t = push_arg(
                &Value::Bool(true),
                &hosts,
                &HashMap::default(),
                &HashMap::default(),
                doc_id,
                &no_foreign,
            )
            .expect("a bool builds");
            assert_eq!((*t).type_, XPATH_BOOLEAN);
            assert_eq!((*t).boolval, 1);
            xmlXPathFreeObject(t);

            let t = push_arg(
                &Value::Bool(false),
                &hosts,
                &HashMap::default(),
                &HashMap::default(),
                doc_id,
                &no_foreign,
            )
            .expect("a bool builds");
            assert_eq!((*t).type_, XPATH_BOOLEAN);
            assert_eq!((*t).boolval, 0);
            xmlXPathFreeObject(t);

            let t = push_arg(
                &Value::Number(3.5),
                &hosts,
                &HashMap::default(),
                &HashMap::default(),
                doc_id,
                &no_foreign,
            )
            .expect("a number builds");
            assert_eq!((*t).type_, XPATH_NUMBER);
            assert_eq!((*t).floatval, 3.5);
            xmlXPathFreeObject(t);

            let t = push_arg(
                &Value::Str("1A".to_string()),
                &hosts,
                &HashMap::default(),
                &HashMap::default(),
                doc_id,
                &no_foreign,
            )
            .expect("a string builds");
            assert_eq!((*t).type_, XPATH_STRING);
            assert_eq!(
                CStr::from_ptr((*t).stringval as *const c_char).to_string_lossy(),
                "1A"
            );
            xmlXPathFreeObject(t);
        }
    }

    /// A node set rides `NodeSetCreate` + `NodeSetAdd` + `WrapNodeSet`: the
    /// object is a NODESET whose `nodeTab` carries the FORWARD table's host
    /// pointers, in order. A node of ANOTHER document rides `foreign`: answered
    /// with a live node it crosses over, unanswered it is SKIPPED (like an id
    /// no table carries). An Rtf rides the SAME arm.
    #[test]
    fn push_arg_builds_the_node_set_object() {
        let _alone = crate::apply::tests::lock();
        let (_doc, arena, hosts, _back, kids) = unsafe { copied() };
        let doc_id = arena.root().doc;
        // SAFETY: the set builders allocate through libxml2; the wrapped object
        // owns the set (FreeObject frees it, xpath.c:5463-5467).
        unsafe {
            let t = push_arg(
                &Value::Nodes(kids.clone()),
                &hosts,
                &HashMap::default(),
                &HashMap::default(),
                doc_id,
                &no_foreign,
            )
            .expect("a set builds");
            assert_eq!((*t).type_, XPATH_NODESET);
            let set = (*t).nodesetval;
            assert!(!set.is_null());
            assert_eq!((*set).nodeNr, 3);
            for (i, id) in kids.iter().enumerate() {
                assert_eq!(*(*set).nodeTab.add(i) as usize, hosts[id.node as usize]);
            }
            xmlXPathFreeObject(t);

            // A foreign document's node with a resolver answering NOTHING: the
            // entry is skipped — an empty set.
            let foreign = NodeId {
                doc: doc_id + 1,
                node: 0,
                ns_owner: None,
            };
            let t = push_arg(
                &Value::Nodes(vec![foreign]),
                &hosts,
                &HashMap::default(),
                &HashMap::default(),
                doc_id,
                &no_foreign,
            )
            .expect("a set builds");
            assert_eq!((*t).type_, XPATH_NODESET);
            assert_eq!((*(*t).nodesetval).nodeNr, 0);
            xmlXPathFreeObject(t);

            // The SAME node, resolver answering a live host node: the set carries
            // it — the fragment road (the resolver copies the fragment's document
            // in and answers the node's host pointer).
            let host = hosts[kids[0].node as usize] as *mut XmlNode;
            let resolver = |id: NodeId| -> Option<*mut XmlNode> {
                assert_eq!(id.doc, doc_id + 1, "only foreign nodes ride the resolver");
                assert_eq!(id.node, 0);
                Some(host)
            };
            let t = push_arg(
                &Value::Nodes(vec![foreign]),
                &hosts,
                &HashMap::default(),
                &HashMap::default(),
                doc_id,
                &resolver,
            )
            .expect("a set builds");
            assert_eq!((*t).type_, XPATH_NODESET);
            let set = (*t).nodesetval;
            assert_eq!((*set).nodeNr, 1);
            assert_eq!(*(*set).nodeTab.add(0) as usize, host as usize);
            xmlXPathFreeObject(t);

            // An Rtf rides the SAME node-set road but carries libxslt's fragment
            // TYPE: the resolver answers its container node.
            let t = push_arg(
                &Value::Rtf(vec![foreign]),
                &hosts,
                &HashMap::default(),
                &HashMap::default(),
                doc_id,
                &resolver,
            )
            .expect("a set builds");
            assert_eq!((*t).type_, XPATH_XSLT_TREE);
            assert_eq!((*(*t).nodesetval).nodeNr, 1);
            xmlXPathFreeObject(t);
        }
    }

    /// A fragment argument crosses as libxslt carries it: `XPATH_XSLT_TREE` over
    /// the container node with `boolval` 0 (variables.c:997/:1006) — the type is
    /// what a host reads to walk the fragment's children, and `boolval` 0 keeps
    /// a free off the tree road so the caller's copy survives it.
    #[test]
    fn an_rtf_argument_carries_the_fragment_type() {
        let _alone = crate::apply::tests::lock();
        let (_doc, arena, hosts, _back, kids) = unsafe { copied() };
        let doc_id = arena.root().doc;
        let foreign = NodeId {
            doc: doc_id + 1,
            node: 0,
            ns_owner: None,
        };
        // The container node the resolver answers (index 0 of a fragment copy).
        let container = hosts[kids[0].node as usize] as *mut XmlNode;
        let resolver = |id: NodeId| -> Option<*mut XmlNode> {
            assert_eq!(id.doc, doc_id + 1);
            assert_eq!(id.node, 0);
            Some(container)
        };
        // SAFETY: `push_arg` builds through libxml2's own constructors and the
        // object is ours to free.
        unsafe {
            let t = push_arg(
                &Value::Rtf(vec![foreign]),
                &hosts,
                &HashMap::default(),
                &HashMap::default(),
                doc_id,
                &resolver,
            )
            .expect("a fragment argument builds");
            assert_eq!((*t).type_, XPATH_XSLT_TREE);
            // libxslt zeroes it (:1006) — a free then takes the node-set road
            // (xpath.c:5454-5468) and the caller's copy is untouched.
            assert_eq!((*t).boolval, 0);
            let set = (*t).nodesetval;
            assert_eq!((*set).nodeNr, 1);
            assert_eq!(*(*set).nodeTab.add(0) as usize, container as usize);
            xmlXPathFreeObject(t);
        }
    }

    /// The four side-table maps a copy-IN produces (forward + reverse, attr +
    /// ns), extracted BEFORE `into_parts()` drops them — the same extraction
    /// apply.rs runs on every capi run.
    struct Side {
        attr_fwd: HashMap<NodeId, usize>,
        ns_fwd: HashMap<NodeId, usize>,
        attr_back: HashMap<usize, NodeId>,
        ns_back: HashMap<usize, NodeId>,
    }

    /// `<r xmlns:p="urn:p" p:x="1" av="2">text</r>` copied in, with the side
    /// tables extracted beside it.
    ///
    /// # Safety
    ///
    /// The host doc is ours for the whole closure and outlives every assertion.
    unsafe fn copied_with_side() -> (
        HostDoc,
        safexslt::tree::Document,
        Vec<usize>,
        HashMap<usize, NodeId>,
        Side,
    ) {
        // SAFETY: we own the doc; the copy only reads it.
        unsafe {
            let doc = xmlNewDoc(cz(c"1.0"));
            assert!(!doc.is_null());
            let root = xmlNewDocNode(doc, core::ptr::null_mut(), cz(c"r"), core::ptr::null());
            assert!(!root.is_null());
            let p = xmlNewNs(root, cz(c"urn:p"), cz(c"p"));
            assert!(!p.is_null());
            assert!(!xmlNewNsProp(root, p, cz(c"x"), cz(c"1")).is_null());
            assert!(!xmlNewProp(root, cz(c"av"), cz(c"2")).is_null());
            let t = xmlNewDocText(doc, cz(c"text"));
            assert!(!t.is_null());
            assert!(!xmlAddChild(root, t).is_null());
            xmlDocSetRootElement(doc, root);
            let copied = crate::copyin::copy_in(doc).expect("a host doc copies in");
            let side = {
                let s = copied.side();
                Side {
                    attr_fwd: s
                        .attr_hosts
                        .iter()
                        .map(|(&k, v)| (k, *v as usize))
                        .collect(),
                    ns_fwd: s.ns_hosts.iter().map(|(&k, v)| (k, *v as usize)).collect(),
                    attr_back: s.attr_back.clone(),
                    ns_back: s.ns_back.clone(),
                }
            };
            let (arena, hosts, back) = copied.into_parts();
            let hosts_usize: Vec<usize> = hosts.iter().map(|p| *p as usize).collect();
            (HostDoc(doc), arena, hosts_usize, back, side)
        }
    }

    /// An attribute or a namespace declaration crosses FORWARD through the side
    /// tables: an XPath result CAN hold `//@foo` or `//namespace::*` nodes, and
    /// the node set the callback receives carries the `xmlAttrPtr` / `xmlNsPtr`
    /// — pointers the node table NEVER holds (copy-IN registers only the node
    /// kinds; the walk returns early for the two), so the side tables answer
    /// FIRST. An attribute rides its OWN pointer (the shape the node-set
    /// comparator compares, xpath.c:305-310); a declaration the declaration
    /// pointer — libxml2's own node-set DUPLICATES the ns (xpath.c:3480-3505),
    /// so the declaration is the closest shape (the recorded divergence).
    #[test]
    fn attr_and_ns_nodes_cross_forward_over_the_side_tables() {
        let _alone = crate::apply::tests::lock();
        // SAFETY: the doc is ours for the whole test; every object is freed here.
        unsafe {
            let (_doc, arena, hosts, _back, side) = copied_with_side();
            let doc_id = arena.root().doc;
            let r = arena.children(arena.root())[0];
            let attr_id = arena.get(r).attrs[0];
            let ns_id = arena.get(r).ns_defs[0];
            let attr_ptr = side.attr_fwd[&attr_id];
            let ns_ptr = side.ns_fwd[&ns_id];
            // The node table alone cannot carry them: the attribute's slot is
            // never registered (the walk returns early for the kind), so it is
            // the empty slot (0) or absent — exactly why the side tables answer
            // first.
            if let Some(p) = hosts.get(attr_id.node as usize) {
                assert_eq!(*p, 0, "the node table carries no attribute");
            }
            assert_eq!(
                host_input_node(&hosts, &side.attr_fwd, &side.ns_fwd, doc_id, attr_id) as usize,
                attr_ptr
            );
            assert_eq!(
                host_input_node(&hosts, &side.attr_fwd, &side.ns_fwd, doc_id, ns_id) as usize,
                ns_ptr
            );
            // push_arg's node set carries both, in order.
            let t = push_arg(
                &Value::Nodes(vec![attr_id, ns_id]),
                &hosts,
                &side.attr_fwd,
                &side.ns_fwd,
                doc_id,
                &no_foreign,
            )
            .expect("a set builds");
            assert_eq!((*t).type_, XPATH_NODESET);
            let set = (*t).nodesetval;
            assert_eq!((*set).nodeNr, 2);
            assert_eq!(*(*set).nodeTab.add(0) as usize, attr_ptr);
            assert_eq!(*(*set).nodeTab.add(1) as usize, ns_ptr);
            xmlXPathFreeObject(t);
        }
    }

    /// The REVERSE direction, end to end: apply.rs merges the side tables' back
    /// maps into the node table BEFORE parking it on the worker, so a host
    /// pointer that IS an attribute or declaration answers its arena id through
    /// [`crate::live::arena_node`] — the road [`take_result`] walks when the
    /// callback hands a node set back. Addresses are the identity and the node
    /// table never carries the two kinds (the walk returns early for them), so
    /// the merge cannot collide.
    #[test]
    fn the_merged_back_table_reads_attr_and_ns_nodes_back() {
        let _alone = crate::apply::tests::lock();
        // SAFETY: the doc is ours for the whole test; the park is cleared here.
        unsafe {
            let (_doc, arena, hosts, back, side) = copied_with_side();
            let r = arena.children(arena.root())[0];
            let attr_id = arena.get(r).attrs[0];
            let ns_id = arena.get(r).ns_defs[0];
            let attr_ptr = side.attr_fwd[&attr_id] as *mut XmlNode;
            let ns_ptr = side.ns_fwd[&ns_id] as *mut XmlNode;
            // The merge apply.rs runs before parking the table on the worker.
            let mut back = back;
            back.extend(side.attr_back);
            back.extend(side.ns_back);
            // A node set carrying the two host pointers — the shape a callback
            // pushes when it hands an attribute or declaration back.
            let set = xmlXPathNodeSetCreate(core::ptr::null_mut());
            assert!(!set.is_null());
            xmlXPathNodeSetAdd(set, attr_ptr);
            xmlXPathNodeSetAdd(set, ns_ptr);
            let t = xmlXPathWrapNodeSet(set);
            assert!(!t.is_null());
            crate::live::park_back(&back);
            assert_eq!(
                take_result(t, &crate::live::arena_node),
                Some(Value::Nodes(vec![attr_id, ns_id])),
                "the merged table answers both pointers"
            );
            // A node pointer still answers its id — the merge changed nothing else.
            assert_eq!(
                crate::live::arena_node(hosts[r.node as usize] as *mut XmlNode),
                Some(r)
            );
            xmlXPathFreeObject(t);
            crate::live::clear();
        }
    }

    /// An interior-NUL string has no `xmlChar` shape: `None` — the recorded
    /// divergence (libxslt would carry the NUL through `xmlStrdup`). The
    /// `Value::External` arm answers `None` too; an `Expr` is not constructible
    /// from this crate, so that arm is pinned by the compiler's exhaustiveness
    /// instead.
    #[test]
    fn push_arg_answers_none_for_what_it_cannot_carry() {
        let _alone = crate::apply::tests::lock();
        let (_doc, arena, hosts, _back, _kids) = unsafe { copied() };
        let doc_id = arena.root().doc;
        // SAFETY: the forward table is live for the whole call.
        unsafe {
            assert!(
                push_arg(
                    &Value::Str("a\0b".to_string()),
                    &hosts,
                    &HashMap::default(),
                    &HashMap::default(),
                    doc_id,
                    &no_foreign
                )
                .is_none(),
                "an interior NUL has no xmlChar shape"
            );
        }
    }

    /// The result reads straight across: NUMBER/BOOLEAN/STRING.
    #[test]
    fn take_result_reads_the_scalars_back() {
        let _alone = crate::apply::tests::lock();
        let (_doc, _arena, _hosts, back, _kids) = unsafe { copied() };
        let map = |p: *mut XmlNode| back.get(&(p as usize)).copied();
        // SAFETY: the constructors allocate through libxml2; every block is
        // freed here (the objects own exactly what they fill).
        unsafe {
            let t = xmlXPathNewFloat(3.5);
            assert!(!t.is_null());
            assert_eq!(take_result(t, &map), Some(Value::Number(3.5)));
            xmlXPathFreeObject(t);

            let t = xmlXPathNewBoolean(1);
            assert!(!t.is_null());
            assert_eq!(take_result(t, &map), Some(Value::Bool(true)));
            xmlXPathFreeObject(t);

            let t = xmlXPathNewString(cz(c"1A"));
            assert!(!t.is_null());
            assert_eq!(take_result(t, &map), Some(Value::Str("1A".to_string())));
            xmlXPathFreeObject(t);
        }
    }

    /// A NODESET result maps through the REVERSE table in `nodeTab` order; an
    /// XSLT_TREE rides the same arm (`xmlXPathStackIsNodeSet` accepts both,
    /// xpathInternals.h:207-210). A node the table does not carry — one the
    /// copy never saw — is SKIPPED, the recorded divergence.
    #[test]
    fn take_result_reads_a_node_set_back() {
        let _alone = crate::apply::tests::lock();
        let (_doc, _arena, hosts, back, kids) = unsafe { copied() };
        let map = |p: *mut XmlNode| back.get(&(p as usize)).copied();
        // SAFETY: the set builders allocate through libxml2; the wrapped object
        // owns the set (FreeObject frees it, xpath.c:5463-5467). The XSLT_TREE
        // object is built the way globals.rs builds one (xmlMalloc + zero-fill +
        // the pinned mirror's own size); `orphan` is a standalone node the copy
        // never saw, freed with xmlFreeNode.
        unsafe {
            let set = xmlXPathNodeSetCreate(core::ptr::null_mut());
            assert!(!set.is_null());
            assert_eq!(
                xmlXPathNodeSetAdd(set, hosts[kids[1].node as usize] as *mut XmlNode),
                0
            );
            let t = xmlXPathWrapNodeSet(set);
            assert!(!t.is_null());
            assert_eq!(take_result(t, &map), Some(Value::Nodes(vec![kids[1]])));
            xmlXPathFreeObject(t);

            // The SAME kind of set, tagged XSLT_TREE: the same answer.
            let size = core::mem::size_of::<XmlXPathObject>();
            let raw = xmlMalloc(size);
            assert!(!raw.is_null());
            let t = raw.cast::<XmlXPathObject>();
            core::ptr::write_bytes(t.cast::<u8>(), 0, size);
            (*t).type_ = XPATH_XSLT_TREE;
            let set2 = xmlXPathNodeSetCreate(core::ptr::null_mut());
            assert!(!set2.is_null());
            assert_eq!(
                xmlXPathNodeSetAdd(set2, hosts[kids[1].node as usize] as *mut XmlNode),
                0
            );
            (*t).nodesetval = set2;
            assert_eq!(take_result(t, &map), Some(Value::Nodes(vec![kids[1]])));
            xmlXPathFreeObject(t);

            // An unmappable entry (a node the copy never saw) is skipped.
            let orphan = xmlNewNode(core::ptr::null_mut(), cz(c"orphan"));
            assert!(!orphan.is_null());
            let set3 = xmlXPathNodeSetCreate(core::ptr::null_mut());
            assert!(!set3.is_null());
            assert_eq!(xmlXPathNodeSetAdd(set3, orphan), 0);
            let t = xmlXPathWrapNodeSet(set3);
            assert!(!t.is_null());
            assert_eq!(take_result(t, &map), Some(Value::Nodes(vec![])));
            xmlXPathFreeObject(t);
            xmlFreeNode(orphan);
        }
    }

    /// The shapes the exchange cannot represent answer `None`: XPATH_UNDEFINED,
    /// XPATH_USERS and a NULL object.
    #[test]
    fn take_result_answers_none_for_what_it_cannot_carry() {
        let _alone = crate::apply::tests::lock();
        let (_doc, _arena, _hosts, back, _kids) = unsafe { copied() };
        let map = |p: *mut XmlNode| back.get(&(p as usize)).copied();
        // SAFETY: each block is a fresh libxml2 allocation of the mirror's own
        // size, written once here; FreeObject frees a type-0/8 block with a
        // plain xmlFree (xpath.c:5452-5482 — no payload arm matches).
        unsafe {
            for ty in [XPATH_UNDEFINED, XPATH_USERS] {
                let size = core::mem::size_of::<XmlXPathObject>();
                let raw = xmlMalloc(size);
                assert!(!raw.is_null());
                let t = raw.cast::<XmlXPathObject>();
                core::ptr::write_bytes(t.cast::<u8>(), 0, size);
                (*t).type_ = ty;
                assert_eq!(take_result(t, &map), None);
                xmlXPathFreeObject(t);
            }
            assert_eq!(take_result(core::ptr::null_mut(), &map), None);
        }
    }

    /// The round trip: what `push_arg` builds, `take_result` reads back — the
    /// same value, scalars and node sets alike.
    #[test]
    fn the_round_trip_carries_a_value_unchanged() {
        let _alone = crate::apply::tests::lock();
        let (_doc, arena, hosts, back, kids) = unsafe { copied() };
        let map = |p: *mut XmlNode| back.get(&(p as usize)).copied();
        let doc_id = arena.root().doc;
        // SAFETY: every object is a fresh libxml2 allocation; each is read and
        // then freed here.
        unsafe {
            for value in [
                Value::Bool(true),
                Value::Number(2.5),
                Value::Str("1A".to_string()),
                Value::Nodes(kids.clone()),
            ] {
                let t = push_arg(
                    &value,
                    &hosts,
                    &HashMap::default(),
                    &HashMap::default(),
                    doc_id,
                    &no_foreign,
                )
                .expect("an argument builds");
                assert_eq!(take_result(t, &map), Some(value), "the round trip");
                xmlXPathFreeObject(t);
            }
        }
    }

    /// The foreign-result road: a node the parked table does not carry is
    /// answered from a copy of ITS OWN document, and ONE registration covers
    /// every node of that document (a second document registers again).
    #[test]
    fn a_foreign_result_node_copies_its_document_once_per_document() {
        let _alone = crate::apply::tests::lock();
        // SAFETY: both docs are ours for the whole body (HostDoc frees them),
        // and every node below is live while `foreign_result_node` reads it.
        unsafe {
            let fdoc = xmlNewDoc(cz(c"1.0"));
            assert!(!fdoc.is_null());
            let froot = xmlNewDocNode(fdoc, core::ptr::null_mut(), cz(c"fext"), core::ptr::null());
            assert!(!froot.is_null());
            // The answer is the PREVIOUS root — NULL on a fresh doc.
            xmlDocSetRootElement(fdoc, froot);
            let leaf = xmlNewDocNode(fdoc, core::ptr::null_mut(), cz(c"leaf"), core::ptr::null());
            assert!(!leaf.is_null());
            assert!(!xmlAddChild(froot, leaf).is_null());
            let foreign = HostDoc(fdoc);

            let gdoc = xmlNewDoc(cz(c"1.0"));
            assert!(!gdoc.is_null());
            let grow = xmlNewDocNode(gdoc, core::ptr::null_mut(), cz(c"g"), core::ptr::null());
            assert!(!grow.is_null());
            xmlDocSetRootElement(gdoc, grow);
            let other = HostDoc(gdoc);

            let count = std::cell::Cell::new(0usize);
            let cache: ForeignCache = RefCell::new(HashMap::default());
            let register = |doc: Document| {
                count.set(count.get() + 1);
                assert_eq!(
                    doc.children(doc.root()).len(),
                    1,
                    "the copy keeps the tree shape"
                );
                7
            };
            let id = foreign_result_node(leaf, &register, &cache).expect("mapped");
            assert_eq!(id.doc, 7, "the registered id rides the answer");
            assert!(id.node > 0, "a real arena node");
            // The second node of the SAME document reuses the registration.
            let id2 = foreign_result_node(froot, &register, &cache).expect("mapped");
            assert_eq!(id2.doc, 7);
            assert_ne!(id2.node, id.node);
            assert_eq!(count.get(), 1, "one registration per document");
            // A node of ANOTHER document registers again.
            let id3 = foreign_result_node(grow, &register, &cache).expect("mapped");
            assert_eq!(id3.doc, 7);
            assert_eq!(count.get(), 2);
            drop(foreign);
            drop(other);
        }
    }

    /// A node with NO document (`doc == NULL`) is DROPPED — the exchange has
    /// no document to copy. No judge host produces this shape: the host's
    /// element factory mints its OWN document when none was given (its
    /// `_makeElement`, apihelpers.pxi:82-119 — a NULL `c_doc` gets
    /// `_newXMLDoc()` and the element becomes its root, so the regexp `match`
    /// nodes all carry a doc), and the PHP host's DOM nodes always belong to a
    /// document. The divergence stays recorded rather than road-built (pinned
    /// here so a future change is deliberate).
    #[test]
    fn a_doc_null_result_node_is_dropped() {
        let _alone = crate::apply::tests::lock();
        // SAFETY: the node is ours for the whole body; `foreign_result_node`
        // reads only its `doc` field and stops there.
        unsafe {
            let node = xmlNewNode(core::ptr::null_mut(), cz(c"x"));
            assert!(!node.is_null());
            assert!((*node).doc.is_null(), "xmlNewNode leaves doc NULL");
            let cache: ForeignCache = RefCell::new(HashMap::default());
            let register = |_doc: Document| unreachable!("a doc-less node never registers");
            assert!(
                foreign_result_node(node, &register, &cache).is_none(),
                "the exchange drops a doc-less node"
            );
            // SAFETY: we own the node; xmlFreeNode releases it (tree.c:1180).
            xmlFreeNode(node);
        }
    }

    // -----------------------------------------------------------------------
    // The CALL half — the hooks apply.rs installs on every capi run.
    // -----------------------------------------------------------------------

    /// What the probe callbacks saw, in call order. The registries are
    /// process-wide and `cargo test` runs in parallel, so every reader takes
    /// the lock and every test registers under its OWN (name, URI) key.
    static SEEN: Mutex<Vec<String>> = Mutex::new(Vec::new());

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
            CStr::from_ptr(p as *const c_char)
                .to_string_lossy()
                .into_owned()
        }
    }

    /// The node's name, or "" for NULL — what `fn_ctx` reads
    /// (`t_s(c->context->node->name)`, ext_function.c:20).
    ///
    /// # Safety
    ///
    /// `p` is NULL or a live node.
    unsafe fn node_name(p: *mut XmlNode) -> String {
        // SAFETY: see the contract above.
        unsafe {
            if p.is_null() {
                String::new()
            } else {
                cstr((*p).name)
            }
        }
    }

    /// The probe callback — records what the host's C callback reads (the same
    /// fields `fn_ctx` reads, ext_function.c:18-23), frees the argument objects
    /// the way the callback's own pops do, and pushes a NUMBER result the way
    /// `valuePush` leaves it (the tab has room: valueMax >= 10).
    ///
    /// # Safety
    ///
    /// `pctxt` is the exchange's own parser context, live for the whole call.
    unsafe extern "C" fn fn_probe(pctxt: *mut XmlXPathParserContext, n: c_int) {
        // SAFETY: every field read below is live; the tab is the stack's own.
        unsafe {
            let mut seen = SEEN.lock().expect("seen lock");
            let xpath = (*pctxt).context;
            seen.push(node_name((*xpath).node));
            seen.push(cstr((*xpath).function));
            seen.push(cstr((*xpath).functionURI));
            seen.push((*xpath).contextSize.to_string());
            seen.push((*xpath).proximityPosition.to_string());
            seen.push((!(*xpath).extra.is_null()).to_string());
            // The transform context through `extra` — the road
            // xsltXPathGetTransformContext reads (extensions.c:1405-1410).
            let t = (*xpath).extra as *mut XsltTransformContext;
            seen.push(if t.is_null() {
                "-".to_string()
            } else {
                node_name((*t).inst)
            });
            seen.push(n.to_string());
            // The arguments: the test stands in for the callback's own pops —
            // read each, free it (ReleaseObject's cache arm is unobservable
            // here), and record the number arguments.
            let nr = (*pctxt).valueNr;
            for i in 0..nr.max(0) {
                let obj = *(*pctxt).valueTab.add(i as usize);
                if !obj.is_null() {
                    if (*obj).type_ == XPATH_NUMBER {
                        seen.push((*obj).floatval.to_string());
                    }
                    xmlXPathFreeObject(obj);
                    *(*pctxt).valueTab.add(i as usize) = core::ptr::null_mut();
                }
            }
            (*pctxt).valueNr = 0;
            (*pctxt).value = core::ptr::null_mut();
            let res = xmlXPathNewFloat(7.5);
            *(*pctxt).valueTab.add(0) = res;
            (*pctxt).value = res;
            (*pctxt).valueNr = 1;
        }
    }

    /// A callback that raises XPATH_INVALID_ARITY and returns WITHOUT pushing —
    /// the shape `xmlXPathSetError` leaves (ext_function.c:24's `fn_fail`).
    /// `map_error` carries it to its silent twin.
    ///
    /// # Safety
    ///
    /// `pctxt` is the exchange's own parser context.
    unsafe extern "C" fn fn_raise_arity(pctxt: *mut XmlXPathParserContext, _n: c_int) {
        // SAFETY: the field is the stack's own.
        unsafe {
            (*pctxt).error = XPATH_INVALID_ARITY;
        }
    }

    /// A callback that raises XPATH_INVALID_TYPE and returns WITHOUT pushing —
    /// the catch-all arm of `map_error`.
    ///
    /// # Safety
    ///
    /// `pctxt` is the exchange's own parser context.
    unsafe extern "C" fn fn_raise_type(pctxt: *mut XmlXPathParserContext, _n: c_int) {
        // SAFETY: the field is the stack's own.
        unsafe {
            (*pctxt).error = XPATH_INVALID_TYPE;
        }
    }

    /// One pop in the callback's own shape (valuePop, xpath.c:2824-2839): read
    /// the top slot, NULL it, decrement `valueNr`, and `value` tracks the new
    /// top. The object is freed once here — the test stands in for the context's
    /// cache release, which a unit test cannot observe.
    ///
    /// # Safety
    ///
    /// `pctxt` is the exchange's own parser context with a live stack.
    unsafe fn pop_one(pctxt: *mut XmlXPathParserContext) {
        // SAFETY: see the contract above; the slot is the stack's own.
        unsafe {
            if (*pctxt).valueNr > 0 {
                (*pctxt).valueNr -= 1;
                let idx = (*pctxt).valueNr as usize;
                let obj = *(*pctxt).valueTab.add(idx);
                *(*pctxt).valueTab.add(idx) = core::ptr::null_mut();
                (*pctxt).value = if (*pctxt).valueNr == 0 {
                    core::ptr::null_mut()
                } else {
                    *(*pctxt).valueTab.add((*pctxt).valueNr as usize - 1)
                };
                if !obj.is_null() {
                    xmlXPathFreeObject(obj);
                }
            }
        }
    }

    /// A callback that pops its argument and returns WITHOUT pushing — the
    /// encode-uri early-return shape (libexslt/strings.c:248-252): `valueNr`
    /// ends at 0 and the FUNC op's check (xpath.c:13197-13199) trips.
    ///
    /// # Safety
    ///
    /// `pctxt` is the exchange's own parser context; the stack holds the
    /// argument the exchange built.
    unsafe extern "C" fn fn_silent(pctxt: *mut XmlXPathParserContext, _n: c_int) {
        // SAFETY: see [`pop_one`]'s contract.
        unsafe {
            pop_one(pctxt);
        }
    }

    /// A callback that pops its argument and pushes TWO objects — `valueNr`
    /// ends at 2, the check trips the same way.
    ///
    /// # Safety
    ///
    /// `pctxt` is the exchange's own parser context; the tab has room.
    unsafe extern "C" fn fn_double(pctxt: *mut XmlXPathParserContext, _n: c_int) {
        // SAFETY: the pop is [`pop_one`]'s; both pushed blocks are fresh
        // libxml2 allocations the tab owns afterwards.
        unsafe {
            pop_one(pctxt);
            let a = xmlXPathNewFloat(1.0);
            let b = xmlXPathNewFloat(2.0);
            *(*pctxt).valueTab.add(0) = a;
            *(*pctxt).valueTab.add(1) = b;
            (*pctxt).value = b;
            (*pctxt).valueNr = 2;
        }
    }

    /// `fn_second`'s shape (ext_function.c:13-17): pop the argument's set,
    /// build a fresh one with its SECOND node, free the old, return the new.
    ///
    /// # Safety
    ///
    /// `pctxt` is the exchange's own parser context; slot 0 is the exchange's
    /// node-set argument object.
    unsafe extern "C" fn fn_second_probe(pctxt: *mut XmlXPathParserContext, _n: c_int) {
        // SAFETY: the set and the rebuilt one are libxml2's own; the object is
        // the exchange's argument.
        unsafe {
            let obj = *(*pctxt).valueTab.add(0);
            let set = (*obj).nodesetval;
            (*obj).nodesetval = core::ptr::null_mut();
            xmlXPathFreeObject(obj);
            let r = xmlXPathNodeSetCreate(core::ptr::null_mut());
            if !set.is_null() && (*set).nodeNr > 1 {
                xmlXPathNodeSetAdd(r, *(*set).nodeTab.add(1));
            }
            if !set.is_null() {
                xmlXPathFreeNodeSet(set);
            }
            let res = xmlXPathWrapNodeSet(r);
            *(*pctxt).valueTab.add(0) = res;
            (*pctxt).value = res;
            (*pctxt).valueNr = 1;
        }
    }

    /// A callback that reads its node-set ARGUMENT the way a host's does: record
    /// each node's name and whether the node belongs to the MAIN document — the
    /// comparison PHP's xsltprocessor.c:206-208 makes before copying a non-main
    /// node with `xmlDocCopyNode` — then free the argument and push a string.
    ///
    /// # Safety
    ///
    /// `pctxt` is the exchange's own parser context with a live stack.
    unsafe extern "C" fn fn_argprobe(pctxt: *mut XmlXPathParserContext, _n: c_int) {
        // SAFETY: the stack is the exchange's own; every field read below is
        // live (the argument object, the transform context through `extra`).
        unsafe {
            let mut seen = SEEN.lock().expect("seen lock");
            let xpath = (*pctxt).context;
            let t = (*xpath).extra as *mut XsltTransformContext;
            let main = if t.is_null() || (*t).document.is_null() {
                core::ptr::null_mut()
            } else {
                (*(*t).document).doc
            };
            let obj = *(*pctxt).valueTab.add(0);
            if !obj.is_null() && (*obj).type_ == XPATH_NODESET {
                let set = (*obj).nodesetval;
                if !set.is_null() {
                    seen.push(format!("nr={}", (*set).nodeNr));
                    for i in 0..(*set).nodeNr.max(0) {
                        let node = *(*set).nodeTab.add(i as usize);
                        seen.push(node_name(node));
                        seen.push(
                            if !node.is_null() && !main.is_null() && (*node).doc == main {
                                "main".to_string()
                            } else {
                                "foreign".to_string()
                            },
                        );
                    }
                }
            }
            // The argument's own pop shape: free it, then push the result.
            if !obj.is_null() {
                xmlXPathFreeObject(obj);
            }
            let res = xmlXPathNewString(cz(c"A"));
            *(*pctxt).valueTab.add(0) = res;
            (*pctxt).value = res;
            (*pctxt).valueNr = 1;
        }
    }

    /// A callback that reads the CONTEXT pair the exchange sets — the node and
    /// the doc field — the way a host's context-node property reads them: the
    /// node's document must EQUAL the context's doc, or the node is
    /// "document-external". Records the name, which document each side belongs
    /// to, and whether the pair agrees.
    ///
    /// # Safety
    ///
    /// `pctxt` is the exchange's own parser context, live for the whole call.
    unsafe extern "C" fn fn_ctxprobe(pctxt: *mut XmlXPathParserContext, _n: c_int) {
        // SAFETY: every field read below is live; the tab is the stack's own.
        unsafe {
            let mut seen = SEEN.lock().expect("seen lock");
            let xpath = (*pctxt).context;
            let node = (*xpath).node;
            let t = (*xpath).extra as *mut XsltTransformContext;
            let main = if t.is_null() || (*t).document.is_null() {
                core::ptr::null_mut()
            } else {
                (*(*t).document).doc
            };
            seen.push(node_name(node));
            seen.push(if !node.is_null() && (*node).doc == main {
                "main".to_string()
            } else {
                "foreign".to_string()
            });
            seen.push(if (*xpath).doc == main {
                "main".to_string()
            } else {
                "foreign".to_string()
            });
            seen.push(
                (!node.is_null() && !(*xpath).doc.is_null() && (*xpath).doc == (*node).doc)
                    .to_string(),
            );
            // The result's own push shape.
            let res = xmlXPathNewString(cz(c"A"));
            *(*pctxt).valueTab.add(0) = res;
            (*pctxt).value = res;
            (*pctxt).valueNr = 1;
        }
    }

    /// Register a callback under (name, uri); the registration STORES the
    /// stand-in pointer and the lookup only READS it back.
    ///
    /// # Safety
    ///
    /// `name`/`uri` are NUL-terminated C data live for the call; `func` is a
    /// code address, never dereferenced by the registry.
    unsafe fn register(
        name: &str,
        uri: &str,
        func: unsafe extern "C" fn(*mut XmlXPathParserContext, c_int),
    ) {
        let name = CString::new(name).expect("no NUL");
        let uri = CString::new(uri).expect("no NUL");
        // SAFETY: the contract above.
        unsafe {
            assert_eq!(
                crate::extreg::register_function(
                    name.as_ptr().cast::<c_void>(),
                    uri.as_ptr().cast::<c_void>(),
                    func as *const () as *mut c_void,
                ),
                0
            );
        }
    }

    /// The SECOND hook answers the capi's registry: `function-available()`
    /// asks about a name that is TRUE exactly when the call would find a
    /// callback (functions.c:1036-1040 routes the prefixed arm through the
    /// whole resolver). A URI the host never registered answers false.
    #[test]
    fn the_lookup_hook_answers_the_function_registry() {
        let _guard = lock();
        let name = CString::new("fkadd").expect("no NUL");
        let uri = CString::new("urn:fnhook").expect("no NUL");
        // SAFETY: the registration STORES the stand-in pointer and the lookup
        // only READS it back; nothing is called and nothing is dereferenced.
        unsafe {
            assert_eq!(
                crate::extreg::register_function(
                    name.as_ptr().cast::<c_void>(),
                    uri.as_ptr().cast::<c_void>(),
                    0x1234usize as *mut c_void,
                ),
                0
            );
        }
        // The ctx-local table's key is the run's mirror context; this test
        // exercises the MODULE registry only, so a key nothing registered (0 —
        // a NULL context never registers, extensions.c:626-628) answers its road.
        let hook = build_lookup(0);
        assert!(
            hook("fkadd", "urn:fnhook"),
            "a registered function is available"
        );
        assert!(!hook("fknope", "urn:fnhook"), "an unknown name is not");
        assert!(!hook("fkadd", "urn:other"), "another URI does not carry it");
    }

    /// A CTX-LOCAL registration (`xsltRegisterExtFunction`, extensions.c:622-643)
    /// is answered by BOTH hooks: the membership hook sees it (functions.c:77-82 —
    /// the context's funcHash BEFORE the module registry, so `function-available()`
    /// is TRUE for it) and the call hook dispatches its callback through the same
    /// chain. The module registry is untouched, so the same name under ANOTHER URI
    /// still answers false.
    #[test]
    fn a_ctx_local_registration_answers_both_hooks() {
        let _guard = lock();
        // SAFETY: every document is ours for the whole test; the style doc is
        // TAKEN by parse and released by `free_stylesheet`; `ctxt` is ours —
        // libxslt never frees a context it was handed (transform.c:6201-6202);
        // `ctx` outlives the parks and `clear` runs before it dies.
        unsafe {
            SEEN.lock().expect("seen lock").clear();
            let (doc, arena, hosts, back, kids) = copied();
            let style = parse_stylesheet_doc(template_style_doc());
            assert!(!style.is_null());
            let engine = lookup_engine(style).expect("a parsed stylesheet is registered");
            let ctx = TransformContext::new(&engine, &arena).expect("a context builds");
            let ctxt = crate::context::new_transform_context(style, doc.0);
            assert!(!ctxt.is_null());
            let name = CString::new("fkctx").expect("no NUL");
            let uri = CString::new("urn:fnctx").expect("no NUL");
            // SAFETY: the registration STORES the stand-in pointer and the
            // lookup only READS it back; nothing is called here.
            assert_eq!(
                crate::extreg::register_context_function(
                    ctxt.cast::<c_void>(),
                    name.as_ptr().cast::<c_void>(),
                    uri.as_ptr().cast::<c_void>(),
                    fn_probe as *const () as *mut c_void,
                ),
                0
            );
            // The membership hook answers TRUE for the ctx-local name only.
            let lookup = build_lookup(ctxt as usize);
            assert!(
                lookup("fkctx", "urn:fnctx"),
                "the ctx-local name is available"
            );
            assert!(
                !lookup("fkctx", "urn:other"),
                "another URI does not carry it"
            );
            // The call hook dispatches the ctx-local callback through the chain.
            crate::live::park_mirror_ctxt(ctxt);
            crate::live::park_back(&back);
            let hook = build(
                Arc::new(hosts),
                Arc::new(HashMap::default()),
                Arc::new(HashMap::default()),
                arena.root().doc,
                ctxt as usize,
                inline_pump(),
            );
            let state = FnState {
                node: kids[0],
                xslt_node: kids[0],
                proximity_position: 1,
                context_size: 3,
            };
            let result = hook(
                &ctx,
                "fkctx",
                Some("urn:fnctx"),
                &state,
                vec![Value::Number(2.0)],
            );
            assert_eq!(
                result,
                Ok(Value::Number(7.5)),
                "the callback ran and answered"
            );
            let seen = SEEN.lock().expect("seen lock").clone();
            assert!(
                seen.contains(&"fkctx".to_string()) && seen.contains(&"urn:fnctx".to_string()),
                "the callback read the function name/URI the exchange set"
            );
            crate::live::clear();
            crate::context::free_transform_context(ctxt);
            crate::stylesheet::free_stylesheet(style);
        }
    }

    /// A HIT dispatches: the callback runs with the run's OWN xpath context's
    /// fields set (node/contextSize/proximityPosition/function/functionURI/
    /// extra) and the mirror's `inst`, the arguments ride the value stack, and
    /// the pushed result comes back as the engine's `Value`. Every field is
    /// restored afterwards (the entry values are the fresh context's own).
    #[test]
    fn a_registered_function_dispatches_to_the_host_callback() {
        let _guard = lock();
        // SAFETY: every document is ours for the whole test; the style doc is
        // TAKEN by parse and released by `free_stylesheet`; `ctx` outlives the
        // parks and `clear` runs before it dies; `ctxt` is ours — libxslt never
        // frees a context it was handed (transform.c:6201-6202).
        unsafe {
            SEEN.lock().expect("seen lock").clear();
            let (doc, arena, hosts, back, kids) = copied();
            let style = parse_stylesheet_doc(template_style_doc());
            assert!(!style.is_null());
            let engine = lookup_engine(style).expect("a parsed stylesheet is registered");
            let ctx = TransformContext::new(&engine, &arena).expect("a context builds");
            let ctxt = crate::context::new_transform_context(style, doc.0);
            assert!(!ctxt.is_null());
            register("fkprobe", "urn:fnprobe", fn_probe);
            crate::live::park_mirror_ctxt(ctxt);
            crate::live::park_back(&back);
            let hook = build(
                Arc::new(hosts),
                Arc::new(HashMap::default()),
                Arc::new(HashMap::default()),
                arena.root().doc,
                ctxt as usize,
                inline_pump(),
            );
            // The entry values of the fields the call touches — the fresh
            // context's own (node = the doc cast, the rest NULL/0).
            let xpath = (*ctxt).xpathCtxt as *mut XmlXPathContext;
            let old_node = (*xpath).node as usize;
            let old_func = (*xpath).function as usize;
            let old_uri = (*xpath).functionURI as usize;
            let old_extra = (*xpath).extra as usize;
            let state = FnState {
                node: kids[0],
                xslt_node: kids[0],
                proximity_position: 2,
                context_size: 3,
            };
            let result = hook(
                &ctx,
                "fkprobe",
                Some("urn:fnprobe"),
                &state,
                vec![Value::Number(1.5), Value::Str("x".to_string())],
            );
            assert_eq!(
                result,
                Ok(Value::Number(7.5)),
                "the pushed result comes back"
            );
            let seen = SEEN.lock().expect("seen lock").clone();
            assert_eq!(
                seen,
                vec![
                    "i".to_string(),           // the context node's name
                    "fkprobe".to_string(),     // function
                    "urn:fnprobe".to_string(), // functionURI
                    "3".to_string(),           // contextSize
                    "2".to_string(),           // proximityPosition
                    "true".to_string(),        // extra is the mirror context
                    String::new(),             // inst — a fresh context's NULL reads ""
                    "2".to_string(),           // the argument count
                    "1.5".to_string(),         // the number argument
                ],
                "the callback read the fields the exchange set"
            );
            // Every field is restored to its entry value (xpath.c:13189-13196
            // and the position pair's own restore).
            assert_eq!((*xpath).node as usize, old_node, "node restored");
            assert_eq!((*xpath).function as usize, old_func, "function restored");
            assert_eq!(
                (*xpath).functionURI as usize,
                old_uri,
                "functionURI restored"
            );
            assert_eq!((*xpath).extra as usize, old_extra, "extra restored");
            assert!(
                (*ctxt).inst.is_null(),
                "the mirror's inst is back to its entry value"
            );
            crate::live::clear();
            crate::context::free_transform_context(ctxt);
            crate::stylesheet::free_stylesheet(style);
        }
    }

    /// A callback that RAISES fails the transform through the engine's variant:
    /// the arity code maps to its silent twin (InvalidArity), every other code
    /// answers the silent catch-all (InvalidType) — a host raise prints through
    /// the HOST's own libxml2 inside the callback (`xmlXPathSetError` →
    /// `xmlXPathErr` → `xmlGenericError`, xpath.c:768-771), so our channel
    /// prints NOTHING and the transform fails on the code alone.
    #[test]
    fn a_raising_callback_fails_the_transform() {
        let _guard = lock();
        // SAFETY: every document is ours for the whole test; the style doc is
        // TAKEN by parse and released by `free_stylesheet`; `ctxt` is ours —
        // libxslt never frees a context it was handed (transform.c:6201-6202);
        // `ctx` outlives the parks and `clear` runs before it dies.
        unsafe {
            SEEN.lock().expect("seen lock").clear();
            let (doc, arena, hosts, back, _kids) = copied();
            let style = parse_stylesheet_doc(template_style_doc());
            assert!(!style.is_null());
            let engine = lookup_engine(style).expect("a parsed stylesheet is registered");
            let ctx = TransformContext::new(&engine, &arena).expect("a context builds");
            let ctxt = crate::context::new_transform_context(style, doc.0);
            assert!(!ctxt.is_null());
            register("fkraise", "urn:fnraise", fn_raise_arity);
            register("fkrai2", "urn:fnrai2", fn_raise_type);
            crate::live::park_mirror_ctxt(ctxt);
            crate::live::park_back(&back);
            let hook = build(
                Arc::new(hosts),
                Arc::new(HashMap::default()),
                Arc::new(HashMap::default()),
                arena.root().doc,
                ctxt as usize,
                inline_pump(),
            );
            let state = FnState {
                node: arena.root(),
                xslt_node: arena.root(),
                proximity_position: 1,
                context_size: 1,
            };
            // The arity code maps to its silent twin...
            assert_eq!(
                hook(&ctx, "fkraise", Some("urn:fnraise"), &state, vec![]),
                Err(EvalError::InvalidArity)
            );
            // ...and any other code answers the catch-all.
            assert_eq!(
                hook(&ctx, "fkrai2", Some("urn:fnrai2"), &state, vec![]),
                Err(EvalError::InvalidType)
            );
            crate::live::clear();
            crate::context::free_transform_context(ctxt);
            free_stylesheet(style);
        }
    }

    /// A callback that does NOT leave exactly one object pushed fails the
    /// transform with the engine's StackError — the FUNC op's own check
    /// (xpath.c:13197-13199), whose line libxml2 DOES write ("Stack usage
    /// error"). Popping without pushing (the encode-uri early-return shape,
    /// libexslt/strings.c:248-252) and pushing TWO both trip it.
    #[test]
    fn a_callback_that_misses_the_push_fails_with_a_stack_error() {
        let _guard = lock();
        // SAFETY: as above — every document is ours, `ctxt` is ours, `ctx`
        // outlives the parks and `clear` runs before it dies.
        unsafe {
            SEEN.lock().expect("seen lock").clear();
            let (doc, arena, hosts, back, _kids) = copied();
            let style = parse_stylesheet_doc(template_style_doc());
            assert!(!style.is_null());
            let engine = lookup_engine(style).expect("a parsed stylesheet is registered");
            let ctx = TransformContext::new(&engine, &arena).expect("a context builds");
            let ctxt = crate::context::new_transform_context(style, doc.0);
            assert!(!ctxt.is_null());
            register("fksilent", "urn:fnsilent", fn_silent);
            register("fkdouble", "urn:fndouble", fn_double);
            crate::live::park_mirror_ctxt(ctxt);
            crate::live::park_back(&back);
            let hook = build(
                Arc::new(hosts),
                Arc::new(HashMap::default()),
                Arc::new(HashMap::default()),
                arena.root().doc,
                ctxt as usize,
                inline_pump(),
            );
            let state = FnState {
                node: arena.root(),
                xslt_node: arena.root(),
                proximity_position: 1,
                context_size: 1,
            };
            // Popped, nothing pushed: valueNr ends at 0.
            assert_eq!(
                hook(
                    &ctx,
                    "fksilent",
                    Some("urn:fnsilent"),
                    &state,
                    vec![Value::Number(1.0)]
                ),
                Err(EvalError::StackError)
            );
            // Popped, TWO pushed: valueNr ends at 2.
            assert_eq!(
                hook(
                    &ctx,
                    "fkdouble",
                    Some("urn:fndouble"),
                    &state,
                    vec![Value::Number(1.0)]
                ),
                Err(EvalError::StackError)
            );
            crate::live::clear();
            crate::context::free_transform_context(ctxt);
            free_stylesheet(style);
        }
    }

    /// An argument the exchange cannot carry fails BEFORE the callback — the
    /// C's parameter-error shape (xpath.c:13150-13159): a NULL tab slot answers
    /// XPATH_INVALID_OPERAND without the call. The interior-NUL string is the
    /// recorded divergence (libxslt would carry the NUL through `xmlStrdup`).
    #[test]
    fn an_unmappable_argument_fails_without_calling() {
        let _guard = lock();
        // SAFETY: as above — every document is ours, `ctxt` is ours, `ctx`
        // outlives the parks and `clear` runs before it dies.
        unsafe {
            SEEN.lock().expect("seen lock").clear();
            let (doc, arena, hosts, back, _kids) = copied();
            let style = parse_stylesheet_doc(template_style_doc());
            assert!(!style.is_null());
            let engine = lookup_engine(style).expect("a parsed stylesheet is registered");
            let ctx = TransformContext::new(&engine, &arena).expect("a context builds");
            let ctxt = crate::context::new_transform_context(style, doc.0);
            assert!(!ctxt.is_null());
            register("fkprobe2", "urn:fnprobe2", fn_probe);
            crate::live::park_mirror_ctxt(ctxt);
            crate::live::park_back(&back);
            let hook = build(
                Arc::new(hosts),
                Arc::new(HashMap::default()),
                Arc::new(HashMap::default()),
                arena.root().doc,
                ctxt as usize,
                inline_pump(),
            );
            let state = FnState {
                node: arena.root(),
                xslt_node: arena.root(),
                proximity_position: 1,
                context_size: 1,
            };
            assert_eq!(
                hook(
                    &ctx,
                    "fkprobe2",
                    Some("urn:fnprobe2"),
                    &state,
                    vec![Value::Str("a\0b".to_string())]
                ),
                Err(EvalError::InvalidType)
            );
            assert!(
                SEEN.lock().expect("seen lock").is_empty(),
                "the callback never ran"
            );
            crate::live::clear();
            crate::context::free_transform_context(ctxt);
            free_stylesheet(style);
        }
    }

    /// A NODE-SET result maps back through the parked reverse table: the
    /// callback's rebuilt set (the SECOND node of the argument's set —
    /// `fn_second`'s shape, ext_function.c:13-17) comes back as the arena node
    /// it was copied FROM.
    #[test]
    fn a_node_set_result_maps_back_through_the_parked_table() {
        let _guard = lock();
        // SAFETY: as above — every document is ours, `ctxt` is ours, `ctx`
        // outlives the parks and `clear` runs before it dies.
        unsafe {
            SEEN.lock().expect("seen lock").clear();
            let (doc, arena, hosts, back, kids) = copied();
            let style = parse_stylesheet_doc(template_style_doc());
            assert!(!style.is_null());
            let engine = lookup_engine(style).expect("a parsed stylesheet is registered");
            let ctx = TransformContext::new(&engine, &arena).expect("a context builds");
            let ctxt = crate::context::new_transform_context(style, doc.0);
            assert!(!ctxt.is_null());
            register("fksecond", "urn:fnsecond", fn_second_probe);
            crate::live::park_mirror_ctxt(ctxt);
            crate::live::park_back(&back);
            let hook = build(
                Arc::new(hosts),
                Arc::new(HashMap::default()),
                Arc::new(HashMap::default()),
                arena.root().doc,
                ctxt as usize,
                inline_pump(),
            );
            let state = FnState {
                node: kids[0],
                xslt_node: kids[0],
                proximity_position: 1,
                context_size: 3,
            };
            assert_eq!(
                hook(
                    &ctx,
                    "fksecond",
                    Some("urn:fnsecond"),
                    &state,
                    vec![Value::Nodes(kids.clone())]
                ),
                Ok(Value::Nodes(vec![kids[1]])),
                "the second node maps back through the reverse table"
            );
            crate::live::clear();
            crate::context::free_transform_context(ctxt);
            free_stylesheet(style);
        }
    }

    /// The ARGUMENT-side fragment road, end to end: a `document()` fragment's
    /// node (registered in the run's arena — its host document was freed by the
    /// loader after the copy-in) crosses to the callback as a live node of a
    /// copy of the fragment's OWN document, NOT the main document — the shape
    /// PHP's xsltprocessor.c:206-208 detects and copies with `xmlDocCopyNode`.
    #[test]
    fn a_secondary_document_argument_crosses_to_the_callback() {
        let _guard = lock();
        // SAFETY: every document is ours for the whole test; the style doc is
        // TAKEN by parse and released by `free_stylesheet`; `ctxt` is ours —
        // libxslt never frees a context it was handed (transform.c:6201-6202);
        // `ctx` outlives the parks and `clear` runs before it dies.
        unsafe {
            SEEN.lock().expect("seen lock").clear();
            let (doc, arena, hosts, back, kids) = copied();
            let style = parse_stylesheet_doc(template_style_doc());
            assert!(!style.is_null());
            let engine = lookup_engine(style).expect("a parsed stylesheet is registered");
            let ctx = TransformContext::new(&engine, &arena).expect("a context builds");
            let ctxt = crate::context::new_transform_context(style, doc.0);
            assert!(!ctxt.is_null());
            register("fkarg", "urn:fnarg", fn_argprobe);
            // The fragment's registration — the shape a `document()` load leaves:
            // the arena tree under a fresh DocId, its host document gone.
            let frag_id = ctx.register_foreign_document(arena.clone());
            let frag_node = NodeId::new(frag_id, kids[0].node);
            crate::live::park_mirror_ctxt(ctxt);
            crate::live::park_back(&back);
            let hook = build(
                Arc::new(hosts),
                Arc::new(HashMap::default()),
                Arc::new(HashMap::default()),
                arena.root().doc,
                ctxt as usize,
                inline_pump(),
            );
            let state = FnState {
                node: kids[0],
                xslt_node: kids[0],
                proximity_position: 1,
                context_size: 1,
            };
            let result = hook(
                &ctx,
                "fkarg",
                Some("urn:fnarg"),
                &state,
                vec![Value::Nodes(vec![frag_node])],
            );
            assert_eq!(result, Ok(Value::Str("A".to_string())), "the callback ran");
            let seen = SEEN.lock().expect("seen lock").clone();
            assert_eq!(
                seen,
                vec!["nr=1".to_string(), "i".to_string(), "foreign".to_string()],
                "the fragment node crossed as a live node of its own copy, not the main doc"
            );
            crate::live::clear();
            crate::context::free_transform_context(ctxt);
            free_stylesheet(style);
        }
    }

    /// The CONTEXT-node road, end to end: a FOREIGN (fragment) context node
    /// handed to a host callback crosses as a live node of a copy of the
    /// fragment's OWN document, and the context's `doc` field FOLLOWS it — the
    /// pair a host compares (a node of another document than the context's is
    /// "document-external" to it and raises). libxslt installs the pair on
    /// every road that sets a context node (transform.c:5090-5096,
    /// xpath.c:11636-11647); before this road the context node was NULL for a
    /// foreign node and the doc field never moved.
    #[test]
    fn a_foreign_context_node_crosses_with_its_own_document() {
        let _guard = lock();
        // SAFETY: every document is ours for the whole test; the style doc is
        // TAKEN by parse and released by `free_stylesheet`; `ctxt` is ours —
        // libxslt never frees a context it was handed (transform.c:6201-6202);
        // `ctx` outlives the parks and `clear` runs before it dies.
        unsafe {
            SEEN.lock().expect("seen lock").clear();
            let (doc, arena, hosts, back, kids) = copied();
            let style = parse_stylesheet_doc(template_style_doc());
            assert!(!style.is_null());
            let engine = lookup_engine(style).expect("a parsed stylesheet is registered");
            let ctx = TransformContext::new(&engine, &arena).expect("a context builds");
            let ctxt = crate::context::new_transform_context(style, doc.0);
            assert!(!ctxt.is_null());
            register("fkcx", "urn:fkcx", fn_ctxprobe);
            // The fragment's registration — the shape a `document()` load
            // leaves: the arena tree under a fresh DocId, its host document
            // gone. The context node is a node of THAT document.
            let frag_id = ctx.register_foreign_document(arena.clone());
            let frag_node = NodeId::new(frag_id, kids[0].node);
            crate::live::park_mirror_ctxt(ctxt);
            crate::live::park_back(&back);
            let hook = build(
                Arc::new(hosts),
                Arc::new(HashMap::default()),
                Arc::new(HashMap::default()),
                arena.root().doc,
                ctxt as usize,
                inline_pump(),
            );
            let state = FnState {
                node: frag_node,
                xslt_node: frag_node,
                proximity_position: 1,
                context_size: 1,
            };
            let result = hook(&ctx, "fkcx", Some("urn:fkcx"), &state, vec![]);
            assert_eq!(result, Ok(Value::Str("A".to_string())), "the callback ran");
            let seen = SEEN.lock().expect("seen lock").clone();
            assert_eq!(
                seen,
                vec![
                    "i".to_string(),       // the context node's name
                    "foreign".to_string(), // the node belongs to a copy, not the main doc
                    "foreign".to_string(), // the context's doc field follows the node
                    "true".to_string(),    // node.doc == xpath.doc — the host's check
                ],
                "the fragment context node crosses with its own document"
            );
            crate::live::clear();
            crate::context::free_transform_context(ctxt);
            free_stylesheet(style);
        }
    }

    // -----------------------------------------------------------------------
    // The INSTALL — the hooks `crate::apply` puts on every run, through a
    // REAL run: the engine's resolver reaches the LAST arm for a prefixed name,
    // the membership hook answers TRUE, and the callback's value rides into the
    // result. This is the pin the difftest's `fn:` line makes end to end.
    // -----------------------------------------------------------------------

    /// The `f:add` shape (ext_function.c:5-11): pop two numbers, push their sum.
    /// The exchange's contract guarantees the stack holds exactly the two NUMBER
    /// arguments the AVT evaluates, and the tab has room (`valueMax >= 10`).
    ///
    /// # Safety
    ///
    /// `pctxt` is the exchange's own parser context with a live stack.
    unsafe extern "C" fn fn_sum_probe(pctxt: *mut XmlXPathParserContext, _n: c_int) {
        // SAFETY: see the contract above — two live NUMBER objects, room to push.
        unsafe {
            let mut sum = 0.0;
            for _ in 0..2 {
                // The pop in the callback's own shape (xpath.c:2824-2839): read
                // the value, NULL the slot, decrement — then free the object.
                (*pctxt).valueNr -= 1;
                let idx = (*pctxt).valueNr as usize;
                let obj = *(*pctxt).valueTab.add(idx);
                *(*pctxt).valueTab.add(idx) = core::ptr::null_mut();
                sum += (*obj).floatval;
                xmlXPathFreeObject(obj);
            }
            (*pctxt).value = core::ptr::null_mut();
            // The push in the callback's own shape (xpath.c:2864-2881).
            let res = xmlXPathNewFloat(sum);
            *(*pctxt).valueTab.add(0) = res;
            (*pctxt).value = res;
            (*pctxt).valueNr = 1;
        }
    }

    /// `<xsl:stylesheet version='1.0' xmlns:xsl='…' xmlns:f='urn:fncall'>
    /// <xsl:template match='/'><o a="{f:add(2,3)}"/></xsl:template>
    /// </xsl:stylesheet>` — the `f` prefix bound on the root so the AVT's
    /// `f:add` resolves to the HOST registry. The URI is DISTINCT from every
    /// other test's (the registry is process-wide). Assembled by hand because
    /// the parser is banned (gate).
    ///
    /// # Safety
    ///
    /// We own the doc; `parse_stylesheet_doc` takes it on success.
    unsafe fn fn_sum_style_doc() -> *mut XmlDoc {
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
            let f = xmlNewNs(root, cz(c"urn:fncall"), cz(c"f"));
            assert!(!f.is_null());
            xmlDocSetRootElement(doc, root);
            (*doc).URL = xmlStrdup(cz(c"style.xsl")) as *const XmlChar;
            let tmpl = xmlNewDocNode(doc, xsl, cz(c"template"), core::ptr::null());
            assert!(!tmpl.is_null());
            assert!(!xmlNewProp(tmpl, cz(c"match"), cz(c"/")).is_null());
            assert!(!xmlAddChild(root, tmpl).is_null());
            let o = xmlNewDocNode(doc, core::ptr::null_mut(), cz(c"o"), core::ptr::null());
            assert!(!xmlAddChild(tmpl, o).is_null());
            // The AVT attribute — `{f:add(2,3)}` compiles to the HOST call.
            assert!(!xmlNewProp(o, cz(c"a"), cz(c"{f:add(2,3)}")).is_null());
            doc
        }
    }

    /// The INSTALL pin, through a REAL run: `apply.rs` builds both hooks and the
    /// engine's resolver reaches them for `f:add` — the membership hook answers
    /// TRUE, the callback pops the two numbers and pushes their sum, and the
    /// value rides into the result (`<o a="5"/>`). WITHOUT the hooks the run
    /// fails (the resolver's LAST arm has nothing to consult) and the result is
    /// NULL.
    #[test]
    fn a_registered_function_answers_through_a_real_run() {
        let _guard = lock();
        // SAFETY: we own every document for the whole call; the stylesheet takes
        // the style doc and `free_stylesheet` releases it; the input and
        // result docs are ours; the buffer is ours, freed with `xmlFree`.
        unsafe {
            SEEN.lock().expect("seen lock").clear();
            let style = parse_stylesheet_doc(fn_sum_style_doc());
            assert!(!style.is_null());
            let input = input_doc();
            assert!(!input.is_null());
            let name = CString::new("add").expect("no NUL");
            let uri = CString::new("urn:fncall").expect("no NUL");
            assert_eq!(
                crate::extreg::register_function(
                    name.as_ptr().cast::<c_void>(),
                    uri.as_ptr().cast::<c_void>(),
                    fn_sum_probe as *const () as *mut c_void,
                ),
                0
            );
            let res = crate::apply::apply_stylesheets(style, input, core::ptr::null());
            assert!(
                !res.is_null(),
                "the registered function answers in a real run"
            );
            let mut txt: *mut XmlChar = core::ptr::null_mut();
            let mut len: c_int = 0;
            assert_eq!(
                crate::save::save_result_to_string(&mut txt, &mut len, res, style),
                0
            );
            let n = usize::try_from(len).expect("a non-negative length");
            let bytes = std::slice::from_raw_parts(txt as *const u8, n).to_vec();
            xmlFree(txt.cast::<c_void>());
            assert_eq!(
                std::str::from_utf8(&bytes).expect("the result is UTF-8"),
                "<?xml version=\"1.0\"?>\n<o xmlns:f=\"urn:fncall\" a=\"5\"/>\n",
                "the callback's sum rides into the result; the AVT's prefix keeps its declaration (the judge's own `fn:` line carries xmlns:f too)"
            );
            xmlFreeDoc(res);
            xmlFreeDoc(input);
            free_stylesheet(style);
        }
    }
}
