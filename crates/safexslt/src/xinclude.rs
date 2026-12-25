//! XInclude processing — `--xinclude` / `--xincludestyle`.
//!
//! GROUND TRUTH: the oracle bundles libxml2 **2.11.9**, whose `xinclude.c` is NOT the vendored
//! `third_party/libxml2` (2.16.0) — the two differ where it matters (2.16 rejects a missing `href`
//! with "href or xpointer must be present"; 2.11.9 turns it into the EMPTY string, so a href-less
//! include reports "detected a local recursion". 2.16 also errors on a ZERO-element replacement
//! list, 2.11.9 only on MORE than one, :2085-2100). The 2.11.9 source is vendored at
//! `third_party/xinclude-2.11.9.c`; every line reference below is to THAT file.
//!
//! WHERE IT RUNS: xsltproc.c:342-361 — `xsltProcess` calls
//! `xmlXIncludeProcessFlags(doc, XSLT_PARSE_OPTIONS)` on every INPUT **before**
//! the transform, with the FIXED set (NOT the CLI's `options`, so `--novalid`
//! never reaches an included document's DTD), and :821-834 does the same to the
//! STYLESHEET under `--xincludestyle` — there the return value is IGNORED. A
//! negative answer sets `errorno = 6` and RETURNS: the input is skipped and
//! NOTHING is written for it. `xmlXIncludeProcessTreeFlagsData` (:2380-2395)
//! turns ANY `nbErrors > 0` into -1, so ONE bad include fails the WHOLE input.
//!
//! WHAT IS IMPLEMENTED: the document-order traversal (:2258-2288,
//! which never descends into an `<xi:include>`'s own children),
//! `xmlXIncludeTestNode` (:2165 — both namespaces, the `legacy` flag, the
//! include-in-include and the fallback-COUNT errors), the href/parse/xpointer
//! lookup (:199), the URI build and the fragment / local-recursion errors
//! (:502-580), the URL table with the `expanding` loop flag (:1305-1330) and
//! `XINCLUDE_MAX_DEPTH` (:35), the resource load (:376 — XSLT_PARSE_OPTIONS |
//! DTDLOAD, a not-well-formed resource is NULL), the recursion into the resource
//! (:1408-1418), the whole-document replacement `xmlDocCopyNode(root, doc, 1)`
//! (:1424), the `parse="text"` raw-bytes replacement (:1638) and the
//! substitution (:2064).
//!
//! THE XPOINTER ROAD (:1440-1533): the `xpointer` attribute — or the legacy `href#id` shorthand
//! (:537-546, the attribute WINS) — is evaluated with [`crate::runtime::xptr_over`] over a FRESH
//! context on the loaded resource. An EMPTY selection splits: a FullXPtr / syntax error is `xptr ==
//! NULL` (:1444, "XPointer evaluation failed" RECORDED), a bare name / child sequence is a VALID
//! EMPTY node-set (:1467, NOTHING recorded) — with a `<xi:fallback>` the first fails the pass at
//! :2385, the second answers it. An attribute / namespace selection is refused (:1497-1510) and a
//! DOCUMENT node becomes its ROOT element (:1027-1036) before `xmlXIncludeCopyNode` (:661) copies
//! it. A LOCAL include (`URL == ctxt->doc->URL`) takes the :1305-1309 shortcut — the C uses
//! `ctxt->doc` DIRECTLY, with no parse, no recursion and no URL-table entry.
//!
//! THE FALLBACK ROAD (:1955-1985 + :1811-1838): the C only records an error with
//! `xmlXIncludeErr`, and `xmlXIncludeProcessTreeFlagsData` (:2385) turns ANY `nbErrors > 0` into -1
//! — AT THE END of the walk (nothing in the walk stops on an error). A load that fails WITHOUT
//! recording one is different: :1394 + :425-433 (a resource that cannot be read, or is not
//! well-formed) leave `ret < 0` with `nbErrors` untouched, so :2013-2030 looks for the FIRST
//! `<xi:fallback>` element child and [`Ctxt::load_fallback`] copies its CHILDREN (:661
//! `xmlXIncludeCopyNode(..., 1)`, expanding the `<xi:include>` elements it meets). The fallback is
//! tried on EVERY `ret < 0` (:2012 never tests nbErrors) — a RECORDED failure takes it too, on
//! every road (probe p14's input road and our probes both answer the fallback's content). Probed:
//! p1/p4/p6/p7/p9/p10/p12/p16/p17/p18/p21 answer the fallback and exit 0, while
//! p5/p11/p13/p14/p15/p19/p20/p22/p24 — every failure that DOES record an error — still skip the
//! input (:2385). An EMPTY fallback sets `emptyFb` (:1834), and :2312 then still calls
//! `xmlXIncludeIncludeNode`, which removes the element.
//!
//! THE `document()` ROAD: documents.c:329-341 runs the SAME pass on EVERY freshly loaded resource
//! when `ctxt->xinclude` is set (xsltproc.c:381-382 — `--xinclude` only;
//! `xsltSetXIncludeDefault(1)` from `--xincludestyle` is wiped by `xsltSetCtxtParseOptions`,
//! xsltutils.c:1536-1542). The set is the CLI's: [`process_loaded`] runs the walk — which is now
//! IDENTICAL on every road (an error never stops it) — and DROPS the answer (documents.c:332), so a
//! failing include LEAVES ITS ELEMENT in the tree and the load still succeeds; the resource is
//! parsed with `ctxt->parserOptions | DTDLOAD` (:405), so `--novalid` / `--nodtdattr` drop an
//! ATTLIST default on it. Probed (d1..d17).
//!
//! THE ENTITY MERGE (:1199-1247): `xmlXIncludeLoadDoc` runs [`Ctxt::merge_entities`] at :1392 on
//! EVERY load that really parsed a file — the LOCAL road and `parse="text"` jump past it — and the
//! resource's declarations land in the INCLUDING document's entity table, where
//! `unparsed-entity-uri()` reads them. A redefinition mismatch is recorded (:1183) for an UNPARSED
//! entity only.
//!
//! WHAT IS NOT: the XINCLUDE_START/END
//! marker nodes (unobservable, and with them
//! `xmlUnsetProp(cur, "href")` :2113) and the DTD-default lookup `xmlHasProp`
//! reaches (:6794-6812).
//!
//! THE COPY WALK (:661-750): what an XPointer selects and what a fallback holds is copied by
//! [`Ctxt::copy_node`], which puts the replacement of every include it meets into the copy. An
//! include that failed is therefore gone from the copy, while one the document's own walk met stays
//! where it is, and an include that is no include at all (a wrong `parse`) drops the whole copy.

use std::rc::Rc;

use crate::Error;
use crate::parse::dtd::EntityDecl;
use crate::parse::parser::{
    Opened, ParseOptions, XSLT_PARSE_OPTIONS, build_relative_uri, build_uri, not_stdin,
    open_resource, parse_at, save_reference, split_uri_fragment, uri_unescape,
};
use crate::tree::{Document, NodeId, NodeKind};

/// xinclude.h:30 — the namespace a CURRENT `<xi:include>` lives in.
pub const XINCLUDE_NS: &str = "http://www.w3.org/2003/XInclude";
/// xinclude.h:36 — the deprecated 2001 one. Seeing ANY element in it sets the
/// context's `legacy` flag (:2180-2186), which widens the attribute lookup and
/// lets a `href#id` fragment through (:537-546).
pub const XINCLUDE_OLD_NS: &str = "http://www.w3.org/2001/XInclude";
/// xinclude-2.11.9.c:35 — `#define XINCLUDE_MAX_DEPTH 40`.
const MAX_DEPTH: usize = 40;

/// One declaration seen by the entity merge, in the three fields
/// `xmlXIncludeMergeEntity` (xinclude-2.11.9.c:1129-1187) compares: the entity
/// TYPE and, for an external declaration, the RAW SystemID and the Public id.
/// Parameter entities have no shape — libxml2 keeps them in `dtd->pentities`
/// (entities.c:262-266) and the merge scans `dtd->entities`.
#[derive(Debug)]
enum EntShape<'a> {
    /// `XML_INTERNAL_GENERAL_ENTITY` — `ent->content` is the value.
    InternalGeneral(&'a str),
    /// `XML_EXTERNAL_GENERAL_PARSED_ENTITY`.
    ExternalParsed {
        system: Option<&'a str>,
        public: Option<&'a str>,
    },
    /// `XML_EXTERNAL_GENERAL_UNPARSED_ENTITY` — the ONLY type whose mismatch
    /// raises an error (:1170-1186).
    ExternalUnparsed {
        system: Option<&'a str>,
        public: Option<&'a str>,
    },
}

