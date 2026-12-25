//! Instructions that create one node or print a message: `element`, `attribute`, `comment`, `processing-instruction`, `value-of`, `message`.

use super::*;

impl<'a> TransformContext<'a> {
    /// `xsltEvalAttrValueTemplate` (templates.c:412-441) — read one attribute
    /// of `inst` with `xsltGetNsProp`'s match (`ns == None` → the name-only
    /// read, bindings ignored; `Some(uri)` → the 2-branch [`cns_prop`] match)
    /// and run its value through the runtime AVT scan. A missing
    /// attribute is `Ok(None)`.
    ///
    /// Every `{…}` run is evaluated at the current node (`ctxt->node`, templates.c:149) with the stylesheet's gathered prefix
    /// map: the C passes `xmlGetNsList(inst->doc, inst)` — the declarations in
    /// scope at the instruction — the same set for a stylesheet element
    /// (probes c1/c2/c3: a prefix the stylesheet does NOT declare fails here,
    /// unlike the empty-resolver `@select` path of [`Self::eval_select_url`]).
    pub(super) fn eval_attr_template(
        &self,
        inst: NodeId,
        name: &str,
        ns: Option<&str>,
    ) -> Result<Option<String>, Error> {
        eval_attr_value_template(
            &self.style.doc,
            inst,
            name,
            ns,
            &|expr: &str| {
                // attrvt.c:219 — `xmlGetNsList(attr->doc, attr->parent)`: the
                // declarations in scope at the element owning the attribute.
                self.with_ns_scope(inst, || self.eval_avt_expr(expr))
            },
            // templates.c:319/:365 log through
            // `xsltTransformError(ctxt, NULL, inst, …)`, so the context line names
            // the ARGUMENT `inst`, not `ctxt->inst` (the rule: use
            // `note_fn_log_at`, which is identical wherever the two agree).
            &|msg: &str| self.note_fn_log_at(inst, msg),
        )
    }

    /// The HOST's `xsltEvalAttrValueTemplate` road (templates.c:
    /// 412-441), the capi export's engine half. The host callback holds an
    /// instruction node of the STYLESHEET (`inst`), not an arena id, so the capi
    /// maps it through the stylesheet's copy-IN reverse table and hands the id
    /// here; the context node is the walk's OWN ([`Self::node`], the mirror of
    /// `ctxt->node` — templates.c:149) and the variable scope is the suspended
    /// one (the template's `$v`). The machinery is [`Self::eval_attr_template`]'s
    /// — the same road the file-writing extension elements ride.
    pub fn eval_host_attr_template(
        &self,
        inst: NodeId,
        name: &str,
        ns: Option<&str>,
    ) -> Result<Option<String>, Error> {
        self.eval_attr_template(inst, name, ns)
    }

    /// `xsltAttrTemplateValueProcessNode` for a host: the text with every `{...}`
    /// replaced by its value at the current node. `inst` gives the namespaces.
    pub fn eval_host_avt(&self, text: &str, inst: Option<NodeId>) -> Option<String> {
        let report = |msg: &str| match inst {
            Some(inst) => self.note_fn_log_at(inst, msg),
            None => self.note_fn_log(msg),
        };
        let eval = |expr: &str| {
            let run = || self.eval_avt_expr(expr);
            match inst {
                Some(inst) => self.with_ns_scope(inst, run),
                None => self.with_scope(Default::default(), run),
            }
        };
        eval_template(text, &eval, &report).ok().flatten()
    }

    /// `xsltEvalTemplateString` for a host: the text that the content of an instruction
    /// makes, or `None` if it has no content.
    pub fn host_template_string(
        &self,
        context_node: NodeId,
        inst: NodeId,
    ) -> Result<Option<String>, Error> {
        let children = self.style.doc.children(inst).to_vec();
        self.eval_template_string(context_node, &children)
    }

    /// `xsltMessage` for a host: `inst` is any element with the content of a message.
    pub fn host_message(&self, context_node: NodeId, inst: NodeId) -> Result<(), Error> {
        self.message(context_node, inst)
    }

