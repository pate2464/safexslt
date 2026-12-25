//! EXSLT `func:function` and `func:result`: compiling, calling and returning (libexslt functions.c).

use super::*;

/// A compiled `func:result` — libexslt's `exsltFuncResultPreComp`
/// (functions.c:35-41), built by `exsltFuncResultComp` (:585-694).
///
/// `select` is read with `xmlGetNsProp(inst, "select", NULL)` (:678) — a BINDING-LESS attribute
/// only, so a prefixed `func:select` does NOT match (contrast [`cns_prop`], which matches both) —
/// and compiled with `xsltXPathCompileFlags(style, sel, 0)` (:680). That call raises NO
/// `style->errors` on a broken expression (xsltutils.c:2549-2579: it just returns NULL, and :680
/// does not check), so `select` is None BOTH when the attribute is ABSENT and when its expression
/// FAILS TO PARSE, and the runtime falls through to the content / empty-string branch
/// (:729/:769/:807). Probed `result-bad-select`: the oracle accepts that load (rc 0).
///
/// The `nsList`/`nsNr` pair (:686-692, `xmlGetNsList`) is NOT stored here: the
/// runtime recomputes exactly the same list from the same tree through
/// [`TransformContext::with_ns_scope`], the shape this code already uses for a
/// variable's `@select` (preproc.c:2349 compiles the same `xmlGetNsList`).
#[derive(Debug, Clone)]
pub(super) struct CompiledFuncResult {
    /// `comp->select` — the parsed `@select`; None when absent or unparseable.
    pub(super) select: Option<Expr>,
    /// The select's compiled-op recursion depth, computed once at engine start
    /// (0 when there is no select) so the runtime hands it to `eval_with_depth`
    /// instead of walking the AST per eval — same shape as `CompiledValueOf.depth`.
    pub(super) depth: usize,
}

/// `exsltFuncData` (functions.c:27-33) — the TRANSFORM-level slot of the EXSLT
/// functions module, `xmlMalloc`'d and zeroed by `exsltFuncInit` (:148-155) for
/// every transform and reached through `xsltGetExtData` (:709).
///
/// Only `result` and `error` are modelled. `funcs` is the definition table
/// ( [`Stylesheet::func_defs`], merged by `exsltFuncInit` :141-172 and turned
/// into registered XPath functions ), and `ctxtVar` is ONLY ever
/// assigned by the call itself (`exsltFuncFunctionFunction` :437-450), so
/// :725 (`ctxt->contextVariable = data->ctxtVar`) restores a NULL here — the
/// call is what makes it meaningful.
#[derive(Default)]
pub(super) struct ExsltFuncData {
    /// `result` — the value the running function's `func:result` stored (:814): an evaluated
    /// expression, a result-tree fragment ([`Value::Rtf`]) or the empty string (:812). The
    /// fragment is kept alive by `func_result_frags`.
    pub(super) result: Option<Value>,
    /// `error` — set by :718 (already instanciated), :742 (content must be
    /// empty), :782 (out of memory) and :799 (`ret == NULL`).
    pub(super) error: bool,
}

/// `exsltFuncFunctionFunction` (functions.c:286-489) — the CALL of a
/// `func:function` DEFINITION. `exsltFuncInit` (functions.c:141-172)
/// registers every definition into the transform's function hash at transform
/// time, so a definition IS callable; [`CtxtFns::lookup`] answers it. ONE
/// instance per definition lives in [`CtxtFns::func_calls`], so `lookup` hands
/// back the instance whose `def` matches the call's (`ns_uri`, local name) — the
/// definition is baked in, so the call never needs the name libxml2 parks on
/// `ctxt->context->function`/`functionURI` right before the call
/// (xpath.c:11002-11008). The orchestration is [`TransformContext::func_call`].
pub(super) struct FuncCallFn<'b, 'a> {
    pub(super) ctx: &'b TransformContext<'a>,
    /// The definition this instance answers for (`exsltFuncFunctionData`).
    pub(super) def: &'a FuncDef,
}

