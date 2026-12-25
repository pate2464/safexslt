//! Executing a template body: the dispatch to each instruction, `for-each`, `if`, `choose` and fallback (transform.c, `xsltApplySequenceConstructor`).

use super::*;

impl<'a> TransformContext<'a> {
    /// `xsltApplySequenceConstructor` (transform.c:2321), non-refactored
    /// path (:2733-2979) with the descend/skip_children loop reduced to what
    /// the default rules can emit: text nodes have no children, comments/PIs are ignored,
    /// instructions skip their own stylesheet children (their func handles
    /// them).
    pub(super) fn apply_sequence_constructor(
        &self,
        context_node: NodeId,
        body: &[NodeId],
        inherited: Option<&[(String, String)]>,
    ) -> Result<(), Error> {
        // CHECK_STOPPED (transform.c:2354; xsltInternals.h:1811:
        // `if (ctxt->state == XSLT_STATE_STOPPED) return;`), reached through
        // `xsltApplyOneTemplate` (:3324) for an RTF body and through
        // `xsltEvalTemplateString` (templates.c:243) for a message/comment. The
        // body is SKIPPED, not run: the caller still gets a value — libxslt's
        // container was already created (variables.c:1201 `xsltCreateRVT`) and is
        // simply EMPTY, so the global succeeds with "" and logs nothing.
        if self.stopped.get() {
            return Ok(());
        }
        if body.is_empty() {
            return Ok(());
        }
        // :2360-2371 — the depth check runs BEFORE depth++. `xsltTransformError(ctxt, NULL, list,
        // …)` (transform.c:2359) names `list`, the sequence constructor's FIRST node, so the
        // context line is built from `body[0]`. libxslt's stylesheet preprocessor has already
        // unlinked the comments and the ignorable blanks (compile.rs `preprocess_element`), which
        // is what the judge's line names too. The stack guard (stack.rs) joins the count check: a
        // user-raised --maxdepth can outgrow the worker stack before the count guard fires, and
        // this same error answers that instead of the run overflowing.
        if self.depth.get() >= self.max_depth || crate::stack::exhausted() {
            let prefix = body.first().map(|n| self.node_error_context(*n));
            let err = self.stop_site(&seq_depth_text(self.max_depth), prefix);
            // transform.c:2366 — `xsltDebug` runs BEFORE the STOPPED state. The
            // stack here ALREADY holds the template whose body is running (its
            // `templPush` at :3147 precedes the sequence constructor at :3220).
            emit_debug_dump(&self.xslt_debug_dump());
            return Err(err);
        }
        self.depth.set(self.depth.get() + 1);
        let res = self.process_sequence(context_node, body, inherited);
        // :3043 — depth-- on every exit path.
        self.depth.set(self.depth.get() - 1);
        res
    }
}

impl<'a> TransformContext<'a> {
    /// Whether the node was MARKED as an extension element at engine start.
    ///
    /// libxslt does NOT re-run `xsltCheckExtPrefix` at transform
    /// time — the sequence constructor reads the COMPILE-TIME flag
    /// (transform.c:2828-2841, `cur->psvi != NULL` → `cur->psvi ==
    /// xsltExtMarker`), set by `xsltStylePreCompute` (preproc.c:2357-2365) from
    /// the tokens of the style that PARSED the node (xslt.c:5022-5023). An
    /// imported document is parsed as its OWN style (xslt.c:6565
    /// `xsltNewStylesheetInternal(parentStyle)` starts `nsDefs` empty,
    /// xslt.c:776), so its root's `extension-element-prefixes` tokens mark
    /// ONLY its own elements and the principal's table never sees them — which
    /// is exactly exslt/functions function.7 and general/bug-137 (both declare
    /// `func` in the IMPORT only). The mark is built by [`walk_body`] from each
    /// chain style's own table.
    ///
    /// The token rule underneath (kept for the COMPILE side, where the table is
    /// still consulted): PREFIX-based, not URI-based — probe S: the token matches
    /// the PREFIX even when the element rebinds it to a different URI; probe F2:
    /// a "#default" token does NOT match an element bound by a prefix to the
    /// same URI; an element with no namespace binding is never an extension
    /// (xslt.c:5022 tests `cur->ns != NULL` first).
    pub(super) fn is_extension_element(&self, node: NodeId) -> bool {
        self.ext_marks.contains(&node)
    }

