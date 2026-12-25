//! Compiling the instructions of all template bodies into one table per kind, before the run starts (preproc.c).

use super::*;
use crate::lookup::MatchedTemplate;
use crate::pattern::ScopeCache;

/// The LOCAL names the `xsltStylePreCompute` chain recognizes (preproc.c:2208-2334, the
/// NON-refactored variant — `XSLT_REFACTORED` is not defined; `stylesheet`/`transform` share one
/// arm at :2296). An XSLT-namespace element whose local name is NOT here falls to the chain's FINAL
/// arm (:2335-2339): `xsltTransformError(NULL, style, inst, "xsltStylePreCompute: unknown
/// xsl:%s\n", inst->name)` + `style->warnings++` — non-fatal, the load and the run both SUCCEED.
/// The arm's guard reads `(style == NULL) || (style->forwards_compatible == 0)`, and the `style ==
/// NULL` disjunct is VACUOUS: the only callers (xslt.c:4930/5028, inside
/// `xsltParseTemplateContent`) early-return on a NULL style (:4907), so the live condition is
/// `forwards_compatible == 0` — a non-1.0/1.1 `@version` SUPPRESSES the warning entirely. This is
/// NOT [`XSLT_ELEMENTS`]: that is the 24 REGISTERED elements (`element-available()`), this is the
/// parse-time chain's full name set — the top-level names (template/output/key/…) are in it because
/// a malformed NESTED one also reaches the chain and takes its own arm (an `errors++`, never the
/// unknown warning).
pub(super) const XSLT_PRECOMP_NAMES: &[&str] = &[
    "apply-templates",
    "with-param",
    "value-of",
    "copy",
    "copy-of",
    "if",
    "when",
    "choose",
    "for-each",
    "apply-imports",
    "attribute",
    "element",
    "text",
    "sort",
    "comment",
    "number",
    "processing-instruction",
    "call-template",
    "param",
    "variable",
    "otherwise",
    "template",
    "output",
    "preserve-space",
    "strip-space",
    "stylesheet",
    "transform",
    "key",
    "message",
    "attribute-set",
    "namespace-alias",
    "include",
    "import",
    "decimal-format",
    "fallback",
    "document",
];

/// A compiled `xsl:apply-templates` — libxslt's `xsltStylePreComp` for
/// XSLT_FUNC_APPLYTEMPLATES (preproc.c:1585), limited to the fields the
/// runtime reads: the `@mode` split and the compiled `@select`.
#[derive(Debug, Clone)]
pub(super) struct CompiledApply {
    /// `comp->mode` — the `@mode` local part (None when the attribute is
    /// absent or binding-less-empty... an empty value is a QName error).
    pub(super) mode: Option<String>,
    /// `comp->modeURI` — the `@mode` URI (None when unprefixed).
    pub(super) mode_uri: Option<String>,
    /// `comp->comp` — the parsed `@select` (None when the attribute is absent).
    pub(super) select: Option<Expr>,
    /// The select's compiled-op recursion depth, computed once at engine start
    /// (0 when there is no select) so the runtime hands it to `eval_with_depth`
    /// instead of walking the AST per eval — the shape of `CompiledValueOf.depth`.
    pub(super) depth: usize,
}

/// A compiled `xsl:call-template` — libxslt's `xsltCallTemplateComp`
/// (preproc.c:1546): the mandatory `@name` QName (xsltGetQNameProperty
/// mandatory=1, preproc.c:1571 — a missing name is style->errors++ → the load
/// fails). `templ` is libxslt's OWN `comp->templ` cache (transform.c:4744-4747
/// — `if (comp->templ == NULL) comp->templ = xsltFindTemplate(ctxt, comp->name,
/// comp->ns)`): the named registry and the import chain are fixed at load, so
/// TransformContext::new resolves each call ONCE at engine start and the
/// runtime reads the cache — no per-call chain scan, registries Vec, or
/// lookup-key allocation.
#[derive(Debug, Clone)]
pub(super) struct CompiledCall {
    /// `comp->name` — the template's local name.
    pub(super) name: String,
    /// `comp->ns` — the template's namespace URI (None when unprefixed).
    pub(super) ns_uri: Option<String>,
    /// The resolved template — libxslt's `comp->templ` (imports.c:403
    /// `xsltFindTemplate`: the first chain style declaring the (name, nameURI)
    /// wins). None when no template in the chain carries it — the runtime then
    /// LOGS on EVERY call, matching the C, whose `comp->templ` stays NULL and
    /// retries (and re-logs) each time.
    pub(super) templ: Option<MatchedTemplate>,
}

/// A compiled `xsl:value-of` — libxslt's `xsltValueOfComp` (preproc.c:1205).
/// `@select` is MANDATORY (xsltValueOfComp :1242-1246 — absent → "select is
/// missing" → `style->errors++` → the load fails), and it is compiled at load
/// (:1248-1253 — a bad expression → `style->errors++`). `@disable-output-
/// escaping` is a warning-only validation (:1230-1238 — probed: any value is
/// accepted, "maybe"/"YES" included); `="yes"` sets `comp->noescape`,
/// which the runtime passes to `push_text_marked` so the serializer writes the
/// value raw (probes P1/P2/P2b: binding-less AND prefixed both match —
/// `xsltGetCNsProp` with XSLT_NAMESPACE).
#[derive(Debug, Clone)]
pub(super) struct CompiledValueOf {
    /// `comp->comp` — the parsed `@select` (always present: mandatory).
    pub(super) select: Expr,
    /// The select's compiled-op recursion depth (`compiled_op_depth`), computed
    /// ONCE here at engine start. libxslt's compiled form carries the depth
    /// implicitly (the op graph is fixed at compile), so the runtime hands this
    /// stored value to `eval_with_depth` and the per-eval AST walk is gone.
    pub(super) depth: usize,
    /// `comp->noescape` — `@disable-output-escaping="yes"` (preproc.c:1237).
    pub(super) noescape: bool,
    /// The in-scope namespace list at the instruction — libxslt's
    /// `comp->nsList` (preproc.c:2343-2355 builds one for EVERY XSLT item,
    /// "needed for XPath expressions"; transform.c:368 assigns it per eval).
    /// Same shape as [`CompiledTest::ns`]: the runtime installs THIS list,
    /// so the eval needs no per-call memo lookup.
    pub(super) ns: NsScope,
    /// The select contains a FUNCTION call — libxslt's persistent function
    /// table is consulted ONLY at a FUNCTION op, so a select without one
    /// never reaches the resolver and the eval passes `funcs: None`
    /// (no per-call [`CtxtFns`] build).
    pub(super) needs_funcs: bool,
    /// The select contains a PREFIXED name (node test, variable or function
    /// reference) — the in-scope list is consulted only to resolve those, so
    /// a select without one and without a function never reads the ns slot
    /// and the eval skips the install entirely.
    pub(super) needs_prefix: bool,
}

/// A compiled `xsl:if` / `xsl:when` — libxslt's `xsltIfComp` (preproc.c:1668)
/// and `xsltWhenComp` (:1714), which are identical in shape: the `@test` is
/// MANDATORY (`xsltGetCNsProp` with XSLT_NAMESPACE — absent → "test is not
/// defined" → `style->errors++` → the load fails) and compiled at load
/// (:1697-1703 / :1743-1749 — a bad expression → `style->errors++`).
/// `xsl:choose` itself carries NO compiled field (`xsltChooseComp`,
/// preproc.c:1637 — an empty precomp), and `xsl:otherwise` is never compiled
/// (:2280-2283 — psvi stays NULL), so neither needs an entry here.
#[derive(Debug, Clone)]
pub(super) struct CompiledTest {
    /// `comp->comp` — the parsed `@test` (always present: mandatory).
    pub(super) test: Expr,
    /// The test's compiled-op recursion depth, computed once at engine start so
    /// the runtime hands it to `eval_with_depth` — the shape of
    /// `CompiledValueOf.depth`.
    pub(super) depth: usize,
    /// The in-scope namespace list at the instruction — libxslt's
    /// `comp->nsList` (preproc.c:2343-2354 — the precompute walk stores
    /// `xmlGetNsList(inst->doc, inst)` on EVERY XSLT item) and what
    /// `xsltPreCompEvalToBoolean` (transform.c:424) assigns per eval. The
    /// runtime installs THIS list for the test — no per-eval lookup.
    pub(super) ns: NsScope,
}

/// A compiled `xsl:for-each` — `xsltForEachComp` (preproc.c:1760): the
/// `@select` is MANDATORY (:1784-1787 — absent → "select is missing" →
/// `style->errors++`) and compiled at load (:1789-1795). The `xsl:sort`
/// children are collected at RUNTIME (transform.c:5509-5540), not here.
#[derive(Debug, Clone)]
pub(super) struct CompiledForEach {
    /// `comp->comp` — the parsed `@select` (always present: mandatory).
    pub(super) select: Expr,
    /// The select's compiled-op recursion depth, computed once at engine start
    /// so the runtime hands it to `eval_with_depth` — the shape of
    /// `CompiledValueOf.depth`.
    pub(super) depth: usize,
}

/// A compiled `xsl:processing-instruction` — libxslt's
/// `xsltProcessingInstructionComp` (preproc.c:1125). The compile-time `@name`
/// read is `xsltEvalStaticAttrValueTemplate(style, inst, "name",
/// XSLT_NAMESPACE, &has_name)` (:1146) — cns_prop semantics (a binding-less
/// `name` on the xsl element matches). ABSENT → `has_name = false` → the
/// instruction is INERT at runtime (transform.c:4326 returns immediately). A
/// `{` in the value → `has_name = true`, `name = None` (dynamic — evaluated at
/// runtime with ns=NULL, transform.c:4329, the element-asymmetry REVERSED).
/// Otherwise the static value. `xsl:comment` needs NO compiled entry
/// (`xsltCommentComp`, preproc.c:1095, reads no attributes).
#[derive(Debug, Clone)]
pub(super) struct CompiledPi {
    /// `comp->name` — the static `@name` (None when dynamic or absent).
    pub(super) name: Option<String>,
    /// `comp->has_name` — false marks the instruction INERT (no `@name` at
    /// compile time). The runtime returns immediately.
    pub(super) has_name: bool,
}

