//! XML catalogs: reading and resolving (catalog.c).

use super::*;
use crate::Error;
use std::cell::Cell;

// ---------------------------------------------------------------------------
// The XML catalog parse at resolve time.
// ---------------------------------------------------------------------------

/// catalog.h:37-38 — XML_CATALOGS_NAMESPACE.
pub(super) const CATALOGS_NAMESPACE: &str = "urn:oasis:names:tc:entity:xmlns:xml:catalog";

/// catalog.c:1096-1119 — `xmlGetXMLCatalogEntryType`: the name→type map. Its
/// only C caller is `xmlAddXMLCatalog` (:1508, reached through the exported
/// `xmlACatalogAdd`), which xsltproc never calls.
pub fn get_xml_catalog_entry_type(name: &str) -> CatalogEntryType {
    match name {
        "system" => CatalogEntryType::System,
        "public" => CatalogEntryType::Public,
        "rewriteSystem" => CatalogEntryType::RewriteSystem,
        "delegatePublic" => CatalogEntryType::DelegatePublic,
        "delegateSystem" => CatalogEntryType::DelegateSystem,
        "uri" => CatalogEntryType::Uri,
        "rewriteURI" => CatalogEntryType::RewriteUri,
        "delegateURI" => CatalogEntryType::DelegateUri,
        "nextCatalog" => CatalogEntryType::NextCatalog,
        "catalog" => CatalogEntryType::Catalog,
        _ => CatalogEntryType::None,
    }
}

/// catalog.c:885-938 — `xmlParseCatalogFile`: parse a file into a tree,
/// BYPASSING all catalog lookups — our parser never consults one, so the
/// bypass is automatic. The C context carries NO options (:920-926 —
/// valid/validate/loadsubset/pedantic 0, dictNames 1), which maps to our
/// [`ParseOptions`] with dtdload/dtdattr off; noent/nocdata are always
/// effectively on in our parser (parser.rs's ParseOptions doc) and a catalog
/// file's entities and CDATA are ignored by the entry parsers either way.
///
/// An unreadable file answers None silently (:898-902 — the input-buffer open
/// failing is the whole road), and a document that is not well-formed is
/// freed and answered None (:928-934). The document URL lands as
/// `xmlPathToURI(xmlCanonicPath(filename))` (inputStream->filename :911 →
/// SAX2.c:1007-1012) — what [`parse_at`] reproduces from the base it is
/// handed and what [`Document::node_base`] falls back to for every
/// relative `uri` the entry parsers build.
pub(super) fn parse_catalog_file(filename: &str) -> Option<Document> {
    let bytes = std::fs::read(filename).ok()?;
    let opts = ParseOptions {
        noent: true,
        dtdload: false,
        dtdattr: false,
        nocdata: true,
        nonet: false,
        // A catalog is read by libxml2's own catalog loader with its
        // own options — neither CLI bit is in that set.
        huge: false,
        nodict: false,
        // No other file is read, and nothing in an entity counts. The search holds the lock of the
        // catalogs here, so a file that has to be looked up would wait forever.
        alone: true,
    };
    match parse_at(&bytes, Some(filename), opts) {
        Ok(doc) => Some(doc),
        Err(error) => {
            if let Error::XmlBlock(_, block) = &error {
                crate::pipeline::report(block);
            }
            None
        }
    }
}

/// `xmlGetProp` (tree.c:6855-6862) for the attributes this road asks for: the
/// value, "" when the attribute carries no content (tree.c:6758 — "we return
/// at least the empty string"), None when it is ABSENT. The parser stores
/// attribute LOCAL names (SAX2.c:2017-2020 with dictNames=1, which
/// `xmlParseCatalogFile` sets), so [`Document::attribute`]'s name match is
/// the same lookup — a prefixed attribute with a DEFINED prefix still matches
/// its local name, and an UNDEFINED one keeps the qualified name and misses,
/// exactly like the C. The DTD-default branch (tree.c:6794-6812) is NOT
/// ported: it needs a catalog file with a DOCTYPE + ATTLIST defaults, filed
pub(super) fn get_prop(doc: &Document, elem: NodeId, name: &str) -> Option<String> {
    doc.attribute(elem, name)
        .map(|a| doc.get(a).value.clone().unwrap_or_default())
        .or_else(|| doc.dtd_attr_default(&doc.get(elem).name, name))
}

/// `xmlDocGetRootElement` (tree.c:3546): the document's first ELEMENT child —
/// a PI or comment before the root is skipped. A well-formed parse always has
/// one, but the C's NULL arm falls into the NOT_CATALOG road and so does ours.
pub(super) fn root_element(doc: &Document) -> Option<NodeId> {
    doc.children(doc.root())
        .iter()
        .copied()
        .find(|&c| doc.get(c).kind == NodeKind::Element)
}

/// The `URL = xmlBuildURI(uriValue, base)` of one_node (:1171) — the 2.11.9
/// `xmlBuildURI` (uri.c:1903) with its two NULL roads:
/// * an EMPTY reference parses to `ref == NULL` with ret 0 (:1921-1928), so
///   the BASE itself comes back with its fragment dropped (:1952-1961 —
///   `xmlSaveUri` of the parsed base; the base always parses here,
///   and a fragment-free base re-serialises to itself, D5). With NO base the
///   C answers NULL (:1939-1940) — unreachable in a catalog parse, where the
///   document URL is always set, but kept.
/// * a NON-EMPTY reference that does not parse as a URI reference fails
///   (:1925-1931 — `xmlParseURIReference`, the same production
///   [`uri_reference_is_valid`] ports) → NULL → the caller's
///   XML_CATALOG_ENTRY_BROKEN road skips the entry (:1182-1185).
///
/// A reference WITH a scheme is returned verbatim (:1932-1938), everything
/// else merges against the base — [`build_uri`], the tested port of both.
pub(super) fn build_catalog_url(uri_value: &str, base: Option<&str>) -> Option<String> {
    build_uri(uri_value, base)
}

/// catalog.c:1137-1195 — `xmlParseXMLCatalogOneNode`. Builds one entry from a
/// catalog node: both attributes must be present (:1148-1168 — a missing one
/// answers NULL and the caller SKIPS the node; its XML_CATALOG_MISSING_ATTR
/// row is stderr-only and the difftest does not compare stderr), then
/// `URL = xmlBuildURI(uriValue, base)` (:1170-1171) decides between the entry
/// and the XML_CATALOG_ENTRY_BROKEN skip (:1182-1185). `name_attr` is None
/// for nextCatalog (:1271), whose entry carries a NULL name. The rows
/// "Found %s" (:1173-1180) need a debug level of 2, which `XML_DEBUG_CATALOG` doesn't give.
pub(super) fn parse_xml_catalog_one_node(
    doc: &Document,
    cur: NodeId,
    entry_type: CatalogEntryType,
    name_attr: Option<&str>,
    uri_attr: &str,
    prefer: CatalogPrefer,
) -> Option<CatalogEntry> {
    let label = &doc.get(cur).name;
    let wanted = |attr: &str| {
        let value = get_prop(doc, cur, attr);
        if value.is_none() {
            catalog_error(Some((doc, cur)), &format!("{label} entry lacks '{attr}'"));
        }
        value
    };
    let name_value = name_attr.map(wanted);
    let uri_value = wanted(uri_attr);
    // Both complaints come before the entry is given up (:1148-1168).
    let name_value = match name_value {
        Some(None) => return None,
        Some(value) => value,
        None => None,
    };
    let uri_value = uri_value?;
    // :1170-1171 — xmlNodeGetBase + xmlBuildURI; the broken road (:1182-1185)
    // answers None, which the caller drops.
    let base = doc.node_base(cur);
    let Some(url) = build_catalog_url(&uri_value, base.as_deref()) else {
        let broken = format!("{label} entry '{uri_attr}' broken ?: {uri_value}");
        catalog_error(Some((doc, cur)), &broken);
        return None;
    };
    // :1181 — value is the RAW attribute, url the BUILT one (the :296-297
    // fallback only fires when url is NULL, which cannot happen here).
    Some(new_catalog_entry(
        entry_type,
        name_value,
        Some(uri_value),
        Some(url),
        prefer,
    ))
}

