//! `xsl:sort`: compiling the keys and ordering the nodes (xsltutils.c, `xsltDefaultSortFunction`).

use super::*;

/// A compiled `xsl:sort` — libxslt's `xsltSortComp` (preproc.c:673-764).
/// `@data-type`, `@order`, `@case-order` and `@lang` are read through
/// `xsltEvalStaticAttrValueTemplate` (templates.c:458-483: a NAME-ONLY match —
/// `xsltGetNsProp` with ns=NULL delegates to `xmlGetProp`; `found` = the
/// attribute is PRESENT; the static value is NULL iff it contains `{`). An
/// INVALID static value is a WARNING only — the default is used and the static
/// string stays non-NULL, so the runtime never re-reads it (probe 21: a bogus
/// `order` sorts ascending). `@select` is `xsltGetCNsProp` (preproc.c:743) and
/// DEFAULTS to "." when absent (:743-751); a failing expression is
/// `style->errors++` → the load fails. Any remaining child is
/// `style->errors++` (:759-763 — blank text was already removed by
/// preprocessing, so a whitespace child does NOT trigger it).
/// `@case-order` is a NO-OP in libxslt 1.1.45 — `xsltNewLocale` marks
/// `lower_first` ATTRIBUTE_UNUSED (probes 16-20: identical output for
/// lower-first/upper-first/bogus, with and without `lang`; probes 18/19: it
/// does not change the locale collation either), so the runtime never reads
/// it and we do not even parse it.
#[derive(Debug, Clone)]
pub(super) struct CompiledSort {
    /// `comp->stype` — the static `@data-type` (None = absent or dynamic).
    pub(super) stype: Option<String>,
    /// `comp->has_stype` — the attribute is PRESENT (dynamic counts).
    pub(super) has_stype: bool,
    /// `comp->number` — "number" → true; "text" or anything else → false.
    pub(super) number: bool,
    /// `comp->order` — the static `@order` (None = absent or dynamic).
    pub(super) order: Option<String>,
    /// `comp->has_order` — the attribute is PRESENT.
    pub(super) has_order: bool,
    /// `comp->descending` — "descending" → true; anything else → false.
    pub(super) descending: bool,
    /// `comp->lang` — the static `@lang` (None = absent or dynamic).
    pub(super) lang: Option<String>,
    /// `comp->has_lang` — the attribute is PRESENT.
    pub(super) has_lang: bool,
    /// The static `@case-order` (None = absent or dynamic).
    pub(super) case_order: Option<String>,
    /// Whether the `case-order` attribute is there.
    pub(super) has_case_order: bool,
    /// `comp->comp` — the parsed `@select` (absent → ".").
    pub(super) select: Expr,
    /// The select's compiled-op recursion depth, computed once at engine start
    /// so the runtime hands it to `eval_expr` — the shape of
    /// `CompiledValueOf.depth`.
    pub(super) depth: usize,
}

/// One sort key value — `xsltComputeSortResultInternal` (xsltutils.c:1092-1097)
/// converts the evaluated select to a STRING first and, for `data-type="number"`,
/// to a number second. The STRING-FIRST order matters: a boolean select becomes
/// "true" → `parse_number("true")` = NaN, NOT `as_number`'s 1.0; a
/// Number result round-trips through `format_number` → `parse_number`, so an
/// Infinity key becomes NaN too (probe 07d: "Infinity"/"NaN"/"-Infinity" strings
/// all parse to NaN → document order).
pub(super) type SortKey = HostSortKey;

/// One sort key handed back to the HOST's C ABI — the answer
/// `xsltComputeSortResult` stamps into a libxml2 `_xmlXPathObject`
/// (xsltutils.c:1099-1134). In the engine's own sort (the comparator
/// input, which may carry a locale collation blob), this is the RAW key: the
/// string road's bytes exactly as the select produced them, the number road's
/// parsed float. The capi owns the locale's collation (its `genSortKey`
/// replacement, xsltutils.c:1113-1124), so the engine never collates here.
#[derive(Debug, Clone)]
pub enum HostSortKey {
    /// `data-type="number"` — `parse_number` of the string-converted select
    /// (xsltutils.c:1096-1097: ConvertString FIRST, ConvertNumber second).
    Num(f64),
    /// The string road — the select's string value, un-collated.
    Str(String),
}

