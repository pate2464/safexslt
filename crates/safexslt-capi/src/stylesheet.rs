//! The stylesheet lifecycle — `xsltParseStylesheetDoc` + `xsltFreeStylesheet`.
//!
//! The HOST owns every tree that crosses the boundary, so parsing a
//! stylesheet is three steps that touch three owners:
//!
//! 1. **copy-IN** the host's `xmlDoc` into a safexslt arena [`Document`]
//!    ([`crate::copyin`]), because our engine works on an arena;
//! 2. **compile** that arena with OUR pipeline (`Stylesheet::compile_at_with_diags`)
//!    — libxslt's own parser is not used, and the compile
//!    front-end already reproduces `xsltParseStylesheetProcess`'s validation
//!    (compile.rs:1345-1372 "document is not a stylesheet", :3371 "empty
//!    stylesheet", :1472 the `xsl:version` warning);
//! 3. **fill the mirror** (`XsltStylesheet`) so the host program can read
//!    the fields it reads in style_fields.c — `doc` is the HOST's doc, NEVER a
//!    copy, and the seven output strings come from `xmlStrdup` so
//!    `xsltFreeStylesheet` can `xmlFree` them.
//!
//! **Ownership.** libxslt DETACHES the doc when the compile fails
//! (xslt.c:6715-6727: `style->doc = NULL` before `xsltFreeStylesheet`), so a
//! failed `xsltParseStylesheetDoc` leaves the document to the caller — exactly
//! what `t.h:57` relies on (`if (d && !st) xmlFreeDoc(d)`). On success the
//! stylesheet TAKES it and `xsltFreeStylesheet` `xmlFreeDoc`s it (xslt.c:1070-1072).
//!
//! **Why a registry.** The host holds a `xsltStylesheetPtr` and nothing else; our
//! compiled engine, the copy-IN side table and the doc we took have to
//! travel with it. It is a side table keyed by the pointer and not
//! `psvi`, because `source_doc.c:12` observes `psvi` on SOURCE nodes — so
//! [`REGISTRY`] is that table. `xsltFreeStylesheet` drops our data FIRST, because
//! libxml2's `xmlFreeDoc` does not follow anything we attached.
//!
//! Filled: `decimalFormat` (xslt.c:769/275-300), `xpathCtxt`
//! (xslt.c:790-797) and the doc-dict swap (xslt.c:6601-6610).
//!
//! Filled: the real `warnings` count — every recorded arm
//! that increments it (`CompileDiag::severity == Warning`). `errors` stays 0:
//! xslt.c:6715-6723 fails the load on a nonzero count, so an Ok compile carries
//! none.
//!
//! Filled: the excluded-prefix stack (`exclPrefix`,
//! `exclPrefixTab`, `exclPrefixNr`, `exclPrefixMax`) — `exclPrefixPush`,
//! xslt.c:150-185, built from the compiled `exclude_ns` with each URI interned
//! through the stylesheet's dict. The free road releases only the array
//! (xslt.c:1033-1034); the dict owns the entries.
//!
//! Filled: the parse-time hash group — `stripSpaces` +
//! `stripAll` (xslt.c:1557-1588/1690-1727), `cdataSection` (xslt.c:1316-1378)
//! and `nsHash` (xslt.c:3716-3732, `xsltGatherNamespaces`), all real
//! `xmlHashTable`s (size 10) whose keys the hash COPIES (hash.c:486-541); the
//! free road releases them with `xmlHashFree(table, NULL)` (xslt.c:1027-1032),
//! which frees only the copied keys.
//!
//! Filled: the `keys` list — `xsltAddKey`'s APPEND
//! (keys.c:402-411) over `engine.keys`, which is already in libxslt's list
//! order; the four strings are `xmlStrdup`'d, `inst` is borrowed through the
//! copy-IN side table, and `comp`/`usecomp`/`nsList` stay NULL (libxslt-
//! internal — our engine compiles the key expressions itself). The free road
//! gains `xsltFreeKeys` (xslt.c:1007 → keys.c:203-206).
//!
//! Not filled: `preComps` stays NULL BY DECISION.
//! It is libxslt-INTERNAL runtime data — libxslt prepends one `xsltStylePreComp`
//! per body instruction at parse time (preproc.c:368-369), and each block's
//! `func`/`comp`/`nsList` point at libxslt's internal static transform functions
//! and compiled XPath (not importable). Our engine walks bodies at APPLY time
//! into its own `InstructionSets` and never reads `preComps`; no host program
//! reads it either. Pinned by `parse_leaves_the_pre_comps_list_null`.
//!
//! Not filled: `templatesHash`, `nsDefs` and
//! `extInfos` stay NULL BY DECISION. `templatesHash`'s values are libxslt-
//! INTERNAL `xsltCompMatch` chains (compiled pattern `steps`, pattern.c:100-116)
//! our engine does not produce — our `TemplateRegistry.by_name` is a different
//! shape — and nothing reads the mirror. `nsDefs` is the extension road: libxslt
//! fills it unconditionally from the ext-prefix tokens, but our engine carries
//! that data internally and no host reads the mirror. `extInfos` is the exception:
//! it is filled via `crate::extdata::style_init_all` when a module IS
//! registered under one of the style's ext URIs (NULL otherwise — the shape
//! every ordinary parse keeps). Pinned by
//! `parse_leaves_the_extension_and_comp_match_fields_null`. The `templates`
//! xsltTemplate LIST is a separate unfilled field (also unobserved — no host
//! reads `ss->templates`).

use safexslt::tree::NumberMap as HashMap;
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::sync::{Arc, Mutex, MutexGuard};

use safexslt::compile::{
    DecimalFormat, DiagSeverity, RootKind, Stylesheet, compile_diag_lines, unreported_rejection,
};
use safexslt::runtime::check_bodies;
use safexslt::tree::{NodeId, NodeKind};

use crate::copyin::copy_in;
use crate::libxml2::{
    XmlChar, XmlDoc, XmlNode, xmlDictCreate, xmlDictFree, xmlDictLookup, xmlDictReference, xmlFree,
    xmlFreeDoc, xmlHashAddEntry2, xmlHashCreate, xmlHashFree, xmlHashUpdateEntry, xmlMalloc,
    xmlRealloc, xmlStrdup, xmlXPathContextSetCache, xmlXPathFreeContext, xmlXPathNewContext,
};
use crate::libxslt::{XsltDecimalFormat, XsltKeyDef, XsltStylesheet};

/// A borrowed host `xmlNode *` list — copy-IN's forward side table.
///
/// SAFETY: the nodes belong to the host's document, which outlives the entry
/// (the stylesheet takes it, `xsltFreeStylesheet` releases it).
#[repr(transparent)]
struct HostNodes(Vec<*mut XmlNode>);
// SAFETY: see the type's own comment — borrowed, host-owned, mutex-guarded.
unsafe impl Send for HostNodes {}
// SAFETY: see the type's own comment; every access goes through the mutex.
unsafe impl Sync for HostNodes {}

/// The host's copy of a file the engine read for a stylesheet.
struct FileCopy(crate::copyout::CopiedOut);
// SAFETY: the copy belongs to the entry; it is made before it enters the table and freed
// after it left it.
unsafe impl Send for FileCopy {}
// SAFETY: as above; every access goes through the mutex.
unsafe impl Sync for FileCopy {}

/// What we keep for one parsed stylesheet, keyed by the HOST's pointer.
struct Registered {
    /// Our compiled engine — one `Arc` per parse, shared by every run.
    engine: Arc<Stylesheet>,
    /// copy-IN's side table, both directions.
    hosts: HostNodes,
    back: HashMap<usize, NodeId>,
    /// Copies of included and imported files, by the index of their document node. The
    /// engine read these files, so the host has no document of its own for them.
    files: HashMap<u32, FileCopy>,
}

/// The side table: host `xsltStylesheetPtr` → our data.
///
/// A `Vec`, not a `HashMap`: a process parses a handful of stylesheets, and
/// `Vec::new()` is `const` (so the static needs no lazy initialisation) while
/// `HashMap::new()` is not on this toolchain.
static REGISTRY: Mutex<Vec<(usize, Registered)>> = Mutex::new(Vec::new());

/// Lock the registry, surviving a poisoned lock.
///
/// Unwinding across the C ABI is undefined behaviour, and the data behind a
/// poison is still ours to drop, so the guard is recovered instead.
fn registry() -> MutexGuard<'static, Vec<(usize, Registered)>> {
    match REGISTRY.lock() {
        Ok(guard) => guard,
        Err(err) => err.into_inner(),
    }
}

/// Is `key` (a host `xsltStylesheetPtr`) registered?
#[cfg(test)]
fn is_registered(key: usize) -> bool {
    registry().iter().any(|&(k, _)| k == key)
}

/// Drop `key`'s entry (libxml2's `xmlFreeDoc` does not follow it, so this runs BEFORE the
/// struct is freed). The answer is the copies of its files, for the caller to free.
fn unregister(key: usize) -> Vec<*mut XmlDoc> {
    // Out of the table first, then freed: libxml2 tells the host about every node it frees
    // (`xmlDeregisterNodeDefault`), and the host may call this library from there.
    let registered = {
        let mut guard = registry();
        let pos = guard.iter().position(|&(k, _)| k == key);
        pos.map(|pos| guard.remove(pos).1)
    };
    let files = registered.map(|registered| registered.files);
    let files = files.into_iter().flatten();
    files.map(|(_, file)| file.0.doc()).collect()
}

/// The host node of a stylesheet node in an included or imported file. The first question
/// about a file copies it for the host, and the copy lives as long as the stylesheet.
fn file_node(style: *mut XsltStylesheet, id: NodeId) -> Option<*mut XmlNode> {
    let engine = lookup_engine(style)?;
    if id.doc != engine.doc.root().doc || id.node as usize >= engine.doc.nodes.len() {
        return None;
    }
    let mut file = id;
    while let Some(parent) = engine.doc.get(file).parent {
        file = parent;
    }
    let known = |registered: &Registered| {
        let copy = registered.files.get(&file.node)?;
        copy.0.hosts().get((id.node - file.node) as usize).copied()
    };
    let find = |guard: &[(usize, Registered)]| {
        let (_, registered) = guard.iter().find(|(key, _)| *key == style as usize)?;
        known(registered)
    };
    if let Some(node) = find(&registry()) {
        return Some(node).filter(|p| !p.is_null());
    }
    let chain = engine.import_chain();
    let url = chain.iter().find_map(|style| {
        let own = std::iter::once((style.root, &style.doc_url));
        let mut all = own.chain(style.included_files.iter().map(|f| (f.root, &f.url)));
        all.find(|(root, _)| engine.doc.get(*root).parent == Some(file))
            .and_then(|(_, url)| url.clone())
    });
    // Built without the lock: libxml2 tells the host about every new node.
    // SAFETY: `style` is registered, so it is live, and so is its dictionary.
    let copy = unsafe {
        let dict = (*style).dict;
        if !dict.is_null() {
            crate::libxml2::xmlDictReference(dict);
        }
        crate::copyout::copy_out_file(&engine.doc, file, url.as_deref(), dict)?
    };
    let mut guard = registry();
    let (_, registered) = guard.iter_mut().find(|(key, _)| *key == style as usize)?;
    let spare = if registered.files.contains_key(&file.node) {
        Some(copy)
    } else {
        for (index, &node) in copy.hosts().iter().enumerate() {
            if !node.is_null() {
                let id = NodeId::new(file.doc, file.node + index as u32);
                registered.back.insert(node as usize, id);
            }
        }
        registered.files.insert(file.node, FileCopy(copy));
        None
    };
    let node = known(registered);
    drop(guard);
    if let Some(copy) = spare {
        // SAFETY: another thread was faster; nobody saw this copy.
        unsafe { crate::libxml2::xmlFreeDoc(copy.doc()) };
    }
    node.filter(|p| !p.is_null())
}