impl EntShape<'_> {
    /// `(SystemID, ExternalID, content)` — the three the C compares in turn.
    fn ids(&self) -> (Option<&str>, Option<&str>, Option<&str>) {
        match self {
            EntShape::InternalGeneral(v) => (None, None, Some(v)),
            EntShape::ExternalParsed { system, public } => (*system, *public, None),
            EntShape::ExternalUnparsed { system, public } => (*system, *public, None),
        }
    }
}

fn entity_shape(decl: &EntityDecl) -> Option<EntShape<'_>> {
    match decl {
        EntityDecl::InternalGeneral(v) => Some(EntShape::InternalGeneral(v)),
        EntityDecl::ExternalGeneralParsed { system, public, .. } => {
            Some(EntShape::ExternalParsed {
                system: system.as_deref(),
                public: public.as_deref(),
            })
        }
        EntityDecl::ExternalGeneralUnparsed { system, public, .. } => {
            Some(EntShape::ExternalUnparsed {
                system: system.as_deref(),
                public: public.as_deref(),
            })
        }
        EntityDecl::InternalParameter(_) | EntityDecl::ExternalParameter { .. } => None,
    }
}

/// `xmlXIncludeMergeEntity`'s comparison (:1149-1168). The etypes must be equal;
/// then SystemID wins when BOTH are present, else ExternalID when both are, else
/// the content when both are, else it is a mismatch — an `if/else if` chain, so
/// a pair that matches on the FIRST branch that applies is a match and the rest
/// is never looked at.
fn definitions_match(ent: &EntShape, prev: &EntShape) -> bool {
    let same_type = matches!(
        (ent, prev),
        (EntShape::InternalGeneral(_), EntShape::InternalGeneral(_))
            | (
                EntShape::ExternalParsed { .. },
                EntShape::ExternalParsed { .. }
            )
            | (
                EntShape::ExternalUnparsed { .. },
                EntShape::ExternalUnparsed { .. }
            )
    );
    if !same_type {
        return false;
    }
    let (e_sys, e_ext, e_val) = ent.ids();
    let (p_sys, p_ext, p_val) = prev.ids();
    if e_sys.is_some() && p_sys.is_some() {
        return e_sys == p_sys;
    }
    if e_ext.is_some() && p_ext.is_some() {
        return e_ext == p_ext;
    }
    if e_val.is_some() && p_val.is_some() {
        return e_val == p_val;
    }
    false
}

/// The five names `xmlGetPredefinedEntity` answers for (entities.c:219-256):
/// `xmlAddEntity` refuses to declare them and `xmlGetDocEntity` never finds them,
/// so a resource declaring one contributes NOTHING to the target.
fn is_predefined(name: &str) -> bool {
    matches!(name, "amp" | "lt" | "gt" | "quot" | "apos")
}

fn xerr(msg: impl Into<String>) -> Error {
    Error::XInclude(msg.into())
}

/// The stderr rows a resource load leaves when the LOADER could not
/// OPEN it. Both load sites print them ([`Ctxt::parse_resource`],
/// [`Ctxt::load_text`]); they are split out from the print loop so the tests can
/// pin them, the `positional_load_failure` shape (sxsltproc).
///
/// WHY NO NONET ARM. `xmlXIncludeParseFile` parses with `ctxt->parseFlags | XML_PARSE_DTDLOAD`
/// (xinclude-2.11.9.c:405) and `xmlXIncludeLoadTxt` builds a FRESH context (:1724-1725) — and
/// `parseFlags` is `XSLT_PARSE_OPTIONS` on the input road (xsltproc.c:349) or the CLI's set on the
/// `document()` road (documents.c:332). Neither carries the `XML_PARSE_NONET` bit, which lives in
/// xsltproc's `options` GLOBAL, so `xmlDefaultExternalEntityLoader` never swaps in
/// `xmlNoNetExternalEntityLoader` and the refusal row is NEVER answered here: under `--nonet` an
/// `http://` href keeps the PLAIN http row (probed: the same rule as for `xsl:import` and
/// `xsl:include`).
///
/// The URI is the one the load was handed: FRAGMENT-FREE on the XML road
/// (:1294 `xmlSaveUri` strips it before :1350), while the "could not load" line
/// keeps the FULL uri (probe4.py `frag-missing`: the row names `nope.xml`, the
/// line names `nope.xml#f`).
pub(crate) fn xinclude_load_failure(uri: &str) -> Vec<String> {
    crate::runtime::load_failure_lines_no_nonet(uri)
}

/// The CONTEXT LINE `xmlReportError` (error-2.11.9.c:259-443) prints BEFORE the message of a
/// recorded XInclude error. `__xmlRaiseError` (:565-611) takes `to->file` from `node->doc->URL` —
/// the `XML_XINCLUDE_START` href walk at :583-600 never fires on our tree (no marker nodes) — and
/// `to->line` from `node->line`, else `xmlGetLineNo`, which answers 0 for a line-less node in our
/// tree (it only walks for the 65535 sentinel, tree.c:4410-4422). So the row is `<doc->URL>:<line>:
/// element <local-name>: XInclude error : <msg>` — NO source line / caret (`ctxt == NULL` skips
/// :420-429, `XML_FROM_XINCLUDE` is not in :312-316's list either), and the name is the LOCAL one:
/// `<xi:include>`, `<foo:include>` and `<a-very-long-prefix:include>` all answer `element include:
/// ` (probe2.py). A document with NO URL prints NO file:line at all (file NULL and XINCLUDE is not
/// in :312-316's list) — the stdin road keeps its `-` name instead, so it prints `-:2: ` like the
/// judge.
fn xinclude_context_line(doc: &Document, node: NodeId, msg: &str) -> String {
    let mut out = String::new();
    if let Some(url) = doc.url.as_deref() {
        out.push_str(url);
        out.push(':');
        out.push_str(&doc.get(node).line.to_string());
        out.push_str(": ");
    }
    let n = doc.get(node);
    if n.kind == NodeKind::Element {
        // error.c:288-291 — the name prints only for an ELEMENT node.
        out.push_str("element ");
        out.push_str(&n.name);
        out.push_str(": ");
    }
    out.push_str("XInclude error : ");
    out.push_str(msg);
    out
}

/// What one load attempt answered. Both arms answer `ret < 0`, which is the ONLY
/// thing LoadNode tests (:2012): a fallback is tried for EITHER — a load that
/// fails WITHOUT recording one (:2013-2030, the exception the fallback exists
/// for) or one that RECORDED an error inside LoadDoc/LoadTxt (:2011). The record no longer stops
/// the walk — :2385 turns ANY `nbErrors > 0` into -1
/// at the END, and xsltproc.c:355-358 skips the input; the `--xincludestyle`
/// (xsltproc.c:826) and `document()` (documents.c:332) roads drop that -1.
#[derive(Debug)]
enum LoadFail {
    /// :1394 + :425-433 — the resource could not be read, or is not well-formed.
    /// No error is recorded, so a fallback is tried.
    Missing,
    /// An error the C records inside the load; :2385 fails the whole input at
    /// the END of the walk, whatever the fallback says.
    Recorded(Error),
}

/// The tree an element stands in: the document that is being processed, or a loaded resource, whose
/// includes that failed are tried again when a part of it is copied.
#[derive(Clone)]
enum Place {
    Own,
    /// With its index in [`Ctxt::urls`].
    Resource(usize, Rc<Document>),
}

impl Place {
    /// The tree, where `doc` is the document that is being processed.
    fn tree<'a>(&'a self, doc: &'a Document) -> &'a Document {
        match self {
            Place::Own => doc,
            Place::Resource(_, tree) => tree,
        }
    }

    /// Tells the trees apart, whose nodes can have the same ids.
    fn key(&self) -> usize {
        match self {
            Place::Own => 0,
            Place::Resource(i, _) => i + 1,
        }
    }
}

/// One `ctxt->incTab[i]` entry, an `<xi:include>` that was met.
struct Ref {
    /// [`Place::key`] of its tree, and the element itself.
    elem: (usize, NodeId),
    /// The element is being replaced right now: meeting it again is a loop (:1934-1939).
    expanding: bool,
    /// The document's own walk met it, not only a copy (:2262-2267).
    replace: bool,
    /// The replacement: the children of a small document of its own. `None` leaves the element where
    /// it is (:2289), unless `empty_fb` is set.
    inc: Option<Rc<Document>>,
    /// `ref->emptyFb` (:1830-1836): the fallback held nothing.
    empty_fb: bool,
}

/// One `ctxt->urlTab[i]` entry (xinclude-2.11.9.c:1262-1269).
#[derive(Debug, Clone)]
struct UrlSlot {
    /// `cache->url` (:1373) — the resolved href the table is keyed on.
    url: String,
    /// `cache->expanding` (:1374/:1407/:1411) — the resource is inside its own
    /// recursion, so a second hit on it is `inclusion loop detected` (:1320-1324).
    expanding: bool,
    /// `cache->doc` (:1372) — the load's answer, INCLUDING a failed one (:1355).
    doc: Option<Rc<Document>>,
}