/// A compiled `xsl:element` — libxslt's `xsltElementComp` (preproc.c:862),
/// limited to the fields the runtime reads. The COMPILE-time reads of
/// `name`/`namespace`/`use-attribute-sets` are NAME-ONLY (ns=NULL —
/// `xsltEvalStaticAttrValueTemplate`, preproc.c:898/912/967), while the runtime
/// reads use XSLT_NAMESPACE (probes e26/e27: a `foo:name` attribute is seen at
/// compile but not at runtime → "the attribute 'name' is missing").
#[derive(Debug, Clone)]
pub(super) struct CompiledElement {
    /// `comp->name` — the static `@name` (None when the attribute carries a
    /// `{}` expression → evaluated at runtime, transform.c:4087).
    pub(super) name: Option<String>,
    /// `comp->has_name` — false marks the instruction SKIPPED: the compile-time
    /// xml-prefix skip (preproc.c:954-961). The runtime returns immediately.
    pub(super) has_name: bool,
    /// `comp->has_ns` — false when `@namespace` is absent at compile time; the
    /// runtime then searches the stylesheet scope (transform.c:4176-4200).
    pub(super) has_ns: bool,
    /// `comp->ns` — the static `@namespace` (None when dynamic or absent). An
    /// empty value leaves `nsName` NULL at runtime → the undeclare branch.
    pub(super) ns: Option<String>,
    /// `comp->has_use` — `@use-attribute-sets` present (the attribute exists
    /// at compile time, bindings ignored — the name-only read).
    pub(super) has_use: bool,
    /// `comp->use` — the STATIC `@use-attribute-sets` value (None when the
    /// value carries a `{}` expression → evaluated at runtime with the
    /// name-only read, transform.c:4236-4241).
    pub(super) use_attr: Option<String>,
}

/// A compiled `xsl:attribute` — libxslt's `xsltAttributeComp`
/// (preproc.c:983), limited to the fields the runtime reads. The COMPILE-time
/// reads of `name`/`namespace` are NAME-ONLY (ns=NULL —
/// `xsltEvalStaticAttrValueTemplate`, preproc.c:1018/1033), while the runtime
/// reads use XSLT_NAMESPACE (attributes.c:847/907) — the SAME asymmetry as
/// `xsl:element` (probes A/B/C/D: a foreign-bound `f:name` is seen at compile
/// but not at runtime → "The attribute 'name' is missing"). There is NO
/// `use-attribute-sets` read here (unlike `xsltElementComp`), and NO compile-time
/// xml-prefix SKIP (that is `xsltElementComp` only, preproc.c:954-961 — probe
/// 23: `name="xml:a"` emits `xml:a="v"`).
#[derive(Debug, Clone)]
pub(super) struct CompiledAttribute {
    /// `comp->name` — the static `@name` (None when the attribute carries a
    /// `{}` expression → evaluated at runtime, attributes.c:845).
    pub(super) name: Option<String>,
    /// `comp->has_name` — always true when compilation succeeded (a missing
    /// `@name` is `style->errors++` → the load fails, preproc.c:1021-1026), so
    /// the runtime's `!comp->has_name` guard is unreachable. Kept for fidelity.
    pub(super) has_name: bool,
    /// `comp->has_ns` — false when `@namespace` is absent at compile time; the
    /// runtime then searches the stylesheet scope (attributes.c:933-954).
    pub(super) has_ns: bool,
    /// `comp->ns` — the static `@namespace` (None when dynamic or absent). An
    /// empty value leaves `nsName` NULL at runtime → the attribute is unbound.
    pub(super) ns: Option<String>,
}

/// The engine-start instruction compilation result — libxslt's load-time
/// `xsltParseTemplateContent` (xslt.c:4904) walk over every registered
/// template body, restricted to the instructions this code compiles. The walk
/// descends through ALL element children (xslt.c:5052) — xsl instructions and
/// literal result elements alike. A failing `select`/`mode`/`name` is
/// `style->errors++` → [`Error::Stylesheet`] (the load fails).
#[derive(Default)]
pub(super) struct InstructionSets {
    /// `xsl:apply-templates` instructions, keyed by their element node.
    pub(super) apply: NodeMap<CompiledApply>,
    /// Local `xsl:variable`/`xsl:param` declarations, keyed by their node.
    pub(super) variables: NodeMap<CompiledVar>,
    /// `xsl:call-template` instructions, keyed by their element node.
    pub(super) calls: NodeMap<CompiledCall>,
    /// `xsl:with-param` declarations, keyed by their element node.
    pub(super) with_params: NodeMap<CompiledVar>,
    /// `xsl:value-of` instructions, keyed by their element node.
    pub(super) value_of: NodeMap<CompiledValueOf>,
    /// Attribute value templates keyed by their ATTRIBUTE node — libxslt's
    /// per-attribute `attr->psvi` (`xsltCompileAttr`, attrvt.c:177).
    pub(super) avts: NodeMap<Avt>,
    /// `xsl:element` instructions, keyed by their element node.
    pub(super) elements: NodeMap<CompiledElement>,
    /// `xsl:if` / `xsl:when` instructions, keyed by their element node.
    pub(super) tests: NodeMap<CompiledTest>,
    /// `xsl:for-each` instructions, keyed by their element node.
    pub(super) foreach: NodeMap<CompiledForEach>,
    /// `xsl:copy-of` instructions, keyed by their element node.
    pub(super) copy_of: NodeMap<CompiledCopyOf>,
    /// `xsl:processing-instruction` instructions, keyed by their element node. `xsl:comment` needs
    /// NO entry (preproc.c:1095 reads no attrs).
    pub(super) pis: NodeMap<CompiledPi>,
    /// `xsl:attribute` instructions, keyed by their element node.
    pub(super) attributes: NodeMap<CompiledAttribute>,
    /// `xsl:sort` instructions, keyed by their element node —
    /// libxslt's per-node `psvi` (preproc.c:690).
    pub(super) sorts: NodeMap<CompiledSort>,
    /// `xsl:number` instructions, keyed by their element node —
    /// libxslt's per-node `psvi` (preproc.c:1409).
    pub(super) numbers: NodeMap<CompiledNumber>,
    /// Compiled `func:result` declarations keyed by their element node — libexslt's per-node `psvi`
    /// (`exsltInitElemPreComp`, functions.c:671-672, built by
    /// `exsltFuncResultComp` :585-694).
    pub(super) func_results: NodeMap<CompiledFuncResult>,
    /// `xsl:attribute-set` declarations keyed by (`ncname`, ns URI) —
    /// libxslt's `style->attributeSets` hash, RESOLVED (use-attribute-sets
    /// merged in) before the engine runs.
    pub(super) attr_sets: BTreeMap<(String, Option<String>), AttrSet>,
    /// Compiled `xsl:key` declarations — libxslt's `style->keys`, in
    /// document order.
    pub(super) keys: Vec<CompiledKey>,
    /// The nodes the walk MARKED as extension elements — libxslt's
    /// `cur->psvi == xsltExtMarker` (preproc.c:2357-2365), set by
    /// `xsltStylePreCompute` from the style that PARSED the node
    /// (xslt.c:5022-5023 → `xsltCheckExtPrefix(style, cur->ns->prefix)`). The
    /// runtime dispatch reads the mark instead of a token table (transform.c:
    /// 2828-2841 `cur->psvi != NULL`), so an imported document's elements are
    /// marked with the IMPORT's own tokens (xslt.c:6565 parses it as its OWN
    /// style) and the principal never sees them.
    pub(super) ext_marks: NodeHashSet,
}

/// The load errors the engine-start walk has COLLECTED so far.
///
/// libxslt's `style->errors++` arms do NOT stop the precompute walk: `xsltStylePreCompute`
/// (preproc.c:2191-2360) DISCARDS every comp function's return value, and
/// `xsltParseTemplateContent`'s loop (xslt.c:4932-5060) just moves on to the next child. A
/// stylesheet with TWO bad selects therefore prints TWO blocks + TWO pairs, in document order,
/// where the judge answers `1+`'s block/pair AND `a b`'s — and `xsltParseStylesheetUser`
/// (xslt.c:6715) rejects the load at the END, once the whole walk is done.
///
/// So the walk COLLECTS every payload and [`Self::into_error`] fails the load
/// with them all, joined. The CLI prints an `Error::Stylesheet` with a single
/// `eprintln!("{}", e.verbatim())` (sxsltproc main.rs), so the joined payload
/// lands every line in order with no plumbing. Same
/// COLLECT-and-fail shape.
/// One collected stderr payload, with the arm that wrote it. A
/// local `xsl:param`'s children arm is `style->warnings++` (preproc.c:1929-1931),
/// so the walk can record a line that does NOT reject the load — and it must still
/// print, in the order it was recorded (probed `own/case-p03`: the warning
/// comes BEFORE a later `xsl:variable`'s pair).
#[derive(Debug)]
pub(super) struct PendingLine {
    /// The already-formatted stderr text (the payload's own newlines included).
    pub(super) text: String,
    /// `true` for a `style->errors++` arm (the load fails), `false` for a
    /// `style->warnings++` arm.
    pub(super) fatal: bool,
    /// Whether it is one of the principal's `style->warnings`.
    pub(super) counted: bool,
    /// The element it is about, `None` for what is found after the whole walk.
    pub(super) node: Option<NodeId>,
}

#[derive(Default)]
pub(super) struct PendingDiags {
    /// Every collected payload, in record order (the C writes each as it happens).
    pub(super) lines: Vec<PendingLine>,
    /// The count of NON-fatal `style->warnings++` arms recorded
    /// while walking the PRINCIPAL (an imported style's own arms land on ITS
    /// counter, imports.c:171, so they are not counted here). [`Self::warnings`]
    /// is what [`crate::runtime::check_bodies`] hands the capi parse,
    /// which adds it to the parse-phase count for the mirror's `style->warnings`.
    pub(super) warnings: usize,
    /// `true` while the walk is over a chain style that is NOT the
    /// principal; [`Self::record_diag`] skips the count then.
    pub(super) in_import: bool,
    /// The element that is being compiled.
    pub(super) node: Option<NodeId>,
    /// `style->forwards_compatible` as it is where this element is parsed.
    pub(super) newer_version: bool,
}

impl PendingDiags {
    /// Record one load error and CONTINUE. `Err` is returned for anything that
    /// is NOT an `Error::Stylesheet`: those are our own bugs, not libxslt's
    /// `style->errors++` arms, so they still propagate immediately.
    pub(super) fn record(&mut self, e: Error) -> Result<(), Error> {
        match e {
            Error::Stylesheet(msg) => {
                self.push(msg, true);
                Ok(())
            }
            other => Err(other),
        }
    }

    /// [`Self::record`] for a check that already returned a `Result`.
    pub(super) fn record_result(&mut self, r: Result<(), Error>) -> Result<(), Error> {
        match r {
            Ok(()) => Ok(()),
            Err(e) => self.record(e),
        }
    }

    /// One compile arm: insert the value when the arm compiled, record its
    /// error when it did not. `insert` receives the compiled value.
    pub(super) fn arm<T>(
        &mut self,
        r: Result<T, Error>,
        insert: impl FnOnce(T),
    ) -> Result<(), Error> {
        match r {
            Ok(v) => insert(v),
            Err(e) => self.record(e)?,
        }
        Ok(())
    }

    /// The key road's recorder: [`compile_key`] reports failure through an
    /// `Option`, so a payload is the only way back — and every error that road
    /// raises IS a `style->errors++` arm (keys.c:381/392), i.e. a payload.
    pub(super) fn record_option(&mut self, e: Error) {
        self.push(e.verbatim().to_string(), true);
    }

