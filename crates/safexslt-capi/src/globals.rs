//! The global variables that a host asks for: `xsltEvalGlobalVariables` (variables.c:1272-1357) and
//! `xsltVariableLookup` (:1946-1972).
//!
//! libxslt keeps their values in `ctxt->globalVars`, the parameters among them. The engine has its own, so what a run
//! or a call computed is kept here, under the address of the host's context, until the context is freed. The first
//! value of a name stays, as in C's table.
//!
//! A value can have nodes. Those of the input are the host's own. A document that `document()` loaded and a tree that
//! the stylesheet built are only copied for the host when it asks for such a value, because most hosts never do.
//!
//! The variables of the running template (`ctxt->varsTab`) are not here: during a run the engine answers for them
//! ([`crate::xsltfuncs`]).

use safexslt::tree::NumberMap as HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

use core::ffi::{c_int, c_void};

use safexslt::Value;
use safexslt::locks::LockAnyway;
use safexslt::runtime::{Globals, TransformContext};
use safexslt::tree::{Document, NodeId};

use crate::apply::c_to_string;
use crate::foreign::InputHosts;
use crate::libxml2::{XmlChar, XmlDoc, XmlNode, xmlFreeDoc, xmlHashCreate, xmlStrdup};
use crate::libxslt::XsltTransformContext;

/// A value with its name and namespace.
type Named = (String, Option<String>, Value);

/// The trees that the nodes of some values belong to.
struct Trees {
    input: InputHosts,
    /// The engine's trees by their number, until the host needs them.
    waiting: HashMap<u32, Document>,
    /// The host's nodes of a tree, each at the place of the engine's node.
    copies: HashMap<u32, Vec<usize>>,
    /// The copies that belong to nobody else.
    owned: Vec<usize>,
}

impl Drop for Trees {
    fn drop(&mut self) {
        for &doc in &self.owned {
            // SAFETY: made here, and the context that kept it is gone (transform.c:757).
            unsafe { xmlFreeDoc(doc as *mut XmlDoc) };
        }
    }
}

/// One stored value.
struct Held {
    name: String,
    ns_uri: Option<String>,
    value: Value,
    trees: Option<Arc<Mutex<Trees>>>,
}

impl Held {
    fn is(&self, name: &str, ns_uri: Option<&str>) -> bool {
        self.name == name && self.ns_uri.as_deref() == ns_uri
    }
}

/// The host's contexts, by address, and their values.
type GlobalTable = Vec<(usize, Vec<Held>)>;

static GLOBALS: Mutex<GlobalTable> = Mutex::new(Vec::new());

fn table() -> MutexGuard<'static, GlobalTable> {
    GLOBALS.lock_anyway()
}

/// Put values into the table, except those whose name is there already.
fn insert(ctxt: *mut XsltTransformContext, values: impl IntoIterator<Item = Held>) {
    let mut table = table();
    let at = table.iter().position(|(key, _)| *key == ctxt as usize);
    let at = at.unwrap_or_else(|| {
        table.push((ctxt as usize, Vec::new()));
        table.len() - 1
    });
    let held = &mut table[at].1;
    for value in values {
        if !held
            .iter()
            .any(|h| h.is(&value.name, value.ns_uri.as_deref()))
        {
            held.push(value);
        }
    }
}

/// Keep values of a context of the engine that is about to end. It gives its trees away.
pub(crate) fn store(
    ctxt: *mut XsltTransformContext,
    ctx: &TransformContext<'_>,
    input: &InputHosts,
    values: Vec<Named>,
) {
    let mut trees = Trees {
        input: input.clone(),
        waiting: HashMap::default(),
        copies: HashMap::default(),
        owned: Vec::new(),
    };
    let mut used = safexslt::tree::NumberSet::default();
    for (_, _, value) in &values {
        if let Value::Nodes(nodes) | Value::Rtf(nodes) = value {
            used.extend(
                nodes
                    .iter()
                    .map(|node| node.doc)
                    .filter(|doc| *doc != input.0),
            );
        }
    }
    for &doc in &used {
        if let Some(nodes) = crate::foreign::known_nodes(ctx, doc) {
            trees.copies.insert(doc, nodes);
        }
    }
    if used.len() > trees.copies.len() {
        for (doc, tree) in (1..).zip(ctx.take_fragments()) {
            if used.contains(&doc) && !trees.copies.contains_key(&doc) {
                trees.waiting.insert(doc, tree);
            }
        }
    }
    let trees = Arc::new(Mutex::new(trees));
    let held = values.into_iter().map(|(name, ns_uri, value)| Held {
        name,
        ns_uri,
        value,
        trees: Some(Arc::clone(&trees)),
    });
    insert(ctxt, held);
}

/// Keep a text as the value of a parameter.
pub(crate) fn store_text(
    ctxt: *mut XsltTransformContext,
    name: &str,
    ns_uri: Option<&str>,
    value: &str,
) {
    let held = Held {
        name: name.to_string(),
        ns_uri: ns_uri.map(str::to_string),
        value: Value::Str(value.to_string()),
        trees: None,
    };
    insert(ctxt, [held]);
}

/// Whether a value of this name is there.
pub(crate) fn is_stored(ctxt: *mut XsltTransformContext, name: &str, ns_uri: Option<&str>) -> bool {
    let table = table();
    let mut entries = table.iter().filter(|(key, _)| *key == ctxt as usize);
    entries.any(|(_, held)| held.iter().any(|h| h.is(name, ns_uri)))
}

