//! `xsl:key` and `key()`: compiling, building the tables on demand and looking nodes up (keys.c).

use super::*;
use safexslt_xpath::parser::forbid_variables;

/// A compiled `xsl:key` declaration — libxslt's `xsltKeyDef`
/// (keys.h:52), built by `xsltAddKey` (keys.c:277) at stylesheet LOAD. The
/// `@match` PATTERN has already been rewritten (keys.c:307-345: '|' split,
/// quote- and predicate-aware, every alternative that does not start with '/'
/// prefixed with "//") and compiled with XML_XPATH_NOVAR — that is `key->comp`;
/// `@use` compiled the same way is `key->usecomp`.
#[derive(Debug, Clone)]
pub(super) struct CompiledKey {
    pub(super) name: String,
    pub(super) name_uri: Option<String>,
    pub(super) comp: Expr,
    pub(super) usecomp: Expr,
    /// The compiled-op recursion depths of `comp` and `usecomp`, each computed
    /// once at engine start so the runtime hands them to `eval_with_depth` —
    /// the shape of `CompiledValueOf.depth`.
    pub(super) comp_depth: usize,
    pub(super) usecomp_depth: usize,
    /// `key->inst` — the `xsl:key` element (keys.c:296). libxslt reads its
    /// namespace list back when building the table (keys.c:692-693), so the
    /// key-init expressions resolve their prefixes here.
    pub(super) inst: NodeId,
    /// WHERE the DECLARING document of this key is — [`DeclOwner`]. keys.c:687 pins `ctxt->inst =
    /// keyDef->inst` — the DECLARING node — around BOTH the match and the use evaluation, so a
    /// `document()` there resolves against that node's document URL, not the CALLING template's.
    /// Probed K1: the oracle loads `sub/data.xml` (KEY-SUB), we loaded `data.xml` (KEY-TOP). An
    /// `xsl:include`d file's key lives in the INCLUDED document, so its owner is that file's URL
    /// (the oracle loads `sub/data.xml`, we loaded `data.xml`).
    pub(super) owner: DeclOwner,
}

/// The computed key tables — libxslt's `idoc->keys` list (keys.c:129
/// `xsltNewKeyTable`), one entry per (name, nameURI) holding value → node list.
/// libxslt PREPENDS a new table and `xsltGetKey` walks the list for the first
/// (name, nameURI) match (keys.c:466-476), while `xsltInitCtxtKey` REUSES an
/// existing table for a duplicate name (keys.c:735-750) — a map keyed by the
/// pair reproduces both, and the per-value lists keep libxslt's append order.
pub(super) type KeyTables = BTreeMap<(String, Option<String>), BTreeMap<String, Vec<NodeId>>>;

/// `xsltKeyFunction` (functions.c:371-560). Holds the transform context so the
/// call can reach the key tables ([`TransformContext::key_value`]).
pub(super) struct KeyFn<'b, 'a> {
    pub(super) ctx: &'b TransformContext<'a>,
}

// `current()` in a key's 'match' is the document node: `xsltInitCtxtKey` (keys.c:686-690) sets both
// `tctxt->node` and `xpctxt->node` to it, and [`TransformContext::init_key_body`] passes it as
// `Context::node`. A pattern matched directly (matcher.rs `WalkCurrentFn`) needs a pin of its own,
// because that site moves only `xpctxt->node`.

impl<'b, 'a> XsltFunction for KeyFn<'b, 'a> {
    fn call(&self, tree: &dyn Tree, state: &FnState, args: &[Value]) -> Result<Value, EvalError> {
        if args.len() != 2 {
            // functions.c:374-379 — xsltTransformError "key() : expects two arguments"
            // (XPATH_INVALID_ARITY on top): state=ERROR fails the transform even where
            // number/@value swallows the XPath NULL.
            return Err(self.ctx.fn_error("key() : expects two arguments"));
        }
        // The tables come from the CONTEXT NODE's document
        // (functions.c:490-517: `xpctxt->node->doc`), so a `key()` evaluated
        // inside a `document()` for-each keys that document, not the input.
        self.ctx.key_value(tree, state.node.doc, &args[0], &args[1])
    }
}