    /// `xsltApplyFallbacks` (transform.c:1839-1865) — the same scan the
    /// extension arm inlines (transform.c:2855-2866): apply EVERY
    /// `xsl:fallback` child's children through the full sequence constructor
    /// (the context node is unchanged; the nested call is depth-managed, as
    /// in C). Returns whether at least one fallback was found: the extension
    /// arm errors when none is (transform.c:2869-2873), the
    /// uncompiled-instruction path does not — "was not compiled"
    /// (transform.c:2750-2752) is `xsltGenericError`, stderr-only.
    pub(super) fn apply_fallbacks(
        &self,
        context_node: NodeId,
        node: NodeId,
    ) -> Result<bool, Error> {
        let mut found = false;
        for &child in self.style.doc.children(node) {
            if is_xslt_elem(&self.style.doc, child) && self.style.doc.get(child).name == "fallback"
            {
                found = true;
                let children = self.style.doc.children(child).to_vec();
                self.apply_sequence_constructor(context_node, &children, None)?;
            }
        }
        Ok(found)
    }

    /// Run an `xsl:` element that was never compiled: its fallbacks, or a line that says so
    /// (transform.c:2741-2756).
    fn apply_uncompiled(&self, context_node: NodeId, node: NodeId) -> Result<(), Error> {
        if !self.apply_fallbacks(context_node, node)? {
            let name = &self.style.doc.get(node).name;
            bare_generic_line(&format!(
                "xsltApplySequenceConstructor: {name} was not compiled"
            ));
        }
        Ok(())
    }

    /// Report an `xsl:` element that has no business where it stands, and go on
    /// (transform.c:2798-2801).
    fn unexpected_element(&self, node: NodeId) {
        let name = &self.style.doc.get(node).name;
        self.doc_failures.borrow_mut().note_unexpected(
            Some(self.node_error_context(node)),
            &format!("Unexpected XSLT element '{name}'."),
        );
    }

    /// The `debug` extension element (extra.c:56-107): list the running templates and the
    /// variables on the error stream. It makes no result nodes.
    pub(super) fn ext_debug(&self) {
        emit_debug_dump(&self.xslt_debug_dump());
    }

    /// `xsltExtElementTest` (extensions.c:2102-2143) — libxslt's own test module's `test` element
    /// (`XSLT_DEFAULT_URL`). ONE comment node `libxslt:test element test worked` is added to the
    /// insert point (:2140-2142, `xmlNewComment` + `xmlAddChild`); nothing else happens. The
    /// instruction's content and attributes are IGNORED, and its children are skipped by the caller
    /// (transform.c:2906 `goto skip_children` ). The C's four early-return guards (:2109-2139:
    /// module data, context, current node, instruction) and the `ctxt->insert == NULL` guard can
    /// never fire here: the module is always initialised, and our insert point is always a live
    /// node.
    pub(super) fn ext_test(&self) {
        let insert = self.insert.get();
        self.output
            .borrow_mut()
            .push_comment(insert, "libxslt:test element test worked");
    }