    /// Record one [`CompileDiag`] — its lines flattened (the context line, when
    /// the arm has one, then the message) — as FATAL or as a warning.
    pub(super) fn record_diag(&mut self, d: CompileDiag, fatal: bool) {
        // Count the `style->warnings++` arms for the capi parse's
        // `style->warnings`. The arms record here (not through [`DiagSink`]
        // alone), so the count lives at THIS chokepoint, keyed on the diag's
        // SEVERITY: an imported style's own arms land on ITS counter
        // (imports.c:171), so a line recorded while walking a non-principal
        // chain style (`in_import`) or already marked `imported` (the parse-phase
        // road) is NOT counted. The Error-severity lines (the
        // libxml2 XPath block at 16409-style sites, the deferred-attr pair) are
        // `errors++` arms or report-only and never count.
        let counted =
            d.severity == DiagSeverity::Warning && !fatal && !self.in_import && !d.imported;
        self.warnings += usize::from(counted);
        self.take_notes();
        self.lines.push(PendingLine {
            text: compile_diag_lines(&[d]).join("\n"),
            fatal,
            counted,
            node: self.node,
        });
    }

    /// The load fails for a reason that was printed when the stylesheet was compiled.
    pub(super) fn fail_reported(&mut self) {
        self.push(String::new(), true);
    }

    /// Take the lines of `-v` that were written since the last message.
    pub(super) fn take_notes(&mut self) {
        for text in crate::verbose::take_notes() {
            self.lines.push(PendingLine {
                text,
                fatal: false,
                counted: false,
                node: self.node,
            });
        }
    }

    pub(super) fn push(&mut self, text: String, fatal: bool) {
        self.take_notes();
        self.lines.push(PendingLine {
            text,
            fatal,
            counted: false,
            node: self.node,
        });
    }

    /// Finish the walk. When ANY payload is fatal, the load fails with everything
    /// collected — warnings included, in the order they were recorded, because
    /// libxslt writes them all as they happen and the CLI prints one verbatim
    /// payload. When NOTHING is fatal the load succeeds, and the
    /// warnings are printed HERE (the walk is over, so their order is already
    /// right) — libxslt's handler writes them to stderr unconditionally
    /// (xsltutils.c:761-785), and `xsltproc.c:852` only checks `cur->errors`.
    ///
    /// `emit` selects that printing: the capi's capture walk runs
    /// the SAME walk with `emit: false` (the engine-start run prints them, and a
    /// host must not see them twice), and takes [`Self::warnings`] back as the
    /// count. On the FATAL path the count is dropped: libxslt answers NULL there
    /// (xslt.c:6715), so `style->warnings` is unobservable — our engine fails the
    /// run the same way at apply time.
    pub(super) fn into_error(self, emit: bool) -> Result<usize, Error> {
        if !self.lines.iter().any(|l| l.fatal) {
            if emit {
                for l in &self.lines {
                    crate::stderr::line(format_args!("{}", l.text));
                }
            }
            return Ok(self.warnings);
        }
        Err(Error::Stylesheet(
            self.lines
                .iter()
                .map(|l| l.text.as_str())
                .filter(|text| !text.is_empty())
                .collect::<Vec<_>>()
                .join("\n"),
        ))
    }
}

/// [`DiagSink`] for the engine-start walk: a warning line is
/// recorded NON-fatal, so it is printed in the order it was recorded and never
/// rejects the load on its own.
impl DiagSink for PendingDiags {
    fn record_warning(&mut self, diag: CompileDiag) {
        // The count lives in [`Self::record_diag`] (the arms record there too).
        self.record_diag(diag, false);
    }

    fn record_error(&mut self, error: Error) -> Result<(), Error> {
        self.record(error)
    }
}

/// Index a style's artifact list by its element NodeId, so one
/// `top_level` entry can reach its artifact in O(1) (the C dispatches on the
/// element it is looking at, xslt.c:6172-6245). FIRST wins, like the C's
/// append-only lists (duplicate keys are allowed, keys.c:405).
pub(super) fn index_by_node<T>(items: &[T], node: impl Fn(&T) -> NodeId) -> NodeMap<usize> {
    let mut out = NodeMap::with_capacity_and_hasher(items.len(), Default::default());
    for (i, item) in items.iter().enumerate() {
        out.entry(node(item)).or_insert(i);
    }
    out
}

/// The import chain in libxslt's PARSE order — every style's own imports FIRST (document order,
/// recursively), then the style itself, so the principal comes LAST. xslt.c:6156-6170's first
/// top-level loop runs `xsltParseStylesheetImport` for every `xsl:import` BEFORE the second loop
/// (xslt.c:6172) touches anything else, and each import is parsed COMPLETELY at that point:
/// `xsltParseStylesheetImportedDoc` → `xsltParseStylesheetUser` → the imported style's OWN
/// `xsltParseStylesheetTop`, which runs ITS import loop first (imports.c:171, xslt.c:6565-6580). So
/// an imported file with a bad select prints its payload BEFORE the principal's own — probed p01
/// (one import), p02 (two imports, DOCUMENT order), p03 (a nested import, deepest first), p06 (keys
/// across the chain), p07 (an import's OWN include). p05 (a top-level variable in each style) is
/// blocked by A bad global `@select` fails at COMPILE phase, before this walk ever runs.
///
/// Each entry keeps its CHAIN (precedence) index. `chain` is
/// [`Stylesheet::import_chain`]: a PRE-ORDER walk with the imports in REVERSE
/// document order (imports.c:173-174 PREPENDS to `style->imports`), so the walk
/// position and the index are DIFFERENT things — `compile_key`'s `chain_pos`
/// and `chain_tables[i - 1]` need the PRECEDENCE position (keys.c:687,
/// attributes.c:684), not where the walk met the style.
pub(super) fn parse_order<'a>(chain: &[&'a Stylesheet]) -> Vec<(usize, &'a Stylesheet)> {
    let mut out = Vec::new();
    if let Some(&top) = chain.first() {
        push_parse_order(top, chain, &mut out);
    }
    out
}