impl<'a> TransformContext<'a> {
    // ------------------------------------------------------------------
    // xsl:key / key() — keys.c:437 xsltGetKey, :499
    // xsltInitDocKeyTable, :554 xsltInitAllDocKeys, :614 xsltInitCtxtKey.
    // ------------------------------------------------------------------

    /// `xsltKeyFunction` (functions.c:371-560). The FIRST argument is converted
    /// to a string and split into a QName (`xmlSplitQName2` at :452 — 2.11.9
    /// splits at a TRAILING ':' too, "p:" → ("", Some("p")), probe B1; no
    /// colon or a LEADING ':' → the whole string is the key name; an
    /// unresolvable prefix is an error MESSAGE only, the TODO at :464-466, so
    /// the URI stays NULL). The SECOND
    /// argument is the key VALUE. A node-set / RTF second argument iterates
    /// (:400-426: one recursive call per node, the results merged); the
    /// recursive call converts the single-node node-set to its string value
    /// FIRST (:417), so it takes the scalar path — no recursion. The result is
    /// ALWAYS a node-set (:551 — `xmlXPathNodeSetMerge(NULL, nodelist)`), empty
    /// when the key is unknown.
    ///
    /// The tables are looked up on the CONTEXT NODE's owning document, not on the input:
    /// functions.c:490-546 finds the doc from `xpctxt->node` ("using context->doc is not safe,
    /// since the doc could have been acquired via the document() function, or the doc might be a
    /// Result Tree Fragment"), swaps `tctxt->document` to that document's info and restores it at
    /// :553. `doc` is [`FnState::node`]'s document; the namespace-node hack at :498-510 is
    /// immaterial here because it only picks WHICH node of the same document — `tmpNode` is read
    /// for its `->doc` alone. Probed a3: `key()` inside `document('bib.xml')` answers bib.xml's
    /// entry, not the input's identically-named one.
    pub(super) fn key_value(
        &self,
        tree: &dyn Tree,
        doc: DocId,
        name_arg: &Value,
        value_arg: &Value,
    ) -> Result<Value, EvalError> {
        let sv = |n: NodeRef| tree.string_value(n);
        let name_str = name_arg.as_string(&sv);
        let (key, prefix) = split_qname(&name_str);
        // functions.c:459-471 — the prefix resolves through the CALL SITE's namespaces. An unbound
        // one LOGS and CARRIES ON: the TODO at :464-466 asks "Shouldn't we stop here?" and the C
        // does NOT stop — no `ctxt->error` is set, so `keyURI` stays NULL and the lookup runs with
        // a NULL namespace, exactly like an unprefixed name (probed: the walk goes ON and a later
        // `<xt:document>` writes its file). The run still fails through the state.
        let key_uri = match &prefix {
            Some(p) => match self.call_site_prefix_uri(p) {
                Some(uri) => Some(uri),
                None => {
                    self.note_fn_log(&format!("key() : prefix {p} is not bound"));
                    None
                }
            },
            None => None,
        };
        let nodes: Option<&Vec<NodeRef>> = match value_arg {
            Value::Nodes(ns) | Value::Rtf(ns) => Some(ns),
            _ => None,
        };
        if let Some(ns) = nodes {
            let mut out: Vec<NodeId> = Vec::new();
            let mut seen = safexslt_xpath::value::NodeHashSet::default();
            for (round, &n) in ns.iter().enumerate() {
                // A key-table initialisation failure propagates (the
                // XSLT_STATE_STOPPED equivalent) and fails the transform. The
                // recursive C call (:413-419) does NOT change `xpctxt->node`, so
                // every iteration resolves the SAME document as the call site.
                // Only against the nodes of the earlier rounds (`initNr`, xpath.c:3822-3847).
                if let Some(list) = self.get_key(doc, &key, key_uri.as_deref(), &sv(n))? {
                    let first = out.len();
                    out.extend(list.into_iter().filter(|n| !seen.contains(n)));
                    if round + 1 < ns.len() {
                        seen.extend(&out[first..]);
                    }
                }
            }
            return Ok(Value::Nodes(out));
        }
        let value = value_arg.as_string(&sv);
        Ok(Value::Nodes(
            self.get_key(doc, &key, key_uri.as_deref(), &value)?
                .unwrap_or_default(),
        ))
    }
}

