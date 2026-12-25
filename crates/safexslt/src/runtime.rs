//! The run of a stylesheet: libxslt's transform.c.
//!
//! [`apply_stylesheet`] is `xsltApplyStylesheetInternal` (transform.c:5815): it makes the
//! [`TransformContext`], evaluates parameters and global variables, processes the document node and
//! returns the result tree. Saving it is the caller's job. This file holds the context, the loop over
//! templates and the built-in rules; the instructions and functions live in the submodules.
//!
//! How the main pieces map to the C:
//!
//! * [`TransformContext::process_one_node`] is `xsltProcessOneNode` (:2115): the template that
//!   matches, or the built-in rules.
//! * [`TransformContext::apply_xslt_template`] is `xsltApplyXSLTTemplate` (:3069): parameters, the
//!   depth checks and the body.
//! * [`TransformContext::apply_sequence_constructor`] is the body loop (:2733-2979), in the form
//!   libxslt has when `XSLT_REFACTORED` is not defined.
//! * [`TransformContext::default_process_one_node`] is `xsltDefaultProcessOneNode` (:1896). For text,
//!   comments and processing instructions the template lookup runs first and still sees the PARENT's
//!   position and size (:2041, :2075).
//! * [`TransformContext::apply_templates`] is `xsltApplyTemplates` (:4825). `select` sees the caller's
//!   position and size, because the list's own size is set after it was evaluated (:5081).
//! * [`TransformContext::call_template`] is `xsltCallTemplate` (:4722). The values of `xsl:with-param`
//!   are computed in the caller's context, before the template starts.
//! * [`TransformContext::value_of`] is `xsltValueOf` (:4513).
//!
//! Result tree fragments: a variable without `select` runs its body into a document of its own, and
//! its value is the node-set that holds that document's root (`xsltEvalVariable`, variables.c:945-997).
//! The fragment is reused once the variable leaves its scope (`xsltReleaseRVT`, :350-402); those of
//! global variables stay for the whole run (:1181, :1208). Every walk goes through a view of the input
//! AND the fragments, because `exsl:node-set` can make a fragment's nodes the ones being processed.
//!
//! Instructions are checked before the run starts, in every template body and every global variable,
//! because libxslt compiles them while it loads the stylesheet (preproc.c, xslt.c:4904): a `select`
//! that does not parse rejects the stylesheet even when the template is never used.
//!
//! Errors: `xsltTransformError` marks the run as failed or stopped, and
//! `xsltApplyStylesheetInternal` then drops the result (:6173). What was already written to other
//! files stays, so [`Err`] is only returned at once where nobody can see the difference; see
//! [`errors`].

pub use host_calls::{HostParam, report_xpath_error, variables_of};

mod attribute_sets;
mod compiled_bodies;
mod copying;
mod document_function;
mod errors;
mod exslt_functions;
mod fragments;
mod func_elements;
mod functions;
mod globals;
mod host_calls;
mod instructions;
mod keys;
mod levels;
mod no_document;
mod numbering;
mod output_documents;
mod result_nodes;
mod run;
mod sequence;
mod sort;
mod templates;
mod variables;

pub(crate) use attribute_sets::*;
pub use compiled_bodies::*;
use copying::*;
pub use document_function::*;
use errors::*;
// The HOST handler sink the capi installs per run (the CLI never does, so its
// stderr bytes are unchanged), and the xsltTransformError emit every logged
// line rides — including the security refusals (security.c:302-303).
pub use errors::{
    BareLine, BareSink, ErrorSink, LogCall, ParserError, emit_transform_error, install_bare_sink,
    install_log_sink,
};
pub(crate) use errors::{
    bare_generic_line, current_bare_sink, emit_log_entry, emit_xpath_block, report_without_context,
};
use exslt_functions::*;
use func_elements::*;
use functions::*;
pub use globals::*;
pub(crate) use instructions::*;
use keys::*;
use output_documents::*;
pub use run::*;
use sort::*;
// The HOST ABI's raw sort key (xsltComputeSortResult's answer shape) — the capi
// matches on it to stamp a libxml2 _xmlXPathObject by hand.
pub use levels::sorted_order;
pub use sort::{HostSortForm, HostSortHook, HostSortKey, SortAttribute, install_sort_hook};
use templates::*;
use variables::*;

use std::collections::{BTreeMap, HashMap};

use crate::attrvt::{
    Avt, compile as compile_avt, eval_attr_value_template, eval_template, is_extension_element,
};
use crate::collate::{CaseOrder, Collation};
use crate::compile::QNameSite;
use crate::compile::{
    CompileDiag, DecimalFormat, DiagSeverity, DiagSink, FuncDef, GlobalVar, KeyDef, RootKind,
    Stylesheet, TopLevelKind, XSLT_NS, chain_elem_space_stripped, chain_needs_space_handling,
    cns_prop, compile_diag_lines, diag_at, diag_at_url, has_parent, in_func_def,
    inherited_namespaces, is_blank, is_module_element, is_xslt_elem, name_only_attr, plain_attr,
    unbound_prefix_line, validate_qname,
};
use crate::lookup::{MatchedTemplate, find_template, get_template_keys};
use crate::matcher::KeyResolver;
use crate::numbers::{
    CompiledNumber, compile_number, format_number_conversion, get_any_level_keys,
    get_multiple_level_keys, insert_numbers, tokenize_format,
};
use crate::parse::parser::{HostSecHook, SecAsk, SecurityPrefs, compute_filename_with_base};
use crate::pipeline::{doc_elem_html_doctype, html_root_detected};
use crate::serialize::{
    HtmlSaveOptions, SaveOptions, html_set_meta_encoding, serialize_document, serialize_html,
    serialize_text, transcode_file,
};
use crate::templates::{TemplateRegistry, get_qname_uri};
use crate::tree::{Document, Node, NodeId, NodeKind};
use crate::xpointer::{
    Body, Host, XptrRaise, compile_raise, eval_fragment_reported, eval_raise, get_nth_child,
    print_raises,
};
use crate::{Before, Error, Param};
use safexslt_xpath::ast::Expr;
use safexslt_xpath::eval::{
    Context, EngineLog, EvalError, Evaluator, FnResolver, FnState, Kind, MapResolver, NsScope,
    PatternErrorSink, PatternNodes, PatternStopSink, PrefixResolver, SelectedNodes, Tree,
    TreeRegistry, TreeSet, VarResolver, XML_NAMESPACE_URI, XsltFunction, cmp_nodes,
    compiled_op_depth, compiled_test_depth,
};
use safexslt_xpath::mode::fixed;
use safexslt_xpath::parser;
use safexslt_xpath::value::{
    DocId, NodeHashSet, NodeMap, NodeRef, PRIMARY_DOC, Value, format_number, parse_number,
};
use std::cell::{Cell, RefCell};
use std::cmp::Ordering;
use std::rc::Rc;
use std::sync::Arc;

use crate::locks::LockAnyway;

/// `xsltMaxDepth` (transform.c:72): the default maximum number of nested
/// template calls. `xsltproc --maxdepth` overrides it; the field is
/// public so tests can lower it.
const MAX_TEMPLATE_DEPTH: usize = 3000;

/// `sizeof(numarray)/sizeof(numarray[0])` (numbers.c:833-834) — the
/// `level="multiple"` amount cap (the C's `double numarray[1024]`).
const MAX_NUMBERS: usize = 1024;

/// The 9 XSLT functions libxslt registers UNPREFIXED into every transform's
/// XPath context (`xsltRegisterAllFunctions`, functions.c:1092-1108, invoked by
/// the `XSLT_REGISTER_VARIABLE_LOOKUP` macro, variables.h:33). `function-available()`
/// finds them for an unprefixed lookup. Probed F2/F13/F14/F15 → true.
const XSLT_FUNCTIONS: &[&str] = &[
    "current",
    "document",
    "key",
    "unparsed-entity-uri",
    "format-number",
    "generate-id",
    "system-property",
    "element-available",
    "function-available",
];

/// libxml2's 27 core XPath functions, registered unprefixed into every context
/// (`xmlXPathRegisterAllFunctions`, xpath.c:14658-14710). `function-available()`
/// finds them for an unprefixed lookup (probed F1/F16/F17 → true). These are the
/// same names the evaluator's `eval_function` dispatch implements.
const CORE_FUNCTIONS: &[&str] = &[
    "boolean",
    "ceiling",
    "count",
    "concat",
    "contains",
    "id",
    "false",
    "floor",
    "last",
    "lang",
    "local-name",
    "not",
    "name",
    "namespace-uri",
    "normalize-space",
    "number",
    "position",
    "round",
    "string",
    "string-length",
    "starts-with",
    "substring",
    "substring-before",
    "substring-after",
    "sum",
    "true",
    "translate",
];

/// The 24 XSLT instruction elements libxslt registers into EVERY transform
/// context's extension-element table (`xsltRegisterAllElement`, transform.c:6396,
/// all under `XSLT_NAMESPACE`). `element-available()` finds them for an `xsl:`
/// lookup (probed: apply-templates/if/choose/... → true, template/output/import/
/// include/key/strip-space → false). The top-level elements are NOT registered,
/// so they report unavailable — this is why `extensions/list` prints
/// "=== 24 Standard elements:".
const XSLT_ELEMENTS: &[&str] = &[
    "apply-templates",
    "apply-imports",
    "call-template",
    "element",
    "attribute",
    "text",
    "processing-instruction",
    "comment",
    "copy",
    "value-of",
    "number",
    "for-each",
    "if",
    "choose",
    "sort",
    "copy-of",
    "message",
    "variable",
    "param",
    "with-param",
    "decimal-format",
    "when",
    "otherwise",
    "fallback",
];

/// The XML namespace URI (libxml2 `XML_XML_NAMESPACE`, tree.c:6140) and the
/// xmlns URI that `xsl:element/@namespace` forbids (transform.c:4165).
const XML_NS: &str = "http://www.w3.org/XML/1998/namespace";
const XMLNS_FORBIDDEN: &str = "http://www.w3.org/2000/xmlns/";

/// `xsltResolveAttrSet`'s depth cap (attributes.c:616 `depth > 100` →
/// errors++ → the load fails). The top-level callback enters at depth 1 and
/// each `use-attribute-sets` reference adds 1.
const MAX_ATTRSET_DEPTH: usize = 100;

/// `xsltMaxVars` (transform.c:73): the default maximum number of
/// variables/params on the stack. `xsltproc --maxvars` overrides it;
/// the field is public so tests can lower it.
const MAX_VARS: usize = 15000;

/// The two recursion caps a transform runs with — libxslt's
/// `xsltMaxDepth` / `xsltMaxVars` globals (transform.c:72-73), which
/// `xsltproc --maxdepth` / `--maxvars` replace (xsltproc.c:713-735) and
/// `xsltNewTransformContext` copies onto EVERY context (transform.c:609/625).
///
/// The task that filed this claimed an asymmetry — that only xsltproc's `-o`
/// branch copies the globals (xsltproc.c:453-454) while the stdout branch
/// leaves `maxTemplateDepth` at the default. FALSE: both branches of
/// `xsltProcess` build the context with `xsltNewTransformContext` (stdout at
/// :376, `-o` at :445), and that function copies BOTH globals — the extra copy
/// at :453-454 is a redundant re-copy, so there is no asymmetry to reproduce.
/// (negative result.)
///
/// The pipeline carries a [`Limits`] instead of mutating a global, because our
/// CLI is one process per run — the same value either way. [`Default`] is
/// libxslt's own pair (3000 / 15000).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// `ctxt->maxTemplateDepth` — the nested-template-call cap
    /// ([`MAX_TEMPLATE_DEPTH`]).
    pub max_depth: usize,
    /// `ctxt->maxTemplateVars` — the variables/params stack cap
    /// ([`MAX_VARS`]).
    pub max_vars: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_depth: MAX_TEMPLATE_DEPTH,
            max_vars: MAX_VARS,
        }
    }
}