/// One compiled sort's STATIC settings — what the host's
/// `xsltDefaultSortFunction` setup loop reads off `sort->psvi` when the
/// `@data-type`/`@order`/`@lang` attributes are static
/// (xsltutils.c:1236/1255/1268: `comp->number`, `comp->descending`,
/// `comp->lang`). A DYNAMIC attribute (one containing `{`) is re-read at run
/// time through the AVT road — [`Self::host_sort_setup`] answers that.
#[derive(Debug, Clone)]
pub struct HostSortSettings {
    /// `comp->number` — `data-type="number"` (preproc.c:704-706).
    pub number: bool,
    /// `comp->descending` — `order="descending"` (preproc.c:719-721).
    pub descending: bool,
    /// `comp->lang` — the static `@lang`; None when absent or dynamic.
    pub lang: Option<String>,
}

/// One compiled sort's RUN-TIME setup — the answer the host's
/// `xsltDefaultSortFunction` setup loop builds (xsltutils.c:1213-1270): the
/// STATIC `comp->number`/`comp->descending`/`comp->lang`, OR the DYNAMIC re-read
/// of a `{…}` attribute through the runtime AVT road. The engine's own
/// [`Self::do_sort`] and the host road share [`Self::sort_setup`], so both roads
/// read the attributes the same way.
#[derive(Debug, Clone)]
pub struct HostSortSetup {
    /// `number[j]` — `data-type="number"` (static or dynamic).
    pub number: bool,
    /// `desc[j]` — `order="descending"` (static or dynamic).
    pub descending: bool,
    /// `lang[j]` — the `@lang` value (static or dynamic); None when absent.
    pub lang: Option<String>,
    /// The `case-order` attribute, which only the corrected mode obeys.
    pub case_order: Option<CaseOrder>,
}

impl HostSortSetup {
    /// The order of letters, if the element names a language that the system knows or an order of
    /// upper and lower case. Without one, texts are compared byte by byte.
    pub fn collation(&self) -> Option<Collation> {
        let lang = self.lang.as_deref();
        match self.case_order {
            _ if self.number => None,
            Some(order) => Some(Collation::with_case_order(lang, order)),
            None => Collation::for_language(lang?),
        }
    }
}

/// The level comparator — xsltutils.c:1296-1312 (number) / :1313-1316
/// (string). NaN is SMALLER than any number (the XSLT spec); NaN==NaN ties;
/// strings compare by bytes (`xmlStrcmp` = Rust's [`str::cmp`]). Mixed
/// variants are impossible: `number[j]` is per-level, so every node carries
/// the same key type at a given level (the fallback keeps the comparator
/// total instead of panicking).
pub(super) fn sort_key_cmp(a: &SortKey, b: &SortKey) -> Ordering {
    match (a, b) {
        (SortKey::Num(x), SortKey::Num(y)) => {
            if x.is_nan() {
                if y.is_nan() {
                    Ordering::Equal
                } else {
                    Ordering::Less
                }
            } else if y.is_nan() {
                Ordering::Greater
            } else if x == y {
                Ordering::Equal
            } else if x > y {
                Ordering::Greater
            } else {
                Ordering::Less
            }
        }
        (SortKey::Str(x), SortKey::Str(y)) => x.cmp(y),
        _ => Ordering::Equal,
    }
}

/// The host's own sort function: (the run, its context node, the `xsl:sort` elements, the
/// nodes to sort) -> the list the function left behind, or `None` when the host has not
/// replaced the library's function.
pub type HostSortHook = Arc<
    dyn Fn(
            &TransformContext<'_>,
            NodeId,
            &[NodeId],
            &[NodeId],
        ) -> Option<Result<Vec<NodeId>, Error>>
        + Send
        + Sync,
