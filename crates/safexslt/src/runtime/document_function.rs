//! `document()`: resolving, loading and caching documents, fragments, and the lines printed when a load fails (documents.c, functions.c).

use super::*;

/// `xsltDocumentFunction` (functions.c:201-360) — `document(string, node-set?)`.
///
/// ARITY: `nargs < 1 || nargs > 2` raises `xsltTransformError` ("document() :
/// invalid number of args %d") ON TOP OF `XPATH_INVALID_ARITY`
/// (functions.c:209-215), so the transform FAILS — the same marker as
/// [`CurrentFn`]'s arity. A second argument that is not a node-set raises
/// "document() : invalid arg expecting a nodeset" the same way (:223-229).
///
/// A NODE-SET FIRST ARGUMENT is iterated (functions.c:234-271): for every node
/// the function recurses with that node's string value AND the node itself as
/// the second argument, merging the per-node results. So `document(@name)`
/// resolves each `@name` against its OWN base URI, never against the
/// instruction's.
///
/// An `XPATH_XSLT_TREE` (our [`Value::Rtf`]) is not an `XPATH_NODESET`, so
/// a fragment first argument takes the STRING branch (libxml2 xpath.c:4440-4441
/// casts it to its string value) while the second argument must be a plain
/// node-set.
///
/// A SECOND argument always supplies the base — and with a NODE-SET first
/// argument it supplies it for EVERY node, because functions.c:253-255 feeds the
/// recursion a copy of obj2 when `nargs == 2` (`xalan/reluri/reluri10`).
/// With ONE argument and a node-set first it feeds the node itself (:258-260), so
/// each node carries its own base instead.
///
/// A ONE-argument call resolves against the STYLESHEET INSTRUCTION's base (functions.c:327-328 —
/// `xmlNodeGetBase(tctxt->inst->doc, tctxt->inst)`): [`TransformContext::one_arg_base`] walks the
/// `xml:base` chain of the node whose expression is running, so an `xml:base` on the stylesheet
/// root, on the template, or on any element between them reaches it.
///
/// Divergences, each filed as its own task:
/// * the instruction's DOCUMENT: the C passes `tctxt->inst->doc`, so an
///   instruction from an IMPORT falls back to the import's own URL — we use the
///   principal's.
/// * a load that fails falls back to a COPY of the stylesheet document when the
///   URI is the stylesheet's own URL (functions.c:120-144); we re-parse the file
///   instead, and for any OTHER uri we return an empty node-set.
/// * a URI that `xmlParseURI` REJECTS does not stop the C's evaluation — it pushes
///   an empty node-set and carries on (functions.c:297-302 sets no `ctxt->error`).
///   It records it in [`TransformContext::doc_failures`] instead of returning
///   `Err` and weighs it against every other logged event by ORDER; what
///   is still open is the GENERAL rule — libxslt logs EVERY transform error and the
///   run continues to the END, we stop at the first (probe2 H1-H4).
///   A FAILED LOAD is not in this list, because libxslt logs nothing there (functions.c:144 `goto
///   out_fragment`).
/// * a `#fragment` IS evaluated ([`crate::xpointer`]): the
///   `xpointer()`/`xpath1()` scheme runs the body as a full XPath expression
///   against the loaded document, and a bare name (`#p1` → `id('p1')`), a child
///   sequence (`#/1/2`, `#d1/1`), the `element()` scheme and the `xmlns()`
///   scheme (it registers a prefix for the LATER parts of the
///   fragment) select through [`Self::eval_xpointer`].
///
/// [`Self::eval_xpointer`]: TransformContext::eval_xpointer
pub(super) struct DocumentFn<'b, 'a> {
    pub(super) ctx: &'b TransformContext<'a>,
}

/// A [`PrefixResolver`] over a BORROWED prefix → URI map — the registrations
/// the XPointer context has collected so far. libxml2 mutates ONE
/// `nsHash` (`xmlXPathRegisterNs`, xpointer-2.11.9.c:1075) that later parts of
/// the cascade consult; [`PrefixResolver::lookup`] returns `Option<&str>`, so a
/// `RefCell` cannot back it (the `Ref` would drop before the returned
/// reference is used) and the xpath crate's trait stays as it is. Instead
/// [`XptrHost::eval_body`] rebuilds the `Evaluator` per body over this map —
/// no registration ever happens INSIDE a body, so the two shapes are
/// equivalent.
pub(super) struct XptrNs<'a>(pub(super) &'a BTreeMap<String, String>);

impl PrefixResolver for XptrNs<'_> {
    fn lookup(&self, prefix: &str) -> Option<&str> {
        self.0.get(prefix).map(String::as_str)
    }
}

/// A [`PrefixResolver`] over the CALL SITE's in-scope namespaces ONLY —
/// [`TransformContext::site_ns`].
///
/// libxslt puts the in-scope list of the instruction on the XPath context for
/// the duration of the expression (`comp->nsList`, transform.c:375; the AVT
/// twin templates.c:81), and libxml2's `xmlXPathNsLookup` (xpath.c:4005-4029)
/// answers from that array and then from the context's `nsHash`. **The `nsHash`
/// is ALWAYS NULL in libxslt 1.1.45**: `xsltNewTransformContext` copies
/// `style->nsHash` (transform.c:673), but `xsltGatherNamespaces` — the only
/// writer (xslt.c:3692) — runs at the TOP of `xsltParseStylesheetUser`
/// (:6616), BEFORE `style->doc = doc` (:6664), so `xmlDocGetRootElement(NULL)`
/// returns NULL and the collection loop never runs. The in-scope list is
/// therefore the ONLY prefix source.
///
/// The gathered table is NOT a fallback: probe p2b declares `my` on the
/// PRINCIPAL's root only and uses it inside an IMPORT — the oracle FAILS
/// ("Failed to evaluate the 'select' expression"), because the import's
/// instruction sees only its own declarations. p6 declares `my` on a SIBLING
/// `<xsl:template>` in the same document — the oracle FAILS there too. Both
/// shapes are locked by `tests/cases/p2b-principal-decl-in-import/` and
/// `tests/cases/p6-sibling-decl/`.
///
/// The scope is CLONED out of the `RefCell` at construction — `NsScope` is an
/// `Rc`, so the clone is a refcount bump — and the resolver then owns the array
/// the returned `&str` points into. A `RefCell` cannot back the trait directly:
/// the guard would drop before the caller uses the reference (the same reason
/// [`XptrNs`] exists). That is only sound where the resolver is built INSIDE the
/// [`TransformContext::with_ns_scope`] closure ; a site that builds it outside would freeze the
/// OUTER scope.
/// `sink` is the transform this resolver belongs to, so the
/// evaluator's unbound-reference line (libxml2's own `xmlGenericError` at
/// xpath.c:13119-13123 / :13172-13176) reaches the run's log. `None` is the
/// library / test shape: no transform, nowhere to log.
pub(super) struct SiteNs<'a> {
    pub(super) scope: Option<NsScope>,
    pub(super) sink: Option<&'a TransformContext<'a>>,
}

impl PrefixResolver for SiteNs<'_> {
    fn lookup(&self, prefix: &str) -> Option<&str> {
        // xmlGetNsList order: the innermost declaration comes first, so the
        // FIRST match wins (the same rule as [`Self::call_site_prefix_uri`]).
        self.scope
            .as_ref()
            .and_then(|scope| scope.iter().find(|(p, _)| p == prefix))
            .map(|(_, uri)| uri.as_str())
    }

    fn unbound_reference(&self, kind: &str, name: &str, prefix: &str) {
        if let Some(ctx) = self.sink {
            ctx.note_unbound_reference(kind, name, prefix);
        }
    }

    fn unbound_node_test(&self) {
        if let Some(ctx) = self.sink {
            ctx.note_unbound_node_test();
        }
    }
}

/// The [`Host`] for one loaded `document()` tree: the XPath
/// evaluator answers an `xpointer()` body and the tree answers the bare-name
/// (ID), document-node and child-sequence forms. The `xmlns()` scheme grows [`Self::ns`], the
/// XPointer context's prefix table.
///
/// libxml2's XPointer context is SINGLE-document (`xmlXPathNewContext(doc)`,
/// functions.c:154), so every answer here comes from this one tree — no
/// [`TreeSet`] dispatch, and no variables or functions beyond the core ones.
pub(super) struct XptrHost<'a> {
    pub(super) tree: &'a dyn Tree,
    /// `xmlXPathRoot` (xpath.c:8436): the DOCUMENT node a ChildSeq starts from.
    pub(super) root: NodeRef,
    /// The XPointer context node: the document node, proximity 1, size 1
    /// (xpointer-2.11.9.c:1017-1019).
    pub(super) ctx: Context,
    /// The context's prefix table — `xmlns()` registrations
    /// (xpointer-2.11.9.c:1075). EMPTY at the start of every fragment (a fresh
    /// context per `document()` call) and a re-registration OVERWRITES
    /// (`xmlHashUpdateEntry`).
    pub(super) ns: BTreeMap<String, String>,
}