/// `XSLT_MAX_SORT` (xsltInternals.h:208) — the maximum number of `xsl:sort`
/// instructions. A 16TH sort is an error: apply-templates reports
/// "The number (15) of xsl:sort instructions exceeds the maximum allowed by
/// this processor's settings." + STOPPED (transform.c:5054-5060);
/// for-each reports "The number of xsl:sort instructions exceeds the maximum
/// (15) allowed by this processor." (transform.c:5523-5528) — both
/// fail the transform. EXACTLY 15 sorts make `xsltDefaultSortFunction` return
/// WITHOUT sorting (:1200-1202, `nbsorts >= XSLT_MAX_SORT` — probe 28: the
/// output keeps document order and the transform SUCCEEDS).
const MAX_SORT: usize = 15;

/// The fragment-reuse cache cap — libxslt's `nbRVT < 40`
/// (variables.c:356, `xsltReleaseRVT`): at most 40 cleared fragment slots are
/// kept for reuse; beyond that the document is freed instead of cached.
const MAX_RVT_CACHE: usize = 40;

/// `xsltDebug`'s per-block line cap (extra.c:60 and :74 — `i < 15`): at most 15
/// `Templates:` lines and at most 15 `Variables:` slots, counted from the TOP of
/// each stack.
const DEBUG_DUMP_LIMIT: usize = 15;