    /// The HOST's `xsltEvalXPathString`/`Ns` and
    /// `xsltEvalXPathPredicate` engine half (templates.c:57-110/:126-194): the C
    /// evaluates a libxml2-COMPILED expression at `ctxt->node` with
    /// `ctxt->xpathCtxt`'s variables; the capi reads the expression's SOURCE off
    /// the comp expr (libxslt keeps it — `_xmlXPathCompExpr.expr`, xpath.c:983,
    /// set at :14247) and re-compiles it here, because libxml2's own
    /// Eval/Compile roads are not used.
    ///
    /// The resolver shape is the C's own `xmlXPathNsLookup` (xpath.c:5135-5157):
    /// the caller's in-scope list FIRST (the Ns road's `nsList`, mapped by the
    /// capi through the copy-IN side table), then the context's `nsHash` — which
    /// is ALWAYS NULL in libxslt 1.1.45 (`xsltGatherNamespaces` runs
    /// before `style->doc` is set, xslt.c:6616/:6667), so the list is the ONLY
    /// source and the plain `xsltEvalXPathString` (templates.c:194, no list)
    /// resolves through NOTHING but the evaluator's own `xml` special case.
    ///
    /// A compile or evaluation failure answers `Err` — the C's
    /// `xmlXPathCompiledEval` hands back NULL and the caller sets
    /// `XSLT_STATE_STOPPED` (templates.c:98/:166); the capi owns that flip.
    ///
    /// Without a node (`ctxt->node` is NULL) everything relative is empty.
    pub fn eval_host_xpath(
        &self,
        node: impl Into<Option<NodeId>>,
        expr: &str,
        ns: Option<&BTreeMap<String, String>>,
    ) -> Result<Value, EvalError> {
        let node = node.into();
        let parsed = match crate::streampat::compile_located(expr) {
            Ok(e) if node.is_none() => super::no_document::without_node(e),
            Ok(e) => e,
            // The C's comp expr is already compiled, so a source that fails to
            // compile here is unreachable through a real host; the same failure
            // shape as an evaluation error (the capi answers NULL + STOPPED).
            Err(_) => return Err(EvalError::ExprError(expr.to_string())),
        };
        let vars = CtxtVars {
            ctx: self,
            base: self.vars_base.get(),
        };
        let registry = FragmentRegistry {
            frags: &self.fragments,
        };
        let view = TreeSet::new(self.input, &registry);
        let fns = CtxtFns::new(self);
        // The gathered table is NOT a fallback (the nsHash is NULL);
        // the caller's list alone answers, and `xml` is special-cased by the
        // evaluator itself (`step_uri`/`call_uri`).
        let prefixes = MapResolver(ns.cloned().unwrap_or_default());
        let eval = Evaluator {
            tree: &view,
            prefixes: &prefixes,
            vars: Some(&vars),
            funcs: Some(&fns),
            log: Some(self),
        };
        let ctx = Context {
            node: node.unwrap_or(self.input.root()),
            proximity_position: self.proximity_position.get(),
            context_size: self.context_size.get(),
        };
        let answer = eval.eval(&parsed, &ctx);
        // The resolver of a run reports these two itself (xpath.c:12014, :13117-13177).
        match answer.as_ref().map_err(EvalError::unwrap_stack_left) {
            Err(EvalError::UndefinedPrefix(_)) => {
                self.note_bare_line("XPath error : Undefined namespace prefix");
            }
            Err(EvalError::UndefinedRefPrefix(reference)) => {
                let (kind, name, prefix) = &**reference;
                self.note_bare_line(&format!(
                    "xmlXPathCompOpEval: {kind} {name} bound to undefined prefix {prefix}"
                ));
            }
            _ => {}
        }
        answer
    }

    /// The string-value of one node of a host evaluation's result
    /// (templates.c:154-158: `xmlXPathConvertString` reads the first node's
    /// content through its OWN tree). The fragment registry resolves a foreign
    /// document's tree, exactly like the run's own view — a `document()` node-set
    /// in the expression answers its first node's content, not "".
    pub fn host_node_string(&self, node: NodeId) -> String {
        let registry = FragmentRegistry {
            frags: &self.fragments,
        };
        let view = TreeSet::new(self.input, &registry);
        view.string_value(node)
    }
}

impl<'a> TransformContext<'a> {
    /// One runtime-AVT expression: parse, evaluate at `context_node`, convert
    /// to a string (`xmlXPathConvertString` — a node-set takes its first
    /// node's string-value in document order, empty → "").
    ///
    /// A failing parse or evaluation does NOT fail the walk
    /// here. templates.c:153-167 (`xsltEvalXPathStringNs`): a NULL compile →
    /// `xmlXPathCompiledEval(NULL)` returns NULL silently (xpath.c:11931-11932),
    /// then :166 sets `XSLT_STATE_STOPPED` with NO message; the caller's AVT
    /// scan skips the chunk on the NULL (templates.c:350-353). So we raise it
    /// through [`Self::note_silent_stop`] (the CHECK_STOPPED Cell + the final
    /// state, no log entry: a later transform error takes its own seq) and
    /// return `Ok(None)`. The
    /// apply-stylesheet net (transform.c:6173 nulls the result for any state
    /// != OK) still fails the run at the end — rc 10 — after the judge's
    /// follow-through messages ("href/URI-Reference not found").
    pub(super) fn eval_avt_expr(&self, expr: &str) -> Result<Option<String>, Error> {
        // attrvt.c:282 compiles through xmlXPathCtxtCompile.
        let parsed = match crate::streampat::compile_located(expr) {
            Ok(p) => p,
            Err(le) => {
                // templates.c:346-353 — the RUNTIME-AVT compile
                // raises libxml2's block and nothing else (the "Attribute ... Failed
                // to compile" message is the LOAD-time attrvt.c:282 path).
                emit_eval_xpath_error(expr, &le);
                self.note_silent_stop();
                return Ok(None);
            }
        };
        let vars = CtxtVars {
            ctx: self,
            base: self.vars_base.get(),
        };
        let registry = FragmentRegistry {
            frags: &self.fragments,
        };
        let view = TreeSet::new(self.input, &registry);
        let fns = CtxtFns::new(self);
        // The CALL SITE's resolver — the only caller
        // ([`Self::eval_attr_template`]) runs inside `with_ns_scope(inst)`, so
        // the frozen list is the attribute's own in-scope declarations.
        let ns = self.site_ns();
        let eval = Evaluator {
            tree: &view,
            prefixes: &ns,
            vars: Some(&vars),
            funcs: Some(&fns),
            log: Some(self),
        };
        // templates.c:149 takes the current node, not the node that the instruction was called for.
        let ctx = Context {
            node: self.node.get(),
            proximity_position: self.proximity_position.get(),
            context_size: self.context_size.get(),
        };
        let value = match eval.eval(&parsed, &ctx) {
            Ok(v) => v,
            Err(_) => {
                // An EVALUATION failure is the same road: xmlXPathCompiledEval
                // hands back NULL (templates.c:165-167), STOPPED is set with no
                // message, and the chunk is skipped. Nothing extra is printed —
                // the judge's block belongs to the compile failure above.
                self.note_silent_stop();
                return Ok(None);
            }
        };
        Ok(Some(match value {
            Value::Nodes(nodes) | Value::Rtf(nodes) => match nodes.first() {
                Some(&n) => view.string_value(n),
                None => String::new(),
            },
            other => other.as_string(&|_| String::new()),
        }))
    }
}