/// The compiled engine a registered stylesheet carries, keyed by its HOST
/// pointer.
///
/// `None` for a NULL or an unregistered pointer — a stylesheet our parse did not
/// hand back. libxslt would dereference such a pointer and crash; answering
/// `None` is the safe divergence (the same contract [`crate::context`]'s creation
/// follows), and no caller can reach it: every `xsltStylesheetPtr` in play came
/// from [`parse_stylesheet_doc`], which registers it. The `Arc` clone keeps the
/// engine alive for the whole run even if the host frees the stylesheet first.
pub fn lookup_engine(style: *mut XsltStylesheet) -> Option<Arc<Stylesheet>> {
    if style.is_null() {
        return None;
    }
    // SAFETY: the registry is process-wide and [`registry`] survives a poisoned
    // lock; the guard is alive for the whole expression, so the borrowed
    // `Registered` the `map` closure reads is valid while it clones the `Arc`.
    registry()
        .iter()
        .find(|&&(key, _)| key == style as usize)
        .map(|(_, registered)| registered.engine.clone())
}

/// The host `xmlNode` a STYLESHEET arena node became: the ext
/// dispatch's `inst` argument road. libxslt hands the host callback the C
/// instruction node (`function(ctxt, contextNode, cur, cur->psvi)`,
/// transform.c:2905 — `cur` IS `ctxt->inst`, the stylesheet node being applied);
/// our engine's dispatch knows the arena id, so the hook closure
/// maps it here through the stylesheet's OWN copy-IN forward table (`hosts[i]` is the host node
/// that became arena node `i`).
///
/// A node of an included or imported file answers its copy ([`file_node`]). `None` for a
/// NULL or an unregistered pointer, and for a node of another document.
pub fn stylesheet_host_node(style: *mut XsltStylesheet, id: NodeId) -> Option<*mut XmlNode> {
    if style.is_null() {
        return None;
    }
    // SAFETY: the registry is process-wide and [`registry`] survives a poisoned
    // lock; the guard is alive for the whole expression, so the borrowed
    // `Registered` the closure reads is valid while it copies the pointer out.
    let own = registry()
        .iter()
        .find(|&&(key, _)| key == style as usize)
        .and_then(|(_, registered)| registered.hosts.0.get(id.node as usize).copied())
        .filter(|p| !p.is_null());
    own.or_else(|| file_node(style, id))
}

/// The host `xmlNode` → arena [`NodeId`] road, the mirror of
/// [`stylesheet_host_node`]: what the HOST's `xsltEvalAttrValueTemplate` (and
/// any future callback that holds a stylesheet node) needs. The host callback
/// holds the C instruction node (`inst`), which libxslt hands back from the
/// dispatch's `cur` — so the registry's REVERSE table (`Registered::back`,
/// filled for every node kind by copy-IN) maps it to the arena id the
/// engine can evaluate at. `host_sequence_body` already rides this table.
///
/// `None` for a NULL or unregistered `style`, and for a node the table does not
/// carry — the same safe divergence as [`stylesheet_host_node`] (libxslt would
/// dereference/crash; no reachable caller can hit it, since every `inst` the
/// dispatch holds came from the registered stylesheet's own tree).
pub fn stylesheet_arena_node(style: *mut XsltStylesheet, host: *mut XmlNode) -> Option<NodeId> {
    if style.is_null() || host.is_null() {
        return None;
    }
    // SAFETY: the registry is process-wide and [`registry`] survives a poisoned
    // lock; the guard is alive for the whole expression, so the borrowed
    // `Registered` the closure reads is valid while it copies the id out.
    registry()
        .iter()
        .find(|&&(key, _)| key == style as usize)
        .and_then(|(_, registered)| registered.back.get(&(host as usize)).copied())
}

/// The host `list` → compiled-body road: the sequence
/// constructor's FIRST node in the STYLESHEET doc, walked to the engine's body
/// NodeIds.
///
/// `xsltApplyOneTemplate`'s `list` is always the FIRST CHILD of a declaration
/// element (templates.c:247 `inst->children`, variables.c:987 `variable->tree`,
/// variables.c:1222 `elem->tree`, libexslt/functions.c:444/:791). The C's
/// sequence constructor walks the tree rooted at `list` (transform.c:2386-2387,
/// `cur = list; while (cur != NULL)`); our engine's
/// `TransformContext::apply_one_template` takes the body as a
/// FLAT slice and descends into literal-result children itself (runtime.rs:
/// 9317-9322), so the body is the declaration element's DIRECT children —
/// `list` and its siblings, terminating at the sibling chain's NULL.
///
/// Each host node maps through the registry's reverse table (`Registered::
/// back`), which copy-IN's `register` fills for EVERY node kind (copyin.rs:
/// 326). The table the task text feared `into_doc()` dropped is in fact KEPT
/// for the stylesheet (this file, `parse_stylesheet_doc` via `into_parts`). A
/// node the table does not know is SKIPPED (it cannot be a copied declaration's
/// child). NULL or unregistered `style` answers an empty body — the same safe
/// divergence [`lookup_engine`] follows.
///
/// # Safety
///
/// `style` is NULL or a registered host `xsltStylesheetPtr`; `list` is NULL or
/// a live node of the stylesheet's HOST document, which outlives the registry
/// entry — so the sibling walk reads live `next` pointers.
pub unsafe fn host_sequence_body(style: *mut XsltStylesheet, list: *mut XmlNode) -> Vec<NodeId> {
    let mut body = Vec::new();
    if style.is_null() || list.is_null() {
        return body;
    }
    // SAFETY: the registry is process-wide and [`registry`] survives a poisoned
    // lock; the guard is alive for the whole expression, so the borrowed
    // `Registered` stays valid while the walk below reads it.
    let guard = registry();
    let registered: Option<&Registered> = guard
        .iter()
        .find(|&&(key, _)| key == style as usize)
        .map(|entry| &entry.1);
    let Some(registered) = registered else {
        return body;
    };
    // SAFETY: `list` and every node reachable from it belong to the host
    // document the entry borrowed; we only read `next`.
    let mut cur = list;
    while !cur.is_null() {
        let next = unsafe { (*cur).next };
        if let Some(id) = registered.back.get(&(cur as usize)).copied() {
            // libxslt's stylesheet preprocessor strips whitespace-only text
            // nodes from the stylesheet tree (xslt.c:3402-3425), so the C
            // sequence constructor never sees them. Our compile mirrors that
            // stripping on the arena — `preprocess_element` unlinks a blank
            // text node that has no preserve-space — but the HOST document
            // still carries those nodes and copy-IN maps every kind through
            // `back`. A blank text node in the host chain therefore maps to an
            // arena text node the preprocessor detached (parent None). The
            // engine's text arm writes whatever the body holds, so pushing such
            // a node would emit whitespace libxslt never emits — and, worse,
            // make a following `xsl:attribute` see a non-empty target and fail
            // the run. Skip what the preprocessor detached. (Comments and PIs
            // are unlinked too, but the sequence constructor skips those kinds
            // itself.)
            let node = registered.engine.doc.get(id);
            if !(node.kind == NodeKind::Text && node.parent.is_none()) {
                body.push(id);
            }
        }
        cur = next;
    }
    body
}

/// `xmlStrdup` of an optional Rust string; NULL for `None`.
///
/// libxslt leaves `style->version`/`encoding`/... NULL when the attribute is
/// absent (xslt.c:1205-1216 only assign when `prop != NULL`), so `None` must
/// stay NULL — `xsltFreeStylesheet` guards every one of them (xslt.c:1035-1048).
///
/// # Safety
///
/// The result is libxml2 memory the host frees.
unsafe fn strdup_opt(value: Option<&str>) -> *mut XmlChar {
    let Some(text) = value else {
        return core::ptr::null_mut();
    };
    // A NUL inside the string cannot survive a C boundary; libxslt would have
    // read the attribute's own bytes, so this cannot happen for a real parse.
    let Ok(cstring) = CString::new(text) else {
        return core::ptr::null_mut();
    };
    // SAFETY: `xmlStrdup` copies the NUL-terminated bytes into libxml2 memory,
    // so `cstring` only has to live for the call (xmlstring.h:41, a real
    // XMLPUBFUN function — not one of the four allocator DATA symbols).
    unsafe { xmlStrdup(cstring.as_ptr() as *const XmlChar) }
}

/// libxslt's three-state output flags: -1 while the attribute is absent
/// (xslt.c:767-770), then 1/0 once `xsl:output` carried it (xslt.c:1273-1303).
fn tri_state(value: Option<bool>) -> c_int {
    match value {
        None => -1,
        Some(true) => 1,
        Some(false) => 0,
    }
}

/// libxslt's three userdata literals for the parse-time hashes:
/// the `stripSpaces` entries carry `"strip"` (xslt.c:1727) or `"preserve"`
/// (xslt.c:1588), the `cdataSection` entries carry `"cdata"` (xslt.c:1378).
/// They are C string literals — not heap memory — and `xmlHashFree(table, NULL)`
/// never frees a payload (hash.c:235-236), so the mirror stores pointers to
/// these statics. They are READ at runtime: `xsltFindElemSpaceHandling`
/// compares them byte-for-byte (imports.c:369-372), and the cdataSection
/// lookup only tests the payload's PRESENCE (transform.c:912-921).
static STRIP_MARK: [XmlChar; 6] = [b's', b't', b'r', b'i', b'p', 0];
static PRESERVE_MARK: [XmlChar; 9] = [b'p', b'r', b'e', b's', b'e', b'r', b'v', b'e', 0];
static CDATA_MARK: [XmlChar; 6] = [b'c', b'd', b'a', b't', b'a', 0];