/// The transform context — libxslt's `xsltTransformContext`
/// (xsltInternals.h:449), limited to the fields the engine reads/writes.
pub struct TransformContext<'a> {
    /// The stylesheet; owns the stylesheet tree (`style.doc`).
    pub style: &'a Stylesheet,
    /// The import chain in PRECEDENCE order (`xsltNextImport` — self
    /// first, then each import's whole subtree, last-declared first). Every
    /// chain step's `doc` is a clone of the merged arena, so its rebased
    /// NodeIds resolve against any style's doc. Engine-start walks (globals,
    /// keys, attribute-set reads) and `has_templ_key_patterns` traverse this.
    chain: Vec<&'a Stylesheet>,
    /// The source document every `select` evaluates against (`ctxt->doc`).
    pub input: &'a Document,
    /// The result tree — `ctxt->output` (`xmlNewDoc(style->version)`).
    pub output: RefCell<Document>,
    /// `ctxt->type == XSLT_OUTPUT_XML` — set at transform start from
    /// the stylesheet's method (transform.c:5911-5983: NULL/"xml" → XML,
    /// html/xhtml/text → non-XML) and toggled by [`Self::document_elem`] for the
    /// extension element's own method attribute (transform.c:3684-3727, which
    /// does NOT swap `ctxt->style` — the cdataSection hash is always the MAIN
    /// style's). The `cdata-section-elements` branch of xsltCopyTextString /
    /// xsltCopyText only fires under an XML output type.
    output_xml: Cell<bool>,
    /// `ctxt->outputFile` — the base a document element's relative @href
    /// resolves against. NULL unless the CLI passed
    /// `-o` (xsltproc.c:575/457 → transform.c:5890-5893), and transform.c:3503-
    /// 3507 REPLACES it with the computed filename for the duration of one
    /// element's content run, so a NESTED document element resolves against its
    /// parent's file; :3854 restores it. `RefCell` because the swap is runtime.
    output_file: RefCell<Option<String>>,
    /// The insertion point — `ctxt->insert` (the result document node at the
    /// top level; a copied element while descending).
    pub insert: Cell<NodeId>,
    /// The context node — `ctxt->node` (the input document node at the top).
    pub node: Cell<NodeId>,
    /// The applied mode — `ctxt->mode` / `ctxt->modeURI`.
    pub mode: RefCell<Option<String>>,
    pub mode_uri: RefCell<Option<String>>,
    /// The nesting depth — `ctxt->depth`.
    pub depth: Cell<usize>,
    /// `ctxt->maxTemplateDepth` — `xsltMaxDepth` (default [`MAX_TEMPLATE_DEPTH`]).
    pub max_depth: usize,
    /// The XPath context size / proximity position — `ctxt->xpathCtxt`'s
    /// `contextSize` / `proximityPosition`.
    pub context_size: Cell<usize>,
    pub proximity_position: Cell<usize>,
    /// `xpctxt->doc` — the document an XPath evaluation answers against.
    /// [`xmlXPathNewContext(doc)`] pins it to the INPUT
    /// (transform.c:636), and the four roads that install a context node
    /// re-point it to that node's document — but ONLY when the node is not a
    /// namespace node: transform.c:5093 (apply-templates), :5553 (for-each),
    /// variables.c:860 and libxml2 2.11.9 xpath.c:11645 ("TODO: Get real doc
    /// for namespace nodes") all carry the `cur->type != XML_NAMESPACE_DECL`
    /// guard, and each road restores the old value afterwards (:5117/:5575,
    /// variables.c:915). So a context node that IS a namespace node reads the
    /// table of the document the enclosing road installed, not its own.
    /// [`Self::entity_uri_in`] is the one reader; the predicate road needs no
    /// entry here because a non-namespace candidate's document IS
    /// [`FnState::node`]'s.
    context_doc: Cell<DocId>,
    /// The stylesheet-wide GATHERED namespaces (`xsltGatherNamespaces`' shape).
    /// It is NOT an XPath prefix source any more: every
    /// expression site resolves through [`TransformContext::site_ns`] or a
    /// compiled pattern's own `ns_scope`, and [`TransformContext::
    /// call_site_prefix_uri`] answers NOTHING when no scope is installed. ONE reader is left:
    /// [`TransformContext::user_param_name`]
    /// (`xmlSearchNs(style->doc, root, prefix)`, xslt.c:1512) — a DIFFERENT
    /// source (the stylesheet ROOT's declarations), not this table.
    pub prefixes: MapResolver,
    /// The namespaces in scope at the instruction whose expression is being evaluated — libxslt's
    /// `xpathCtxt->namespaces` for that evaluation. `key()`'s REFERENCE-side prefix resolves HERE
    /// (functions.c:461 → `xmlXPathNsLookup`), not through the gathered table: the oracle resolves
    /// it only from the call site, so a prefix declared somewhere else in the stylesheet is "not
    /// bound" and fails the transform. The match-PREDICATE / DIRECT and `xsl:number` paths install
    /// it too ([`FnResolver::swap_ns_scope`] for the pattern's own [`NsScope`], [`Self::number`]
    /// for the instruction's). `None` — an expression path that installs nothing — keeps the
    /// older gathered-table behaviour.
    ns_scope: RefCell<Option<NsScope>>,
    /// The in-scope namespace list per stylesheet node, built ONCE and reused:
    /// libxslt precomputes it at COMPILE time (`comp->nsList =
    /// xmlGetNsList(inst->doc, inst)`, preproc.c:2349) and
    /// `xsltPreCompEval` (transform.c:375) only assigns the pointer per eval.
    /// The stylesheet tree is read-only during the transform, so a node's list
    /// never changes — rebuilding it per eval site walked the ancestors and
    /// cloned every declaration's Strings on every select/test (measured ~24%
    /// of the long article's walk). [`Self::in_scope_prefixes`] fills this.
    ns_scope_memo: RefCell<NodeMap<NsScope>>,
    /// The compiled instructions keyed by their `xsl:apply-templates` element
    /// node — libxslt's per-node `psvi`, built at engine start.
    instructions: &'a NodeMap<CompiledApply>,
    /// Compiled local `xsl:variable`/`xsl:param` keyed by their instruction
    /// node — built at engine start, like `instructions`.
    variables: &'a NodeMap<CompiledVar>,
    /// Compiled `xsl:call-template` keyed by their instruction node.
    calls: &'a NodeMap<CompiledCall>,
    /// Compiled `xsl:with-param` keyed by their instruction node —
    /// same [`CompiledVar`] shape as locals (name + ns_uri + select).
    with_param_map: &'a NodeMap<CompiledVar>,
    /// Compiled `xsl:value-of` keyed by their instruction node.
    value_of_map: &'a NodeMap<CompiledValueOf>,
    /// Compiled attribute value templates keyed by their ATTRIBUTE node — libxslt's `attr->psvi`,
    /// built at engine start.
    avt_map: &'a NodeMap<Avt>,
    /// Compiled `xsl:element` keyed by their instruction node —
    /// libxslt's per-node `psvi` (preproc.c:889 `inst->psvi = comp`).
    elements: &'a NodeMap<CompiledElement>,
    /// Compiled `xsl:if` AND `xsl:when` keyed by their instruction node
    /// — both are `xsltIfComp`/`xsltWhenComp`, one [`CompiledTest`] shape, so
    /// one map keyed by node covers them.
    tests: &'a NodeMap<CompiledTest>,
    /// Compiled `xsl:for-each` keyed by their instruction node.
    for_each_map: &'a NodeMap<CompiledForEach>,
    /// Compiled `xsl:copy-of` keyed by their instruction node —
    /// libxslt's per-node `psvi` (preproc.c:1189 `inst->psvi = comp`).
    copy_of_map: &'a NodeMap<CompiledCopyOf>,
    /// Compiled `xsl:processing-instruction` keyed by their instruction node — libxslt's per-node
    /// `psvi` (preproc.c:1132). `xsl:comment`
    /// has no compiled data (empty precomp, preproc.c:1095).
    pis: &'a NodeMap<CompiledPi>,
    /// Compiled `xsl:attribute` keyed by their instruction node —
    /// libxslt's per-node `psvi` (preproc.c:1009 `inst->psvi = comp`).
    attributes: &'a NodeMap<CompiledAttribute>,
    /// Compiled `xsl:sort` keyed by their instruction node —
    /// libxslt's per-node `psvi` (preproc.c:690 `inst->psvi = comp`).
    sorts: &'a NodeMap<CompiledSort>,
    /// Compiled `xsl:number` keyed by their instruction node —
    /// libxslt's per-node `psvi` (preproc.c:1409 `cur->psvi = comp`,
    /// `xsltNumberData` inside).
    numbers: &'a NodeMap<CompiledNumber>,
    /// Compiled `func:result` keyed by their instruction node —
    /// libexslt's per-node `psvi`, read by [`Self::func_result_elem`].
    func_result_map: &'a NodeMap<CompiledFuncResult>,
    /// The nodes MARKED as extension elements at engine start —
    /// libxslt's `cur->psvi == xsltExtMarker` (preproc.c:2357-2365). Built by
    /// [`walk_body`] from the tokens of the style that PARSED each body, so an
    /// imported document's elements carry the IMPORT's tokens (xslt.c:6565) and
    /// the principal's table never marks them. Read by
    /// [`Self::is_extension_element`] at dispatch (transform.c:2828-2841).
    ext_marks: &'a NodeHashSet,
    /// The HOST-EXTENSION hook ([`HostExtHook`]) the capi installs so the
    /// engine can dispatch an element a HOST program registered (via
    /// `xsltRegisterExtModuleElement` or the ctx-local `xsltRegisterExtElement`).
    /// `None` on every CLI/library run — one `Option` branch at the dispatch
    /// site; only the capi run installs one.
    host_ext: Option<HostExtHook>,
    /// The HOST-EXTENSION LOOKUP hook ([`HostExtLookupHook`]) — the
    /// registry answer [`ElementAvailableFn`] reads on its miss arm, so
    /// `element-available("e:wrap")` is TRUE for an element a HOST program
    /// registered (the same registry [`Self::host_ext`] dispatches from). `None`
    /// on every CLI/library run.
    host_ext_lookup: Option<HostExtLookupHook>,
    /// The HOST-SECURITY hook ([`HostSecHook`]) — the engine asks it
    /// instead of [`Self::sec`] when the capi installs one, at the two check
    /// sites libxslt runs `xsltCheckRead`/`xsltCheckWrite` from (documents.c:349
    /// and transform.c:3491). `None` on every CLI/library run — the engine's own
    /// block answers there, unchanged.
    sec_hook: Option<HostSecHook>,
    /// The HOST-FUNCTION hook ([`HostFnHook`]) — the call the engine runs for a
    /// function the HOST program registered with
    /// `xsltRegisterExtModuleFunction`. The resolver's LAST arm answers it, and
    /// only when [`Self::host_fn_lookup`] says the name is registered. `None` on
    /// every CLI/library run — one `Option` branch; only the capi run installs one.
    host_fn: Option<HostFnHook>,
    /// The HOST-FUNCTION membership hook ([`HostFnLookupHook`]) — the registry
    /// answer the resolver's last arm reads, so `function-available("f:add")`
    /// (functions.c:1005-1047) is TRUE for a name the host registered. `None` on
    /// every CLI/library run.
    host_fn_lookup: Option<HostFnLookupHook>,
    /// The HOST document-LOADER hook ([`HostDocLoaderHook`]) — `xsltSetLoaderFunc`'s
    /// callback. [`Self::load_document`] consults it BEFORE the engine's own file
    /// road (documents.c:372-373), so a host that installed a loader answers every
    /// `document()` load that misses the docList walk. `None` on every CLI/library
    /// run and on every loader-less capi run — one `Option` branch, the file road
    /// UNCHANGED; only a capi run with a host loader installs one.
    doc_loader: Option<HostDocLoaderHook>,
    /// The EXSLT REGISTRATION hook ([`ExtRegHook`]) — the answer to "is this EXSLT
    /// name registered?". The engine consults it at every EXSLT function and element
    /// site: a HIT keeps the engine's native function, a MISS makes the name
    /// unavailable. libxslt's OWN extras are never asked (they stay on). `None` on
    /// every CLI/library run — everything is on; only the capi run installs one.
    ext_reg: Option<ExtRegHook>,
    /// The name/URI pair the last host-function lookup matched — libxslt sets
    /// `ctxt->context->function`/`functionURI` right before the call
    /// (xpath.c:13190-13196) and restores them after; the resolver's last arm is
    /// this slot's writer and the host-function call its only reader. `None`
    /// outside a host-function lookup→call pair.
    host_fn_pending: RefCell<Option<(String, Option<String>)>>,
    /// `exsltFuncData` (functions.c:27-33), the transform-level EXSLT functions
    /// slot written by [`Self::func_result_elem`]. Read by `exsltFuncFunctionFunction` (:286-489).
    func_data: RefCell<ExsltFuncData>,
    /// Compiled `xsl:attribute-set` table keyed by (`ncname`, ns URI) — libxslt's
    /// `style->attributeSets`, resolved at engine start.
    attr_sets: &'a BTreeMap<(String, Option<String>), AttrSet>,
    /// Compiled `xsl:key` declarations — libxslt's `style->keys`,
    /// built at engine start by [`compile_key`] (libxslt builds them at LOAD,
    /// xslt.c:6228 → keys.c:277). Document order.
    keys: &'a [CompiledKey],
    /// `ctxt->nbKeys` (transform.c:5745 `xsltCountKeys`) — the number of key
    /// declarations; the lazy-init trigger compares `nb_keys_computed` to it.
    nb_keys: usize,
    /// `idoc->nbKeysComputed` (keys.c:667) — PER DOCUMENT: how many key
    /// definitions have been run for that document's info. libxslt keeps
    /// this on the `xsltDocumentPtr` the `key()` call resolved to
    /// (functions.c:519-546), so a context node inside a `document()` tree gets
    /// its OWN counter and its own tables; one global counter would make the
    /// second document look already-computed and return nothing.
    nb_keys_computed: RefCell<BTreeMap<DocId, usize>>,
    /// `ctxt->keyInitLevel` (keys.c:639) — the recursion guard: a definition
    /// initialised while the level already exceeds `nb_keys` is recursive →
    /// XSLT_STATE_STOPPED. Raised by [`Self::init_key`] and popped on EVERY
    /// path out of it (keys.c:854-856); it also gates `xsltGetKey`'s nested
    /// retry (keys.c:477), so a level left raised re-initialises an existing
    /// table and duplicates its nodes.
    key_init_level: Cell<usize>,
    /// `idoc->keys` (keys.c:735-760) — the computed tables, PER DOCUMENT, filled on the FIRST key
    /// access for that document
    /// (`xsltGetKey` → `xsltInitAllDocKeys`, keys.c:459-462).
    key_tables: RefCell<BTreeMap<DocId, KeyTables>>,
    /// The per-node `XSLT_SOURCE_NODE_HAS_KEY` flags (keys.c:842) — the
    /// nodes some key definition produced at least one use string for;
    /// `keyed_match` (pattern.c:2449-2480) scans its templates only for those.
    /// libxslt keeps the flag in the node's psvi; the input Document is
    /// immutable during a transform here, so a context side-table is equivalent
    /// (fragments are never flagged — key tables are input-only).
    key_nodes: RefCell<NodeHashSet>,
    /// See [`PatternNodes`]: the document and the nodes, by pattern.
    pattern_nodes: RefCell<HashMap<usize, (DocId, SelectedNodes)>>,
    /// The expressions compiled from text (`dyn:evaluate` and the like), by their text.
    compiled_texts: RefCell<HashMap<String, exslt_functions::CompiledText>>,
    /// `ctxt->currentId` (xsltInternals.h:1798) — the generate-id() counter,
    /// pre-incremented per node that first receives an id (functions.c:796).
    current_id: Cell<u64>,
    /// The generate-id() node → id table — libxslt stores the id in each node's
    /// psvi (functions.c:797); keyed by NodeRef identity. A node already
    /// present reuses its stored id.
    node_ids: RefCell<HashMap<DocId, HashMap<u32, u64>>>,
    /// The local variable stack — `ctxt->varsTab`/`varsNr`. Locals are pushed
    /// eagerly at declaration and popped on scope exit.
    local_stack: RefCell<Vec<StackElem>>,
    /// `ctxt->varsBase` — the bottom of the current template's variable scope
    /// (set to the stack size at template entry, restored on exit).
    vars_base: Cell<usize>,
    /// `ctxt->currentTemplateRule` — the "Current Template Rule" as the XSLT
    /// spec defines it (xsltInternals.h:1782): the (style position, template
    /// index) of the template rule being applied. Set by `xsltProcessOneNode`
    /// around the apply (transform.c:2150-2184), by `xsltApplyImports` around
    /// its own apply (:4693-4704), and CLEARED for `xsl:sort` (:5070) and
    /// `xsl:for-each` (:5460-5461). `xsl:apply-imports` reads it to know which
    /// style to exclude.
    current_rule: Cell<Option<(usize, usize)>>,
    /// The template-application stack — `ctxt->templTab`/`templNr`
    /// (transform.c:122-139 `templPush`, :150-165 `templPop`). One entry per
    /// [`Self::apply_xslt_template`] call, as (style position, template index);
    /// the C stores the `xsltTemplatePtr` itself and `xsltDebug` (extra.c:52-105)
    /// walks it TOP-DOWN printing `name`/`match`/`mode`. A sequence constructor
    /// that is NOT a template body (`xsltEvalTemplateString` →
    /// `xsltApplyOneTemplate`, transform.c:3345) pushes NOTHING, so a message's
    /// body adds no entry.
    templ_stack: RefCell<Vec<(usize, usize)>>,
    /// The profiler state (`ctxt->profile` + `ctxt->profTab` +
    /// the per-template `nbCalls`/`time`/call-graph counters, transform.c:
    /// 3137-3143/3254-3275). `None` unless the `profile` bit is on (the CLI's
    /// `--profile`/`--norman`, xsltproc.c:617-625 → transform.c:5879-5881), so a
    /// run without the flag pays nothing. [`Self::apply_xslt_template`] enters
    /// and exits it through [`crate::profile::ProfGuard`]; the table formatter reads the counters
    /// from here. libxslt keeps the counters
    /// on the SHARED `xsltTemplate`; ours ride the context keyed by
    /// (`style_pos`, `idx`) — equivalent for a single-input run.
    profiler: RefCell<Option<crate::profile::ProfilerState>>,
    /// `ctxt->inst` — the STYLESHEET node whose expression is being evaluated. libxslt pins it at
    /// the top of every sequence-constructor
    /// iteration (transform.c:2399, restored at :3040), around a global's
    /// select (variables.c:1106-1108, restored at :1254) and around a key's
    /// match/use evaluations (keys.c:687/869). Its one reader today is
    /// [`DocumentFn`]: a ONE-argument `document()` resolves its URI against
    /// `xmlNodeGetBase(tctxt->inst->doc, tctxt->inst)` (functions.c:327-328),
    /// so an `xml:base` on the instruction's ancestor chain reaches it.
    /// `None` — no instruction is being evaluated — and the caller falls back
    /// to the stylesheet document's own base (functions.c:329-333).
    inst: Cell<Option<NodeId>>,
    /// The OWNING DOCUMENT of [`Self::inst`] ([`DeclOwner`]).
    /// functions.c:327-328 resolves a one-argument `document()`'s base against
    /// `tctxt->inst->doc` — the document the instruction LIVES in — so an
    /// instruction from an import falls back to the IMPORT's own URL, while the
    /// fallback at :329-333 (`tctxt->style->doc`) is always the principal's.
    /// `current_rule` would NOT work: it is CLEARED inside `xsl:for-each`
    /// bodies (transform.c:5460-5461) and around a sort (:5070), so it cannot
    /// name the owning style there. Set at [`Self::apply_xslt_template`] (the
    /// single entry point for every template body — `xsl:apply-templates`,
    /// `xsl:apply-imports` and `xsl:call-template` all route through it) to the
    /// matched template's owner; default [`DeclOwner::Chain`]`(0)` = the
    /// principal. Every chain style's doc is a clone of the merged arena,
    /// so only the `url` differs — [`Self::one_arg_base`] reads `node_base`
    /// from it. An `xsl:include`d file's instruction is NOT a
    /// chain style, so its owner is that file's URL.
    ///
    /// `RefCell`, not `Cell`: [`DeclOwner::Url`] owns an `Arc<str>`, which is
    /// not `Copy` — and the readers need `&DeclOwner`, which `Cell` cannot
    /// hand out. The pin sites swap with [`std::mem::replace`] (a move, not a
    /// clone): the apply runs on EVERY template application, so the old owner
    /// moves out of the slot instead of being cloned.
    inst_owner: RefCell<DeclOwner>,
    /// The chain's global declarations FLATTENED in precedence order
    /// with dedup by (`name`, `ns_uri`) — libxslt's `ctxt->globalVars` hash
    /// populated by the `xsltEvalGlobalVariables` chain walk (variables.c:
    /// 1288-1339). TWO wins rules: FIRST-WINS ACROSS chain
    /// styles (the principal is walked first, variables.c:1287, so its
    /// declarations win over every import's — general/bug-62), and LAST-WINS
    /// WITHIN one chain style in document order (`xsltRegisterGlobalVariable`
    /// PREPENDS, variables.c:1419-1420, so the eval walk fills the hash from the
    /// head — xalan/variableerr10/11; an `xsl:include`d root registers into the
    /// SAME list at the include element's position, imports.c:265).
    /// See [`build_global_chain`]. `global_values[j]` / `global_computing[j]`
    /// index this list, not `style.globals`. A same-document redefinition error
    /// is unreachable here: within one style it is caught at compile time
    /// (compile.rs `compile_globals`), and across styles every import is a
    /// distinct document (libxslt parses each import fresh —
    /// `xsltDocDefaultLoaderFunc` never caches), so the
    /// `inst->doc == def->comp->inst->doc` guard (variables.c:1326-1328) never
    /// fires.
    ///
    /// Each entry ALSO carries the [`DeclOwner`] of the document that
    /// DECLARED it, because `inst_owner` must be pinned to the declaring
    /// document while the global runs — a global is evaluated at engine start
    /// (`Chain(0)`) or on demand under the CALLER's style, and neither is the
    /// declaration's owner (variables.c:1105-1108). The owner
    /// is `Url(..)` when the declaration came from an `xsl:include`.
    globals_chain: Vec<(DeclOwner, &'a GlobalVar)>,
    /// The place of each name in `globals_chain`. A big stylesheet has hundreds of them.
    global_places: HashMap<GlobalKey<'a>, usize>,
    /// Per-global evaluation cache: `global_values[j]` is the
    /// computed value of `globals_chain[j]`, `None` until evaluated. The
    /// on-demand path (`lookup_global`) fills it; `eval_globals` drives the
    /// document-order pass. Interior-mutable so a `&self` resolver can write
    /// it mid-evaluation.
    global_values: RefCell<Vec<Option<Value>>>,
    /// Recursion markers: `global_computing[j]` is true while
    /// global `j` is being evaluated — libxslt's `xsltComputingGlobalVarMarker`
    /// (variables.c:1073). A lookup of a computing global returns None
    /// (variables.c:1923) → the expression fails.
    global_computing: RefCell<Vec<bool>>,
    /// The command-line parameters, in the order xsltproc put them in
    /// the params array (transform.c:6019-6021 → `xsltEvalUserParams`,
    /// variables.c:1685). They are libxslt's `ctxt->globalVars` entries created
    /// BEFORE `xsltEvalGlobalVariables` walks the declarations, so a
    /// declaration of the same (`name`, `ns_uri`) is never copied (:1305-1319)
    /// and this entry is what [`Self::lookup_global`] finds.
    user_params: RefCell<Vec<UserParam>>,
    /// `ctxt->maxTemplateVars` — `xsltMaxVars` (default [`MAX_VARS`]). Public
    /// so tests can lower it.
    pub max_vars: usize,
    /// The result tree fragments — libxslt's
    /// `xsltCreateRVT` containers. Owned by the context; every [`NodeRef`]
    /// pointing into one carries its [`DocId`], and [`FragmentRegistry`]
    /// resolves them. INTERIOR MUTABLE: a fragment created
    /// DURING an evaluation (the on-demand RTF path) is still
    /// resolvable through a [`TreeSet`] view that is already live —
    /// [`FragmentRegistry`] hands out `&dyn Tree` through a scoped borrow.
    /// A fragment whose OWNING variable leaves scope is reclaimed —
    /// its slot is [`Document::reset`] (content memory freed, slot kept so
    /// DocIds stay index-stable) and cached in [`Self::frag_free`] for reuse,
    /// mirroring `xsltReleaseRVT` (variables.c:350-402). Global RTF fragments
    /// are never reclaimed (libxslt marks them persistent, variables.c:1181/
    /// 1208 `xsltFlagRVTs` → `xsltRegisterPersistRVT`).
    fragments: RefCell<Vec<Document>>,
    /// The next fragment [`DocId`] — sequential from 1 (0 is
    /// [`PRIMARY_DOC`], the input document).
    next_doc_id: Cell<DocId>,
    /// Ended fragments that wait for the next use: `ctxt->cache->RVT` (variables.c:79-91, :384-387), at most
    /// [`MAX_RVT_CACHE`]. Each is an empty slot of [`Self::fragments`].
    frag_free: RefCell<Vec<DocId>>,
    /// More ended fragments. libxslt frees them and makes new ones, so they come after those of `frag_free`.
    frag_spare: RefCell<Vec<DocId>>,
    /// The fragments carrying libxslt's `XSLT_RVT_FUNC_RESULT` compression
    /// flag — `doc->compression` in the C (xsltInternals.h). Set by
    /// [`Self::func_result_elem`]: :768 (`xsltFlagRVTs(ctxt, ret,
    /// XSLT_RVT_FUNC_RESULT)` on the select branch's value) and :787 (the
    /// content branch's fresh container). [`Self::reclaim_fragment`] refuses
    /// such a fragment, mirroring `xsltFreeStackElem` (variables.c:580-584):
    /// a FUNC_RESULT container is re-registered as a local RVT and KEPT, so
    /// the tree survives the scope that owns it and the caller can still read
    /// it (general/bug-213). :465 re-flags it LOCAL once the function returns.
    func_result_frags: RefCell<Vec<DocId>>,
    /// The fragments that functions made for the instructions that are running.
    local_fragments: fragments::LocalFragments,
    /// The fragments that a host program has copies of.
    host_copies: RefCell<fragments::HostCopies>,
    /// libxslt's `ctxt->docList` (documents.c:197-212) — the documents the
    /// transform has loaded, URI → [`DocId`], in REGISTRATION order.
    /// `xsltLoadDocument` (documents.c:364-370) walks it for a `doc->URL`
    /// equal to the computed URI and reuses that document, so `document()` on
    /// the same URI twice yields the SAME nodes. libxslt PREPENDS a new entry
    /// and walks from the head, so the first hit is the most recently
    /// registered; this Vec appends and [`Self::load_document`] searches it from
    /// the tail to reproduce that.
    ///
    /// Seeded with the INPUT document: `xsltNewTransformContext` registers it
    /// (`main = 1`, transform.c:689), so `document(<the input's own URI>)`
    /// returns the input tree itself rather than a re-parse. The stylesheet is
    /// NOT in this list (it lives on `style->docList`, documents.c:248) —
    /// reaching it goes through the copy branch of
    /// `xsltDocumentFunctionLoadDocument` instead.
    doc_cache: RefCell<Vec<(String, DocId)>>,
    /// libxslt's `ctxt->parserOptions`, the set [`Self::load_document`] hands to the loader
    /// (documents.c:372 — `xsltDocDefaultLoader(URI, ctxt->dict, ctxt->parserOptions, ...)`). It is
    /// the ONLY reader of the field: xsltproc.c:379/:448 (`xsltSetCtxtParseOptions`) installs it on
    /// the context before the run, so `--novalid` / `--nodtdattr` change how a `document()` URI is
    /// parsed. [`crate::parse::XSLT_PARSE_OPTIONS`] is the default `xsltNewTransformContext`
    /// installs (transform.c:688), which is what the library entry points keep.
    parse_opts: crate::parse::ParseOptions,
    /// libxslt's `ctxt->xinclude` (xsltInternals.h), read ONLY by
    /// [`Self::load_document`] (documents.c:329 in 1.1.45): when it is set, every
    /// freshly loaded `document()` resource goes through
    /// `xmlXIncludeProcessFlags(doc, ctxt->parserOptions)` — the CLI's option set,
    /// NOT [`crate::parse::XSLT_PARSE_OPTIONS`].
    ///
    /// xsltproc sets it from `--xinclude` ONLY (xsltproc.c:381-382 / :450-451), AFTER
    /// `xsltSetCtxtParseOptions` (:379/:448) — which CLEARS whatever `xsltNewTransformContext`
    /// installed from `xsltGetXIncludeDefault()` (xsltutils.c:1536-1542: `ctxt->xinclude = 0`
    /// unless `options & XML_PARSE_XINCLUDE`, a bit no xsltproc option ever sets). So
    /// `--xincludestyle`'s `xsltSetXIncludeDefault(1)` (:670) never reaches a `document()` load —
    /// probed (d1 answers the unsubstituted include under `--xincludestyle` alone). The library
    /// default is 0.
    xinclude: bool,
    /// libxslt's `ctxt->sec` (transform.c:697:
    /// `cur->sec = xsltGetDefaultSecurityPrefs()`, the block xsltproc.c:550-551
    /// installs application-wide and :629-646 fills in). It is read at
    /// transform.c:3488-3499 for EVERY output name a document element computes,
    /// and at :6178 for the `-o` name (the CLI's road). The library
    /// entry points keep the memset block — every callback NULL, which skips both
    /// `xsltGetSecurityPrefs` tests and makes [`SecurityPrefs`] exactly
    /// [`crate::create_write_dirs`]'s behaviour.
    sec: SecurityPrefs,
    /// libxslt's `ctxt->state == XSLT_STATE_STOPPED`
    /// (xsltInternals.h:1677, 1811). `CHECK_STOPPED` guards EVERY entry into a
    /// sequence constructor — `xsltApplySequenceConstructor` (transform.c:2354)
    /// and `xsltApplyOneTemplate` (:3324) — so once the state is raised, a body
    /// is SKIPPED instead of run: nothing is emitted, no `xsl:message` content is
    /// logged, no `document()` runs.
    ///
    /// The only raiser here is a FAILING GLOBAL (variables.c:1173), reached from
    /// [`Self::eval_globals`], which keeps walking past the failure. A LATER global therefore still
    /// runs — its SELECT path does not go through a sequence constructor, and probed P3 proves it
    /// (g0 = an arity error, g1 = a rejected uri → the rejection IS logged) — but its RTF body is
    /// skipped, so probe2 P2 (g0 = an arity error, g1 = an RTF emitting `MSG1`) logs NO message and
    /// the oracle reports the global's failure. A `@terminate="yes"` stop raises the same state
    /// (xsltutils.c:527-528); it needs no raiser of its own because [`TransformContext::message`]
    /// returns `Err`, which [`Self::eval_globals`] turns into a failing global.
    ///
    /// Unreachable outside the globals walk today: [`Self::eval_globals`] returns
    /// `Err` as soon as a global failed, so `run()` never starts — the template
    /// bodies the guard also covers are only reachable from a succeeded walk.
    stopped: Cell<bool>,
    /// A parameter of the command line is being computed. The stylesheet's own variables don't exist yet then
    /// (transform.c:6017-6022), only the parameters before it do.
    in_user_param: Cell<bool>,
    /// The first error of a parameter or a global variable, when the caller wanted the context anyway.
    start_error: RefCell<Option<Error>>,
    /// The `document()` failures recorded so far, or none. A uri
    /// `xmlParseURI` rejects does NOT stop the walk: libxslt pushes an EMPTY
    /// node-set and `goto error` without setting `ctxt->error`
    /// (functions.c:297-302), and `xsltTransformError` has only set
    /// `ctxt->state = XSLT_STATE_ERROR` (xsltutils.c:770-772), which nulls the
    /// result at the END. [`Self::doc_failures`] reproduces that record:
    /// [`DocumentFn::one`] writes it and [`apply_stylesheet`] raises it at the end,
    /// weighed against every other logged event by ORDER.
    ///
    /// A failed LOAD is NOT in here. `xsltDocumentFunctionLoadDocument`
    /// pushes an EMPTY node-set and `goto out_fragment` (functions.c:140-144) with
    /// NO `xsltTransformError`, so the state stays OK, nothing is logged and the
    /// transform SUCCEEDS; the only trace is [`io_warning`] on stderr. The "the oracle raises the
    /// resolver's stored exception after the transform" was
    /// the Python wrapper's behaviour, not libxslt's.
    ///
    /// An `Rc` SHARED with the caller, so the slot outlives a `new`
    /// failure — a `document()` recorded during [`Self::eval_globals`] must be
    /// reportable even when a DIFFERENT global errors and drops this context.
    doc_failures: FailedDocSlot,
}

