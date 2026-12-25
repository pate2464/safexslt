//! SGML and XML catalogs: which local file stands in for a public or system id (libxml2's catalog.c).
//!
//! `xsltproc --catalogs` (xsltproc.c:652-661) hands `$SGML_CATALOG_FILES` to `xmlLoadCatalogs`. The
//! first file becomes the default catalog (`xmlLoadACatalog`, :2672-2714), the others extend it
//! (`xmlExpandCatalog`, :2727-2762). [`sgml`] reads and searches SGML catalogs, [`xml`] XML catalogs,
//! and [`global`] holds the catalogs of the run and answers the loader
//! ([`resolve_resource_from_catalog`], xmlIO.c:3852-3911), which asks for external subsets,
//! `document()`, `xsl:import` and `xsl:include`.
//!
//! Line numbers are those of `third_party/release-src/libxml2-2.11.9/catalog.c`. libxml2 2.16 differs
//! here: it has a cache that 2.11.9 lacks.
//!
//! Three facts shape the port:
//! * an XML catalog is not parsed when it is loaded: the first `-`, `<` or letter decides the kind
//!   (:2686-2691), and a `<` file is only noted (:2709-2710) and parsed when it is asked (:1403);
//! * an SGML catalog keeps only PUBLIC and SYSTEM. DELEGATE, ENTITY, DOCTYPE, LINKTYPE, NOTATION,
//!   SGMLDECL and DOCUMENT are checked and dropped (:2387-2505), CATALOG loads another file
//!   (:2496-2504) and BASE moves the base (:2465-2468);
//! * the first entry for a name wins, because the hash refuses duplicates (`xmlHashAddEntry`,
//!   hash.c:589-601).
//!
//! The C reads raw bytes up to a NUL. This port does the same with [`byte_at`], but turns names into
//! `String`, so a catalog that is not valid UTF-8 can differ.

mod global;
mod sgml;
mod xml;

pub use global::*;
pub use sgml::*;
pub use xml::*;

use std::collections::HashMap;
use std::ffi::OsStr;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Arc, Mutex};

use crate::parse::parser::{
    ParseOptions, build_uri, canonic_path, check_filename, is_pubid_char, parse_at,
};
use crate::tree::{Document, NodeId, NodeKind};
use safexslt_xpath::chvalid::{is_digit, is_letter};

/// catalog.c:95-122 — `xmlCatalogEntryType`. The XML_CATA_* values are only
/// constructed by the resolve side; the load side builds the
/// SGML_* ones and `Catalog`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CatalogEntryType {
    /// `XML_CATA_REMOVED = -1` — the XML side's tombstone (catalog.c:1599).
    Removed,
    None,
    Catalog,
    BrokenCatalog,
    NextCatalog,
    Group,
    Public,
    System,
    RewriteSystem,
    DelegatePublic,
    DelegateSystem,
    Uri,
    RewriteUri,
    DelegateUri,
    SgmlSystem,
    SgmlPublic,
    SgmlEntity,
    SgmlPentity,
    SgmlDoctype,
    SgmlLinktype,
    SgmlNotation,
    SgmlDelegate,
    SgmlBase,
    SgmlCatalog,
    SgmlDocument,
    SgmlSgmldecl,
}

/// catalog.c:140-143 — `xmlCatalogType`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CatalogType {
    Xml,
    Sgml,
}

/// catalog.h:50-54 — `xmlCatalogPrefer`. The C global default
/// (`xmlCatalogDefaultPrefer`, catalog.c:177) is PUBLIC and xsltproc never
/// changes it — libxslt has no `xmlCatalogSetDefaultPrefer` call site (grep-
/// verified) — so every deferred load entry carries Public (:2710/:2751).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CatalogPrefer {
    None,
    Public,
    System,
}