/// One `xsltDecimalFormat` block built from the engine's compiled
/// [`DecimalFormat`] — `xsltNewDecimalFormat` (xslt.c:274-300), but every field
/// comes from the COMPILED declaration instead of the hardcoded defaults. Index 0
/// of the compiled list is the DEFAULT (name None), and an unnamed
/// `xsl:decimal-format` edits it in place (xslt.c:1424), so reading the compiled
/// list reflects a customized DEFAULT too; named declarations carry their own
/// `name`/`nsUri` (xslt.c:1440-1465).
///
/// MEMORY MODEL. `name` is strDUP'd — the C's `prop` is a fresh `xmlStrdup` from
/// `xsltGetQNameURI` (xsltutils.c:897) that `xsltFreeDecimalFormat` returns.
/// `nsUri` is the ONE divergence: the C BORROWS it (`ns->href`, a `const`
/// pointer it never frees, xsltutils.c:897), but the engine's compiled format
/// owns its strings and drops them after the parse, so the mirror copies it and
/// [`free_decimal_format_list`] hands it back — identical bytes, owned memory.
///
/// libxslt assigns every field but checks NONE of the `xmlStrdup` results, so a
/// string that fails to copy stays NULL and the block still hands back; only the
/// struct allocation itself is checked (NULL on failure). The zeroed block keeps
/// `next` NULL exactly as the C's explicit assignment does.
///
/// # Safety
///
/// The result is libxml2 memory; [`free_decimal_format_list`] frees every byte.
unsafe fn new_decimal_format_block(fmt: &DecimalFormat) -> *mut XsltDecimalFormat {
    // SAFETY: `xmlMalloc` is libxml2's allocator; every field is either zeroed
    // or holds an `xmlStrdup` block the free road returns.
    unsafe {
        let size = core::mem::size_of::<XsltDecimalFormat>();
        let raw = xmlMalloc(size);
        if raw.is_null() {
            return core::ptr::null_mut();
        }
        let block = raw.cast::<XsltDecimalFormat>();
        core::ptr::write_bytes(raw.cast::<u8>(), 0, size);
        (*block).name = strdup_opt(fmt.name.as_deref());
        (*block).nsUri = strdup_opt(fmt.ns_uri.as_deref());
        // xslt.c:285-296 — the ten pattern strings, from the compiled format.
        (*block).digit = strdup_opt(Some(fmt.digit.as_str()));
        (*block).patternSeparator = strdup_opt(Some(fmt.pattern_separator.as_str()));
        (*block).decimalPoint = strdup_opt(Some(fmt.decimal_point.as_str()));
        (*block).grouping = strdup_opt(Some(fmt.grouping.as_str()));
        (*block).percent = strdup_opt(Some(fmt.percent.as_str()));
        (*block).permille = strdup_opt(Some(fmt.permille.as_str()));
        (*block).zeroDigit = strdup_opt(Some(fmt.zero_digit.as_str()));
        (*block).minusSign = strdup_opt(Some(fmt.minus_sign.as_str()));
        (*block).infinity = strdup_opt(Some(fmt.infinity.as_str()));
        (*block).noNumber = strdup_opt(Some(fmt.no_number.as_str()));
        block
    }
}

/// The whole `style->decimalFormat` chain — xslt.c:769's DEFAULT head plus each
/// named declaration APPENDED at the chain's TAIL in document order
/// (xslt.c:1461-1465 walks to the end). The compiled list is already in that
/// order (index 0 = DEFAULT, then document order), so it is built block by
/// block. An empty list answers NULL (unreachable — the engine always keeps the
/// DEFAULT at index 0).
///
/// # Safety
///
/// The result is libxml2 memory; [`free_decimal_format_list`] frees the chain.
unsafe fn build_decimal_format_chain(formats: &[DecimalFormat]) -> *mut XsltDecimalFormat {
    // SAFETY: see the contract above; each block is [`new_decimal_format_block`]'s.
    unsafe {
        let mut head: *mut XsltDecimalFormat = core::ptr::null_mut();
        let mut tail: *mut XsltDecimalFormat = core::ptr::null_mut();
        for fmt in formats {
            let block = new_decimal_format_block(fmt);
            if block.is_null() {
                // OOM: the C's `xsltNewDecimalFormat` answers NULL here too
                // (xslt.c:281), so the chain simply stops growing.
                break;
            }
            if head.is_null() {
                head = block;
            } else {
                (*tail).next = block;
            }
            tail = block;
        }
        head
    }
}

/// `xsltFreeDecimalFormatList` (xslt.c:333-347) + `xsltFreeDecimalFormat`
/// (:303-330) — walk the chain, free each string field and `name`, then the
/// struct. `nsUri` is ALSO freed here, one step past the C: the C borrows it
/// (`ns->href`) and never frees it, but the mirror strDUP'd it (see
/// [`new_decimal_format_block`]), so it is ours to return. The DEFAULT block's
/// `nsUri` is NULL, so the free is a no-op there. The chain is reset to NULL so
/// a double free cannot reach the same block.
///
/// # Safety
///
/// `(*style).decimalFormat` is a chain [`build_decimal_format_chain`] built, or NULL.
unsafe fn free_decimal_format_list(style: *mut XsltStylesheet) {
    // SAFETY: see the function's own contract; every block is libxml2 memory handed back to `xmlFree`.
    unsafe {
        let mut iter = (*style).decimalFormat;
        while !iter.is_null() {
            let next = (*iter).next;
            for field in [
                &raw mut (*iter).digit,
                &raw mut (*iter).patternSeparator,
                &raw mut (*iter).decimalPoint,
                &raw mut (*iter).grouping,
                &raw mut (*iter).percent,
                &raw mut (*iter).permille,
                &raw mut (*iter).zeroDigit,
                &raw mut (*iter).minusSign,
                &raw mut (*iter).infinity,
                &raw mut (*iter).noNumber,
                &raw mut (*iter).name,
            ] {
                let ptr = *field;
                if !ptr.is_null() {
                    xmlFree(ptr.cast::<core::ffi::c_void>());
                    *field = core::ptr::null_mut();
                }
            }
            // nsUri is a `*const` field, so it is freed on its own (the array
            // above holds the `*mut` fields).
            if !(*iter).nsUri.is_null() {
                xmlFree((*iter).nsUri.cast_mut().cast::<core::ffi::c_void>());
                (*iter).nsUri = core::ptr::null();
            }
            xmlFree(iter.cast::<core::ffi::c_void>());
            iter = next;
        }
        (*style).decimalFormat = core::ptr::null_mut();
    }
}

/// `xsltFreeKeys` (xslt.c:1007 → keys.c:203-206) — walk the keydef list and
/// free each entry via `xsltFreeKeyDef`'s road (keys.c:81-100): the four
/// strings and `nsList` (NULL-guarded, in the C's order), then memset -1, then
/// the struct. `comp`/`usecomp` are never filled ([`fill_keys`]'s decision), so
/// libxslt's `xmlXPathFreeCompExpr` road is a no-op here and needs no import;
/// `inst` is borrowed and never freed (the C frees no node either).
///
/// # Safety
///
/// `(*style).keys` is a list [`fill_keys`] built, or NULL.
unsafe fn free_keys(style: *mut XsltStylesheet) {
    // SAFETY: see the function's own contract; every block is libxml2 memory handed back to `xmlFree`.
    unsafe {
        let mut cur = (*style).keys.cast::<XsltKeyDef>();
        while !cur.is_null() {
            let keyd = cur;
            cur = (*keyd).next;
            // keys.c:88-95 — the four strings, NULL-guarded.
            for field in [
                &raw mut (*keyd).name,
                &raw mut (*keyd).nameURI,
                &raw mut (*keyd).match_,
                &raw mut (*keyd).use_,
            ] {
                let ptr = *field;
                if !ptr.is_null() {
                    xmlFree(ptr.cast::<core::ffi::c_void>());
                    *field = core::ptr::null_mut();
                }
            }
            // keys.c:96-97 — nsList (NULL here: never filled; the guard keeps a
            // future filler honest).
            if !(*keyd).nsList.is_null() {
                xmlFree((*keyd).nsList.cast::<core::ffi::c_void>());
                (*keyd).nsList = core::ptr::null_mut();
            }
            // keys.c:98-99 — memset -1 then xmlFree.
            core::ptr::write_bytes(keyd.cast::<u8>(), 0xFF, core::mem::size_of::<XsltKeyDef>());
            xmlFree(keyd.cast::<core::ffi::c_void>());
        }
        (*style).keys = core::ptr::null_mut();
    }
}

/// `xsltParseStylesheetDoc` (xslt.c:6746) — parse the HOST's document as a
/// stylesheet and hand back its mirror.
///
/// Returns NULL when the document is not a usable stylesheet (empty, or not an
/// `xsl:stylesheet`/`xsl:transform` without an `xsl:version`), and the caller
/// keeps the document in that case (xslt.c:6715-6727). On success the
/// stylesheet TAKES the document.
///
/// # Safety
///
/// `doc` is a live libxml2 document the caller owns. The caller must NOT free it
/// after a non-NULL return — `xsltFreeStylesheet` owns it from then on.
pub unsafe fn parse_stylesheet_doc(doc: *mut XmlDoc) -> *mut XsltStylesheet {
    // SAFETY: the contract above.
    unsafe { parse_into(core::ptr::null_mut(), doc) }
}

/// `xsltNewStylesheet` (xslt.c:755-830): an empty stylesheet, for [`parse_into`].
pub fn new_stylesheet() -> *mut XsltStylesheet {
    // SAFETY: a fresh block of the right size, freed by `xsltFreeStylesheet`.
    unsafe {
        let size = core::mem::size_of::<XsltStylesheet>();
        let style = xmlMalloc(size).cast::<XsltStylesheet>();
        if !style.is_null() {
            core::ptr::write_bytes(style.cast::<u8>(), 0, size);
            (*style).principal = style;
            (*style).omitXmlDeclaration = -1;
            (*style).standalone = -1;
            (*style).indent = -1;
            (*style).internalized = 1;
            (*style).dict = xmlDictCreate();
        }
        style
    }
}