/// The `xmlXIncludeCtxt` fields that carry state across the traversal and the
/// recursion (:100-155). `doc` itself is swapped around [`Ctxt::run`] the way
/// `xmlXIncludeRecurseDoc` swaps `ctxt->doc` (:611-640).
struct Ctxt {
    /// `ctxt->doc->URL` — the document being processed; the local-recursion
    /// check (:563) and the local-document shortcut (:1305) compare against it.
    doc_url: Option<String>,
    /// The URL table: (url, expanding, doc). :1305-1330.
    ///
    /// `doc` is `ctxt->urlTab[i].doc` (:1262), and :1355 caches a FAILED load too ("Also cache NULL
    /// docs"): `None` IS a resource that could not be read or is not well-formed. A table hit
    /// therefore skips `xmlXIncludeParseFile` (:1350), `xmlXIncludeMergeEntities` (:1392) and
    /// `xmlXIncludeRecurseDoc` (:1408) and jumps straight to `loaded:` (:1379), so a resource
    /// included twice is parsed ONCE. PROBED S2/S3/S6 (the judge answers ONE block and ONE inner
    /// row per url) against S1/S4/S5 (a SUCCESSFUL repeat is unchanged).
    urls: Vec<UrlSlot>,
    /// `ctxt->depth` — the recursion counter (:1859-1866).
    depth: usize,
    /// `ctxt->incTab`, for the document that is being processed.
    refs: Vec<Ref>,
    /// `ctxt->legacy` — set by the first OLD_NS element (:2180-2186).
    legacy: bool,
    /// `ctxt->nbErrors` (:110). The walk NEVER
    /// stops on an error (:1163 only bumps this), and :2385 turns ANY
    /// `nbErrors > 0` into -1 AT THE END — so [`process`] answers Err once the
    /// walk is over, carrying the FIRST error; the `document()` road IGNORES
    /// the answer (documents.c:332) and the `--xincludestyle` road ignores it
    /// too (xsltproc.c:826).
    nb_errors: usize,
    /// The FIRST recorded error (:2385's -1 carries no text;
    /// this is ours-only, for the unit tests and the propagation).
    first_error: Option<Error>,
    /// `ctxt->fatalErr` (:1864) — set by `maximum recursion depth exceeded`, and
    /// every later [`Ctxt::expand`] answers NULL (:1859-1860).
    fatal: bool,
    /// `ctxt->parseFlags` — the set the RESOURCE is parsed with (:406 ORs
    /// DTDLOAD). xsltproc.c:349 passes the FIXED `XSLT_PARSE_OPTIONS` for the
    /// input; documents.c:332 passes `ctxt->parserOptions`, the CLI's set.
    parse_opts: ParseOptions,
    /// `ctxt->txtTab`: the texts that were read, by address. One that is included again isn't read again.
    texts: Vec<(String, String)>,
}

/// A document that holds nothing but `text`.
fn text_document(text: &str) -> Document {
    let mut doc = Document::new();
    let node = doc.new_detached_text(text);
    doc.append_child(doc.root(), node);
    doc
}

/// The documents of a run in which XInclude is processed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Scope {
    /// The input.
    pub input: bool,
    /// What `document()` loads.
    pub loaded: bool,
}

impl From<bool> for Scope {
    fn from(everywhere: bool) -> Self {
        Scope {
            input: everywhere,
            loaded: everywhere,
        }
    }
}

/// xsltproc.c:342-361 — process one document in place. `Err` is the -1 answer
/// xsltproc.c:355-358 turns into `errorno = 6` and a skipped input.
///
/// The walk itself NEVER stops on an error (:1163 only bumps
/// `nbErrors`); :2385 (`xmlXIncludeProcessTreeFlagsData`) turns ANY
/// `nbErrors > 0` into -1 AFTER the whole walk, so every include is processed
/// and every successful one substituted even when an earlier one failed —
/// observable on the `--xincludestyle` road (xsltproc.c:826 discards the -1)
/// and on the `document()` road, while the INPUT road skips the input either
/// way. The -1 carries no text in the C; we keep the FIRST error for the tests.
pub fn process(doc: &mut Document) -> Result<(), Error> {
    let mut ctx = Ctxt {
        doc_url: doc.url.clone(),
        urls: Vec::new(),
        depth: 0,
        refs: Vec::new(),
        legacy: false,
        nb_errors: 0,
        first_error: None,
        fatal: false,
        texts: Vec::new(),
        parse_opts: XSLT_PARSE_OPTIONS,
    };
    ctx.run(doc);
    if ctx.nb_errors > 0 {
        return Err(ctx.first_error.unwrap_or_else(|| xerr("XInclude error")));
    }
    Ok(())
}

/// documents.c:329-341: `xsltLoadDocument` runs `xmlXIncludeProcessFlags(doc, ctxt->parserOptions)`
/// on EVERY freshly loaded `document()` resource when `ctxt->xinclude` is set (xsltproc.c:381-382 —
/// the `--xinclude` flag ONLY; `xsltSetXIncludeDefault(1)` from `--xincludestyle` is wiped by
/// `xsltSetCtxtParseOptions`, xsltutils.c:1536-1542). The C DROPS the answer (:332 — no `if (ret <
/// 0)`), so this pass is LENIENT: an error is recorded and the walk continues, a failing include
/// leaves its element in the tree, and the load still succeeds.
///
/// `opts` is `ctxt->parserOptions` — the CLI's set — which reaches the RESOURCE
/// parse (:406 `parseFlags | XML_PARSE_DTDLOAD`), so `--novalid` / `--nodtdattr`
/// drop an ATTLIST default on an included document where the input
/// road keeps `XSLT_PARSE_OPTIONS`.
pub fn process_loaded(doc: &mut Document, opts: ParseOptions) {
    let mut ctx = Ctxt {
        doc_url: doc.url.clone(),
        urls: Vec::new(),
        depth: 0,
        refs: Vec::new(),
        legacy: false,
        nb_errors: 0,
        first_error: None,
        fatal: false,
        texts: Vec::new(),
        parse_opts: opts,
    };
    // The answer is discarded exactly like documents.c:332 discards it — and
    // now the walk is the SAME on both roads (an error never
    // stops it), so this road no longer needs a flag of its own.
    ctx.run(doc);
}

/// The first ELEMENT child of the document node — `xmlDocGetRootElement`
/// (xinclude-2.11.9.c:2405-2412, :1421). A document with none makes the C
/// return -1; our parser never produces one (a missing start tag is not
/// well-formed), so this is unreachable and treated as "nothing to do".
fn root_element(doc: &Document) -> Option<NodeId> {
    doc.children(doc.root())
        .iter()
        .copied()
        .find(|&c| doc.get(c).kind == NodeKind::Element)
}

/// `IS_CHAR` (xmlerror.h / parserInternals.h) — the code points a
/// `parse="text"` resource may carry (:1755-1770).
fn is_char(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r')
        || ('\u{20}'..='\u{D7FF}').contains(&c)
        || ('\u{E000}'..='\u{FFFD}').contains(&c)
        || ('\u{10000}'..='\u{10FFFF}').contains(&c)
}

impl Ctxt {
    /// `xmlXIncludeErr` (:1163-1200) — bump `nbErrors`, PRINT the context line
    /// and carry on. The C ALWAYS walks on: nothing here returns anything, and
    /// the -1 is decided solely by :2385 (`nbErrors > 0`) at the END of the
    /// pass — which [`process`] answers with the FIRST error, xsltproc.c:355-358
    /// turns into a skipped input, and the `--xincludestyle` / `document()`
    /// roads drop (xsltproc.c:826 / documents.c:332). An element whose ref
    /// carries no `inc` simply stays in the tree (:2289).
    ///
    /// The PRINT belongs HERE, not in the error payload:
    /// `__xmlRaiseError` runs the handler AT ONCE (:1166), so the row lands
    /// BEFORE any later loader warning (probe2.py `two-includes`: row a, line a,
    /// row b, line b) — and it is out EVEN WHEN a fallback rescues the include
    /// (the `io_warning` precedent). xsltproc.c:355-358 prints
    /// NOTHING at the end of a failed pass, so the CLI's `Error::XInclude` arm
    /// is silent too; the text rides along only for the unit tests.
    fn record(&mut self, doc: &Document, node: NodeId, e: Error) {
        self.note(doc, node, &e);
        self.bump(e);
    }

    /// Count ONE recorded error (:1161 `nbErrors++`) and keep
    /// the FIRST one for :2385's -1. Split out from [`Ctxt::record`] because
    /// [`Ctxt::merge_one`] counts WITHOUT the context line (its node is an
    /// ENTITY).
    fn bump(&mut self, e: Error) {
        self.nb_errors += 1;
        if self.first_error.is_none() {
            self.first_error = Some(e);
        }
    }