    /// `xmlSearchNs` (libxml2 2.11.9 tree.c:5654-5720) — is `prefix` bound in
    /// scope at `node` of the STYLESHEET tree? The walk is the node's own
    /// declarations and then each ancestor's, which is exactly
    /// [`Self::in_scope_ns_list`]. The predefined `xml` prefix never comes here:
    /// `xsltGetQNameURI` (xsltutils.c:871-879) handles "xml:" itself before the
    /// lookup, and xmlSearchNs would answer it unconditionally anyway.
    pub(super) fn ns_prefix_bound(&self, node: NodeId, prefix: &str) -> bool {
        let registry = FragmentRegistry {
            frags: &self.fragments,
        };
        let view = TreeSet::new(&*self.style.doc, &registry);
        in_scope_ns_list(&view, node)
            .iter()
            .any(|(p, href, _)| p == prefix && href.is_some())
    }
}

/// What a sequence constructor puts back at its end.
struct Place {
    node: NodeId,
    insert: NodeId,
    inst: Option<NodeId>,
    /// How many local variables there are.
    variables: usize,
}

impl<'a> TransformContext<'a> {
    /// The nodes of a sequence constructor (transform.c:2382-3041): run them, then drop the variables that they made
    /// and put the context back. `inherited` are the namespaces for the elements of a template's first level.
    pub(super) fn process_sequence(
        &self,
        context_node: NodeId,
        body: &[NodeId],
        inherited: Option<&[(String, String)]>,
    ) -> Result<(), Error> {
        let place = self.place();
        let outcome = self.run_nodes(context_node, body, inherited);
        self.go_back(place);
        outcome
    }

    /// Where the run is now.
    fn place(&self) -> Place {
        Place {
            node: self.node.get(),
            insert: self.insert.get(),
            inst: self.inst.get(),
            variables: self.local_stack.borrow().len(),
        }
    }

    /// Put the context back to that place, and drop the variables made since then.
    fn go_back(&self, place: Place) {
        self.drop_variables(place.variables);
        self.node.set(place.node);
        self.insert.set(place.insert);
        self.inst.set(place.inst);
    }

    /// Run the nodes one after the other until one fails or the run is stopped. The content of literal result elements
    /// needs no recursion, as in libxslt: they can be nested deeper than the stack allows, and don't count for the
    /// depth limit.
    fn run_nodes(
        &self,
        context_node: NodeId,
        body: &[NodeId],
        inherited: Option<&[(String, String)]>,
    ) -> Result<(), Error> {
        let mut nodes = body.iter();
        let mut outer = Vec::new();
        loop {
            let Some(&cur) = nodes.next() else {
                let Some((rest, place)) = outer.pop() else {
                    return Ok(());
                };
                // Only the end of the whole sequence puts the current node back (transform.c:3039).
                let node = self.node.get();
                self.go_back(place);
                self.node.set(node);
                nodes = rest;
                continue;
            };
            self.inst.set(Some(cur));
            let fragments = self.local_fragments.len();
            match self.style.doc.get(cur).kind {
                NodeKind::Text => {
                    let text = self.style.doc.get(cur);
                    let content = text.value.as_deref().unwrap_or_default();
                    self.push_result_text(self.insert.get(), content, text.noenc, true);
                }
                NodeKind::Element if is_xslt_elem(&self.style.doc, cur) => {
                    self.run_instruction(context_node, cur)?;
                }
                NodeKind::Element if self.is_extension_element(cur) => {
                    self.run_extension_element(context_node, cur)?;
                }
                NodeKind::Element => {
                    let place = self.place();
                    let inherited = inherited.filter(|_| outer.is_empty());
                    let copy = self.copy_literal_result(cur, place.insert, inherited)?;
                    let children = self.style.doc.children(cur);
                    if !children.is_empty() {
                        outer.push((nodes, place));
                        nodes = children.iter();
                        self.insert.set(copy);
                    }
                }
                _ => {}
            }
            self.release_local_fragments(fragments);
            // A stop is not always an error of the node that caused it, for example a global variable that fails
            // (transform.c:3001). The callers up to the template see it here too.
            if self.stopped.get() {
                return Ok(());
            }
        }
    }