impl<'a> TransformContext<'a> {
    /// `xsltMessage` (xsltutils.c:492-529) — the `xsl:message` instruction.
    /// The content is a sequence constructor evaluated into a string
    /// ([`Self::eval_template_string`] = `xsltEvalTemplateString`,
    /// templates.c:210) and written to the ERROR stream — it produces NO result
    /// nodes, so the difftest (stdout only) never sees it. `@terminate` is read
    /// with `xmlGetNsProp(inst, "terminate", NULL)` = [`plain_attr`]: "yes" →
    /// the transform STOPS after the message, "no" → it continues, anything else
    /// is an xsltTransformError (state=ERROR → the result is nulled → the run
    /// fails). A missing message (no children → NULL) writes nothing.
    ///
    /// Divergence recorded: libxslt writes to `ctxt->error`
    /// when a custom error function is installed and `xsltproc -e` sends
    /// messages to stdout — the CLI here always uses the default error stream.
    pub(super) fn message(&self, context_node: NodeId, inst: NodeId) -> Result<(), Error> {
        let mut terminate = false;
        if let Some(v) = plain_attr(&self.style.doc, inst, "terminate") {
            if v == "yes" {
                terminate = true;
            } else if v == "no" {
                terminate = false;
            } else {
                // xsltutils.c:492-497 — reported, and the message is still written.
                self.doc_failures.borrow_mut().note_unexpected(
                    Some(self.node_error_context(inst)),
                    "xsl:message : terminate expecting 'yes' or 'no'",
                );
            }
        }
        let children = self.style.doc.children(inst).to_vec();
        let content = self.eval_template_string(context_node, &children)?;
        if let Some(v) = &content {
            // The content is written through `ctxt->error`
            // (:501-504, :522), the handler `xsltSetTransformErrorFunc` installed,
            // so it is an entry in the oracle's error log like any transform error
            // and the LAST one wins. Record it here with its position;
            // [`DocFailures::recorded_error`] decides whether it becomes the
            // reported error (only when the transform failed anyway — A12).
            if !v.is_empty() {
                // `printed` is the walk-time `eprint!` below: a
                // terminating message skips it, so only that one joins the log.
                self.doc_failures.borrow_mut().note_message(v, !terminate);
            }
            if !terminate {
                // :521-524 — the content as its OWN handler call, then `"\n"` as
                // a second one when the message is non-empty and does not already
                // end with one. Without a sink the bytes are what the two
                // eprint!/eprintln! wrote before.
                emit_message(v);
            }
        }
        if terminate {
            // :527 — ctxt->state = XSLT_STATE_STOPPED: the run halts and the
            // result is dropped (transform.c:6173 → xsltproc's `no result for
            // %s`, exit 10).
            //
            // The stop is a STATE, not a logged transform error, so it must not take a place in the
            // oracle's error log: the LAST thing logged is the message content (:522), and that is
            // what the oracle reports. Probed S1 (`terminate="yes">FATAL` → `REPORTED: FATAL`, log
            // `[0] FATAL`) and S8 (the `documents/message` shape → `A fatal message`).
            //
            // The content IS printed here when terminating:
            // [`DocFailures::note_message`] logged it above and
            // [`emit_log_entry`] wrote it at this very instruction, which is where
            // libxslt's handler prints it (xsltutils.c:522-524). The old shape deferred it to
            // sxsltproc's end-of-run print; that was
            // byte-equivalent only because the walk stops at this instruction
            // boundary (transform.c:2994-3002), and it put the content AFTER
            // everything the run logged before it (probe5
            // `reject-then-msg-template`). An EMPTY content carries `Stopped("")`:
            // libxslt logs NOTHING (templates.c:223-224 returns NULL when there
            // are no children → :519 skipped), so nothing is printed but
            // `no result for <input>` — the oracle's bare `Error applying
            // stylesheet` (xslt.pxi:594) is a Python-wrapper artifact, not
            // xsltproc's shape.
            self.doc_failures.borrow_mut().note_stopped();
            return Err(Error::Stopped(content.unwrap_or_default()));
        }
        Ok(())
    }
}