impl<'a> Host for XptrHost<'a> {
    fn eval_body(&mut self, body: &str, sink: &mut Vec<XptrRaise>) -> Body {
        // A FRESH evaluator per body over the registrations collected so far —
        // see [`XptrNs`]. `xml` needs no entry: the evaluator special-cases it
        // before consulting the resolver, like `xmlXPathNsLookup` does.
        let resolver = XptrNs(&self.ns);
        let eval = Evaluator::new(self.tree, &resolver);
        match parser::parse_located(body) {
            Ok(parsed) => match eval.eval(&parsed, &self.ctx) {
                Ok(Value::Nodes(nodes)) => Body::Nodes(nodes),
                Ok(_) => Body::Other,
                // The EVAL half. `xmlXPathEvalExpr`
                // (xpath-2.11.9.c:12002-12049) raises through `xmlXPathErr`
                // (:704-756) for every failure inside `xmlXPathCompOpEval`, and
                // [`crate::xpointer::eval_raise`] renders exactly those lines.
                // This arm and the COMPILE arm below are EXCLUSIVE — one body
                // either parses or it does not — so no line is ever doubled.
                Err(le) => {
                    sink.extend(eval_raise(&le, body));
                    Body::Error
                }
            },
            // xpointer.c:322 — the xpointer/xpath1 part compiles
            // through xmlXPathEvalExpr with `ctxt->base` = the body buffer, so a
            // parse failure raises libxml2's block (probe x01 — the f2-2 task's
            // "block does NOT apply there" claim is DISPROVEN; the stream gate in
            // [`crate::xpointer::eval_part`] already rejected this body, so the
            // hand parser is what ran). The fragment resolves EMPTY.
            //
            // The block goes into the SINK, not out of an immediate `emit_eval_xpath_error`: the
            // cascade's other raises wait for the caller's [`print_raises`], so printing this one
            // here put it BEFORE an earlier part's line (`foo(bar)xpointer(1+)` answered the block
            // first and `parser error : unsupported scheme 'foo'` second, the reverse of the judge
            // — f01-f06). [`compile_raise`] renders the lines.
            Err(le) => {
                sink.push(compile_raise(&le, body));
                Body::Error
            }
        }
    }

    /// `xmlXPathRegisterNs` (xpointer-2.11.9.c:1075) — overwrite on re-use,
    /// exactly like libxml2's `xmlHashUpdateEntry`. The C ignores the return
    /// value, and it cannot fail here: the prefix is a non-empty NCName and the
    /// URI is never NULL (it points into the body's NUL-terminated buffer).
    fn register_ns(&mut self, prefix: &str, uri: &str) {
        self.ns.insert(prefix.to_string(), uri.to_string());
    }

    /// `xmlXPathIdFunction` (:1198-1203) — the document's ID table.
    fn id(&mut self, name: &str) -> Option<NodeRef> {
        self.tree.id_element(name)
    }

    fn root(&mut self) -> NodeRef {
        self.root
    }

    /// `xmlXPtrGetNthChild` (xpointer-2.11.9.c:894-916): only an ELEMENT or a
    /// DOCUMENT child counts (:905-907); our child lists already exclude
    /// attributes and namespace declarations. The C's `XML_NAMESPACE_DECL`
    /// early return (:897-898) is unreachable for the same reason.
    fn nth_child(&mut self, node: NodeRef, no: i32) -> Option<NodeRef> {
        let tree = self.tree;
        let kids = tree.children(node);
        get_nth_child(&kids, no, |n| {
            matches!(tree.kind(n), Kind::Element | Kind::Root)
        })
    }
}

/// [`XptrHost`] over ANY loaded [`Document`], for the XInclude
/// fragment road: `xmlXIncludeLoadDoc` builds a FRESH XPath context over the
/// resource (`xmlXPtrNewContext(doc, NULL, NULL)`, xinclude-2.11.9.c:1440) and
/// evaluates the `xpointer` attribute (or the legacy `href#id` shorthand) with
/// `xmlXPtrEval` (:1443) — the same shape [`TransformContext::eval_xpointer`]
/// uses for a `document()` fragment, over a different tree. The prefix table
/// starts EMPTY (a fresh context per include).
///
/// The cascade's RAISES come back too: this context's `error` handler is NULL as well
/// (`xmlXPtrNewContext` never sets one), so libxml2 prints them through `xmlGenericError` on the
/// way out (error.c:649-651). The caller ([`crate::xinclude::Ctxt::select`]) writes them with
/// [`crate::xpointer::print_raises`] BEFORE the "XPointer evaluation failed" line, which is the
/// order the judge has.
///
/// The third element, `xptr_null`, is whether the C's `xmlXPtrEval` answers NULL
/// (xinclude-2.11.9.c:1444-1450 records the message) or a VALID EMPTY node-set (:1467-1472 records
/// NOTHING). [`crate::xinclude::Ctxt::select`] needs it: a recorded error fails the pass even when a
/// `<xi:fallback>` rescues the include (:2385), so `bare-fb` answers rc 6 on our old side and rc 0
/// on the judge.
pub(crate) fn xptr_over(tree: &Document, frag: &str) -> (Vec<NodeRef>, Vec<XptrRaise>, bool) {
    let root = tree.root();
    let mut host = XptrHost {
        tree,
        root,
        ctx: Context::top(root),
        ns: BTreeMap::new(),
    };
    eval_fragment_reported(frag, &mut host)
}