>;

thread_local! {
    /// The hook of the run on this thread; the CLI installs none.
    static SORT_HOOK: RefCell<Option<HostSortHook>> = const { RefCell::new(None) };
}

/// Install (or clear, with `None`) the hook that sorts with a host's own function.
pub fn install_sort_hook(hook: Option<HostSortHook>) {
    SORT_HOOK.with(|slot| *slot.borrow_mut() = hook);
}

/// One attribute of an `xsl:sort` as its compiled form has it: the value, unless it is only
/// known at run time, and whether the attribute is there at all.
pub type SortAttribute = (Option<String>, bool);

/// What libxslt keeps of an `xsl:sort` element, for a host's sort function to read.
#[derive(Debug, Clone)]
pub struct HostSortForm {
    /// The `data-type` attribute.
    pub data_type: SortAttribute,
    /// The `order` attribute.
    pub order: SortAttribute,
    /// The `case-order` attribute, which the library's own function ignores.
    pub case_order: SortAttribute,
    /// The `lang` attribute.
    pub lang: SortAttribute,
    /// The `select` expression, `.` by default.
    pub select: String,
}

/// `xsltEvalStaticAttrValueTemplate` (templates.c:458-483): a value with `{` is left out.
fn static_attr(doc: &Document, inst: NodeId, name: &str) -> SortAttribute {
    match name_only_attr(doc, inst, name) {
        None => (None, false),
        Some(raw) if crate::attrvt::is_template(raw) => (None, true),
        Some(raw) => (Some(raw.to_string()), true),
    }
}

impl<'a> TransformContext<'a> {
    /// The attributes of the `xsl:sort` element `sort`, as libxslt's compiled form has them.
    pub fn host_sort_form(&self, sort: NodeId) -> HostSortForm {
        let doc = &self.style.doc;
        let select = cns_prop(doc, sort, "select", XSLT_NS).map(|value| value.to_string());
        HostSortForm {
            data_type: static_attr(doc, sort, "data-type"),
            order: static_attr(doc, sort, "order"),
            case_order: static_attr(doc, sort, "case-order"),
            lang: static_attr(doc, sort, "lang"),
            select: select.unwrap_or_else(|| ".".to_string()),
        }
    }

    /// The per-sort setup — the static-or-dynamic arm of the setup loop
    /// (xsltutils.c:1213-1270). A STATIC value (no `{`) is used as-is; a
    /// PRESENT-but-dynamic attribute is evaluated through the runtime AVT road
    /// (`xsltEvalAttrValueTemplate`, templates.c:412 — name-only match, the
    /// CALLER's `context_node`). An INVALID dynamic data-type/order or a failing
    /// AVT raises the context state → [`Err`]. The engine's own
    /// [`Self::do_sort`] and the host road [`Self::host_sort_setup`] share this
    /// arm, so both read the attributes the same way.
    fn sort_setup(&self, sort: NodeId) -> Result<HostSortSetup, Error> {
        let comp = self
            .sorts
            .get(&sort)
            .ok_or_else(|| Error::Runtime("xsl:sort : compilation failed".into()))?;
        // :1217-1236 — data-type.
        let num = if comp.stype.is_none() && comp.has_stype {
            match self.eval_attr_template(sort, "data-type", None)? {
                Some(v) => match v.as_str() {
                    "text" => false,
                    "number" => true,
                    other => {
                        return Err(Error::Runtime(format!(
                            "xsltDoSortFunction: no support for data-type = {other}"
                        )));
                    }
                },
                // Unreachable: has_stype means the attribute is present.
                // The C's `stype != NULL` guard defaults to text here.
                None => false,
            }
        } else {
            comp.number
        };
        // :1237-1255 — order.
        let d = if comp.order.is_none() && comp.has_order {
            match self.eval_attr_template(sort, "order", None)? {
                Some(v) => match v.as_str() {
                    "ascending" => false,
                    "descending" => true,
                    other => {
                        return Err(Error::Runtime(format!(
                            "xsltDoSortFunction: invalid value {other} for order"
                        )));
                    }
                },
                None => false,
            }
        } else {
            comp.descending
        };
        // :1256-1269 — lang: the static value as-is, a PRESENT-but-dynamic one
        // through the runtime AVT (probe 44 — an unmatched brace still fails);
        // the VALUE decides the collation.
        let lang = if comp.lang.is_none() && comp.has_lang {
            self.eval_attr_template(sort, "lang", None)?
        } else {
            comp.lang.clone()
        };
        // libxslt never reads the attribute again (xsltlocale.c:112).
        let case_order = if !fixed() || !comp.has_case_order {
            None
        } else if let Some(name) = &comp.case_order {
            CaseOrder::by_name(name)
        } else if let Some(name) = self.eval_attr_template(sort, "case-order", None)? {
            Some(CaseOrder::by_name(&name).ok_or_else(|| {
                Error::Runtime(format!(
                    "xsltDoSortFunction: invalid value {name} for case-order"
                ))
            })?)
        } else {
            None
        };
        Ok(HostSortSetup {
            number: num,
            descending: d,
            lang,
            case_order,
        })
    }