impl<'a> TransformContext<'a> {
    /// `xsltGetKey` (keys.c:437-490) — the node list for
    /// (name, nameURI, value). The tables are computed ON DEMAND on the first
    /// access (:459-462, `xsltInitAllDocKeys`); a nested call (keyInitLevel !=
    /// 0) skips that and instead initialises just the missing definition and
    /// retries ONCE (:478-484, `init_table`). Unknown key → None.
    /// `doc` is the document whose tables are consulted, the CONTEXT
    /// NODE's owner doc (functions.c:512-546). Every document gets its own
    /// counter and its own tables (keys.c:465 `ctxt->document->keys`, :667
    /// `idoc->nbKeysComputed++`), so switching documents through `document()`
    /// builds a SECOND set of tables instead of finding the input's.
    pub(super) fn get_key(
        &self,
        doc: DocId,
        name: &str,
        name_uri: Option<&str>,
        value: &str,
    ) -> Result<Option<Vec<NodeId>>, EvalError> {
        // A parameter of the caller is evaluated before the keys are counted (transform.c:6019-6024), so it finds none.
        if self.lacks_instruction() {
            return Ok(None);
        }
        if self.key_init_level.get() == 0 && self.nb_keys_computed_for(doc) < self.nb_keys {
            // keys.c:459-462 — the first access computes every table; a failing
            // definition propagates its Err so the transform fails.
            self.init_all_keys(doc)?;
        }
        let tkey = (name.to_string(), name_uri.map(str::to_string));
        let found = self.key_list(doc, &tkey, value);
        if let Some(list) = found {
            return Ok(Some(list));
        }
        // keys.c:477-485 — the nested retry initialises just the missing
        // definition and retries ONCE; xsltGetKey absorbs its return, so a
        // failure here yields an empty node set (is_ok swallows the Err).
        if self.key_init_level.get() != 0 && self.init_key_named(doc, name, name_uri).is_ok() {
            return Ok(self.key_list(doc, &tkey, value));
        }
        Ok(None)
    }

    /// The node list for (name, nameURI, value) on ONE document — None when that
    /// document has no table for the QName or the value is absent. READ-ONLY: the
    /// borrow ends with the expression, so a caller may initialise tables between
    /// two lookups (.3b2f-2 — no `if let` scrutinee holds it).
    pub(super) fn key_list(
        &self,
        doc: DocId,
        tkey: &(String, Option<String>),
        value: &str,
    ) -> Option<Vec<NodeId>> {
        let tables = self.key_tables.borrow();
        tables.get(&doc)?.get(tkey)?.get(value).cloned()
    }

    /// Whether this document already has a table for the QName — keys.c:587-597,
    /// the `xsltInitAllDocKeys` skip test.
    pub(super) fn has_key_table(&self, doc: DocId, tkey: &(String, Option<String>)) -> bool {
        self.key_tables
            .borrow()
            .get(&doc)
            .is_some_and(|t| t.contains_key(tkey))
    }

    /// `idoc->nbKeysComputed` for one document (keys.c:667) — 0 until that
    /// document's first key access.
    pub(super) fn nb_keys_computed_for(&self, doc: DocId) -> usize {
        self.nb_keys_computed
            .borrow()
            .get(&doc)
            .copied()
            .unwrap_or(0)
    }

    /// `idoc->nbKeysComputed++` (keys.c:667) — raised for the document whose
    /// tables are being built, BEFORE its 'match' evaluation.
    pub(super) fn bump_nb_keys_computed(&self, doc: DocId) {
        *self.nb_keys_computed.borrow_mut().entry(doc).or_insert(0) += 1;
    }