impl<'b, 'a> DocumentFn<'b, 'a> {
    /// One call: reject a URI `xmlParseURI` cannot parse, strip the fragment,
    /// resolve the remainder against `base`, load, then select through the
    /// fragment.
    pub(super) fn one(&self, uri: &str, base: Option<&str>) -> Result<Vec<NodeRef>, EvalError> {
        // functions.c:296-302: `xmlParseURI(url)` runs on the RAW string
        // (before the fragment is stripped and before any base is computed), and a
        // NULL return is a TRANSFORM error: `document() : failed to parse URI
        // '<uri>'`.
        //
        // The C pushes an EMPTY node-set and CARRIES ON: it sets no
        // `ctxt->error`, so the XPath walk does not stop (functions.c:300-301).
        // `xsltTransformError` has only set `ctxt->state = XSLT_STATE_ERROR`
        // (xsltutils.c:770-772), which nulls the result at the END of the run. So
        // the failure is RECORDED here (last wins) and raised by
        // [`apply_stylesheet`] — G5 names the LAST of two parse failures.
        //
        // A REJECTION is now the ONLY recorded `document()` failure.
        // weighed it behind a failed LOAD's uri (probe G1/G2/G4/G8 reported
        // `Cannot resolve URI <load>`); that uri came from the Python wrapper's resolver, not
        // from libxslt, so with the load record gone a rejection stands on its own.
        //
        // The charset is libxml2 2.11.9's (the oracle's version,
        // third_party/uri-2.11.9.c): a reference must be consumed WHOLE by
        // `xmlParse3986URI` or `xmlParse3986RelativeRef`, so every byte outside
        // `pchar / "/" / "?"` (and `[` / `]` inside the FRAGMENT only,
        // uri.c:259-261) rejects it — a space, `"`, `<`, `>`, `|`, `^`, `` ` ``,
        // `{`, `}`, `\`, `[` in a PATH, a non-ASCII byte, a bad `%XX`, and a
        // SECOND `#`. [`uri_reference_is_valid`] is that grammar.
        //
        // Probed: 19 of 43 candidates are PARSE-FAIL on the oracle while we accepted them (and
        // loaded or reported a missing file).
        if !crate::parse::parser::uri_reference_is_valid(uri) {
            // functions.c:300-301 — `valuePush(ctxt, xmlXPathNewNodeSet(NULL))`
            // then `goto error`: an EMPTY node-set, and the walk continues.
            //
            // functions.c:296-299 raises the rejection through
            // `xsltTransformError(tctxt, NULL, NULL, …)`: `node` is NULL, so the
            // handler prints `xsltPrintErrorContext`'s line from `ctxt->inst`
            // (xsltutils.c:700-701) BEFORE the message. [`Self::inst_error_context`]
            // builds that pair from the CURRENT instruction, so the judge's
            // `runtime error: file … line … element …` + `document() : failed to
            // parse URI '…'` travel together (probe5 `reject-alone`, probe4
            // `attr-one-bad`).
            let prefix = self.ctx.inst_error_context();
            self.ctx.doc_failures.borrow_mut().note_parse(uri, prefix);
            return Ok(Vec::new());
        }
        let (rel, fragment) = crate::parse::parser::split_uri_fragment(uri);
        // functions.c:309: only a URI that had a fragment is written out again (`urn:a%3Ab`).
        let rel = match &fragment {
            Some(_) => crate::parse::parser::save_reference(&rel).unwrap_or(rel),
            None => rel,
        };
        // The parser has decoded the fragment (uri.c:281).
        //
        // This is what makes a `|` union reachable from document(): a literal `|` is IS_UNWISE and
        // xmlParseURI rejects the whole URI, but `%7C` IS a pchar (ISA_PCT_ENCODED, uri.c:173-175)
        // and arrives at the XPointer body as `|`.
        let fragment = fragment.map(|f| crate::parse::parser::uri_unescape(&f));
        let Some(full) = crate::parse::parser::build_uri(&rel, base) else {
            // Nothing to resolve against. It selects the stylesheet if that has no address either (functions.c:339-343).
            return Ok(match self.ctx.style.doc.url {
                Some(_) => Vec::new(),
                None => self
                    .ctx
                    .own_stylesheet("#")
                    .into_iter()
                    .map(|id| NodeRef::new(id, 0))
                    .collect(),
            });
        };
        // functions.c:118 — `xsltLoadDocument` runs BEFORE the fragment is
        // evaluated, so the fragment is never reached when the load fails.
        //
        // A load that fails does NOT fail the transform and records
        // NOTHING. `xsltDocumentFunctionLoadDocument` takes `goto out_fragment`
        // (functions.c:140-144) and pushes an EMPTY node-set without any
        // `xsltTransformError`, so `ctxt->state` stays OK and the run continues to
        // a written result. libxml2's I/O warning is the only trace
        // ([`TransformContext::load_document`]); proof:
        // `third_party/libxslt/tests/documents/missing-cache.out` = `<out/>` and
        // `test_bad.out`, whose `not($file)` branch RUNS.
        // recorded the uri and made it win over everything — that was the Python wrapper's
        // resolver exception (`xslt.pxi:585-589 _raise_if_stored`), never
        // libxslt's.
        let loaded = self.ctx.load_document(&full);
        match loaded.or_else(|| self.ctx.own_stylesheet(&full)) {
            Some(id) => {
                // functions.c:149-151 — no fragment means the node-set holds the
                // DOCUMENT node of the loaded tree. A fragment is an XPointer
                // expression evaluated against that tree; every failure
                // inside it is an EMPTY node-set, never a transform error
                // ([`Self::eval_xpointer`]).
                match fragment {
                    None => Ok(vec![NodeRef::new(id, 0)]),
                    Some(frag) => Ok(self.ctx.eval_xpointer(id, &frag)),
                }
            }
            None => Ok(Vec::new()),
        }
    }
}

impl<'b, 'a> XsltFunction for DocumentFn<'b, 'a> {
    fn call(&self, tree: &dyn Tree, _state: &FnState, args: &[Value]) -> Result<Value, EvalError> {
        if args.is_empty() || args.len() > 2 {
            // functions.c:209-215 — xsltTransformError on top of the arity error.
            return Err(self.ctx.fn_error(&format!(
                "document() : invalid number of args {}",
                args.len()
            )));
        }
        // functions.c:223-232 — obj2, the base node-set, must be one.
        let base_ns: Option<&[NodeRef]> = match args.get(1) {
            Some(Value::Nodes(ns)) => Some(ns),
            Some(_) => {
                return Err(self
                    .ctx
                    .fn_error("document() : invalid arg expecting a nodeset"));
            }
            None => None,
        };
        // functions.c:234-271 — a node-set first argument iterates. WHAT the loop pushes as the
        // recursion's SECOND argument decides the base: with ONE argument it pushes the node itself
        // (:258-260), so every node resolves against its OWN base; with TWO it pushes a COPY of
        // obj2 (:253-255), so EVERY node resolves against arg 2's base — the base is
        // loop-invariant. `xalan/reluri/reluri10` is the two-argument node-set shape (probed: with
        // s2/s3/s6 pinning the one-argument and string-first paths as unchanged).
        if let Value::Nodes(nodes) = &args[0] {
            let two_args = args.len() == 2;
            let obj2_base: Option<String> = if two_args {
                // functions.c:315-334 — obj2's first REAL node; an empty
                // node-set falls through to the stylesheet instruction's base.
                match base_ns {
                    Some(ns) => self.base_of(tree, ns),
                    None => self.ctx.one_arg_base(),
                }
            } else {
                None
            };
            let mut out: Vec<NodeRef> = Vec::new();
            for &n in nodes {
                let uri = tree.string_value(n);
                let base = if two_args {
                    obj2_base.clone()
                } else {
                    self.base_of(tree, &[n])
                };
                out.extend(self.one(&uri, base.as_deref())?);
            }
            return Ok(Value::Nodes(out));
        }
        let uri = args[0].as_string(&|n: NodeRef| tree.string_value(n));
        // functions.c:315-334 — the second argument's first real node gives the
        // base; with no second argument the STYLESHEET instruction's base does
        // (`xmlNodeGetBase(tctxt->inst->doc, tctxt->inst)`).
        let base = match base_ns {
            Some(ns) => self.base_of(tree, ns),
            None => self.ctx.one_arg_base(),
        };
        Ok(Value::Nodes(self.one(&uri, base.as_deref())?))
    }
}

impl DocumentFn<'_, '_> {
    /// The base URI of the first node. A namespace is no real node to libxslt, which takes the base of the instruction
    /// then, as it does without a node (functions.c:315-334).
    fn base_of(&self, tree: &dyn Tree, nodes: &[NodeRef]) -> Option<String> {
        let real = nodes.first().filter(|&&n| tree.kind(n) != Kind::Namespace);
        if real.is_none() {
            return self.ctx.one_arg_base();
        }
        base_target(tree, Some(nodes)).and_then(|t| self.ctx.node_base_of(t))
    }
}

/// functions.c:315-325 — the node a base URI is computed from: the second
/// argument's first node, with an attribute or a processing instruction
/// resolving through its PARENT (an attribute has no base of its own). `None`
/// for an empty node-set — the C then falls through to `tctxt->inst`.
pub(super) fn base_target(tree: &dyn Tree, ns: Option<&[NodeRef]>) -> Option<NodeRef> {
    let t = ns?.first().copied()?;
    if matches!(tree.kind(t), Kind::Attribute | Kind::Pi) {
        tree.parent(t)
    } else {
        Some(t)
    }
}

/// The fragment registry over the transform context's fragment documents: fragment DocIds are
/// sequential from 1, so `frags[doc - 1]`
/// is the tree. An unregistered id is a caller bug → panic (TreeRegistry's
/// contract).
///
/// The storage is a `RefCell` and access is CLOSURE-BASED:
/// the shared borrow lives only for the duration of `f`, so a fragment pushed
/// while a [`TreeSet`] view is live is immediately resolvable through it — the
/// on-demand RTF path needs exactly that. Every [`Tree`] method
/// returns an owned value, so nothing outlives the borrow.
pub(super) struct FragmentRegistry<'a> {
    pub(super) frags: &'a RefCell<Vec<Document>>,
}

impl TreeRegistry for FragmentRegistry<'_> {
    fn with_tree<V>(&self, doc: DocId, f: impl FnOnce(&dyn Tree) -> V) -> V {
        let frags = self.frags.borrow();
        match doc.checked_sub(1).and_then(|i| frags.get(i as usize)) {
            Some(frag) => f(frag),
            None => panic!("unregistered fragment DocId {doc} (caller bug)"),
        }
    }
}