/// `xsltParseStylesheetUser` (xslt.c:6593-6727): [`parse_stylesheet_doc`] into a stylesheet
/// that [`new_stylesheet`] made, or a new one for NULL. The answer is that stylesheet, or
/// NULL after a failure, when both arguments still belong to the caller.
///
/// # Safety
///
/// As [`parse_stylesheet_doc`]; `target` is NULL or live and was not filled before.
pub unsafe fn parse_into(target: *mut XsltStylesheet, doc: *mut XmlDoc) -> *mut XsltStylesheet {
    if doc.is_null() {
        return core::ptr::null_mut();
    }
    // SAFETY: the caller owns `doc` for the whole call (contract above); copy-IN
    // only READS it and `compile_at_with_diags` only touches the arena copy.
    unsafe {
        let Some(copied) = copy_in(doc) else {
            return core::ptr::null_mut();
        };
        let (mut arena, hosts, back) = copied.into_parts();
        arena.origin = doc as usize;
        // The stylesheet document's own URL is the base its `xsl:import` hrefs
        // resolve against (imports.c:135) — copy-IN carried `doc->URL`.
        let base = arena.url.clone();
        let mut diags = Vec::new();
        // The HOST document-LOADER hook ([`crate::loader`]) — `xsltSetLoaderFunc`'s
        // callback, installed ONLY on a run whose host stored one: every
        // `xsl:import`/`xsl:include` href loads through it (imports.c:163-164,
        // documents.c:449-450, both XSLT_LOAD_STYLESHEET), and the engine's file
        // road never runs. A run with no loader stored installs NO hook, so the
        // file road answers UNCHANGED — the whole-corpus blast radius is empty;
        // had a hook rode anyway, its `None` answer (no loader) would FAIL the
        // load, where the C would answer off the default loader. The capture is
        // the compile-time constant: a STYLESHEET load hands the callback
        // XSLT_PARSE_OPTIONS (imports.c:163-164), not the run's own bits.
        // The documents it hands over live until the compilation ends.
        let loads = crate::loader::host_loader_set().then(|| crate::loader::StyleLoads::new(doc));
        let doc_loader = loads.as_ref().map(crate::loader::StyleLoads::hook);
        // The EXSLT REGISTRATION hook ([`ExtRegHook`]): the engine asks it "is this
        // EXSLT name registered?" at the `func:function` top-level road (compile.rs
        // gates the definitions on it, xslt.c:6202-6205), exactly as it does at the
        // runtime function/element sites (apply.rs). The answer is the capi's own
        // registry (extreg.rs) — a module whose register function was never called
        // answers false, so its definitions stay OUT.
        let ext_reg: safexslt::runtime::ExtRegHook =
            std::sync::Arc::new(|name: &str, uri: &str| {
                crate::apply::ext_name_registered(name, uri)
            });
        let _files = crate::hostio::Installed::here();
        let _reads = crate::secprefs::StyleReads::here();
        let _errors = crate::errhook::CompileSink::here();
        let mut engine = match Stylesheet::compile_at_with_diags(
            arena,
            base.as_deref(),
            &mut diags,
            doc_loader,
            Some(ext_reg),
        ) {
            Ok(style) => {
                // The SUCCESS road: libxslt writes every diagnostic AS IT HAPPENS
                // (xsltutils.c:761-785) — warnings included — and they reach the
                // GENERIC handler at parse time, exactly like pipeline.rs's report
                // does for the CLI. compile_diag_lines orders them by the C's walk
                // position; the road appends each line's `\n` and answers the
                // default's bytes (stderr) when no handler is installed.
                crate::errhook::route_compile_lines(&compile_diag_lines(&diags));
                style
            }
            Err(e) => {
                // xslt.c:6715-6727 — the doc is DETACHED on failure, so it stays the
                // caller's (t.h:57 frees it). Nothing of ours was allocated yet.
                // The lines go through the GENERIC handler ONLY: at compile the C's
                // `xsltTransformError` has no ctxt (:766-777), so a transform
                // context's handler is never consulted. Diags first, then the
                // failing arm's payload — its lines land last (the C's top-level
                // loop carries on, xslt.c:6172-6254, and the load fails at the END).
                // ONE call per line, each gaining the `\n` the C's format strings
                // carry.
                crate::errhook::route_compile_lines(&compile_diag_lines(&diags));
                if let Some(text) = unreported_rejection(&diags, &e) {
                    crate::errhook::route_compile_lines(&[text.to_string()]);
                }
                return core::ptr::null_mut();
            }
        };
        // The real `style->warnings`: count the recorded arms that
        // increment it (xslt.c:6139/6147/1247/1433/1449/1553/1699/4959,
        // preproc.c:1933). Nested include lines count too (libxslt parses an
        // include THROUGH the parent, xslt.c:6220, so they land in the principal's
        // counter). An IMPORT's own warnings go to the IMPORTED style
        // (imports.c:171 → a fresh style), so those lines carry `imported: true`
        // (compile.rs marks the imported doc's parse range) and are SKIPPED here —
        // a principal with a warning-carrying import no longer overcounts.
        let parse_warnings = diags
            .iter()
            .filter(|d| d.severity == DiagSeverity::Warning && !d.imported)
            .count();
        // C compiles the bodies during the parse: their errors fail it (xslt.c:6715) and
        // their warnings count (preproc.c, from `xsltParseTemplateContent`).
        let bodies = check_bodies(&engine);
        crate::errhook::route_compile_lines(&bodies.lines);
        if bodies.failed {
            return core::ptr::null_mut();
        }
        engine.bodies_checked = true;
        let warnings = parse_warnings + bodies.warnings;
        let Some(style) = allocate_style(target, &engine, doc, warnings, &hosts) else {
            return core::ptr::null_mut();
        };
        // Known before any callback of a module, which may call the library.
        let engine = Arc::new(engine);
        registry().push((
            style as usize,
            Registered {
                engine: Arc::clone(&engine),
                hosts: HostNodes(hosts),
                back,
                files: HashMap::default(),
            },
        ));
        // The module road's style-side init: `xsltRegisterExtPrefix`'s
        // tail fires `styleInitFunc` per registered ext token whose URI carries a
        // module (extensions.c:583-597), and the C runs that DURING the parse. Our
        // engine compiles first and the URI set is only complete after, so the fire
        // rides here — before the registry push (the callback gets the live mirror).
        // A style with no registered module leaves `extInfos` NULL.
        crate::extdata::style_init_all(style, &engine);
        // The import tree — filled AFTER the style-side init above, matching the
        // C's order: the principal's ext tokens register at xslt.c:6488 BEFORE
        // the top-level walk (:6498) parses the imports (imports.c:171), so every
        // principal `styleInitFunc` call happens while `style->imports` is still
        // NULL, and each imported mirror's own calls fire as its subtree is built.
        fill_imports(style, &engine);
        crate::precomp::precompute_all(style, &engine);
        style
    }
}

/// `xsltParseStylesheetFile` (xslt.c:6762-6806): read a stylesheet from a FILE through the
/// document loader and compile it with [`parse_stylesheet_doc`].
///
/// A file that cannot be loaded answers NULL (xslt.c:6784-6790); a failed compilation frees
/// the document and answers NULL (xslt.c:6801-6805).
///
/// # Safety
///
/// `filename` is NULL or a NUL-terminated path the caller owns for the whole call. On a non-NULL
/// return the stylesheet TOOK the internal host document (which
/// the caller never sees); `xsltFreeStylesheet` frees it.
pub unsafe fn parse_stylesheet_file(filename: *const XmlChar) -> *mut XsltStylesheet {
    // xslt.c:6764-6766 — a NULL filename answers NULL.
    if filename.is_null() {
        return core::ptr::null_mut();
    }
    // SAFETY: `filename` is a NUL-terminated path the caller owns (contract above);
    // the arena trees are ours; the host document is ours until parse_stylesheet_doc
    // takes it, and we free it ourselves on failure.
    unsafe {
        // xslt.c:6772-6782 — the loader: read the file. A missing or unreadable file
        // answers NULL (the error text is stderr-only).
        let name = CStr::from_ptr(filename as *const c_char)
            .to_string_lossy()
            .into_owned();
        if !crate::secprefs::style_read_allowed(&name, "xsltParseStylesheetFile") {
            return core::ptr::null_mut();
        }
        // xslt.c:6786-6787: a loader of the host reads this file too. Its document
        // carries the name as its URL, the base of every include and import.
        let none = core::ptr::null_mut();
        let options = crate::context::XSLT_PARSE_OPTIONS;
        let load = crate::loader::XSLT_LOAD_START;
        let Some(host) = crate::loader::host_loader_call(&name, none, options, none, load) else {
            crate::errhook::transform_error(
                core::ptr::null_mut(),
                core::ptr::null_mut(),
                core::ptr::null_mut(),
                format!("xsltParseStylesheetFile : cannot parse {name}\n").as_bytes(),
            );
            return core::ptr::null_mut();
        };
        let style = parse_stylesheet_doc(host);
        if style.is_null() {
            // xslt.c:6801-6805 — a failed parse frees the doc and answers NULL.
            xmlFreeDoc(host);
        }
        style
    }
}

/// Allocate and fill the mirror for a compiled stylesheet (xslt.c:755-810).
///
/// `hosts` is copy-IN's forward side table — the key list borrows the
/// `xsl:key` nodes through it.
///
/// SAFETY: `doc` is the live host document being taken; the returned pointer is
/// fresh libxml2 memory of exactly `size_of::<XsltStylesheet>()`.
unsafe fn allocate_style(
    target: *mut XsltStylesheet,
    engine: &Stylesheet,
    doc: *mut XmlDoc,
    warnings: usize,
    hosts: &[*mut XmlNode],
) -> Option<*mut XsltStylesheet> {
    // SAFETY: `xmlMalloc` is libxml2's allocator, so the host's
    // `xmlFree` in `xsltFreeStylesheet` balances it (t.h:28-32's live counter).
    unsafe {
        let size = core::mem::size_of::<XsltStylesheet>();
        let style = if target.is_null() {
            xmlMalloc(size).cast::<XsltStylesheet>()
        } else {
            crate::libxml2::xmlDictFree((*target).dict);
            target
        };
        if style.is_null() {
            return None;
        }
        // xslt.c:764 — memset(ret, 0, sizeof(xsltStylesheet)); every field we do
        // not name below stays zeroed, which is libxslt's own NULL/0 default.
        core::ptr::write_bytes(style.cast::<u8>(), 0, size);
        fill_style(style, engine, doc, warnings, hosts);
        Some(style)
    }
}