impl<'a> TransformContext<'a> {
    /// `xsltValueOf` (transform.c:4521): evaluate the compiled `@select` with
    /// the context node = `context_node` (the sequence constructor's context —
    /// `xsltPreCompEval` passes `ctxt->node`, :4548), cast the result to a
    /// string (`xmlXPathCastToString`, :4554 — a node-set yields its first node
    /// in document order; the evaluator's sort already ordered it), and copy the
    /// text when non-empty (:4562-4564 — `xsltCopyTextString(ctxt, ctxt->insert,
    /// value, comp->noescape)`). An evaluation failure stops the transform
    /// (:4566-4569 — libxslt: STOPPED, here an immediate [`Err`]). The
    /// no-escape flag marks the text node; the serializer writes it raw.
    pub(super) fn value_of(&self, context_node: NodeId, inst: NodeId) -> Result<(), Error> {
        let comp = self
            .value_of_map
            .get(&inst)
            .ok_or_else(|| Error::Runtime("xsl:value-of : compilation failed".into()))?;
        let vars = CtxtVars {
            ctx: self,
            base: self.vars_base.get(),
        };
        let registry = FragmentRegistry {
            frags: &self.fragments,
        };
        let view = TreeSet::new(self.input, &registry);
        // libxslt keeps ONE persistent XPath context per transform
        // (transform.c:636, `xsltNewTransformContext`) whose function table is
        // registered once (`XSLT_REGISTER_FUNCTION_LOOKUP`) and only reached
        // at a FUNCTION op — our [`CtxtFns`] is that table's equivalent, so
        // the engine-start classification ([`CompiledValueOf::needs_funcs`])
        // decides: a select with no function call passes `None` and nothing
        // is built per call.
        let fns: Option<CtxtFns> = if comp.needs_funcs {
            Some(CtxtFns::of_instruction(self))
        } else {
            None
        };
        let funcs: Option<&dyn FnResolver> = match fns.as_ref() {
            Some(f) => Some(f),
            None => None,
        };
        let ctx = Context {
            node: context_node,
            proximity_position: self.proximity_position.get(),
            context_size: self.context_size.get(),
        };
        // The ns-scope install: libxslt assigns `comp->nsList` per eval
        // (transform.c:368 — the list the precompute walk stored on the item,
        // preproc.c:2343-2355) and the registered functions read it (key()'s
        // reference prefix, format-number's). A select with NO prefixed name
        // and NO function call cannot reach any of those readers —
        // `prefixes.lookup` is only reached from prefixed names
        // (axes.rs:59, functions.rs:264, eval.rs:1330) — so the install is
        // skipped entirely: no slot swap, no memo, and the evaluator gets an
        // empty resolver.
        //
        // transform.c:4566-4568 — the select's XPath evaluation returned NULL:
        // log libxslt's own text and raise the state. xsltTransformError
        // prints the `runtime error:` context line FIRST (xsltutils.c:780 →
        // xsltPrintErrorContext, built from the instruction node: file/line/
        // name), THEN the message (:782); both ride in the one logged entry,
        // so the STOPPED text carries the line. It keeps its
        // trailing \n: the CLI's Stopped arm adds one only when missing.
        let value = if comp.needs_funcs || comp.needs_prefix {
            self.with_scope(Arc::clone(&comp.ns), || {
                let ns = self.site_ns();
                let eval = Evaluator {
                    tree: &view,
                    prefixes: &ns,
                    vars: Some(&vars),
                    funcs,
                    log: Some(self),
                };
                eval.eval_with_depth(&comp.select, comp.depth, &ctx)
            })
        } else {
            let ns = SiteNs {
                scope: None,
                sink: Some(self),
            };
            let eval = Evaluator {
                tree: &view,
                prefixes: &ns,
                vars: Some(&vars),
                funcs,
                log: Some(self),
            };
            eval.eval_with_depth(&comp.select, comp.depth, &ctx)
        }
        .map_err(|_| {
            // transform.c:4566-4568 passes `inst`, the `xsl:value-of` element; the sequence
            // constructor pins `ctxt->inst` to it (:2761), so [`Self::inst_error_context`] builds
            // the SAME line the C's handler prints.
            let prefix = self.inst_error_context();
            self.stop_site("XPath evaluation returned no result.\n", prefix)
        })?;
        // xmlXPathCastToString (:4554 — XPATH_XSLT_TREE takes the node-set
        // path, :5749). A node-set takes its first node's string-value
        // (document order — eval already sorted it); empty → "".
        // The string-value resolves through the TreeSet (the bridge
        // (c)): an RTF variable reads its fragment document.
        let text = match value {
            Value::Nodes(nodes) | Value::Rtf(nodes) => match nodes.first() {
                Some(&n) => view.string_value(n),
                None => String::new(),
            },
            other => other.as_string(&|_| String::new()),
        };
        if !text.is_empty() {
            let insert = self.insert.get();
            // transform.c:4563 — comp->noescape marks the text node;
            // the cdata branch comes FIRST (:909-928): marked text into a
            // cdata-section element still becomes CDATA.
            self.push_result_text(insert, &text, comp.noescape, false);
        }
        Ok(())
    }