    /// `xsltInitAllDocKeys` (keys.c:554-604) — run every key definition whose
    /// (name, nameURI) table does not exist yet. Definitions with duplicate
    /// names share one table (keys.c:735-750 reuses it), so a second definition
    /// with the same name is skipped here and re-run by `xsltGetKey`'s own walk.
    pub(super) fn init_all_keys(&self, doc: DocId) -> Result<(), EvalError> {
        if self.nb_keys_computed_for(doc) == self.nb_keys {
            return Ok(());
        }
        for def in self.keys {
            let tkey = (def.name.clone(), def.name_uri.clone());
            if self.has_key_table(doc, &tkey) {
                continue;
            }
            self.init_key_named(doc, &def.name, def.name_uri.as_deref())?;
        }
        Ok(())
    }

    /// `xsltInitDocKeyTable` (keys.c:499-546) — every definition with this
    /// (name, nameURI); none found → XSLT_STATE_STOPPED ("Failed to find key
    /// definition"). The C ignores `xsltInitCtxtKey`'s return (its STOPPED state
    /// unwinds anyway) but stops early once every definition has run.
    pub(super) fn init_key_named(
        &self,
        doc: DocId,
        name: &str,
        name_uri: Option<&str>,
    ) -> Result<(), EvalError> {
        for def in self
            .keys
            .iter()
            .filter(|d| d.name == name && d.name_uri.as_deref() == name_uri)
        {
            // A definition whose match/use evaluation fails propagates its Err
            // (the XSLT_STATE_STOPPED equivalent). No definition with
            // this (name, nameURI): libxslt reports "Failed to find key
            // definition" and sets STOPPED, but xsltGetKey absorbs the return
            // (keys.c:482) and the retry then finds no table → an EMPTY node
            // set; reachable only from get_key's retry, which swallows via
            // is_ok(). Ok(()) preserves that observable.
            self.init_key(doc, def)?;
            if self.nb_keys_computed_for(doc) == self.nb_keys {
                return Ok(());
            }
        }
        Ok(())
    }

    /// `xsltInitCtxtKey` (keys.c:614-878) — build one definition's table for the
    /// document `doc` (the context node's owner doc, not always the
    /// input), with the recursion guard (:639-651) and the context save/restore
    /// (:684-700, :855-870).
    pub(super) fn init_key(&self, doc: DocId, def: &CompiledKey) -> Result<(), EvalError> {
        if self.key_init_level.get() > self.nb_keys {
            // keys.c:652-663 — a recursive key sets XSLT_STATE_STOPPED, but the oracle does NOT
            // fail the transform: probed E (`use="key('k','x')"` on a single key) yields count 0
            // and OK. The nested retry simply finds no table, so the key stays EMPTY. We therefore
            // skip building this definition (Ok) instead of failing.
            return Ok(());
        }
        self.key_init_level.set(self.key_init_level.get() + 1);
        // keys.c:667 — `idoc->nbKeysComputed++` for the document being keyed,
        // BEFORE the 'match' evaluation.
        self.bump_nb_keys_computed(doc);
        let saved_node = self.node.get();
        let saved_size = self.context_size.get();
        let saved_pp = self.proximity_position.get();
        // keys.c:692-693 — the key element's own namespace list is installed
        // for BOTH the 'match' and the 'use' evaluations.
        // keys.c:687/869 — `oldInst = ctxt->inst; ctxt->inst = keyDef->inst;`
        // around BOTH the match and the use evaluations. The pin is the DECLARING document, NOT the
        // calling template's — a key
        // declared in an import resolves `document()` against the import's URL
        // (probe K1: oracle KEY-SUB, we said KEY-TOP). A key declared
        // in an `xsl:include` resolves against the INCLUDED file's URL.
        let res = self.with_inst_and_owner(def.owner.clone(), def.inst, || {
            self.with_ns_scope(def.inst, || self.init_key_body(doc, def))
        });
        self.node.set(saved_node);
        self.context_size.set(saved_size);
        self.proximity_position.set(saved_pp);
        // keys.c:854-856 — the `exit:`/`error:` labels BOTH fall through to
        // `ctxt->keyInitLevel--`, so every path after the increment (including
        // the empty-match `goto exit` at :735 and the failure `goto error`s)
        // pops the level. Without it the level stays raised for the rest of the
        // transform, and `xsltGetKey`'s `keyInitLevel != 0` retry (:477) then
        // re-initialises a definition whose table already exists — appending the
        // SAME node a second time (keys.c:840 `xmlXPathNodeSetAdd` does not
        // dedup), so `count(key(...))` doubles.
        self.key_init_level.set(self.key_init_level.get() - 1);
        res
    }