/// Write the fields a parse can know (xslt.c:766-800 + :1205-1392).
///
/// SAFETY: `style` is fresh, zeroed libxml2 memory of this struct's size; `doc`
/// is the live host document being taken; `hosts` is copy-IN's forward side
/// table, borrowed by [`fill_keys`] for the `xsl:key` nodes.
unsafe fn fill_style(
    style: *mut XsltStylesheet,
    engine: &Stylesheet,
    doc: *mut XmlDoc,
    warnings: usize,
    hosts: &[*mut XmlNode],
) {
    // SAFETY: see the function's own contract above.
    unsafe {
        // The HOST's doc, never a copy — `style->doc->URL` is what
        // style_fields.c:11 prints and what `xmlNodeGetBase` resolves against.
        (*style).doc = doc;
        // xslt.c:788 — a principal stylesheet points at ITSELF.
        (*style).principal = style;
        // xslt.c:779 + :6486-6492 — a literal-result document is one.
        (*style).literal_result = i32::from(matches!(engine.kind, RootKind::LiteralResult));
        // xslt.c:6522 / :6146 — the declared version is neither 1.0 nor 1.1.
        (*style).forwards_compatible = i32::from(engine.forwards_compatible);
        // xslt.c:778 — our names are not interned into a dict, but libxslt sets
        // the flag unconditionally and style_fields.c does not read it.
        (*style).internalized = 1;
        // xslt.c:781 + :6601-6610 — the dict. libxslt creates its own dict in
        // xsltNewStylesheetInternal, then xsltParseStylesheetUser SWAPS it for the
        // doc's dict when the doc carries one (xmlDictFree the created dict, adopt
        // doc->dict, xmlDictReference). The net effect: doc->dict != NULL ->
        // style->dict = doc->dict with one extra reference, so xmlFreeDoc's
        // decrement (tree.c:1252) leaves it alive for xsltFreeStylesheet's
        // xmlDictFree (xslt.c:1078); else the created dict. The shortcut skips the
        // transient alloc+free — the end state is identical and nothing observes it.
        let doc_dict = (*doc).dict;
        if !doc_dict.is_null() {
            (*style).dict = doc_dict;
            // SAFETY: doc_dict is a live dict (non-NULL); the reference is balanced
            // by xmlFreeDoc's decrement + xmlDictFree in the free road (dict.c:626-632).
            xmlDictReference(doc_dict);
        } else {
            (*style).dict = xmlDictCreate();
        }
        // xslt.c:769 + :1461-1465 — the decimal-format chain: the DEFAULT head
        // then each named declaration appended in document order (an unnamed one
        // edits the DEFAULT in place, which the compiled list already carries).
        (*style).decimalFormat = build_decimal_format_chain(&engine.decimal_formats);
        // xslt.c:790-797 — the stylesheet's OWN xpathCtxt. The principal has no
        // parent, so libxslt creates it over NULL with the node-set cache on
        // (SetCache(1, -1, 0), exactly transform.c:645's). A NULL result (OOM only)
        // leaves the field NULL — libxslt would goto internal_err there, an
        // unreachable divergence recorded like strdup_opt's NULL-on-failure.
        let xpath = xmlXPathNewContext(core::ptr::null_mut());
        if !xpath.is_null() {
            (*style).xpathCtxt = xpath;
            // SAFETY: xpath is a live context just created; SetCache is management.
            xmlXPathContextSetCache(xpath, 1, -1, 0);
        }
        // xslt.c:1205-1392 — the seven output strings, xmlStrdup'd.
        let out = &engine.output;
        (*style).version = strdup_opt(out.version.as_deref());
        (*style).encoding = strdup_opt(out.encoding.as_deref());
        (*style).method = strdup_opt(out.method.as_deref());
        (*style).methodURI = strdup_opt(out.method_uri.as_deref());
        (*style).doctypePublic = strdup_opt(out.doctype_public.as_deref());
        (*style).doctypeSystem = strdup_opt(out.doctype_system.as_deref());
        (*style).mediaType = strdup_opt(out.media_type.as_deref());
        // xslt.c:767-770 / :1273-1303 — the three-state output flags.
        (*style).omitXmlDeclaration = tri_state(out.omit_xml_declaration);
        (*style).standalone = tri_state(out.standalone);
        (*style).indent = tri_state(out.indent);
        // xslt.c:771-772 — errors FAIL the load (xslt.c:6715-6723 reads
        // style->errors and detaches the doc), so an Ok compile carries zero.
        // The real warnings count: parse_stylesheet_doc counts the
        // recorded arms that increment it (CompileDiag::severity == Warning).
        (*style).errors = 0;
        (*style).warnings = warnings as c_int;
        // The excluded-prefix stack (`exclPrefixPush`,
        // xslt.c:150-185). Our compile resolves `exclude-result-prefixes` to
        // URIs and refuses duplicates (compile.rs `exclude_result_prefixes`,
        // xslt.c:164-168), so the array is built from `engine.exclude_ns` in
        // document order. Each URI is INTERNED through the stylesheet's dict
        // exactly as exclPrefixPush does (xslt.c:160), so the dict owns the
        // bytes and the free road releases only the ARRAY (xslt.c:1033-1034).
        // The array grows by doubling (xslt.c:169-181: 0 -> 4 -> 8 -> ...),
        // and `exclPrefix` tracks the LAST pushed value (xslt.c:183).
        fill_excl_prefixes(style, engine);
        // The parse-time hash group: `stripSpaces` +
        // `stripAll` (xslt.c:1557-1588/1690-1727), `cdataSection`
        // (xslt.c:1316-1378) and `nsHash` (xslt.c:3716-3732). Each hash is
        // created ONLY when libxslt would have created it — an empty hash
        // differs from NULL to a host reading the field — and the free road
        // releases them with `xmlHashFree(table, NULL)` (xslt.c:1027-1032).
        fill_space_rules(style, engine);
        fill_cdata_section(style, engine);
        fill_ns_hash(style, engine);
        // The key-definition list (`xsltAddKey`'s APPEND,
        // keys.c:402-411): `engine.keys` is already in libxslt's list order, and
        // the free road's `xsltFreeKeys` (xslt.c:1007) walks it back.
        fill_keys(style, engine, hosts);
        // The import tree is NOT filled here — `parse_stylesheet_doc` runs it
        // AFTER the style-side ext init, so the principal's `styleInitFunc`
        // calls all happen while `style->imports` is still NULL (the C's order:
        // xslt.c:6488 before :6498 → imports.c:171).
    }
}

/// Build the mirror's excluded-prefix stack from the compiled `exclude_ns`, replicating
/// `exclPrefixPush` (xslt.c:150-185).
///
/// SAFETY: `style` is fresh, zeroed libxml2 memory whose `dict` field `fill_style`
/// already set (a live dict or NULL on OOM); the array it writes is libxml2 memory
/// [`free_stylesheet`] releases with `xmlFree`.
unsafe fn fill_excl_prefixes(style: *mut XsltStylesheet, engine: &Stylesheet) {
    // SAFETY: see the function's own contract above.
    unsafe {
        let excl = &engine.exclude_ns;
        if excl.is_empty() {
            // xslt.c:773-775 — the empty case leaves the stack NULL/0, which the
            // zeroed struct already carries.
            return;
        }
        let mut nr: c_int = 0;
        let mut max: c_int = 0;
        let mut tab: *mut *mut XmlChar = core::ptr::null_mut();
        for uri in excl {
            // xslt.c:160 — intern the URI through the dict. A NUL cannot occur in
            // a resolved URI; CString::new's Err is unreachable, but skipped like
            // a failed lookup rather than aborting the parse.
            let Ok(cstring) = CString::new(uri.as_str()) else {
                continue;
            };
            // SAFETY: `(*style).dict` is the live dict `fill_style` set; a NULL dict
            // (OOM only) makes xmlDictLookup return NULL, which exclPrefixPush also
            // treats as -1 (skip the token). dict.h:53-56 is management, not
            // Eval/Compile.
            let value = xmlDictLookup((*style).dict, cstring.as_ptr() as *const XmlChar, -1)
                as *mut XmlChar;
            if value.is_null() {
                continue;
            }
            if nr >= max {
                // xslt.c:169-181 — grow by doubling: 0 -> 4 -> 8 -> ...
                let new_max = if max > 0 { max * 2 } else { 4 };
                // SAFETY: xmlRealloc grows the array; a NULL result is OOM, which
                // exclPrefixPush reports as -1. Every later token would hit the same
                // wall, so stopping here matches the C's per-token -1 skips.
                let tmp = xmlRealloc(
                    tab.cast::<core::ffi::c_void>(),
                    (new_max as usize) * core::mem::size_of::<*mut XmlChar>(),
                );
                if tmp.is_null() {
                    break;
                }
                tab = tmp.cast::<*mut XmlChar>();
                max = new_max;
            }
            // SAFETY: `tab` has capacity for index `nr` (max > nr after the grow).
            *tab.add(nr as usize) = value;
            (*style).exclPrefix = value;
            nr += 1;
        }
        (*style).exclPrefixTab = tab;
        (*style).exclPrefixMax = max;
        (*style).exclPrefixNr = nr;
    }
}

/// Build the mirror's `stripSpaces` hash + `stripAll` from the compiled space
/// rules, replicating `xsltParseStylesheetPreserveSpace`
/// (xslt.c:1542-1598) and `xsltParseStylesheetStripSpace` (xslt.c:1683-1737).
///
/// The hash (size 10, xslt.c:1558/1691) is created ONLY when libxslt would
/// create it — [`SpaceRules::hash_present`]: strip-space creates it BEFORE
/// reading `@elements` (xslt.c:1690-1693), preserve-space only AFTER
/// (xslt.c:1549-1557). Each entry keys (name, URI-or-NULL) — the hash COPIES
/// both (hash.c:486-541, which is why libxslt's `xmlFree(element)` after each
/// call, xslt.c:1590/1729, is safe) — and carries the `"strip"`/`"preserve"`
/// literal as its payload (xslt.c:1588/1727). Duplicates: libxslt's
/// `xmlHashAddEntry2` does NOT overwrite an existing key (hash.c:438-446), so
/// the FIRST declaration wins — the same first-wins our compiled entries'
/// lookup applies, and re-adding here is a no-op either way. `stripAll` is set
/// only when the hash exists: libxslt returns on a failed creation
/// (xslt.c:1559-1561/1692-1693) before reading any token.
///
/// SAFETY: `style` is fresh, zeroed libxml2 memory; the hash and its copied
/// keys are libxml2 memory [`free_stylesheet`] releases.
unsafe fn fill_space_rules(style: *mut XsltStylesheet, engine: &Stylesheet) {
    // SAFETY: see the function's own contract above.
    unsafe {
        let rules = &engine.space_rules;
        if !rules.hash_present {
            // xslt.c:773 — no declaration ever created the hash: it stays NULL.
            return;
        }
        // xslt.c:1558/1691 — size 10, exactly as libxslt creates it.
        let hash = xmlHashCreate(10);
        if hash.is_null() {
            // xslt.c:1559-1561/1692-1693 — OOM: libxslt returns before reading
            // any token, so `stripAll` stays 0 too.
            return;
        }
        for entry in &rules.entries {
            add_space_entry(hash, &entry.0, entry.1.as_deref(), entry.2);
        }
        (*style).stripSpaces = hash;
        // xslt.c:1578/1717 — 1 = strip-space "*", -1 = preserve-space "*",
        // 0 = neither; set only when the hash exists (above).
        (*style).stripAll = rules.strip_all as c_int;
    }
}