    /// The print alone — the `__xmlRaiseError` handler half of a record (:1166).
    /// Same handler, same row.
    fn note(&mut self, doc: &Document, node: NodeId, e: &Error) {
        crate::stderr::line(format_args!(
            "{}",
            xinclude_context_line(doc, node, e.verbatim())
        ));
    }

    /// One `xmlXIncludeDoProcess` (:2242-2360): collect and LOAD every include
    /// in document order, then substitute. The C splits the two phases because
    /// the substitution mutates the tree it is walking; keeping the split also
    /// keeps the C's rule that an `<xi:include>`'s OWN children are never
    /// visited (:2262-2270 — the `else if` is skipped when TestNode answers 1).
    ///
    /// DoProcess answers `ret >= 0` ALWAYS: an error never
    /// stops the walk (:1163 only bumps `nbErrors`), so this answers `()` and
    /// the -1 is [`Ctxt`]'s caller's business (`process` checks :2385; the
    /// recursion at :1408 IGNORES the answer — `xmlXIncludeRecurseDoc` is void).
    fn run(&mut self, doc: &mut Document) {
        let Some(tree) = root_element(doc) else {
            return;
        };
        self.run_from(doc, tree);
    }

    /// The walk below `tree`.
    fn run_from(&mut self, doc: &mut Document, tree: NodeId) {
        let mut cur = Some(tree);
        while let Some(c) = cur {
            // :2260 — a STRUCTURAL error makes `xmlXIncludeTestNode` answer 0 (:2198 / :2210), so
            // the element is not expanded and the `else if` arm runs: the walk DESCENDS into its
            // children. Probed — an include-in-include still resolves the inner one
            // (`<xi:include><inc>YES</inc></xi:include>`).
            let include = match self.test_node(doc, c) {
                Ok(b) => b,
                Err(e) => {
                    self.record(doc, c, e);
                    false
                }
            };
            if include {
                if let Some(i) = self.expand(doc, &Place::Own, c) {
                    self.refs[i].replace = true;
                }
            } else if (doc.get(c).kind == NodeKind::Element || doc.get(c).kind == NodeKind::Root)
                && !doc.children(c).is_empty()
            {
                cur = Some(doc.children(c)[0]);
                continue;
            }
            cur = advance(doc, c, tree);
        }
        self.substitute(doc);
    }

    /// `xmlXIncludeTestNode` (:2165-2240) — true when the node is an
    /// `<xi:include>` to expand. It also raises the two structural errors and
    /// sets `legacy` on the first OLD_NS element it sees.
    fn test_node(&mut self, doc: &Document, node: NodeId) -> Result<bool, Error> {
        if doc.get(node).kind != NodeKind::Element {
            return Ok(false);
        }
        let href = match doc.namespace_uri(node) {
            Some(h) => h,
            // `node->ns == NULL` — an element in no namespace is never one.
            None => return Ok(false),
        };
        if href != XINCLUDE_NS && href != XINCLUDE_OLD_NS {
            return Ok(false);
        }
        if href == XINCLUDE_OLD_NS {
            self.legacy = true;
        }
        if doc.get(node).name == "include" {
            let mut nb_fallback = 0;
            for &child in doc.children(node) {
                let c = doc.get(child);
                if c.kind != NodeKind::Element {
                    continue;
                }
                let child_ns = match doc.namespace_uri(child) {
                    Some(h) => h,
                    None => continue,
                };
                if child_ns != XINCLUDE_NS && child_ns != XINCLUDE_OLD_NS {
                    continue;
                }
                if c.name == "include" {
                    return Err(xerr("include has an 'include' child"));
                }
                if c.name == "fallback" {
                    nb_fallback += 1;
                }
            }
            if nb_fallback > 1 {
                return Err(xerr("include has multiple fallback children"));
            }
            return Ok(true);
        }
        if doc.get(node).name == "fallback" {
            // :2214-2226 — a `fallback` outside an `include` is an error.
            let inside = doc.parent(node).is_some_and(|p| {
                doc.get(p).kind == NodeKind::Element
                    && doc.get(p).name == "include"
                    && doc
                        .namespace_uri(p)
                        .is_some_and(|h| h == XINCLUDE_NS || h == XINCLUDE_OLD_NS)
            });
            if !inside {
                return Err(xerr("fallback is not the child of an 'include'"));
            }
        }
        Ok(false)
    }

    /// `xmlXIncludeGetProp` (:199-215). Its first two lookups can NEVER match: `xmlGetNsProp(node,
    /// name, nameSpace)` takes the NAME first (tree.c:6905) and xinclude.c passes the namespace URI
    /// as the name, so it searches for an attribute literally called
    /// "http://www.w3.org/2003/XInclude" in the "href" namespace. The only lookup that ever fires
    /// is the last one, `xmlGetProp` → `xmlHasProp` (tree.c:6778-6790), which compares the
    /// attribute's LOCAL NAME and ignores its namespace — so an unprefixed `href` and an `xi:href`
    /// (or any other prefix) both work. When NO property matches, `xmlHasProp` falls through to the
    /// DTD's attribute-declaration table (:6794-6812) and hands back the declaration's DEFAULT
    /// VALUE — so `<!ATTLIST include href CDATA "inc.xml">` feeds the href even though the
    /// ATTLIST's RAW element name ("include") is not the element's qualified name. Probed
    /// (resolves, exit 0) against `p7.xml`, where the ATTLIST names the element WITH its prefix:
    /// that name never matches the DTD lookup (node->name is the LOCAL name), and the include is
    /// resolved instead by the DTDATTR property insert at parse time — which is why `--novalid`
    /// breaks p7 but not p5.
    fn prop(&self, doc: &Document, node: NodeId, name: &str) -> Option<String> {
        if let Some(attr) = doc.attribute(node, name) {
            return doc.get(attr).value.clone();
        }
        doc.dtd_attr_default(doc.get(node).name.as_str(), name)
    }

    /// `xmlXIncludeExpandNode` (:1855): the entry of [`Ctxt::refs`] for the include `node` of
    /// `place`, which is loaded when it is met for the first time.
    ///
    /// `None` is the C's NULL: a loop, too great a depth, or an include whose attributes make no
    /// sense. A load that failed is an entry without a replacement.
    fn expand(&mut self, doc: &mut Document, place: &Place, node: NodeId) -> Option<usize> {
        // :1859-1866 — `fatalErr` is set by the depth error, and no later include is resolved.
        if self.fatal {
            return None;
        }
        if self.depth >= MAX_DEPTH {
            self.fatal = true;
            let e = xerr("maximum recursion depth exceeded");
            self.record(place.tree(doc), node, e);
            return None;
        }
        let elem = (place.key(), node);
        if let Some(i) = self.refs.iter().position(|r| r.elem == elem) {
            if self.refs[i].expanding {
                self.record(place.tree(doc), node, xerr("inclusion loop detected"));
                return None;
            }
            return Some(i);
        }
        let target = match self.target_of(doc, place, node) {
            Ok(target) => target,
            Err(e) => {
                self.record(place.tree(doc), node, e);
                return None;
            }
        };
        let i = self.refs.len();
        self.refs.push(Ref {
            elem,
            expanding: true,
            replace: false,
            inc: None,
            empty_fb: false,
        });
        self.depth += 1;
        self.load(doc, place, node, &target, i);
        self.depth -= 1;
        self.refs[i].expanding = false;
        Some(i)
    }