/// catalog.c:126-138 — `xmlCatalogEntry`. The LOAD side fills type/name/value/
/// url; the XML entry tree adds `prefer` and `children`.
/// DROPPED, each with no xsltproc road reading it (grep-verified): `next` and
/// `parent` (the children Vec order IS the chain; parent is touched only while
/// building), `group` (read ONLY by xmlDumpXMLCatalogNode :545 — libxslt has
/// no `xmlCatalogDump`/`xmlACatalogDump` call site) and `dealloc` (a C
/// free-list flag; owned values make it unobservable). `depth` is NOT dropped —
/// a-2-b-c-a adds it (init 0, :304); it is the resolve algorithm's recursion
/// guard (MAX_CATAL_DEPTH :45, checked :1631/:1826/:1868/:2061).
#[derive(Debug, Clone, PartialEq)]
pub struct CatalogEntry {
    pub entry_type: CatalogEntryType,
    pub name: Option<String>,
    pub value: Option<String>,
    pub url: Option<String>,
    /// catalog.c:134 — the PUBLIC-vs-SYSTEM preference in force for this
    /// entry. The SGML side always passes XML_CATA_PREFER_NONE (:2477-2478);
    /// the XML tree propagates it from the root and the enclosing group
    /// (:1219-1234, :1293), and the resolve algorithm reads it ONLY for
    /// DELEGATE_PUBLIC (:1754/:1777).
    pub prefer: CatalogPrefer,
    /// catalog.c:129 — the entry chain of an XML catalog file (the C's `next`
    /// list, in document order). Only the XML side fills it; the fetch
    /// (a-2-b-b-2) and the resolve algorithm (a-2-b-c) walk it.
    pub children: Vec<CatalogEntry>,
    /// catalog.c:136 — the resolve algorithm's recursion counter, init 0
    /// (:304 `ret->depth = 0`). `xmlCatalogXMLResolve` guards on the CHAIN
    /// HEAD's depth (:1631 `> MAX_CATAL_DEPTH`), increments it (:1637) and
    /// decrements on every answer EXCEPT the :1826-1827 road (the leak — it
    /// returns NULL without decrementing); `xmlCatalogXMLResolveURI` only
    /// READS it (:1868 — it never increments), and `xmlCatalogListXMLResolve`
    /// reads the child head's depth after a NULL answer (:2061).
    pub depth: Depth,
}

/// The recursion counter of an entry, and whether its file was no catalog. The C has one tree for each
/// catalog file, however many entries name that file, so the copies of an entry share both.
#[derive(Debug, Clone, Default)]
pub struct Depth(Arc<(AtomicI32, AtomicBool, AtomicBool)>);

impl Depth {
    /// The number of searches that are inside the entry.
    pub fn get(&self) -> i32 {
        self.0.0.load(Ordering::Relaxed)
    }

    /// Set the number.
    pub fn set(&self, depth: i32) {
        self.0.0.store(depth, Ordering::Relaxed);
    }

    fn enter(&self) {
        self.set(self.get() + 1);
    }

    fn leave(&self) {
        self.set(self.get() - 1);
    }

    fn is_broken(&self) -> bool {
        self.0.1.load(Ordering::Relaxed)
    }

    fn mark_broken(&self) {
        self.0.1.store(true, Ordering::Relaxed);
    }

    fn is_fetched(&self) -> bool {
        self.0.2.load(Ordering::Relaxed)
    }

    fn mark_fetched(&self) {
        self.0.2.store(true, Ordering::Relaxed);
    }
}

impl PartialEq for Depth {
    fn eq(&self, other: &Self) -> bool {
        self.get() == other.get()
    }
}

/// Print an error of the catalogs (`xmlCatalogErr`, catalog.c:233), about a node perhaps. The parser of
/// catalogs doesn't count lines (parser.c:15011), so the line of every element is 0.
fn catalog_error(node: Option<(&Document, NodeId)>, message: &str) {
    let mut place = String::new();
    if let Some((doc, node)) = node {
        let element = doc.get(node).kind == NodeKind::Element;
        if let Some(url) = &doc.url {
            place = format!("{url}:{}: ", if element { 0 } else { -1 });
        }
        if element {
            place = format!("{place}element {}: ", doc.get(node).name);
        }
    }
    let text = format!("{place}Catalog error : {message}\n");
    match crate::runtime::current_bare_sink() {
        Some(sink) => sink(crate::runtime::BareLine::Libxml2(&text)),
        None => crate::stderr::text(format_args!("{text}")),
    }
}

/// `xmlDebugCatalogs` (catalog.c:175): whether `XML_DEBUG_CATALOG` is set, so that every step is told.
static DEBUG: AtomicBool = AtomicBool::new(false);