impl<'b, 'a> XsltFunction for FuncCallFn<'b, 'a> {
    fn call(&self, _tree: &dyn Tree, _state: &FnState, args: &[Value]) -> Result<Value, EvalError> {
        // :444 — the body runs against `tctxt->node` (the XSLT context node), not
        // the evaluation's XPath node, so `tree`/`state` are unused here.
        self.ctx.func_call(self.def, args)
    }
}

impl<'a> TransformContext<'a> {
    /// `exsltFuncResultElem` (functions.c:697-815) — store the value of the `func:function` being
    /// executed into the transform's `exsltFuncData` slot. **Unreachable today**: probed shows no
    /// stylesheet can instantiate a `func:result` without a call — a nested `func:function` fails
    /// with "failed to find extension function" first (`function` is registered TOP-LEVEL only,
    /// functions.c:830, so it is not in the element table), and a stray `func:result` is rejected
    /// at load by [`check_func_result`].
    ///
    /// :725 (`ctxt->contextVariable = data->ctxtVar`) is NOT ported: `ctxtVar`
    /// is only ever assigned by the call itself (:437-450), so it is NULL here
    /// and the assignment would be a no-op.
    pub(super) fn func_result_elem(&self, inst: NodeId) -> Result<(), Error> {
        // :709-714 — `xsltGetExtData` answers NULL only when the module was
        // never initialised for this transform. `exsltFuncInit` (:148-155)
        // allocates the slot for EVERY transform, so ours is always present.
        //
        // :715-720 — the "func:result already instanciated" guard. This is a
        // GENERIC error plus `data->error = 1`: it does NOT call
        // `xsltTransformError`, does NOT stop the transform and stores NO
        // result, so it stays `Ok` here.
        //
        // The guard is REACHABLE and its line is BARE (`xsltGenericError`, xsltutils.c:575-583): no
        // `runtime error:` context line, NO state change. The load check only rejects a
        // `func:result` as a SIBLING of another, so one inside a MULTI-NODE `xsl:for-each`
        // instantiates it TWICE and the second hits this. Answers it before the stack line.
        if self.func_data.borrow().result.is_some() {
            self.note_bare_line("func:result already instanciated");
            self.func_data.borrow_mut().error = true;
            return Ok(());
        }
        // The precomp is missing only when the element was never walked; libxslt
        // would have no psvi there either and never reach this element, so an
        // EMPTY precomp (select = NULL) is the faithful reading.
        let comp = self.func_result_map.get(&inst);
        let children = self.style.doc.children(inst);
        // The select's compiled-op depth, computed once at engine start so the
        // runtime hands it to eval_with_depth instead of walking the AST per eval.
        let depth = comp.map(|c| c.depth).unwrap_or(0);
        let (value, frag) = match comp.and_then(|c| c.select.as_ref()) {
            Some(expr) => {
                // :738-744 — a `func:result` WITH a select attribute must have
                // EMPTY content: generic error + `data->error = 1`, no result.
                //
                // The generic error is a BARE line written FIRST (`xsltGenericError`,
                // xsltutils.c:575-583: no `runtime error:` context line, NO state change), then the
                // flag. Answers it before the caller's own pair.
                if !children.is_empty() {
                    self.note_bare_line(
                        "func:result content must be empty if the function has a select attribute",
                    );
                    self.func_data.borrow_mut().error = true;
                    return Ok(());
                }
                // :745-757 — the `xpathCtxt->namespaces/nsNr/node` swap. The list
                // is the one `exsltFuncResultComp` precomputed from THIS element
                // (:686-692, `xmlGetNsList`); [`Self::with_ns_scope`] installs
                // exactly it and restores the caller's afterwards, and the
                // evaluation node is `ctxt->node` (:751) — our current node.
                //
                // :759-763 — a failing evaluation is a GENERIC error and a plain
                // `return`: `data->error` is NOT set and NO result is stored, so
                // the transform is NOT stopped. Our evaluator answers `Err` for
                // the same situations, so the error is swallowed here.
                match self.with_ns_scope(inst, || {
                    let ns = self.site_ns();
                    let vars = CtxtVars {
                        ctx: self,
                        base: self.vars_base.get(),
                    };
                    let registry = FragmentRegistry {
                        frags: &self.fragments,
                    };
                    let view = TreeSet::new(self.input, &registry);
                    let fns = CtxtFns::new(self);
                    let ctx = Context {
                        node: self.node.get(),
                        proximity_position: self.proximity_position.get(),
                        context_size: self.context_size.get(),
                    };
                    let eval = Evaluator {
                        tree: &view,
                        prefixes: &ns,
                        vars: Some(&vars),
                        funcs: Some(&fns),
                        log: Some(self),
                    };
                    eval.eval_with_depth(expr, depth, &ctx)
                }) {
                    Ok(v) => (v, None),
                    Err(_) => {
                        emit_log_entry("exsltFuncResultElem: ret == NULL");
                        return Ok(());
                    }
                }
            }
            // :769-806 — the CONTENT branch, :807-813 the empty-string branch.
            // [`Self::eval_rtf`] is the same shape as `xsltCreateRVT` /
            // `xsltRegisterLocalRVT` / the `insert` swap / `xsltApplyOneTemplate`
            // / `xmlXPathNewValueTree` (variables.c:945-997), so the fragment it
            // builds is what :795 stores. The C swaps only `ctxt->insert` (:789-793) and leaves
            // `ctxt->output` on the result tree, while `eval_rtf` swaps both. `output` only
            // decides which document owns a new node, so nobody can see the difference.
            // `ret->boolval = 0` (:805) has no counterpart — it only stops
            // older libxml2 from freeing the fragment's nodes, and our
            // [`FragmentRegistry`] keeps the document alive by DocId.
            None if children.is_empty() => (Value::Str(String::new()), None),
            None => {
                let (v, id) = self.eval_rtf(children)?;
                self.local_fragments.add(id);
                (v, Some(id))
            }
        };
        // :768 — the select branch marks every fragment the value points into
        // `XSLT_RVT_FUNC_RESULT` ("to avoid garbage collecting of tree
        // fragments before the function exits"), and :787 flags the content
        // branch's fresh container the same way. [`Self::reclaim_fragment`]
        // honours the flag, so the tree outlives the scope that owns it
        // (general/bug-213: `<xsl:variable name="v">` + `<func:result
        // select="$v"/>`).
        let mut flagged: Vec<DocId> = Vec::new();
        match &value {
            Value::Nodes(refs) | Value::Rtf(refs) => {
                for r in refs {
                    // xsltFlagRVTs only touches result-tree fragments
                    // (variables.c:304-305, `doc->name[0] == ' '`); a node of
                    // the input document is left alone.
                    if r.doc != PRIMARY_DOC && !flagged.contains(&r.doc) {
                        flagged.push(r.doc);
                    }
                }
            }
            _ => {}
        }
        if let Some(id) = frag {
            if !flagged.contains(&id) {
                flagged.push(id);
            }
        }
        self.func_result_frags.borrow_mut().extend(flagged);
        // :814 — `data->result = ret`.
        self.func_data.borrow_mut().result = Some(value);
        Ok(())
    }