/// A `prefer` that is neither `system` nor `public` (:1228, :1375).
fn wrong_prefer(doc: &Document, node: NodeId, value: &str) {
    let message = format!("Invalid value for prefer: '{value}'");
    catalog_error(Some((doc, node)), &message);
}

/// How many searches for a URI may be inside each other. The C has no limit here: a catalog that
/// delegates to itself overflows its stack.
const MAX_URI_SEARCHES: u32 = 500;

thread_local! {
    static URI_SEARCHES: Cell<u32> = const { Cell::new(0) };
}

/// Counts a search for a URI until it is dropped.
struct UriSearch;

impl UriSearch {
    fn enter() -> Option<UriSearch> {
        let depth = URI_SEARCHES.get();
        (depth < MAX_URI_SEARCHES).then(|| {
            URI_SEARCHES.set(depth + 1);
            UriSearch
        })
    }
}

impl Drop for UriSearch {
    fn drop(&mut self) {
        URI_SEARCHES.set(URI_SEARCHES.get() - 1);
    }
}

/// A search has come back to a catalog that it is in too often (:1631, :1868).
fn recursion(head: &CatalogEntry) {
    let name = head.name.as_deref().unwrap_or("(null)");
    catalog_error(None, &format!("Detected recursion in catalog {name}"));
}

/// catalog.c:1209-1298 — `xmlParseXMLCatalogNode`. The ten-element dispatch
/// (:1217-1273); `group` is the odd one: its `prefer` attribute updates the
/// CURRENT preference for its subtree (:1219-1234 — an INVALID value raises
/// the stderr-only XML_CATALOG_PREFER_VALUE row and leaves it unchanged, but
/// the group entry still takes the incoming prefer because `pref = prefer`
/// runs whenever the attribute is PRESENT), its `id` is the entry NAME and its
/// `xml:base` the VALUE (:1235-1237 — url falls back to it, RAW, unbuilt),
/// and its members are parsed with the SAME parent, so they are appended
/// AFTER the group entry (:1274-1294 — the C's `cgroup` tagging exists only
/// for the dump road nothing calls, so it is dropped).
pub(super) fn parse_xml_catalog_node(
    doc: &Document,
    cur: NodeId,
    prefer: CatalogPrefer,
    parent: &mut Vec<CatalogEntry>,
) {
    // The C's `cur == NULL` guard (:1215-1216) is dead: the list walker only
    // hands it real nodes.
    let elem_name: &str = &doc.get(cur).name;
    let mut prefer = prefer;
    if elem_name == "group" {
        let mut pref = CatalogPrefer::None;
        if let Some(prop) = get_prop(doc, cur, "prefer") {
            if prop == "system" {
                prefer = CatalogPrefer::System;
            } else if prop == "public" {
                prefer = CatalogPrefer::Public;
            } else {
                wrong_prefer(doc, cur, &prop);
            }
            pref = prefer;
        }
        let id = get_prop(doc, cur, "id");
        let base = doc.xml_base(cur);
        let entry = new_catalog_entry(CatalogEntryType::Group, id, base.clone(), None, pref);
        // :1274-1287 — appended to the parent BEFORE the recursion, so the
        // members land after it.
        parent.push(entry);
        // :1288-1294 — recurse with the UPDATED prefer; the members keep the
        // same parent.
        parse_xml_catalog_node_list(doc, cur, prefer, parent);
        return;
    }
    let (entry_type, name_attr, uri_attr) = match elem_name {
        "public" => (CatalogEntryType::Public, Some("publicId"), "uri"),
        "system" => (CatalogEntryType::System, Some("systemId"), "uri"),
        "rewriteSystem" => (
            CatalogEntryType::RewriteSystem,
            Some("systemIdStartString"),
            "rewritePrefix",
        ),
        "delegatePublic" => (
            CatalogEntryType::DelegatePublic,
            Some("publicIdStartString"),
            "catalog",
        ),
        "delegateSystem" => (
            CatalogEntryType::DelegateSystem,
            Some("systemIdStartString"),
            "catalog",
        ),
        "uri" => (CatalogEntryType::Uri, Some("name"), "uri"),
        "rewriteURI" => (
            CatalogEntryType::RewriteUri,
            Some("uriStartString"),
            "rewritePrefix",
        ),
        "delegateURI" => (
            CatalogEntryType::DelegateUri,
            Some("uriStartString"),
            "catalog",
        ),
        "nextCatalog" => (CatalogEntryType::NextCatalog, None, "catalog"),
        // :1273 — anything else in the catalog namespace builds NO entry.
        _ => return,
    };
    if let Some(entry) =
        parse_xml_catalog_one_node(doc, cur, entry_type, name_attr, uri_attr, prefer)
    {
        parent.push(entry);
    }
}

/// catalog.c:1312-1322 — `xmlParseXMLCatalogNodeList`: walk the sibling chain,
/// parsing only the nodes bound to the OASIS catalog namespace (:1315-1316 —
/// an UNBOUND or differently-bound element is skipped; text/comment/PI nodes
/// carry no namespace binding either). The children slice IS the `next` chain.
pub(super) fn parse_xml_catalog_node_list(
    doc: &Document,
    parent: NodeId,
    prefer: CatalogPrefer,
    entries: &mut Vec<CatalogEntry>,
) {
    for &cur in doc.children(parent) {
        if doc.namespace_uri(cur) == Some(CATALOGS_NAMESPACE) {
            parse_xml_catalog_node(doc, cur, prefer, entries);
        }
    }
}