#[cfg(test)]
thread_local! {
    /// For tests, which run beside each other: the rows of this thread only.
    static DEBUG_HERE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Print a row for `XML_DEBUG_CATALOG`.
fn debug(row: std::fmt::Arguments) {
    #[cfg(test)]
    let here = DEBUG_HERE.get();
    #[cfg(not(test))]
    let here = false;
    if here || DEBUG.load(Ordering::Relaxed) {
        crate::stderr::line(row);
    }
}

/// catalog.c:146-164 — `xmlCatalog`. C leaves the unused half NULL; an EMPTY
/// half here is observably the same (every access checks `type` first). The
/// `catalTab`/`catalNr`/`catalMax` recursion stack is DEAD in 2.11.9 (set at
/// :417-418, never read), so a self-referencing CATALOG recurses until the
/// stack gives — in C and here alike.
#[derive(Debug, Clone, PartialEq)]
pub struct Catalog {
    pub catalog_type: CatalogType,
    /// `catal->sgml` — keyed by the entry NAME; first entry wins (see above).
    pub sgml: HashMap<String, CatalogEntry>,
    /// `catal->xml` — the chain of `XML_CATA_CATALOG` entries, append order.
    pub xml_entries: Vec<CatalogEntry>,
}

impl Catalog {
    fn new(catalog_type: CatalogType) -> Self {
        Catalog {
            catalog_type,
            sgml: HashMap::new(),
            xml_entries: Vec::new(),
        }
    }
}

/// catalog.c:266-307 — `xmlNewCatalogEntry`, reduced to what the ported roads
/// pass: `url` falls back to `value` (:296-297), and the PUBLIC /
/// DELEGATE_PUBLIC name normalization (:281-285 — `None` from
/// [`normalize_public`] means already-normalized and stands as given; an
/// EMPTY result becomes a NULL name, which the resolve algorithm then reads
/// as a ZERO-LENGTH prefix match, xmlstring.c:216/428 — a-2-b-c reproduces
/// that). The C's `group` parameter is dropped (see the struct doc). The SGML
/// load side passes Prefer::None (:2477-2478) and its SgmlPublic keys are
/// already normalized at :2420-2434, so they never reach this normalization
/// (SGML_CATA_PUBLIC is a different type value from XML_CATA_PUBLIC).
fn new_catalog_entry(
    entry_type: CatalogEntryType,
    name: Option<String>,
    value: Option<String>,
    url: Option<String>,
    prefer: CatalogPrefer,
) -> CatalogEntry {
    let name = match name {
        Some(n)
            if entry_type == CatalogEntryType::Public
                || entry_type == CatalogEntryType::DelegatePublic =>
        {
            match normalize_public(&n) {
                None => Some(n),
                Some(s) if s.is_empty() => None,
                Some(s) => Some(s),
            }
        }
        other => other,
    };
    let url = match url {
        Some(u) => Some(u),
        None => value.clone(),
    };
    CatalogEntry {
        entry_type,
        name,
        value,
        url,
        prefer,
        children: Vec::new(),
        // catalog.c:304 — `ret->depth = 0`.
        depth: Depth::default(),
    }
}

/// catalog.c:1027-1067 — `xmlCatalogNormalizePublic` (OASIS 6.2 Public
/// Identifier normalization). `None` means the id is ALREADY normalized (the
/// C returns NULL); otherwise the normalized string — possibly EMPTY, which
/// the callers turn into a NULL name.
pub(crate) fn normalize_public(pubid: &str) -> Option<String> {
    let bytes = pubid.as_bytes();
    // :1038-1046 — the "already normalized" test: a blank run is fine only
    // as single spaces between text; a tab/newline or a doubled space fails.
    let mut ok = true;
    let mut white = true;
    for &b in bytes {
        if !is_blank_byte(b) {
            white = false;
        } else if b == b' ' && !white {
            white = true;
        } else {
            ok = false;
        }
    }
    if ok && !white {
        return None;
    }
    // :1050-1066 — collapse every blank run to one space, drop leading/trailing.
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut white = false;
    for &b in bytes {
        if is_blank_byte(b) {
            if !out.is_empty() {
                // :1055 — `q != ret`: something was already written.
                white = true;
            }
        } else {
            if white {
                out.push(b' ');
                white = false;
            }
            out.push(b);
        }
    }
    Some(String::from_utf8_lossy(&out).into_owned())
}

/// catalog.c:949-1012 — `xmlLoadFileContent`: stat + open + read, NUL-
/// terminated (:1009). A missing or unreadable file answers None SILENTLY —
/// the C prints nothing (probe2's `2-catalogs-set` bogus file answers no row).
/// `fs::read` matches the C for regular files (stat's st_size IS the file);
/// a directory fails the open on both sides.
fn load_file_content(path: &str) -> Option<Vec<u8>> {
    let mut bytes = std::fs::read(path).ok()?;
    bytes.push(0);
    Some(bytes)
}

/// IS_BLANK_CH (chvalid.h:88-90) on a BYTE: space, tab, LF, CR.
fn is_blank_byte(b: u8) -> bool {
    b == b' ' || (0x09..=0x0A).contains(&b) || b == b'\r'
}

/// A byte read answering 0 past the end — the C's NUL-terminated buffer
/// (:1009) makes its `cur[0]`/`cur[1]` reads legal; this mirrors them.
fn byte_at(content: &[u8], i: usize) -> u8 {
    if i < content.len() { content[i] } else { 0 }
}

fn skip_blanks(content: &[u8], i: &mut usize) {
    while is_blank_byte(byte_at(content, *i)) {
        *i += 1;
    }
}

// IS_LETTER / IS_DIGIT / IS_PUBIDCHAR_CH on a BYTE: the C's Q macros answer
// c < 0x100 through the Latin-1 tables, which `char::from(b)` reproduces
// exactly (xmlIsBaseChar_ch, chvalid.h:64-68; xmlIsPubidChar_tab is zero for
// every byte >= 0x80, chvalid.c:27-49 — verified byte by byte).
fn is_letter_byte(b: u8) -> bool {
    is_letter(char::from(b))
}

fn is_digit_byte(b: u8) -> bool {
    is_digit(char::from(b))
}

fn is_pubid_byte(b: u8) -> bool {
    is_pubid_char(char::from(b))
}

/// catalog.c:2672-2714 — `xmlLoadACatalog`. Reads the file (silently None when
/// unreadable), then classifies by the FIRST byte that is '-', '<' or an ASCII
/// letter (:2686-2689 — digits and bytes >= 0x80 do NOT stop the scan): '<' →
/// an XML catalog recorded as ONE deferred `XML_CATA_CATALOG` entry, NOT
/// parsed; anything else (including a leading '-' comment and EOF) → an SGML
/// catalog, parsed now. A failed SGML parse answers None and the partial
/// entries go with the catalog (C frees it, :2698-2702).
pub fn load_a_catalog(filename: &str) -> Option<Catalog> {
    let content = load_file_content(filename)?;
    let mut first = 0;
    // :2686-2689 — stop at 0, '-' , '<' or an ASCII letter. An EMBEDDED NUL
    // stops the scan exactly like the C's `*first != 0` does (the sentinel
    // byte_at answers 0 for is past the end).
    while byte_at(&content, first) != 0 {
        let c = content[first];
        if c == b'-' || c == b'<' || c.is_ascii_alphabetic() {
            break;
        }
        first += 1;
    }
    if byte_at(&content, first) != b'<' {
        let mut catal = Catalog::new(CatalogType::Sgml);
        if !parse_sgml_catalog(&mut catal, &content, filename) {
            return None;
        }
        Some(catal)
    } else {
        let mut catal = Catalog::new(CatalogType::Xml);
        // :2709-2710 — the deferred entry carries `xmlCatalogDefaultPrefer`
        // (PUBLIC; xsltproc never changes the global).
        catal.xml_entries.push(new_catalog_entry(
            CatalogEntryType::Catalog,
            None,
            None,
            Some(filename.to_string()),
            CatalogPrefer::Public,
        ));
        Some(catal)
    }
}

/// catalog.c:2727-2762 — `xmlExpandCatalog`. An SGML catalog merges the file's
/// entries into the SAME hash with NO re-classification: an XML catalog file
/// expanded into an SGML catalog is parsed as SGML and fails on its '<'. An
/// XML catalog just APPENDS another deferred entry. A failed SGML parse keeps
/// the entries gathered so far (C returns -1 without undoing them).
fn expand_catalog(catal: &mut Catalog, filename: &str) -> bool {
    match catal.catalog_type {
        CatalogType::Sgml => {
            let Some(content) = load_file_content(filename) else {
                return false;
            };
            parse_sgml_catalog(catal, &content, filename)
        }
        CatalogType::Xml => {
            // :2750-2751 — the same deferred entry, same default prefer.
            catal.xml_entries.push(new_catalog_entry(
                CatalogEntryType::Catalog,
                None,
                None,
                Some(filename.to_string()),
                CatalogPrefer::Public,
            ));
            true
        }
    }
}

// ---------------------------------------------------------------------------
// The fetch side: the global file hash.
// ---------------------------------------------------------------------------

/// catalog.c:183 — `xmlCatalogXMLFiles`: the process-wide hash of PARSED XML
/// catalog files, keyed by the URL of the entry that points at one. The C
/// guards it with `xmlCatalogMutex` (:193-194 — "It also protects
/// xmlCatalogXMLFiles") and holds that lock across the WHOLE fetch, the parse
/// included (:1414-1469); a [`Mutex`] static is the single-threaded
/// counterpart (a-2-c's plan). The hash is created LAZILY like the C
/// (:1461-1462 — `xmlHashCreate(10)` at the first add) and a NULL hash answers
/// "miss" exactly like an empty one would (the a-2-a precedent).
static XML_CATALOG_FILES: Mutex<Option<HashMap<String, CatalogEntry>>> = Mutex::new(None);

#[cfg(test)]
mod tests;