/// The LIVE-CONTEXT channel: a caller-supplied
/// observer handed the run's OWN [`TransformContext`] once it is built.
///
/// WHY IT EXISTS. `xsltApplyOneTemplate` (transform.c:3316-3348) is called by
/// HOST C code DURING a run — libexslt's `func:function` (functions.c:444) and
/// an extension element's body (the dispatch) — and the body must run into
/// the SAME result tree at the SAME `ctxt->insert` as the suspended walk. That
/// needs the run's own context, and the capi's run is monolithic: the context
/// is built inside [`TransformContext::build`] and dropped when the run ends,
/// so nothing outside can reach it. This channel is the road — the sink fires
/// ONCE in [`apply_stylesheet_with_opts`], right after the context is built and
/// its globals have run, and the caller may keep whatever it needs from the
/// `&TransformContext` for the duration of the run.
///
/// THE FIRE SITE IS THE CONTEXT'S FINAL HOME. `build` constructs its context
/// as a LOCAL and returns it by value — `Ok(ctx)` MOVES it into the caller's
/// frame — so a pointer taken inside `build` is STALE the moment `build`
/// returns (an earlier panic: the parked slot aliased dead stack
/// whose `RefCell` counters read as "already borrowed"). The fire sits in
/// [`apply_stylesheet_with_opts`] instead, where the context is never moved
/// again (`run()` and everything below only borrow it).
///
/// `Send + Sync` because the capi's run rides [`crate::run_on_deep_stack`] and
/// the channel is captured by that closure — the same bound
/// [`crate::mirror::MirrorHandle`] carries, and for the same reason (a
/// `RefCell`-bearing context is never `Send`, but the sink only ever RECEIVES a
/// reference to one, so the bound is on the closure's captures alone).
///
/// THE LIFETIME. The context is DROPPED when the run returns, so a caller that
/// parks a pointer to it must stop using it by then — the capi clears its slot
/// right after `apply_stylesheet_with_opts` returns, inside the worker closure.
/// A sink that outlives the call holds a dangling pointer.
///
/// `None` on every CLI and library run — one `Option` branch before the walk.
pub type LiveContextSink = Arc<dyn Fn(RunStage, &TransformContext<'_>) + Send + Sync>;

/// When a [`LiveContextSink`] is called.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunStage {
    /// The global variables have their values, and no template ran yet.
    Start,
    /// The run is over; also after a failure.
    End,
}