/// catalog.c:1335-1392 — `xmlParseXMLCatalogFile`. The root must be an element
/// named `catalog` BOUND to the OASIS namespace (:1357-1359 — a prefix bound
/// to it counts, the C matches the LOCAL name plus the ns href); anything
/// else is XML_CATALOG_NOT_CATALOG (stderr-only row) and answers None
/// (:1383-1389). The root entry (:1361-1362) carries value/url = the RAW
/// filename the C strdups (not the document URL), and the root `prefer`
/// attribute updates the preference handed to the CHILDREN only
/// (:1368-1382) — the root entry keeps the prefer it was created with (the C
/// never writes `parent->prefer`). An invalid value leaves it unchanged
/// (stderr-only row).
pub fn parse_xml_catalog_file(prefer: CatalogPrefer, filename: &str) -> Option<CatalogEntry> {
    let Some(doc) = parse_catalog_file(filename) else {
        debug(format_args!("Failed to parse catalog {filename}"));
        return None;
    };
    // The C prints the number of the thread, which is a different one in every run.
    let thread = std::process::id();
    debug(format_args!("{thread} Parsing catalog {filename}"));
    let Some(root) = root_element(&doc) else {
        return None; // :1356-1357 — no root element → NOT_CATALOG.
    };
    if doc.get(root).name != "catalog" || doc.namespace_uri(root) != Some(CATALOGS_NAMESPACE) {
        let message = format!("File {filename} is not an XML Catalog");
        catalog_error(Some((&doc, doc.root())), &message);
        return None; // :1383-1389 — XML_CATALOG_NOT_CATALOG.
    }
    let mut parent = new_catalog_entry(
        CatalogEntryType::Catalog,
        None,
        Some(filename.to_string()),
        None,
        prefer,
    );
    // :1368-1382 — the CHILDREN's preference; the root entry above keeps the
    // prefer it was created with (the C never writes `parent->prefer`).
    let mut prefer = prefer;
    if let Some(prop) = get_prop(&doc, root, "prefer") {
        if prop == "system" {
            prefer = CatalogPrefer::System;
        } else if prop == "public" {
            prefer = CatalogPrefer::Public;
        } else {
            wrong_prefer(&doc, root, &prop);
        }
    }
    let mut children = Vec::new();
    parse_xml_catalog_node_list(&doc, root, prefer, &mut children);
    parent.children = children;
    Some(parent)
}

/// catalog.c:1403-1471 — `xmlFetchXMLCatalogFile`: fetch and parse the
/// sub-catalog referenced by an incomplete entry. Returns 0 in case of
/// success, -1 otherwise.
///
/// Five roads, in the C's order:
/// * a NULL URL answers -1 (:1406-1409 — the `catal == NULL` guard has no
///   Rust counterpart: callers only hold owned entries);
/// * an entry whose children are ALREADY set is done (:1415-1419 — "Okay
///   someone else did it in the meantime");
/// * a file-hash HIT under the entry URL fills the children WITHOUT parsing
///   (:1421-1440) — a CATALOG-type entry takes the hit's CHILDREN, any other
///   type takes the hit entry ITSELF (:1429-1432);
/// * a MISS parses `catal->URL` (:1447) — a failed parse marks the entry
///   XML_CATA_BROKEN_CATALOG and answers -1 WITHOUT adding to the hash
///   (:1448-1452), so a later fetch re-parses;
/// * a successful parse fills the children the same way (:1454-1457) and adds
///   the parsed root to the hash FIRST-WINS (:1461-1468 — `xmlHashAddEntry`,
///   hash.c:589-601, refuses a duplicate; `or_insert` mirrors it).
///
/// The C ALIASES the hash's children (`catal->children = doc->children`) while
/// owned values COPY — identical for every immutable road.
/// `dealloc` (:1433/:1459) is the dropped free-list flag. The mutex is
/// held across the parse exactly like the C (:1414-1469); the parse never
/// re-enters fetch ("no recursion allowed at that level", :1442-1446), so
/// there is no deadlock road.
pub fn fetch_xml_catalog_file(entry: &mut CatalogEntry) -> bool {
    let Some(url) = entry.url.clone() else {
        return false; // :1406-1409 — NULL URL.
    };
    // Poison cannot arise on this road (the parse answers None, never panics),
    // and the C has no poisoning — a panic there would have killed the
    // process; recovering the guard keeps later fetches working regardless.
    let mut slot = XML_CATALOG_FILES
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if !entry.children.is_empty() {
        return true; // :1415-1419 — someone else already did it.
    }
    // Another copy of the entry has found that out, and the callers skip such an entry.
    if entry.entry_type != CatalogEntryType::BrokenCatalog && entry.depth.is_broken() {
        entry.entry_type = CatalogEntryType::BrokenCatalog;
        return false;
    }
    // :1421-1440 — the file hash (NULL until the first add; a NULL hash
    // answers miss exactly like an empty one).
    if let Some(doc) = slot.as_ref().and_then(|files| files.get(&url)) {
        // In C the copies of an entry are one entry, which has its file already.
        if !entry.depth.is_fetched() {
            debug(format_args!("Found {url} in file hash"));
        }
        if entry.entry_type == CatalogEntryType::Catalog {
            entry.children = doc.children.clone();
        } else {
            entry.children = vec![doc.clone()];
            entry.depth.mark_fetched();
        }
        return true;
    }
    if slot.is_some() {
        debug(format_args!("{url} not found in file hash"));
    }
    // :1447-1452 — fetch and parse; a failure is XML_CATA_BROKEN_CATALOG and
    // is NOT cached, so the next fetch re-parses.
    let Some(doc) = parse_xml_catalog_file(entry.prefer, &url) else {
        entry.depth.mark_broken();
        entry.entry_type = CatalogEntryType::BrokenCatalog;
        return false;
    };
    // :1454-1457 — the same children assignment as the hash-hit road.
    if entry.entry_type == CatalogEntryType::Catalog {
        entry.children = doc.children.clone();
    } else {
        entry.children = vec![doc.clone()];
        entry.depth.mark_fetched();
    }
    debug(format_args!("{url} added to file hash"));
    // :1461-1468 — create lazily, then first-wins add. The lookup above just
    // missed, so under the lock this can only insert; `or_insert` mirrors the
    // C's refuse-the-duplicate (a duplicate frees the NEW doc, keeps the old).
    slot.get_or_insert_with(HashMap::new)
        .entry(url)
        .or_insert(doc);
    true
}

// ---------------------------------------------------------------------------
// The resolve STATE: the constants, the answer
// representation and the helpers the OASIS resolve algorithm (a-2-b-c-b/c)
// runs on. The pairs themselves are still open.
// ---------------------------------------------------------------------------

/// catalog.c:44 — MAX_DELEGATE: the cap on the dedup array of delegate URLs a
/// resolve pass collects (:1690/:1767/:1920). The cap guards ONLY the array
/// (:1708/:1787/:1939 `if (nbList < MAX_DELEGATE)`) — a 51st DISTINCT delegate
/// URL is still FETCHED and TRIED, and because the dedup scan only sees the
/// stored ones (:1701-1707), an un-stored URL can be tried more than once.
pub const MAX_DELEGATE: usize = 50;

/// catalog.c:45 — MAX_CATAL_DEPTH: the recursion guard on an entry's `depth`,
/// checked on the chain head at :1631 (XML resolve), :1868 (URI resolve, READ
/// only) and :2061 (the list side, after a NULL answer), and read again at
/// :1826 (the leak road — return WITHOUT decrement).
pub const MAX_CATAL_DEPTH: i32 = 50;

/// catalog.c:68 — XML_URN_PUBID: the prefix `xmlCatalogUnWrapURN` expands.
pub const URN_PUBID: &str = "urn:publicid:";

/// catalog.c:69 — XML_CATAL_BREAK (`((xmlChar *) -1)`): the cut-algorithm
/// sentinel. The C's resolve functions answer THREE states — NULL (miss), a
/// string pointer (found) and this sentinel — and inside the algorithm
/// BREAK behaves like any non-NULL answer (the list side's `ret != NULL`
/// breaks the loop at :2059 and propagates it; the delegate roads return it
/// at :1720-1723/:1799-1802). Only the four `xmlACatalogResolve*` wrappers
/// (a-2-b-d) convert it to NULL (:2787/:2822/:2869/:2904). [`ResolveHit`]
/// carries the three states; `Option` is the C's NULL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolveHit {
    /// A found URI — the C's returned string pointer.
    Found(String),
    /// XML_CATAL_BREAK — "apply the cut algorithm explained in 4/": the
    /// resolution STOPS here, nothing further is tried.
    Break,
}