/// 14o — what a `document()` failure RECORDS instead of raising where it
/// happens. libxslt never stops at a rejected URI: it pushes an EMPTY node-set and
/// `goto error` WITHOUT setting `ctxt->error` (functions.c:297-302), so the XPath
/// walk continues; the only lasting effect is `ctxt->state = XSLT_STATE_ERROR`
/// through `xsltTransformError` (xsltutils.c:770-772), which nulls the result at the
/// END of the run. Which uri the transform reports is therefore decided HERE, not at
/// the failure site.
///
/// A FAILED LOAD is NOT recorded at all. `xsltDocumentFunctionLoadDocument`
/// takes `goto out_fragment` when `xsltLoadDocument` returns NULL (functions.c:
/// 140-144) and pushes an EMPTY node-set WITHOUT any `xsltTransformError`, so no
/// state is set, nothing is logged and the run SUCCEEDS — the only output is
/// libxml2's I/O warning on stderr (parserInternals.c:228-258).
/// recorded it and made it win over everything, which was the PYTHON WRAPPER's
/// behaviour (it stores the resolver's exception and raises it after the
/// transform), never libxslt's. Proof: `third_party/libxslt/tests/documents/
/// missing-cache.out` (`<out/>`, exit 0) and `test_bad.out` (`not($file)` is TRUE).
///
/// The slot is an `Rc` because it must OUTLIVE the [`TransformContext`] that fills
/// it: [`apply_stylesheet`] creates it and hands it to
/// [`TransformContext::build`], so a failure recorded while the globals are
/// evaluated inside `new` still reaches the caller even when `new` itself returns
/// `Err` and drops the context. The oracle's equivalent lives on the
/// resolver context, which outlives the transform.
pub(super) type FailedDocSlot = Rc<RefCell<DocFailures>>;

/// The stderr a FAILED load leaves, in the order the C writes it.
///
/// PURE (no `eprintln`) so the unit tests lock the rows, the shape
/// [`emit_eval_xpath_error`] uses. [`io_warning`] prints them.
///
/// WHY THE TEXT IS NOT THE ENOENT ONE. `missing-cache.err` / `test_bad.err` hold `I/O warning :
/// failed to load "<uri>": No such file or directory`, which is libxml2 >= 2.12's `xmlCtxtErrIO`
/// (third_party/libxml2/parserInternals.c:220-258). The JUDGE is libxml2 2.11.9, where that
/// function DOES NOT EXIST: `xmlFileOpen_real` (release-src/libxml2-2.11.9/xmlIO.c:800-841) answers
/// NULL through `xmlCheckFilename` (:834-836) WITHOUT raising anything, so a missing LOCAL file
/// leaves no libxml2 line at all. The only row left is xsltproc's OWN loader fallback
/// (release-src/libxslt-1.1.45/xsltproc/xsltproc.c:189-197), which calls the context's `warning`
/// handler — `xmlParserWarning` (error.c:752-771), the default SAX2 handler's (globals.c:429) — and
/// that prints `warning: ` + the message. Probed: documents/missing-cache and documents/test_bad
/// print `warning: failed to load external entity "<uri>"` on the judge (ten rows and two rows),
/// and `grep -a "I/O warning" third_party/capi/bin/libxml2.dll` finds NOTHING, so the judge can
/// never emit the landed text.
///
/// WARNING-only all the same: it does not touch `ctxt->state`, does not null the
/// result and does not stop the walk, so the transform succeeds with exit 0.
pub(crate) fn loader_warning(uri: &str) -> String {
    // The loader gets the canonical name of a file that does not exist (xmlIO.c:4003-4008).
    let uri = crate::parse::parser::canonic_path(uri);
    format!("warning: failed to load external entity \"{uri}\"")
}

/// The `error : ` row libxml2's HTTP input callback raises for an
/// `http://` URI, BEFORE the loader's warning. `None` for every other shape.
///
/// The callback table (xmlIO.c:2225-2253) is tried in REVERSE, so `http://`
/// reaches `xmlIOHTTPMatch` (xmlIO.c:1756-1760 — a CASE-INSENSITIVE "http://"
/// prefix) before the file one, and `xmlIOHTTPOpen` → `xmlNanoHTTPOpenRedir`
/// (nanohttp.c:1183-1440) raises:
///
/// * `strcmp(ctxt->protocol, "http")` is CASE-SENSITIVE (:1415), so a scheme
///   that is not exactly lowercase `http` raises `XML_HTTP_URL_SYNTAX` (:1416);
/// * a URI with no hostname raises `XML_HTTP_UNKNOWN_HOST` (:1422).
///
/// Both codes sit outside the `XML_IO_*` range, so `__xmlIOErr`'s
/// `idx = code - XML_IO_UNKNOWN` (xmlIO.c:397) runs past `IOerr[]` and the
/// guard `if (idx >= ...) idx = 0` (:398) lands on `IOerr[0]` = "Unknown IO
/// error" (xmlIO.c:123). The domain is `XML_FROM_HTTP`, which error.c's domain
/// switch (:321-392) has NO case for, so the row carries the level prefix only:
/// `error : Unknown IO error`.
///
/// A hostname that IS there resolves and connects, and every failure raises
/// `__xmlIOErr(XML_FROM_HTTP, 0, ...)` (nanohttp.c:1113 DNS, :951 connect) — code 0 makes
/// `__xmlIOErr` map the CRT's `errno` (xmlIO.c:236-396), which the Winsock calls never set. The
/// errno in force is the one the URI's own `xmlCheckFilename` stat left (`xmlNoNetExists`,
/// xmlIO.c:3813-3835, reached from `xmlLoadExternalEntity` at :4003), i.e. ENOENT, so the row is
/// `error : No such file or directory`. PROBED, not guessed: show that text for
/// `http://example.invalid/x.xml` (DNS fails) AND for `http://127.0.0.1:9/x.xml` (connect refused)
/// — two different failures, one row — while `http://` and `hTTp://example.invalid/x.xml` both give
/// `Unknown IO error`.
///
/// THIS ROW IS AN ARTEFACT, NOT A CONTRACT: it is the stale errno of a machine
/// with no network. A host that resolves and answers would make the judge FETCH
/// the document instead (we never do — D5), so the row is only right where the
/// judge is right for the same reason.
pub(super) fn http_io_error(uri: &str) -> Option<&'static str> {
    match uri.get(..7) {
        Some(head) if head.eq_ignore_ascii_case("http://") => {}
        _ => return None,
    }
    if !uri.starts_with("http://") {
        return Some("Unknown IO error");
    }
    let rest = uri.get(7..).unwrap_or("");
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    if host.is_empty() {
        return Some("Unknown IO error");
    }
    Some("No such file or directory")
}

/// The loader's NONET refusal test: a CASE-INSENSITIVE `ftp://` or
/// `http://` prefix (`xmlStrncasecmp` with 6 and 7 bytes, xmlIO.c:4051-4052).
///
/// A name shorter than the prefix never matches (`xmlStrncasecmp` stops at the NUL), and a
/// near-prefix is not the prefix — `https://` does NOT match, so it keeps the plain loader warning.
/// The URI is printed AS GIVEN, in its own case: the judge answers `Attempt to load network entity
/// FTP://…` and `HtTp://…` (probe1.py `nonet-FTP` / `nonet-HtTp`).
pub(super) fn matches_net_prefix(uri: &str) -> bool {
    let b = uri.as_bytes();
    (b.len() >= 6 && b[..6].eq_ignore_ascii_case(b"ftp://"))
        || (b.len() >= 7 && b[..7].eq_ignore_ascii_case(b"http://"))
}

/// The rows a failed load leaves on a road whose loader NEVER sees the NONET bit:
/// the HTTP row when the URI is an `http://` one, then the loader's warning.
///
/// `xsl:import` / `xsl:include` (and the embedded PI, the XInclude block) hand the loader
/// `XSLT_PARSE_OPTIONS` (documents.c:400 → [`xsltDocDefaultLoaderFunc`] → `xmlCtxtUseOptions` on a
/// FRESH context, documents.c:84), which carries NO NONET bit — the CLI's `--nonet` lives in the
/// `options` GLOBAL and only reaches `xmlCreateURLParserCtxt` (the positionals) and
/// `xsltSetCtxtParseOptions` (the `document()` road). So the refusal row is NEVER answered here:
/// under `--nonet` these roads keep the PLAIN http row (probed `C-import-nonet[http]` /
/// `D-include-nonet[http]` answer `error : No such file or directory` + the warning, not the
/// refusal). This is [`load_failure_lines`] minus its NONET arm.
pub fn load_failure_lines_no_nonet(uri: &str) -> Vec<String> {
    if crate::parse::parser::resource_reader().is_some() {
        return Vec::new();
    }
    let mut rows = open_failure_rows(uri, false);
    let tried = crate::parse::parser::tried_name(uri);
    if !cfg!(windows) && crate::parse::parser::directories_opened(&tried) > 0 {
        // Here only reading it fails, so the parser reports that and the loader is content.
        rows.push("I/O error : Is a directory".to_string());
        rows.push(format!(
            "{tried}:1: parser error : Growing input buffer\n\n^"
        ));
        return rows;
    }
    rows.push(loader_warning(uri));
    rows
}