/// Whether the global variables were evaluated, or a parameter given.
pub(crate) fn were_evaluated(ctxt: *mut XsltTransformContext) -> bool {
    table().iter().any(|(key, _)| *key == ctxt as usize)
}

/// The engine's context for what a host evaluates outside a run: with the global variables and the keys only when
/// `ctxt` has them already.
///
/// # Safety
///
/// `ctxt` is live.
pub(crate) unsafe fn context_outside_run<'a>(
    ctxt: *mut XsltTransformContext,
    engine: &'a safexslt::compile::Stylesheet,
    input: &'a safexslt::tree::Document,
) -> Option<safexslt::runtime::TransformContext<'a>> {
    let globals = if were_evaluated(ctxt) {
        Globals::Keep
    } else {
        Globals::Leave
    };
    // SAFETY: the contract above.
    let keys = unsafe { (*ctxt).nbKeys } > 0;
    let ctx =
        safexslt::runtime::TransformContext::outside_run(engine, input, globals, keys).ok()?;
    ctx.give_globals(plain_values(ctxt));
    Some(ctx)
}

/// The stored values that need no tree. The engine evaluates the others again: their nodes are those of another copy.
fn plain_values(ctxt: *mut XsltTransformContext) -> Vec<Named> {
    let table = table();
    let held = table.iter().filter(|(key, _)| *key == ctxt as usize);
    let held = held.flat_map(|(_, held)| held);
    let plain = held.filter(|h| match &h.value {
        Value::Nodes(nodes) | Value::Rtf(nodes) => nodes.is_empty(),
        _ => true,
    });
    plain
        .map(|h| (h.name.clone(), h.ns_uri.clone(), h.value.clone()))
        .collect()
}

/// Make `ctxt->globalVars` if it is not there. It stays empty, but a host can see whether there is one, and without it
/// `xsltEvalGlobalVariables` fails.
///
/// # Safety
///
/// `ctxt` is live.
pub(crate) unsafe fn make_hash(ctxt: *mut XsltTransformContext) {
    // SAFETY: the contract above.
    unsafe {
        if (*ctxt).globalVars.is_null() {
            (*ctxt).globalVars = xmlHashCreate(20);
        }
    }
}

/// `xsltEvalGlobalVariables` (variables.c:1272-1357): evaluate the global variables for [`variable_lookup`].
///
/// One that fails stops nothing: the others are evaluated, the answer is 0, and only the state tells.
///
/// # Safety
///
/// `ctxt` is NULL or live, with a live stylesheet and document or none.
pub unsafe fn eval_global_variables(ctxt: *mut XsltTransformContext) -> c_int {
    if ctxt.is_null() {
        return -1;
    }
    // SAFETY: the contract above.
    unsafe {
        if (*ctxt).document.is_null() {
            return -1;
        }
        let Some(engine) = crate::stylesheet::lookup_engine((*ctxt).style) else {
            return 0;
        };
        if (*ctxt).globalVars.is_null() {
            // The first declaration cannot be added to a table that is not there (variables.c:1305-1317).
            let mut chain = engine.import_chain().into_iter();
            if chain.all(|style| style.globals.is_empty()) {
                return 0;
            }
            crate::errhook::raise_libxml2_text("hash update failed\n");
            return -1;
        }
        let params = crate::params::lookup_params(ctxt);
        let address = ctxt as usize;
        crate::apply::outside_run(ctxt, &params, Globals::Keep, |ctx, hosts| {
            let ctxt = address as *mut XsltTransformContext;
            store(ctxt, ctx, hosts, ctx.global_snapshot());
        });
        0
    }
}

/// `xsltVariableLookup` (variables.c:1946-1972) — the value of one variable,
/// COPIED out as a libxml2 `xmlXPathObjectPtr` the host frees with
/// `xmlXPathFreeObject` (utils.c:23 reads it with `xmlXPathCastToNumber`
/// and :24 frees it). NULL when no such variable is stored.
///
/// # Safety
///
/// `ctxt` is NULL or a live context the host owns; `name`/`ns_uri` are NULL or
/// NUL-terminated strings live for the whole call.
pub unsafe fn variable_lookup(
    ctxt: *mut XsltTransformContext,
    name: *const XmlChar,
    ns_uri: *const XmlChar,
) -> *mut core::ffi::c_void {
    if ctxt.is_null() {
        // variables.c:1952-1953.
        return core::ptr::null_mut();
    }
    // SAFETY: the contract above.
    unsafe {
        // variables.c:1907-1908.
        if (*ctxt).globalVars.is_null() || (*ctxt).xpathCtxt.is_null() || name.is_null() {
            return core::ptr::null_mut();
        }
        let name = c_to_string(name.cast::<core::ffi::c_char>());
        let ns_uri = (!ns_uri.is_null()).then(|| c_to_string(ns_uri.cast::<core::ffi::c_char>()));
        let found = {
            let table = table();
            let mut entries = table.iter().filter(|(key, _)| *key == ctxt as usize);
            entries.find_map(|(_, held)| {
                let held = held.iter().find(|h| h.is(&name, ns_uri.as_deref()))?;
                Some((held.value.clone(), held.trees.clone()))
            })
        };
        // libxml2 may call the host while it makes nodes, so the table is free again here.
        found.map_or(core::ptr::null_mut(), |(value, trees)| {
            build_object(&value, trees.as_deref(), ctxt)
        })
    }
}