    /// `exsltFuncFunctionFunction` (functions.c:286-489) — run one
    /// `func:function` DEFINITION and answer its `func:result`. The caller
    /// params' DEFAULT evaluation (:387-431) and the `fake` node's write check
    /// (:359/:475-482) are here too — both are observable through the general
    /// suite (bug-201 / bug-215). So are the caller's PASSED arguments (:393-395 popped, :421-426
    /// written over each default).
    pub(super) fn func_call(&self, def: &FuncDef, args: &[Value]) -> Result<Value, EvalError> {
        // :322-328 — called with too many arguments → XPATH_INVALID_ARITY.
        if args.len() > def.nargs {
            return Err(EvalError::InvalidArity);
        }
        // :329-339 — `paramNode = func->content->prev` (:330-333), so a
        // definition whose EVERY child is an `xsl:param` ([`FuncDef::content`] is
        // None) has `paramNode == NULL` with `nargs != 0`: libxslt says so and
        // RETURNS WITHOUT PUSHING a value, and it has not popped the caller's
        // arguments either (:393-395 is below).
        if def.content.is_none() && def.nargs != 0 {
            crate::stderr::line(format_args!(
                "exsltFuncFunctionFunction: nargs != 0 and param == NULL"
            ));
            return arguments_left(args);
        }
        // :346-354 — the recursion guard. A function called recursively during
        // the evaluation of its OWN arguments never reaches
        // xsltApplySequenceConstructor's depth check, so this runs BEFORE the
        // body. The C logs "Potentially infinite recursion", sets
        // `state = XSLT_STATE_STOPPED` and RETURNS WITHOUT PUSHING a value, so the
        // caller finds what the arguments left on the stack.
        // The stack guard (stack.rs) joins the count check: the recursion
        // through a param's OWN arguments never reaches the sequence
        // constructor's check, so a raised --maxdepth could outgrow the worker
        // stack here; this same error answers that instead.
        if self.depth.get() >= self.max_depth || crate::stack::exhausted() {
            self.note_fn_log(&format!(
                "exsltFuncFunctionFunction: Potentially infinite recursion detected in function {{{}}}{}.",
                def.uri, def.name
            ));
            self.stopped.set(true);
            self.doc_failures.borrow_mut().note_stop_after_error();
            return arguments_left(args);
        }
        // :354 — depth++, and :488's depth-- runs on EVERY exit of the body below.
        self.depth.set(self.depth.get() + 1);
        // libxml2 goes on counting the operations of the expression that made the call, and soon
        // gives up. The body has expressions of its own, and the check above ends an endless call.
        let _own_count = safexslt_xpath::mode::fixed().then(|| safexslt_xpath::depth::enter(0));
        let marked = self.func_result_frags.borrow().len();
        let result = self.func_call_run(def, args);
        // :465: the caller owns the result from here on.
        self.func_result_frags.borrow_mut().truncate(marked);
        self.depth.set(self.depth.get() - 1);
        result
    }