/// What to do with the global variables when a [`TransformContext`] is made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Globals {
    /// Evaluate them; one that fails is the answer.
    Stop,
    /// Evaluate them, and go on when one fails.
    Keep,
    /// Leave them out.
    Leave,
}

/// What a C host changes about a context: its own functions, elements and loader, and its options.
pub struct HostHooks {
    /// The limits on templates and variables.
    pub limits: Limits,
    /// How documents are parsed.
    pub options: crate::parse::ParseOptions,
    /// Whether documents get their XIncludes.
    pub xinclude: bool,
    /// Runs the host's elements.
    pub element: Option<HostExtHook>,
    /// Knows the host's elements.
    pub element_lookup: Option<HostExtLookupHook>,
    /// Asks the host's security preferences.
    pub security: Option<HostSecHook>,
    /// Runs the host's functions.
    pub function: Option<HostFnHook>,
    /// Knows the host's functions.
    pub function_lookup: Option<HostFnLookupHook>,
    /// Loads documents.
    pub loader: Option<HostDocLoaderHook>,
    /// Knows which EXSLT names are registered.
    pub registered: Option<ExtRegHook>,
}

impl Default for HostHooks {
    fn default() -> Self {
        HostHooks {
            limits: Limits::default(),
            options: crate::parse::XSLT_PARSE_OPTIONS,
            xinclude: false,
            element: None,
            element_lookup: None,
            security: None,
            function: None,
            function_lookup: None,
            loader: None,
            registered: None,
        }
    }
}