/// The rows [`io_warning`] writes for `uri`, in order: under NONET the refusal
/// row when the URI carries a matched scheme, otherwise the HTTP row when the
/// URI is an `http://` one, then the loader's warning.
///
/// Under NONET the refusal REPLACES the HTTP row, because
/// `xmlNoNetExternalEntityLoader` (xmlIO.c:4050-4057) answers NULL BEFORE
/// `xmlDefaultExternalEntityLoader` ever runs, so the HTTP callback never fires:
/// `I/O error : Attempt to load network entity <uri>` + the loader's warning,
/// and nothing else (probe1.py `nonet-http` / `nonet-ftp`). A scheme that does
/// NOT match the 6/7-byte prefixes falls through to the default loader, whose
/// failure leaves no libxml2 row of its own — `https://`, `file://`, `zzz://`
/// and a local path keep the single warning (probe1.py `nonet-https` /
/// `nonet-file` / `nonet-zzz` / `nonet-local`).
///
/// These rows are NOT `document()`-only. Every load xsltproc makes goes through the SAME
/// process-wide `xsltprocExternalEntityLoader` (xsltproc.c:552-553), so the two POSITIONALS leave
/// them too: the stylesheet at :818 (`xmlReadFile` → `xmlCreateURLParserCtxt` →
/// `xmlLoadExternalEntity`, parser.c:13694) and the input at :874 (`xsltReadFile` → `xmlReadFile`,
/// :328-330). PROBED roads A and B: the judge writes the rows BEFORE its own `cannot parse %s`
/// (:837-839) / `unable to parse %s` (:875-877), with the SAME `--nonet` shape as `document()` on
/// BOTH (the `options` global carries the bit into `xmlCreateURLParserCtxt`), and the STDIN road
/// leaves NOTHING — `xmlReadFd` (parser.c:14933-14960) builds the input from the descriptor and
/// never calls the loader. The CLI walks these rows and appends its own closing line. The roads
/// that do NOT see the bit (`xsl:import`, `xsl:include`, the embedded PI, the XInclude block —
/// `XSLT_PARSE_OPTIONS` carries no NONET, documents.c:400) are.
pub fn load_failure_lines(uri: &str) -> Vec<String> {
    if crate::parse::parser::resource_reader().is_some() {
        return Vec::new();
    }
    let tried = crate::parse::parser::tried_name(uri);
    if crate::nonet::nonet() && matches_net_prefix(&tried) {
        return vec![
            format!("I/O error : Attempt to load network entity {tried}"),
            loader_warning(uri),
        ];
    }
    load_failure_lines_no_nonet(uri)
}

/// The rows of a load that only `--path` saved: those of the network, not the loader's warning
/// (xsltproc.c:189-197 is behind the retry).
fn first_try_rows(uri: &str) -> Vec<String> {
    let mut rows = load_failure_lines(uri);
    rows.pop();
    rows
}

/// What libxml2 itself says about a file that it could not open for `uri`, in front of the loader's
/// warning.
pub(crate) fn open_failure_rows(uri: &str, nonet: bool) -> Vec<String> {
    let tried = crate::parse::parser::tried_name(uri);
    if nonet && matches_net_prefix(&tried) {
        return vec![format!(
            "I/O error : Attempt to load network entity {tried}"
        )];
    }
    if let Some(msg) = http_io_error(&tried) {
        return vec![format!("error : {msg}")];
    }
    if cfg!(windows) {
        // Opening a directory fails, for the name as it is and again without its %XX
        // (xmlIO.c:844 and `xmlFileOpen`).
        let tries = crate::parse::parser::directories_opened(&tried);
        return vec!["I/O error : Permission denied".to_string(); tries];
    }
    Vec::new()
}

/// Print a failed load's stderr rows (the [`io_warning`] precedent).
///
/// Under NONET a matched scheme answers the refusal row instead of
/// the HTTP row ([`load_failure_lines`]); the bit is installed by the CLI and
/// carried into the deep-stack worker by [`crate::run_on_deep_stack`].
pub(super) fn io_warning(uri: &str) {
    for row in load_failure_lines(uri) {
        crate::stderr::line(format_args!("{row}"));
    }
}

/// libxml2's SOURCE-LINE + CARET window around a position, the
/// port of `xmlParserPrintFileContextInternal` (release-src/libxml2-
/// 2.11.9/error.c:174-236). Returns `(content, caret)` — the two lines the C
/// prints with `"%s\n"` each.
///
/// `input` is the whole document's chars and `pos` the char offset of
/// `input->cur` (just past the DOCTYPE's `>`). The algorithm:
///
/// * skip backwards over any line ends (:188-190);
/// * search backwards for the line start, at most 80 BYTES (:191-197), and step off a line
///   end or off the middle of a character (:198-204);
/// * copy whole characters to the line end, at most 80 bytes (:207-221);
/// * the caret line replaces the bytes before the position with spaces, KEEPING tabs
///   (:228-232), so after a character of several bytes the caret stands further right.
pub(crate) fn parser_warning_context(input: &[char], pos: usize) -> (String, String) {
    parser_context(input, pos, None, false)
}

/// [`parser_warning_context`] for a text that comes from ISO-8859-1 bytes from `latin1` on. The row
/// ends at the first of them that isn't UTF-8 (error.c:211-219). `mark`: a byte order mark stands
/// before it.
pub(crate) fn parser_context(
    input: &[char],
    pos: usize,
    latin1: Option<usize>,
    mark: bool,
) -> (String, String) {
    // Only a window is needed: nothing below looks further than the line ends before the
    // position and 80 bytes to each side.
    let pos = pos.min(input.len());
    let is_end = |c: &char| matches!(c, '\n' | '\r');
    let ends = input[..pos].iter().rev().take_while(|c| is_end(c)).count();
    let from = pos.saturating_sub(ends + 82);
    let bytes_of = |range: std::ops::Range<usize>| {
        let mut bytes = Vec::new();
        for at in range {
            match u8::try_from(input[at]) {
                Ok(byte) if latin1.is_some_and(|start| at >= start) => bytes.push(byte),
                _ => bytes.extend_from_slice(input[at].encode_utf8(&mut [0; 4]).as_bytes()),
            }
        }
        bytes
    };
    let mut bytes = bytes_of(from..pos);
    if mark && from == 0 {
        bytes.splice(0..0, *b"\xEF\xBB\xBF");
    }
    let here = bytes.len();
    bytes.extend(bytes_of(pos..input.len().min(pos + 82)));
    let at = |i: usize| bytes.get(i).copied().unwrap_or(0);
    let line_end = |b: u8| b == b'\n' || b == b'\r';
    let mut cur = here;
    while cur > 0 && line_end(at(cur)) {
        cur -= 1;
    }
    let mut n = 0usize;
    while n < 80 && cur > 0 && !line_end(at(cur)) {
        cur -= 1;
        n += 1;
    }
    if n > 0 && line_end(at(cur)) {
        cur += 1;
    } else {
        while cur < here && at(cur) & 0xC0 == 0x80 {
            cur += 1;
        }
    }
    // Only the search above can leave `cur` past the position: on a line end of its own.
    let col = here.saturating_sub(cur);
    let mut content = String::new();
    let rest = &bytes[cur.min(bytes.len())..];
    let text = match std::str::from_utf8(rest) {
        Ok(text) => text,
        Err(e) => std::str::from_utf8(&rest[..e.valid_up_to()]).unwrap_or_default(),
    };
    for c in text.chars() {
        if matches!(c, '\0' | '\n' | '\r') || content.len() + c.len_utf8() > 80 {
            break;
        }
        content.push(c);
    }
    let blank = |b: u8| if b == b'\t' { '\t' } else { ' ' };
    let mut caret: String = content.bytes().take(col.min(79)).map(blank).collect();
    caret.push('^');
    (content, caret)
}