/// catalog.c:820 — `xmlChar result[2000]`, xmlCatalogUnWrapURN's buffer.
pub(super) const UNWRAP_URN_BUF: usize = 2000;

/// catalog.c:819-872 — `xmlCatalogUnWrapURN`: expand a `urn:publicid:` URN
/// into the equivalent Public Identifier. None when the input does NOT start
/// with the 12-byte prefix (:823-824 — `xmlStrncmp` non-zero → NULL; a NULL
/// input also answers NULL there, xmlstring.c:222-224 — unreachable here, the
/// callers prefix-check first, and every id this road sees comes out of a
/// parsed document, which XML 1.0 forbids NUL in). The three single-char
/// expansions are '+'→' ', ':'→'//' and ';'→'::' (:830-840), and eight %XX
/// escapes decode (:841-863 — UPPERCASE hex ONLY: "%2b" stays the LITERAL
/// '%2b'); a '%' whose next two bytes are not one of the eight copies the '%'
/// literally and consumes only the '%' (:858-862). The 2000-byte buffer caps
/// the output: the loop breaks once `i > sizeof(result) - 4` = 1996
/// (:828-829), and the last expansion can write two bytes, so the result is
/// at most 1998 bytes. The scan stops at a NUL like the C's `*urn != 0`
/// (:827 — [`byte_at`] answers 0 past the end AND at an embedded NUL, and the
/// C's urn[1]/urn[2] reads at the end hit the terminator the same way).
pub fn unwrap_urn(urn: &str) -> Option<String> {
    if !urn.starts_with(URN_PUBID) {
        return None; // :823-824.
    }
    let bytes = urn.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len().saturating_sub(URN_PUBID.len()));
    let mut i = URN_PUBID.len(); // :825 — urn += sizeof(XML_URN_PUBID) - 1.
    while byte_at(bytes, i) != 0 {
        if out.len() > UNWRAP_URN_BUF - 4 {
            break; // :828-829 — i > 1996.
        }
        match bytes[i] {
            b'+' => {
                out.push(b' '); // :830-832.
                i += 1;
            }
            b':' => {
                out.push(b'/'); // :833-836.
                out.push(b'/');
                i += 1;
            }
            b';' => {
                out.push(b':'); // :837-840.
                out.push(b':');
                i += 1;
            }
            b'%' => {
                let b1 = byte_at(bytes, i + 1);
                let b2 = byte_at(bytes, i + 2);
                let decoded = match (b1, b2) {
                    (b'2', b'B') => Some(b'+'),  // :842-843.
                    (b'3', b'A') => Some(b':'),  // :844-845.
                    (b'2', b'F') => Some(b'/'),  // :846-847.
                    (b'3', b'B') => Some(b';'),  // :848-849.
                    (b'2', b'7') => Some(b'\''), // :850-851.
                    (b'3', b'F') => Some(b'?'),  // :852-853.
                    (b'2', b'3') => Some(b'#'),  // :854-855.
                    (b'2', b'5') => Some(b'%'),  // :856-857.
                    _ => None,
                };
                match decoded {
                    Some(c) => {
                        out.push(c);
                        i += 3; // :863 — urn += 3.
                    }
                    // :858-862 — the literal '%' road: only '%' consumed.
                    None => {
                        out.push(b'%');
                        i += 1;
                    }
                }
            }
            _ => {
                out.push(bytes[i]); // :864-867.
                i += 1;
            }
        }
    }
    // :869-871 — result[i] = 0, xmlStrdup: NEVER NULL (the debug rows'
    // "expanded to NULL" at :2015-2017/:2034-2036/:2099-2101 are dead).
    Some(String::from_utf8_lossy(&out).into_owned())
}

/// The prefix match the resolve side's delegate and rewrite roads run:
/// `xmlStrncmp(id, name, xmlStrlen(name))` (e.g. :1668/:1700/:1753). The
/// NULL-name quirk: `xmlStrlen(NULL)` = 0 (:428-431) and `xmlStrncmp` answers
/// 0 for `len <= 0` (xmlstring.c:216) — so an entry whose name is NULL (a
/// DELEGATE_PUBLIC whose start string normalized to EMPTY, -b-b-1's :284)
/// matches EVERY id (:1753). An EMPTY Some("") name matches the same way
/// (xmlStrlen("") = 0), and an id SHORTER than the name never matches (the C
/// compares the id's NUL against the name's byte).
pub fn match_prefix(id: &str, name: Option<&str>) -> bool {
    match name {
        None => true,
        Some(n) => id.starts_with(n),
    }
}

/// `xmlStrEqual(cur->URL, delegates[i])` (xmlstring.c:162-174) for the
/// delegate dedup array: both NULL → pointer equality (`str1 == str2`) → 1;
/// exactly one NULL → 0 (:164-165); otherwise a content compare. DELEGATE
/// entries always carry a URL on this road (the `catalog` attribute is
/// required by the parse), so the None arms are unreachable in practice but
/// kept faithful.
pub(super) fn url_equal(a: &Option<String>, b: &Option<String>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(x), Some(y)) => x == y,
        _ => false,
    }
}