    /// `xsltElement` (transform.c:4059-4255) — the `xsl:element` instruction. Creates an element
    /// whose name (and namespace) may be an attribute value template, attaches it at the insert
    /// point, binds its namespace in the result tree and runs its children. `context_node` is the
    /// sequence constructor's context — the C passes `ctxt->node` unchanged (:4249). The three
    /// name/namespace arms (:4096-4101, :4165-4170, :4186-4199) are LOG-ONLY raisers: the pair
    /// raises the STATE only (xsltutils.c:770-772), `CHECK_STOPPED` tests STOPPED, so the walk goes
    /// ON and a later `<xt:document>` STILL WRITES ITS FILE — an immediate [`Err`] unwind wrote
    /// NOTHING where the judge wrote out.xml. The `error:` label only restores the insert point,
    /// which a failed transform never serialises.
    pub(super) fn element(&self, context_node: NodeId, inst: NodeId) -> Result<(), Error> {
        let comp = self
            .elements
            .get(&inst)
            .ok_or_else(|| Error::Runtime("xsl:element : compilation failed".into()))?;
        // :4079 — the compile-time xml-prefix skip: the instruction is inert.
        if !comp.has_name {
            return Ok(());
        }
        let old_insert = self.insert.get();
        // :4087-4114 — the name. A dynamic name is read at RUNTIME with
        // XSLT_NAMESPACE (the compile-time read is name-only).
        let (name, mut prefix) = match &comp.name {
            None => {
                let Some(prop) = self.eval_attr_template(inst, "name", Some(XSLT_NS))? else {
                    self.note_fn_log("xsl:element: The attribute 'name' is missing.");
                    return Ok(());
                };
                if !validate_qname(&prop) {
                    // :4096-4101 — the C LOGS AND FALLS THROUGH: its own comment says "we fall
                    // through to catch any further errors, if possible", so the name is STILL split
                    // and processed and a SECOND pair can follow — R3 (name "zz:") shows the judge
                    // printing the invalid-QName pair AND THEN :4186-4199's unbound-prefix pair.
                    // The pair only raises the STATE, so the walk goes ON and a later
                    // `<xt:document>` STILL WRITES ITS FILE; our `Err` unwind wrote NOTHING (probe7
                    // R3).
                    self.note_fn_log(&format!(
                        "xsl:element: The effective name '{prop}' is not a valid QName."
                    ));
                }
                split_qname(&prop)
            }
            Some(s) => split_qname(s),
        };
        // :4119-4134 — create the element (unbound; the prefix comes from the
        // binding at serialisation) and attach it at the insert point.
        let insert = self.insert.get();
        let copy = self.output.borrow_mut().new_element(insert, &name);
        // :4140-4200 — the namespace URI (nsName).
        let mut ns_name: Option<String> = None;
        if comp.has_ns {
            match &comp.ns {
                // :4141-4146 — static: an empty value leaves nsName NULL.
                Some(s) if !s.is_empty() => ns_name = Some(s.clone()),
                Some(_) => {}
                // :4147-4163 — dynamic: empty/absent → nsName NULL.
                None => {
                    let tmp = self.eval_attr_template(inst, "namespace", Some(XSLT_NS))?;
                    if let Some(t) = tmp {
                        if !t.is_empty() {
                            ns_name = Some(t);
                        }
                    }
                }
            }
            if let Some(n) = &ns_name {
                if n == XMLNS_FORBIDDEN {
                    // :4165-4170 — forbidden. The C's message says "xsl:attribute" (a libxslt
                    // copy-paste bug) — kept for fidelity. LOG AND RETURN: `goto error` lands on
                    // transform.c:4252-4253, a plain `return` that restores the insert point, and
                    // the pair only raises the STATE — so the walk goes ON and a later
                    // `<xt:document>` STILL WRITES ITS FILE (the judge answers rc 9 +
                    // files=['out.xml'], our `Err` unwind wrote NOTHING).
                    let element = if fixed() { "element" } else { "attribute" };
                    self.note_fn_log(&format!(
                        "xsl:{element}: Namespace {XMLNS_FORBIDDEN} forbidden."
                    ));
                    self.insert.set(old_insert);
                    return Ok(());
                }
                // :4171-4175 — the xml/xmlns prefix rules.
                if n == XML_NS {
                    prefix = Some("xml".to_string());
                } else if prefix.as_deref() == Some("xml") {
                    prefix = None;
                }
            }
        } else {
            // :4176-4200 — no @namespace: search the stylesheet scope (the
            // "xml" prefix special case, tree.c:6139 — exact, case-sensitive).
            match search_stylesheet_ns(&self.style.doc, inst, prefix.as_deref()) {
                Some(href) => ns_name = Some(href),
                None => {
                    // :4186-4199 — unbound prefix: the C LOGS (only when the prefix is non-NULL)
                    // and FALLS THROUGH with nsName STILL NULL, so the element is created
                    // binding-less (the class — the attributes.c:947 twin). The pair only raises
                    // the STATE, so the walk goes ON and a later `<xt:document>` STILL WRITES ITS
                    // FILE, and the element's own children STILL RUN (the judge answers rc 9 +
                    // files=['out.xml'], our `Err` wrote NOTHING). A STATIC prefix never reaches
                    // this arm: preproc.c catches it at LOAD (probe5 E3 answers rc 5), so only a
                    // DYNAMIC name does. The trailing PERIOD is part of the C's format string
                    // (:4196) and our raise had dropped it.
                    if prefix.is_some() {
                        self.note_fn_log(&format!(
                            "xsl:element: The QName '{}:{}' has no namespace binding in scope in \
                             the stylesheet; this is an error, since the namespace was not \
                             specified by the instruction itself.",
                            prefix.clone().unwrap_or_default(),
                            name
                        ));
                    }
                }
            }
        }
        // :4204-4224 — find/create the binding in the result tree. The C
        // dispatches through xsltGetSpecialNamespace, whose UNDECLARE path fires
        // when the prefix is NULL and the href is NULL or empty (namespaces.c:344)
        // — reached here either via the else branch (nsName NULL) or via an
        // empty-href search result (nsName "").
        let needs_undeclare = match &ns_name {
            None => true,
            Some(h) => h.is_empty() && prefix.is_none(),
        };
        if needs_undeclare {
            self.undeclare_default_ns(copy);
        } else if let Some(href) = ns_name {
            let pfx = if prefix.as_deref() == Some("xmlns") {
                "ns_1" // :4205-4211 — never bind the "xmlns" prefix.
            } else {
                prefix.as_deref().unwrap_or("")
            };
            let ns_node = self.acquire_result_ns(pfx, &href, copy)?;
            self.output.borrow_mut().set_namespace(copy, Some(ns_node));
        }
        self.insert.set(copy);
        // :4228-4244 — use-attribute-sets: the static comp->use when present,
        // else a runtime AVT read (name-only, ns=NULL). Applied
        // AFTER the element copy exists (insert = copy) and BEFORE the
        // children — xsltAttribute adds to ctxt->insert and rejects an
        // element that already has children.
        if comp.has_use {
            match &comp.use_attr {
                Some(u) => self.apply_attribute_set(context_node, inst, Some(u))?,
                None => {
                    if let Some(u) = self.eval_attr_template(inst, "use-attribute-sets", None)? {
                        self.apply_attribute_set(context_node, inst, Some(&u))?;
                    }
                }
            }
        }
        // :4248-4250 — the sequence constructor, for the current node.
        let children = self.style.doc.children(inst).to_vec();
        if !children.is_empty() {
            self.apply_sequence_constructor(self.node.get(), &children, None)?;
        }
        // :4252-4253 — the insert point is restored on the success path (the
        // C's `error:` label is reached by fall-through too).
        self.insert.set(old_insert);
        Ok(())
    }