/// libxml2's `parser error :` block for a document that is NOT well-formed, the THREE rows the C
/// writes when the parser fatals:
///
/// 1. `xmlParserPrintFileInfo` (`{uri}:{line}: `, or `Entity: line {line}: ` when
///    the document has no filename — error.c:338-349, the same prefix
///    [`dtd_warning_lines`] uses) + `parser error : ` + the message;
/// 2. the SOURCE LINE — the 80-char window around `input->cur`
///    ([`parser_warning_context`]);
/// 3. the caret line.
///
/// `line` is `input->line`: libxml2 starts every input at 1 and bumps it on each
/// LF it consumes (parser.c:2295), so at offset `pos` it is `1 +` the newlines in
/// `input[..pos]` — probed: B11 (`\n\n\n`, fatal at EOF) answers line 4, B7 (two
/// LFs before the fatal offset) answers line 3.
///
/// `msg` is libxml2's OWN text, verbatim (`Document is empty`,
/// `Start tag expected, '<' not found`, `Extra content at the end of the
/// document`, `Premature end of data in tag %s line %d`, …) — NOT our parser's
/// internal code, which is what [`crate::Error::Xml`] carries.
/// `head` is the DOMAIN word error.c:322-330 writes between the prefix and the
/// level: `parser` for [`Parser::fail`]'s sites, `namespace` for the
/// `xmlNsErr` road. Both go through `__xmlRaiseError`, so
/// the `{uri}:{line}: ` prefix, the window and the caret are IDENTICAL and only
/// the word changes — `style.xsl:2: namespace error : colons are forbidden …`.
pub(crate) fn parser_error_rows(
    d: &crate::parse::parser::ParseDiag,
    place: crate::parse::parser::DiagPlace,
) -> Vec<String> {
    // error.c:276-285: only an error of the parser itself says that the text has no name.
    let prefix = match place.file {
        Some(file) => format!("{file}:{}: ", place.line),
        None if d.head.starts_with("parser") => format!("Entity: line {}: ", place.line),
        None => String::new(),
    };
    let mut rows = vec![format!("{prefix}{} : {}", d.head, d.msg)];
    if d.blank_after_msg {
        // libxml2's `xmlFatalErr(ctxt, code, info)` road prints the message and then a BLANK row
        // before the source line. Probed A7/W8 and the DTD pair in `probe2.py` (dtd2/dtd3): FOUR
        // rows, not three.
        rows.push(String::new());
    }
    rows.extend(place.context);
    rows
}

/// The rows a failed EXTERNAL-DTD-subset load (road G) leaves, in order.
///
/// `xmlSAX2ExternalSubset` (SAX2.c:365-436) calls `resolveEntity`, which runs
/// xsltproc's process-wide loader (xsltproc.c:127-198); on failure it calls the
/// context's `warning` handler = `xmlParserWarning` (error.c:751-783), which
/// prints THREE things:
///
/// 1. the loader rows that precede the warning — the NONET refusal when the bit is set and the URI
///    matches a net scheme, else the plain `error :` row for an `http://` URI, else NOTHING (a
///    missing local file leaves no libxml2 row; [`load_failure_lines`]'s shape, but the bit comes
///    from `opts.nonet`, not the process-wide flag, because the import/include and XInclude roads
///    carry `XSLT_PARSE_OPTIONS` with no NONET );
/// 2. `xmlParserPrintFileInfo` (`{uri}:{line}: `, or `Entity: line {line}: ` when
///    the document has no filename) + `warning: failed to load external entity
///    "<uri>"`;
/// 3. `xmlParserPrintFileContext` — the source line + caret around the `>`
///    ([`parser_warning_context`]).
///
/// WARNING-only: it does not null the result, so the transform succeeds (exit 0).
/// The `--novalid` road never loads the subset (loadsubset = 0, parser.c:14664-
/// 14671) and prints NOTHING on both sides (probed
/// `style-dtd-novalid`).
pub(crate) fn dtd_warning_lines(
    place: crate::parse::parser::DiagPlace,
    uri: &str,
    nonet: bool,
) -> Vec<String> {
    if crate::parse::parser::resource_reader().is_some() {
        return Vec::new();
    }
    let mut rows = open_failure_rows(uri, nonet);
    let line = place.line;
    let prefix = match place.file {
        Some(u) => format!("{u}:{line}: "),
        None => format!("Entity: line {line}: "),
    };
    rows.push(format!(
        "{prefix}warning: failed to load external entity \"{uri}\""
    ));
    rows.extend(place.context);
    rows
}

/// The file road of a `document()` load, `xsltDocDefaultLoaderFunc` (documents.c:60-108):
/// open and parse `uri`. A failure prints its rows and answers `None`.
pub fn load_default_document(
    uri: &str,
    opts: crate::parse::ParseOptions,
    nonet: bool,
) -> Option<Document> {
    // Every call opens and parses again, and a broken URI answers its rows per call: the
    // release 1.1.45 keeps no list of failed loads, unlike later sources.
    //
    // The rows below keep the URI that was asked for, as xsltproc's own loader prints it
    // (xsltproc.c:189-197), and the document gets the name of the file (SAX2.c:1007-1009), which the
    // docList walk compares (documents.c:315-321).
    let Some(crate::parse::parser::Opened {
        name,
        bytes,
        by_path,
    }) = crate::parse::parser::open_resource(Some(uri), None, nonet)
    else {
        // libxml2 itself says nothing about a file that cannot be opened
        // (xmlIO.c:834-836): the rows are the program's, plus those for a network URI.
        io_warning(uri);
        return None;
    };
    // `--path` is only tried after the program's loader failed, which had its rows then.
    if by_path {
        for row in first_try_rows(uri) {
            crate::stderr::line(format_args!("{row}"));
        }
    }
    // documents.c:101-124: a document that is not well-formed answers NULL. Its
    // `parser error :` block belongs to the parse, so it is printed here, ahead of
    // anything the caller raises.
    match crate::parse::parser::parse_at(&bytes, Some(&name), opts) {
        Ok(doc) => Some(doc),
        Err(Error::XmlBlock(_code, block)) => {
            crate::pipeline::report(&block);
            None
        }
        Err(_) => None,
    }
}

impl<'a> TransformContext<'a> {
    /// `xsltLoadDocument` (documents.c:338-401) — resolve `uri` to a [`DocId`],
    /// reading and parsing the resource the FIRST time and reusing the cached
    /// document on every later call with the same URI. `None` when the resource
    /// cannot be read or is not a local file (D5 — no network), or when it does not
    /// parse.
    ///
    /// An UNREADABLE resource leaves xsltproc's LOADER row on stderr ([`io_warning`]) and nothing
    /// else, and the caller pushes an EMPTY node-set (functions.c:140-144). The row is printed PER
    /// CALL, not once per uri: 1.1.45's `xsltDocDefaultLoaderFunc` (documents.c:66-105) has no
    /// failed-load cache — that is a later libxslt — and the judge prints ten rows for the ten
    /// `document()` calls of documents/missing-cache.
    ///
    /// The security check (documents.c:349-362) runs FIRST — under a HOST block the hook answers
    /// it; xsltproc's own block carries no READ
    /// slot, so the CLI road's answer is always "allowed", as before. XInclude
    /// (documents.c:329-341 in 1.1.45) DOES run here when `ctxt->xinclude` is
    /// set, and `xmlXPathOrderDocElems` (:397) only reorders
    /// libxml2's internal element list — our arena is already in document order.
    ///
    /// The new document goes into [`Self::fragments`] under a FRESH sequential
    /// [`DocId`] so [`FragmentRegistry`] resolves its nodes and [`TreeSet`]
    /// dispatches to them. It deliberately does NOT go through
    /// [`Self::acquire_fragment_doc`]: a loaded document is never released, so
    /// its id never rides a `StackElem` and [`Self::reclaim_fragment`] never
    /// touches it (nor can it — the tail-truncation path only drops the slot
    /// whose own id is being reclaimed).
    pub(super) fn load_document(&self, uri: &str) -> Option<DocId> {
        // documents.c:349-362 — the security check runs FIRST, before the
        // docList walk: `res <= 0` RETURNS NULL, and `res == 0` (a refusal) logs
        // "xsltLoadDocument: read rights for %s denied" through
        // `xsltTransformError` — a LOGGED entry that raises the state OK→ERROR
        // (xsltutils.c:770-772), so the run fails at the END (transform.c:6171-
        // 6174 nulls the result) while the walk itself goes on (the caller pushes
        // an EMPTY node-set, functions.c:140-144 — the shape). `res < 0`
        // (the parse failure, security.c:440-445) logs nothing. The CLI road's
        // answer is always "allowed" (no READ slot), so only the capi's hook
        // changes anything here.
        let ask = match &self.sec_hook {
            Some(hook) => SecAsk::Host(hook),
            None => SecAsk::Engine(&self.sec),
        };
        let report = |text: &str| {
            let context = self.inst_error_context();
            self.doc_failures
                .borrow_mut()
                .note_logged_pair(text, context);
        };
        let res = crate::parse::parser::check_read(&ask, uri, &report);
        if res <= 0 {
            if res == 0 {
                report(&format!("xsltLoadDocument: read rights for {uri} denied"));
            }
            return None;
        }
        // documents.c:364-370 — walk docList for a matching doc->URL.
        if let Some(&(_, id)) = self.doc_cache.borrow().iter().rev().find(|(u, _)| u == uri) {
            return Some(id);
        }
        // documents.c:372-373 — the loader. When the HOST installed one
        // (`xsltSetLoaderFunc`), IT loads the resource and the engine's file road
        // below (the DEFAULT loader's body) never runs. The hook receives the
        // REQUESTED uri — the catalog resolution the default loader does inside
        // `xmlLoadExternalEntity` is the host's own business now — and the run's
        // load type. A NULL answer returns None with NOTHING printed: the host
        // loader REPLACED the file road, whose warning rows never run
        // (documents.c:375-376 — `if (doc == NULL) return(NULL)`).
        if let Some(hook) = &self.doc_loader {
            let doc = hook(uri, XSLT_LOAD_DOCUMENT, 0)?;
            return Some(self.finish_loaded(doc));
        }
        let doc = load_default_document(uri, self.parse_opts, crate::nonet::nonet())?;
        Some(self.finish_loaded(doc))
    }