/// The host's object for a value, as `xmlXPathObjectCopy` makes it of C's (variables.c:1931).
///
/// # Safety
///
/// `ctxt` is live, and so are the host's nodes in `trees`.
unsafe fn build_object(
    value: &Value,
    trees: Option<&Mutex<Trees>>,
    ctxt: *mut XsltTransformContext,
) -> *mut c_void {
    let input = trees.map(|trees| trees.lock_anyway().input.clone());
    let (id, nodes, attributes, namespaces) = input.unwrap_or_default();
    // SAFETY: the contract above.
    unsafe {
        let other = |node: NodeId| copied_node(trees?, node, ctxt);
        let object = crate::hostfn::push_arg(value, &nodes, &attributes, &namespaces, id, &other);
        object.map_or(core::ptr::null_mut(), |object| object.cast())
    }
}

/// The host's node for one outside the input. The first one of a tree copies the tree.
///
/// # Safety
///
/// As [`build_object`].
unsafe fn copied_node(
    trees: &Mutex<Trees>,
    node: NodeId,
    ctxt: *mut XsltTransformContext,
) -> Option<*mut XmlNode> {
    let waiting = trees.lock_anyway().waiting.remove(&node.doc);
    if let Some(tree) = waiting {
        // SAFETY: the contract above; the copy belongs to the context or to `trees`.
        let (nodes, owned) = unsafe { copy_tree(&tree, ctxt) }?;
        let mut trees = trees.lock_anyway();
        trees.copies.insert(node.doc, nodes);
        trees.owned.extend(owned);
    }
    let trees = trees.lock_anyway();
    let host = *trees.copies.get(&node.doc)?.get(node.node as usize)?;
    (host != 0).then_some(host as *mut XmlNode)
}

/// Copy a tree for the host. The second part of the answer is the copy when the caller has to free it.
///
/// # Safety
///
/// `ctxt` is live.
unsafe fn copy_tree(
    tree: &Document,
    ctxt: *mut XsltTransformContext,
) -> Option<(Vec<usize>, Option<usize>)> {
    // SAFETY: the contract above.
    unsafe {
        if tree.url.is_some() {
            // A loaded document is in the context's list, which frees it (documents.c:391).
            let (doc, nodes) = crate::loader::host_twin(tree, (*ctxt).dict)?;
            if crate::documents::new_document(ctxt, doc).is_null() {
                xmlFreeDoc(doc);
                return None;
            }
            return Some((nodes.into_iter().map(|node| node as usize).collect(), None));
        }
        let copy = crate::copyout::copy_out(tree, None)?;
        // The name that tells a tree of a stylesheet from a document (xsltInternals.h:47-48).
        let name = c" fake node libxslt".as_ptr().cast::<XmlChar>();
        (*copy.doc()).name = xmlStrdup(name).cast();
        let nodes = copy.hosts().iter().map(|&node| node as usize).collect();
        Some((nodes, Some(copy.doc() as usize)))
    }
}