    /// Run an element of the XSLT namespace (transform.c:2738-2803).
    fn run_instruction(&self, context_node: NodeId, cur: NodeId) -> Result<(), Error> {
        match self.style.doc.get(cur).name.as_str() {
            "apply-templates" => self.apply_templates(context_node, cur),
            "variable" => self.push_local(cur, false),
            "call-template" => self.call_template(context_node, cur),
            "apply-imports" => self.apply_imports(context_node, cur),
            "message" => self.message(context_node, cur),
            "value-of" => self.value_of(context_node, cur),
            "element" => self.element(context_node, cur),
            "copy" => self.copy_node(context_node, cur),
            "copy-of" => self.copy_of(context_node, cur),
            "comment" => self.comment(context_node, cur),
            "processing-instruction" => self.processing_instruction(context_node, cur),
            "attribute" => self.attribute(context_node, cur),
            "for-each" => self.for_each(context_node, cur),
            "number" => self.number(context_node, cur),
            "if" => self.if_instruction(context_node, cur),
            "choose" => self.choose(context_node, cur),
            "document" => self.document_elem(context_node, cur),
            // Compiled, but only their parents know what to do with them. The run goes on and fails at its end
            // (transform.c:2798-2802). Most such stylesheets are refused when they are compiled.
            "sort" => {
                // xsltSort does nothing else (transform.c:3881-3892).
                let text = "xsl:sort : improper use this should not be reached";
                self.note_fn_log_at(cur, text);
                Ok(())
            }
            "param" | "when" | "with-param" | "text" => {
                self.unexpected_element(cur);
                Ok(())
            }
            // Never compiled: `otherwise`, `fallback` and names that XSLT 1.0 doesn't have (preproc.c:2280-2339).
            _ => self.apply_uncompiled(context_node, cur),
        }
    }

    /// Run an extension element: one of ours, one of the host program, or its fallbacks (transform.c:2837-2906).
    fn run_extension_element(&self, context_node: NodeId, cur: NodeId) -> Result<(), Error> {
        use crate::extensions::{ExtElement, extras, is_exslt_namespace};
        let element = self.style.doc.get(cur);
        let uri = element
            .ns
            .and_then(|ns| self.style.doc.get(ns).value.as_deref())
            .unwrap_or("");
        // A module that the program never registered doesn't exist.
        let ours = extras()
            .lookup_element(uri, &element.name)
            .filter(|_| !is_exslt_namespace(uri) || self.ext_registered(&element.name, uri));
        match ours {
            Some(ExtElement::Debug) => self.ext_debug(),
            Some(ExtElement::Test) => self.ext_test(),
            Some(ExtElement::Document) => return self.document_elem(context_node, cur),
            Some(ExtElement::FuncResult) => return self.func_result_elem(cur),
            _ => {
                let hook = self.host_ext.as_ref();
                if let Some(outcome) = hook.and_then(|hook| hook(self, context_node, cur, uri)) {
                    return outcome;
                }
                if !self.apply_fallbacks(context_node, cur)? {
                    // The run goes on and fails at its end (transform.c:2869-2873).
                    let text = format!(
                        "xsltApplySequenceConstructor: failed to find extension {}",
                        element.name
                    );
                    self.note_fn_log_at(cur, &text);
                }
            }
        }
        Ok(())
    }
}

impl<'a> TransformContext<'a> {
    /// Evaluate a compiled expression with `xsltPreCompEval` semantics
    /// (transform.c:350): the context node is the `node` argument, the caller's
    /// proximity position and context size are used AS-IS, and the prefix
    /// resolver / variable stack / extension functions are the transform's.
    /// Shared by `xsl:apply-templates` and `xsl:for-each` (both call
    /// `xsltPreCompEval`, :4896 / :5470) and by `xsl:if`/`xsl:when`'s
    /// `xsltPreCompEvalToBoolean` (:5209 / :5327 — the same setup, then a
    /// boolean cast). An evaluation failure is an immediate [`Err`]: libxslt's
    /// xsltTransformError sets state=STOPPED and the result is nulled
    /// (:6173), so the transform fails.
    pub(super) fn eval_expr(
        &self,
        context_node: NodeId,
        expr: &Expr,
        depth: usize,
    ) -> Result<Value, Error> {
        self.eval_expr_kind(context_node, expr, depth)
            .map_err(|e| Error::Runtime(format!("XPath evaluation failed: {e:?}")))
    }