/// 2.11.9 catalog.c:1621-1837 — `xmlCatalogXMLResolve`: the external-
/// identifier half of the OASIS resolve algorithm (7.1), run on the children
/// chain of a CATALOG entry. [`chain`] is the C's `catal` + its `next` list —
/// the Vec order IS the chain and the HEAD is `chain[0]` (the C's `catal`
/// parameter IS the chain head, so `depth` lives there).
///
/// The C answers THREE states (NULL / a URI / XML_CATAL_BREAK): inside
/// the algorithm BREAK behaves like any non-NULL answer — the delegate roads
/// return it at :1720-1723/:1799-1802 and the list side's `ret != NULL` breaks
/// its loop at :2059 — and only the a-2-d wrappers turn it into NULL.
///
/// The structure, in the C's order:
/// * the recursion guard on the HEAD (:1631-1636, `> MAX_CATAL_DEPTH` → NULL;
///   the "Detected recursion" row goes through libxml2's generic error stream,
///   which has no counterpart here — dropped, the a-2-b-b-1/-b-b-2 precedent)
///   and the increment (:1637);
/// * the sysID block (:1642-1734): the SYSTEM exact match returns at once
///   (:1650-1657 — `xmlStrdup(NULL)` answers NULL, xmlstring.c:72, so a NULL
///   URL is a MISS), the REWRITE_SYSTEM longest-prefix scan (:1659-1666) and
///   its road (:1679-1688 — `URL + sysID[lenrewrite]`; a NULL URL answers
///   NULL), then the DELEGATE_SYSTEM road with the dedup array (:1689-1733 —
///   the cap guards ONLY the array, :1708, so an un-stored URL can be retried)
///   and the cut: `XML_CATAL_BREAK` (:1731-1732);
/// * the pubID block (:1738-1813): the PUBLIC exact match (:1744-1750 — a NULL
///   name, an EMPTY normalized publicId :284, never equals a non-NULL id), the
///   DELEGATE_PUBLIC road gated on `prefer == XML_CATA_PREFER_PUBLIC`
///   (:1752-1755/:1776-1778 — the NULL-name quirk matches EVERY pubID), the
///   NEXT_CATALOG counted ONLY when sysID == NULL (:1757-1759), and the cut
///   (:1810-1811);
/// * the nextCatalog loop (:1814-1833) with the LEAK road (:1826-1827 — a NULL
///   answer above the depth cap returns WITHOUT decrementing, permanently
///   disabling the chain head; the aliasing divergence rides on it).
///
/// Every answer path decrements the head's depth EXCEPT the leak road. The
/// empty-chain guard has no C counterpart (the sole call site :2058 is gated
/// on `catal->children != NULL`, and an empty Vec ≡ the C's NULL children);
/// the C would dereference NULL there — a crash is never ported, so a
/// miss is answered.
pub fn xml_catalog_resolve(
    chain: &mut [CatalogEntry],
    pub_id: Option<&str>,
    sys_id: Option<&str>,
) -> Option<ResolveHit> {
    if chain.is_empty() {
        return None; // unreachable from the C (callers gate on non-NULL children)
    }
    if chain[0].depth.get() > MAX_CATAL_DEPTH {
        recursion(&chain[0]);
        return None; // :1631-1636 — the recursion guard
    }
    chain[0].depth.enter(); // :1637
    // :1626 — haveNext is set by BOTH blocks and read once at :1814.
    let mut have_next = false;

    // --- the sysID block: steps 2/3/4 (:1642-1734) ---
    if let Some(sys_id) = sys_id {
        let mut len_rewrite = 0usize;
        let mut rewrite: Option<usize> = None;
        let mut have_delegate = false;
        for i in 0..chain.len() {
            match chain[i].entry_type {
                CatalogEntryType::System => {
                    // :1650-1657 — exact match; xmlStrEqual against a NULL name
                    // is 0 (xmlstring.c:164-165), and a NULL URL makes
                    // xmlStrdup answer NULL (:72) → the C returns NULL (miss).
                    if chain[i].name.as_deref() == Some(sys_id) {
                        let url = chain[i].url.clone();
                        let using = url.as_deref().unwrap_or("(null)");
                        debug(format_args!("Found system match {sys_id}, using {using}"));
                        chain[0].depth.leave(); // :1655
                        return url.map(ResolveHit::Found); // :1656
                    }
                }
                CatalogEntryType::RewriteSystem => {
                    // :1659-1666 — the LONGEST prefix wins; a NULL name has len
                    // 0 and can never beat lenrewrite (which starts at 0).
                    let len = chain[i].name.as_ref().map_or(0, |n| n.len());
                    if len > len_rewrite && match_prefix(sys_id, chain[i].name.as_deref()) {
                        len_rewrite = len;
                        rewrite = Some(i);
                    }
                }
                CatalogEntryType::DelegateSystem => {
                    // :1667-1670 — a NULL name matches EVERY sysID.
                    if match_prefix(sys_id, chain[i].name.as_deref()) {
                        have_delegate = true;
                    }
                }
                CatalogEntryType::NextCatalog => {
                    have_next = true; // :1671-1673
                }
                _ => {}
            }
        }
        // :1679-1688 — `xmlStrdup(URL)` then `xmlStrcat(ret, &sysID[len])`; a
        // NULL URL leaves ret NULL → the C returns NULL (a miss). len_rewrite
        // is the matched prefix's byte length, always a char boundary here.
        if let Some(idx) = rewrite {
            let rule = &sys_id[..len_rewrite];
            debug(format_args!("Using rewriting rule {rule}"));
            let mut ret = chain[idx].url.clone();
            if let Some(u) = ret.as_mut() {
                u.push_str(&sys_id[len_rewrite..]);
            }
            chain[0].depth.leave(); // :1686
            return ret.map(ResolveHit::Found); // :1687
        }
        // :1689-1733 — the delegate road with the dedup array and the cut.
        if have_delegate {
            let mut delegates: Vec<Option<String>> = Vec::new();
            for i in 0..chain.len() {
                let matched = chain[i].entry_type == CatalogEntryType::DelegateSystem
                    && match_prefix(sys_id, chain[i].name.as_deref());
                if !matched {
                    continue;
                }
                let url = chain[i].url.clone();
                if delegates.iter().any(|d| url_equal(d, &url)) {
                    continue; // :1701-1707 — a duplicate is skipped
                }
                if delegates.len() < MAX_DELEGATE {
                    delegates.push(url.clone()); // :1708-1709 — the cap guards
                } // ONLY the array; an un-stored URL can be retried
                if chain[i].children.is_empty() {
                    fetch_xml_catalog_file(&mut chain[i]); // :1711-1713
                }
                if !chain[i].children.is_empty() {
                    let to = url.as_deref().unwrap_or("(null)");
                    debug(format_args!("Trying system delegate {to}"));
                    let ret = xml_catalog_list_resolve(&mut chain[i].children, None, Some(sys_id));
                    if ret.is_some() {
                        chain[0].depth.leave(); // :1721
                        return ret; // :1722 — BREAK propagates like any answer
                    }
                }
            }
            chain[0].depth.leave(); // :1731
            return Some(ResolveHit::Break); // :1732 — the cut algorithm (4/)
        }
    }

    // --- the pubID block: steps 5/6 (:1738-1813) ---
    if let Some(pub_id) = pub_id {
        let mut have_delegate = false;
        for i in 0..chain.len() {
            match chain[i].entry_type {
                CatalogEntryType::Public => {
                    // :1744-1750 — exact match; a NULL name (an EMPTY normalized
                    // publicId, :284) never equals a non-NULL id.
                    if chain[i].name.as_deref() == Some(pub_id) {
                        let url = chain[i].url.clone();
                        debug(format_args!("Found public match {pub_id}"));
                        chain[0].depth.leave(); // :1748
                        return url.map(ResolveHit::Found); // :1749
                    }
                }
                CatalogEntryType::DelegatePublic => {
                    // :1752-1755 — the NULL-name quirk (matches EVERY pubID)
                    // AND the prefer == PUBLIC check.
                    if match_prefix(pub_id, chain[i].name.as_deref())
                        && chain[i].prefer == CatalogPrefer::Public
                    {
                        have_delegate = true;
                    }
                }
                // :1757-1759 — counted ONLY when sysID == NULL; with a sysID
                // the sysID block already counted it (:1671-1673).
                CatalogEntryType::NextCatalog if sys_id.is_none() => {
                    have_next = true;
                }
                _ => {}
            }
        }
        // :1766-1812 — the delegate road, gated on prefer == PUBLIC again.
        if have_delegate {
            let mut delegates: Vec<Option<String>> = Vec::new();
            for i in 0..chain.len() {
                let matched = chain[i].entry_type == CatalogEntryType::DelegatePublic
                    && chain[i].prefer == CatalogPrefer::Public
                    && match_prefix(pub_id, chain[i].name.as_deref());
                if !matched {
                    continue;
                }
                let url = chain[i].url.clone();
                if delegates.iter().any(|d| url_equal(d, &url)) {
                    continue; // :1780-1786
                }
                if delegates.len() < MAX_DELEGATE {
                    delegates.push(url.clone()); // :1787-1788
                }
                if chain[i].children.is_empty() {
                    fetch_xml_catalog_file(&mut chain[i]); // :1790-1792
                }
                if !chain[i].children.is_empty() {
                    let to = url.as_deref().unwrap_or("(null)");
                    debug(format_args!("Trying public delegate {to}"));
                    let ret = xml_catalog_list_resolve(&mut chain[i].children, Some(pub_id), None);
                    if ret.is_some() {
                        chain[0].depth.leave(); // :1800
                        return ret; // :1801
                    }
                }
            }
            chain[0].depth.leave(); // :1810
            return Some(ResolveHit::Break); // :1811 — the cut algorithm (4/)
        }
    }

    // --- the nextCatalog loop (:1814-1833) ---
    if have_next {
        for i in 0..chain.len() {
            if chain[i].entry_type == CatalogEntryType::NextCatalog {
                if chain[i].children.is_empty() {
                    fetch_xml_catalog_file(&mut chain[i]); // :1818-1820
                }
                if !chain[i].children.is_empty() {
                    let ret = xml_catalog_list_resolve(&mut chain[i].children, pub_id, sys_id);
                    if ret.is_some() {
                        chain[0].depth.leave(); // :1824
                        return ret; // :1825
                    } else if chain[0].depth.get() > MAX_CATAL_DEPTH {
                        // :1826-1827 — THE LEAK ROAD: NULL WITHOUT decrement;
                        // the head stays disabled for every later resolve.
                        return None;
                    }
                }
            }
        }
    }
    chain[0].depth.leave(); // :1835
    None // :1836
}