    /// The body of [`TransformContext::init_key`]. The context node becomes the
    /// DOCUMENT node of `doc` (keys.c:686-690 pins `idoc->doc`, and
    /// `idoc` is the document the `key()` call resolved to, so a
    /// `document()`-switched context node keys THAT tree) and the
    /// proximity/size keep the CALLER's values for the match evaluation
    /// (keys.c:684-697 — saved, never set); they become 1/1 for the use
    /// evaluations (:766-770, the SPEC note "a node list containing just x as
    /// the current node list"). Every evaluation finishes BEFORE the table
    /// borrow, so a nested `key()` inside a `use` expression can never conflict
    /// with the insert. Both evaluations run through the plain
    /// [`CtxtFns`] resolver — `current()` is whatever `Context::node` is (the
    /// document node for the match, keys.c:686-690; the matched node for the use
    /// loop, keys.c:775-776).
    ///
    /// `view` stays a TreeSet over the INPUT plus the fragment registry: its
    /// node-argument methods dispatch on `NodeRef::doc`, so a `use` expression
    /// that calls `document()` still resolves the nodes it returns. Only the
    /// CONTEXT NODE changes.
    pub(super) fn init_key_body(&self, doc: DocId, def: &CompiledKey) -> Result<(), EvalError> {
        let registry = FragmentRegistry {
            frags: &self.fragments,
        };
        let view = TreeSet::new(self.input, &registry);
        let vars = CtxtVars {
            ctx: self,
            base: self.vars_base.get(),
        };
        let fns = CtxtFns::new(self);
        let doc_node = self.doc_root(doc);
        // ONE evaluator for both evaluations. keys.c:686-690 sets
        // `tctxt->node` (and `xpctxt->node`) to `idoc->doc` for the whole 'match'
        // eval and keys.c:775-776 sets it to the MATCHED node for the 'use' loop,
        // so `current()` follows `Context::node` in both — the plain [`CtxtFns`]
        // resolver is enough (the pin is redundant now that [`CurrentFn`]
        // reads [`FnState::xslt_node`]).
        // keys.c:302 compiles `key->nsList = xmlGetNsList(inst->doc,
        // inst)` and keys.c:692 installs it for BOTH evaluations; the caller
        // runs inside `with_ns_scope(def.inst)`, so the frozen list is the
        // `<xsl:key>` element's own declarations.
        let ns = self.site_ns();
        let eval = Evaluator {
            tree: &view,
            prefixes: &ns,
            vars: Some(&vars),
            funcs: Some(&fns),
            log: Some(self),
        };
        self.node.set(doc_node);
        let ctx = Context {
            node: doc_node,
            proximity_position: self.proximity_position.get(),
            context_size: self.context_size.get(),
        };
        let matched = match eval.eval_with_depth(&def.comp, def.comp_depth, &ctx) {
            Ok(Value::Nodes(ns)) => ns,
            // Both stop the run, but `key()` itself has a value, an empty node-set
            // (keys.c:700-731 and `xsltGetKey`).
            Ok(_) => {
                self.note_fn_stop("The 'match' expression did not evaluate to a node set.");
                return Ok(());
            }
            Err(_) => {
                self.note_fn_stop("Failed to evaluate the 'match' expression.");
                return Ok(());
            }
        };
        if matched.is_empty() {
            // keys.c:730-731 — an empty match list creates NO table (so the
            // definition is re-run on the next key access, as libxslt does).
            return Ok(());
        }
        self.context_size.set(1);
        self.proximity_position.set(1);
        let sv = |n: NodeRef| view.string_value(n);
        let mut entries: Vec<(String, NodeId)> = Vec::new();
        for &cur in &matched {
            // keys.c:773-774 — IS_XSLT_REAL_NODE (xsltutils.h:68): namespace
            // declarations are skipped; our `children` lists hold no others.
            if view.kind(cur) == Kind::Namespace {
                continue;
            }
            self.node.set(cur);
            let ectx = Context {
                node: cur,
                proximity_position: 1,
                context_size: 1,
            };
            // The same resolver as the 'match' eval — current() = the
            // MATCHED node here (keys.c:775-776, bug-183), the DOCUMENT node
            // there (keys.c:686-690); both come from `Context::node`.
            let Ok(use_res) = eval.eval_with_depth(&def.usecomp, def.usecomp_depth, &ectx) else {
                // The nodes before this one stay in the table (keys.c:786-792 is a `break`).
                self.note_fn_stop("Failed to evaluate the 'use' expression.");
                break;
            };
            // keys.c:789-812 — a node-set use yields one string per node (an
            // EMPTY node-set skips the node); any other type is cast to a
            // single string.
            let strings: Vec<String> = match &use_res {
                Value::Nodes(ns) | Value::Rtf(ns) => {
                    if ns.is_empty() {
                        continue;
                    }
                    ns.iter().map(|&n| sv(n)).collect()
                }
                other => vec![other.as_string(&sv)],
            };
            // keys.c:842 — xsltSetSourceNodeFlags(ctxt, cur,
            // XSLT_SOURCE_NODE_HAS_KEY): every node whose use produced at least
            // one string carries the flag (the empty-node-set `continue` above
            // skips it — no flag, no entry); keyed_match scans its templates
            // only for those nodes (pattern.c:2449-2480).
            self.key_nodes.borrow_mut().insert(cur);
            for s in strings {
                entries.push((s, cur));
            }
        }
        // keys.c:735-760 + :826-851 — find or create the table, then append
        // every string's node. xmlXPathNodeSetAdd PREVENTS DUPLICATES
        // (xpath.c:2804-2814: it scans the existing node set and returns 0 when
        // the node is already present), so a node whose `use` yields the same
        // value twice is indexed ONCE per value — Xalan idkey59 (`use="x|y|z"`
        // with x=z=25 must not list that div under "25" twice). The first node
        // for a value goes through xmlXPathNodeSetCreate (no check, the list is
        // empty); every later one through the dedup add. The `contains` guard
        // below reproduces both by checking the list we append to.
        let tkey = (def.name.clone(), def.name_uri.clone());
        // The table belongs to `doc` (keys.c:741 `idoc->keys`), so each
        // document the `key()` call resolves to gets its own set.
        let mut all = self.key_tables.borrow_mut();
        let tables = all.entry(doc).or_default();
        let table = tables.entry(tkey).or_default();
        for (s, cur) in entries {
            let list = table.entry(s).or_default();
            if !list.contains(&cur) {
                list.push(cur);
            }
        }
        Ok(())
    }
}