    /// [`Self::eval_expr`] for a `test` (`xsltPreCompEvalToBoolean`).
    pub(super) fn eval_test(
        &self,
        context_node: NodeId,
        test: &Expr,
        depth: usize,
    ) -> Result<Value, EvalError> {
        let ctx = Context {
            node: context_node,
            proximity_position: self.proximity_position.get(),
            context_size: self.context_size.get(),
        };
        self.with_evaluator(|eval| eval.eval_test(test, depth, &ctx))
    }

    /// [`Self::eval_expr`] WITHOUT the [`Error`] wrap — a caller that has to
    /// branch on the [`EvalError`] VARIANT uses this ([`Self::number_get_value`] must tell
    /// libxslt's `xsltTransformError`
    /// failures apart from the ones `xmlXPathEvalExpression` merely returns
    /// NULL for).
    pub(super) fn eval_expr_kind(
        &self,
        context_node: NodeId,
        expr: &Expr,
        depth: usize,
    ) -> Result<Value, EvalError> {
        let ctx = Context {
            node: context_node,
            proximity_position: self.proximity_position.get(),
            context_size: self.context_size.get(),
        };
        self.eval_expr_at(&ctx, expr, depth)
    }

    /// [`Self::eval_expr_kind`] with the CONTEXT already built: a
    /// registered function that evaluates an expression at RUNTIME
    /// (`saxon:eval`, `saxon:evaluate`) passes the evaluation's own context
    /// ([`FnState`]) instead of the transform's cells, exactly like
    /// `xmlXPathCompiledEval(expr, ctxt->context)` (saxon.c:152).
    pub(super) fn eval_expr_at(
        &self,
        ctx: &Context,
        expr: &Expr,
        depth: usize,
    ) -> Result<Value, EvalError> {
        self.with_evaluator(|eval| eval.eval_with_depth(expr, depth, ctx))
    }