    /// `xmlXIncludeAddNode` (:445-600): what the attributes of an include ask for. An error here
    /// means that there is nothing to load, and no fallback is tried.
    fn target_of(&mut self, doc: &Document, place: &Place, node: NodeId) -> Result<Target, Error> {
        let tree = place.tree(doc);
        // :1930-1949 — href (an ABSENT one is the empty string) and parse.
        let href = self.prop(tree, node, "href").unwrap_or_default();
        let xml = match self.prop(tree, node, "parse").as_deref() {
            None | Some("xml") => true,
            Some("text") => false,
            Some(other) => {
                return Err(xerr(format!("invalid value {other} for 'parse'")));
            }
        };
        // :1951 — the `xpointer` attribute; :537-546 — the legacy `href#id`
        // shorthand only stands in when there is NO attribute.
        let xpointer = self.prop(tree, node, "xpointer");
        // :1954-1968 — xmlBuildURI(href, xmlNodeGetBase(doc, cur)), the document
        // URL standing in for a NULL base.
        //
        // :1997-1998 SAVE this base as `ctxt->base` for the whole
        // load, and :1557 hands it to `xmlBuildRelativeURI` at the end of
        // `xmlXIncludeLoadDoc`. [`Ctxt::base_fixup`] needs it, so it is kept.
        //
        // The document is `ctxt->doc` even when the include stands in a resource: its `href` is then
        // resolved against the address of the INCLUDING document when it is tried again.
        //
        // The BYTE road. `xmlNodeGetBase` and `xmlBuildURI` both serialise through `xmlSaveUri`
        // (uri-2.11.9.c:2142), so the URL the loader is handed is the ESCAPED form and it is opened
        // LITERALLY: probed h-20 — the judge opens the file NAMED `a%20b.xml`, while [`build_uri`]
        // handed it `a b.xml`. And the base the merge starts from is the include node's OWN
        // attribute (:1551/:1957), so `sub%5Cx` must survive as `sub%5Cx` and not become the
        // directory `sub/` (probe1.py i-5c: the judge loads `sub/a.xml`, we loaded
        // `sub/sub/a.xml`).
        let base = tree.node_base_with(node, doc.url.as_deref());
        let uri = match base.as_deref() {
            Some(_) => build_uri(&href, base.as_deref()),
            // :1958-1959 — a NULL base (no `xml:base` anywhere, or a chain link
            // that did not parse) resolves the href against the DOCUMENT's URL.
            None => build_uri(&href, doc.url.as_deref()),
        };
        // :1963-1987 — the ESCAPING retry can NEVER succeed: `xmlURIEscape`
        // answers NULL for a string that does not parse (uri-2.11.9.c:1778-1782),
        // and `xmlBuildURI` answers NULL exactly when one side does not parse. So
        // the arm's whole observable is the RECORDED "failed build URL" (:1978),
        // which bumps `nbErrors` and fails the input at :2385 (probe3.py h-space /
        // h-brace / h-pct: rc 6 + EMPTY on both sides).
        let Some(uri) = uri else {
            return Err(xerr("failed build URL"));
        };
        // :1993-2010 — a fragment identifier in the URI.
        let (path, frag) = split_uri_fragment(&uri);
        let frag = frag.map(|frag| uri_unescape(&frag));
        // The rest is written out again, which changes a URI with a scheme: `urn:a:b` is `urn:a%3Ab`.
        let path = save_reference(&path).unwrap_or(path);
        // :544-562 — a fragment in the URI is an error UNLESS `legacy` is set, and then the
        // `xpointer` attribute WINS (:546-550 frees the URI fragment). The non-legacy arm never
        // looks at the attribute: `href="r.xml#id"` WITH an `xpointer` attribute still fails
        // (probed: exit 6 and EMPTY stdout; inp3.xml in the 2001 namespace answers `<p
        // id="id">P</p>`). Pinned by `own/xinclude-doc-frag-newns`. Both errors live in AddNode
        // (:551-562 / :575-580), whose NULL answer keeps LoadNode from running — NO fallback is
        // tried for either shape.
        if frag.is_some() && !self.legacy {
            return Err(xerr(format!(
                "Invalid fragment identifier in URI {uri} use the xpointer attribute"
            )));
        }
        let fragment = if xpointer.is_some() { xpointer } else { frag };
        // :563-580 — a LOCAL include (the URL is the document's own) needs a
        // fragment; :1305-1309 then loads `ctxt->doc` DIRECTLY.
        let local = self.doc_url.as_deref() == Some(path.as_str());
        if local && xml && fragment.as_deref().unwrap_or("").is_empty() {
            return Err(xerr(format!(
                "detected a local recursion with no xpointer in {path}"
            )));
        }
        Ok(Target {
            uri,
            path,
            fragment,
            xml,
            local,
            base,
        })
    }

    /// `xmlXIncludeLoadNode` (:1912-2030): fill in the replacement of entry `i`, from the target or
    /// from the fallback.
    fn load(&mut self, doc: &mut Document, place: &Place, node: NodeId, target: &Target, i: usize) {
        let fragment = target.fragment.as_deref();
        let outcome = if !target.xml {
            // :2004 — parse="text" never looks at the fragment.
            self.load_text(&target.path)
        } else if target.local {
            // :1305-1309 — the document itself, without a parse or an entry in the URL table.
            self.select(
                doc,
                &Place::Own,
                (place, node),
                fragment.unwrap_or_default(),
            )
            .map(|inc| (inc, target.path.clone()))
        } else {
            self.load_doc(doc, (place, node), &target.path, fragment)
        };
        // :2011-2012 — `ret < 0` is the ONLY test LoadNode makes: the fallback is tried whether
        // or not the load RECORDED an error (the recording happened inside LoadDoc/LoadTxt,
        // before the -1). The input and `document()` both answer the fallback's content.
        match outcome {
            Ok((inc, url)) => {
                let mut inc = inc;
                // :1537-1618, the last thing `xmlXIncludeLoadDoc` does; `parse="text"` has no
                // element for it.
                if let Some(inc) = inc.as_mut().filter(|_| target.xml) {
                    inc.url = doc.url.clone();
                    self.base_fixup(place.tree(doc), node, inc, &url, target.base.as_deref());
                }
                self.refs[i].inc = inc.map(Rc::new);
                return;
            }
            Err(LoadFail::Recorded(e)) => self.record(place.tree(doc), node, e),
            Err(LoadFail::Missing) => {}
        }
        if !self.load_fallback(doc, place, node, i) {
            let uri = &target.uri;
            let e = xerr(format!("could not load {uri}, and no fallback was found"));
            self.record(place.tree(doc), node, e);
        }
    }

    /// `xmlXIncludeLoadDoc`'s `xml:base` fixup (:1537-1618), the last thing a successful load does.
    /// It is OBSERVABLE because the serializer prints the attribute: the judge answers `<a
    /// xml:base="sub/a.xml">` where an unported fixup answers `<a>`.
    ///
    /// `base` comes from the include node's OWN `xml:base` attribute (:1551, the
    /// RAW value — probe f18: `xml:base="nodir"` with no '/' still stands), or
    /// from `xmlBuildRelativeURI(URL, ctxt->base)` (:1557) — and a computed base
    /// with NO '/' is dropped (:1562-1566), which is why a SAME-DIRECTORY
    /// resource gets nothing.
    ///
    /// The loop (:1570-1615) walks the replacement list. Those nodes are still
    /// DETACHED here — the substitution is :2312, later — so `xmlNodeGetBase`
    /// (:1574) sees the element's OWN `xml:base` and nothing else, and
    /// `node->doc->URL` (:1584) is the INCLUDING document's URL. An element
    /// whose base IS that URL gets `base` outright (:1584-1585, probes f1/f3/
    /// f10/f12/f13); one that already carries an `xml:base` attribute has it
    /// REBUILT against `base` (:1591-1606, probe f4: `own/x.xml` + `sub/own.xml`
    /// → `sub/own/x.xml`). A NON-element entry (a `parse="text"` node, or an
    /// XPointer that selected text or a comment) is skipped (:1572-1573).
    ///
    /// Neither `XML_PARSE_NOBASEFIX` gate (:1540-1542) is modelled: no xsltproc
    /// option sets the flag, and our [`ParseOptions`] has no such bit.
    fn base_fixup(
        &mut self,
        tree: &Document,
        elem: NodeId,
        inc: &mut Document,
        uri: &str,
        ctx_base: Option<&str>,
    ) {
        let mut base = tree.xml_base(elem);
        if base.is_none() {
            // :1557-1567 — the relative URI, and the '/' test.
            match build_relative_uri(uri, ctx_base) {
                // :1558-1560 — the RECORDED error; `base` stays NULL so the loop
                // is skipped. LoadDoc still answers 0 (:1616 `ret = 0` runs
                // after the fixup block), so NO fallback is tried for this shape
                // — nbErrors > 0 is what fails the input (:2385).
                None => {
                    self.record(
                        tree,
                        elem,
                        xerr(format!("trying to build relative URI from {uri}")),
                    );
                    return;
                }
                // :1562-1566 — "if the URI doesn't contain a slash, it's not
                // relative".
                Some(cur) if cur.contains('/') => base = Some(cur),
                Some(_) => {}
            }
        }
        let Some(base) = base else {
            return;
        };
        for node in inc.children(inc.root()).to_vec() {
            if inc.get(node).kind != NodeKind::Element {
                continue; // :1572-1573
            }
            // :1574 — `xmlNodeGetBase`, on the BYTE road too:
            // the value is only compared against `doc->URL` and tested for NULL,
            // but an escape in the node's OWN attribute changes which of the two
            // arms :1576-1606 takes.
            let cur_base = inc.node_base(node);
            if cur_base.is_none() || cur_base.as_deref() == inc.url.as_deref() {
                // :1576-1577 (no base at all) and :1584-1585 (the document's own
                // URL — the usual case for a detached copy).
                inc.node_set_base(node, &base);
            } else if let Some(xml_base) = inc.xml_base(node) {
                // :1591-1606 — rebuild the attribute it already carries.
                // The BYTE road — xmlBuildURI serialises the
                // merged bytes (uri-2.11.9.c:2142), so an escape that decodes
                // to a byte a String cannot hold survives as its own %XX
                // instead of becoming U+FFFD.
                match build_uri(&xml_base, Some(&base)) {
                    Some(rel) => inc.node_set_base(node, &rel),
                    // :1598-1603 — xmlBuildURI answered NULL: the RECORDED
                    // error, and the walk goes on to the next node (:1614).
                    None => self.record(
                        tree,
                        elem,
                        xerr(format!("trying to rebuild base from {xml_base}")),
                    ),
                }
            }
            // :1586-1609 — an element with a base from an ANCESTOR and no
            // `xml:base` attribute of its own is left alone.
        }
    }