    /// `xsltDoSortFunction` → `xsltDefaultSortFunction` (xsltutils.c:1180-
    /// 1427) — reorder `list` in place by the compiled sorts.
    ///
    /// Port notes:
    /// * :1200-1204 — `nbsorts <= 0 || nbsorts >= XSLT_MAX_SORT` returns
    ///   WITHOUT sorting: exactly [`MAX_SORT`] sorts leave the list untouched
    ///   (probe 28 — the output keeps document order and the transform
    ///   SUCCEEDS). The callers keep nbsorts in 1..=15 (the 16th failed
    ///   during collection).
    /// * :1209-1211 — a list of ≤1 node returns BEFORE the per-sort setup:
    ///   the AVT attributes are never evaluated (probed).
    /// * :1213-1270 — per-sort setup: a static value (no `{`) is used as-is;
    ///   a PRESENT-but-dynamic attribute is evaluated through the runtime AVT
    ///   path (`xsltEvalAttrValueTemplate`, templates.c:412 — name-only match,
    ///   context node = the instruction's context node, the CALLER's
    ///   proximity/size, since DoSortFunction runs BEFORE contextSize becomes
    ///   the list size). An INVALID dynamic data-type/order raises the context
    ///   state (xsltutils.c:771) → immediate [`Err`]. :1256-1269 —
    ///   `lang`: a static value is used as-is, a PRESENT-but-dynamic one goes
    ///   through the runtime AVT (probe 44: an unmatched brace fails); the
    ///   result feeds [`Collation::for_language`] — an unresolvable or absent tag
    ///   leaves `locale[j]` NULL and the level compares with `xmlStrcmp`.
    ///   `case-order` has NO runtime path (the C never re-reads it; it is a
    ///   NO-OP).
    /// * :1074-1139 — the key computation: per node, contextSize = list size,
    ///   proximity = i+1, context node = the list node; the select evaluates,
    ///   converts to a STRING first and to a NUMBER second for
    ///   `data-type="number"` (a boolean select → "true" → NaN, probe 07c; an
    ///   Infinity round-trips through [`format_number`] → NaN). A
    ///   failing evaluation sets state=STOPPED for THAT node and the loop goes
    ///   ON (`results[i] = NULL`), so the transform fails only once the level ran
    ///   (xsltutils.c:1135-1137). [`super::levels`] orders the list and says when a
    ///   level is computed.
    /// * :1296-1389 — the comparator ([`sort_key_cmp`]): per level, NaN is
    ///   SMALLER than any number, negated by the level's `desc`; all levels
    ///   tie → the ORIGINAL position (`res->index`, :1100) decides, NOT
    ///   negated by `desc` (probe 41: descending keeps document order among
    ///   ties).
    /// * :1112-1124 — a resolvable `lang` REPLACES the string key with the
    ///   locale's collation key ([`Collation::sort_key`]); the comparator is
    ///   unchanged (`xmlStrcmp` on the transformed keys). NUMBER levels are
    ///   never transformed.
    pub(super) fn do_sort(
        &self,
        context_node: NodeId,
        sorts: &[NodeId],
        list: &mut Vec<NodeId>,
    ) -> Result<(), Error> {
        if sorts.is_empty() {
            return Ok(());
        }
        // xsltutils.c:1442-1453: the host's function takes the place of the whole default
        // one, its guards included.
        let hook = SORT_HOOK.with(|slot| slot.borrow().clone());
        if let Some(sorted) = hook.and_then(|hook| hook(self, context_node, sorts, list)) {
            *list = sorted?;
            return Ok(());
        }
        if sorts.len() >= MAX_SORT {
            return Ok(());
        }
        if list.len() <= 1 {
            return Ok(());
        }
        // :1213-1270 — the per-sort setup (static-or-runtime-AVT). The arm is
        // SHARED with the host road via [`Self::sort_setup`], so the engine's
        // own sort and the host's C ABI read the attributes the same way.
        let mut number = Vec::with_capacity(sorts.len());
        let mut desc = Vec::with_capacity(sorts.len());
        let mut collations = Vec::with_capacity(sorts.len());
        for &sort in sorts {
            let setup = self.sort_setup(sort)?;
            number.push(setup.number);
            desc.push(setup.descending);
            collations.push(setup.collation());
        }
        // The keys, xsltutils.c:1074-1139. A failed key does NOT unwind: the C sets the state to
        // STOPPED, stores NULL and KEEPS GOING, so whoever raised the failure (the variable lookup
        // hook, libxml2's unbound-prefix line) logs once PER NODE. `failed` carries it out, and the
        // Err is raised AFTER the sort.
        let len = list.len();
        let registry = FragmentRegistry {
            frags: &self.fragments,
        };
        let view = TreeSet::new(self.input, &registry);
        let saved_size = self.context_size.get();
        let saved_prox = self.proximity_position.get();
        let saved_node = self.node.get();
        let mut failed = false;
        let order = super::levels::sorted_order(len, &desc, |j, order| {
            let sort = sorts[j];
            let comp = self
                .sorts
                .get(&sort)
                .ok_or_else(|| Error::Runtime("xsl:sort : compilation failed".into()))?;
            let mut keys = Vec::with_capacity(len);
            for (i, &place) in order.iter().enumerate() {
                let node = list[place];
                // :1075-1079 — contextSize = list size, proximity = i+1, the
                // context node = the list node (restored below, :1140-1145).
                self.context_size.set(len);
                self.proximity_position.set(i + 1);
                // xsltutils.c:1075 pins `ctxt->inst = sort` for the WHOLE key loop (restored at
                // :1140), so a failure the lookup hook raises names the `xsl:sort` element, not the
                // apply-templates/for-each instruction `ctxt->inst` held before it (the judge
                // answers `… line 3 element sort`).
                self.node.set(node);
                let value = match self.with_inst(sort, || {
                    self.with_ns_scope(sort, || self.eval_expr(node, &comp.select, comp.depth))
                }) {
                    Ok(v) => v,
                    // xsltutils.c:1092 + :1135-1137 — the compiled select
                    // evaluated to NULL: `ctxt->state = XSLT_STATE_STOPPED;
                    // results[i] = NULL;` with NO `xsltTransformError`, so this
                    // is an EMPTY-STOPPED site — the twin of xsl:if / xsl:when's
                    // `res == -1`. libxslt logs nothing here, so
                    // the run error `apply_stylesheet` notes afterwards is
                    // CONSUMED without taking a log place.
                    //
                    // The state is raised PER NODE (the C assigns it
                    // inside the loop) and the loop CONTINUES: this node's key is
                    // NULL and the next node is still evaluated.
                    Err(_) => {
                        self.doc_failures.borrow_mut().note_stopped();
                        failed = true;
                        keys.push(None);
                        continue;
                    }
                };
                // :1094-1097 — ConvertString FIRST, ConvertNumber second.
                let text = match value {
                    Value::Nodes(nodes) | Value::Rtf(nodes) => match nodes.first() {
                        Some(&n) => view.string_value(n),
                        None => String::new(),
                    },
                    other => other.as_string(&|_| String::new()),
                };
                keys.push(Some(if number[j] {
                    SortKey::Num(parse_number(&text))
                } else {
                    // :1112-1123 — the locale's collation key REPLACES the
                    // string; the comparator stays `xmlStrcmp`.
                    SortKey::Str(match &collations[j] {
                        Some(collation) => collation.sort_key(&text),
                        None => text,
                    })
                }));
            }
            Ok(keys)
        });
        // :1140-1145 — restore the caller's context size / proximity.
        self.context_size.set(saved_size);
        self.proximity_position.set(saved_prox);
        self.node.set(saved_node);
        // The STOPPED site is raised AFTER the whole key loop ran, so
        // every node's entry is already in the log ([`Self::stop_silent`] notes the
        // state again, idempotently).
        if failed {
            return Err(self.stop_silent());
        }
        let sorted: Vec<NodeId> = order?.iter().map(|&i| list[i]).collect();
        *list = sorted;
        Ok(())
    }