/// The HOST-EXTENSION hook the
/// capi installs so the engine can dispatch an element registered by a HOST program
/// (via `xsltRegisterExtModuleElement`, the capi `extreg` registry). The engine
/// cannot depend on the capi (rule 2) and cannot read the capi's registries, so the
/// dispatch rides on this closure: at `xsltApplySequenceConstructor`
/// (transform.c:2828-2906), when the native EXSLT registry (`crate::extensions`)
/// MISSES a marked extension element, the engine calls this hook with the element
/// node, the context node and the element's ns URI. The hook answers:
///
/// * `None` — the element is NOT in the host registry either, so the engine keeps
///   the fallback/error road (transform.c:2843-2873);
/// * `Some(Ok(()))` — the host transform RAN (the hook exposed `ctxt->insert` and
///   called the registered C callback); the engine skips the element's children
///   (`goto skip_children`, transform.c:2906) and carries on;
/// * `Some(Err(e))` — the host transform failed; the engine raises `e`.
///
/// `None` on every CLI and library run — one `Option` branch at the dispatch site;
/// only the capi run installs one. The hook is `Send + Sync` because the
/// closure lives in the context the capi parks across the worker-thread boundary.
pub type HostExtHook = Arc<
    dyn Fn(&TransformContext<'_>, NodeId, NodeId, &str) -> Option<Result<(), Error>> + Send + Sync,
>;

/// The SECOND hook across the
/// boundary — the one [`ElementAvailableFn`] consults. libxslt's
/// `xsltElementAvailableFunction` (functions.c:938-994) answers through
/// `xsltExtElementLookup(tctxt, name, nsURI)` (functions.c:983), which is the SAME
/// lookup the dispatch runs — so an element a HOST program registered with
/// `xsltRegisterExtModuleElement` must answer TRUE. The engine cannot read the
/// capi's registry (rule 2), so the answer rides on this closure: (the local name,
/// the ns URI) → whether the host registry carries it.
///
/// `None` on every CLI and library run — one `Option` branch on the miss arm, the
/// native EXSLT road UNCHANGED; only the capi run installs one.
/// `Send + Sync` for the same reason [`HostExtHook`] carries it.
pub type HostExtLookupHook = Arc<dyn Fn(&str, &str) -> bool + Send + Sync>;

/// The THIRD hook across the
/// boundary — the host's registered XPath FUNCTION CALL. libxslt's lookup
/// reaches the host's module registry (`xsltExtModuleFunctionLookup`,
/// extensions.c:1454-1481) as the LAST step, and only for a PREFIXED name
/// (functions.c:67-68: a NULL ns_uri answers NULL before the registry is
/// reached). The engine cannot read the capi's registry (rule 2), so membership
/// rides on [`HostFnLookupHook`] and the CALL rides on this hook: (the transform
/// context — whose pinned instruction node the host callback reads through
/// `xsltXPathGetTransformContext`, extensions.c:1405-1410 — the local name, the
/// ns URI, the evaluation context, the already-evaluated arguments) → the
/// callback's result.
///
/// `None` on every CLI and library run — one `Option` branch on the resolver's
/// last arm; only the capi run installs one. `Send + Sync` for the same reason
/// [`HostExtHook`] carries it.
pub type HostFnHook = Arc<
    dyn Fn(
            &TransformContext<'_>,
            &str,
            Option<&str>,
            &FnState,
            Vec<Value>,
        ) -> Result<Value, EvalError>
        + Send
        + Sync,
>;

/// The FOURTH hook — the host
/// registry's MEMBERSHIP answer, the twin of [`HostExtLookupHook`]: (the local
/// name, the ns URI) → whether the host registry carries the name. The
/// resolver's last arm reads it, and `function-available("f:add")`
/// (functions.c:1005-1047) sees the answer through the same arm (the prefixed
/// branch routes through the whole resolver, functions.c:1036-1040). `None` on
/// every CLI and library run; only the capi run installs one.
pub type HostFnLookupHook = Arc<dyn Fn(&str, &str) -> bool + Send + Sync>;

/// The EXSLT REGISTRATION hook — the per-run answer to "is this EXSLT name
/// registered?". libxslt answers an EXSLT function or element ONLY after a host
/// program registered its module through `exslt*Register`; the engine cannot read
/// the capi's registry (rule 2), so the answer rides on this closure: (the local
/// name, the ns URI) → whether the registry carries it. A HIT lets the engine keep
/// its native function; a MISS makes the name unavailable. libxslt's OWN extras are
/// never asked here (they are not EXSLT and stay on). `None` on every CLI and
/// library run — everything is on; only the capi run installs one. `Send + Sync`
/// for the same reason [`HostExtHook`] carries it.
pub type ExtRegHook = Arc<dyn Fn(&str, &str) -> bool + Send + Sync>;

/// The FIFTH hook across the
/// boundary — the HOST's document LOADER, `xsltSetLoaderFunc`'s callback
/// (documents.c:173-179). libxslt's `xsltLoadDocument` reaches it at
/// documents.c:372-373 (`xsltDocDefaultLoader(URI, ctxt->dict,
/// ctxt->parserOptions, ctxt, XSLT_LOAD_DOCUMENT)`) for every `document()`
/// load that misses the docList walk; the engine cannot call the host's C
/// function (rule 2), so the load rides on this hook: (the REQUESTED uri —
/// the host loader receives it BEFORE any catalog resolution —, the load type and,
/// for an import or include, the [`Document::origin`] of the importing document) → the
/// loaded document as an arena `Document`, or `None` when the host loader
/// fails (documents.c:375-376 — NULL, and NOTHING is printed: the host
/// loader REPLACED the file road, whose warning rows never run).
///
/// `None` on every CLI and library run — one `Option` branch in
/// [`Self::load_document`], the engine's own file road UNCHANGED; only the
/// capi run installs one, and only when a host program set a loader.
/// `Send + Sync` for the same reason [`HostExtHook`] carries it.
pub type HostDocLoaderHook = Arc<dyn Fn(&str, i32, usize) -> Option<Document> + Send + Sync>;

/// `xsltInternals.h`'s `xsltLoadType` — the kind of load the hook's second
/// argument carries. The DOCUMENT kind is the runtime `document()` road
/// (documents.c:373); the STYLESHEET kind is the compile-time import/include
/// road (imports.c:164, documents.c:450).
pub const XSLT_LOAD_DOCUMENT: i32 = 2;

/// `documents.h:55`'s `XSLT_LOAD_STYLESHEET` — the load kind the compile-time
/// `xsl:import`/`xsl:include` road hands the hook (imports.c:164, documents.c:450).
pub const XSLT_LOAD_STYLESHEET: i32 = 1;

impl<'a> TransformContext<'a> {
    /// Build the context: compile every instruction (libxslt's load-time
    /// pass, reproduced here — a failing `select` or `mode` rejects the run
    /// exactly like `style->errors++` does), create the empty result document
    /// and set the initial context (xsltApplyStylesheetInternal :6001-6006,
    /// :6031).
    pub fn new(style: &'a Stylesheet, input: &'a Document) -> Result<Self, Error> {
        Self::build(
            style,
            input,
            Rc::new(RefCell::new(DocFailures::default())),
            &[],
            Limits::default(),
            None,
            crate::parse::XSLT_PARSE_OPTIONS,
            // `xsltNewTransformContext` installs
            // `xsltGetXIncludeDefault()`, which is 0 unless a host program called
            // `xsltSetXIncludeDefault(1)`; the library entry points never do.
            false,
            // `xsltGetDefaultSecurityPrefs()` for a host that never
            // called `xsltSetDefaultSecurityPrefs`: the memset block, every
            // callback NULL, so every write is allowed and every missing
            // directory is created.
            SecurityPrefs::default(),
            // `xsltNewTransformContext` never carries a result mirror.
            None,
            // The LIBRARY road never installs a host-extension hook.
            None,
            // Nor a host-extension lookup hook.
            None,
            // Nor a host-security hook — the library road has no host
            // program, so the memset block (every callback NULL) answers alone.
            None,
            // Nor a host-function hook — a library run registers no
            // host XPath function.
            None,
            // Nor a host-function membership hook.
            None,
            // Nor a host document-loader hook — a library run loads `document()`
            // URIs off the filesystem.
            None,
            // Nor an EXSLT registration hook — a library run has everything on.
            None,
            Globals::Stop,
        )
    }

    /// [`Self::new`] with the CALLER's command-line parameters — the capi's
    /// STANDALONE global road: a host that filled the context with
    /// `xsltEvalUserParams`/`xsltQuoteUserParams` before calling
    /// `xsltEvalGlobalVariables` (transform.c:6017-6021 — the hash is filled
    /// with the params BEFORE the declaration walk, so a declaration of the
    /// same key is never copied, variables.c:1300-1303, and
    /// [`Self::global_snapshot`] carries the params' values). The library
    /// entry points pass their own through [`apply_stylesheet`]; every other
    /// default here is [`Self::new`]'s — the standalone road has no host hooks.
    pub fn new_with_params(
        style: &'a Stylesheet,
        input: &'a Document,
        params: &[Param],
    ) -> Result<Self, Error> {
        Self::build(
            style,
            input,
            Rc::new(RefCell::new(DocFailures::default())),
            params,
            Limits::default(),
            None,
            crate::parse::XSLT_PARSE_OPTIONS,
            // `xsltNewTransformContext` installs `xsltGetXIncludeDefault()`,
            // which is 0 unless a host called `xsltSetXIncludeDefault(1)` —
            // same as [`Self::new`].
            false,
            SecurityPrefs::default(),
            // Nor a result mirror, nor any host hook — the library shape.
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            Globals::Stop,
        )
    }

    /// The context for something a C host asks for outside a run: its parameters and global variables.
    ///
    /// With [`Globals::Keep`] a global variable that fails stops nothing, as in libxslt
    /// (variables.c:1346-1356): the others are there, and [`Self::is_stopped`] tells of the failure.
    pub fn for_host(
        style: &'a Stylesheet,
        input: &'a Document,
        params: &[Param],
        host: HostHooks,
        globals: Globals,
    ) -> Result<Self, Error> {
        Self::build(
            style,
            input,
            Rc::new(RefCell::new(DocFailures::default())),
            params,
            host.limits,
            None,
            host.options,
            host.xinclude,
            SecurityPrefs::default(),
            None,
            host.element,
            host.element_lookup,
            host.security,
            host.function,
            host.function_lookup,
            host.loader,
            host.registered,
            globals,
        )
    }

    /// The context for an expression or a pattern that a C host evaluates outside a run.
    ///
    /// The keys are only there after a run (`xsltCountKeys`, transform.c:5744-5754): before it `key()` finds nothing.
    pub fn outside_run(
        style: &'a Stylesheet,
        input: &'a Document,
        globals: Globals,
        keys: bool,
    ) -> Result<Self, Error> {
        // A variable is evaluated when an expression names it. One that failed in the run fails again then
        // (variables.c:1922-1932), but not before.
        let mut ctx = Self::for_host(style, input, &[], HostHooks::default(), Globals::Leave)?;
        if !keys {
            ctx.nb_keys = 0;
        }
        if globals == Globals::Leave {
            // They are not even declared (variables.c:1946-1972).
            ctx.globals_chain.clear();
            ctx.global_places.clear();
        }
        Ok(ctx)
    }

    /// How many keys the stylesheet declares, with those of its imports.
    pub fn key_count(&self) -> usize {
        self.nb_keys
    }

    /// Whether the walk has stopped — libxslt's `ctxt->state ==
    /// XSLT_STATE_STOPPED` (xsltInternals.h:1811). On the standalone globals
    /// road the only raiser is a FAILING GLOBAL (variables.c:1173), which
    /// [`Self::eval_globals`] keeps walking past; the capi's standalone road
    /// reads this to flip the HOST mirror's state.
    pub fn is_stopped(&self) -> bool {
        self.stopped.get()
    }

    /// Whether an error was reported that stops nothing (`XSLT_STATE_ERROR`).
    pub fn has_error(&self) -> bool {
        self.doc_failures.borrow().state == XsltState::Error
    }

    /// Take the trees that the run made or loaded: the document `n` is at the place `n - 1`. The
    /// context cannot go on afterwards.
    pub fn take_fragments(&self) -> Vec<Document> {
        self.fragments.take()
    }

    /// Whether the EXSLT name/URI pair is registered — the answer the EXSLT
    /// resolution sites read through [`Self::ext_reg`]. With NO hook (every CLI
    /// and library run) everything is ON; with one (the capi run) the registry
    /// answers. libxslt's OWN extras never reach here.
    pub(crate) fn ext_registered(&self, name: &str, uri: &str) -> bool {
        match &self.ext_reg {
            None => true,
            Some(hook) => hook(name, uri),
        }
    }

    /// [`Self::new`] with a CALLER-OWNED failed-`document()` slot,
    /// the command-line parameters and the recursion caps (`xsltNewTransformContext` copies
    /// `xsltMaxDepth`/`xsltMaxVars` at :609/625,
    /// BEFORE any evaluation runs, so the caps ride in here).
    /// [`apply_stylesheet`] passes its own `Rc` so a failure recorded while
    /// `eval_globals` runs is still visible after this call returns `Err`.
    /// Crate-private: the only caller that needs the slot is [`apply_stylesheet`].
    ///
    /// `opts` becomes [`Self::parse_opts`] (libxslt's
    /// `ctxt->parserOptions`), the set [`Self::load_document`] parses a
    /// `document()` URI with. xsltproc installs it on the context at
    /// xsltproc.c:379/:448 (`xsltSetCtxtParseOptions`), so the CLI's
    /// `--novalid` / `--nodtdattr` reach the loads made DURING the run; the
    /// library entry points keep [`crate::parse::XSLT_PARSE_OPTIONS`], which is
    /// what `xsltNewTransformContext` installs (transform.c:688).
    #[allow(clippy::too_many_arguments)]
    fn build(
        style: &'a Stylesheet,
        input: &'a Document,
        slot: FailedDocSlot,
        params: &[Param],
        limits: Limits,
        output_uri: Option<&str>,
        opts: crate::parse::ParseOptions,
        // `ctxt->xinclude` (xsltproc.c:381-382/:450-451).
        xinclude: bool,
        // `ctxt->sec` (transform.c:697), the security block every
        // output name is checked against (transform.c:3488-3499).
        sec: SecurityPrefs,
        // The RESULT-TREE mirror attached to the output
        // document at creation: every result mutation is mirrored from here
        // on. `None` on every CLI/library run — one Option branch per
        // mutation; only the capi run attaches one.
        mirror: Option<crate::mirror::MirrorHandle>,
        // The HOST-EXTENSION hook the engine consults when the native
        // EXSLT registry misses a marked extension element. `None` on every
        // CLI/library run; only the capi run installs one.
        host_ext: Option<HostExtHook>,
        // The HOST-EXTENSION LOOKUP hook `element-available()`
        // consults on its miss arm. `None` on every CLI/library run.
        host_ext_lookup: Option<HostExtLookupHook>,
        // The HOST-SECURITY hook the engine asks at the two check
        // sites (documents.c:349 / transform.c:3491) instead of `sec`. `None` on
        // every CLI/library run — the engine's own block answers there.
        sec_hook: Option<HostSecHook>,
        // The HOST-FUNCTION hook the engine runs for a host-registered
        // function (the resolver's last arm). `None` on every CLI/library run;
        // only the capi run installs one.
        host_fn: Option<HostFnHook>,
        // The HOST-FUNCTION membership hook the resolver's last arm reads,
        // and `function-available()` sees through it. `None` on every CLI/library run.
        host_fn_lookup: Option<HostFnLookupHook>,
        // The HOST document-LOADER hook ([`HostDocLoaderHook`]) — `xsltSetLoaderFunc`'s
        // callback, consulted by [`Self::load_document`] before the file road.
        // `None` on every CLI/library run and every loader-less capi run.
        doc_loader: Option<HostDocLoaderHook>,
        // The EXSLT REGISTRATION hook ([`ExtRegHook`]): the answer to "is this
        // EXSLT name registered?". `None` on every CLI/library run — everything is
        // on; only the capi run installs one.
        ext_reg: Option<ExtRegHook>,
        globals: Globals,
    ) -> Result<Self, Error> {
        let sets = compiled_bodies(style)?;
        // The chain (precedence order) and the flattened first-wins
        // global list (variables.c:1288-1339). `compile_instructions` already
        // walked the chain for templates/globals/keys, so `sets.keys` is
        // chain-wide and `nb_keys` counts the whole chain.
        let chain = style.import_chain();
        // A parameter from the command line is in the table before the declarations, and libxslt
        // compares a declaration only with another one (variables.c:1326-1328).
        let mut redefs = check_global_redefinitions(&chain);
        let globals_chain = build_global_chain(&chain);
        let n_globals = globals_chain.len();
        let mut output = Document::new();
        output.set_mirror(mirror);
        let insert = output.root();
        let ctx = TransformContext {
            style,
            chain,
            input,
            output: RefCell::new(output),
            // transform.c:5911-5983 — the method dispatch sets ctxt->type
            // BEFORE any template runs: NULL/"xml" → XSLT_OUTPUT_XML; every
            // other value (html/xhtml/text) → non-XML. An invalid method errors
            // out at dispatch in C (no template runs) but our pipeline runs the
            // transform first and then fails (pipeline.rs) — the value is
            // immaterial there since the run is discarded either way. The
            // method is the CHAIN-read one (transform.c:5905), so an
            // imported method="text" makes output_xml false (the cdata branch
            // at transform.c:910/1015 requires XML).
            output_xml: Cell::new(matches!(
                style.effective_output().method.as_deref(),
                None | Some("xml")
            )),
            // transform.c:5890-5893 — `if (output != NULL) ctxt->outputFile =
            // output; else ctxt->outputFile = NULL;` (xsltproc's `-o`).
            output_file: RefCell::new(output_uri.map(str::to_string)),
            insert: Cell::new(insert),
            node: Cell::new(input.root()),
            mode: RefCell::new(None),
            mode_uri: RefCell::new(None),
            depth: Cell::new(0),
            // transform.c:609 — `cur->maxTemplateDepth = xsltMaxDepth`.
            max_depth: limits.max_depth,
            context_size: Cell::new(1),
            proximity_position: Cell::new(1),
            // transform.c:636 — `xmlXPathNewContext(doc)` pins `xpctxt->doc`
            // to the input document.
            context_doc: Cell::new(PRIMARY_DOC),
            prefixes: MapResolver(style.namespaces.clone()),
            ns_scope: RefCell::new(None),
            ns_scope_memo: RefCell::default(),
            instructions: &sets.apply,
            variables: &sets.variables,
            calls: &sets.calls,
            with_param_map: &sets.with_params,
            value_of_map: &sets.value_of,
            avt_map: &sets.avts,
            elements: &sets.elements,
            tests: &sets.tests,
            for_each_map: &sets.foreach,
            copy_of_map: &sets.copy_of,
            pis: &sets.pis,
            attributes: &sets.attributes,
            sorts: &sets.sorts,
            numbers: &sets.numbers,
            func_result_map: &sets.func_results,
            ext_marks: &sets.ext_marks,
            // The HOST-EXTENSION hook (None on CLI/library runs).
            host_ext,
            // The HOST-EXTENSION LOOKUP hook (None on CLI/library).
            host_ext_lookup,
            // The HOST-SECURITY hook (None on CLI/library).
            sec_hook,
            // The HOST-FUNCTION hook (None on CLI/library runs).
            host_fn,
            // The HOST-FUNCTION membership hook (None on CLI/library).
            host_fn_lookup,
            // The HOST document-LOADER hook (None on CLI/library/loader-less runs).
            doc_loader,
            // The EXSLT REGISTRATION hook (None on CLI/library runs).
            ext_reg,
            // The pending name/URI slot — empty outside a host-function call.
            host_fn_pending: RefCell::new(None),
            func_data: RefCell::new(ExsltFuncData::default()),
            attr_sets: &sets.attr_sets,
            nb_keys: sets.keys.len(),
            keys: &sets.keys,
            nb_keys_computed: RefCell::new(BTreeMap::new()),
            key_init_level: Cell::new(0),
            key_tables: RefCell::new(BTreeMap::new()),
            key_nodes: RefCell::default(),
            pattern_nodes: RefCell::new(HashMap::new()),
            compiled_texts: RefCell::new(HashMap::new()),
            current_id: Cell::new(0),
            node_ids: RefCell::default(),
            local_stack: RefCell::new(Vec::new()),
            vars_base: Cell::new(0),
            current_rule: Cell::new(None),
            templ_stack: RefCell::new(Vec::new()),
            // transform.c:5879-5881: `if (profile != NULL)
            // ctxt->profile = 1;` (xsltproc passes `stderr` as the profile stream
            // when the flag is on). The state is created HERE, behind the bit, so
            // a run without `--profile`/`--norman` carries `None` and pays nothing.
            profiler: RefCell::new(if crate::profile::profile() {
                let before = style.counted.lock_anyway().clone();
                Some(crate::profile::ProfilerState::start(before))
            } else {
                None
            }),
            inst: Cell::new(None),
            inst_owner: RefCell::new(DeclOwner::Chain(0)),
            global_places: global_places(&globals_chain),
            globals_chain,
            global_values: RefCell::new(vec![None; n_globals]),
            global_computing: RefCell::new(vec![false; n_globals]),
            // Filled by `eval_user_params` before the globals run.
            user_params: RefCell::new(Vec::new()),
            // transform.c:625 — `cur->maxTemplateVars = xsltMaxVars`.
            max_vars: limits.max_vars,
            fragments: RefCell::new(Vec::new()),
            next_doc_id: Cell::new(1),
            frag_free: RefCell::new(Vec::new()),
            frag_spare: RefCell::new(Vec::new()),
            func_result_frags: RefCell::new(Vec::new()),
            local_fragments: Default::default(),
            host_copies: Default::default(),
            // transform.c:689 — the input document is already registered in
            // ctxt->docList when the context is built, under its own URL.
            doc_cache: RefCell::new(match input.url {
                Some(ref u) => vec![(u.clone(), PRIMARY_DOC)],
                None => Vec::new(),
            }),
            // `ctxt->parserOptions`, read ONLY by `load_document`
            // (documents.c:372). transform.c:688 installs the default set at
            // context creation; xsltproc.c:379/:448 replaces it from the CLI.
            parse_opts: opts,
            // `ctxt->xinclude` — documents.c:329 reads it on every
            // `document()` load. xsltproc.c:381-382 sets it from `--xinclude`
            // only, AFTER `xsltSetCtxtParseOptions` wiped the default.
            xinclude,
            // `ctxt->sec` — transform.c:697 copies the DEFAULT block
            // onto every context; xsltproc's flags replace slots in it before the
            // run (xsltproc.c:629-646).
            sec,
            // `ctxt->state` starts at XSLT_STATE_OK (transform.c:
            // xsltNewTransformContext) — nothing has stopped yet.
            stopped: Cell::new(false),
            in_user_param: Cell::new(false),
            start_error: RefCell::new(None),
            // 14o: the caller's slot (empty unless a caller pre-filled
            // it) — the context WRITES it, it does not own it.
            doc_failures: slot,
        };
        // Global variables/params are evaluated at transform start
        // (xsltEvalGlobalVariables, transform.c:6026) — before any template
        // runs. A failing global fails the whole transform. The context node
        // is the input DOCUMENT node (transform.c:6001), which `node` already
        // holds, so an RTF body's `eval_rtf` runs with the right node.
        //
        // A `document()` that fails HERE is recorded in the CALLER's
        // slot and does NOT fail this call; if a DIFFERENT global then errors,
        // the `?` drops `ctx` — the slot survives, so [`apply_stylesheet`] can
        // still raise the recorded uri (the oracle's precedence: the resolver
        // exception is raised ahead of the transform's own error).
        // transform.c:6019-6026: the command-line parameters are
        // evaluated FIRST, so `xsltEvalGlobalVariables` finds their key already
        // in the hash and never copies (nor evaluates) the declaration.
        //
        // A failing one stops the run, but the global variables are still evaluated
        // (transform.c:6019-6026 does not look at the answer).
        let mut failed = ctx.eval_user_params(params).err();
        if globals == Globals::Leave {
            return Ok(ctx);
        }
        redefs.retain(|r| ctx.user_param(&r.name, r.ns_uri.as_deref()).is_none());
        // The redefinition arm's log — variables.c:1330-1331 fires during the
        // hash fill, BEFORE the evaluation loop and AFTER the command-line
        // params (transform.c:6019-6026).
        ctx.note_global_redefinitions(&redefs);
        if let Err(e) = ctx.eval_globals() {
            failed.get_or_insert(e);
        }
        if let Some(e) = failed {
            if globals == Globals::Stop {
                ctx.save_profiling();
                return Err(e);
            }
            ctx.start_error.replace(Some(e));
        }
        // The LIVE-CONTEXT channel does NOT fire HERE:
        // `Ok(ctx)` MOVES this local into the caller's frame, so a pointer taken
        // inside `build` is STALE the moment `build` returns — and the parked slot
        // must outlive the whole walk. [`apply_stylesheet_with_opts`] fires it
        // instead, at the context's FINAL home, right before the run.
        Ok(ctx)
    }

    /// `xsltGenerateIdFunction`'s id assignment (functions.c:776-798): a node
    /// that already has an id reuses it; otherwise `++currentId` is stored and
    /// the node is flagged. libxslt keeps the id in the node's psvi; the
    /// NodeRef-keyed side table is equivalent.
    fn generate_id_for(&self, node: NodeId) -> u64 {
        let mut documents = self.node_ids.borrow_mut();
        let ids = documents.entry(node.doc).or_default();
        *ids.entry(node.node).or_insert_with(|| {
            let id = self.current_id.get() + 1;
            self.current_id.set(id);
            id
        })
    }

    /// Run the transform: process the input's document node
    /// (xsltApplyStylesheetInternal :6037). Global variables / user params
    /// (:6019-6026) and strip-space (:6012) arrive;
    /// `state != OK → result NULL` (:6173) is this port's immediate [`Err`].
    pub fn run(&self) -> Result<(), Error> {
        self.process_one_node(self.node.get(), &WithParams::default())?;
        Ok(())
    }

    /// `xsltSaveProfiling` at the end of a run (transform.c:6166), also of one that a global
    /// variable stopped. Nothing without `--profile`.
    ///
    /// A run whose C host handed a `FILE *` arms a slot first
    /// ([`crate::profile::arm_table_slot`]): the slot takes the table and its rows, and the
    /// caller writes them to that stream.
    fn save_profiling(&self) {
        let Some(rows) = self.profiling_rows() else {
            return;
        };
        let table = crate::profile::save_profiling(&rows);
        if crate::profile::table_slot_armed() {
            crate::profile::store_table(table);
            crate::profile::store_rows(rows);
        } else {
            crate::stderr::text(format_args!("{table}"));
        }
    }

    /// The profiling ROWS — the collection [`Self::profiling_table`] formats, split
    /// out so the C ABI's exports can read them: `xsltSaveProfiling` and
    /// `xsltGetProfileInformation` (xsltutils.c:2246-2266 / :2469-2482) collect the
    /// SAME set of templates from the SAME counters.
    ///
    /// `None` when the profiler is absent (no flag on the command line), so a run
    /// without it has no rows and pays nothing.
    ///
    /// The rows are collected the way libxslt walks them (:2246-2266): the import
    /// chain in PRECEDENCE order (`xsltNextImport` — our [`Self::chain`]), and
    /// inside each style `style->templates`, which `xsltAddTemplate` PREPENDS
    /// (xslt.c:5408-5409) — so REVERSE document order. Only the templates with
    /// `nbCalls > 0` are kept (:2262). The C keeps its counters on the SHARED
    /// `xsltTemplate`; ours ride the context, and this gives them to the stylesheet for its next run.
    pub fn profiling_rows(&self) -> Option<Vec<crate::profile::ProfRow>> {
        let guard = self.profiler.borrow();
        let state = guard.as_ref()?;
        *self.style.counted.lock_anyway() = state.counts();
        // Pass 1 — the collection order and the slot map. libxslt walks the import
        // chain in precedence order (`xsltNextImport` — our [`Self::chain`]) and,
        // inside each style, `style->templates`, which `xsltAddTemplate` PREPENDS
        // (xslt.c:5408-5409) — so REVERSE document order. Only the templates with
        // `nbCalls > 0` are kept (:2262).
        let mut keys: Vec<(usize, usize)> = Vec::new();
        for (style_pos, style) in self.chain.iter().enumerate() {
            for idx in (0..style.registry.templates.len()).rev() {
                if state
                    .get((style_pos, idx))
                    .is_some_and(|prof| prof.nb_calls > 0)
                {
                    keys.push((style_pos, idx));
                }
            }
        }
        let slot_of: HashMap<(usize, usize), usize> = keys
            .iter()
            .enumerate()
            .map(|(slot, key)| (*key, slot))
            .collect();
        // Pass 2 — the rows, in that order.
        let mut rows: Vec<crate::profile::ProfRow> = Vec::with_capacity(keys.len());
        for &(style_pos, idx) in &keys {
            let style = self.chain[style_pos];
            let tmpl = &style.registry.templates[idx];
            let prof = state.get((style_pos, idx)).expect("collected in pass 1");
            // `templ->elem->doc->URL`: an `xsl:include`-folded template's element
            // lives in the INCLUDED document, otherwise in the owning
            // style's OWN url (`doc_url` — the shared merged arena's `doc.url`
            // is the principal's).
            let url = tmpl
                .owner_url
                .as_deref()
                .or(style.doc_url.as_deref())
                .map(str::to_string);
            rows.push(crate::profile::ProfRow {
                name: tmpl.name.clone(),
                r#match: tmpl.r#match.clone(),
                mode: tmpl.mode.clone(),
                url,
                line: style.doc.get(tmpl.elem).line,
                nb_calls: prof.nb_calls,
                time: prof.time,
                // Every caller ran, so its key IS one of the collected slots.
                callers: prof
                    .callers
                    .iter()
                    .map(|(parent, count)| (parent.and_then(|k| slot_of.get(&k).copied()), *count))
                    .collect(),
            });
        }
        Some(rows)
    }

    /// The `--profile` / `--norman` table — transform.c:6166
    /// `xsltSaveProfiling(ctxt, profile)` formatted by [`crate::profile::save_profiling`]
    /// over [`Self::profiling_rows`]. `None` when the profiler is absent.
    pub fn profiling_table(&self) -> Option<String> {
        let rows = self.profiling_rows()?;
        Some(crate::profile::save_profiling(&rows))
    }

    /// `xsltDebug` (extra.c:52-105) — the TWO stderr blocks a depth/vars guard
    /// writes through `xsltGenericError` BEFORE `ctxt->state` becomes STOPPED
    /// (transform.c:2366 and :3119). The DEFAULT-WALK guard (:1998-2006) has NO
    /// `xsltDebug`, so its shapes already match without this.
    ///
    /// `Templates:` walks `ctxt->templTab` TOP-DOWN (`j = templNr - 1` descending, `i` ascending)
    /// and prints at most 15 lines: `#%d ` then one `name %s ` clause per non-NULL `templ->name`,
    /// `templ->match` and `templ->mode`, IN THAT ORDER, each followed by a space (extra.c:60-71).
    /// `Variables:` walks `ctxt->varsTab` the same way and prints `#%d\n` per slot, then `param ` /
    /// `var ` and the element's LOCAL name plus a space. A caller with-param's comp type is NEITHER
    /// of the two (extra.c:82-88 has no third arm), so it prints BARE — W1/W2 confirm it.
    ///
    /// It is NOT an `xsltTransformError`: it bypasses `ctxt->error`, so it takes
    /// NO place in the run's log (the single-builder rule is untouched). The
    /// two guard sites write the returned text to stderr themselves, between the
    /// logged pair and the stop — it is a pure builder so a unit test can pin it
    /// without capturing stderr.
    ///
    /// Two arms of the C are unreachable in this port and are not modelled: a
    /// NULL `comp` (`corrupted !!!`) and a NULL `name` (`noname !!!!`).
    ///
    /// The inner loop (extra.c:81-106 `while (cur != NULL)`) walks the element's `next` CHAIN: a
    /// pushed with-param keeps the caller's list tail (transform.c:3201 pushes the matched element
    /// with `next` intact), and every tail entry prints BARE under the SAME slot — no `#%d` line of
    /// its own, and NO cap (the `i < 15` bound is the outer loop's only). W2-vars answers `#4` →
    /// `p2 ` then `p1 `; w2-depth shows the same chain under the depth guard. The chain is ONLY
    /// read here — the XPath value lookup is head-only (`xsltXPathVariableLookup`'s `cur =
    /// cur->next` at variables.c:2301 is dead: `cur` is re-read from `varsTab[i-1]` every
    /// iteration), and the redefinition check that DOES walk it (`xsltStackLookup`,
    /// variables.c:661-665) finds a with-param → `present = 3` → allowed, the same outcome as our
    /// chain-blind [`Self::stack_lookup`].
    fn xslt_debug_dump(&self) -> String {
        let mut out = String::from("Templates:\n");
        {
            let stack = self.templ_stack.borrow();
            for (i, slot) in stack.iter().rev().take(DEBUG_DUMP_LIMIT).enumerate() {
                out.push('#');
                out.push_str(&i.to_string());
                out.push(' ');
                if let Some(t) = self
                    .chain
                    .get(slot.0)
                    .and_then(|s| s.registry.templates.get(slot.1))
                {
                    for p in [t.name.as_deref(), t.r#match.as_deref(), t.mode.as_deref()]
                        .into_iter()
                        .flatten()
                    {
                        out.push_str("name ");
                        out.push_str(p);
                        out.push(' ');
                    }
                }
                out.push('\n');
            }
        }
        out.push_str("Variables:\n");
        {
            let vars = self.local_stack.borrow();
            for (i, elem) in vars.iter().rev().take(DEBUG_DUMP_LIMIT).enumerate() {
                out.push('#');
                out.push_str(&i.to_string());
                out.push('\n');
                push_var_entry(&mut out, elem);
                // extra.c:81-106 — the inner loop walks `cur->next`: the chain
                // prints under the SAME slot, bare, uncapped.
                for tail in elem.caller_tail() {
                    push_var_entry(&mut out, tail);
                }
            }
        }
        out
    }

    /// Run `f` with [`Self::inst`] pinned to `node` — the evaluation sites
    /// libxslt sets `ctxt->inst` on OUTSIDE the sequence-constructor loop: a
    /// global's select (variables.c:1106-1108) and a key's match/use
    /// evaluations (keys.c:687, restored at :869). The loop itself writes the
    /// field directly (transform.c:2399), because it restores once at the end
    /// (:3040) rather than per iteration.
    fn with_inst<R>(&self, node: NodeId, f: impl FnOnce() -> R) -> R {
        let old = self.inst.replace(Some(node));
        let res = f();
        self.inst.set(old);
        res
    }

    /// [`Self::with_inst`] PLUS the owning-document pin: `inst` alone names the instruction NODE,
    /// but every chain
    /// style's doc is a clone of the merged arena, so the node cannot say
    /// which document it came from — [`Self::inst_owner`] does. libxslt pins both
    /// together at the DECLARING site (keys.c:687, variables.c:1106), so a site
    /// that runs an expression belonging to another document must pin both.
    fn with_inst_and_owner<R>(&self, owner: DeclOwner, node: NodeId, f: impl FnOnce() -> R) -> R {
        // Move, not clone-and-assign — the same shape as the apply-site pin.
        let old_owner = std::mem::replace(&mut *self.inst_owner.borrow_mut(), owner);
        let res = self.with_inst(node, f);
        *self.inst_owner.borrow_mut() = old_owner;
        res
    }

    /// The stylesheet file that [`Self::inst`] stands in. A match pattern makes its template
    /// the instruction, and that can be from another file than the template that runs.
    fn owner_of_inst(&self) -> DeclOwner {
        let is_template = |inst: &NodeId| self.style.doc.get(*inst).name == "template";
        let of_pattern = self.inst.get().filter(is_template).and_then(|inst| {
            let mut styles = self.chain.iter().enumerate();
            styles.find_map(|(pos, style)| {
                let template = style.registry.templates.iter().find(|t| t.elem == inst)?;
                Some(match &template.owner_url {
                    Some(url) => DeclOwner::Url(url.clone()),
                    None => DeclOwner::Chain(pos),
                })
            })
        });
        of_pattern.unwrap_or_else(|| self.inst_owner.borrow().clone())
    }

    /// The instruction node libxslt pinned [`Self::inst`] on — the stylesheet
    /// node whose expression is being evaluated (transform.c:2399, restored at
    /// :3040). The capi's host-function hook reads it to fill the mirror
    /// transform context's `inst` field before calling the host's C callback —
    /// the callback reaches it through `xsltXPathGetTransformContext`
    /// (extensions.c:1405-1410, `ctxt->context->extra`). `None` outside an
    /// instruction evaluation.
    pub fn inst_node(&self) -> Option<NodeId> {
        self.inst.get()
    }

    /// The DOCUMENT node of `doc` — libxslt pins `ctxt->node` /
    /// `xpctxt->node` to `idoc->doc` for a key's 'match' evaluation
    /// (keys.c:686-690), and `idoc` is the document the `key()` call resolved to.
    /// [`PRIMARY_DOC`] is the input; every other id is a [`Self::fragments`] slot
    /// (an unregistered id is a caller bug, and the registry contract is to
    /// panic).
    fn doc_root(&self, doc: DocId) -> NodeRef {
        if doc == PRIMARY_DOC {
            return self.input.root();
        }
        let frags = self.fragments.borrow();
        frags.get((doc - 1) as usize).map_or_else(
            || panic!("unregistered fragment DocId {doc} (caller bug)"),
            Document::root,
        )
    }

    /// The result-tree-fragment container a DocId names — libxslt's
    /// counterpart is `xsltCreateRVT` (variables.c:65-102): a fresh
    /// `xmlNewDoc(NULL)` per RTF global, registered in the persistRVT chain
    /// (:1208) and freed at context teardown (transform.c:757). A clone of
    /// the registered document; [`PRIMARY_DOC`] (the input) and an
    /// unregistered id answer `None`. The capi's RTF global road reads it to
    /// materialise the container into libxml2 memory.
    pub fn fragment_document(&self, doc: DocId) -> Option<Document> {
        if doc == PRIMARY_DOC {
            return None;
        }
        let frags = self.fragments.borrow();
        frags.get((doc - 1) as usize).cloned()
    }

    /// The document `xpctxt->doc` holds at a site that reads it — the engine's
    /// tracking of libxslt's field. EVERY road that installs a context node
    /// re-points it to the node's OWN document (transform.c:5093-5096
    /// apply-templates, :5553-5556 for-each, variables.c:860-862 a local
    /// variable, libxml2 2.11.9 xpath.c:11645-11647 a predicate candidate),
    /// EXCEPT a namespace node, which keeps the enclosing road's value — every
    /// re-point carries the `cur->type != XML_NAMESPACE_DECL` guard. The capi's
    /// host-function hook reads it to fill the mirror xpath context's `doc`
    /// field before calling the host's C callback: a host reads the pair
    /// (node, doc) and a node of another document than the context's is
    /// "document-external" to it.
    pub fn call_site_doc(&self, node: NodeRef) -> DocId {
        if self.node_kind(node) == Kind::Namespace {
            self.context_doc.get()
        } else {
            node.doc
        }
    }

    fn restore(&self, saved: SavedContext) {
        self.node.set(saved.node);
        *self.mode.borrow_mut() = saved.mode;
        *self.mode_uri.borrow_mut() = saved.mode_uri;
        self.context_size.set(saved.context_size);
        self.proximity_position.set(saved.proximity_position);
        // :5117 — `xpctxt->doc = oldXPDoc`.
        self.context_doc.set(saved.doc);
    }
}

/// The context fields `xsltApplyTemplates` saves and restores (:4862-4875,
/// :5117-5125). The C also saves `ctxt->document` and `ctxt->nodeList` —
/// single document, no nodeList, nothing to save. `doc` IS saved:
/// :4875 `oldXPDoc = xpctxt->doc`.
struct SavedContext {
    node: NodeId,
    mode: Option<String>,
    mode_uri: Option<String>,
    context_size: usize,
    proximity_position: usize,
    doc: DocId,
}

#[cfg(test)]
mod tests;