    /// `xsltEvalTemplateString` (templates.c:209) — run an instruction's
    /// sequence constructor and return its string-value. When the instruction
    /// has NO children (`inst->children == NULL`, :223 — blank text is already
    /// stripped by preprocessing) the C returns NULL early; that NULL is
    /// OBSERVABLY distinct from the empty string a non-empty constructor that
    /// yields no text produces (a NULL-content comment serialises to nothing,
    /// `Some("")` to `<!---->`). The C runs the constructor into a throwaway
    /// "fake" element in the OUTPUT document; here a fragment container plays
    /// that role — observably equivalent (the throwaway tree is discarded
    /// either way) and the fragment is reclaimed, so no memory leaks. The
    /// context-node invariant holds on entry (`self.node == context_node`), so
    /// `self.node` is NOT touched (the nested constructor saves/restores it).
    pub(super) fn eval_template_string(
        &self,
        context_node: NodeId,
        children: &[NodeId],
    ) -> Result<Option<String>, Error> {
        if children.is_empty() {
            return Ok(None);
        }
        let doc_id = self.acquire_fragment_doc();
        let frag_root = NodeRef::new(doc_id, 0);
        let idx = (doc_id - 1) as usize;
        // The fragment becomes the output document while the constructor runs
        // (the same scoped swap as [`Self::eval_rtf`]): nodes added under
        // `frag_root` land in the fragment, whose DocId matches.
        {
            let mut frags = self.fragments.borrow_mut();
            let mut out = self.output.borrow_mut();
            std::mem::swap(&mut *out, &mut frags[idx]);
        }
        let old_insert = self.insert.get();
        self.insert.set(frag_root);
        let res = self.apply_sequence_constructor(context_node, children, None);
        self.insert.set(old_insert);
        // The fragment holds the throwaway tree while it occupies the `output`
        // slot; read its string-value BEFORE swapping the documents back.
        self.output.borrow_mut().finish_mirror();
        let value = self.output.borrow().string_value(frag_root);
        {
            let mut frags = self.fragments.borrow_mut();
            let mut out = self.output.borrow_mut();
            std::mem::swap(&mut *out, &mut frags[idx]);
        }
        // The throwaway tree is discarded (the C frees the fake node).
        self.reclaim_fragment(doc_id);
        res?;
        Ok(Some(value))
    }

    /// `xsltComment` (transform.c:4267). The content is a sequence constructor,
    /// NOT an AVT (probed: `<xsl:comment>{$v}</xsl:comment>` emits the literal
    /// `<!--{$v}-->`). [`Self::eval_template_string`] returns NULL when the
    /// instruction has no children → a NULL-content comment → the serializer
    /// writes NOTHING (xmlsave.c:1722 `if (cur->content != NULL)`), unlike
    /// `Some("")` which yields `<!---->`. The byte-level checks mirror
    /// `value[len-1] == '-'` and `xmlStrstr(value, "--")` exactly (a
    /// multi-byte last char is never '-', like the C).
    ///
    /// The "--" arm (:4280-4283) is the LOG-ONLY class and **FALLS THROUGH**: :4282's own comment
    /// says "fall through to try to catch further errors", so the C logs and then STILL builds the
    /// comment node at :4295-4296. `xsltTransformError` raises the STATE OK→ERROR only
    /// (xsltutils.c:770-772) and `CHECK_STOPPED` tests STOPPED, so the walk goes ON and a later
    /// `<xt:document>` still writes its file. C1/C2 measured judge rc 9 + `files=['out.xml']` while
    /// our `Err` unwind wrote NOTHING (the wrong-output class) and dropped the `runtime error: …
    /// line N element comment` context line, which [`Self::note_fn_log`] supplies for free. An
    /// immediate `Err` here is exactly the trap.
    pub(super) fn comment(&self, context_node: NodeId, inst: NodeId) -> Result<(), Error> {
        let children = self.style.doc.children(inst).to_vec();
        let value = self.eval_template_string(context_node, &children)?;
        if let Some(v) = &value {
            // :4276-4284 — len = xmlStrlen(value) (0 for NULL/empty); the check
            // runs only when len > 0.
            if !v.is_empty() {
                let ends_dash = v.as_bytes().last() == Some(&b'-');
                if ends_dash || v.contains("--") {
                    self.note_fn_log("xsl:comment : '--' or ending '-' not allowed in comment");
                }
            }
        }
        let insert = self.insert.get();
        self.output
            .borrow_mut()
            .push_comment_opt(insert, value.as_deref());
        Ok(())
    }