    /// A copy of the stylesheet's own document, when `uri` names it and it could not be
    /// loaded (functions.c:120-150). That is how `document('')` works in a stylesheet that
    /// was read from memory or from standard input.
    fn own_stylesheet(&self, uri: &str) -> Option<DocId> {
        let doc = &self.style.doc;
        if !uri.starts_with('#') && doc.url.as_deref() != Some(uri) {
            return None;
        }
        let id = self.register_foreign_document((**doc).clone());
        if let Some(url) = &doc.url {
            self.doc_cache.borrow_mut().push((url.clone(), id));
        }
        Some(id)
    }

    /// The steps EVERY loaded document goes through AFTER it is loaded, shared
    /// by the file road and the host loader road. documents.c:378-399:
    /// xinclude (:378-390), strip-spaces (:394-395), then `xsltNewDocument`
    /// (:399) registers the document in `ctxt->docList`
    /// (documents.c:208-212) under the document's OWN URL — the walk
    /// at documents.c:361-370 compares `doc->URL` behind a `!= NULL` guard, so a
    /// document the host loader returned without one gets NO cache entry: it can
    /// never match a later request (the C still lists it, but the list only
    /// serves the walk).
    fn finish_loaded(&self, mut doc: Document) -> DocId {
        // documents.c:329-341 (1.1.45): `if (ctxt->xinclude != 0)` runs
        // `xmlXIncludeProcessFlags(doc, ctxt->parserOptions)` on the freshly loaded resource,
        // BETWEEN the parse and the strip-spaces (:393). The answer is DROPPED (:332 has no `if
        // (ret < 0)`), so the pass is LENIENT: a failing include records its error, leaves its
        // element in the tree and the load still succeeds (probed: exit 0 either way). The set is
        // the CLI's, NOT XSLT_PARSE_OPTIONS: `--novalid` / `--nodtdattr` drop an ATTLIST default on
        // the resource, where the input road keeps it.
        if self.xinclude {
            crate::xinclude::process_loaded(&mut doc, self.parse_opts);
        }
        // documents.c:6011-6013 — strip-spaces applies to a loaded document too.
        apply_strip_spaces(&mut doc, self.style);
        let id = self.next_doc_id.get();
        self.next_doc_id.set(id + 1);
        // The parser stamps every handle with the `DocId` the Document
        // was built with (`PRIMARY_DOC`), and this tree joins the fragment
        // arena under a FRESH id — without the retag every node of the loaded
        // tree still resolves to the INPUT through `TreeSet::with` (dispatch on
        // `n.doc`). libxml2's nodes carry `node->doc` from the start.
        doc.retag(id);
        doc.complete();
        let url = doc.url.clone();
        self.fragments.borrow_mut().push(doc);
        // The key can differ from `uri`: under `--path`, or when `uri` is a Windows path that
        // became a `file:` URI. A second call with the same href then loads it again.
        if let Some(url) = url {
            self.doc_cache.borrow_mut().push((url, id));
        }
        id
    }

    /// Register a document the HOST handed back mid-transform as a fragment of
    /// the run, and answer its fresh [`DocId`].
    ///
    /// A host function's node-set can carry nodes of a tree the transform never
    /// saw: libxslt keeps such nodes live in the XPath engine and serialises
    /// them straight (the node-set object holds raw `xmlNodePtr`, xpath.c:84-91
    /// and :2925-3002). Our arena resolves a [`NodeRef`] only into a REGISTERED
    /// tree, so the copy joins [`Self::fragments`] under a fresh id — the same
    /// registration [`Self::finish_loaded`] ends with, minus the parts that
    /// belong to LOADING: no xinclude pass and no strip-spaces (libxslt applies
    /// neither to a host's tree), and no [`Self::doc_cache`] entry (the walk at
    /// documents.c:361-370 compares `doc->URL`, and a host's document has no
    /// URL this road keys on).
    pub fn register_foreign_document(&self, mut doc: Document) -> DocId {
        let id = self.next_doc_id.get();
        self.next_doc_id.set(id + 1);
        // The same retag reason as [`Self::finish_loaded`]: the copy was built
        // with `PRIMARY_DOC`, and every node must resolve into its own tree.
        doc.retag(id);
        self.fragments.borrow_mut().push(doc);
        id
    }

    /// The [`Document::origin`] of a loaded document or fragment; 0 for any other id.
    pub fn document_origin(&self, doc: DocId) -> usize {
        let index = (doc as usize).checked_sub(1);
        index.map_or(0, |i| {
            self.fragments.borrow().get(i).map_or(0, |doc| doc.origin)
        })
    }

    /// Whether `doc` is a complete document with a URL, as opposed to a tree the
    /// stylesheet builds: nothing changes it any more.
    pub fn is_loaded_document(&self, doc: DocId) -> bool {
        let index = (doc as usize).checked_sub(1);
        index.is_some_and(|i| {
            let fragments = self.fragments.borrow();
            fragments.get(i).is_some_and(|doc| doc.url.is_some())
        })
    }

    /// Give a loaded document its [`Document::origin`].
    pub fn set_document_origin(&self, doc: DocId, origin: usize) {
        let index = (doc as usize).checked_sub(1);
        if let Some(i) = index
            && let Some(doc) = self.fragments.borrow_mut().get_mut(i)
        {
            doc.origin = origin;
        }
    }

    /// The id of the loaded document with this [`Document::origin`].
    pub fn document_by_origin(&self, origin: usize) -> Option<DocId> {
        let fragments = self.fragments.borrow();
        let index = fragments.iter().position(|doc| doc.origin == origin)?;
        (origin != 0).then_some(index as DocId + 1)
    }

    /// `xmlNodeGetBase` for a node that may live in ANY registered tree — the
    /// input document, a result-tree fragment or a [`Self::load_document`]
    /// result. The XPath [`Tree`] trait has no base-URI operation, so
    /// the context walks the same arenas [`FragmentRegistry`] dispatches
    /// through; [`PRIMARY_DOC`] is the input, every other id is a fragment slot.
    pub(super) fn node_base_of(&self, n: NodeRef) -> Option<String> {
        if n.doc == PRIMARY_DOC {
            return self.input.node_base(n);
        }
        let frags = self.fragments.borrow();
        frags.get((n.doc - 1) as usize).and_then(|d| d.node_base(n))
    }

    /// The XPath [`Kind`] of a node in ANY registered tree — the dispatch
    /// [`Self::node_base_of`] performs, minus its panic on an unregistered id
    /// (an id nothing knows answers [`Kind::Element`], a kind no road's guard
    /// skips). The context-doc roads skip a NAMESPACE node
    /// (`cur->type != XML_NAMESPACE_DECL`), so their loops need the kind to
    /// decide whether [`Self::context_doc`] follows the node.
    pub(super) fn node_kind(&self, n: NodeRef) -> Kind {
        if n.doc == PRIMARY_DOC {
            return Tree::kind(self.input, n);
        }
        let frags = self.fragments.borrow();
        frags
            .get((n.doc - 1) as usize)
            .map(|d| Tree::kind(d, n))
            .unwrap_or(Kind::Element)
    }