    /// Call `f` with the evaluator of the instruction that runs.
    fn with_evaluator<T>(&self, f: impl FnOnce(&Evaluator<'_>) -> T) -> T {
        let vars = CtxtVars {
            ctx: self,
            base: self.vars_base.get(),
        };
        let registry = FragmentRegistry {
            frags: &self.fragments,
        };
        let view = TreeSet::new(self.input, &registry);
        let fns = CtxtFns::of_instruction(self);
        // The prefix resolver is the CALL SITE's — every caller of this
        // function runs inside `with_ns_scope(inst)`, so the instruction's own
        // declarations answer first (bug-8-'s imported `my:item`).
        let ns = self.site_ns();
        let eval = Evaluator {
            tree: &view,
            prefixes: &ns,
            vars: Some(&vars),
            funcs: Some(&fns),
            log: Some(self),
        };
        f(&eval)
    }
}

impl<'a> TransformContext<'a> {
    /// `xsltForEach` (transform.c:5403). Evaluate the compiled `@select`
    /// with the caller's context node and the caller's proximity/size, then run
    /// the body's sequence constructor once per selected node: the node becomes
    /// `ctxt->node` (:5550) and the proximity position is 1-based (:5558), while
    /// the context size becomes the LIST size for the whole loop (:5541). Every
    /// exit path restores the node / proximity / size (:5563-5577). An empty
    /// (or NULL) list goes straight to the restore (:5492). The leading
    /// `xsl:sort` children are applied by `xsltDoSortFunction` (:5509-5540) —
    /// ([`Self::do_sort`]).
    pub(super) fn for_each(&self, context_node: NodeId, inst: NodeId) -> Result<(), Error> {
        let comp = self
            .for_each_map
            .get(&inst)
            .ok_or_else(|| Error::Runtime("xsl:for-each : compilation failed".into()))?;
        let saved = SavedContext {
            node: self.node.get(),
            mode: self.mode.borrow().clone(),
            mode_uri: self.mode_uri.borrow().clone(),
            context_size: self.context_size.get(),
            proximity_position: self.proximity_position.get(),
            doc: self.context_doc.get(),
        };
        let mut list = match self.with_ns_scope(inst, || {
            self.eval_expr(context_node, &comp.select, comp.depth)
        }) {
            // :5473 — a plain XPATH_NODESET only; an RTF value
            // (Value::Rtf, XPATH_XSLT_TREE) fails here exactly as it does for
            // apply-templates.
            Ok(Value::Nodes(nodes)) => nodes,
            // transform.c:5476-5483 — NOT a node-set. NOTE the asymmetry kept on purpose: libxslt
            // logs here but does NOT set the state (no `ctxt->state = XSLT_STATE_STOPPED` at
            // :5477-5483), so this stays `Error::Runtime` (rc 9) while apply-templates' twin
            // (:4906) stops. transform.c:5476-5483 LOGS through `xsltTransformError(ctxt, NULL,
            // inst, …)` but does NOT set the state, so the entry takes a log place and the state
            // stays whatever it was (rc 9). The context line names `inst`, the `xsl:for-each`
            // element (`… line 3 element for-each`).
            Ok(_) => {
                self.restore(saved);
                let text = "The 'select' expression does not evaluate to a node set.";
                let prefix = self.inst_error_context();
                self.doc_failures
                    .borrow_mut()
                    .note_logged_pair(text, prefix.clone());
                return Err(Error::Runtime(render_entry(text, prefix.as_deref())));
            }
            // transform.c:5486-5488 — the select's XPath evaluation FAILED: log
            // libxslt's own text AND raise the state.
            // The C passes `inst`, pinned to `ctxt->inst` by the
            // sequence constructor (transform.c:2761).
            Err(_) => {
                self.restore(saved);
                return Err(self.stop_site(
                    "Failed to evaluate the 'select' expression.\n",
                    self.inst_error_context(),
                ));
            }
        };
        if list.is_empty() {
            self.restore(saved);
            return Ok(());
        }
        let children = self.style.doc.children(inst).to_vec();
        // :5509-5540 — only LEADING xsl:sort children are collected (there is
        // NO text skip here: a text child ends the collection); the rest of
        // the children (from `body_start` on) form the body.
        let mut body_start = 0;
        if children.first().is_some_and(|&c| {
            is_xslt_elem(&self.style.doc, c) && self.style.doc.get(c).name == "sort"
        }) {
            // :5514 — the FIRST sort is collected unconditionally; the max
            // check (:5523-5528) fires on the 16th.
            let mut group = vec![children[0]];
            let mut j = 1;
            while j < children.len() {
                let c = children[j];
                if !(is_xslt_elem(&self.style.doc, c) && self.style.doc.get(c).name == "sort") {
                    break;
                }
                if group.len() >= MAX_SORT {
                    // :5523-5528 — the 16th sort in the for-each variant. NOTE
                    // the ASYMMETRY kept on purpose: the C logs
                    // its own text and `goto error` WITHOUT
                    // `ctxt->state = XSLT_STATE_STOPPED`, so this stays
                    // `Error::Runtime` (rc 9) while apply-templates' twin
                    // (:5054-5060) stops (rc 10) — the same split as the
                    // non-node-set select (:5477 vs :4906). Do NOT "harmonise"
                    // the two. The text here differs from apply-templates' too:
                    // no count in the middle and "this processor." not "this
                    // processor's settings.".
                    // The C passes `curInst`, the `xsl:sort` element
                    // ITSELF (transform.c:5524), not `ctxt->inst`. The arm logs
                    // through `note_logged_pair` and keeps `Error::Runtime` (rc 9):
                    // the state note is the ASYMMETRY above, not the log's.
                    self.restore(saved);
                    let text = format!(
                        "The number of xsl:sort instructions exceeds the maximum \
                         ({}) allowed by this processor.",
                        MAX_SORT
                    );
                    let prefix = self.node_error_context(c);
                    self.doc_failures
                        .borrow_mut()
                        .note_logged_pair(&text, Some(prefix.clone()));
                    return Err(Error::Runtime(render_entry(&text, Some(&prefix))));
                }
                group.push(c);
                j += 1;
            }
            // :5539 — sort BEFORE contextSize becomes the list size (the AVT
            // attributes see the caller's context size).
            if let Err(e) = self.do_sort(context_node, &group, &mut list) {
                self.restore(saved);
                return Err(e);
            }
            body_start = j;
        }
        // :5460-5461 — the "current template rule" is CLEARED for the
        // instantiation of xsl:for-each (restored at :5573): an
        // xsl:apply-imports inside the body has no current rule and errors.
        let old_rule = self.current_rule.get();
        self.current_rule.set(None);
        self.context_size.set(list.len());
        let mut res = Ok(());
        for (i, &cur) in list.iter().enumerate() {
            self.node.set(cur);
            self.proximity_position.set(i + 1);
            // :5553-5556 — `xpctxt->doc` follows the node, EXCEPT for a
            // namespace node, which the guard skips; the road
            // restores the old value at :5575.
            if self.node_kind(cur) != Kind::Namespace {
                self.context_doc.set(cur.doc);
            }
            if let Err(e) = self.apply_sequence_constructor(cur, &children[body_start..], None) {
                res = Err(e);
                break;
            }
        }
        self.current_rule.set(old_rule);
        self.restore(saved);
        res
    }