/// 2.11.9 catalog.c:1997-2072 — `xmlCatalogListXMLResolve`: the list half of
/// the OASIS resolve algorithm, run on a chain of catalog entries (the C's
/// `catal` + `next`; the Vec order IS the chain). It is the ENTRY the a-2-d
/// wrappers call with the catalog's `xml` list (:2786/:2821/:2868) and the
/// road the EI side's delegate/nextCatalog blocks recurse into (:1718/:1797/
/// :1822) — the pair is MUTUALLY RECURSIVE, so both live in this part.
///
/// * the NULL-list guard (:2003-2004 — an empty chain ≡ the C's NULL) and the
///   both-identifiers-absent guard (:2005-2006);
/// * the pubID normalization (:2008-2010 — `xmlCatalogNormalizePublic(NULL)`
///   answers NULL, catalog.c:1035-1036, so a None pubID stays None; an EMPTY
///   result becomes NULL);
/// * the pubID-URN road (:2012-2028 — `xmlStrncmp(NULL, ...)` answers -1,
///   xmlstring.c:218, so a None pubID never takes it; the recursion passes the
///   ORIGINAL sysID);
/// * the sysID-URN road (:2029-2051 — the URN is DROPPED when pubID equals it,
///   :2041-2042; a NULL pubID passes the URN as the pubID with sysID NULL);
/// * the CATALOG loop (:2052-2068 — fetch the deferred entry, recurse into the
///   EI side on its children, and the child-head depth check :2061 after a
///   NULL answer, which is the leak road's fingerprint).
///
/// The URN roads recurse on the SAME chain with no depth counter (the C has
/// none here either) — they terminate because each unwrap consumes the 13-byte
/// `urn:publicid:` prefix, and the literal letters of that prefix ('u','r','n',
/// 'p','b','l','i','c','d') can only come from literal copies, never from an
/// expansion (:830-867 produces only ' ', '/', ':', '+' ';' ''' '?' '#' '%').
pub fn xml_catalog_list_resolve(
    chain: &mut [CatalogEntry],
    pub_id: Option<&str>,
    sys_id: Option<&str>,
) -> Option<ResolveHit> {
    if chain.is_empty() {
        return None; // :2003-2004 — the NULL list (an empty Vec ≡ NULL)
    }
    if pub_id.is_none() && sys_id.is_none() {
        return None; // :2005-2006 — neither identifier
    }
    // :2008-2010 — normalize; an EMPTY result becomes NULL. `and_then` mirrors
    // the C: a NULL pubID answers NULL (catalog.c:1035-1036) and stands.
    let norm = pub_id.and_then(normalize_public);
    let pub_id: Option<&str> = match norm.as_deref() {
        None => pub_id,   // already normalized, or a NULL input
        Some("") => None, // :2010 — the empty result is NULL
        Some(s) => Some(s),
    };
    // :2012-2028 — the pubID-URN road. `xmlStrdup` never answers NULL
    // (:869-871), so `unwrap_urn` is TOTAL on a prefixed id and the else road
    // below is unreachable.
    if let Some(urn) = pub_id.filter(|p| p.starts_with(URN_PUBID)) {
        let Some(urn_id) = unwrap_urn(urn) else {
            return None; // unreachable (:869-871)
        };
        debug(format_args!("Public URN ID expanded to {urn_id}"));
        // :2022 — the ORIGINAL sysID is passed (sysID is never normalized).
        return xml_catalog_list_resolve(chain, Some(urn_id.as_str()), sys_id);
    }
    // :2029-2051 — the sysID-URN road.
    if let Some(urn) = sys_id.filter(|s| s.starts_with(URN_PUBID)) {
        let Some(urn_id) = unwrap_urn(urn) else {
            return None; // unreachable (:869-871)
        };
        debug(format_args!("System URN ID expanded to {urn_id}"));
        // :2039-2045 — the URN is DROPPED when pubID equals it; a NULL pubID
        // passes the URN as the pubID with sysID NULL.
        return if pub_id.is_none() {
            xml_catalog_list_resolve(chain, Some(urn_id.as_str()), None)
        } else if pub_id == Some(urn_id.as_str()) {
            xml_catalog_list_resolve(chain, pub_id, None)
        } else {
            xml_catalog_list_resolve(chain, pub_id, Some(urn_id.as_str()))
        };
    }
    // :2052-2068 — the CATALOG loop.
    let mut ret = None;
    for entry in chain.iter_mut() {
        if entry.entry_type == CatalogEntryType::Catalog {
            if entry.children.is_empty() {
                fetch_xml_catalog_file(entry); // :2054-2056
            }
            if !entry.children.is_empty() {
                ret = xml_catalog_resolve(&mut entry.children, pub_id, sys_id);
                if ret.is_some() {
                    break; // :2059-2060 — BREAK propagates like any answer
                } else if entry.children[0].depth.get() > MAX_CATAL_DEPTH {
                    // :2061-2064 — the child head's depth after a NULL answer
                    // (the leak road's fingerprint).
                    ret = None;
                    break;
                }
            }
        }
    }
    ret // :2071
}