    /// [`Document::entity_uri`] for the document a [`DocId`] names — the input
    /// or a [`Self::fragments`] slot, the same dispatch [`Self::node_base_of`]
    /// performs. `unparsed-entity-uri()` reads the XPath context
    /// node's document (libxslt re-points `xpctxt->doc` to it on every road
    /// that installs a context node), so the lookup is per-document, not
    /// input-only. The road SKIPS a namespace node, so the caller
    /// passes [`Self::context_doc`] for one. READ-ONLY: the borrow ends with
    /// the expression.
    pub(super) fn entity_uri_in(&self, doc: DocId, name: &str) -> Option<String> {
        if doc == PRIMARY_DOC {
            return self.input.entity_uri(name).map(str::to_string);
        }
        let frags = self.fragments.borrow();
        frags
            .get((doc - 1) as usize)
            .and_then(|d| d.entity_uri(name))
            .map(str::to_string)
    }

    /// `xmlXPtrEval` for a `document()` fragment: evaluate the XPointer
    /// expression `frag` against the document [`Self::load_document`] loaded
    /// under `doc`, and return the node-set it selects.
    ///
    /// libxslt builds a FRESH XPath context over that document (`xmlXPathNewContext(doc)`,
    /// functions.c:154-166) and libxml2's `xmlXPtrEvalXPtrPart` then pins the context node to the
    /// DOCUMENT node with proximity 1 and size 1 (xpointer-2.11.9.c:1017-1019 — the same shape as
    /// [`Context::top`]). A fresh context carries no namespaces, no variables and no libxslt
    /// functions, so the evaluator is built with `vars`/`funcs` unset and an EMPTY prefix map: only
    /// libxml2's core functions resolve and every prefix but `xml` is undefined (probed: `//t:p`
    /// and `//p` over a namespaced document both select nothing) — unless an `xmlns()` part of the
    /// SAME fragment registered the prefix first (xpointer-2.11.9.c:1075; probe8 E1/E2).
    ///
    /// The tree is the loaded [`Document`] itself, not a [`TreeSet`] view: the
    /// XPointer context is single-document, exactly like libxml2's. Every node it
    /// hands back carries `doc`, so [`copy-of`] and a following step resolve it
    /// through [`FragmentRegistry`] (the retag is what makes that work).
    ///
    /// ALWAYS a node-set, possibly empty — never a `Result`. Every failure path
    /// in libxslt lands on an empty node-set: `xmlXPtrEval` nulls `res` whenever
    /// the evaluation errored (xpointer-2.11.9.c:1408-1411) and libxslt then
    /// does `if (resObj == NULL) resObj = xmlXPathNewNodeSet(NULL)`
    /// (functions.c:186-188). The one `xsltTransformError` in that path needs a
    /// non-NULL `resObj` that is NOT an `XPATH_NODESET`, which is unreachable:
    /// `xmlXPtrEval` already rejects every non-node-set (:1372-1379) and location
    /// sets are compiled out of the oracle's libxml2.
    pub(super) fn eval_xpointer(&self, doc: DocId, frag: &str) -> Vec<NodeRef> {
        // [`PRIMARY_DOC`] (0) is the INPUT tree, which lives OUTSIDE [`Self::fragments`] —
        // `doc_cache` is seeded with the input's own URI (transform.c:689 registers it in
        // `ctxt->docList`), so `document(<the input's URL>)` answers PRIMARY_DOC. The fragment must
        // then be evaluated over `self.input`, the same dispatch [`Self::node_base_of`] and
        // [`Self::entity_uri_in`] perform and [`Self::doc_root`] performs. Without the arm `(0 -
        // 1)` wraps to `usize::MAX`, the slot lookup misses and the fragment answers EMPTY while
        // the judge selects (probed: `input_is_target=True`: `/test` -> 1, `//p` -> 2, `//p[1]` ->
        // 1).
        let frags = self.fragments.borrow();
        let tree: &dyn Tree = if doc == PRIMARY_DOC {
            self.input
        } else {
            match frags.get((doc - 1) as usize) {
                Some(t) => t,
                None => return Vec::new(),
            }
        };
        let mut host = XptrHost {
            tree,
            root: NodeRef::new(doc, 0),
            ctx: Context::top(NodeRef::new(doc, 0)),
            // A FRESH context per call: the prefix table starts EMPTY
            // (`xmlXPathNewContext(doc)`, functions.c:154 — `xml` is
            // special-cased by the evaluator itself), and an `xmlns()` part of
            // THIS fragment grows it for the later parts.
            ns: BTreeMap::new(),
        };
        // The cascade's raises go to stderr, printed HERE and not in the evaluator: libxml2 raises
        // them on the XPointer CONTEXT's handler (2.11.9 xpointer.c:95-130, xpath.c:704-756), and
        // this function owns that context. The node-set is unaffected — every raise nulls `res`
        // (:1408-1411) and libxslt turns NULL into an EMPTY node-set (functions.c:186-188), so the
        // fragment answers EMPTY and the transform still SUCCEEDS (rc 0. The document() road
        // ignores `xptr_null`: libxslt turns a NULL `xmlXPtrEval` result into an EMPTY node-set
        // either way (functions.c:186- 188), so there is no recorded message to split here.
        let (nodes, raises, _) = eval_fragment_reported(frag, &mut host);
        print_raises(&raises);
        nodes
    }
}

impl<'a> TransformContext<'a> {
    /// The write @select evaluation (transform.c:3433-3437 — bug #59212: the
    /// attribute value IS an XPath expression). xsltEvalXPathStringNs runs it
    /// with namespaces=NULL/nsNr=0 (templates.c:150-152 TODO) — a PREFIXED step
    /// always fails (probe 4 A/B/C, even a root-declared matching prefix), so
    /// the prefix resolver is EMPTY; variables work (probe E round 4). The
    /// result is cast to a string (templates.c:154-158): a node-set yields its
    /// first node's string-value, empty → "".
    ///
    /// A failing compile or evaluation returns `Ok(None)`
    /// after noting STOPPED (templates.c:165-167) — transform.c:3437 then sets
    /// `URL = NULL` and the write arm falls through to @file/@href (:3439-3448);
    /// with none of those the element logs "href/URI-Reference not found"
    /// (:3459-3462) and the run ends with rc 10 via the net.
    pub(super) fn eval_select_url(
        &self,
        context_node: NodeId,
        sel: &str,
    ) -> Result<Option<String>, Error> {
        // The document() select compiles through xmlXPathCtxtCompile.
        let expr = match crate::streampat::compile_located(sel) {
            Ok(e) => e,
            Err(le) => {
                // transform.c:3433-3437 runs the select through
                // xsltEvalXPathStringNs → templates.c:166's NULL compile → the block
                // (bare xmlGenericError).
                emit_eval_xpath_error(sel, &le);
                self.note_silent_stop();
                return Ok(None);
            }
        };
        let empty = MapResolver(Default::default());
        let vars = CtxtVars {
            ctx: self,
            base: self.vars_base.get(),
        };
        let registry = FragmentRegistry {
            frags: &self.fragments,
        };
        let view = TreeSet::new(self.input, &registry);
        let fns = CtxtFns::new(self);
        let eval = Evaluator {
            tree: &view,
            prefixes: &empty,
            vars: Some(&vars),
            funcs: Some(&fns),
            log: Some(self),
        };
        let ctx = Context {
            node: context_node,
            proximity_position: self.proximity_position.get(),
            context_size: self.context_size.get(),
        };
        let value = match eval.eval(&expr, &ctx) {
            Ok(v) => v,
            Err(_) => {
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
    pub(super) fn one_arg_base(&self) -> Option<String> {
        match self.inst.get() {
            Some(i) => match &self.owner_of_inst() {
                // The OWNING chain style's OWN URL — the shared merged arena's
                // `doc.url` is the principal's.
                DeclOwner::Chain(pos) => {
                    let st = self.chain.get(*pos).copied().unwrap_or(self.style);
                    st.doc.node_base_with(i, st.doc_url.as_deref())
                }
                DeclOwner::Url(u) => self.style.doc.node_base_with(i, Some(u.as_ref())),
            },
            None => self.style.doc.node_base(self.style.doc.root()),
        }
    }
}