/// Forget the values of a context that is freed (`xsltFreeGlobalVariables`, transform.c:754): a new one may get the
/// same address.
pub fn drop_globals(ctxt: *mut XsltTransformContext) {
    // Out of the table first, then freed: libxml2 tells the host about every node it frees
    // (`xmlDeregisterNodeDefault`), and the host may call this library from there.
    let entry = {
        let mut table = table();
        let at = table.iter().position(|(key, _)| *key == ctxt as usize);
        at.map(|at| table.remove(at))
    };
    drop(entry);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apply::tests::lock;
    use crate::apply::{XSLT_STATE_ERROR, XSLT_STATE_STOPPED};
    use crate::context::{free_transform_context, new_transform_context};
    use crate::libxml2::{
        XML_TEXT_NODE, XPATH_BOOLEAN, XPATH_NODESET, XPATH_NUMBER, XPATH_STRING, XPATH_XSLT_TREE,
        XmlDoc, XmlXPathObject, xmlAddChild, xmlDocSetRootElement, xmlFree, xmlFreeDoc,
        xmlHashCreate, xmlNewDoc, xmlNewDocNode, xmlNewDocText, xmlNewNs, xmlNewProp, xmlSetNs,
    };
    use crate::stylesheet::free_stylesheet;
    use std::ffi::{CStr, CString};

    fn cz(s: &CStr) -> *const XmlChar {
        s.as_ptr().cast::<XmlChar>()
    }

    /// An empty `<xsl:stylesheet version='1.0' xmlns:xsl='...'>` doc — the
    /// caller appends the body (params.rs's `param_style_doc` shape, assembled
    /// by hand because the parser is banned). Returns the doc; the root is
    /// `(*doc).children` and its `xsl` ns is `(*root).ns`.
    fn style_doc() -> *mut XmlDoc {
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
            (*doc).URL = crate::libxml2::xmlStrdup(cz(c"style.xsl")) as *const XmlChar;
            doc
        }
    }

    /// Append one `xsl`-namespace child element to the stylesheet root with the
    /// given attribute pairs.
    fn add_elem(doc: *mut XmlDoc, name: &CStr, attrs: &[(&CStr, &CStr)]) {
        // SAFETY: the doc and its root are live; libxml2 builds the node.
        unsafe {
            let root = (*doc).children;
            let xsl = (*root).ns;
            assert!(!xsl.is_null());
            let elem = xmlNewDocNode(doc, xsl, cz(name), core::ptr::null());
            assert!(!elem.is_null());
            for (k, v) in attrs {
                assert!(!xmlNewProp(elem, cz(k), cz(v)).is_null());
            }
            assert!(!xmlAddChild(root, elem).is_null());
        }
    }

    /// A minimal input document `<r/>` — the caller KEEPS it.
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

    /// utils.c:18-24's own shape: a stylesheet with `<xsl:variable name='g'
    /// select='5'/>`, a context over `<r/>`, the host's `xmlHashCreate(20)`,
    /// then `globals 0` + `lookup 5` + `no var 1`. The host's hash is freed by
    /// `free_transform_context` (the road), not by the test.
    #[test]
    fn the_utils_round_trip_answers_the_judge() {
        let _guard = lock();
        // SAFETY: we own the docs, the style and the context for the whole
        // call; the stylesheet takes the style doc and
        // free_stylesheet releases it.
        unsafe {
            let doc = style_doc();
            add_elem(doc, c"variable", &[(c"name", c"g"), (c"select", c"5")]);
            add_elem(doc, c"template", &[(c"match", c"/")]);
            let style = crate::stylesheet::parse_stylesheet_doc(doc);
            assert!(!style.is_null());
            let input = input_doc();
            let ctxt = new_transform_context(style, input);
            assert!(!ctxt.is_null());
            let hash = xmlHashCreate(20);
            assert!(!hash.is_null());
            (*ctxt).globalVars = hash;
            // utils.c:20 — `globals 0`.
            assert_eq!(eval_global_variables(ctxt), 0);
            // utils.c:23 — `lookup 5`: the object reads as XPATH_NUMBER 5.0
            // through the mirror (the REAL pin is the difftest case — libxml2's
            // own xmlXPathCastToNumber reads these offsets).
            let o = variable_lookup(ctxt, cz(c"g"), core::ptr::null());
            assert!(!o.is_null(), "the computed global must answer");
            let obj = o.cast::<XmlXPathObject>();
            assert_eq!((*obj).type_, XPATH_NUMBER);
            assert_eq!((*obj).floatval, 5.0);
            // The host frees it — a NUMBER block owns nothing else
            // (xpath.c:4231-4241), so xmlFree is the whole free.
            xmlFree(o);
            // utils.c:24 — `no var 1`: an undeclared name answers NULL.
            assert!(variable_lookup(ctxt, cz(c"h"), core::ptr::null()).is_null());
            // The free road gives the host's hash back and drops
            // our entry.
            free_transform_context(ctxt);
            xmlFreeDoc(input);
            free_stylesheet(style);
        }
    }

    /// variables.c:1277-1278 / :1952-1953 — the guards: a NULL context is an
    /// error on the eval road and NULL on the lookup road.
    #[test]
    fn the_guards_are_libxlts_own() {
        let _guard = lock();
        // SAFETY: NULL is exactly what the contract allows to be rejected.
        unsafe {
            assert_eq!(eval_global_variables(core::ptr::null_mut()), -1);
            assert!(variable_lookup(core::ptr::null_mut(), cz(c"g"), core::ptr::null()).is_null());
        }
    }

    /// The NULL-hash arm: with `globalVars` NULL the C's first hash add fails
    /// (hash.c:423-424 → variables.c:1305-1317) → -1 when the chain carries any
    /// declaration; a stylesheet with NONE answers 0 (the walk never runs). A
    /// NULL name answers NULL even with a hash present (the key guard).
    #[test]
    fn the_null_hash_arm_answers_the_hash_failure() {
        let _guard = lock();
        // SAFETY: we own the docs, the styles and the contexts for the whole
        // call; both styles take their doc on success.
        unsafe {
            let doc = style_doc();
            add_elem(doc, c"variable", &[(c"name", c"g"), (c"select", c"5")]);
            add_elem(doc, c"template", &[(c"match", c"/")]);
            let style = crate::stylesheet::parse_stylesheet_doc(doc);
            assert!(!style.is_null());
            let input = input_doc();
            let ctxt = new_transform_context(style, input);
            assert!(!ctxt.is_null());
            // No hash created — the field stays NULL (context.rs leaves it so).
            assert!((*ctxt).globalVars.is_null());
            assert_eq!(eval_global_variables(ctxt), -1);
            // A NULL name answers NULL even with a hash present (the key guard
            // xmlHashLookup2 runs: hash.c:423-424).
            let hash = xmlHashCreate(20);
            (*ctxt).globalVars = hash;
            assert!(variable_lookup(ctxt, core::ptr::null(), core::ptr::null()).is_null());
            free_transform_context(ctxt);
            xmlFreeDoc(input);
            // The no-globals stylesheet: the walk never runs → 0 even with no
            // hash.
            let doc2 = style_doc();
            add_elem(doc2, c"template", &[(c"match", c"/")]);
            let style2 = crate::stylesheet::parse_stylesheet_doc(doc2);
            assert!(!style2.is_null());
            let input2 = input_doc();
            let ctxt2 = new_transform_context(style2, input2);
            assert!(!ctxt2.is_null());
            assert_eq!(eval_global_variables(ctxt2), 0);
            free_transform_context(ctxt2);
            xmlFreeDoc(input2);
            free_stylesheet(style);
            free_stylesheet(style2);
        }
    }

    /// A second context does not inherit the first's values, and freeing the
    /// first drops its entry (the drop_globals road — the params.rs reason).
    #[test]
    fn the_entries_are_per_context_and_dropped_on_free() {
        let _guard = lock();
        // SAFETY: we own the docs, the style and the contexts for the whole
        // call.
        unsafe {
            let doc = style_doc();
            add_elem(doc, c"variable", &[(c"name", c"g"), (c"select", c"5")]);
            add_elem(doc, c"template", &[(c"match", c"/")]);
            let style = crate::stylesheet::parse_stylesheet_doc(doc);
            assert!(!style.is_null());
            let in1 = input_doc();
            let c1 = new_transform_context(style, in1);
            assert!(!c1.is_null());
            (*c1).globalVars = xmlHashCreate(20);
            assert_eq!(eval_global_variables(c1), 0);
            let in2 = input_doc();
            let c2 = new_transform_context(style, in2);
            assert!(!c2.is_null());
            (*c2).globalVars = xmlHashCreate(20);
            assert_eq!(eval_global_variables(c2), 0);
            // Both contexts answer their own value.
            assert!(!variable_lookup(c1, cz(c"g"), core::ptr::null()).is_null());
            assert!(!variable_lookup(c2, cz(c"g"), core::ptr::null()).is_null());
            // Freeing the first drops ITS entry — the table no longer carries
            // the pointer (the address could be reused by a NEW context).
            free_transform_context(c1);
            xmlFreeDoc(in1);
            assert!(
                GLOBALS
                    .lock()
                    .unwrap()
                    .iter()
                    .all(|&(key, _)| key != c1 as usize)
            );
            free_transform_context(c2);
            xmlFreeDoc(in2);
            free_stylesheet(style);
        }
    }

    /// The builder's own shapes: Number, Bool and Str fill the mirror's fields
    /// and the Str block owns its `xmlStrdup`'d string (the free shape
    /// `xmlXPathFreeObject` reproduces: xpath.c:4236-4240). An EMPTY node set
    /// answers the C's copy shape — XPATH_NODESET, boolval 0, a set block with
    /// a NULL `nodeTab` (`NodeSetCreate(NULL)`, xpath.c:3547).
    #[test]
    fn the_builder_fills_the_mirror_fields() {
        let _guard = crate::apply::tests::lock();
        // SAFETY: the values are ours; the blocks are libxml2 memory the test
        // frees (no xmlXPathFreeObject import — the free shape is reproduced
        // by hand here, and the difftest case pins it for real).
        unsafe {
            let none = core::ptr::null_mut();
            let n = build_object(&Value::Number(42.0), None, none);
            assert!(!n.is_null());
            let on = n.cast::<XmlXPathObject>();
            assert_eq!((*on).type_, XPATH_NUMBER);
            assert_eq!((*on).floatval, 42.0);
            xmlFree(n);

            let b = build_object(&Value::Bool(true), None, none);
            assert!(!b.is_null());
            let ob = b.cast::<XmlXPathObject>();
            assert_eq!((*ob).type_, XPATH_BOOLEAN);
            assert_eq!((*ob).boolval, 1);
            xmlFree(b);

            let s = build_object(&Value::Str(String::from("hi")), None, none);
            assert!(!s.is_null());
            let os = s.cast::<XmlXPathObject>();
            assert_eq!((*os).type_, XPATH_STRING);
            assert!(!(*os).stringval.is_null());
            let text = CStr::from_ptr((*os).stringval.cast::<std::ffi::c_char>());
            assert_eq!(text.to_bytes(), b"hi");
            // The free shape xmlXPathFreeObject runs for XPATH_STRING
            // (:4236-4240): the string first, then the block.
            xmlFree((*os).stringval.cast::<core::ffi::c_void>());
            xmlFree(s);

            // The empty set: XPATH_NODESET with a NULL-tab set block. The free
            // shape xmlXPathFreeObject runs for it (:4231-4241 → FreeNodeSet
            // :4108-4121): the (NULL) tab, the set, then the block.
            let ns = build_object(&Value::Nodes(vec![]), None, none);
            assert!(!ns.is_null());
            let on2 = ns.cast::<XmlXPathObject>();
            assert_eq!((*on2).type_, XPATH_NODESET);
            assert_eq!((*on2).boolval, 0);
            let set = (*on2).nodesetval;
            assert!(!set.is_null());
            assert_eq!((*set).nodeNr, 0);
            assert_eq!((*set).nodeMax, 0);
            assert!((*set).nodeTab.is_null());
            xmlFree((*set).nodeTab.cast::<core::ffi::c_void>());
            xmlFree(set.cast::<core::ffi::c_void>());
            xmlFree(ns);
        }
    }

    /// A node-set global answers the C's copy shape carrying the HOST's own
    /// pointers: `select='/*'` the input's root element, `select='//@foo'` its
    /// attribute — mapped through the entry's FORWARD tables (the push_arg
    /// shape). The free shape is FreeNodeSet's (tab + set, then block; the
    /// NODES are the host's and are NOT freed, xpath.c:4108-4121).
    #[test]
    fn a_node_set_global_maps_to_the_host_nodes() {
        let _guard = lock();
        // SAFETY: we own the docs, the style and the context for the whole
        // call; the stylesheet takes the style doc and free_stylesheet releases it.
        unsafe {
            let doc = style_doc();
            add_elem(doc, c"variable", &[(c"name", c"n"), (c"select", c"/*")]);
            add_elem(doc, c"variable", &[(c"name", c"a"), (c"select", c"//@foo")]);
            add_elem(doc, c"template", &[(c"match", c"/")]);
            let style = crate::stylesheet::parse_stylesheet_doc(doc);
            assert!(!style.is_null());
            let input = input_doc();
            let root = (*input).children;
            assert!(!root.is_null());
            let attr = xmlNewProp(root, cz(c"foo"), cz(c"b"));
            assert!(!attr.is_null());
            let ctxt = new_transform_context(style, input);
            assert!(!ctxt.is_null());
            (*ctxt).globalVars = xmlHashCreate(20);
            // Before a run there is no document to select from (transform.c:5876-5877 sets it).
            (*ctxt).initialContextDoc = input;
            assert_eq!(eval_global_variables(ctxt), 0);

            // `/*` — the host's root element pointer.
            let o = variable_lookup(ctxt, cz(c"n"), core::ptr::null());
            assert!(!o.is_null(), "the node-set global must answer");
            let obj = o.cast::<XmlXPathObject>();
            assert_eq!((*obj).type_, XPATH_NODESET);
            assert_eq!((*obj).boolval, 0);
            let set = (*obj).nodesetval;
            assert!(!set.is_null());
            assert_eq!((*set).nodeNr, 1);
            assert_eq!(*(*set).nodeTab as usize, root as usize);
            xmlFree((*set).nodeTab.cast::<core::ffi::c_void>());
            xmlFree(set.cast::<core::ffi::c_void>());
            xmlFree(o);

            // `//@foo` — the host's xmlAttrPtr (the attribute side table).
            let o2 = variable_lookup(ctxt, cz(c"a"), core::ptr::null());
            assert!(!o2.is_null(), "the attribute node-set must answer");
            let obj2 = o2.cast::<XmlXPathObject>();
            assert_eq!((*obj2).type_, XPATH_NODESET);
            let set2 = (*obj2).nodesetval;
            assert!(!set2.is_null());
            assert_eq!((*set2).nodeNr, 1);
            assert_eq!(*(*set2).nodeTab as usize, attr as usize);
            xmlFree((*set2).nodeTab.cast::<core::ffi::c_void>());
            xmlFree(set2.cast::<core::ffi::c_void>());
            xmlFree(o2);

            free_transform_context(ctxt);
            xmlFreeDoc(input);
            free_stylesheet(style);
        }
    }

    /// An RTF global answers the C's copy shape (variables.c:1201-1237 →
    /// ObjectCopy's NODESET fall-through): XPATH_XSLT_TREE, boolval 0, `user`
    /// and the set's one node both pointing at the materialised container —
    /// a host document whose marker name is libxslt's own (xsltInternals.h:
    /// 47-48) and whose children carry the body's result. The container is
    /// the ENTRY's: `free_transform_context` frees it (transform.c:757), and
    /// the object's own free road is FreeNodeSet's — tab + set, NOT the nodes
    /// (xpath.c:5465-5467).
    #[test]
    fn an_rtf_global_maps_to_a_materialised_container() {
        let _guard = lock();
        // SAFETY: we own the docs, the style and the context for the whole
        // call; the stylesheet takes the style doc and free_stylesheet releases it.
        unsafe {
            let doc = style_doc();
            let root = (*doc).children;
            let xsl = (*root).ns;
            let var = xmlNewDocNode(doc, xsl, cz(c"variable"), core::ptr::null());
            assert!(!var.is_null());
            assert!(!xmlNewProp(var, cz(c"name"), cz(c"t")).is_null());
            let text = xmlNewDocText(doc, cz(c"42"));
            assert!(!text.is_null());
            assert!(!xmlAddChild(var, text).is_null());
            assert!(!xmlAddChild(root, var).is_null());
            add_elem(doc, c"template", &[(c"match", c"/")]);
            let style = crate::stylesheet::parse_stylesheet_doc(doc);
            assert!(!style.is_null());
            let input = input_doc();
            let ctxt = new_transform_context(style, input);
            assert!(!ctxt.is_null());
            (*ctxt).globalVars = xmlHashCreate(20);
            assert_eq!(eval_global_variables(ctxt), 0);

            let o = variable_lookup(ctxt, cz(c"t"), core::ptr::null());
            assert!(!o.is_null(), "the RTF global must answer");
            let obj = o.cast::<XmlXPathObject>();
            assert_eq!((*obj).type_, XPATH_XSLT_TREE);
            // The stored object's own boolval = 0 (variables.c:1237) and the
            // copy's own (xpath.c:5423).
            assert_eq!((*obj).boolval, 0);
            let set = (*obj).nodesetval;
            assert!(!set.is_null());
            assert_eq!((*set).nodeNr, 1);
            let container = *(*set).nodeTab;
            assert!(!container.is_null());
            // `user` rides the memcpy'd copy (xpath.c:5366).
            assert_eq!((*obj).user as usize, container as usize);
            // The container is a document whose marker name is libxslt's
            // own and whose children carry the body's result.
            let marker = CStr::from_ptr((*container).name.cast::<std::ffi::c_char>());
            assert_eq!(marker.to_bytes(), b" fake node libxslt");
            let first = (*container).children;
            assert!(!first.is_null());
            assert_eq!((*first).type_, XML_TEXT_NODE);
            let content = CStr::from_ptr((*first).content.cast::<std::ffi::c_char>());
            assert_eq!(content.to_bytes(), b"42");

            // The object's free road: FreeNodeSet (tab + set), then the
            // block — the container is the entry's and is NOT freed here.
            xmlFree((*set).nodeTab.cast::<core::ffi::c_void>());
            xmlFree(set.cast::<core::ffi::c_void>());
            xmlFree(o);
            // The free road frees the container (the persistRVT chain).
            free_transform_context(ctxt);
            xmlFreeDoc(input);
            free_stylesheet(style);
        }
    }

    /// A param the host stored on the context rides the snapshot FIRST-WINS
    /// (transform.c:6017-6021 — the hash is filled with the params before the
    /// declaration walk; variables.c:1300-1303 skips a shadowed declaration),
    /// so `variable_lookup` answers the PARAM's value — and the store CREATES
    /// the host's hash (variables.c:1532-1533), so the NULL-hash arm does not
    /// fire.
    #[test]
    fn a_stored_param_shadows_the_declaration() {
        let _guard = lock();
        // SAFETY: we own the docs, the style and the context for the whole
        // call; the stylesheet takes the style doc and free_stylesheet releases
        // it; the C strings live for the whole call.
        unsafe {
            let doc = style_doc();
            add_elem(doc, c"param", &[(c"name", c"p"), (c"select", c"'decl'")]);
            add_elem(doc, c"template", &[(c"match", c"/")]);
            let style = crate::stylesheet::parse_stylesheet_doc(doc);
            assert!(!style.is_null());
            let input = input_doc();
            let ctxt = new_transform_context(style, input);
            assert!(!ctxt.is_null());
            // No hash from the host — the store creates it
            // (variables.c:1532-1533), so the NULL-hash arm stays quiet.
            assert!((*ctxt).globalVars.is_null());
            let name = CString::new("p").unwrap();
            let value = CString::new("'cli'").unwrap();
            assert_eq!(
                crate::params::eval_one_user_param(ctxt, cz(name.as_c_str()), cz(value.as_c_str())),
                0
            );
            assert!(
                !(*ctxt).globalVars.is_null(),
                "the param store creates the hash"
            );
            assert_eq!(eval_global_variables(ctxt), 0);
            // The param shadows the declaration: the answer is the PARAM's
            // value ("cli"), NOT the declaration's ("decl").
            let o = variable_lookup(ctxt, cz(c"p"), core::ptr::null());
            assert!(!o.is_null(), "the param must answer");
            let obj = o.cast::<XmlXPathObject>();
            assert_eq!((*obj).type_, XPATH_STRING);
            let text = CStr::from_ptr((*obj).stringval.cast::<std::ffi::c_char>());
            assert_eq!(text.to_bytes(), b"cli");
            // The free road: the string first, then the block (the shape
            // xmlXPathFreeObject runs for XPATH_STRING, xpath.c:4236-4240).
            xmlFree((*obj).stringval.cast::<core::ffi::c_void>());
            xmlFree(o);
            // The free road gives the created hash back (context.rs).
            free_transform_context(ctxt);
            xmlFreeDoc(input);
            free_stylesheet(style);
        }
    }

    /// The APPLY road fills the same table (transform.c:6017-6026): after
    /// `xsltApplyStylesheetUser` on a context the host owns, `xsltVariableLookup`
    /// answers the stylesheet's global, and the context's hash was CREATED when
    /// NULL. The values come from the RUN's own engine context, so nothing is
    /// evaluated twice.
    #[test]
    fn the_apply_road_fills_the_lookup_table() {
        let _guard = lock();
        // SAFETY: we own the docs, the style and the context for the whole call;
        // the stylesheet takes the style doc and free_stylesheet releases it; the
        // apply road never frees a context it was handed (transform.c:6201-6202).
        unsafe {
            let doc = style_doc();
            add_elem(doc, c"variable", &[(c"name", c"g"), (c"select", c"5")]);
            add_elem(doc, c"template", &[(c"match", c"/")]);
            let style = crate::stylesheet::parse_stylesheet_doc(doc);
            assert!(!style.is_null());
            let input = input_doc();
            let ctxt = new_transform_context(style, input);
            assert!(!ctxt.is_null());
            // No hash from the host — the apply road creates it
            // (transform.c:6017-6018).
            assert!((*ctxt).globalVars.is_null());
            let res = crate::apply::apply_stylesheets_user(
                style,
                input,
                core::ptr::null(),
                core::ptr::null(),
                core::ptr::null_mut(),
                ctxt,
            );
            assert!(
                !res.is_null(),
                "the identity template must produce a result"
            );
            assert!(
                !(*ctxt).globalVars.is_null(),
                "the apply road creates the host's hash"
            );
            // The computed global answers — the C reads the same hash
            // (variables.c:1907-1910).
            let o = variable_lookup(ctxt, cz(c"g"), core::ptr::null());
            assert!(!o.is_null(), "the run's global must answer after the apply");
            let obj = o.cast::<XmlXPathObject>();
            assert_eq!((*obj).type_, XPATH_NUMBER);
            assert_eq!((*obj).floatval, 5.0);
            xmlFree(o);
            // The free road gives the created hash back and drops the entry.
            free_transform_context(ctxt);
            xmlFreeDoc(res);
            xmlFreeDoc(input);
            free_stylesheet(style);
        }
    }

    /// Partial retention + the state flip: a FAILING global keeps the walk
    /// going (variables.c:1346-1356 — the C answers 0 and keeps every computed
    /// value) and flips the context's state to STOPPED (:1173). The later
    /// global is retained; the failed one answers NULL (the C re-evaluates it
    /// and fails again, :1922-1928).
    #[test]
    fn a_failing_global_retains_the_others_and_stops() {
        let _guard = lock();
        // SAFETY: we own the docs, the style and the context for the whole
        // call; the stylesheet takes the style doc and free_stylesheet releases it.
        unsafe {
            let doc = style_doc();
            // g1 fails (an undefined variable); g2 succeeds AFTER it — the
            // walk keeps going, so g2 is computed and retained.
            add_elem(doc, c"variable", &[(c"name", c"g1"), (c"select", c"$nope")]);
            add_elem(doc, c"variable", &[(c"name", c"g2"), (c"select", c"7")]);
            add_elem(doc, c"template", &[(c"match", c"/")]);
            let style = crate::stylesheet::parse_stylesheet_doc(doc);
            assert!(!style.is_null());
            let input = input_doc();
            let ctxt = new_transform_context(style, input);
            assert!(!ctxt.is_null());
            (*ctxt).globalVars = xmlHashCreate(20);
            // The C answers 0 even with a failing global (:1346-1356).
            assert_eq!(eval_global_variables(ctxt), 0);
            // The state flipped to STOPPED (:1173).
            assert_eq!((*ctxt).state, XSLT_STATE_STOPPED);
            // The LATER global is retained (the walk kept going).
            let o = variable_lookup(ctxt, cz(c"g2"), core::ptr::null());
            assert!(!o.is_null(), "the later global must answer");
            let obj = o.cast::<XmlXPathObject>();
            assert_eq!((*obj).type_, XPATH_NUMBER);
            assert_eq!((*obj).floatval, 7.0);
            xmlFree(o);
            // The FAILED one answers NULL — the C re-evaluates it and fails
            // again, so NULL is the answer either way (:1922-1928).
            assert!(variable_lookup(ctxt, cz(c"g1"), core::ptr::null()).is_null());
            free_transform_context(ctxt);
            xmlFreeDoc(input);
            free_stylesheet(style);
        }
    }

    /// The REDEFINITION arm on the standalone road (variables.c:1320-1334): a
    /// VARIABLE declaration walked onto a hash entry of the SAME document. The C
    /// logs the pair, raises the state OK→ERROR and the walk CONTINUES with the
    /// winning declaration stored — so the export answers 0, the state is ERROR
    /// (NOT OK, and NOT STOPPED — no global failed), and `variable_lookup`
    /// answers the winner's value. variableerr12's shape: variable FIRST, param
    /// SECOND, so the param is walked FIRST (the list is PREPENDED) and wins.
    #[test]
    fn a_redefinition_keeps_the_walk_and_raises_the_state_to_error() {
        let _guard = lock();
        // SAFETY: we own the docs, the style and the context for the whole
        // call; the stylesheet takes the style doc and free_stylesheet releases it.
        unsafe {
            let doc = style_doc();
            add_elem(doc, c"variable", &[(c"name", c"v"), (c"select", c"'VAR'")]);
            add_elem(doc, c"param", &[(c"name", c"v"), (c"select", c"'PAR'")]);
            add_elem(doc, c"template", &[(c"match", c"/")]);
            let style = crate::stylesheet::parse_stylesheet_doc(doc);
            assert!(!style.is_null());
            let input = input_doc();
            let ctxt = new_transform_context(style, input);
            assert!(!ctxt.is_null());
            (*ctxt).globalVars = xmlHashCreate(20);
            // The C answers 0 even with the redefinition (:1346-1356).
            assert_eq!(eval_global_variables(ctxt), 0);
            // The state is ERROR (:1320-1334 raises OK→ERROR), NOT STOPPED — no
            // global failed, so :1173 never fired.
            assert_eq!((*ctxt).state, XSLT_STATE_ERROR);
            // The param wins (first-wins in the REVERSE walk), so the lookup
            // answers its value — the walk kept every declaration stored.
            let o = variable_lookup(ctxt, cz(c"v"), core::ptr::null());
            assert!(!o.is_null(), "the winning declaration must answer");
            let obj = o.cast::<XmlXPathObject>();
            assert_eq!((*obj).type_, XPATH_STRING);
            let text = CStr::from_ptr((*obj).stringval.cast::<std::ffi::c_char>());
            assert_eq!(text.to_bytes(), b"PAR");
            // The free shape xmlXPathFreeObject runs for XPATH_STRING
            // (:4236-4240): the string first, then the block.
            xmlFree((*obj).stringval.cast::<core::ffi::c_void>());
            xmlFree(o);
            free_transform_context(ctxt);
            xmlFreeDoc(input);
            free_stylesheet(style);
        }
    }
}