/// `xsltAddKey` (keys.c:277-420): rewrite the `@match` PATTERN into an
/// XPath expression and compile it (plus `@use`) with XML_XPATH_NOVAR.
///
/// `chain_pos` is the CHAIN position of the style that DECLARED the
/// key. keys.c:687 pins `ctxt->inst = keyDef->inst` — the declaring node — so a
/// `document()` inside the key's `match`/`use` resolves against the DECLARING
/// style's doc URL, never the calling template's. `def.owner_url` overrides it when
/// the key came from an `xsl:include`.
///
/// The rewrite (keys.c:307-345) splits `@match` on '|', skipping predicates and
/// quoted strings, and prefixes EVERY alternative that does not start with '/'
/// with "//" — so `match="item"` becomes `//item` and `match="/root/item"`
/// stays `/root/item`; the alternatives are JOINED into one expression with
/// '|'. A blank-only alternative, an unterminated predicate and an empty
/// `@match` are all `style->errors++` → the load fails.
///
/// The function reports failure through an `Option` and
/// COLLECTS its payloads in [`PendingDiags`], because keys.c:375-394 runs BOTH
/// compiles even when the FIRST failed (each arm is a bare `style->errors++`
/// with no `return`) — a key with a bad `match` AND a bad `use` prints TWO
/// blocks. `None` means "a payload was recorded"; the load fails at the END of
/// the walk, not here.
pub(super) fn compile_key(
    def: &KeyDef,
    chain_pos: usize,
    doc: &Document,
    // The DECLARING style's OWN URL — the shared merged arena's URL is the
    // principal's, so a key with no `owner_url` (not `xsl:include`d) resolves
    // its engine-start payload against THIS.
    file_url: Option<&str>,
    pending: &mut PendingDiags,
) -> Option<CompiledKey> {
    let pattern = match split_match_pattern(&def.match_pattern) {
        Ok(p) => p,
        Err(e) => {
            // keys.c:313, :347: reported at the `xsl:key` element.
            let url = def.owner_url.as_deref().or(file_url);
            let line = diag_at_inst(doc, url, def.inst, e.verbatim().to_string());
            pending.record_diag(line, true);
            return None;
        }
    };
    // libxml2's block first, then the pair (keys.c:381/392; the
    // node is `keyDef->inst`, keys.c:687). The block anchors in the text libxml2
    // actually compiles: the REWRITTEN match pattern for `@match`, the raw `@use`.
    let mut comp = None;
    let mut usecomp = None;
    // Neither may use a variable (XML_XPATH_NOVAR, keys.c:380 and 392).
    let compile = |text: &str| forbid_variables(text, crate::streampat::compile_located(text));
    match compile(&pattern) {
        Ok(e) => comp = Some(e),
        Err(le) => {
            pending.record_option(Error::Stylesheet(crate::compile::engine_xpath_error(
                doc,
                // The key's OWN document — an `xsl:include`d
                // key's pair names the included file, not the principal's.
                def.owner_url.as_deref().or(file_url),
                def.inst,
                &pattern,
                &le,
                &format!("xsl:key : 'match' pattern compilation failed '{pattern}'"),
            )));
        }
    }
    match compile(&def.use_expr) {
        Ok(e) => usecomp = Some(e),
        Err(le) => {
            pending.record_option(Error::Stylesheet(crate::compile::engine_xpath_error(
                doc,
                def.owner_url.as_deref().or(file_url),
                def.inst,
                &def.use_expr,
                &le,
                &format!(
                    "xsl:key : 'use' expression compilation failed '{}'",
                    def.use_expr
                ),
            )));
        }
    }
    let (Some(comp), Some(usecomp)) = (comp, usecomp) else {
        return None;
    };
    let comp_depth = compiled_op_depth(&comp);
    let usecomp_depth = compiled_op_depth(&usecomp);
    Some(CompiledKey {
        name: def.name.clone(),
        name_uri: def.name_uri.clone(),
        comp,
        usecomp,
        comp_depth,
        usecomp_depth,
        inst: def.inst,
        owner: decl_owner(chain_pos, def.owner_url.as_deref()),
    })
}