    /// `xsltIf` (transform.c:5297) with XSLT_FAST_IF (:5323-5352): evaluate the
    /// compiled `@test` to a boolean (`xsltPreCompEvalToBoolean`, :399 —
    /// `xmlXPathCompiledEvalToBoolean`) and run the children when it is true.
    /// An evaluation failure sets state=STOPPED (:5343) → the transform fails,
    /// i.e. an immediate [`Err`]. The sequence constructor's context node is
    /// the `contextNode` argument (:5350-5351).
    pub(super) fn if_instruction(&self, context_node: NodeId, inst: NodeId) -> Result<(), Error> {
        let comp = self
            .tests
            .get(&inst)
            .ok_or_else(|| Error::Runtime("xsl:if : compilation failed".into()))?;
        // transform.c:5342-5345 (XSLT_FAST_IF, DEFINED at xsltInternals.h:73):
        // `res == -1` → `ctxt->state = XSLT_STATE_STOPPED; goto error;` with NOTHING
        // logged (the `error:` label just returns; the `#else` arms at :5381/:5385 are
        // dead code). The failing test raises the empty `Stopped` through
        // [`Self::stop_silent`] (the no-log-place note), not the old `Runtime` wrap.
        // The test installs the list ON the compiled test (transform.c:424 —
        // `xpctxt->namespaces = comp->nsList`, built at the precompute walk
        // preproc.c:2349), not one looked up per eval.
        let test = match self.with_scope(Arc::clone(&comp.ns), || {
            self.eval_test(context_node, &comp.test, comp.depth)
        }) {
            Ok(v) => v,
            Err(_) => return Err(self.stop_silent()),
        };
        if test.as_boolean() {
            // transform.c:5350 — the C hands `node->children` straight to the
            // sequence constructor; the stylesheet doc is read-only during
            // the transform, so the arena's child slice is walked in place.
            let children = self.style.doc.children(inst);
            return self.apply_sequence_constructor(context_node, children, None);
        }
        Ok(())
    }