/// 2.11.9 catalog.c:1854-1980 — `xmlCatalogXMLResolveURI`: the URI half of the
/// OASIS resolve algorithm (7.2.2), run on the children chain of a CATALOG
/// entry. [`chain`] is the C's `catal` + its `next` list exactly as in
/// [`xml_catalog_resolve`]: the Vec order IS the chain and the HEAD is
/// `chain[0]`.
///
/// It is the URI twin of [`xml_catalog_resolve`], and the two PAIRS are
/// mutually recursive (this side calls [`xml_catalog_list_resolve_uri`] at
/// :1949/:1970, which calls it back at :2117), so both live in this part.
///
/// * the NULL-chain guard (:1862-1863 — an empty Vec ≡ the C's NULL; the C's
///   `URI == NULL` road at :1865-1866 has no counterpart, every ported caller
///   hands a string);
/// * the recursion guard on the HEAD (:1868-1873 — **READ ONLY**: unlike its EI
///   twin at :1637 this function NEVER increments the depth, so it never
///   decrements either, and no leak road exists here; the "Detected recursion"
///   row is stderr-only, dropped);
/// * the scan (:1878-1909): the URI exact match returns at once
///   (:1882-1888 — `xmlStrEqual` against a NULL name is 0, and
///   `xmlStrdup(NULL)` answers NULL, xmlstring.c:72, so a URL-less entry is a
///   MISS), the REWRITE_URI longest-prefix scan (:1890-1897) and its road
///   (:1910-1918 — `URL + uri[lenrewrite]`), the DELEGATE_URI count
///   (:1898-1901) and the NEXT_CATALOG count (:1902-1904);
/// * the delegate road (:1919-1961) with the dedup array, the cap that guards
///   ONLY the array (:1939) and the cut `XML_CATAL_BREAK` (:1957-1960) — and
///   its QUIRK: the loop accepts DELEGATE_SYSTEM **or** DELEGATE_URI
///   (:1929-1930), while the COUNT above only ever sees DELEGATE_URI, so a
///   chain holding a matching DELEGATE_SYSTEM alone takes NO delegate road;
/// * the nextCatalog road (:1962-1977) and the final NULL (:1979).
pub fn xml_catalog_resolve_uri(chain: &mut [CatalogEntry], uri: &str) -> Option<ResolveHit> {
    if chain.is_empty() {
        return None; // :1862-1863 — unreachable from the C (callers gate on non-NULL children)
    }
    if chain[0].depth.get() > MAX_CATAL_DEPTH {
        recursion(&chain[0]);
        return None; // :1868-1873 — READ ONLY, never incremented (see the doc)
    }
    let mut len_rewrite = 0usize;
    let mut rewrite: Option<usize> = None;
    let mut have_delegate = false;
    let mut have_next = false;
    // :1878-1909 — the scan of the whole chain.
    for (i, entry) in chain.iter().enumerate() {
        match entry.entry_type {
            CatalogEntryType::Uri => {
                // :1882-1888 — exact match; a NULL name never equals a non-NULL
                // uri, and a NULL URL answers NULL → a MISS.
                if entry.name.as_deref() == Some(uri) {
                    debug(format_args!("Found URI match {uri}"));
                    return entry.url.clone().map(ResolveHit::Found);
                }
            }
            CatalogEntryType::RewriteUri => {
                // :1890-1897 — the LONGEST prefix wins; a NULL name has len 0 and
                // can never beat lenrewrite (which starts at 0).
                let len = entry.name.as_ref().map_or(0, |n| n.len());
                if len > len_rewrite && match_prefix(uri, entry.name.as_deref()) {
                    len_rewrite = len;
                    rewrite = Some(i);
                }
            }
            CatalogEntryType::DelegateUri => {
                // :1898-1901 — a NULL name matches EVERY uri. ONLY this type is
                // counted; the delegate loop below also accepts DELEGATE_SYSTEM.
                if match_prefix(uri, entry.name.as_deref()) {
                    have_delegate = true;
                }
            }
            CatalogEntryType::NextCatalog => {
                have_next = true; // :1902-1904
            }
            _ => {}
        }
    }
    // :1910-1918 — `xmlStrdup(URL)` then `xmlStrcat(ret, &uri[lenrewrite])`; a
    // NULL URL leaves ret NULL → the C returns NULL (a miss). len_rewrite is the
    // matched prefix's byte length, always a char boundary here (the prefix
    // match guarantees len_rewrite <= uri.len()).
    if let Some(idx) = rewrite {
        let rule = &uri[..len_rewrite];
        debug(format_args!("Using rewriting rule {rule}"));
        let mut ret = chain[idx].url.clone();
        if let Some(u) = ret.as_mut() {
            u.push_str(&uri[len_rewrite..]);
        }
        return ret.map(ResolveHit::Found);
    }
    // :1919-1961 — the delegate road with the dedup array and the cut.
    if have_delegate {
        let mut delegates: Vec<Option<String>> = Vec::new();
        for entry in chain.iter_mut() {
            // :1929-1931 — DELEGATE_SYSTEM **or** DELEGATE_URI (the quirk).
            let matched = matches!(
                entry.entry_type,
                CatalogEntryType::DelegateSystem | CatalogEntryType::DelegateUri
            ) && match_prefix(uri, entry.name.as_deref());
            if !matched {
                continue;
            }
            let url = entry.url.clone();
            if delegates.iter().any(|d| url_equal(d, &url)) {
                continue; // :1932-1938 — a duplicate is skipped
            }
            if delegates.len() < MAX_DELEGATE {
                delegates.push(url.clone()); // :1939-1940 — the cap guards
            } // ONLY the array; an un-stored URL can be retried
            if entry.children.is_empty() {
                fetch_xml_catalog_file(entry); // :1942-1944
            }
            if !entry.children.is_empty() {
                let to = url.as_deref().unwrap_or("(null)");
                debug(format_args!("Trying URI delegate {to}"));
                let ret = xml_catalog_list_resolve_uri(&mut entry.children, uri); // :1949-1950
                if ret.is_some() {
                    return ret; // :1951-1952 — BREAK propagates like any answer
                }
            }
        }
        return Some(ResolveHit::Break); // :1957-1960 — the cut algorithm (4/)
    }
    // :1962-1977 — the nextCatalog road.
    if have_next {
        for entry in chain.iter_mut() {
            if entry.entry_type == CatalogEntryType::NextCatalog {
                if entry.children.is_empty() {
                    fetch_xml_catalog_file(entry); // :1966-1968
                }
                if !entry.children.is_empty() {
                    let ret = xml_catalog_list_resolve_uri(&mut entry.children, uri); // :1970
                    if ret.is_some() {
                        return ret; // :1971-1972
                    }
                }
            }
        }
    }
    None // :1979
}

/// 2.11.9 catalog.c:2087-2125 — `xmlCatalogListXMLResolveURI`: the list half of
/// the URI resolution, run on a chain of catalog entries (the C's `catal` +
/// `next`; the Vec order IS the chain). It is the road the URI side's
/// delegate/nextCatalog blocks recurse into (:1949/:1970) and the entry the
/// a-2-d wrappers will call with the catalog's `xml` list — mutually recursive
/// with [`xml_catalog_resolve_uri`], so both live in this part.
///
/// * the NULL-chain guard (:2091-2092 — an empty Vec ≡ the C's NULL) and the
///   URI guard (:2093-2094, unreachable — the ported callers hand a string);
/// * the URN road (:2096-2110 — the unwrapped id becomes the **PUBID** and the
///   EI list side runs with sysID NULL; it normalizes that id itself at
///   :2008-2010, so a URN whose expansion still starts with `urn:publicid:`
///   unwraps AGAIN inside that call);
/// * the CATALOG loop (:2111-2123 — fetch the deferred entry, recurse into the
///   URI side on its children, and RETURN on any answer, BREAK included).
///
/// This side has NO depth guard, NO increment and NO child-head depth check
/// after a NULL answer — the EI list side has the last one (:2061) and 2.16.0
/// added guards here too, but 2.11.9 has none of them, so none is
/// ported: a URI recursion runs until the C's own stack does.
pub fn xml_catalog_list_resolve_uri(chain: &mut [CatalogEntry], uri: &str) -> Option<ResolveHit> {
    if chain.is_empty() {
        return None; // :2091-2092 — the NULL list (an empty Vec ≡ NULL)
    }
    // :2096-2110 — the URN road. `xmlStrdup` never answers NULL (:869-871), so
    // the unwrap is TOTAL on a prefixed uri and the else road is unreachable.
    if uri.starts_with(URN_PUBID) {
        let Some(urn_id) = unwrap_urn(uri) else {
            return None; // unreachable (:869-871)
        };
        debug(format_args!("URN ID expanded to {urn_id}"));
        return xml_catalog_list_resolve(chain, Some(urn_id.as_str()), None);
    }
    let Some(_inside) = UriSearch::enter() else {
        recursion(&chain[0]);
        return Some(ResolveHit::Break);
    };
    // :2111-2123 — the CATALOG loop.
    let mut ret = None;
    for entry in chain.iter_mut() {
        if entry.entry_type == CatalogEntryType::Catalog {
            if entry.children.is_empty() {
                fetch_xml_catalog_file(entry); // :2113-2115
            }
            if !entry.children.is_empty() {
                ret = xml_catalog_resolve_uri(&mut entry.children, uri); // :2117
                if ret.is_some() {
                    return ret; // :2118-2119 — BREAK propagates like any answer
                }
            }
        }
    }
    ret // :2124
}