    /// `xmlXIncludeLoadFallback` (:1811-1838) and the search for the fallback (:2013-2030): the
    /// FIRST one supplies the replacement, and nothing else inside the include counts.
    ///
    /// `false` when there is none, or when copying it recorded a NEW error. What was copied until
    /// then is the replacement all the same.
    fn load_fallback(&mut self, doc: &mut Document, place: &Place, node: NodeId, i: usize) -> bool {
        let tree = place.tree(doc);
        let mut children = tree.children(node).iter().copied();
        let Some(fallback) = children.find(|&c| is_fallback(tree, c)) else {
            return false;
        };
        let old_errors = self.nb_errors;
        let mut inc = Document::new();
        let root = inc.root();
        let complete = tree
            .children(fallback)
            .to_vec()
            .into_iter()
            .all(|child| self.copy_node(doc, place, child, &mut inc, root));
        if complete && !inc.children(root).is_empty() {
            self.refs[i].inc = Some(Rc::new(inc));
        } else if self.nb_errors == old_errors {
            self.refs[i].empty_fb = true;
        }
        self.nb_errors == old_errors
    }

    /// `xmlXIncludeCopyNode` (:661-750): append a copy of `node`, which stands in `place`, to
    /// `parent` in `out`, with the replacements of the includes in it. `false` when an include can't
    /// be expanded at all: the caller drops the whole copy then.
    fn copy_node(
        &mut self,
        doc: &mut Document,
        place: &Place,
        node: NodeId,
        out: &mut Document,
        parent: NodeId,
    ) -> bool {
        let tree = place.tree(doc);
        if is_include(tree, node) {
            let Some(i) = self.expand(doc, place, node) else {
                return false;
            };
            if let Some(inc) = self.refs[i].inc.clone() {
                for &child in inc.children(inc.root()) {
                    inc.copy_into(child, out, parent);
                }
            }
            return true;
        }
        if tree.get(node).kind != NodeKind::Element {
            tree.copy_into(node, out, parent);
            return true;
        }
        let copy = tree.copy_element_only(node, out, parent);
        let children = tree.children(node).to_vec();
        children
            .into_iter()
            .all(|child| self.copy_node(doc, place, child, out, copy))
    }

    /// `xmlXIncludeLoadDoc` (:1260-1546) — the URL table, the resource load, the
    /// recursion into it (:1408-1418) and then either the whole-document
    /// replacement or the XPointer road over the RECURSED resource.
    /// The replacement list AND the URL the `xml:base` fixup must use: :1384-1387
    /// REPLACES `URL` with `doc->URL` before it (:1557), and under `--path` that
    /// is the candidate the loader opened.
    /// `elem` is the `<xi:include>` element, with its place, that the C records a bad selection
    /// against (:1499 `xmlXIncludeErr(ctxt, ref->elem, ...)`).
    fn load_doc(
        &mut self,
        doc: &mut Document,
        elem: (&Place, NodeId),
        uri: &str,
        fragment: Option<&str>,
    ) -> Result<(Option<Document>, String), LoadFail> {
        // :1313-1329 — a resource is parsed and its own includes are resolved ONCE; a hit goes
        // straight to `loaded:`.
        let slot = self.urls.iter().position(|s| s.url == uri);
        if slot.is_some_and(|i| self.urls[i].expanding) {
            return Err(LoadFail::Recorded(xerr("inclusion loop detected")));
        }
        let slot = slot.unwrap_or_else(|| self.load_resource(doc, uri));
        let Some(res) = self.urls[slot].doc.clone() else {
            // :1394 + :425-433 — a resource that could not be read or is not
            // well-formed. NO error is recorded here, so :2013 tries a fallback.
            return Err(LoadFail::Missing);
        };
        // :1384-1387 — the URL the fixup sees is the document's OWN. A parsed
        // resource always carries one (`parse_at` was handed the name).
        let url = res.url.clone().unwrap_or_default();
        let inc = match fragment {
            // :1421-1432 — the replacement is the resource's ROOT element,
            // copied extended into the target document. No root element leaves
            // `inc` NULL and :2312 skips the substitution.
            None => root_element(&res).map(|root| {
                let mut inc = Document::new();
                res.deep_copy_into(root, &mut inc);
                inc
            }),
            Some(frag) => self.select(doc, &Place::Resource(slot, res), elem, frag)?,
        };
        Ok((inc, url))
    }

    /// Parse the resource `uri`, resolve its own includes and enter it into the URL table, also when
    /// it can't be read (:1355-1374). The answer is its index there.
    fn load_resource(&mut self, doc: &mut Document, uri: &str) -> usize {
        let slot = self.urls.len();
        self.urls.push(UrlSlot {
            url: uri.to_string(),
            expanding: true,
            doc: None,
        });
        if let Some(mut res) = self.parse_resource(uri) {
            // :1392 — before the recursion. A RECORDED mismatch (:1183) does NOT fail the load:
            // `xmlXIncludeMergeEntities` answers 0 whatever the scan recorded (:1199-1247), and
            // :2385 is what fails the input at the END of the pass.
            self.merge_entities(doc, &res);
            // :611-640 — `ctxt->doc` and `ctxt->incTab` are the resource's for the recursion.
            // `xmlXIncludeRecurseDoc` is VOID (:610-612): the resource's root is copied even when
            // the recursion recorded errors (probed).
            let outer_url = std::mem::replace(&mut self.doc_url, res.url.clone());
            let outer_refs = std::mem::take(&mut self.refs);
            self.run(&mut res);
            self.refs = outer_refs;
            self.doc_url = outer_url;
            self.urls[slot].doc = Some(Rc::new(res));
        }
        self.urls[slot].expanding = false;
        slot
    }

    /// `xmlXIncludeLoadTxt` (:1638-1811) — the resource's RAW bytes as one text
    /// node. No parser, no DTD, no well-formedness check; every byte must be a
    /// valid `IS_CHAR` code point (:1755-1770), which a UTF-16 resource fails.
    fn load_text(&mut self, uri: &str) -> Result<(Option<Document>, String), LoadFail> {
        // :1650-1655 — an empty URL.
        if uri.is_empty() {
            return Err(LoadFail::Recorded(xerr(
                "text serialization of document not available",
            )));
        }
        if let Some((_, text)) = self.texts.iter().find(|(known, _)| known == uri) {
            return Ok((Some(text_document(text)), String::new()));
        }
        // :1725 `xmlLoadExternalEntity(URL, NULL, pctxt)`
        // reaches the SAME process-wide loader as every other road, so the
        // resolution hook runs here too and a catalog can REPLACE the file
        // `parse="text"` reads. The rows below keep the ORIGINAL uri (the C
        // loader prints its own URL param, xsltproc.c:189-197).
        // The road's id is NULL (:1725 hands `xmlLoadExternalEntity(URL, NULL, pctxt)`).
        let bytes = match open_resource(Some(not_stdin(uri)), None, false) {
            // :1663 + :425-433 — no such resource: no error is recorded, so a
            // fallback is tried (probe p7 answers the fallback and exits 0).
            //
            // :1725 `xmlLoadExternalEntity(URL, NULL, pctxt)` runs the SAME process-wide
            // loader, so a resource it cannot open leaves xsltproc's fallback rows BEFORE
            // anything else (probed: the warning row, then the XInclude line). They are printed
            // EVEN WHEN a fallback rescues the include (`fb-ok` exits 0 and still prints the
            // row).
            None => {
                for row in xinclude_load_failure(not_stdin(uri)) {
                    crate::stderr::line(format_args!("{row}"));
                }
                return Err(LoadFail::Missing);
            }
            Some(b) => b,
        };
        let text = std::str::from_utf8(&bytes.bytes)
            .map_err(|_| LoadFail::Recorded(xerr(format!("{uri} contains invalid char"))))?;
        if !text.chars().all(is_char) {
            return Err(LoadFail::Recorded(xerr(format!(
                "{uri} contains invalid char"
            ))));
        }
        self.texts.push((uri.to_string(), text.to_string()));
        Ok((Some(text_document(text)), String::new()))
    }