/// `xsltAddKey`'s pattern rewrite (keys.c:307-345). Byte-oriented exactly like
/// the C (blanks are `xmlIsBlank_ch`, the '|' scan stops at a predicate), with
/// explicit `end < len` guards — Rust slices have no NUL terminator (the lesson).
pub(super) fn split_match_pattern(m: &str) -> Result<String, Error> {
    let b = m.as_bytes();
    let mut out: Vec<u8> = Vec::new();
    let mut current = 0usize;
    while current < b.len() {
        let start = current;
        while current < b.len() && is_blank_byte(b[current]) {
            current += 1;
        }
        let mut end = current;
        while end < b.len() && b[end] != b'|' {
            if b[end] == b'[' {
                end = skip_predicate(b, end).ok_or_else(|| {
                    Error::Stylesheet(format!("xsl:key : 'match' pattern is malformed: {m}"))
                })?;
            } else {
                end += 1;
            }
        }
        if current == end {
            return Err(Error::Stylesheet(
                "xsl:key : 'match' pattern is empty".into(),
            ));
        }
        if b[start] != b'/' {
            out.extend_from_slice(b"//");
        }
        out.extend_from_slice(&b[start..end]);
        if end < b.len() && b[end] == b'|' {
            out.push(b'|');
            end += 1;
        }
        current = end;
    }
    if out.is_empty() {
        // keys.c:346-350 — `@match` was empty or blank-only.
        return Err(Error::Stylesheet(
            "xsl:key : 'match' pattern is empty".into(),
        ));
    }
    String::from_utf8(out)
        .map_err(|_| Error::Stylesheet("xsl:key : 'match' pattern is malformed".into()))
}