// ---------------------------------------------------------------------------
// The four `xmlACatalogResolve*` wrappers, catalog.c:2775-2914.
// ---------------------------------------------------------------------------

/// The C's `if (ret == XML_CATAL_BREAK) ret = NULL` (:2787-2788/:2822-2823/
/// :2869-2870/:2904-2905) — the ONLY place the THREE-state answer (:1116-1131) collapses to two.
/// Inside the algorithm BREAK behaves like any non-NULL
/// answer (the list side breaks its loop on it at :2059/:2118 and propagates it),
/// and only these four wrappers turn it into a MISS. `None` (nothing matched)
/// answers NULL as well.
pub(super) fn hit_or_null(hit: Option<ResolveHit>) -> Option<String> {
    match hit {
        Some(ResolveHit::Found(uri)) => Some(uri),
        None | Some(ResolveHit::Break) => None,
    }
}

/// catalog.c:2775-2797 — `xmlACatalogResolveSystem`: the SYSTEM-ID wrapper.
///
/// * the NULL guard (:2778-2779 — a NULL sysID answers NULL before anything is
///   looked at). The `catal == NULL` half has NO counterpart, as in the SGML
///   getters (-b-a): a-2-c hands the default catalog, which `xmlInitializeCatalog`
///   (:3170) and `xmlLoadCatalog` (:3207) always create.
/// * the dispatch is on the catalog TYPE (:2785): XML → the EI list side with
///   pubID NULL and the sysID, SGML → [`get_sgml_system`]. The two halves are
///   mutually invisible: an SGML catalog never walks its (empty) `xml_entries`
///   chain and an XML catalog never touches its (empty) SGML hash — and the load
///   side NEVER re-classifies (:2737, a-2-a), so the type is decided by the FIRST
///   file alone.
/// * `xmlStrdup(sgml)` (:2794) copies the borrowed hash value; `to_owned` here.
pub fn xml_a_catalog_resolve_system(catal: &mut Catalog, sys_id: Option<&str>) -> Option<String> {
    let Some(sys_id) = sys_id else {
        return None; // :2778-2779.
    };
    debug(format_args!("Resolve sysID {sys_id}"));
    if catal.catalog_type == CatalogType::Xml {
        // :2786-2788 — the XML chain ONLY.
        let hit = xml_catalog_list_resolve(&mut catal.xml_entries, None, Some(sys_id));
        return hit_or_null(hit);
    }
    // :2790-2795 — the SGML hash (an empty hash looks up nothing, like the C's
    // NULL one).
    get_sgml_system(catal, sys_id).map(str::to_owned)
}

/// catalog.c:2810-2832 — `xmlACatalogResolvePublic`: the PUBLIC-ID wrapper, the
/// mirror of [`xml_a_catalog_resolve_system`] with the ids swapped: the XML side
/// gets pubID and sysID NULL (:2821), the SGML side runs [`get_sgml_public`]
/// (:2827 — which NORMALIZES the id and answers None for an EMPTY normalized
/// result, -b-a). Same NULL guard (:2813-2814) and TYPE dispatch (:2820).
pub fn xml_a_catalog_resolve_public(catal: &mut Catalog, pub_id: Option<&str>) -> Option<String> {
    let Some(pub_id) = pub_id else {
        return None; // :2813-2814.
    };
    debug(format_args!("Resolve pubID {pub_id}"));
    if catal.catalog_type == CatalogType::Xml {
        let hit = xml_catalog_list_resolve(&mut catal.xml_entries, Some(pub_id), None);
        return hit_or_null(hit);
    }
    get_sgml_public(catal, pub_id).map(str::to_owned)
}

/// catalog.c:2846-2879 — `xmlACatalogResolve`: the complete external-identifier
/// resolution, and the wrapper `xmlCatalogResolve` (:3341-3348) calls — the one
/// xsltproc's load road actually reaches (xmlIO.c's `xmlResolveResourceFromCatalog`,
/// a-2-c).
///
/// Its NULL guard is the CONJUNCTION (:2851 — only BOTH ids NULL answers NULL,
/// unlike the two single-id wrappers), and the SGML road is [`sgml_resolve`]
/// (:2874 — PUBLIC first, SYSTEM only on a public MISS, -b-a). Note the XML road
/// hands BOTH ids to the list side (:2868), which normalizes the pubID itself
/// (:2008-2010) and runs the URN roads (:2012-2051); the SGML road normalizes
/// only inside [`get_sgml_public`].
pub fn xml_a_catalog_resolve(
    catal: &mut Catalog,
    pub_id: Option<&str>,
    sys_id: Option<&str>,
) -> Option<String> {
    if pub_id.is_none() && sys_id.is_none() {
        return None; // :2851-2852.
    }
    match (pub_id, sys_id) {
        (Some(public), Some(system)) => {
            debug(format_args!("Resolve: pubID {public} sysID {system}"));
        }
        (Some(public), None) => debug(format_args!("Resolve: pubID {public}")),
        (None, system) => {
            debug(format_args!(
                "Resolve: sysID {}",
                system.unwrap_or_default()
            ));
        }
    }
    if catal.catalog_type == CatalogType::Xml {
        let hit = xml_catalog_list_resolve(&mut catal.xml_entries, pub_id, sys_id);
        return hit_or_null(hit);
    }
    sgml_resolve(catal, pub_id, sys_id).map(str::to_owned) // :2872-2877.
}

/// catalog.c:2892-2914 — `xmlACatalogResolveURI`: the URI wrapper, called through
/// `xmlCatalogResolveURI` (:3361-3368) — the second road xsltproc reaches (a-2-c).
///
/// The XML side runs the URI list side (:2903 — the `<uri>`/`rewriteURI`/
/// `delegateURI`/`nextCatalog` algorithm, -b-c-c). The SGML side passes the URI as
/// the SYSID with pubID NULL (:2909 — `xmlCatalogSGMLResolve(catal, NULL, URI)`),
/// so it is NOT normalized and only the SYSTEM lookup can answer: a PUBLIC entry
/// is invisible here, exactly as on the system wrapper's road.
pub fn xml_a_catalog_resolve_uri(catal: &mut Catalog, uri: Option<&str>) -> Option<String> {
    let Some(uri) = uri else {
        return None; // :2895-2896.
    };
    debug(format_args!("Resolve URI {uri}"));
    if catal.catalog_type == CatalogType::Xml {
        return hit_or_null(xml_catalog_list_resolve_uri(&mut catal.xml_entries, uri));
    }
    sgml_resolve(catal, None, Some(uri)).map(str::to_owned) // :2907-2912.
}