    /// `xmlXIncludeParseFile` (:376-437) — read and parse one resource. The C
    /// parses with `ctxt->parseFlags | XML_PARSE_DTDLOAD`, and xsltproc hands
    /// `XSLT_PARSE_OPTIONS` (:342-361), which already carries DTDLOAD; a
    /// resource that is not well-formed yields NULL (:425-433).
    fn parse_resource(&self, uri: &str) -> Option<Document> {
        // :1384-1387: a resource the external-entity loader found under
        // a `--path` entry carries the CANDIDATE as its URL, so the `xml:base`
        // fixup below emits that name (probed: the judge answers
        // `<inc xml:base="res/missing.xml">`). Without `--path` the two names are
        // the same string and nothing changes.
        //
        // :1350 `xmlXIncludeParseFile` → :425-433: the loader could not OPEN the resource, so
        // xsltproc's own fallback rows land on stderr before the XInclude line. A resource that
        // opens but is NOT well-formed takes the other arm — libxml2's `parser error :` block,
        // which is not printed yet (probe4.py `malformed` / `empty-file` print NO loader row) — so
        // the rows belong to the READ, not to the `None`. :411 `xmlLoadExternalEntity(URL, NULL,
        // pctxt)`: the resolution hook (xmlIO.c:3852) runs on the href with the ID NULL, so a
        // catalog can REPLACE the file a whole-document include parses. Only the name the read
        // OPENS changes — the URL table, the loop flag and the rows below keep the href as
        // resolved. The road's id is NULL (:411 hands `xmlLoadExternalEntity(URL, NULL, pctxt)`).
        let Some(Opened { name, bytes, .. }) = open_resource(Some(not_stdin(uri)), None, false)
        else {
            for row in xinclude_load_failure(not_stdin(uri)) {
                crate::stderr::line(format_args!("{row}"));
            }
            return None;
        };
        // :405 `xmlCtxtUseOptions(pctxt, ctxt->parseFlags | XML_PARSE_DTDLOAD)`. `parseFlags` is
        // what the CALLER passed: the input road hands `XSLT_PARSE_OPTIONS` (xsltproc.c:349), the
        // `document()` road hands `ctxt->parserOptions` (documents.c:332) — the CLI's set. So
        // `--novalid` / `--nodtdattr` drop an ATTLIST default on an included resource there but not
        // on the input road (probe inp1.xml). DTDLOAD is always ORed back in (:405).
        let mut opts = self.parse_opts;
        opts.dtdload = true;
        // libxml2's `parser error :` block belongs to the PARSE, so it is printed HERE, through the
        // pipeline's own sink, and the resource still answers `None` (:425-433 frees the partial
        // tree). PROBED X1-X4: the block lands BEFORE the `element include: XInclude error : could
        // not load …` row the caller records, and a resource included TWICE parses TWICE (no
        // cache), so the block prints once per include.
        match parse_at(&bytes, Some(&name), opts) {
            Ok(d) => Some(d),
            Err(Error::XmlBlock(_code, block)) => {
                crate::pipeline::report(&block);
                None
            }
            Err(_) => None,
        }
    }

    /// `xmlXIncludeMergeEntities` (:1199-1247): the resource's entity declarations are merged into
    /// the INCLUDING document's tables, so `unparsed-entity-uri()` over the input can see an entity
    /// the resource declared (probed: the judge answers the resource's resolved `pic.png` URI where
    /// an unsubstituted table answers "").
    ///
    /// Two gates decide what is scanned:
    /// * :1207 — a resource with NO internal subset contributes nothing. Our model
    ///   has no separate subset node, so [`crate::tree::Document::has_int_subset`]
    ///   carries it: libxml2 creates `doc->intSubset` for EVERY DOCTYPE
    ///   (parser.c:8311-8313 → SAX2.c:350), `[...]` or not.
    /// * :1236-1246 — the EXTERNAL subset is scanned only when BOTH identifiers
    ///   differ (`!xmlStrEqual(target->ExternalID, source->ExternalID) &&
    ///   !xmlStrEqual(target->SystemID, source->SystemID)`), and `xmlStrEqual`
    ///   answers 1 for two NULLs — so a document with no DOCTYPE (or with a
    ///   PUBLIC-only one) NEVER takes a resource's external-subset entities
    ///   (probes e6/e7: uri stays empty), while two different SYSTEM ids do.
    ///
    /// The TWO tables are scanned one after the other, exactly
    /// like the C (:1220-1229 then :1230-1245). libxml2 hashes a declaration into
    /// `intSubset->entities` or `extSubset->entities` by `ctxt->inSubset`
    /// (SAX2.c:640-661), so a name declared in BOTH subsets sits in both and the
    /// second scan FINDS the entry the first one added — the two declarations are
    /// then compared (:1150-1168) and an unparsed mismatch is recorded (:1183).
    /// Our [`Document::entities`] is the merged first-wins map, so the FIRST scan
    /// keeps its current shape (a name whose winner is external is not in the
    /// internal table; a name declared in both keeps its INTERNAL declaration),
    /// while the second scan walks [`Document::ext_entities`], the external
    /// subset's own table, which still holds the shadowed declaration.
    /// The scan answers NOTHING: `xmlXIncludeMergeEntities`
    /// returns 0 whatever the hash callback recorded (:1199-1247), so the load
    /// that called it goes on (recursion + copy) and :2385 is what fails the
    /// input at the END of the pass.
    fn merge_entities(&mut self, doc: &mut Document, res: &Document) {
        if !res.has_int_subset {
            return;
        }
        // :1209-1219 — a document without a DTD gets one.
        doc.has_int_subset = true;
        for (name, decl) in &res.entities {
            if !res.ext_entity_names.contains(name) {
                self.merge_one(doc, res, name, decl);
            }
        }
        if let Some(ref src) = res.ext_ids {
            let (t_ext, t_sys) = &doc.int_ids;
            let (s_ext, s_sys) = (&src.0, &src.1);
            if t_ext != s_ext && t_sys != s_sys {
                for (name, decl) in &res.ext_entities {
                    self.merge_one(doc, res, name, decl);
                }
            }
        }
    }

    /// `xmlXIncludeMergeEntity` (:1129-1187) for one declaration: `xmlAddDocEntity`
    /// takes it when the name is new, and when it is already there the two
    /// definitions are compared (:1149-1168). A mismatch is an error only for an
    /// UNPARSED entity — :1170-1186 returns for every other type — and the error
    /// is RECORDED (`nbErrors++`, :1183); the record no longer
    /// fails the load (the merge answers 0, :1246), it only feeds :2385 (probes
    /// e3/e4: exit 6 and EMPTY stdout; e5 — two different INTERNAL declarations
    /// — stays silent).
    fn merge_one(&mut self, doc: &mut Document, res: &Document, name: &str, decl: &EntityDecl) {
        let Some(shape) = entity_shape(decl) else {
            // Parameter entities live in `dtd->pentities` (entities.c:262-266),
            // which the merge never scans.
            return;
        };
        match doc.entities.get(name) {
            None => {
                // `xmlAddEntity` also refuses the five PREDEFINED names
                // (entities.c:219-256): the insert answers NULL, `xmlGetDocEntity`
                // does not find them either (they are not in a subset table), so
                // NOTHING is added and nothing is compared.
                if is_predefined(name) {
                    return;
                }
                // :1145-1147 — the new entity keeps the RESOURCE's resolved URI
                // (`ret->URI = xmlStrdup(ent->URI)`), not one re-resolved against
                // the target.
                doc.entities.insert(name.to_string(), decl.clone());
            }
            Some(prev) => {
                let Some(prev_shape) = entity_shape(prev) else {
                    return;
                };
                if !definitions_match(&shape, &prev_shape)
                    && matches!(shape, EntShape::ExternalUnparsed { .. })
                {
                    // The C hands the entity over as the node of the error (:1183). It is in the
                    // included document, and no element is around it, so there is no line.
                    let msg = format!("mismatch in redefinition of entity {name}");
                    let place = res.url.as_deref().map(|url| format!("{url}:-1: "));
                    let place = place.unwrap_or_default();
                    crate::stderr::line(format_args!("{place}XInclude error : {msg}"));
                    self.bump(xerr(msg));
                }
            }
        }
    }