    /// Does the engine carry a compiled form for the `xsl:sort` node `sort`?
    /// The capi's "comp == NULL" guard (xsltutils.c:1041-1046): libxslt reads
    /// `sort->psvi`, which it fills at parse time; our engine compiles the sort
    /// at engine start into [`Self::sorts`], so a sort absent from that table is
    /// the same "no compiled form" the C's `comp == NULL` reports.
    pub fn has_compiled_sort(&self, sort: NodeId) -> bool {
        self.sorts.contains_key(&sort)
    }

    /// The STATIC settings of the compiled sort `sort` — the host's
    /// `xsltDefaultSortFunction` setup loop reads `comp->number`,
    /// `comp->descending` and `comp->lang` (xsltutils.c:1213-1270). `None` when
    /// the node carries no compiled form (the C's `comp == NULL` guard).
    pub fn host_sort_settings(&self, sort: NodeId) -> Option<HostSortSettings> {
        self.sorts.get(&sort).map(|c| HostSortSettings {
            number: c.number,
            descending: c.descending,
            lang: c.lang.clone(),
        })
    }

    /// The RUN-TIME setup of the compiled sort `sort` — the host's
    /// `xsltDefaultSortFunction` setup loop (xsltutils.c:1213-1270), STATIC-or-
    /// DYNAMIC. `None` when the node carries no compiled form (the C's
    /// `comp == NULL` guard); `Some(Err(_))` when a dynamic attribute's AVT
    /// fails or its value is invalid (the context state is raised). The AVT is
    /// evaluated at `context_node` — the mirror of `ctxt->node` (templates.c:
    /// 149), the same context node the engine's own sort uses.
    pub fn host_sort_setup(
        &self,
        sort: NodeId,
        context_node: NodeId,
    ) -> Option<Result<HostSortSetup, Error>> {
        if !self.sorts.contains_key(&sort) {
            return None;
        }
        let current = self.node.replace(context_node);
        let setup = self.sort_setup(sort);
        self.node.set(current);
        Some(setup)
    }