/// One `stripSpaces` entry: key (name, URI-or-NULL), payload the kind's
/// literal. libxslt IGNORES `xmlHashAddEntry2`'s return (xslt.c:1587/1726 — no
/// check), so a failed key copy (OOM only) is skipped like the C's
/// `if (element)` guard skips it.
///
/// SAFETY: `hash` is a live hash; `name`/`uri` live for the call — the hash
/// copies the keys (hash.c:486-541), so nothing outlives it.
unsafe fn add_space_entry(hash: *mut c_void, name: &str, uri: Option<&str>, strip: bool) {
    // SAFETY: see the function's own contract above.
    unsafe {
        // A NUL cannot occur in a compiled name/URI; the CString Err is
        // unreachable, but skipped like a failed lookup rather than aborting
        // the parse.
        let Ok(name_c) = CString::new(name) else {
            return;
        };
        let mark: *const XmlChar = if strip {
            STRIP_MARK.as_ptr()
        } else {
            PRESERVE_MARK.as_ptr()
        };
        match uri {
            Some(text) => {
                let Ok(uri_c) = CString::new(text) else {
                    return;
                };
                xmlHashAddEntry2(
                    hash,
                    name_c.as_ptr() as *const XmlChar,
                    uri_c.as_ptr() as *const XmlChar,
                    mark.cast_mut().cast::<c_void>(),
                );
            }
            None => {
                xmlHashAddEntry2(
                    hash,
                    name_c.as_ptr() as *const XmlChar,
                    core::ptr::null(),
                    mark.cast_mut().cast::<c_void>(),
                );
            }
        }
    }
}

/// Build the mirror's `cdataSection` hash from the compiled
/// `cdata-section-elements`, replicating xslt.c:1313-1386.
///
/// The hash (size 10, xslt.c:1317) exists only when some `xsl:output` carried
/// the attribute — [`OutputSettings::cdata_present`] — even when its value was
/// empty. Each entry keys (local name, URI-or-NULL) — the URI already carries
/// the bug-339570 default-namespace fallback (xslt.c:1372-1376, baked into
/// [`OutputSettings::cdata_section`]) — and the `"cdata"` literal as its
/// payload (xslt.c:1378). The hash copies the keys (hash.c:486-541) and
/// `xmlHashAddEntry2`'s return is ignored like the C's.
///
/// SAFETY: `style` is fresh, zeroed libxml2 memory; the hash and its copied
/// keys are libxml2 memory [`free_stylesheet`] releases.
unsafe fn fill_cdata_section(style: *mut XsltStylesheet, engine: &Stylesheet) {
    // SAFETY: see the function's own contract above.
    unsafe {
        if !engine.output.cdata_present {
            // xslt.c:1313-1315 — the attribute never appeared: it stays NULL.
            return;
        }
        let hash = xmlHashCreate(10);
        if hash.is_null() {
            // xslt.c:1318-1321 — OOM: libxslt frees the value and returns from
            // the WHOLE output handler; our other fields are filled
            // independently, a divergence only under OOM (like strdup_opt's
            // NULL-on-failure).
            return;
        }
        for (name, uri) in &engine.output.cdata_section {
            let Ok(name_c) = CString::new(name.as_str()) else {
                continue;
            };
            let mark = CDATA_MARK.as_ptr().cast_mut().cast::<c_void>();
            match uri.as_deref() {
                Some(text) => {
                    let Ok(uri_c) = CString::new(text) else {
                        continue;
                    };
                    xmlHashAddEntry2(
                        hash,
                        name_c.as_ptr() as *const XmlChar,
                        uri_c.as_ptr() as *const XmlChar,
                        mark,
                    );
                }
                None => {
                    xmlHashAddEntry2(
                        hash,
                        name_c.as_ptr() as *const XmlChar,
                        core::ptr::null(),
                        mark,
                    );
                }
            }
        }
        (*style).cdataSection = hash;
    }
}

/// Build the mirror's `nsHash` from the gathered namespaces,
/// replicating `xsltGatherNamespaces` (xslt.c:3692-3771, called at parse time,
/// xslt.c:6616).
///
/// The hash (size 10, xslt.c:3717) is created on the first PREFIXED declaration;
/// [`Stylesheet::namespaces`] is that same first-wins prefix→URI map (built in
/// document order, default namespace skipped), so iterating it yields exactly
/// libxslt's entries. libxslt stores the doc's own `ns->href` pointer as the
/// payload (xslt.c:3731-3732); the mirror INTERNES the same bytes through the
/// stylesheet's dict (the -c-2b-a pattern): the dict owns them, and the free
/// road's `xmlDictFree` (xslt.c:1078) runs AFTER `xmlHashFree` (:1031), so the
/// payload outlives the hash — and `xmlHashFree(table, NULL)` never touches a
/// payload anyway. The key (prefix) is copied by the hash (hash.c:486-541).
/// `xmlHashUpdateEntry`'s return is ignored (xslt.c:3731 — no check); the map's
/// prefixes are unique, so every entry is new. A prefix collision warns in
/// libxslt and keeps the FIRST URI (xslt.c:3726-3729) — which is what the map
/// already holds; recording that warning is the job.
///
/// SAFETY: `style` is fresh, zeroed libxml2 memory; the hash and its copied
/// keys are libxml2 memory [`free_stylesheet`] releases.
unsafe fn fill_ns_hash(style: *mut XsltStylesheet, engine: &Stylesheet) {
    // SAFETY: see the function's own contract above.
    unsafe {
        if engine.namespaces.is_empty() {
            // xslt.c:3716 — the hash is created inside the prefixed-declaration
            // branch: a stylesheet without one leaves it NULL.
            return;
        }
        let hash = xmlHashCreate(10);
        if hash.is_null() {
            // xslt.c:3718-3723 — OOM: libxslt records an ERROR and returns, so
            // the load would fail; unreachable in practice, like the other
            // NULL-on-failure roads.
            return;
        }
        for (prefix, href) in &engine.namespaces {
            let Ok(prefix_c) = CString::new(prefix.as_str()) else {
                continue;
            };
            let Ok(href_c) = CString::new(href.as_str()) else {
                continue;
            };
            // The -c-2b-a pattern (xslt.c:160): intern the href through the
            // dict. A NULL dict (OOM only) makes xmlDictLookup return NULL
            // (dict.c:685-686), skipping the entry like a failed key copy.
            let value = xmlDictLookup((*style).dict, href_c.as_ptr() as *const XmlChar, -1);
            if value.is_null() {
                continue;
            }
            // xslt.c:3731-3732 — key = prefix, payload = the interned href,
            // dealloc NULL (the dict owns the payload).
            xmlHashUpdateEntry(
                hash,
                prefix_c.as_ptr() as *const XmlChar,
                value.cast_mut().cast::<c_void>(),
                core::ptr::null_mut(),
            );
        }
        (*style).nsHash = hash;
    }
}

/// Build the mirror's `keys` list from the compiled `engine.keys`, replicating `xsltAddKey`'s
/// APPEND (keys.c:402-411 —
/// "keep the provided order so add the new one at the end").
///
/// [`Stylesheet::keys`] is already in libxslt's list order: the principal's own
/// `xsl:key`s in document order, with each `xsl:include`d stylesheet's keys
/// spliced in at the include's position (an include is parsed THROUGH the
/// parent style — imports.c:265 → xslt.c:6229 — so its keys land in the SAME
/// list). An IMPORT keeps its keys on its own style's list (xslt.c:6565 →
/// `xsltParseStylesheetTop` on the imported style), and the host never sees
/// those — the mirror is the principal's, exactly like libxslt's. Duplicate
/// names are allowed: libxslt appends every declaration (the FIRST table wins
/// at RUNTIME — keys.c:587-602 — which our engine's key lookup already
/// applies), so the list needs no dedup.
///
/// Per field:
/// - `name`/`nameURI`/`match`/`use` — `xmlStrdup` of the compiled strings
///   (keys.c:67-69/299-300; libxslt checks NONE of the strdup results, so a
///   failed copy stays NULL and the keydef is still appended). `match` is the
///   RAW `@match` attribute: libxslt strdups it BEFORE the '|' split
///   (keys.c:299 vs :312-355), and the split pattern never reaches the mirror.
/// - `inst` — the HOST's `xsl:key` node, BORROWED through the copy-IN side
///   table (keys.c:301; never freed — xsltFreeKeyDef frees no node). A key
///   from an `xsl:include`d file has no host node (WE parsed that file into
///   the arena), so `inst` stays NULL — nothing reads it: libxslt's runtime
///   does (keys.c:687), our engine carries its own `CompiledKey.inst`.
/// - `comp`/`usecomp` — NULL: libxslt-internal `_xmlXPathCompExpr` objects
///   (keys.c:377/388). Our engine compiles the key expressions itself at engine
///   start and never reads the mirror; no host program reads them either (an
///   internal type with no public accessor).
/// - `nsList`/`nsNr` — NULL/0: libxslt fills them with `xmlGetNsList`
///   (keys.c:302-307) for its own runtime key-table build (keys.c:692-693);
///   our engine resolves the prefixes from the arena itself. The compiled
///   structures do not expose them and nothing observes them.
///
/// SAFETY: `style` is fresh, zeroed libxml2 memory; every keydef is libxml2
/// memory [`free_keys`] hands back to `xmlFree`. `hosts` outlives the
/// call (the host doc lives until `xsltFreeStylesheet`).
unsafe fn fill_keys(style: *mut XsltStylesheet, engine: &Stylesheet, hosts: &[*mut XmlNode]) {
    // SAFETY: see the function's own contract above.
    unsafe {
        if engine.keys.is_empty() {
            // keys.c:402 — style->keys stays NULL; the zeroed struct carries it.
            return;
        }
        let mut tail: *mut XsltKeyDef = core::ptr::null_mut();
        for def in &engine.keys {
            // xsltNewKeyDef (keys.c:56-72): xmlMalloc + zero, then the strings.
            let size = core::mem::size_of::<XsltKeyDef>();
            let raw = xmlMalloc(size);
            if raw.is_null() {
                // OOM: xsltNewKeyDef reports via xsltTransformError and returns
                // NULL, xsltAddKey returns -1 and the key is NOT appended
                // (keys.c:296-298). Every later key hits the same wall, so
                // skipping matches the C's per-key walk.
                continue;
            }
            let keyd = raw.cast::<XsltKeyDef>();
            core::ptr::write_bytes(raw.cast::<u8>(), 0, size);
            (*keyd).name = strdup_opt(Some(def.name.as_str()));
            (*keyd).nameURI = strdup_opt(def.name_uri.as_deref());
            (*keyd).match_ = strdup_opt(Some(def.match_pattern.as_str()));
            (*keyd).use_ = strdup_opt(Some(def.use_expr.as_str()));
            // keys.c:301 — inst is BORROWED from the host's doc; the side table
            // maps the arena NodeId back. An included key's node is out
            // of the table's range — no host node exists for it.
            (*keyd).inst = hosts
                .get(def.inst.node as usize)
                .copied()
                .unwrap_or(core::ptr::null_mut());
            // comp/usecomp (keys.c:377/388) and nsList/nsNr (keys.c:302-307)
            // stay NULL/0 — the zeroed block carries them (decision above).
            // keys.c:402-411 — APPEND: the first key takes style->keys, the rest
            // chain through `next`.
            if tail.is_null() {
                (*style).keys = keyd.cast::<c_void>();
            } else {
                (*tail).next = keyd;
            }
            tail = keyd;
        }
    }
}