/// [`parse_order`]'s recursion: the imports (in DOCUMENT order, each one's own
/// subtree first) and then `st` itself.
pub(super) fn push_parse_order<'a>(
    st: &'a Stylesheet,
    chain: &[&'a Stylesheet],
    out: &mut Vec<(usize, &'a Stylesheet)>,
) {
    for imp in st.imports.iter() {
        push_parse_order(imp, chain, out);
    }
    let pos = chain
        .iter()
        .position(|s| std::ptr::eq(*s, st))
        .expect("every chain style is reachable from the principal");
    out.push((pos, st));
}

/// The engine-start precompute walk. `emit` selects whether the walk's non-fatal
/// WARNING lines are printed to stderr when it finishes clean (the engine-start
/// road prints them, [`PendingDiags::into_error`]); [`check_bodies`]
/// runs the SAME walk with `emit: false` and takes the warning COUNT back instead.
/// The Ok payload carries `(sets, warnings)` — the count is the principal's own
/// `style->warnings` arms only (imported styles' are skipped at record time).
pub(super) fn compile_walk(
    style: &Stylesheet,
    emit: bool,
) -> Result<(InstructionSets, usize), Error> {
    let (sets, pending) = collect_walk(style)?;
    // The load fails HERE, once, with every payload the walk
    // collected — `xsltParseStylesheetUser` (xslt.c:6715) checks `style->errors`
    // after the whole precompute, not inside it. The clean path
    // hands the principal's warning COUNT back (printed when `emit`).
    let warnings = pending.into_error(emit)?;
    Ok((sets, warnings))
}

/// The walk itself: what it compiled, and every line it collected.
pub(super) fn collect_walk(style: &Stylesheet) -> Result<(InstructionSets, PendingDiags), Error> {
    let mut sets = InstructionSets::default();
    // Every pass below COLLECTS its load errors instead of
    // aborting — libxslt's precompute walk runs to the END of the stylesheet.
    let mut pending = PendingDiags::default();
    // Walk EVERY style in the chain. libxslt precompiles each
    // imported stylesheet's template/global bodies at LOAD
    // (`xsltParseStylesheetImportedDoc` → `xsltParseTemplateContent`), so a
    // failing select in an import rejects the run exactly as for the principal.
    // The merged arena makes every chain NodeId valid, so the NodeId-keyed
    // maps below no longer collide across styles. Attribute-sets keep the read path (imported sets
    // are READ, not compiled — the attrs MERGE of
    // attributes.c:629-647 stays ).
    // `i` is the CHAIN position — the same index `TransformContext::
    // chain` uses — so a key can name the style that DECLARED it (keys.c:687).
    let chain = style.import_chain();
    // attributes.c:368 xsltParseStylesheetAttributeSet — the top-level
    // `xsl:attribute-set` elements, in document order (xslt.c:6233). A bad
    // name rejects the load (style->errors++); an unexpected child is
    // stderr-only and does NOT. Every CHAIN style's
    // OWN sets are compiled too — libxslt parses an imported doc as its own
    // style (`xsltParseStylesheetImportedDoc` → `xsltParseStylesheetTop` →
    // `xsltParseStylesheetAttributeSet`, xslt.c:6565/171), so its children are
    // precomputed at LOAD with the imported style. The merged arena makes
    // their NodeIds valid in the shared instruction tables.
    // One table per chain position (`chain_tables[i - 1]` for
    // chain position i ≥ 1 — [`AttrSetTables`] indexes them the same way), so
    // the sets land in the SAME document-order walk as everything else.
    let mut attr_table: BTreeMap<(String, Option<String>), AttrSet> = BTreeMap::new();
    let mut chain_tables: Vec<BTreeMap<(String, Option<String>), AttrSet>> = Vec::new();
    for _ in 1..chain.len() {
        chain_tables.push(BTreeMap::new());
    }
    // The WALK is in libxslt's PARSE order — the imports'
    // subtrees depth-first, the principal LAST — while `i` stays the CHAIN
    // (precedence) position. `chain_tables[i - 1]` and `compile_key`'s
    // `chain_pos` are precedence indices, so they must NOT follow the walk.
    let order = parse_order(&chain);
    // `sets.keys` keeps CHAIN order — collected per chain
    // position here, flattened in precedence order below (keys.c:554-604 walks
    // `xsltNextImport`, not the parse order).
    let mut keys_by_pos: Vec<Vec<CompiledKey>> = vec![Vec::new(); chain.len()];
    // ONE pass per chain style over `top_level` in DOCUMENT order, dispatching per element kind —
    // libxslt's `xsltParseStylesheetTop` second loop (xslt.c:6172-6245). The old code ran five
    // separate passes (templates, globals, `func:function`s, keys, then the attribute sets), so a
    // bad `xsl:key` written BEFORE the template holding a bad select printed the key's payloads
    // LAST (probed: the judge answers the key's two blocks FIRST). An `xsl:include` needs no
    // special case: the fold splices the included root's entries INTO `top_level` at the include
    // element's position, which is exactly where libxslt parses it (imports.c:265 →
    // xsltParseStylesheetTop). ONE style per entry of `order`, in libxslt's PARSE order (imports'
    // subtrees first, the principal last); `i` is still the style's CHAIN position.
    for &(i, st) in &order {
        // The walk is over an IMPORTED style unless it is the
        // principal itself: its `style->warnings++` arms land on the imported
        // style's counter (imports.c:171), so [`DiagSink::record_warning`] must
        // not count them for the principal.
        pending.in_import = !std::ptr::eq(st, style);
        let tmpl_at = index_by_node(&st.registry.templates, |t| t.elem);
        let var_at = index_by_node(&st.globals, |g| g.node);
        let func_at = index_by_node(&st.func_defs, |d| d.node);
        let key_at = index_by_node(&st.keys, |k| k.inst);
        // The extension-prefix TOKENS in effect while this spine body
        // is parsed. libxslt registers an included root's tokens on the PARENT as
        // the include is parsed (imports.c:265 → xslt.c:6488) and reads them WHEN
        // THE BODY IS PARSED — the mark (xslt.c:5022-5029) and the inherited-ns
        // list (xslt.c:5419) — so a principal template written ABOVE the
        // `xsl:include` sees neither. `Stylesheet::ext_upto` carries the boundary.
        for (at, &(kind, node)) in st.top_level.iter().enumerate() {
            let ext = st.ext_tokens(node);
            pending.take_notes();
            pending.node = Some(node);
            pending.newer_version = st.newer_from.is_some_and(|from| at >= from);
            match kind {
                // `LiteralResultTemplate` rides the SAME arm —
                // an included literal-result root's implicit template is registered
                // by `add_folded_literal_template`, so its `elem` and
                // `owner_url` are in the registry exactly like an `xsl:template`'s;
                // only its POSITION on the spine is needed here.
                TopLevelKind::Template | TopLevelKind::LiteralResultTemplate => {
                    if let Some(&idx) = tmpl_at.get(&node) {
                        // An INCLUDED root's template body lives
                        // in that file's document, so its payloads name THAT file.
                        // No owner = the style's OWN body: the shared arena's URL
                        // is the PRINCIPAL's, so the fallback rides `doc_url`.
                        let owner = st.registry.templates[idx]
                            .owner_url
                            .as_deref()
                            .or(st.doc_url.as_deref());
                        let elem = st.registry.templates[idx].elem;
                        walk_body(&st.doc, owner, elem, &mut sets, st, &mut pending, ext)?;
                    }
                }
                // variables.c:2090/2152 — a global variable/param's content is
                // parsed by `xsltParseTemplateContent` at LOAD time, so the
                // instructions inside an RTF body are precomputed here too (a
                // failing select rejects the load, exactly as for template
                // bodies).
                TopLevelKind::Variable | TopLevelKind::Param => {
                    if let Some(&idx) = var_at.get(&node) {
                        let owner = st.globals[idx]
                            .owner_url
                            .as_deref()
                            .or(st.doc_url.as_deref());
                        let node = st.globals[idx].node;
                        walk_body(&st.doc, owner, node, &mut sets, st, &mut pending, ext)?;
                    }
                }
                // libexslt/functions.c:528: `exsltFuncFunctionComp`
                // calls `xsltParseTemplateContent(style, inst)` on the
                // `func:function` element BEFORE registering it, so the body is
                // precomputed at LOAD exactly like a template's content: EVERY
                // child is walked (the leading `xsl:param`s included), a failing
                // select rejects the load, and a `func:result` runs
                // `exsltFuncResultComp`'s validity checks (functions.c:594-655).
                // Each chain style walks its OWN definitions — an imported
                // document is parsed as a style of its own (xslt.c:6565). The
                // principal's `func_defs` ALSO carries the chain's merged copies
                // (`merge_chain_func_defs`, functions.c:141-172), but they are
                // not in its `top_level`, so each body is walked EXACTLY ONCE
                // here — the old pass walked the inherited copies a second time.
                TopLevelKind::Foreign => {
                    if let Some(&idx) = func_at.get(&node) {
                        let owner = st.func_defs[idx]
                            .owner_url
                            .as_deref()
                            .or(st.doc_url.as_deref());
                        let node = st.func_defs[idx].node;
                        walk_body(&st.doc, owner, node, &mut sets, st, &mut pending, ext)?;
                    }
                }
                // 11b-2: the chain's `xsl:key` declarations, principal
                // first (xsltCountKeys, transform.c:5745-5752 — nbKeys counts
                // the chain). A failed key COLLECTS instead of
                // aborting.
                TopLevelKind::Key => {
                    if let Some(&idx) = key_at.get(&node) {
                        if let Some(k) = compile_key(
                            &st.keys[idx],
                            i,
                            &st.doc,
                            st.doc_url.as_deref(),
                            &mut pending,
                        ) {
                            keys_by_pos[i].push(k);
                        }
                    }
                }
                TopLevelKind::AttributeSet => {
                    let table = if i == 0 {
                        &mut attr_table
                    } else {
                        &mut chain_tables[i - 1]
                    };
                    // An INCLUDED set's nested body lives in
                    // that file's document, so its payloads name THAT file — the
                    // fold stamped the top-level node (a set is not an artifact,
                    // so no `owner_url` rides along with one). No owner = the
                    // style's OWN set: the fallback rides `doc_url` (the shared
                    // arena's URL is the principal's).
                    let owner = st
                        .attr_set_owners
                        .iter()
                        .find(|(n, _)| *n == node)
                        .map(|(_, u)| u.as_str())
                        .or(st.doc_url.as_deref());
                    // A rejected set COLLECTS (xslt.c:6233's
                    // loop goes on to the next top-level element).
                    match compile_attribute_set(
                        st,
                        node,
                        table,
                        owner,
                        &mut sets,
                        &mut pending,
                        ext,
                    ) {
                        // `attribute_set_diagnostics` wrote the reason.
                        Err(Error::Stylesheet(_)) => pending.fail_reported(),
                        other => other?,
                    }
                }
                _ => {}
            }
        }
        // The templates the `top_level` spine does NOT carry —
        // every literal-result root's implicit `match="/"` template (xslt.c:6530-
        // 6545, whose `elem` is the DOCUMENT node). A style's OWN literal-result
        // root has an empty `top_level`, so this loop is its whole walk.
        // An INCLUDED literal-result root is NOT here any more —
        // `splice_include_top_level` puts a `LiteralResultTemplate` entry on the
        // spine at the include's position, so the arm above walks it there.
        pending.newer_version = st.forwards_compatible;
        let spine: NodeHashSet = st.top_level.iter().map(|&(_, node)| node).collect();
        for templ in &st.registry.templates {
            if !spine.contains(&templ.elem) {
                // An off-spine template is this style's OWN
                // literal-result root's implicit template (xslt.c:6530-6545), so
                // every token it registered is in effect.
                walk_body(
                    &st.doc,
                    templ.owner_url.as_deref().or(st.doc_url.as_deref()),
                    templ.elem,
                    &mut sets,
                    st,
                    &mut pending,
                    &st.extension_prefixes,
                )?;
            }
        }
    }
    // `sets.keys` is flattened in CHAIN (precedence) order —
    // keys.c:554-604 `xsltInitAllDocKeys` walks `style = ctxt->style` then
    // `xsltNextImport`, so a duplicate-named key's shared table is filled
    // principal-first no matter where the PARSE walk met it.
    for group in keys_by_pos {
        sets.keys.extend(group);
    }
    let mut chain_attr_sets: Vec<ChainAttrSets> = chain_tables
        .into_iter()
        .map(|table| ChainAttrSets { table })
        .collect();
    sets.attr_sets = attr_table;
    // attributes.c:701 xsltResolveStylesheetAttributeSet (xslt.c:6713) — the
    // use-attribute-sets references are flattened into each set's attrs list,
    // same-named imported sets are MERGED and removed from their style's table
    // (attributes.c:629-647), and every surviving imported set is MOVED into
    // the TOP style's table (attributes.c:684) — the runtime reads only that
    // one (attributes.c:1206-1208 "All attribute sets were moved to the top
    // stylesheet").
    pending.take_notes();
    pending.node = None;
    let resolved = resolve_attr_sets(&mut sets.attr_sets, &sets.attributes, &mut chain_attr_sets);
    pending.record_result(resolved)?;
    pending.take_notes();
    // libxslt looks a called template up at the first call and keeps it (transform.c:4744-4747). None stays None: the
    // call reports it each time.
    let registries: Vec<&TemplateRegistry> = chain.iter().map(|st| &st.registry).collect();
    for call in sets.calls.values_mut() {
        call.templ = find_template(&registries, &call.name, call.ns_uri.as_deref());
    }
    Ok((sets, pending))
}

/// The engine-start walk, PRINTING its warning lines (the
/// engine-start road; [`compile_walk`] with `emit: false` is the capture road).
pub(super) fn compile_instructions(style: &Stylesheet) -> Result<InstructionSets, Error> {
    compile_walk(style, !style.bodies_checked).map(|(sets, _)| sets)
}

/// Walk one body's instructions.
///
/// `owner_url` is the URL of the DOCUMENT the body lives in
/// when it is NOT the style's own — an `xsl:include`d root's template, global or
/// `func:function` body. Every node inside it belongs to that file, so the
/// engine-start payload's context line names THAT file: `xsltPrintErrorContext`
/// reads `node->doc->URL` (xsltutils.c:695-696), and the merged arena gives
/// every node the principal's document. `None` = the declaring chain style's own
/// document. A body never contains an `xsl:include` (top level only), so ONE
/// override covers the whole subtree.
/// `ext` is the extension-prefix TOKENS in effect while this body is parsed — a prefix of the
/// walking style's `extension_prefixes`, cut at
/// the body's position on the spine. It is NOT the whole list: an `xsl:include`
/// registers its root's tokens on the PARENT as the include is parsed
/// (imports.c:265 → xslt.c:6488), and the mark is made here
/// (xslt.c:5022-5029 → preproc.c:2357-2365), so a principal template written
/// ABOVE the `xsl:include` is marked WITHOUT them.
pub(super) fn walk_body(
    doc: &Document,
    owner_url: Option<&str>,
    node: NodeId,
    sets: &mut InstructionSets,
    style: &Stylesheet,
    pending: &mut PendingDiags,
    ext: &[String],
) -> Result<(), Error> {
    // EVERY arm below COLLECTS its load error and the loop
    // carries on — preproc.c:2191-2360 `xsltStylePreCompute` discards each comp
    // function's return value, so `style->errors++` never stops the walk.
    //
    // A list of what is left and no recursion: a stylesheet can be nested deeper than our stack allows.
    let mut left: Vec<NodeId> = doc.children(node).iter().rev().copied().collect();
    let mut scopes = ScopeCache::default();
    while let Some(child) = left.pop() {
        if doc.get(child).kind != NodeKind::Element {
            continue;
        }
        pending.node = Some(child);
        if is_xslt_elem(doc, child) {
            match doc.get(child).name.as_str() {
                "apply-templates" => {
                    // `compile_apply` records its own pairs.
                    if let Some(v) = compile_apply(doc, owner_url, child, pending) {
                        sets.apply.insert(child, v);
                    }
                }
                "variable" => {
                    // `compile_var` records its own pairs; `None`
                    // means one of them was fatal (the load fails at the end).
                    if let Some(v) = compile_var(doc, owner_url, child, VarKind::Variable, pending)
                    {
                        sets.variables.insert(child, v);
                    }
                }
                "param" => {
                    if fixed() && !is_param_at_the_start(doc, child) {
                        let text = "element param is only allowed at the start of a template";
                        pending.record_option(comp_error(doc, owner_url, child, text));
                    }
                    if let Some(v) = compile_var(doc, owner_url, child, VarKind::Param, pending) {
                        sets.variables.insert(child, v);
                    }
                }
                "call-template" => {
                    // `compile_call` records its own pairs.
                    if let Some(v) = compile_call(doc, owner_url, child, pending) {
                        sets.calls.insert(child, v);
                    }
                }
                "with-param" => {
                    // preproc.c:1332 xsltWithParamComp — same shape as a param,
                    // but every message names `xsl:with-param` and the children
                    // arm is a WARNING (:1373-1378), which the C prints too.
                    let parents = ["apply-templates", "call-template"];
                    pending.record_result(check_parent_element(
                        doc, style, owner_url, child, &parents,
                    ))?;
                    if let Some(v) = compile_var(doc, owner_url, child, VarKind::WithParam, pending)
                    {
                        sets.with_params.insert(child, v);
                    }
                }
                "value-of" => {
                    // preproc.c:1205 xsltValueOfComp — @select mandatory.
                    // compile_value_of RECORDS its
                    // disable-output-escaping warning, so its result is built
                    // FIRST and only then handed to `arm` (the two mutable
                    // borrows of `pending` do not overlap — the first ends when
                    // compile_value_of returns, as in the `sort` arm below).
                    let val =
                        compile_value_of(doc, owner_url, child, &mut scopes, Some(&mut *pending));
                    pending.arm(val, |v| {
                        sets.value_of.insert(child, v);
                    })?;
                }
                "element" => {
                    // preproc.c:862 xsltElementComp.
                    pending.arm(compile_element(doc, owner_url, child), |v| {
                        sets.elements.insert(child, v);
                    })?;
                }
                "if" => {
                    // preproc.c:2224-2226 xsltIfComp.
                    pending.arm(
                        compile_test(doc, owner_url, child, "if", &mut scopes),
                        |v| {
                            sets.tests.insert(child, v);
                        },
                    )?;
                }
                "when" => {
                    // preproc.c:2227-2229 xsltWhenComp — compiled for ANY
                    // xsl:when, whatever its parent, which is checked first.
                    pending.record_result(check_parent_element(
                        doc,
                        style,
                        owner_url,
                        child,
                        &["choose"],
                    ))?;
                    pending.arm(
                        compile_test(doc, owner_url, child, "when", &mut scopes),
                        |v| {
                            sets.tests.insert(child, v);
                        },
                    )?;
                }
                "otherwise" => {
                    // preproc.c:2280-2283 — xsl:otherwise is NEVER compiled
                    // (psvi stays NULL), but xsltCheckParentElement requires its
                    // DIRECT parent to be xsl:choose:
                    // a stray otherwise → style->errors++ → the load fails. The
                    // C's follow-up xsltCheckInstructionElement is unreachable
                    // here (every walked body has a template/variable/
                    // func:function ancestor).
                    pending.record_result(check_parent_element(
                        doc,
                        style,
                        owner_url,
                        child,
                        &["choose"],
                    ))?;
                }
                "for-each" => {
                    // preproc.c:2233-2235 xsltForEachComp.
                    pending.arm(compile_for_each(doc, owner_url, child), |v| {
                        sets.foreach.insert(child, v);
                    })?;
                }
                "copy-of" => {
                    // preproc.c:1159 xsltCopyOfComp — @select mandatory.
                    pending.arm(compile_copy_of(doc, owner_url, child), |v| {
                        sets.copy_of.insert(child, v);
                    })?;
                }
                "processing-instruction" => {
                    // preproc.c:1125 xsltProcessingInstructionComp —
                    // @name is OPTIONAL at compile time (absent → has_name=0
                    // → inert at runtime).
                    pending.arm(compile_pi(doc, child), |v| {
                        sets.pis.insert(child, v);
                    })?;
                }
                "attribute" => {
                    // preproc.c:983 xsltAttributeComp — @name is
                    // MANDATORY (absent → style->errors++ → the load fails).
                    pending.arm(compile_attribute(doc, owner_url, child), |v| {
                        sets.attributes.insert(child, v);
                    })?;
                }
                "sort" => {
                    // preproc.c:2256-2259 — the PARENT check first (a stray
                    // sort → style->errors++ → the load fails),
                    // then xsltSortComp.
                    pending.record_result(check_parent_element(
                        doc,
                        style,
                        owner_url,
                        child,
                        &["apply-templates", "for-each"],
                    ))?;
                    if let Some(v) = compile_sort(doc, owner_url, child, pending) {
                        sets.sorts.insert(child, v);
                    }
                }
                "number" => {
                    // preproc.c:1390 xsltNumberComp — NO parent check:
                    // xsltCheckInstructionElement is unreachable here (the only
                    // bodies walked are template, global variable/param and
                    // func:function bodies, whose parent chain always reaches
                    // xsl:template / xsl:variable / func:function). A failing
                    // @count/@from pattern is
                    // style->errors++ → the load fails.
                    // compile_number RECORDS its `@level` /
                    // `@letter-value` warnings through `pending`, so its result is
                    // built FIRST (the borrows do not overlap, as in `sort`).
                    let num = compile_number(doc, owner_url, child, Some(&mut *pending));
                    pending.arm(num, |v| {
                        sets.numbers.insert(child, v);
                    })?;
                }
                "template" | "output" | "preserve-space" | "strip-space" | "key"
                | "attribute-set" | "namespace-alias" | "include" | "import" | "decimal-format"
                | "stylesheet" | "transform" => {
                    pending.record_result(check_top_level(doc, owner_url, child))?;
                }
                _ => {
                    // preproc.c:2335-2339 — the chain's FINAL arm: an XSLT-namespace element whose
                    // local name is not one of [`XSLT_PRECOMP_NAMES`] prints `xsltStylePreCompute:
                    // unknown xsl:%s` at its OWN position (the context line is the element's) and
                    // does `style->warnings++` — non-fatal, the load AND the run SUCCEED (probed:
                    // the pair, exit 0, empty stdout; nested inside xsl:if it warns too,
                    // `unknown-nested.xsl`; the known names — comment/copy/fallback/… — print
                    // NOTHING, `known-comment.xsl`/`known-copy.xsl`). The guard's `style == NULL`
                    // disjunct is vacuous (see the const's doc), so the live condition is
                    // `!forwards_compatible` as it is at this place: a file included later doesn't
                    // count yet. The runtime
                    // dispatch is untouched: the unknown element still runs its `xsl:fallback`
                    // children (bug-60).
                    let name = doc.get(child).name.clone();
                    if !pending.newer_version && !XSLT_PRECOMP_NAMES.contains(&name.as_str()) {
                        pending.record_warning(diag_warning_inst(
                            doc,
                            owner_url,
                            child,
                            format!("xsltStylePreCompute: unknown xsl:{name}"),
                        ));
                    }
                }
            }
        } else if is_extension_element(doc, child, ext) {
            // xslt.c:5022-5029 — a marked extension element takes the
            // PRECOMPUTE branch (`xsltStylePreCompute`), so its attributes are
            // never compiled (probed) and the module's element comp runs.
            // `xsltStylePreCompute` also FLAGS the node
            // (preproc.c:2357-2365, `inst->psvi = xsltExtMarker`), and the
            // runtime dispatch reads that flag — so the mark is recorded here,
            // with the tokens of the style that PARSED this body (`style`), not
            // the principal's.
            sets.ext_marks.insert(child);
            // The only module element registered is `result`
            // (libexslt/functions.c:833). Its comp
            // (`exsltFuncResultComp`, :585-694) is the VALIDATION of
            // functions.c:594-655 — every violation is `style->errors++`, which
            // fails the stylesheet load — FOLLOWED BY the `@select`
            // precompilation of :676-682, which is silent on a broken
            // expression and so never rejects a load.
            let href = doc.namespace_uri(child).unwrap_or("");
            if crate::extensions::extras()
                .lookup_element(href, &doc.get(child).name)
                .is_some_and(|e| e == crate::extensions::ExtElement::FuncResult)
            {
                pending.arm(compile_func_result(doc, child), |v| {
                    sets.func_results.insert(child, v);
                })?;
            }
        } else {
            // xslt.c:5030-5047 — every OTHER element in the body (a literal
            // result element) gets its attributes precompiled for AVTs.
            for &attr in doc.attributes(child) {
                let avt = compile_avt(doc, attr, owner_url);
                if matches!(&avt, Ok(Some(avt)) if avt.stray_brace) {
                    // attrvt.c:321-325: a message, but no error of the stylesheet.
                    let name = &doc.get(attr).name;
                    let text = format!("Attribute '{name}': The AVT has an unmatched '}}'.");
                    // The rest of the value is lost, so the corrected mode refuses it (XSLT 7.6.2).
                    pending.record_diag(diag_at_inst(doc, owner_url, child, text), fixed());
                }
                pending.arm(avt, |avt| {
                    if let Some(avt) = avt {
                        sets.avts.insert(attr, avt);
                    }
                })?;
            }
        }
        left.extend(doc.children(child).iter().rev());
    }
    Ok(())
}

/// Compile a local `xsl:call-template` — `xsltCallTemplateComp`
/// (preproc.c:1546): the mandatory `@name` QName (xsltGetQNameProperty
/// mandatory=1, preproc.c:1571 — a missing name is style->errors++ → the load
/// fails). The template index is resolved at call time (find_template).
///
/// RECORDS into [`PendingDiags`] instead of throwing, the
/// [`compile_var`] shape. EVERY arm of `xsltGetQNameProperty`
/// (:1274-1296) is an `xsltTransformError` PAIR at the element — the
/// `xsltPrintErrorContext` context line and then the message — and the C writes
/// it AS IT HAPPENS (probe `own/call`:
/// `compilation error: file style.xsl line 7 element call-template` +
/// `No namespace bound to prefix 'zz'.`). Throwing alone printed the message
/// with no context line, because the CLI prints one verbatim payload.
///
/// `owner_url` names the DECLARING file for an `xsl:include`d body: `xsltPrintErrorContext` reads
/// `node->doc->URL`
/// (xsltutils.c:695-696), which the merged arena no longer distinguishes —
/// probe `own/inc-2` answers `file inc.xsl line 4 element call-template`.
pub(super) fn compile_call(
    doc: &Document,
    owner_url: Option<&str>,
    inst: NodeId,
    pending: &mut PendingDiags,
) -> Option<CompiledCall> {
    let mut fatal = false;
    let mut name = String::new();
    let mut ns_uri = None;
    // --- `@name`: preproc.c:1273-1313, mandatory. --------------------------
    match cns_prop(doc, inst, "name", XSLT_NS) {
        None => {
            // :1275-1279 — `style->errors++`.
            fatal = true;
            pending.record_diag(
                diag_at_inst(
                    doc,
                    owner_url,
                    inst,
                    "The attribute 'name' is missing.".to_string(),
                ),
                true,
            );
        }
        Some(raw) => {
            if !validate_qname(raw) {
                // :1284-1289 — the RAW value and the C format string's trailing
                // period (the same wording [`compile_var`] and
                // `compile_global_var` carry).
                fatal = true;
                pending.record_diag(
                    diag_at_inst(
                        doc,
                        owner_url,
                        inst,
                        format!("The value '{raw}' of the attribute 'name' is not a valid QName."),
                    ),
                    true,
                );
            } else {
                // preproc.c:1571 → `xsltGetQNameURI2` WITH the style, so the arm
                // is the DICTIONARY pair (xsltutils.c:953-958). No sink is
                // threaded to `get_qname_uri` here (the reach
                // problem), so the pair is built from the rejection text — the
                // SAME string the C writes, so the two cannot drift.
                match get_qname_uri(
                    doc,
                    inst,
                    raw,
                    QNameSite::Dictionary,
                    DiagSeverity::Error,
                    None,
                ) {
                    Ok(v) => {
                        name = v.0;
                        ns_uri = v.1;
                    }
                    Err(e) => {
                        fatal = true;
                        pending.record_diag(
                            diag_at_inst(doc, owner_url, inst, e.verbatim().to_string()),
                            true,
                        );
                    }
                }
            }
        }
    }
    if fatal {
        return None;
    }
    // `templ` is resolved at engine start (TransformContext::new) — libxslt's
    // `comp->templ` cache, filled on the first call (transform.c:4744-4747).
    Some(CompiledCall {
        name,
        ns_uri,
        templ: None,
    })
}

/// What a compiled select consults at eval time — the two resolver gates of
/// [`CompiledValueOf`]. libxslt keeps ONE persistent XPath context per
/// transform (`ctxt->xpathCtxt`, transform.c:636) whose function table is
/// registered once (`XSLT_REGISTER_FUNCTION_LOOKUP`) and only reached at a
/// FUNCTION op; our per-call [`CtxtFns`] build is that table's equivalent, so
/// a select with no function call never needs it. The in-scope ns list is
/// consulted only to resolve a PREFIXED name (node test, variable or function
/// reference), so a select with no prefixed name and no function never reads
/// the ns slot.
pub(super) struct ExprNeeds {
    /// Any FUNCTION call anywhere in the AST (top level, arguments,
    /// predicates, path bases).
    pub(super) functions: bool,
    /// Any name carrying a prefix — `NameTest::Named`/`PrefixedAll`, a
    /// variable or function QName. The `xml` prefix is special-cased by the
    /// evaluator without a lookup (axes.rs:56, functions.rs:261), so
    /// counting it here is conservative: it only ever installs a scope that
    /// turns out to be unused.
    pub(super) prefixed_names: bool,
}

/// Classify a compiled select — one walk at engine start, the result rides on
/// the compiled entry (the same shape as the `comp->nsList`/`comp->templ`
/// caches). Exhaustive over every [`Expr`] variant: the evaluator consults
/// `funcs` ONLY at a function dispatch (eval/functions.rs:181), `prefixes`
/// ONLY at a prefixed name (eval/axes.rs:59, eval/functions.rs:264,
/// eval.rs:1330), so a miss would change behaviour — the tests pin each
/// nesting road (predicate, argument, path base).
pub(super) fn expr_needs(expr: &Expr) -> ExprNeeds {
    let mut needs = ExprNeeds {
        functions: false,
        prefixed_names: false,
    };
    walk_expr_needs(expr, &mut needs);
    needs
}

fn walk_expr_needs(expr: &Expr, needs: &mut ExprNeeds) {
    match expr {
        Expr::Or(lhs, rhs)
        | Expr::And(lhs, rhs)
        | Expr::Union(lhs, rhs)
        | Expr::Equal { lhs, rhs, .. }
        | Expr::Relational { lhs, rhs, .. }
        | Expr::Additive { lhs, rhs, .. }
        | Expr::Multiplicative { lhs, rhs, .. } => {
            walk_expr_needs(lhs, needs);
            walk_expr_needs(rhs, needs);
        }
        Expr::Unary { expr: inner, .. } | Expr::Grouped(inner) => {
            walk_expr_needs(inner, needs);
        }
        Expr::Filter { target, predicates } => {
            walk_expr_needs(target, needs);
            for p in predicates {
                walk_expr_needs(p, needs);
            }
        }
        Expr::Variable(q) => {
            if q.prefix.is_some() {
                needs.prefixed_names = true;
            }
        }
        // The stream marker is a pure tree walk: it consults neither `funcs`
        // nor `prefixes`.
        Expr::Literal(_) | Expr::Number(_) | Expr::StreamWalk { .. } => {}
        // The multi-step ANY marker IS evaluated through its body, so the body's
        // functions and prefixed names are needed.
        Expr::StreamDocOrder { inner } => {
            walk_expr_needs(inner, needs);
        }
        Expr::Function { name, args } => {
            needs.functions = true;
            if name.prefix.is_some() {
                needs.prefixed_names = true;
            }
            for arg in args {
                walk_expr_needs(arg, needs);
            }
        }
        Expr::Path(path) => {
            if let safexslt_xpath::ast::Basis::Expr(base) = &path.basis {
                walk_expr_needs(base, needs);
            }
            for step in &path.steps {
                match &step.test {
                    safexslt_xpath::ast::NodeTest::Name(
                        safexslt_xpath::lexer::NameTest::Named {
                            prefix: Some(_), ..
                        },
                    ) => needs.prefixed_names = true,
                    safexslt_xpath::ast::NodeTest::Name(
                        safexslt_xpath::lexer::NameTest::PrefixedAll { .. },
                    ) => needs.prefixed_names = true,
                    _ => {}
                }
                for p in &step.predicates {
                    walk_expr_needs(p, needs);
                }
            }
        }
    }
}

/// Compile a local `xsl:value-of` — `xsltValueOfComp` (preproc.c:1205): the
/// MANDATORY `@select` (xsltGetCNsProp, :1240-1246 — absent → "select is
/// missing" → `style->errors++` → the load fails) and its compiled expression
/// (:1248-1253 — a bad expression → `style->errors++`). `@disable-output-
/// escaping` (:1227-1239) is read with [`cns_prop`] + XSLT_NS — `xsltGetCNsProp`
/// matches a binding-less attribute on an xsl element AND a prefixed one (probe
/// P2) — and "yes" (case-sensitive) sets `noescape`; any other value is
/// warning-only (`style->warnings++`, accept/reject unchanged).
///
/// That warning arm is RECORDED through `warn` (preproc.c: 1230-1238, `style->warnings++` at
/// :1237), and the read happens BEFORE `@select` (:1227 vs :1240) so its line lands in front of a
/// missing-`select` pair — the C's own order (probed: exit 0, four pairs, `<o1>a</o1>` …
/// `<o6>f</o6>`). The arm sees the RAW attribute value (`xsltGetCNsProp` does not evaluate AVTs),
/// so an EMPTY value and a DYNAMIC one (`{v}`) warn too.
pub(super) fn compile_value_of(
    doc: &Document,
    owner_url: Option<&str>,
    inst: NodeId,
    scopes: &mut ScopeCache,
    mut warn: Option<&mut dyn DiagSink>,
) -> Result<CompiledValueOf, Error> {
    // preproc.c:1227-1239 — read first, warn second, then `@select`.
    let doe = cns_prop(doc, inst, "disable-output-escaping", XSLT_NS);
    if let Some(v) = doe {
        if v != "yes" && v != "no" {
            if let Some(s) = warn.as_mut() {
                s.record_warning(diag_warning_inst(
                    doc,
                    owner_url,
                    inst,
                    "xsl:value-of : disable-output-escaping allows only yes or no".to_string(),
                ));
            }
        }
    }
    let noescape = doe == Some("yes");
    let select_raw = cns_prop(doc, inst, "select", XSLT_NS)
        .ok_or_else(|| comp_error(doc, owner_url, inst, "xsl:value-of : select is missing"))?;
    // libxslt raises libxml2's `XPath error :` block FIRST (inside xmlXPathCompile) and THEN the
    // xsltTransformError pair. `compile_located` keeps the raise offset.
    let select = crate::streampat::compile_located(select_raw).map_err(|le| {
        Error::Stylesheet(crate::compile::engine_xpath_error(
            doc,
            owner_url,
            inst,
            select_raw,
            &le,
            &format!("xsl:value-of : could not compile select expression '{select_raw}'"),
        ))
    })?;
    // The in-scope list is built HERE, at engine start, exactly where
    // libxslt builds it (preproc.c:2343-2355 — the precompute walk stores
    // `xmlGetNsList(inst->doc, inst)` on EVERY XSLT item), so the runtime
    // installs the compiled entry's OWN list (transform.c:368) instead of a
    // per-eval memo lookup — the same shape as [`compile_test`]. The walk is
    // pure over the (read-only) stylesheet tree, so it can never differ from
    // the list the transform would build for the same node.
    let ns = scopes.of(doc, inst);
    // The resolver gates — the select's OWN property, classified once here so
    // the runtime builds nothing the eval never consults.
    let needs = expr_needs(&select);
    let depth = compiled_op_depth(&select);
    Ok(CompiledValueOf {
        select,
        depth,
        noescape,
        ns,
        needs_funcs: needs.functions,
        needs_prefix: needs.prefixed_names,
    })
}

/// Compile an `xsl:if` / `xsl:when` `@test` — `xsltIfComp` (preproc.c:1668) /
/// `xsltWhenComp` (:1714). Both are identical: `xsltGetCNsProp(inst, "test",
/// XSLT_NAMESPACE)` (:1690 / :1736 — a binding-less OR prefixed `test` both
/// match, so this is `cns_prop`, not `plain_attr`), mandatory (absent → "test
/// is not defined" → `style->errors++` → the load fails) and compiled at load
/// (:1697 / :1743 — a bad expression → `style->errors++`). `kind` only feeds the
/// message text; the harness never compares it.
pub(super) fn compile_test(
    doc: &Document,
    owner_url: Option<&str>,
    inst: NodeId,
    kind: &str,
    scopes: &mut ScopeCache,
) -> Result<CompiledTest, Error> {
    let test_raw = cns_prop(doc, inst, "test", XSLT_NS).ok_or_else(|| {
        let text = format!("xsl:{kind} : test is not defined");
        comp_error(doc, owner_url, inst, &text)
    })?;
    // The block first, then the pair.
    let test = crate::streampat::compile_located(test_raw).map_err(|le| {
        Error::Stylesheet(crate::compile::engine_xpath_error(
            doc,
            owner_url,
            inst,
            test_raw,
            &le,
            &format!("xsl:{kind} : could not compile test expression '{test_raw}'"),
        ))
    })?;
    // The in-scope list is built HERE, at engine start, exactly where
    // libxslt builds it (preproc.c:2343-2354 — the precompute walk stores
    // `xmlGetNsList(inst->doc, inst)` on every item's precomp), so the
    // runtime installs the compiled test's OWN list for the evaluation
    // (transform.c:424 — `xpctxt->namespaces = comp->nsList`) instead of
    // looking one up per eval. The walk is pure over the (read-only)
    // stylesheet tree, so the list can never differ from the one the
    // transform would build for the same node.
    let ns = scopes.of(doc, inst);
    let depth = compiled_test_depth(&test);
    Ok(CompiledTest { test, depth, ns })
}

/// Compile an `xsl:for-each` — `xsltForEachComp` (preproc.c:1760): `@select`
/// via `xsltGetCNsProp` (:1782), mandatory (:1784-1787) and compiled at load
/// (:1789-1795). The `xsl:sort` children are a RUNTIME concern (transform.c:
/// 5509-5540 → xsltDoSortFunction), so nothing here touches them.
pub(super) fn compile_for_each(
    doc: &Document,
    owner_url: Option<&str>,
    inst: NodeId,
) -> Result<CompiledForEach, Error> {
    let select_raw = cns_prop(doc, inst, "select", XSLT_NS)
        .ok_or_else(|| comp_error(doc, owner_url, inst, "xsl:for-each : select is missing"))?;
    // The block first, then the pair.
    let select = crate::streampat::compile_located(select_raw).map_err(|le| {
        Error::Stylesheet(crate::compile::engine_xpath_error(
            doc,
            owner_url,
            inst,
            select_raw,
            &le,
            &format!("xsl:for-each : could not compile select expression '{select_raw}'"),
        ))
    })?;
    let depth = compiled_op_depth(&select);
    Ok(CompiledForEach { select, depth })
}

/// `xsltCheckParentElement` (preproc.c:164-205): the DIRECT parent of `inst`
/// must be an xsl element in the SAME namespace whose local name is one of
/// `allowed` (:180-186 — the parent's ns href equals inst's and its name
/// matches allow1/allow2); otherwise `style->errors++` → the load fails.
/// Wired for `xsl:sort` (allowed = apply-templates/for-each, probes
/// 42/43/33) and `xsl:otherwise`.
/// SKIPPED entirely for literal-result stylesheets (:169-171,
/// `style->literal_result`). The extension-ancestor escape (:188-200): walking
/// up from the parent, ANY ancestor in an extension namespace makes the element
/// allowed. Only modules get into `extInfos`: the functions one, and those of [`is_module_element`]. The C's parentless-instruction
/// error (:174-179) is unreachable: every body node has its parent.
pub(super) fn check_parent_element(
    doc: &Document,
    style: &Stylesheet,
    owner_url: Option<&str>,
    inst: NodeId,
    allowed: &[&str],
) -> Result<(), Error> {
    if style.kind == RootKind::LiteralResult {
        return Ok(());
    }
    // A misplaced instruction in a function was already reported when the function was compiled.
    if has_parent(doc, inst, allowed) || in_func_def(doc, inst) {
        return Ok(());
    }
    // An include further down has not named its modules yet.
    let above = || std::iter::successors(doc.parent(inst), |&node| doc.parent(node));
    let place = above().find(|node| style.ext_upto.contains_key(node));
    let visible = place.map_or(&style.extension_prefixes[..], |node| style.ext_tokens(node));
    let so_far = if visible.len() == style.extension_prefixes.len() {
        style.ext_uris.clone()
    } else {
        let of_default = |token: &String| if token == "#default" { "" } else { token }.to_owned();
        let uris = visible.iter().map(of_default);
        uris.filter_map(|prefix| doc.resolve_namespace(inst, &prefix).map(str::to_owned))
            .collect()
    };
    let in_module = |node| {
        style.ext_funcs_registered
            && doc.namespace_uri(node) == Some(crate::extensions::EXSLT_FUNCTIONS_NAMESPACE)
            || is_module_element(doc, node, &so_far)
    };
    if above().any(in_module) {
        return Ok(());
    }
    let text = format!(
        "element {} is not allowed within that context",
        doc.get(inst).name
    );
    Err(comp_error(doc, owner_url, inst, &text))
}

/// Whether the `xsl:param` `inst` stands before everything else in a template or function (XSLT 11.6).
///
/// libxslt drops text before it, and finds one behind an element only when the stylesheet runs.
fn is_param_at_the_start(doc: &Document, inst: NodeId) -> bool {
    let Some(parent) = doc.parent(inst) else {
        return true;
    };
    let in_place = is_xslt_elem(doc, parent) && doc.get(parent).name == "template"
        || doc.get(parent).name == "function"
            && doc.namespace_uri(parent) == Some(crate::extensions::EXSLT_FUNCTIONS_NAMESPACE);
    let before = doc
        .children(parent)
        .iter()
        .take_while(|&&node| node != inst);
    in_place
        && before.copied().all(|node| match doc.get(node).kind {
            NodeKind::Element => is_xslt_elem(doc, node) && doc.get(node).name == "param",
            NodeKind::Text => doc.string_value(node).trim().is_empty(),
            _ => true,
        })
}

/// Refuse an element that belongs to the top of a stylesheet, or is one, and stands in a template
/// (`xsltCheckTopLevelElement`, preproc.c:72-98, and :2297-2305 for `xsl:stylesheet`).
fn check_top_level(doc: &Document, owner_url: Option<&str>, inst: NodeId) -> Result<(), Error> {
    let is_stylesheet = |node: NodeId| {
        is_xslt_elem(doc, node) && matches!(doc.get(node).name.as_str(), "stylesheet" | "transform")
    };
    let name = &doc.get(inst).name;
    let text = if is_stylesheet(inst) {
        format!("element {name} only allowed only as root element")
    } else if doc.parent(inst).is_some_and(is_stylesheet) {
        return Ok(());
    } else {
        format!("element {name} only allowed as child of stylesheet")
    };
    Err(comp_error(doc, owner_url, inst, &text))
}

/// Compile an `xsl:processing-instruction` — `xsltProcessingInstructionComp`
/// (preproc.c:1125). The `@name` is read at compile time with
/// `xsltEvalStaticAttrValueTemplate(style, inst, "name", XSLT_NAMESPACE,
/// &has_name)` (:1146) = [`cns_prop`] (a binding-less `name` on the xsl
/// element matches) + `xsltGetNsProp` semantics (xsltutils.c:198-202). ABSENT
/// → `has_name = false` (the instruction is INERT at runtime, transform.c:4326
/// returns without emitting). Contains `{` → `has_name = true`, `name = None`
/// (dynamic; evaluated at runtime with ns=NULL — the element-asymmetry
/// REVERSED, transform.c:4329). Otherwise the static value. No `@name`
/// validation: libxslt's C has a TODO and emits any string (probed: an empty
/// dynamic name yields `<? ?>`).
pub(super) fn compile_pi(doc: &Document, inst: NodeId) -> Result<CompiledPi, Error> {
    match cns_prop(doc, inst, "name", XSLT_NS) {
        None => Ok(CompiledPi {
            name: None,
            has_name: false,
        }),
        Some(raw) => {
            if crate::attrvt::is_template(raw) {
                Ok(CompiledPi {
                    name: None,
                    has_name: true,
                })
            } else {
                Ok(CompiledPi {
                    name: Some(raw.to_string()),
                    has_name: true,
                })
            }
        }
    }
}

/// A [`CompileDiag`] pair at `inst` with the FILE
/// override: [`diag_at_url`] takes the URL EXPLICITLY, so `None` would mean "the
/// document carries no URL" — the wrong reading here, where `None` means "the
/// declaring chain style's own document". Same fallback
/// [`crate::compile::engine_xpath_error`] uses.
pub(crate) fn diag_at_inst(
    doc: &Document,
    owner_url: Option<&str>,
    inst: NodeId,
    message: String,
) -> CompileDiag {
    match owner_url {
        Some(u) => diag_at_url(
            doc,
            Some(u),
            inst,
            message,
            crate::compile::DiagSeverity::Error,
        ),
        None => diag_at(doc, inst, message),
    }
}

/// The rejection an instruction's own compile raises: [`diag_at_inst`]'s two lines as one text.
pub(super) fn comp_error(
    doc: &Document,
    owner_url: Option<&str>,
    inst: NodeId,
    message: &str,
) -> Error {
    let diag = diag_at_inst(doc, owner_url, inst, message.to_string());
    Error::Stylesheet(diag.lines().join("\n"))
}

/// [`diag_at_inst`] for a `style->warnings++` arm: the
/// severity is [`DiagSeverity::Warning`] (the arm increments the counter and the
/// load CONTINUES), with the same owner-url logic.
pub(super) fn diag_warning_inst(
    doc: &Document,
    owner_url: Option<&str>,
    inst: NodeId,
    message: String,
) -> CompileDiag {
    match owner_url {
        Some(u) => diag_at_url(
            doc,
            Some(u),
            inst,
            message,
            crate::compile::DiagSeverity::Warning,
        ),
        None => crate::compile::diag_warning_at(doc, inst, message),
    }
}

/// `xsltApplyTemplatesComp` (preproc.c:1585): compile `@mode` and `@select`.
///
/// RECORDS into [`PendingDiags`] instead of throwing, the
/// [`compile_var`] shape — and unlike a throw it does NOT leave the element on a
/// `@mode` failure: preproc.c:1610-1625 falls through to the `@select` block, so
/// a bad mode followed by a bad select prints BOTH pairs, in that order.
/// `@mode` is NOT mandatory (:1610 passes `mandatory=0`), so an absent one
/// records nothing. `owner_url` names the DECLARING file for an `xsl:include`d
/// body.
pub(super) fn compile_apply(
    doc: &Document,
    owner_url: Option<&str>,
    inst: NodeId,
    pending: &mut PendingDiags,
) -> Option<CompiledApply> {
    let mut fatal = false;
    // @mode (:1610 → xsltGetQNameProperty, preproc.c:1258): absent → no mode;
    // present → xmlValidateQName (tree.c:390) then the xsltGetQNameURI2 split
    // (xsltutils.c:910); either failure is style->errors++ → the load fails.
    let mut mode = None;
    let mut mode_uri = None;
    if let Some(v) = cns_prop(doc, inst, "mode", XSLT_NS) {
        if !validate_qname(v) {
            // :1284-1289 — the RAW value and the C format string's trailing
            // period (the wording [`compile_var`] and `compile_global_var` carry).
            fatal = true;
            pending.record_diag(
                diag_at_inst(
                    doc,
                    owner_url,
                    inst,
                    format!("The value '{v}' of the attribute 'mode' is not a valid QName."),
                ),
                true,
            );
        } else {
            // preproc.c:1610 — `xsltGetQNameURI2` WITH the style, so the arm is
            // the DICTIONARY pair (xsltutils.c:953-958; probed
            // `own/apply-3`: `compilation error: file style.xsl line 4
            // element apply-templates` + `No namespace bound to prefix 'zz'.`).
            // No sink reaches `get_qname_uri` here (the reach
            // problem), so the pair is built from the rejection text — the SAME
            // string the C writes.
            match get_qname_uri(
                doc,
                inst,
                v,
                QNameSite::Dictionary,
                DiagSeverity::Error,
                None,
            ) {
                Ok((local, uri)) => {
                    mode = Some(local);
                    mode_uri = uri;
                }
                Err(e) => {
                    fatal = true;
                    pending.record_diag(
                        diag_at_inst(doc, owner_url, inst, e.verbatim().to_string()),
                        true,
                    );
                }
            }
        }
    }
    // @select (:1615-1624): xsltGetCNsProp + xsltXPathCompile; a failing
    // compile is style->errors++ → the load fails.
    // The block first, then the pair.
    let mut select = None;
    if let Some(s) = cns_prop(doc, inst, "select", XSLT_NS) {
        match crate::streampat::compile_located(s) {
            Ok(expr) => select = Some(expr),
            Err(le) => {
                fatal = true;
                pending.record_diag(crate::compile::xpath_block_diag(s, &le), false);
                pending.record_diag(
                    diag_at_inst(
                        doc,
                        owner_url,
                        inst,
                        format!("XSLT-apply-templates: could not compile select expression '{s}'"),
                    ),
                    true,
                );
            }
        }
    }
    if fatal {
        return None;
    }
    let depth = select.as_ref().map(compiled_op_depth).unwrap_or(0);
    Some(CompiledApply {
        mode,
        mode_uri,
        select,
        depth,
    })
}

/// `xsltEvalStaticAttrValueTemplate` (templates.c:458-483) with ns=NULL — the
/// NAME-ONLY read `xsltElementComp` uses (preproc.c:898/912/967): the attribute
/// value when it carries no `{` (static), else None (dynamic — the runtime
/// evaluates it). The second element is `*found` — whether the attribute is
/// present at all. `xsltGetNsProp(node, name, NULL)` is `xmlGetProp`
/// (xsltutils.c:174-175) → name-only, matching [`name_only_attr`].
pub(super) fn static_attr(doc: &Document, inst: NodeId, name: &str) -> (Option<String>, bool) {
    match name_only_attr(doc, inst, name) {
        None => (None, false),
        Some(v) if crate::attrvt::is_template(v) => (None, true),
        Some(v) => (Some(v.to_string()), true),
    }
}

/// QName split → (local name, prefix). Two C helpers behave identically, so
/// one port covers both callers:
/// * `xsltSplitQName` (xsltutils.c:803-817) — `xsl:element` names; those are
///   validated first, so the corner cases below are defensive there.
/// * `xmlSplitQName2` in libxml2 **2.11.9** (tree-2.11.9.c:267-312) — `key()`
///   names (functions.c:452), which are ARBITRARY strings, never validated.
///   The oracle is 2.11.9: it has NO trailing-':' check, so "x:" SPLITS →
///   ("", Some("x")) (probe B1: `<xsl:key name="p:">` + `key('p:','v')`
///   matches). The vendored 2.16 tree.c added `name[len+1] == 0`, which
///   refuses to split "x:" — the oracle wins, so the 2.11.9 model is the port.
///
/// A LEADING ':' does NOT split (":x" → (":x", None): xsltSplitQName returns
/// the whole string; 2.11.9 xmlSplitQName2 returns NULL and its caller keeps
/// the whole string). The FIRST ':' splits ("a:b:c" → ("b:c", Some("a"))).
/// No colon → the whole string. A TRAILING ':' → ("", Some(prefix)).
/// The port itself is [`crate::tree::split_qname2`] (shared with `Document::dtd_attr_default`);
/// this is the runtime's
/// name for it, covering both helpers above.
pub(super) fn split_qname(qname: &str) -> (String, Option<String>) {
    crate::tree::split_qname2(qname)
}

/// `xmlSearchNs(inst->doc, inst, prefix)` over the STYLESHEET tree — the
/// namespace declarations in scope at the instruction (including any default
/// namespace declaration). The "xml" special case (tree.c:6139-6172): an EXACT,
/// case-sensitive "xml" prefix always resolves to the hidden XML declaration;
/// "XML"/"Xml" do NOT. `prefix` None searches the default
/// namespace (`resolve_namespace` with "").
pub(super) fn search_stylesheet_ns(
    doc: &Document,
    inst: NodeId,
    prefix: Option<&str>,
) -> Option<String> {
    match prefix {
        Some("xml") => Some(XML_NS.to_string()),
        Some(p) => doc.resolve_namespace(inst, p).map(str::to_string),
        None => doc.resolve_namespace(inst, "").map(str::to_string),
    }
}

/// Compile a local `xsl:element` — `xsltElementComp` (preproc.c:862),
/// The name/namespace/use-attribute-sets reads are NAME-ONLY
/// (ns=NULL). A missing static `@name` (:900-905), an invalid static name
/// (:916-920) or an unbound static prefix (:945-952) is `style->errors++` → the
/// load fails ([`Error::Stylesheet`]). The compile-time SKIP (:954-961) marks a
/// prefix whose first 3 bytes case-insensitively equal "xml" as has_name=0.
pub(super) fn compile_element(
    doc: &Document,
    owner_url: Option<&str>,
    inst: NodeId,
) -> Result<CompiledElement, Error> {
    let fail = |text: &str| Err(comp_error(doc, owner_url, inst, text));
    // :898-905 — @name (name-only static scan). Absent → the load fails.
    let (name, has_name) = static_attr(doc, inst, "name");
    if !has_name {
        return fail("xsl:element: The attribute 'name' is missing.");
    }
    // :912-913 — @namespace (name-only static scan).
    let (ns_attr, has_ns_attr) = static_attr(doc, inst, "namespace");
    let mut ns = ns_attr;
    let mut has_ns = has_ns_attr;
    let mut has_name = has_name;
    if let Some(name) = &name {
        // :916-920 — the static name must be a valid QName; the split/search/
        // skip below are skipped on failure, but errors++ already rejects.
        if !validate_qname(name) {
            return fail(&format!(
                "xsl:element: The value '{name}' of the attribute 'name' is not a valid QName."
            ));
        }
        let (_local, prefix) = split_qname(name);
        if !has_ns {
            // :925-953 — search the stylesheet scope (the "xml" prefix special
            // case, tree.c:6139). Found → has_ns=1; an unbound static prefix →
            // errors++ → the load fails.
            match search_stylesheet_ns(doc, inst, prefix.as_deref()) {
                Some(href) => {
                    ns = Some(href);
                    has_ns = true;
                }
                None => {
                    if prefix.is_some() {
                        return fail(&format!(
                            "xsl:element: The prefixed QName '{name}' has no namespace binding in \
                             scope in the stylesheet; this is an error, since the namespace was \
                             not specified by the instruction itself."
                        ));
                    }
                }
            }
        }
        // :954-961 — the SKIP: a prefix whose first 3 bytes case-insensitively
        // equal "xml" is never emitted ("xml"/"xmlns"/"xmlfoo"/"XML" skip;
        // "xm"/"x" do NOT — probe4). Only STATIC names reach here (dynamic names
        // are split at RUNTIME and never skipped — probe4 dy-*).
        if let Some(p) = &prefix {
            if p.len() >= 3 && p.as_bytes()[..3].eq_ignore_ascii_case(b"xml") {
                has_name = false;
            }
        }
    }
    // :967-969 — @use-attribute-sets (name-only static scan; bindings ignored
    // — probe 38: a foreign-bound `f:use-attribute-sets` MATCHES).
    let (use_attr, has_use) = static_attr(doc, inst, "use-attribute-sets");
    Ok(CompiledElement {
        name,
        has_name,
        has_ns,
        ns,
        has_use,
        use_attr,
    })
}

/// Compile a local `xsl:attribute` — `xsltAttributeComp` (preproc.c:983),
/// The `name`/`namespace` reads are NAME-ONLY (ns=NULL —
/// `xsltEvalStaticAttrValueTemplate`, :1018/:1033 = [`static_attr`]). A missing
/// static `@name` (:1021-1026), an invalid static name (:1038-1042), the static
/// name "xmlns" (:1043-1046) or an unbound static prefix (:1073-1079) is
/// `style->errors++` → the load fails ([`Error::Stylesheet`]). The prefix
/// search (:1051-1081) runs only for a STATIC name carrying a prefix with no
/// `@namespace`. There is NO xml-prefix SKIP (that is `xsltElementComp` only,
/// preproc.c:954-961) and NO `use-attribute-sets` read.
pub(super) fn compile_attribute(
    doc: &Document,
    owner_url: Option<&str>,
    inst: NodeId,
) -> Result<CompiledAttribute, Error> {
    let fail = |text: &str| Err(comp_error(doc, owner_url, inst, text));
    let (name, has_name) = static_attr(doc, inst, "name");
    if !has_name {
        return fail("XSLT-attribute: The attribute 'name' is missing.");
    }
    let (ns_attr, has_ns_attr) = static_attr(doc, inst, "namespace");
    let mut ns = ns_attr;
    let mut has_ns = has_ns_attr;
    if let Some(name) = &name {
        if !validate_qname(name) {
            return fail(&format!(
                "xsl:attribute: The value '{name}' of the attribute 'name' is not a valid QName."
            ));
        }
        if name == "xmlns" {
            return fail("xsl:attribute: The attribute name 'xmlns' is not allowed.");
        }
        let (_local, prefix) = split_qname(name);
        if prefix.is_some() && !has_ns {
            match search_stylesheet_ns(doc, inst, prefix.as_deref()) {
                Some(href) => {
                    ns = Some(href);
                    has_ns = true;
                }
                None => {
                    return fail(&format!(
                        "xsl:attribute: The prefixed QName '{name}' has no namespace binding in \
                         scope in the stylesheet; this is an error, since the namespace was not \
                         specified by the instruction itself."
                    ));
                }
            }
        }
    }
    Ok(CompiledAttribute {
        name,
        has_name,
        has_ns,
        ns,
    })
}

/// IS_BLANK (xslt.c:102): space, tab, LF, CR — ASCII only, NOT Unicode
/// whitespace. Used by the qnames tokenisers (attributes.c:491/1153).
pub(super) fn is_blank_byte(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r')
}