    /// The per-node sort keys for the `xsl:sort` node `sort` over `nodes` — the
    /// port of `xsltComputeSortResultInternal`'s key loop
    /// (xsltutils.c:1074-1139), WITHOUT the locale collation (the capi's
    /// `genSortKey` road owns that, xsltutils.c:1113-1124).
    ///
    /// `number` is the C internal's `int number` parameter (xsltutils.c:1024):
    /// `None` takes the compiled sort's STATIC `comp->number` — what
    /// `xsltComputeSortResult` passes (xsltutils.c:1167-1168); `Some(n)` takes
    /// the caller's per-sort decision, which `xsltDefaultSortFunction` builds
    /// from the static-or-dynamic setup loop (xsltutils.c:1213-1236) and hands
    /// in. The two roads differ: the EXPORT always answers the static form, the
    /// SORT FUNCTION may have re-read a `{…}` `@data-type` at run time.
    ///
    /// Per node: contextSize = the node count, proximityPosition = i+1, the
    /// instruction context pinned to `sort` (so a failing lookup names the
    /// `xsl:sort`, xsltutils.c:1075), the in-scope namespaces of `sort`, and the
    /// select evaluated at the node. The result converts to a STRING first and
    /// to a NUMBER second for `data-type="number"` (xsltutils.c:1094-1097 — a
    /// boolean select becomes "true" → [`parse_number`] NaN, not 1.0). A node
    /// whose select fails to evaluate answers `None` — the C's
    /// `results[i] = NULL; ctxt->state = XSLT_STATE_STOPPED` (xsltutils.c:1135-
    /// 1137); the caller raises the state, the loop goes on. An empty result is
    /// returned when `sort` has no compiled form (the caller checks
    /// [`Self::has_compiled_sort`] first, so this arm is unreachable in practice).
    pub fn host_sort_keys(
        &self,
        sort: NodeId,
        nodes: &[NodeId],
        number: Option<bool>,
    ) -> Vec<Option<HostSortKey>> {
        let comp = match self.sorts.get(&sort) {
            Some(c) => c,
            None => return Vec::new(),
        };
        let number = number.unwrap_or(comp.number);
        let len = nodes.len();
        let registry = FragmentRegistry {
            frags: &self.fragments,
        };
        let view = TreeSet::new(self.input, &registry);
        let saved_size = self.context_size.get();
        let saved_prox = self.proximity_position.get();
        let saved_node = self.node.get();
        let mut keys = Vec::with_capacity(len);
        for (i, &node) in nodes.iter().enumerate() {
            // xsltutils.c:1076-1077 — contextSize = the list size, proximity = i+1.
            self.context_size.set(len);
            self.proximity_position.set(i + 1);
            // xsltutils.c:1075 + :1089-1090 — the instruction is the sort (the
            // whole loop) and the namespaces are the sort's in-scope list.
            self.node.set(node);
            let value = self.with_inst(sort, || {
                self.with_ns_scope(sort, || self.eval_expr(node, &comp.select, comp.depth))
            });
            match value {
                Ok(v) => {
                    // xsltutils.c:1094-1097 — ConvertString FIRST: a node-set
                    // answers its first node's string value, the rest `as_string`.
                    let text = match v {
                        Value::Nodes(ns) | Value::Rtf(ns) => match ns.first() {
                            Some(&n) => view.string_value(n),
                            None => String::new(),
                        },
                        other => other.as_string(&|_| String::new()),
                    };
                    keys.push(Some(if number {
                        HostSortKey::Num(parse_number(&text))
                    } else {
                        HostSortKey::Str(text)
                    }));
                }
                // xsltutils.c:1135-1137 — a failing select answers NULL for this
                // node; the caller sets the mirror state and the loop continues.
                Err(_) => keys.push(None),
            }
        }
        // xsltutils.c:1140-1145 — restore the caller's context size / proximity.
        self.context_size.set(saved_size);
        self.proximity_position.set(saved_prox);
        self.node.set(saved_node);
        keys
    }
}