    /// `xsltChoose` (transform.c:5138). XSLT_REFACTORED is OFF (xsltInternals.h:80 — the `#define`
    /// is commented out), so the content model IS checked at transform time: no children →
    /// :5151-5156 "The instruction has no content", a first child that is not an `xsl:when` →
    /// :5163-5167 "xsl:when expected first". Both arms are the LOG-ONLY class and both **RETURN**
    /// from the instruction only: the pair raises the STATE OK→ERROR (xsltutils.c:770-772) and
    /// `CHECK_STOPPED` tests STOPPED, so the WALK goes ON and a later `<xt:document>` still writes
    /// its file. H1/W1/W2 measured judge rc 9 + `files=['out.xml']` against our `Err` unwind's
    /// NOTHING (the wrong-output class), plus the missing `runtime error: … line N element choose`
    /// context line. The run still FAILS on both sides — only the file and the context line were
    /// wrong.
    ///
    /// Then every leading `xsl:when` is
    /// tested (:5209) and the FIRST true one wins (:5246); with none true, an
    /// `xsl:otherwise` fires (:5255). The winner's children run through the
    /// sequence constructor with `ctxt->node` as the context node (:5280 — the
    /// C passes `ctxt->node`, not the `contextNode` argument; the two are equal
    /// here because nothing between the template entry and this point changes
    /// `ctxt->node`).
    pub(super) fn choose(&self, context_node: NodeId, inst: NodeId) -> Result<(), Error> {
        let doc = &self.style.doc;
        // transform.c:5150 — the C reads `inst->children` directly and the
        // stylesheet doc is read-only during the transform, so the arena's
        // child slice is walked in place — no per-choose Vec copy.
        let children = doc.children(inst);
        let Some(&first) = children.first() else {
            // transform.c:5151-5156 — LOG and RETURN (:5155).
            self.note_fn_log("xsl:choose: The instruction has no content.");
            return Ok(());
        };
        if !is_xslt_elem(doc, first) || doc.get(first).name != "when" {
            // transform.c:5163-5167 — LOG and RETURN (:5166).
            self.note_fn_log("xsl:choose: xsl:when expected first");
            return Ok(());
        }
        let mut idx = 0usize;
        let mut chosen = None;
        while idx < children.len() {
            let cur = children[idx];
            if !is_xslt_elem(doc, cur) || doc.get(cur).name != "when" {
                break; // :5182 — the walk stops at the first non-when child.
            }
            let comp = self
                .tests
                .get(&cur)
                .ok_or_else(|| Error::Runtime("xsl:when : not compiled".into()))?;
            // transform.c:5211-5214 (XSLT_FAST_IF): the same `res == -1` → STOPPED +
            // `goto error` with NOTHING logged (the `#else` arm at :5236 is dead
            // code). [`Self::stop_silent`], the no-log-place note. The test
            // installs the list ON the compiled test (transform.c:424 —
            // `xpctxt->namespaces = comp->nsList`), not one looked up per eval.
            let test = match self.with_scope(Arc::clone(&comp.ns), || {
                self.eval_test(context_node, &comp.test, comp.depth)
            }) {
                Ok(v) => v,
                Err(_) => return Err(self.stop_silent()),
            };
            if test.as_boolean() {
                chosen = Some(cur);
                break;
            }
            idx += 1;
        }
        if chosen.is_none() && idx < children.len() {
            let cur = children[idx];
            if is_xslt_elem(doc, cur) && doc.get(cur).name == "otherwise" {
                chosen = Some(cur);
            }
        }
        match chosen {
            Some(cur) => {
                // transform.c:5280 — the winner's children go straight into
                // the sequence constructor; the slice is walked in place.
                let body = doc.children(cur);
                self.apply_sequence_constructor(self.node.get(), body, None)
            }
            None => Ok(()), // :5268 — no when matched and no otherwise.
        }
    }
}