/// `skipPredicate` (keys.c:236-262): the byte after a `[...]` predicate,
/// quote- and nesting-aware; None = unterminated.
pub(super) fn skip_predicate(b: &[u8], mut end: usize) -> Option<usize> {
    if end >= b.len() {
        return None;
    }
    if b[end] != b'[' {
        return Some(end);
    }
    let mut level = 0i32;
    end += 1;
    while end < b.len() {
        let c = b[end];
        if c == b'\'' || c == b'"' {
            end = skip_string(b, end)?;
            continue;
        } else if c == b'[' {
            level += 1;
        } else if c == b']' {
            if level == 0 {
                return Some(end + 1);
            }
            level -= 1;
        }
        end += 1;
    }
    None
}

/// `skipString` (keys.c:211-229): the byte after the quoted string starting at
/// `end`. A non-quote at `end` returns `end` unchanged (the C's `else return(end)`).
pub(super) fn skip_string(b: &[u8], mut end: usize) -> Option<usize> {
    let limit = match b.get(end) {
        Some(&c) if c == b'\'' || c == b'"' => c,
        _ => return Some(end),
    };
    end += 1;
    while end < b.len() {
        if b[end] == limit {
            return Some(end + 1);
        }
        end += 1;
    }
    None
}

/// [`KeyResolver`] for the transform — the keyed-match side of
/// libxslt's `xsltGetKey` / `xsltGetSourceNodeFlags` / `xsltComputeAllKeys`.
/// The lookup (lookup.rs) and the matcher consult it through
/// `Option<&dyn KeyResolver>`; only the runtime passes `Some(self)`.
impl<'a> KeyResolver for TransformContext<'a> {
    fn get_key(
        &self,
        name: &str,
        name_uri: Option<&str>,
        value: &str,
    ) -> Result<Option<Vec<NodeId>>, EvalError> {
        // Rust method resolution prefers the INHERENT method of the same name,
        // so this delegates to the implementation — no recursion. The INPUT document — keyed
        // template matching reads `ctxt->document`,
        // which transform.c:696 pins to the input's info and nothing else re-pins
        // (pattern.c:2243-2250 only creates one when it is NULL, the RTF case).
        self.get_key(PRIMARY_DOC, name, name_uri, value)
    }

    fn node_has_key(&self, node: NodeId) -> bool {
        self.key_nodes.borrow().contains(&node)
    }

    fn has_templ_key_patterns(&self) -> bool {
        // xsltCountKeys (transform.c:5729-5738) walks the import chain and sets
        // hasTemplKeyPatterns when ANY style has a non-empty keyMatch list (the
        // registry's key bucket — templates whose steps[0] is a KEY step,
        // pattern.c:2116-2117). Chain-aware (an imported template with
        // a key() match pattern counts).
        self.chain.iter().any(|st| !st.registry.key.is_empty())
    }

    fn keys_pending(&self) -> bool {
        // pattern.c:2466-2468 — ctxt->document->nbKeysComputed < ctxt->nbKeys.
        // The INPUT document's counter — `ctxt->document` is pinned to
        // the input's info at transform.c:696 and the keyed-match path never
        // switches it (pattern.c:2243-2250 only creates one when it is NULL).
        self.nb_keys_computed_for(PRIMARY_DOC) < self.nb_keys
    }

    fn compute_all_keys(&self, _node: NodeId) -> Result<bool, EvalError> {
        // pattern.c:2231-2263 — the candidate only matters on the dead `ctxt->document == NULL`
        // path (the document info is set when the context is created, transform.c:696, and never
        // NULLed): every call reaches xsltInitAllDocKeys, which computes the INPUT document's keys.
        // The C always returns 0 (keys.c:610 — a definition failure is ignored at :601 and its
        // STOPPED state unwinds at the next CHECK_STOPPED). Our Err-based model surfaces that
        // failure HERE instead: a failing definition propagates its Err so the keyed-match lookup
        // fails the transform; otherwise this returns true.
        self.init_all_keys(PRIMARY_DOC)?;
        Ok(true)
    }
}