    /// `xsltProcessingInstruction` (transform.c:4311). INERT when the
    /// instruction had no `@name` at compile time (`comp->has_name == 0`, :4326
    /// — probed: nothing emitted, empty stdout). A dynamic name (`comp->name ==
    /// NULL`) is read at RUNTIME with ns=NULL (`xsltEvalAttrValueTemplate`,
    /// :4329 — the element-asymmetry REVERSED: xsl:element reads with
    /// XSLT_NAMESPACE). A NULL result → "name is missing" error. The content is
    /// a sequence constructor; '?>' within it is an error (:4343). NO NCName/
    /// PITarget validation (the C's TODO, :4339 — probed: an empty dynamic name
    /// yields `<? ?>`). The `ctxt->insert == NULL` guard (:4324) never fires
    /// here — our insert point is always a valid node.
    pub(super) fn processing_instruction(
        &self,
        context_node: NodeId,
        inst: NodeId,
    ) -> Result<(), Error> {
        let comp = self.pis.get(&inst).ok_or_else(|| {
            Error::Runtime("xsl:processing-instruction : compilation failed".into())
        })?;
        // :4326 — no @name at compile time → inert.
        if !comp.has_name {
            return Ok(());
        }
        // :4328-4338 — the name (static, or a runtime AVT with ns=NULL).
        let name = match &comp.name {
            Some(s) => s.clone(),
            None => match self.eval_attr_template(inst, "name", None)? {
                Some(name) => name,
                None => {
                    self.note_fn_log("xsl:processing-instruction : name is missing");
                    return Ok(());
                }
            },
        };
        let children = self.style.doc.children(inst).to_vec();
        let value = self.eval_template_string(context_node, &children)?;
        // :4343 — '?>' within the content is an error (xmlStrstr(NULL,...) is
        // safe, so a NULL value never trips it).
        if let Some(v) = &value {
            if v.contains("?>") {
                self.note_fn_log("xsl:processing-instruction: '?>' not allowed within PI content");
                return Ok(());
            }
        }
        let insert = self.insert.get();
        self.output
            .borrow_mut()
            .push_pi(insert, &name, value.as_deref());
        Ok(())
    }