    /// `xmlXIncludeIncludeNode` (:2064-2160) minus the marker nodes: the
    /// multi-root check, then the replacement list takes the element's slot.
    ///
    /// DoProcess's second phase (:2305-2320) IGNORES
    /// IncludeNode's answer, so a multi-root refusal records and the loop
    /// carries on to the next ref; the walk no longer stops here.
    fn substitute(&mut self, doc: &mut Document) {
        for i in 0..self.refs.len() {
            if !self.refs[i].replace {
                continue;
            }
            let elem = self.refs[i].elem.1;
            let mut list = Vec::new();
            match self.refs[i].inc.take() {
                Some(inc) => {
                    let children = inc.children(inc.root());
                    let is_element = |n: &&NodeId| inc.get(**n).kind == NodeKind::Element;
                    // :2085-2100 — the include's parent is not an ELEMENT (it is the document node)
                    // and the list carries MORE than one element. 2.11.9 does not complain about
                    // zero. The element STAYS (probed: the root include is visible).
                    let parent = doc.parent(elem);
                    let at_root = parent.is_none_or(|p| doc.get(p).kind != NodeKind::Element);
                    if at_root && children.iter().filter(is_element).count() > 1 {
                        let e = xerr("XInclude error: would result in multiple root nodes");
                        self.record(doc, elem, e);
                        continue;
                    }
                    for &child in children {
                        list.push(inc.copy_detached_into(child, doc));
                    }
                }
                // :2312 — a NULL `inc` leaves the element in the tree, but for an empty fallback.
                None if !self.refs[i].empty_fb => continue,
                None => {}
            }
            doc.replace_with(elem, list);
        }
    }

    /// `xmlXIncludeLoadDoc`'s XPointer road (:1440-1533): evaluate the fragment over
    /// `tree` and copy what it selects into `doc`, in order.
    ///
    /// An EMPTY selection splits in TWO, and the split is OBSERVABLE (not just the stderr text).
    /// The C records "XPointer evaluation failed" ONLY when `xmlXPtrEval` answers NULL
    /// (:1444-1450): a syntax error, an unknown scheme, or a FullXPtr whose parts all fail to win
    /// (its cleanup drains the value stack). A BARE NAME / child sequence that selects nothing
    /// instead leaves a VALID EMPTY node-set, so :1467-1472 takes the silent `goto error` and
    /// records NOTHING. With a `<xi:fallback>`, a recorded error still fails the pass at :2385
    /// (`nbErrors > 0` → rc 6, EMPTY stdout) while an unrecorded one lets the fallback answer rc 0
    /// — probed `bare-fb` (judge rc 0 + the fallback, our old side rc 6). So `xptr_null` picks the
    /// arm: [`LoadFail::Recorded`] records the message, [`LoadFail::Missing`] records none and both
    /// try the fallback (:2011-2012).
    ///
    /// A NON-EMPTY selection whose entries are BAD is a THIRD shape: the C's loop (:1482-1529)
    /// NULLs each one, records it against `ref->elem` (:1499/:1506/:1521) and CARRIES ON,
    /// `CopyXPointer` (:1531) copies whatever survived and `ret = 0` (:1619) runs EVEN when every
    /// entry was NULLed. So LoadNode (:2011) sees `ret >= 0`, tries NO fallback, and :2289 (`inc ==
    /// NULL` with `emptyFb` 0) leaves the element in the tree. Probed on the `document()` road —
    /// `--xinclude` with a CLEAN input, so :343-358 does not skip it and documents.c:378-382 drops
    /// the -1: d1a (`xpointer(//q/@*)`, a fallback present) — the judge KEEPS `<xi:include
    /// …><xi:fallback>FB</xi:fallback></xi:include>`; d1b (`xpointer(//q/@*|//q)`) — the judge
    /// copies the GOOD node `<q id="qid">Q</q>`. We answered `FB` on both: wrong STDOUT, same exit
    /// 0 and same stderr row.
    ///
    /// `elem` is the `<xi:include>` element every record names, with its place.
    fn select(
        &mut self,
        doc: &mut Document,
        place: &Place,
        elem: (&Place, NodeId),
        frag: &str,
    ) -> Result<Option<Document>, LoadFail> {
        // The cascade's raises print FIRST: libxml2 makes them inside `xmlXPtrEval`
        // (xinclude-2.11.9.c:1443), which runs before the `xptr == NULL` check (:1444-1450) and
        // before any `xmlXIncludeErr`. They print whether the selection is EMPTY or not — an
        // `XML_XPTR_UNKNOWN_SCHEME` part does not break the cascade (:1126-1128), so a later part
        // can still succeed (probed: one line, rc 0).
        let (refs, raises, xptr_null) = crate::runtime::xptr_over(place.tree(doc), frag);
        crate::xpointer::print_raises(&raises);
        if refs.is_empty() {
            if xptr_null {
                return Err(LoadFail::Recorded(xerr(format!(
                    "XPointer evaluation failed: #{frag}"
                ))));
            }
            // :1467-1472 — a valid EMPTY node-set: `goto error` with NO message, so
            // nothing is recorded and the fallback is tried (:2013-2030).
            return Err(LoadFail::Missing);
        }
        let mut nodes = Vec::new();
        for r in refs {
            // :1486-1528 — a BAD entry is NULLed (`set->nodeTab[i] = NULL`) and the
            // loop goes on to the next one; the record is made HERE, against the
            // INCLUDE element, and the copy is skipped.
            match checked_node(place.tree(doc), r, frag) {
                Ok(node) => nodes.push(node),
                Err(e) => self.record(elem.0.tree(doc), elem.1, e),
            }
        }
        // :1014-1065 — one node without a copy, such as an include that failed, and there is no
        // replacement at all.
        let mut inc = Document::new();
        let root = inc.root();
        for node in nodes {
            let before = inc.children(root).len();
            if !self.copy_node(doc, place, node, &mut inc, root)
                || inc.children(root).len() == before
            {
                return Ok(None);
            }
        }
        Ok((!inc.children(root).is_empty()).then_some(inc))
    }
}

/// What an include asks for.
struct Target {
    /// The address with its fragment, for messages.
    uri: String,
    /// The address of the resource.
    path: String,
    /// The XPointer.
    fragment: Option<String>,
    /// `parse="xml"`.
    xml: bool,
    /// The resource is the document itself.
    local: bool,
    /// `ctxt->base`: the base address at the include.
    base: Option<String>,
}

/// :2013-2030 — the child that supplies a fallback: an ELEMENT in either
/// XInclude namespace named `fallback`. Anything else (a `<fb>` in another
/// namespace, probe p22; text; a comment) is not one, so the include reports
/// "no fallback was found".
fn is_fallback(doc: &Document, node: NodeId) -> bool {
    let n = doc.get(node);
    if n.kind != NodeKind::Element || n.name != "fallback" {
        return false;
    }
    doc.namespace_uri(node)
        .is_some_and(|h| h == XINCLUDE_NS || h == XINCLUDE_OLD_NS)
}

/// :673-679 — the child `xmlXIncludeCopyNode` expands instead of copying: an
/// ELEMENT in either XInclude namespace named `include`. NOT `test_node`, which
/// the C never runs on a fallback's children (the traversal skips an
/// `<xi:include>`'s own children, :2262-2270), so the include-in-include and
/// multiple-fallback errors do not fire here.
fn is_include(doc: &Document, node: NodeId) -> bool {
    let n = doc.get(node);
    if n.kind != NodeKind::Element || n.name != "include" {
        return false;
    }
    doc.namespace_uri(node)
        .is_some_and(|h| h == XINCLUDE_NS || h == XINCLUDE_OLD_NS)
}

/// :1465-1530 — the per-node type check. The C NULLs a bad entry, records it and
/// CARRIES ON (:1498-1527), and ANY error makes the whole pass answer -1 at the
/// END (:2380-2395) — [`Ctxt::select`] records each one as it goes.
/// `XML_DOCUMENT_NODE` becomes its ROOT element in
/// `xmlXIncludeCopyXPointer` (:1027-1036); the declaration/DTD kinds have no
/// node in our tree, and XPath 1.0 cannot select a namespace node, so those two
/// arms are unreachable — kept because the C names them.
fn checked_node(tree: &Document, node: NodeId, frag: &str) -> Result<NodeId, Error> {
    match tree.get(node).kind {
        NodeKind::Element | NodeKind::Text | NodeKind::Comment | NodeKind::Pi => Ok(node),
        NodeKind::Root => root_element(tree).ok_or_else(|| xerr("document without root")),
        NodeKind::Attribute => Err(xerr(format!("XPointer selects an attribute: #{frag}"))),
        NodeKind::Namespace => Err(xerr(format!("XPointer selects a namespace: #{frag}"))),
        NodeKind::EntityRef => Err(xerr("invalid node type in XPtr result")),
    }
}

/// The traversal's "next node" step (:2272-2285): the next sibling, else the
/// parent, stopping AT `tree` (the C's `while (cur != NULL && cur != tree)`).
fn advance(doc: &Document, cur: NodeId, tree: NodeId) -> Option<NodeId> {
    let mut walk = cur;
    loop {
        if walk == tree {
            return None;
        }
        if let Some(next) = doc.next_sibling(walk) {
            return Some(next);
        }
        walk = doc.parent(walk)?;
    }
}

#[cfg(test)]
mod tests;