/// Compile an `xsl:sort` — `xsltSortComp` (preproc.c:673-764). The
/// static attribute reads use `name_only_attr` (`xsltGetNsProp` with ns=NULL
/// delegates to `xmlGetProp` — bindings ignored); `@select` uses `cns_prop`
/// (`xsltGetCNsProp` with XSLT_NAMESPACE) and DEFAULTS to "." when absent
/// (:743-751 — the string-value of the current node is the sort key). Invalid
/// static values are WARNING-only (the default is used — probe 21: a bogus
/// `order` sorts ascending), so they never surface at runtime; a failing
/// select expression (:752-758) or a remaining child (:759-763,
/// probe 22 — blank text was already removed by preprocessing) is
/// `style->errors++` → the load fails.
pub(super) fn compile_sort(
    doc: &Document,
    owner_url: Option<&str>,
    inst: NodeId,
    pending: &mut PendingDiags,
) -> Option<CompiledSort> {
    // xsltEvalStaticAttrValueTemplate (templates.c:458-483): found = the
    // attribute is PRESENT; the static value is NULL iff it contains '{'.
    let static_attr = |name: &str| static_attr(doc, inst, name);
    let (stype, has_stype) = static_attr("data-type");
    // preproc.c:696-706 — a static data-type that is neither
    // "text" nor "number" is a WARNING (`style->warnings++`, :705); the default
    // (text, :704) is used and the load CONTINUES. A DYNAMIC data-type (the
    // static value is NULL, contains '{') takes no arm at all.
    if let Some(s) = stype.as_deref() {
        if s != "text" && s != "number" {
            pending.record_diag(
                diag_warning_inst(
                    doc,
                    owner_url,
                    inst,
                    format!("xsltSortComp: no support for data-type = {s}"),
                ),
                false,
            );
        }
    }
    let number = stype.as_deref() == Some("number");
    let (order, has_order) = static_attr("order");
    // preproc.c:711-721 — a static order that is neither
    // "ascending" nor "descending" is a WARNING (:720); ascending (:719) is used.
    if let Some(o) = order.as_deref() {
        if o != "ascending" && o != "descending" {
            pending.record_diag(
                diag_warning_inst(
                    doc,
                    owner_url,
                    inst,
                    format!("xsltSortComp: invalid value {o} for order"),
                ),
                false,
            );
        }
    }
    let descending = order.as_deref() == Some("descending");
    // preproc.c:726-736 — `@case-order` is a runtime NO-OP in
    // libxslt 1.1.45 (xsltlocale.c:112 marks `lower_first`), but the C READS it
    // and records a WARNING (:735) for a value that is neither "upper-first" nor
    // "lower-first". The arm's message passes `comp->order`, NOT
    // `comp->case_order` (:733 — a libxslt quirk we reproduce), so it names the
    // ORDER value, or "(null)" when order is absent/dynamic.
    let (case_order, has_case_order) = static_attr("case-order");
    if let Some(c) = case_order.as_deref() {
        if c != "upper-first" && c != "lower-first" {
            let (order_str, name) = if fixed() {
                (c, "case-order")
            } else {
                (order.as_deref().unwrap_or("(null)"), "order")
            };
            pending.record_diag(
                diag_warning_inst(
                    doc,
                    owner_url,
                    inst,
                    format!("xsltSortComp: invalid value {order_str} for {name}"),
                ),
                false,
            );
        }
    }
    let (lang, has_lang) = static_attr("lang");
    let select_raw = cns_prop(doc, inst, "select", XSLT_NS).unwrap_or(".");
    // The block first, then the pair (probed r03 — the C's own
    // `xsltSortComp:` wording, preproc.c:755).
    let select = crate::streampat::compile_located(select_raw).map_err(|le| {
        pending.record_option(Error::Stylesheet(crate::compile::engine_xpath_error(
            doc,
            owner_url,
            inst,
            select_raw,
            &le,
            &format!("xsltSortComp: could not compile select expression '{select_raw}'"),
        )));
    });
    // preproc.c:760-764, also after a bad select.
    if !doc.children(inst).is_empty() {
        let text = "xsl:sort : is not empty";
        pending.record_option(comp_error(doc, owner_url, inst, text));
        return None;
    }
    let select = select.ok()?;
    let depth = compiled_op_depth(&select);
    Some(CompiledSort {
        stype,
        has_stype,
        number,
        order,
        has_order,
        descending,
        lang,
        has_lang,
        case_order,
        has_case_order,
        select,
        depth,
    })
}