    /// The body of `exsltFuncFunctionFunction` (:302-482). The caller params'
    /// DEFAULT evaluation (:387-431), the fresh variable scope (:437-441) and the
    /// `fake` node (:359/:442/:475-482) are here.
    ///
    /// ARG ORDER: libxslt pops the caller's values off the XPath stack in
    /// REVERSE (:393-395, `for (i = nargs - 1; i >= 0; i--) args[i] =
    /// valuePop(ctxt)`) into `args[i]`, and libxml2 pushes them in SOURCE order
    /// (xpath.c:10956-10967 chains one `XPATH_OP_ARG` per argument, the first
    // deepest), so the reverse-pop restores source order: `args[i]` IS the
    /// (i+1)-th argument as written. [`Evaluator::eval_args`] hands us the same
    /// source-order `Vec`, so `args[i]` maps straight onto the i-th `xsl:param`
    /// (:421-426 walks the param chain in DECLARATION order). Same reasoning as
    /// The strings functions.
    pub(super) fn func_call_run(&self, def: &FuncDef, args: &[Value]) -> Result<Value, EvalError> {
        // :304-305 — save the caller's result slot and clear it, so a NESTED call
        // never reads the outer function's result.
        let old_result = self.func_data.borrow_mut().result.take();
        // :385 — `newBase` is the caller's stack top, captured BEFORE the params
        // are pushed; the C only moves `varsBase` to it at :441.
        let old_vars_base = self.vars_base.get();
        let new_base = self.local_stack.borrow().len();
        // :387-431 — the caller params. They are evaluated in the CALLER's scope
        // (`varsBase` is still the caller's until :441) and pushed above the
        // caller's top, so the function's window `[new_base, varsNr)` covers
        // them. A param with @select whose evaluation fails is logged
        // ("Failed to evaluate the expression of variable '%s'.",
        // variables.c:924-929) and fails the transform — bug-201's recursive
        // default dies here. The param is pushed all the same, without a value unless the
        // caller passed one, and the next ones are evaluated; the body then doesn't run.
        let (params, body) = self.func_body(def);
        // The params so far, the last one first: each one is linked to those before it
        // (`param->next = params`, functions.c:428), which is what `xsltDebug` prints.
        let mut before: Vec<StackElem> = Vec::new();
        for (i, &p) in params.iter().enumerate() {
            let Some(comp) = self.variables.get(&p).cloned() else {
                continue;
            };
            let (default, frag) = match self.eval_local_var(&comp, p) {
                Ok((value, frag)) => (Some(value), frag),
                Err(_) => {
                    if self.doc_failures.borrow().state == XsltState::Stopped {
                        self.stopped.set(true);
                    }
                    (None, Vec::new())
                }
            };
            // :421-426 — a PASSED argument OVERWRITES the default's value (the C frees
            // the default's object first). The default is STILL evaluated even when an
            // argument is passed (:413), so its side effects — the recursion guard, a
            // failing select — stay; only the stored value is replaced. `frag` is kept
            // even then: libxslt frees the default's container with the stack elem
            // (:446 / :451-452), which is what the scope-exit reclaim below does.
            let value = args.get(i).cloned().or(default);
            let elem = StackElem {
                name: comp.name,
                ns_uri: comp.ns_uri,
                failed: value.is_none(),
                value: value.unwrap_or_else(|| Value::Str(String::new())),
                kind: VarKind::Param,
                fragments: frag,
                chain: (before.clone().into(), 0),
            };
            if params.len() > 1 {
                before.insert(
                    0,
                    StackElem {
                        chain: Default::default(),
                        ..elem.clone()
                    },
                );
            }
            self.local_stack.borrow_mut().push(elem);
        }
        self.vars_base.set(new_base);
        // :359 + :442 — the `fake` node is the body's insert point. libxslt
        // creates it in `ctxt->output` (unattached) and points `ctxt->insert`
        // at it; the body's result-tree writes land under it. We create a
        // DETACHED node in the output arena (libxml2's xmlNewDocNode is
        // likewise unattached — attaching it under the root would serialize it)
        // and restore `insert` after the body.
        let fake = {
            let mut out = self.output.borrow_mut();
            let root = out.root();
            let f = out.new_element(root, "fake");
            out.unlink(f);
            f
        };
        let old_insert = self.insert.get();
        self.insert.set(fake);
        // `contextVariable` (:439-450, :725) needs no counterpart: what the function returns stays in the list of the
        // instruction that calls it, and a variable takes over what its expression added to that list.
        // :444 — the body: `func->content` and its following siblings.
        //
        // `xsltApplyOneTemplate` returns VOID (transform.c:3316) and its `CHECK_STOPPED` (:3324,
        // xsltInternals.h:1811) is the ONLY gate, so the answer here is DISCARDED: a failing body
        // raises `ctxt->state` at its OWN site and the call carries on to :455-479, where the
        // function still pushes `data->result` — the CALLER then sees a value and logs NOTHING
        // more. Answers TWO pairs where ours answered THREE (the extra `… element value-of` +
        // "XPath evaluation returned no result." was the OUTER call's pair). The run still FAILS,
        // through the STATE the body's own site raised: transform.c:6171-6174 nulls the result for
        // ANY state != OK, which [`crate::apply_stylesheet_with_opts`] reads at the end of the run
        // (rc 10, empty stdout, "no result for"). The same registration-position cut as
        // [`Self::apply_one_template`]'s inherited list.
        let inherited = inherited_namespaces(
            &self.style.doc,
            def.node,
            self.style.ext_tokens(def.node),
            &self.style.exclude_ns,
        );
        let _ = self.apply_sequence_constructor(self.node.get(), &body, Some(&inherited));
        self.insert.set(old_insert);
        // :446-450 — pop the body's variables (reclaiming their owned fragments
        // first, the shape) and restore the caller's scope. A fragment
        // the func:result flagged `XSLT_RVT_FUNC_RESULT` is refused by
        // [`Self::reclaim_fragment`] (variables.c:580-584), so the value the
        // caller reads below still has its tree.
        self.drop_variables(self.vars_base.get());
        self.vars_base.set(old_vars_base);
        // :455-456 — the func:result error flag (set by func_result_elem).
        let error = self.func_data.borrow().error;
        // :458-467 — read the result; :469 restore the caller's slot.
        let result = self.func_data.borrow_mut().result.take();
        self.func_data.borrow_mut().result = old_result;
        // :455-456 — `data->error != 0` (set by [`Self::func_result_elem`]) goes to
        // `error:` and SKIPS the `valuePush` (:479), so the FUNC op's
        // `ctxt->valueNr != frame + 1` check trips XPATH_STACK_ERROR and libxml2
        // prints its own bare line (2.11.9 xpath.c:13197-13199) — the SAME shape as
        // the `wrote` arm below.
        //
        // The VARIANT is load-bearing, exactly as this code says: `xsltGenericError` raised NO
        // state, so `xsl:number value="f:sc()"` SWALLOWS the NULL (numbers.c:746/808 — amount 0,
        // NOTHING inserted) and the run goes ON at rc 0 (the judge answers `<n></n>` where ours
        // answered rc 9 and a failed run). A `TransformError` makes [`Self::number_get_value`]
        // PROPAGATE it instead.
        if error {
            // The `XPath error : Stack usage error` line is NOT written
            // here. The evaluator's [`EngineLog`] sink writes it when this `Err`
            // reaches [`Evaluator::eval`] — which is exactly where libxml2's FUNC
            // op writes it (2.11.9 xpath.c:13197-13199), so writing it here too
            // would print it twice.
            return Err(EvalError::StackError);
        }
        // :475-482 — it is an error if the body produced RESULT NODES: the fake
        // collected children ("cannot write to result tree while executing a
        // function"). bug-215's `<xsl:element name="elem"/>` body lands here.
        let wrote = {
            let out = self.output.borrow();
            !out.get(fake).children.is_empty()
        };
        if wrote {
            // `xsltGenericError`, NOT `xsltTransformError`, so the
            // line is BARE: no `runtime error:` context line, no state change
            // ([`TransformContext::note_bare_line`]). The C's format string puts a
            // COLON after the name (`"{%s}%s: cannot write…"`), not our comma.
            self.note_bare_line(&format!(
                "{{{}}}{}: cannot write to result tree while executing a function",
                def.uri, def.name
            ));
            // :481's `goto error` SKIPS the `valuePush` (:479), so the FUNC op's `ctxt->valueNr !=
            // frame + 1` check trips XPATH_STACK_ERROR and libxml2 prints its own line (2.11.9
            // xpath.c:13197-13199). Answers it right after the bare line. That line now comes from
            // the evaluator's [`EngineLog`] sink, not from here — see the `error` arm above. The
            // VARIANT is load-bearing: `xsltGenericError` raises NO state, so the run's failure
            // comes from the CALLER's site, not here. A `TransformError` would make
            // [`Self::number_get_value`] PROPAGATE it (transform.c's `xsl:number` swallows every
            // other engine error — numbers.c:808 leaves amount 0 and inserts NOTHING), failing a
            // run the judge renders. `StackError` is swallowed there exactly as the C swallows the
            // NULL.
            return Err(EvalError::StackError);
        }
        self.output.borrow_mut().drop_detached(fake);
        match result {
            Some(value) => Ok(value),
            None => Ok(Value::Str(String::new())),
        }
    }