    /// `xsltAttribute` (attributes.c:748). Adds an attribute to the
    /// current insert point.
    ///
    /// Guards (:766-833): an instruction with no compiled data is an internal
    /// error; `ctxt->insert` must be an ELEMENT (:809-811 — a non-element is
    /// SILENTLY ignored); an element that already has CHILDREN is an
    /// xsltTransformError that LOGS AND RETURNS (:823-833 — the class, see
    /// the arm itself). The name is then processed
    /// (:845-883) and the namespace semantics resolved (:891-954); a matching
    /// binding is acquired in the result tree (:981-1011) and the value is built
    /// by one of three paths (:1016-1099).
    ///
    /// Unlike [`Self::element`], the undeclare branch CANNOT fire: the prefix
    /// handed to `xsltGetSpecialNamespace` is never NULL (it is "ns_1" when the
    /// name's prefix is NULL or "xmlns"), so namespaces.c:344 is unreachable —
    /// `nsName == NULL` simply leaves `ns` NULL (probe 20/34: the attribute is
    /// created binding-less, and a default namespace in scope does NOT apply to
    /// it). The C's ID registration (:1079-1081) is unreachable too: `xmlIsID`
    /// needs a DTD attribute declaration and the result document has none.
    pub(super) fn attribute(&self, context_node: NodeId, inst: NodeId) -> Result<(), Error> {
        let comp = self
            .attributes
            .get(&inst)
            .ok_or_else(|| Error::Runtime("xsl:attribute : compilation failed".into()))?;
        // :774-775 — unreachable: a missing @name rejects the LOAD
        // (preproc.c:1021-1026), so has_name is always true here.
        if !comp.has_name {
            return Ok(());
        }
        let target = self.insert.get();
        // :810-811 — a non-element insert is silently ignored.
        if self.output.borrow().get(target).kind != NodeKind::Element {
            return Ok(());
        }
        // :823-833 — attributes must be added BEFORE any child node. The arm LOGS AND RETURNS:
        // `xsltTransformError` raises the STATE only (xsltutils.c:770-772), `CHECK_STOPPED` tests
        // STOPPED (xsltInternals.h:1811), so the walk goes ON and a later `<xt:document>` STILL
        // WRITES ITS FILE. Probed 2/3/5/6: the judge answers rc 9 + `files=['out.xml']`, an Err
        // unwind wrote NOTHING. The old comment's "an immediate Err is observationally exact" was
        // the trap — ONE failing element cannot show unwind-vs-continue.
        if !self.output.borrow().children(target).is_empty() {
            // The element itself, also in an attribute set, where `ctxt->inst` is another one.
            self.note_fn_log_at(
                inst,
                "xsl:attribute: Cannot add attributes to an element if children have been \
                 already added to the element.",
            );
            return Ok(());
        }
        // :845-883 — the name. A DYNAMIC name is read at RUNTIME with
        // XSLT_NAMESPACE (the compile-time read is name-only — probes A/B).
        let (name, mut prefix) = match &comp.name {
            None => {
                let Some(prop) = self.eval_attr_template(inst, "name", Some(XSLT_NS))? else {
                    self.note_fn_log_at(inst, "xsl:attribute: The attribute 'name' is missing.");
                    return Ok(());
                };
                if !validate_qname(&prop) {
                    // :854-859 — the C LOGS AND FALLS THROUGH: its own comment says "we fall
                    // through to catch any further errors, if possible", so the name is STILL split
                    // and processed and a SECOND pair can follow. 26 (name "a:") shows the judge
                    // printing the invalid-QName pair AND THEN :947's unbound-prefix pair. Raising
                    // unwound the walk, so the later `<xt:document>` wrote NOTHING while the judge
                    // wrote out.xml (probe4 9/10/11/13/26) — the wrong-output class, not a
                    // different exit code.
                    self.note_fn_log_at(
                        inst,
                        &format!(
                            "xsl:attribute: The effective name '{prop}' is not a valid QName."
                        ),
                    );
                }
                if prop == "xmlns" {
                    // :864-869 — reject a name of "xmlns": LOG AND RETURN. `goto error` lands on
                    // attributes.c:1101-1102, a plain `return`, and the pair only raises the STATE
                    // — so the walk goes ON and a later `<xt:document>` STILL WRITES ITS FILE.
                    // Probed 8: the judge answers rc 9 + `files=['out.xml']`, an Err unwind wrote
                    // NOTHING.
                    self.note_fn_log_at(
                        inst,
                        "xsl:attribute: The effective name 'xmlns' is not allowed.",
                    );
                    return Ok(());
                }
                split_qname(&prop)
            }
            // :881 — the STATIC name is split at RUNTIME too (the refactored
            // comp->nsPrefix path is dead: XSLT_REFACTORED is off).
            Some(s) => split_qname(s),
        };
        // :891-954 — the namespace URI (nsName).
        let mut ns_name: Option<String> = None;
        if comp.has_ns {
            match &comp.ns {
                // :899-900 — static: an empty value leaves nsName NULL.
                Some(s) if !s.is_empty() => ns_name = Some(s.clone()),
                Some(_) => {}
                // :907-919 — dynamic: empty/absent → nsName NULL (bug #302020).
                None => {
                    if let Some(t) = self.eval_attr_template(inst, "namespace", Some(XSLT_NS))? {
                        if !t.is_empty() {
                            ns_name = Some(t);
                        }
                    }
                }
            }
            if let Some(n) = &ns_name {
                if n == XMLNS_FORBIDDEN {
                    // :922-927 — forbidden. LOG AND RETURN (the class — the xsl:element twin of the
                    // arm above): `goto error` lands on attributes.c:1101-1102, a plain `return`,
                    // and the pair only raises the STATE — so the walk goes ON and a later
                    // `<xt:document>` STILL WRITES ITS FILE (the judge answers rc 9 +
                    // files=['out.xml'], our `Err` unwind wrote NOTHING).
                    self.note_fn_log_at(
                        inst,
                        &format!("xsl:attribute: Namespace {XMLNS_FORBIDDEN} forbidden."),
                    );
                    return Ok(());
                }
                // :928-932 — the xml/xmlns prefix rules.
                if n == XML_NS {
                    prefix = Some("xml".to_string());
                } else if prefix.as_deref() == Some("xml") {
                    prefix = None;
                }
            }
        } else if prefix.is_some() {
            // :933-954 — no @namespace: search the stylesheet scope for the PREFIX (the default
            // namespace is never consulted for a prefixed name). Found → nsName; unbound →
            // xsltTransformError and the C FALLS THROUGH with nsName STILL NULL, so the attribute
            // is created binding-less: the pair only raises the STATE, so the walk goes ON and a
            // later `<xt:document>` STILL WRITES ITS FILE. 21 measured it (judge rc 9 +
            // `files=['out.xml']`, our `Err` wrote NOTHING) — and a STATIC prefix never gets here:
            // preproc.c catches it at LOAD (probe4 14/15 answer rc 5 "compilation error … The
            // prefixed QName"), so only a DYNAMIC name reaches this arm. The trailing PERIOD is
            // part of the C's format string (:951) and was missing.
            match search_stylesheet_ns(&self.style.doc, inst, prefix.as_deref()) {
                Some(href) => ns_name = Some(href),
                None => {
                    self.note_fn_log_at(
                        inst,
                        &format!(
                            "xsl:attribute: The QName '{}:{}' has no namespace binding in scope in \
                         the stylesheet; this is an error, since the namespace was not \
                         specified by the instruction itself.",
                            prefix.clone().unwrap_or_default(),
                            name
                        ),
                    );
                }
            }
        }
        // :981-1011 — find/create the binding in the result tree.
        let ns = match &ns_name {
            Some(href) => {
                // :994-1003 — a NULL or "xmlns" prefix becomes "ns_1".
                let pfx = match prefix.as_deref() {
                    None | Some("xmlns") => "ns_1",
                    Some(p) => p,
                };
                Some(self.acquire_result_ns(pfx, href, target)?)
            }
            None => None,
        };
        // :1016-1099 — the value, by one of three paths.
        let children = self.style.doc.children(inst).to_vec();
        // :1022-1024 — exactly ONE child of type TEXT (with NOCDATA there are
        // never CDATA-section nodes). Its content is copied verbatim, marker
        // included (:1048-1073).
        let single_text = match children.as_slice() {
            [c] if self.style.doc.get(*c).kind == NodeKind::Text => Some(*c),
            _ => None,
        };
        // The complex path runs the sequence constructor, which swaps the output
        // document — so it must finish BEFORE any tree mutation.
        let (value, noenc) = match single_text {
            Some(c) => {
                let src = self.style.doc.get(c);
                (src.value.clone().unwrap_or_default(), src.noenc)
            }
            None => (
                self.eval_template_string(context_node, &children)?
                    .unwrap_or_default(),
                false,
            ),
        };
        // :1021/:1031/:1088 — all three paths go through `xmlSetNsProp`, which
        // DEDUPS by (local name, ns URI): the LAST copy wins and carries its
        // binding (probes 12/13/14 — different URIs keep both attributes).
        let mut out = self.output.borrow_mut();
        let attr = out.set_ns_attribute(target, &name, &value, ns);
        if noenc {
            // :1054-1055/:1072-1073 — the disable-output-escaping marker is
            // copied from the instruction's text child. INERT for attribute
            // serialization (`xmlAttrSerializeContent` never checks it — probe
            // 18: `&` is escaped); libxslt copies it anyway.
            out.nodes[attr.node as usize].noenc = true;
        }
        // The single-text-child path reuses the instruction's dict pointer
        // (attributes.c:1037-1048 — "a safe scenario where we don't need to
        // lookup the dict", NO dict-owns check); the computed path strdups.
        out.nodes[attr.node as usize].interned = single_text.is_some();
        Ok(())
    }
}