/// `xsltNextImport` (imports.c:290-310) — the next stylesheet in import
/// precedence: the current style's FIRST import, then its `next` sibling, then
/// the parent's next sibling (up the chain); NULL when there is none. The
/// `XSLT_GET_IMPORT_PTR`/`XSLT_GET_IMPORT_INT` macros (imports.h:27/40) call it
/// at every step of their walk — style_fields.c reads every output setting
/// through it — and libxslt's own save road walks the same way
/// (xsltutils.c:1588-1590/1660-1661).
///
/// # Safety
///
/// `cur` is NULL or a live stylesheet mirror — the principal [`parse_stylesheet_doc`]
/// handed back, or one of the [`fill_imports`] tree's imported mirrors.
pub unsafe fn next_import(mut cur: *mut XsltStylesheet) -> *mut XsltStylesheet {
    // imports.c:291-292 — a NULL current answers NULL.
    if cur.is_null() {
        return core::ptr::null_mut();
    }
    // SAFETY: covered by the contract above; every field read is owned by a
    // live mirror the caller keeps for the whole call.
    unsafe {
        // imports.c:293-294 — the first import.
        if !(*cur).imports.is_null() {
            return (*cur).imports;
        }
        // imports.c:295-296 — the next sibling.
        if !(*cur).next.is_null() {
            return (*cur).next;
        }
        // imports.c:297-303 — up the chain: the parent's next sibling, level
        // by level; the loop ends at the root (NULL parent) answering NULL.
        loop {
            cur = (*cur).parent;
            if cur.is_null() {
                break;
            }
            if !(*cur).next.is_null() {
                return (*cur).next;
            }
        }
        cur
    }
}

/// `xmlStrEqual` (xmlstring.c:162-175) — two NULLs are equal, one NULL is not,
/// otherwise compare bytes. Both arguments are NUL-terminated here (the C's own
/// `do { if (*str1++ != *str2) return 0; } while (*str2++)` loop).
unsafe fn str_equal(a: *const XmlChar, b: *const XmlChar) -> bool {
    if a == b {
        return true;
    }
    if a.is_null() || b.is_null() {
        return false;
    }
    // SAFETY: both are non-NULL NUL-terminated strings the caller owns for the
    // whole call; `from_ptr` only borrows them.
    unsafe { CStr::from_ptr(a.cast::<c_char>()) == CStr::from_ptr(b.cast::<c_char>()) }
}

/// `xsltDecimalFormatGetByName` (xslt.c:358-376) — find an UNPREFIXED named
/// format by its LOCAL name. A NULL `name` answers the style's OWN default (the
/// chain head, xslt.c:362-363); otherwise walk the import chain ([`next_import`]
/// precedence) and take the FIRST block whose `nsUri` is NULL and whose `name`
/// matches (xslt.c:365-372 — the walk starts at `->next`, so the DEFAULT never
/// matches). A NULL `style` answers NULL where the C's name==NULL arm would
/// dereference it (safe divergence, like the other NULL guards).
///
/// # Safety
///
/// `style` is NULL or a live mirror; `name` is NULL or a NUL-terminated string
/// the caller owns for the whole call.
pub unsafe fn decimal_format_get_by_name(
    style: *mut XsltStylesheet,
    name: *mut XmlChar,
) -> *mut XsltDecimalFormat {
    if style.is_null() {
        return core::ptr::null_mut();
    }
    // SAFETY: `style` is live per the contract above; every field read is owned
    // by it or by a mirror [`next_import`] reaches.
    unsafe {
        if name.is_null() {
            return (*style).decimalFormat;
        }
        let mut cur = style;
        while !cur.is_null() {
            let mut iter = (*cur).decimalFormat;
            // xslt.c:366 — the walk starts at `->next`, skipping the DEFAULT.
            if !iter.is_null() {
                iter = (*iter).next;
            }
            while !iter.is_null() {
                // xslt.c:368 — an UNPREFIXED name only (`nsUri == NULL`).
                if (*iter).nsUri.is_null() && str_equal(name, (*iter).name) {
                    return iter;
                }
                iter = (*iter).next;
            }
            cur = next_import(cur);
        }
        core::ptr::null_mut()
    }
}

/// `xsltDecimalFormatGetByQName` (xslt.c:388-408) — find a named format by
/// (namespace URI, local name), the lookup `format-number()`'s THIRD argument
/// rides (functions.c:663). A NULL `name` answers the style's OWN default
/// (xslt.c:392-393); otherwise walk the import chain and take the FIRST block
/// whose `nsUri` AND `name` both match (xslt.c:395-402 — the walk starts at
/// `->next`). `xmlStrEqual(NULL, NULL)` is true, so a NULL `nsUri` matches an
/// unprefixed format. A NULL `style` answers NULL (safe divergence).
///
/// # Safety
///
/// `style` is NULL or a live mirror; `nsUri`/`name` are NULL or NUL-terminated
/// strings the caller owns for the whole call.
pub unsafe fn decimal_format_get_by_qname(
    style: *mut XsltStylesheet,
    ns_uri: *const XmlChar,
    name: *const XmlChar,
) -> *mut XsltDecimalFormat {
    if style.is_null() {
        return core::ptr::null_mut();
    }
    // SAFETY: `style` is live per the contract above; every field read is owned
    // by it or by a mirror [`next_import`] reaches.
    unsafe {
        if name.is_null() {
            return (*style).decimalFormat;
        }
        let mut cur = style;
        while !cur.is_null() {
            let mut iter = (*cur).decimalFormat;
            // xslt.c:396 — the walk starts at `->next`, skipping the DEFAULT.
            if !iter.is_null() {
                iter = (*iter).next;
            }
            while !iter.is_null() {
                if str_equal(ns_uri, (*iter).nsUri) && str_equal(name, (*iter).name) {
                    return iter;
                }
                iter = (*iter).next;
            }
            cur = next_import(cur);
        }
        core::ptr::null_mut()
    }
}

/// Build the mirror's import tree — `style->imports`/`parent`/`next`
/// (xsltInternals.h:1478-1482, "The stylesheet import relation is kept as a
/// tree"), the shape the `XSLT_GET_IMPORT_*` macros walk (imports.h:27/40) and
/// libxslt's save road reads (xsltutils.c:1588-1590).
///
/// libxslt PREPENDS every import (imports.c:173-174: `res->next = style->imports;
/// style->imports = res;`), so `style->imports` is the LAST import in document
/// order and `next` chains back to the earlier ones. [`Stylesheet::imports`]
/// keeps DOCUMENT order (compile.rs:1115-1123), so iterating it forward and
/// prepending reproduces the tree exactly — the same order
/// [`Stylesheet::import_chain`] reverses into precedence. An import's OWN
/// imports attach to the imported style, not the principal (imports.c:171 parses
/// the child through `xsltParseStylesheetTop` on IT), so the recursion descends
/// into each child.
///
/// Every child mirror carries the fields a host can observe through the tree:
/// the seven output strings + the three-state flags from the child's OWN
/// compiled output (xslt.c:1205-1392 — libxslt parses the imported file's
/// `xsl:output` into the child style), `principal` (xslt.c:799), `internalized`
/// (:777), `literal_result`/`forwards_compatible` (:6416/6521, :6146/6522), the
/// default decimal-format chain (:769), a dict (:781 — the created branch, since
/// our imported mirror carries no doc), the parse-time hash group + excluded
/// prefixes (the -c-2b fillers, reused per child) and the ext-module container
/// ([`crate::extdata::style_init_all`] — the imported style's OWN parse fires
/// its `styleInitFunc` per registered ext token, extensions.c:583-597, before
/// ITS top-level walk, so the calls happen while `imp->imports` is still NULL).
///
/// NOT filled — each unobserved through the tree (no host reads them; not ported): `doc` (libxslt
/// keeps the loaded file's libxml2 doc — building
/// one needs a copy-OUT of the child arena for a field nothing reads), `keys`
/// (their `inst` nodes live in the CHILD's arena, outside the copy-IN side
/// table), `errors`/`warnings` (a successful load means zero errors on both
/// sides — xslt.c:6715-6723 fails the import on a nonzero count — and the
/// warnings are counted too often), `templates`/`templatesHash` (NULL everywhere),
/// `variables`, `docList`/`includes`, `attVTs`, `nsAliases`,
/// `attributeSets`, `preComps`, `defaultAlias`, `_private`. `xpathCtxt` stays
/// NULL FAITHFULLY: xslt.c:785-797 creates one ONLY for the principal.
///
/// SAFETY: `style` is fresh, zeroed libxml2 memory whose `principal`/`dict`
/// fields `fill_style` already set; every child mirror is libxml2 memory
/// [`free_stylesheet`] hands back (xslt.c:1051-1052).
unsafe fn fill_imports(style: *mut XsltStylesheet, engine: &Stylesheet) {
    // SAFETY: see the function's own contract above.
    unsafe {
        for child in &engine.imports {
            let imp = allocate_import(style, child);
            if imp.is_null() {
                // OOM: xsltNewStylesheetInternal answers NULL, the import is NOT
                // attached and style->errors++ (imports.c:171-181) — the load
                // would fail. Unreachable in practice, like the other
                // NULL-on-failure roads; the remaining children are skipped.
                continue;
            }
            // imports.c:173-174 — PREPEND: the new import's `next` is the old
            // head, and the head becomes the new import. (`parent` is set by
            // allocate_import, next to `principal`.)
            (*imp).next = (*style).imports;
            (*style).imports = imp;
            // extensions.c:583-597 — the imported style's OWN parse fires its
            // `styleInitFunc` per registered ext token (xslt.c:6488 runs on the
            // imported style BEFORE its top-level walk, so the calls happen while
            // `imp->imports` is still NULL — the recursion below builds the
            // nested tree afterwards, exactly like imports.c:171).
            crate::extdata::style_init_all(imp, child);
            // The child's own imports attach to the CHILD (imports.c:171 —
            // xsltParseStylesheetTop runs on the imported style).
            fill_imports(imp, child);
            crate::precomp::precompute_all(imp, child);
        }
    }
}