    /// The LEADING `xsl:param` children and the BODY of a `func:function`
    /// (functions.c:329-333 / :538 / :444). `content` is the first NON-param
    /// child ([`compile_func_def`]), and `nargs` counts the leading params — so
    /// the kids before `content` ARE the param chain the C walks back from
    /// `content->prev` (:399-406), and the body is `content` onward (:444). For
    /// a no-param definition both halves are as before.
    pub(super) fn func_body(&self, def: &FuncDef) -> (Vec<NodeId>, Vec<NodeId>) {
        let kids: Vec<NodeId> = self.style.doc.children(def.node).to_vec();
        let split = match def.content {
            Some(c) => kids.iter().position(|&x| x == c).unwrap_or(kids.len()),
            None => kids.len(),
        };
        (kids[..split].to_vec(), kids[split..].to_vec())
    }
}

/// Compile a `func:result` — `exsltFuncResultComp` (functions.c:585-694) in its
/// own order: the VALIDITY checks first (:594-655, [`check_func_result`], every
/// violation `style->errors++` → the load fails), then the `@select`
/// precompilation (:676-682).
///
/// The `@select` is read with `plain_attr` = `xmlGetNsProp(inst, "select", NULL)` (:678): a
/// BINDING-LESS attribute only, so a prefixed `func:select` is NOT found and the runtime takes the
/// content branch instead. A failing expression is NOT an error — `xsltXPathCompileFlags` returns
/// NULL and raises no `style->errors` (xsltutils.c:2549-2579, unchecked at :680), so it is recorded
/// as [`CompiledFuncResult::select`] = None and the load still succeeds (probed: oracle rc 0).
pub(super) fn compile_func_result(
    doc: &Document,
    inst: NodeId,
) -> Result<CompiledFuncResult, Error> {
    check_func_result(doc, inst)?;
    let select = plain_attr(doc, inst, "select").and_then(|raw| {
        // functions.c:676-682 — xsltXPathCompileFlags raises
        // libxml2's block on a broken expression, but :680 does NOT check the
        // result: the load STILL succeeds (probe f01: the block prints, rc 0)
        // and the runtime takes the content branch.
        match crate::streampat::compile_located(raw) {
            Ok(e) => Some(e),
            Err(le) => {
                emit_eval_xpath_error(raw, &le);
                None
            }
        }
    });
    // The select's compiled-op depth, computed once at engine start so the
    // runtime hands it to eval_with_depth instead of walking the AST per eval.
    let depth = select.as_ref().map(compiled_op_depth).unwrap_or(0);
    Ok(CompiledFuncResult { select, depth })
}