/// Allocate + fill one imported-style mirror: `xsltNewStylesheetInternal`
/// (xslt.c:755-810) with the parent set, then the child's OWN `xsl:output`
/// settings the way `xsltParseStylesheetUser` + `xsltParseStylesheetOutput`
/// leave them on the imported style (xslt.c:1205-1392).
///
/// # Safety
///
/// `parent` is a live mirror being filled; the result is fresh libxml2 memory
/// of exactly `size_of::<XsltStylesheet>()`, and [`free_stylesheet`] releases
/// every block (strings, dict, decimal-format chain, hashes, the struct).
unsafe fn allocate_import(parent: *mut XsltStylesheet, child: &Stylesheet) -> *mut XsltStylesheet {
    // SAFETY: `xmlMalloc` is libxml2's allocator, so the host's
    // `xmlFree` in the free road balances it (t.h:28-32's live counter).
    unsafe {
        let size = core::mem::size_of::<XsltStylesheet>();
        let raw = xmlMalloc(size);
        if raw.is_null() {
            return core::ptr::null_mut();
        }
        let imp = raw.cast::<XsltStylesheet>();
        core::ptr::write_bytes(raw.cast::<u8>(), 0, size);
        // xslt.c:766 — the parent link; xslt.c:799 — the principal.
        (*imp).parent = parent;
        (*imp).principal = (*parent).principal;
        // xslt.c:767-770 — the three-state defaults before the child's own
        // xsl:output is read (tri_state(None) keeps them -1 below).
        (*imp).omitXmlDeclaration = -1;
        (*imp).standalone = -1;
        (*imp).indent = -1;
        // xslt.c:771-772 — a successful load carries zero errors on the child
        // (xslt.c:6715-6723 fails the import on a nonzero count); the warnings
        // count is the business.
        (*imp).errors = 0;
        (*imp).warnings = 0;
        // xslt.c:777 — set unconditionally.
        (*imp).internalized = 1;
        // xslt.c:6416/6521 + :6146/6522 — the child's own kind/version.
        (*imp).literal_result = i32::from(matches!(child.kind, RootKind::LiteralResult));
        (*imp).forwards_compatible = i32::from(child.forwards_compatible);
        // xslt.c:781 — the created dict (the doc-swap branch needs a doc; our
        // imported mirror carries none — see fill_imports' NOT-filled list).
        (*imp).dict = xmlDictCreate();
        // xslt.c:769 + :1461-1465 — the child's OWN decimal-format chain
        // (DEFAULT + its named declarations), unconditionally.
        (*imp).decimalFormat = build_decimal_format_chain(&child.decimal_formats);
        // xslt.c:1205-1392 — the seven output strings + the three-state flags,
        // from the CHILD's OWN compiled output (each style keeps its own; the
        // cascade is the XSLT_GET_IMPORT walk's job, not a merge here).
        let out = &child.output;
        (*imp).version = strdup_opt(out.version.as_deref());
        (*imp).encoding = strdup_opt(out.encoding.as_deref());
        (*imp).method = strdup_opt(out.method.as_deref());
        (*imp).methodURI = strdup_opt(out.method_uri.as_deref());
        (*imp).doctypePublic = strdup_opt(out.doctype_public.as_deref());
        (*imp).doctypeSystem = strdup_opt(out.doctype_system.as_deref());
        (*imp).mediaType = strdup_opt(out.media_type.as_deref());
        (*imp).omitXmlDeclaration = tri_state(out.omit_xml_declaration);
        (*imp).standalone = tri_state(out.standalone);
        (*imp).indent = tri_state(out.indent);
        // The parse-time group the child's own declarations fill — the -c-2b
        // fillers, reused per child (each reads the CHILD's compiled data and
        // interns through the CHILD's dict, set above).
        fill_excl_prefixes(imp, child);
        fill_space_rules(imp, child);
        fill_cdata_section(imp, child);
        fill_ns_hash(imp, child);
        imp
    }
}

/// `xsltFreeStylesheet` (xslt.c:975-1085) — the non-REFACTORED road, in the C's
/// own order: our data first, then the strings, then the doc, then the dict,
/// then the struct itself.
///
/// # Safety
///
/// `style` is NULL or a live mirror: one [`parse_stylesheet_doc`] handed back
/// and not yet freed, or one of the [`fill_imports`] tree's imported mirrors —
/// a host may hand those back too (libxslt frees an imported style exactly the
/// same way, xslt.c:892-905). Calling this twice on the same pointer is the
/// host's bug, as in C.
pub unsafe fn free_stylesheet(style: *mut XsltStylesheet) {
    if style.is_null() {
        return;
    }
    // libxml2's xmlFreeDoc does not follow anything we attached, so OUR
    // data goes first — the engine, the side table and the doc reference.
    let files = unregister(style as usize);
    // SAFETY: `style` is live libxml2 memory we allocated (contract above); the
    // registry entry is already gone, so nothing below can resurrect it.
    unsafe {
        // xslt.c:1007 — the key-definition list, freed FIRST. xsltFreeExts
        // (:1008, nsDefs) and xsltFreeTemplateHashes (:1009, templatesHash) are
        // permanent no-ops: both fields are NULL forever (the extension
        // road / libxslt-internal compiled patterns), so neither needs code here.
        free_keys(style);
        crate::precomp::free_forms(style);
        // xslt.c:1019, after the forms that point into them.
        for file in files {
            crate::libxml2::xmlFreeDoc(file);
        }
        // What the host loaded or added itself.
        crate::documents::free_style_documents(style);
        // xslt.c:1010 — the decimal-format chain, freed before the strings.
        free_decimal_format_list(style);
        // xslt.c:1023 — xsltShutdownExts: fire each module's `styleShutdownFunc`
        // with its stored userData, then release the container. The C
        // runs it here — after the template/attribute-set/preComp frees (all no-ops
        // for us) and BEFORE the three parse-time hashes below. A style whose
        // `extInfos` is NULL (no registered module — the shape) is a no-op.
        crate::extdata::style_shutdown_all(style);
        // xslt.c:1027-1032 — the three parse-time hashes, in the C's order.
        // `xmlHashFree(table, NULL)` frees only the COPIED keys (hash.c:235-244):
        // the payloads are the "strip"/"preserve"/"cdata" literals (statics,
        // never freed) or dict-interned hrefs the dict still owns (`xmlDictFree`
        // runs later, xslt.c:1078). Resetting to NULL keeps a double free from
        // reaching the table. The fields between them that libxslt frees
        // (templates, attributeSets, nsAliases, preComps, style documents,
        // extInfos, variables — xslt.c:1011-1026) are all NULL, so their
        // free roads are no-ops. `preComps` is NULL FOREVER (libxslt-
        // internal, our engine never populates it). `extInfos` is filled by
        // `crate::extdata::style_shutdown_all` above and released
        // there, so the extInfos free (xslt.c:1175) needs no code here. The
        // `templates` list and the rest are unobserved (no host reads them) and
        // stay NULL.
        for field in [
            &raw mut (*style).cdataSection,
            &raw mut (*style).stripSpaces,
            &raw mut (*style).nsHash,
        ] {
            let hash = *field;
            if !hash.is_null() {
                xmlHashFree(hash, core::ptr::null_mut());
                *field = core::ptr::null_mut();
            }
        }
        // xslt.c:1033-1034 — the excluded-prefix ARRAY. The entries are
        // dict-interned (owned by the dict), so only the array is
        // released here; resetting it to NULL keeps a double free from reaching it.
        if !(*style).exclPrefixTab.is_null() {
            xmlFree((*style).exclPrefixTab.cast::<core::ffi::c_void>());
            (*style).exclPrefixTab = core::ptr::null_mut();
        }
        // xslt.c:1035-1048 — the strings. Only the seven a parse fills exist;
        // the rest stay NULL until later -c-2 parts.
        for field in [
            &raw mut (*style).method,
            &raw mut (*style).methodURI,
            &raw mut (*style).version,
            &raw mut (*style).encoding,
            &raw mut (*style).doctypePublic,
            &raw mut (*style).doctypeSystem,
            &raw mut (*style).mediaType,
        ] {
            let ptr = *field;
            if !ptr.is_null() {
                xmlFree(ptr.cast::<core::ffi::c_void>());
                *field = core::ptr::null_mut();
            }
        }
        // xslt.c:1049-1050 — attVTs stays NULL forever (our engine compiles AVTs
        // itself; no host reads the mirror's field), so xsltFreeAVTList is a
        // no-op. xslt.c:1051-1052 — the IMPORT TREE: xsltFreeStylesheetList
        // (xslt.c:892-905) walks the chain and frees each imported style through
        // the FULL xsltFreeStylesheet road — its own subtree recurses through
        // the same call, exactly like the C's xsltFreeStylesheet →
        // xsltFreeStylesheetList. The `next` is taken BEFORE the free, as the C
        // does; a host that freed an imported mirror itself would leave a dangling
        // pointer here exactly as in libxslt.
        let mut iter = (*style).imports;
        while !iter.is_null() {
            let next = (*iter).next;
            // SAFETY: every node is a mirror allocate_import built (or a host
            // pointer handed to xsltFreeStylesheet itself); free_stylesheet
            // releases the strings, dict, decimal-format chain, hashes and the
            // struct, every one NULL-guarded.
            free_stylesheet(iter);
            iter = next;
        }
        (*style).imports = core::ptr::null_mut();
        // xslt.c:1070-1072 — "Better to free the main document of this
        // stylesheet level at the end - so here."
        if !(*style).doc.is_null() {
            xmlFreeDoc((*style).doc);
            (*style).doc = core::ptr::null_mut();
        }
        // xslt.c:1078 — xmlDictFree(NULL) is a no-op (dict.c:784-785). With the
        // doc-dict swap this is doc->dict: xmlFreeDoc above decremented it (tree.c:
        // 1252), so this frees it at zero exactly once (dict.c:786-792).
        xmlDictFree((*style).dict);
        (*style).dict = core::ptr::null_mut();
        // xslt.c:1080-1081 — the stylesheet's xpathCtxt, NULL-guarded (a parse
        // that hit OOM left it NULL).
        if !(*style).xpathCtxt.is_null() {
            xmlXPathFreeContext((*style).xpathCtxt);
            (*style).xpathCtxt = core::ptr::null_mut();
        }
        // xslt.c:1083-1084 — memset(style, -1, sizeof(...)) then xmlFree. The
        // struct must not be read again after this point.
        let size = core::mem::size_of::<XsltStylesheet>();
        core::ptr::write_bytes(style.cast::<u8>(), 0xFF, size);
        xmlFree(style.cast::<core::ffi::c_void>());
    }
}

#[cfg(test)]
mod tests;