/// `exsltFuncResultComp`'s "validity" checks (functions.c:594-655). EVERY
/// violation is `style->errors++` (:608/630/642/652), which fails the
/// stylesheet load — so each one is an [`Error::Stylesheet`] here.
///
/// (1) :600-610 — the only element allowed to FOLLOW a `func:result` is
/// `xsl:fallback`; text/comment siblings are skipped (`test->type !=
/// XML_ELEMENT_NODE`).
/// (2) :619-655 — the ancestor walk from `inst->parent`: reaching the top of
/// the tree without passing a `func:function` in the EXSLT functions namespace
/// is an error (libxslt raises it at the `XML_DOCUMENT_NODE` / `xsl:stylesheet`
/// check, :620-632 — our walk ends at a NULL parent and raises the same), a
/// second `func:result` on the way is an error (:638-644), and so is an
/// `xsl:variable` / `xsl:param` ancestor (:646-654). A `func:function`
/// ancestor STOPS the walk successfully (:635-637).
pub(super) fn check_func_result(doc: &Document, inst: NodeId) -> Result<(), Error> {
    let mut sib = doc.next_sibling(inst);
    while let Some(s) = sib {
        sib = doc.next_sibling(s);
        if doc.get(s).kind != NodeKind::Element {
            continue;
        }
        if is_xslt_elem(doc, s) && doc.get(s).name == "fallback" {
            continue;
        }
        return Err(Error::Stylesheet(
            "exsltFuncResultElem: only xsl:fallback is allowed to follow func:result".into(),
        ));
    }
    let mut test = doc.parent(inst);
    while let Some(t) = test {
        test = doc.parent(t);
        if is_xslt_elem(doc, t) && doc.get(t).name == "stylesheet" {
            return Err(Error::Stylesheet(
                "func:result element not a descendant of a func:function".into(),
            ));
        }
        if doc.namespace_uri(t) == Some(crate::extensions::EXSLT_FUNCTIONS_NAMESPACE) {
            let name = doc.get(t).name.as_str();
            if name == "function" {
                return Ok(());
            }
            if name == "result" {
                return Err(Error::Stylesheet(
                    "func:result element not allowed within another func:result element".into(),
                ));
            }
        }
        if is_xslt_elem(doc, t) && (doc.get(t).name == "variable" || doc.get(t).name == "param") {
            return Err(Error::Stylesheet(
                "func:result element not allowed within a variable binding element".into(),
            ));
        }
    }
    Err(Error::Stylesheet(
        "func:result element not a descendant of a func:function".into(),
    ))
}

/// What the caller of a function gets that returns without touching the stack: libxml2 wants
/// exactly one value there (xpath.c:11009-11011), and a single argument is one.
fn arguments_left(args: &[Value]) -> Result<Value, EvalError> {
    match args {
        [one] => Ok(one.clone()),
        _ => Err(EvalError::StackError),
    }
}
