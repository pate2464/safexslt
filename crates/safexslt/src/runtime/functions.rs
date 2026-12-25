//! XSLT's own XPath functions, and the table in which the evaluator finds every function (functions.c).

use super::*;

/// The XSLT-layer function resolver over the transform context —
/// libxslt registers `key` unprefixed through `xmlXPathRegisterFunc`
/// (functions.c:1096 → `xsltKeyFunction` :371). Every other name still comes
/// from the extension-module table ([`crate::extensions::EXTRAS_FN`]); the
/// function object is a FIELD of the resolver so `lookup` can hand back a
/// reference to it (the trait's contract).
pub(super) struct Functions<'b, 'a> {
    pub(super) current: CurrentFn<'b, 'a>,
    pub(super) key: KeyFn<'b, 'a>,
    pub(super) generate_id: GenerateIdFn<'b, 'a>,
    pub(super) format_number: FormatNumberFn<'b, 'a>,
    pub(super) system_property: SystemPropertyFn<'b, 'a>,
    pub(super) element_available: ElementAvailableFn<'b, 'a>,
    pub(super) function_available: FunctionAvailableFn<'b, 'a>,
    pub(super) unparsed_entity_uri: UnparsedEntityUriFn<'b, 'a>,
    pub(super) document: DocumentFn<'b, 'a>,
    /// The EXSLT common module's `node-set` — hosted HERE, not in
    /// [`crate::extensions::EXTRAS_FN`], because it needs the transform context
    /// to build a fragment for a non-node-set argument.
    pub(super) exsl_node_set: ExslNodeSetFn<'b, 'a>,
    pub(super) node_set: NodeSetFn<'b, 'a>,
    /// The EXSLT strings module's `tokenize`/`split` — hosted HERE
    /// for the same reason: both BUILD a `<token>` fragment through the
    /// transform context (strings.c:58 / :162).
    pub(super) exsl_str_tokenize: ExslStrFn<'b, 'a>,
    pub(super) exsl_str_split: ExslStrFn<'b, 'a>,
    /// The EXSLT strings module's `replace` — hosted HERE for the same
    /// reason: `exsltStrReturnString` (strings.c:555-586) reaches the transform
    /// context through `xsltXPathGetTransformContext` (:558) and BUILDs a
    /// fragment holding ONE text node (:563-575).
    pub(super) exsl_str_replace: ExslStrReplaceFn<'b, 'a>,
    /// The libexslt SAXON module's runtime-compiled XPath functions —
    /// hosted HERE for the same reason: they need the transform context to
    /// compile and evaluate an expression string.
    pub(super) saxon_expression: SaxonFn<'b, 'a>,
    pub(super) saxon_eval: SaxonFn<'b, 'a>,
    pub(super) saxon_evaluate: SaxonFn<'b, 'a>,
    pub(super) saxon_system_id: SaxonFn<'b, 'a>,
    /// `saxon:line-number` — hosted HERE so
    /// `function-available('saxon:line-number')` answers true like the oracle
    /// (it reads the tree's stamped lines, not the transform context).
    pub(super) saxon_line_number: SaxonFn<'b, 'a>,
    /// The EXSLT crypto module's three hashes — `crypto:md4`,
    /// `crypto:md5`, `crypto:sha1`. PURE (crypto.c:486-567 never reaches the
    /// transform context), so they carry no `ctx`; they live HERE so the module
    /// answers as one unit and `function-available()` sees all of its names.
    /// `crypto:rc4_encrypt`/`crypto:rc4_decrypt` join them below as
    /// [`CryptoRc4Fn`] — the same module and the same registration, but the C's
    /// argument rules differ (exactly two arguments, `str` popped FIRST).
    pub(super) crypto_md4: CryptoFn,
    pub(super) crypto_md5: CryptoFn,
    pub(super) crypto_sha1: CryptoFn,
    pub(super) crypto_rc4_encrypt: CryptoRc4Fn<'b, 'a>,
    pub(super) crypto_rc4_decrypt: CryptoRc4Fn<'b, 'a>,
    /// The EXSLT dynamic module's `evaluate` and `map` —
    /// hosted HERE for the same reason as the SAXON module's:
    /// `exsltDynEvaluateFunction` (dynamic.c:46-86) and `exsltDynMapFunction`
    /// (dynamic.c:98-278) compile and evaluate an expression string at runtime,
    /// and `map` additionally builds its container fragment through the
    /// transform context (:152-158).
    pub(super) dyn_evaluate: DynEvaluateFn<'b, 'a>,
    pub(super) dyn_map: DynMapFn<'b, 'a>,
    /// One [`FuncCallFn`] per `func:function` DEFINITION, built
    /// from `style.func_defs` (already import-precedence ordered, first-wins).
    /// `exsltFuncInit` (functions.c:141-172) registers the definitions into the
    /// transform's function hash at transform time, so [`CtxtFns::lookup`]
    /// answers a (`ns_uri`, local) match from HERE, before `EXTRAS_FN`.
    pub(super) func_calls: Vec<FuncCallFn<'b, 'a>>,
    /// The HOST-registered function the resolver answers on its LAST arm — the
    /// twin of libxslt's `xsltExtModuleFunctionLookup` hit (extensions.c:1454
    /// -1481), consulted only after the funcHash contents above miss
    /// (functions.c:79-82) and only for a PREFIXED name (functions.c:67-68).
    pub(super) host_fn: HostFn<'b, 'a>,
}

/// The functions as an XPath evaluation sees them. Most expressions call none of them, so they are put together at the
/// first call.
pub(super) struct CtxtFns<'b, 'a> {
    ctx: &'b TransformContext<'a>,
    /// What `current()` answers, if not the node that the evaluation began with.
    current_node: Option<NodeId>,
    all: std::cell::OnceCell<Functions<'b, 'a>>,
}

impl<'b, 'a> CtxtFns<'b, 'a> {
    /// The functions over a transform context.
    pub(super) fn new(ctx: &'b TransformContext<'a>) -> Self {
        CtxtFns {
            ctx,
            current_node: None,
            all: Default::default(),
        }
    }

    /// The functions for an expression of an instruction. It is evaluated at the node that the
    /// instruction was called for, but `current()` is the transform's current node, and behind an
    /// xsl:apply-imports they can differ.
    pub(super) fn of_instruction(ctx: &'b TransformContext<'a>) -> Self {
        CtxtFns {
            current_node: Some(ctx.node.get()),
            ..Self::new(ctx)
        }
    }
}

impl<'b, 'a> std::ops::Deref for CtxtFns<'b, 'a> {
    type Target = Functions<'b, 'a>;

    fn deref(&self) -> &Functions<'b, 'a> {
        self.all
            .get_or_init(|| Functions::new(self.ctx, self.current_node))
    }
}

impl<'b, 'a> Functions<'b, 'a> {
    /// Build the resolver over the transform context — every XSLT-layer
    /// function borrows the context (the id counter / key tables live on it).
    pub(super) fn new(ctx: &'b TransformContext<'a>, current: Option<NodeId>) -> Self {
        Self {
            current: CurrentFn { ctx, node: current },
            key: KeyFn { ctx },
            generate_id: GenerateIdFn { ctx },
            format_number: FormatNumberFn { ctx },
            system_property: SystemPropertyFn { ctx },
            element_available: ElementAvailableFn { ctx },
            function_available: FunctionAvailableFn { ctx },
            unparsed_entity_uri: UnparsedEntityUriFn { ctx },
            document: DocumentFn { ctx },
            exsl_node_set: ExslNodeSetFn { ctx },
            node_set: NodeSetFn { ctx },
            exsl_str_tokenize: ExslStrFn {
                ctx,
                kind: ExslStrKind::Tokenize,
            },
            exsl_str_split: ExslStrFn {
                ctx,
                kind: ExslStrKind::Split,
            },
            exsl_str_replace: ExslStrReplaceFn { ctx },
            saxon_expression: SaxonFn {
                ctx,
                kind: SaxonKind::Expression,
            },
            saxon_eval: SaxonFn {
                ctx,
                kind: SaxonKind::Eval,
            },
            saxon_evaluate: SaxonFn {
                ctx,
                kind: SaxonKind::Evaluate,
            },
            saxon_system_id: SaxonFn {
                ctx,
                kind: SaxonKind::SystemId,
            },
            saxon_line_number: SaxonFn {
                ctx,
                kind: SaxonKind::LineNumber,
            },
            crypto_md4: CryptoFn {
                kind: CryptoKind::Md4,
            },
            crypto_md5: CryptoFn {
                kind: CryptoKind::Md5,
            },
            crypto_sha1: CryptoFn {
                kind: CryptoKind::Sha1,
            },
            crypto_rc4_encrypt: CryptoRc4Fn { ctx, encrypt: true },
            crypto_rc4_decrypt: CryptoRc4Fn {
                ctx,
                encrypt: false,
            },
            dyn_evaluate: DynEvaluateFn { ctx },
            dyn_map: DynMapFn { ctx },
            // `exsltFuncInit` (functions.c:141-172) turns every
            // definition into a registered XPath function at transform time; the
            // instances are built here (an imported definition's rebased
            // NodeIds resolve against the principal's `style.doc`, so ONE doc walk
            // covers every chain step).
            func_calls: ctx
                .style
                .func_defs
                .iter()
                .map(|def| FuncCallFn { ctx, def })
                .collect(),
            host_fn: HostFn { ctx },
        }
    }
}

impl<'b, 'a> FnResolver for CtxtFns<'b, 'a> {
    /// The matcher's DIRECT re-evaluation logs `current()`'s arity
    /// pair through this (matcher.rs `WalkCurrentFn`); every other resolver
    /// answers the trait's None and keeps the raw error.
    fn pattern_error_sink(&self) -> Option<&dyn PatternErrorSink> {
        Some(self.ctx)
    }

    /// The matcher's PREDICATE road reports a failed evaluation
    /// through this (matcher.rs `test_predicate_match_keys`); every other
    /// resolver answers the trait's None and keeps the engine silent.
    fn pattern_stop_sink(&self) -> Option<&dyn PatternStopSink> {
        Some(self.ctx)
    }

    fn pattern_nodes(&self) -> Option<&dyn PatternNodes> {
        Some(self.ctx)
    }

    /// libxslt puts the compiled pattern's / instruction's `nsList` on `xpathCtxt->namespaces`
    /// right before a PREDICATE or DIRECT evaluation and restores the caller's list afterwards
    /// (templates.c:81-84, pattern.c:563-566); that slot IS [`TransformContext::ns_scope`], so the
    /// swap is the whole implementation. Probed P1/P2/P4.
    fn swap_ns_scope(&self, scope: Option<NsScope>) -> Option<NsScope> {
        // every registered function borrows the SAME transform context
        self.ctx.ns_scope.replace(scope)
    }

    fn swap_inst(&self, inst: Option<NodeRef>) -> Option<NodeRef> {
        self.ctx.inst.replace(inst)
    }

    fn lookup(&self, local: &str, ns_uri: Option<&str>) -> Option<&dyn XsltFunction> {
        // functions.c:1090-1109 registers these UNPREFIXED (the hash key is
        // (name, ns_uri)); a prefixed name falls through to the extension table.
        if ns_uri.is_none() {
            match local {
                "current" => return Some(&self.current),
                "key" => return Some(&self.key),
                "generate-id" => return Some(&self.generate_id),
                "format-number" => return Some(&self.format_number),
                "system-property" => return Some(&self.system_property),
                "element-available" => return Some(&self.element_available),
                "function-available" => return Some(&self.function_available),
                "unparsed-entity-uri" => return Some(&self.unparsed_entity_uri),
                "document" => return Some(&self.document),
                _ => {}
            }
        }
        // libexslt registers the common module's `node-set` into the
        // SAME function hash (common.c:114-116) and the callback reaches the
        // transform context through `xsltXPathGetTransformContext`
        // (common.c:28); this resolver IS that context's view, so the module's
        // entry is answered here instead of from the static extras table.
        // REGISTRATION GATE: an EXSLT name answers only after the host registered
        // its module (the `ext_reg` hook asks the capi's registry); with no hook
        // (CLI, library users) every name is on. libxslt reaches these only through
        // the hash `xsltRegisterExtModuleFunction` fills, so an unregistered module
        // is simply not callable.
        if ns_uri == Some(crate::extensions::EXSLT_COMMON_NAMESPACE)
            && local == "node-set"
            && self
                .ctx
                .ext_registered(local, crate::extensions::EXSLT_COMMON_NAMESPACE)
        {
            return Some(&self.exsl_node_set);
        }
        // libexslt's strings module fills the SAME function hash
        // under EXSLT_STRINGS_NAMESPACE (strings.c:820-845); `tokenize` (:26),
        // `split` (:130) and `replace` (:597) reach the transform context
        // through `xsltXPathGetTransformContext` (strings.c:58 / :162 / :558)
        // to build their fragment, so they are answered here instead of from
        // the static extras table.
        if ns_uri == Some(crate::extensions::EXSLT_STRINGS_NAMESPACE)
            && self
                .ctx
                .ext_registered(local, crate::extensions::EXSLT_STRINGS_NAMESPACE)
        {
            match local {
                "tokenize" => return Some(&self.exsl_str_tokenize),
                "split" => return Some(&self.exsl_str_split),
                "replace" => return Some(&self.exsl_str_replace),
                _ => {}
            }
        }
        // libexslt's SAXON module fills the SAME function hash under
        // SAXON_NAMESPACE (saxon.c:299-318, the URI libxslt's own extras use
        // too), and each one reaches the transform context through
        // `xsltXPathGetTransformContext` (saxon.c:82), so they are answered here
        // instead of from the static extras table. `line-number` is
        // registered too — `exsltSaxonRegister` (saxon.c:299-318) adds it to the
        // same hash — so `function-available('saxon:line-number')` answers true
        // like the oracle.
        // Gated BY NAME, not by namespace: the EXSLT saxon module shares
        // XSLT_SAXON_NAMESPACE with libxslt's OWN extras (node-set, output), which
        // are registered by libxslt itself and stay on. Only these five names ask
        // the registration hook.
        if ns_uri == Some(crate::extensions::XSLT_SAXON_NAMESPACE)
            && self
                .ctx
                .ext_registered(local, crate::extensions::XSLT_SAXON_NAMESPACE)
        {
            match local {
                "expression" => return Some(&self.saxon_expression),
                "eval" => return Some(&self.saxon_eval),
                "evaluate" => return Some(&self.saxon_evaluate),
                "systemId" => return Some(&self.saxon_system_id),
                "line-number" => return Some(&self.saxon_line_number),
                _ => {}
            }
        }
        // 4d-2 — libexslt's crypto module fills the SAME function hash
        // under EXSLT_CRYPTO_NAMESPACE (crypto.c:775-792 `exsltCryptoRegister`,
        // five functions and NO elements). All five are answered here.
        if ns_uri == Some(crate::extensions::EXSLT_CRYPTO_NAMESPACE)
            && self
                .ctx
                .ext_registered(local, crate::extensions::EXSLT_CRYPTO_NAMESPACE)
        {
            match local {
                "md4" => return Some(&self.crypto_md4),
                "md5" => return Some(&self.crypto_md5),
                "sha1" => return Some(&self.crypto_sha1),
                "rc4_encrypt" => return Some(&self.crypto_rc4_encrypt),
                "rc4_decrypt" => return Some(&self.crypto_rc4_decrypt),
                _ => {}
            }
        }
        // libexslt's dynamic module fills the SAME function hash
        // under EXSLT_DYNAMIC_NAMESPACE (dynamic.c:287-296 `exsltDynRegister`,
        // which registers TWO FUNCTIONS and NO elements). Both reach the
        // transform context through `xsltXPathGetTransformContext` and compile +
        // evaluate at runtime, so they are answered here instead of from the
        // static extras table.
        if ns_uri == Some(crate::extensions::EXSLT_DYNAMIC_NAMESPACE)
            && self
                .ctx
                .ext_registered(local, crate::extensions::EXSLT_DYNAMIC_NAMESPACE)
        {
            match local {
                "evaluate" => return Some(&self.dyn_evaluate),
                "map" => return Some(&self.dyn_map),
                _ => {}
            }
        }
        // `exsltFuncInit` (functions.c:141-172) registers every
        // `func:function` DEFINITION into the transform's function hash at
        // transform time, so a definition IS callable. The instances live in
        // [`CtxtFns::func_calls`] (one per definition, import-precedence ordered
        // with first-wins dedup); the FIRST (`ns_uri`, local) match wins and is
        // answered BEFORE the static extras table, mirroring libxslt's single
        // hash where the module's registrations can shadow. A definition always
        // carries a URI, so an unprefixed call never matches one.
        if let Some(uri) = ns_uri {
            if let Some(fc) = self
                .func_calls
                .iter()
                .find(|fc| fc.def.uri == uri && fc.def.name == local)
            {
                return Some(fc);
            }
        }
        let own_node_set = [
            crate::extensions::XSLT_LIBXSLT_NAMESPACE,
            crate::extensions::XSLT_SAXON_NAMESPACE,
            crate::extensions::XSLT_XT_NAMESPACE,
        ];
        if local == "node-set" && ns_uri.is_some_and(|uri| own_node_set.contains(&uri)) {
            return Some(&self.node_set);
        }
        if let Some(found) = crate::extensions::EXTRAS_FN.lookup(local, ns_uri) {
            // The static table also carries the PURE EXSLT functions (sets, the
            // strings/hash/date extracts, common's object-type). Those answer only
            // after their module was registered; libxslt's OWN extras (other
            // namespaces — saxon node-set/output, xt, xalan, the test module) are
            // registered by libxslt itself and stay on.
            let gated = ns_uri.is_some_and(|uri| {
                crate::extensions::is_exslt_namespace(uri) && !self.ctx.ext_registered(local, uri)
            });
            if !gated {
                return Some(found);
            }
        }
        // The HOST module registry — `xsltExtModuleFunctionLookup`
        // (extensions.c:1454-1481), consulted LAST: libxslt's lookup reads the
        // funcHash FIRST (functions.c:79-82) and the registry only on a miss,
        // and a NULL ns_uri answers NULL BEFORE the registry is reached
        // (functions.c:67-68) — a host registration always carries a URI (the
        // register export guards NULL), so the arm runs for a PREFIXED name
        // only. The membership hook is the capi's registry (the engine cannot
        // read it, rule 2); the matched name/URI ride through
        // [`TransformContext::host_fn_pending`] — libxslt sets
        // `context->function`/`functionURI` right before the call
        // (xpath.c:13190-13196) and the callback reads them.
        if let Some(uri) = ns_uri {
            let registered = self
                .ctx
                .host_fn_lookup
                .as_ref()
                .is_some_and(|hook| hook(local, uri));
            if registered {
                *self.ctx.host_fn_pending.borrow_mut() =
                    Some((local.to_owned(), Some(uri.to_owned())));
                return Some(&self.host_fn);
            }
        }
        None
    }
}

/// libxslt's own `node-set()` with the messages about a wrong argument (extra.c:129-147).
pub(super) struct NodeSetFn<'b, 'a> {
    ctx: &'b TransformContext<'a>,
}

impl<'b, 'a> XsltFunction for NodeSetFn<'b, 'a> {
    fn call(&self, tree: &dyn Tree, state: &FnState, args: &[Value]) -> Result<Value, EvalError> {
        let result = crate::extensions::ExtFunction::NodeSet.call(tree, state, args);
        result.map_err(|e| match e {
            EvalError::InvalidArity => self
                .ctx
                .fn_error("node-set() : expects one result-tree arg"),
            _ => self
                .ctx
                .fn_error("node-set() invalid arg expecting a result tree"),
        })
    }
}

/// The HOST-registered function the resolver answers on its LAST arm — the
/// call runs through [`TransformContext::host_fn`], which the capi installs to
/// reach the host's C callback. The name rides through
/// [`TransformContext::host_fn_pending`]: libxslt sets
/// `ctxt->context->function`/`functionURI` right before the call
/// (xpath.c:13190-13196) and restores them after, and the lookup that led here
/// is the same slot's writer.
pub(super) struct HostFn<'b, 'a> {
    pub(super) ctx: &'b TransformContext<'a>,
}

impl<'b, 'a> XsltFunction for HostFn<'b, 'a> {
    fn call(&self, _tree: &dyn Tree, state: &FnState, args: &[Value]) -> Result<Value, EvalError> {
        // Unreachable without the hook: [`CtxtFns::lookup`] answers this
        // function only while the hook is installed.
        let Some(hook) = self.ctx.host_fn.as_ref() else {
            return Err(EvalError::UnknownFunction(String::new()));
        };
        // The lookup that led here just filled the slot (the C sets
        // `context->function`/`functionURI` at xpath.c:13190-13196 right before
        // the call). Take it — a nested lookup would have overwritten it, and
        // the host callback cannot re-enter the engine to do so.
        let Some((name, uri)) = self.ctx.host_fn_pending.borrow_mut().take() else {
            return Err(EvalError::UnknownFunction(String::new()));
        };
        hook(self.ctx, &name, uri.as_deref(), state, args.to_vec())
    }
}

/// `xsltCurrentFunction` (functions.c:1058-1075) — the transform context's
/// current node as a one-node node-set (`xmlXPathNewNodeSet(tctxt->node)`).
///
/// ARITY: `nargs != 0` raises `xsltTransformError` ("current() : function uses no argument") AND
/// `XPATH_INVALID_ARITY`, so the transform FAILS — the same marker as [`KeyFn`]'s arity (probed P22
/// in a key `use` and P23 in `xsl:number/@value` both FAIL the transform, message included).
///
/// WHICH NODE: libxslt reads `tctxt->node` — the XSLT context node — NOT
/// libxml2's `xpctxt->node`. The XPath engine never moves `tctxt->node`:
/// predicate filtering (`xmlXPathNodeSetFilter`, xpath.c:9571-9686) rebinds
/// only `xpctxt->node` and restores it afterwards, so `current()` answers the
/// SAME node everywhere within one evaluation — including inside a predicate,
/// where it is the XSLT context node and NOT the candidate. Every
/// evaluation site installs `xpctxt->node = tctxt->node` first (or leaves both
/// at the same node), so [`FnState::xslt_node`] reproduces it:
///
/// * a template body / for-each / apply-templates / sort / local variable:
///   `ctxt->node` IS the instruction's context node (transform.c:3135/5090/
///   5550, xsltutils.c:1078 sets it to the sort list node too).
/// * a global variable: `initialContextNode` = the input DOCUMENT node
///   (variables.c:1128, probe P7 → `name(current())` = "").
/// * a key `match`: keys.c:686-690 sets it to the document node (probe
///   P19 → the key stays EMPTY); a key `use`: keys.c:775-776 sets it to the
///   matched node (probe P6 = bug-183 → "hello"). Neither needs a pin —
///   `init_key_body` passes that node as `Context::node`, so `xslt_node` derives
///   it (the `KeyCurrentFn`/`KeyMatchFns` are deleted).
/// * a match PREDICATE: pattern.c:910-919 sets `ctxt->node` to the CANDIDATE
///   around `xsltEvalXPathPredicate`, so there `current()` IS the candidate —
///   probed three ways (P3 `current()=.` → MARK-cand; F3/K-pred-len1/2 → the
///   filtered node, never the parent). The predicate filtering itself does NOT
///   move `tctxt->node`, so a `current()` nested inside that predicate still
///   answers that same candidate.
///
/// The ONE site that moves only `xpctxt->node` is the DIRECT (consecutive-
/// predicate) re-evaluation (pattern.c:560-566), leaving `tctxt->node` at the
/// walk's context node — probed: in the default walk `a[1][string-
/// length(current())=3]` matches, so `current()` is the PARENT there. That is
/// intercepted by matcher.rs `WalkCurrentFn`, which pins `current()` to the
/// walk node whatever the evaluation's context node is.
pub(super) struct CurrentFn<'b, 'a> {
    /// The transform context, so the arity line reaches the log
    /// (functions.c:1061-1065 raises it through `xsltTransformError`).
    pub(super) ctx: &'b TransformContext<'a>,
    /// The answer, if it is not the node that the evaluation began with.
    pub(super) node: Option<NodeId>,
}

impl<'b, 'a> XsltFunction for CurrentFn<'b, 'a> {
    fn call(&self, _tree: &dyn Tree, state: &FnState, args: &[Value]) -> Result<Value, EvalError> {
        if !args.is_empty() {
            // functions.c:1061-1065 — xsltTransformError (state=ERROR → the
            // transform fails) on top of XPATH_INVALID_ARITY.
            return Err(self.ctx.fn_error("current() : function uses no argument"));
        }
        // `tctxt->node`, never the predicate candidate: a filter moves
        // only `xpctxt->node` (xpath.c:9610), so `current()` answers the XSLT
        // context node even inside `//item[@cat=current()/@cat]`.
        Ok(Value::Nodes(vec![self.node.unwrap_or(state.xslt_node)]))
    }
}

/// One hex digit, UPPER-case (functions.c:822-825: `v < 10 ? '0'+v : 'A'+v-10`).
pub(super) fn hex_digit(v: u8) -> char {
    if v < 10 {
        (b'0' + v) as char
    } else {
        (b'A' + v - 10) as char
    }
}

/// `xsltGenerateIdFunction` (functions.c:709-833). Holds the transform context
/// for the per-transform id counter and the node → id table.
pub(super) struct GenerateIdFn<'b, 'a> {
    pub(super) ctx: &'b TransformContext<'a>,
}

impl<'b, 'a> XsltFunction for GenerateIdFn<'b, 'a> {
    fn call(&self, tree: &dyn Tree, state: &FnState, args: &[Value]) -> Result<Value, EvalError> {
        // functions.c:721-750 — the target node.
        let mut cur: NodeRef;
        let mut ns_prefix: Option<String> = None;
        match args.len() {
            0 => cur = state.node,
            1 => match &args[0] {
                // functions.c:727-731 — a non-node-set arg is XPATH_INVALID_TYPE.
                Value::Nodes(nodes) => {
                    if nodes.is_empty() {
                        // functions.c:735-737 — an empty node-set → "".
                        return Ok(Value::Str(String::new()));
                    }
                    // functions.c:739-744. Not simply the first one: nodes of several documents are in
                    // no order, so an earlier node of the same document can stand behind it.
                    cur = nodes[0];
                    for &node in &nodes[1..] {
                        if safexslt_xpath::eval::cmp_nodes(tree, cur, node) == -1 {
                            cur = node;
                        }
                    }
                }
                // functions.c:727-731 — xsltTransformError.
                _ => {
                    return Err(self
                        .ctx
                        .fn_error("generate-id() : invalid arg expecting a node-set"));
                }
            },
            // functions.c:745-749 — xsltTransformError.
            _ => {
                return Err(self.ctx.fn_error(&format!(
                    "generate-id() : invalid number of args {}",
                    args.len()
                )));
            }
        }
        // functions.c:754-766 — a namespace node redirects to its PARENT (the
        // collecting element, `ns->next`) and carries the prefix for the id
        // string. The handle carries the collecting element (libxml2's
        // DupNs host, xpath.c:2635) — the DECLARING element is wrong for an
        // inherited namespace (REC/test-12.4-1: urn:def declared on /doc but
        // collected under d:elem must answer d:elem's id). The declaring-element
        // fallback stays for an untagged reference (unreachable in a transform).
        if tree.kind(cur) == Kind::Namespace {
            ns_prefix = Some(tree.name(cur));
            match cur.ns_owner {
                Some(owner) => cur = NodeRef::new(cur.doc, owner.node()),
                None => {
                    if let Some(p) = tree.parent(cur) {
                        cur = p;
                    }
                }
            }
        }
        let id = self.ctx.generate_id_for(cur);
        // functions.c:808-828 — "id%lu", or "id%luns" + hex-encoded prefix.
        let mut s = format!("id{id}");
        if let Some(prefix) = ns_prefix {
            s.push_str("ns");
            for b in prefix.as_bytes() {
                s.push(hex_digit(b >> 4));
                s.push(hex_digit(b & 15));
            }
        }
        Ok(Value::Str(s))
    }
}

/// Resolve an argument QName's prefix the way `xmlXPathNsLookup` does
/// (xpath.c:4004-4025): the lowercase "xml" prefix is special-cased to the XML
/// namespace (probed X1 → resolves to the XML URI, X4 uppercase → unbound),
/// otherwise the CALL SITE's in-scope namespaces: `TransformContext::
/// call_site_prefix_uri` reads the installed `ns_scope`, NOT the stylesheet's
/// gathered table. All three availability callers resolve the
/// prefix with `xmlXPathNsLookup(ctxt->context, prefix)` (functions.c:869, 976,
/// 1029), and a prefix declared only on a SIBLING element is not in scope here
/// (`own/sysprop-sib-decl`: the oracle fails "prefix p is not bound"
/// while the gathered table answered). None = the prefix is not bound — the
/// three availability functions LOG that ("…: prefix %s is not bound",
/// xsltutils.c:770-772 raises the state, so the run still fails) and then CARRY ON
/// with `nsURI == NULL` (functions.c:870-873 / :975-978 / :1029-1033 set NO
/// `ctxt->error`); see [`TransformContext::note_fn_log`].
pub(super) fn arg_ns_uri(ctx: &TransformContext<'_>, prefix: &str) -> Option<String> {
    ctx.call_site_prefix_uri(prefix)
}

/// `xsltSystemPropertyFunction` (functions.c:844-927). Returns the vendor /
/// version / vendor-url constants ONLY when the argument's prefix resolves to
/// the XSLT namespace; anything else (unprefixed, another namespace, an unknown
/// local name) is "". The argument must ALREADY be a string — no `string()`
/// conversion (functions.c:855 checks the raw type), so a node-set arg is
/// XPATH_INVALID_TYPE. Constants: XSLT_DEFAULT_VENDOR/VERSION/URL
/// (xslt.h:25-39). Probed S1-S6/S11/U1/U4/X1.
pub(super) struct SystemPropertyFn<'b, 'a> {
    pub(super) ctx: &'b TransformContext<'a>,
}

impl<'b, 'a> XsltFunction for SystemPropertyFn<'b, 'a> {
    fn call(&self, _tree: &dyn Tree, _state: &FnState, args: &[Value]) -> Result<Value, EvalError> {
        if args.len() != 1 {
            // functions.c:849-854 — xsltTransformError "system-property() :
            // expects one string arg".
            return Err(self
                .ctx
                .fn_error("system-property() : expects one string arg"));
        }
        // functions.c:855-860 — the arg must be a STRING (no string()
        // conversion), and xsltTransformError on a violation.
        let arg = match &args[0] {
            Value::Str(s) => s.clone(),
            _ => {
                return Err(self
                    .ctx
                    .fn_error("system-property() : invalid arg expecting a string"));
            }
        };
        // functions.c:865-874 — split the QName, resolve the prefix.
        let (name, prefix) = split_qname(&arg);
        let ns_uri = match &prefix {
            None => None,
            Some(p) => match arg_ns_uri(self.ctx, p) {
                Some(uri) => Some(uri),
                // functions.c:870-873 — `xsltTransformError` logs the pair and CARRIES ON: NO
                // `ctxt->error`, so `nsURI` stays NULL and the XSLT-namespace test below fails → ""
                // (probed U1/U4/X4 for the failing run, our probes for the pair and the walk
                // going ON).
                None => {
                    self.ctx
                        .note_fn_log(&format!("system-property() : prefix {p} is not bound"));
                    None
                }
            },
        };
        // functions.c:876-920 — the constants only for the XSLT namespace.
        if ns_uri.as_deref() == Some(XSLT_NS) {
            let value = match name.as_str() {
                "vendor" => "libxslt",
                "version" => "1.0",
                "vendor-url" => "http://xmlsoft.org/XSLT/",
                _ => "",
            };
            return Ok(Value::Str(value.to_string()));
        }
        Ok(Value::Str(String::new()))
    }
}

/// `xsltElementAvailableFunction` (functions.c:938-994). The argument is
/// converted to a string (`xmlXPathStringFunction`), then looked up in the
/// extension-element tables: the 24 XSLT instruction elements registered per
/// context (transform.c:6396) under the XSLT namespace, then the extension-module
/// table ([`crate::extensions::extras()`]). An unbound prefix logs its pair and
/// answers false — `xsltExtElementLookup(name, NULL)` is NULL
/// (extensions.c:1710-1711); the run still fails through the state.
///
/// The namespace resolution (functions.c:968-981) is NOT the gathered table:
/// * an UNPREFIXED name resolves `xmlSearchNs(tctxt->inst->doc, tctxt->inst,
///   NULL)` — the DEFAULT namespace in scope at the instruction node
///   ([`TransformContext::call_site_default_ns_uri`]). bug-200 / probe
///   D3: a `<template xmlns="http://www.w3.org/1999/XSL/Transform">` pattern
///   predicate answering `element-available('choose')` = TRUE, because inst IS
///   that template element (pattern.c:979 `ctxt->inst = comp->node`) and its
///   own default declaration supplies the XSLT URI. A plain stylesheet has no
///   default in scope → NULL → the lookup fails → false.
/// * a PREFIXED name resolves `xmlXPathNsLookup` against the namespaces on the
///   XPath context — the call-site scope ([`arg_ns_uri`]); unbound → transform
///   failure.
pub(super) struct ElementAvailableFn<'b, 'a> {
    pub(super) ctx: &'b TransformContext<'a>,
}

impl<'b, 'a> XsltFunction for ElementAvailableFn<'b, 'a> {
    fn call(&self, tree: &dyn Tree, _state: &FnState, args: &[Value]) -> Result<Value, EvalError> {
        if args.len() != 1 {
            // functions.c:944-949 — xsltTransformError "element-available() :
            // expects one string arg".
            return Err(self
                .ctx
                .fn_error("element-available() : expects one string arg"));
        }
        // functions.c:950-956 — the arg is converted to a string.
        let arg = args[0].as_string(&|n: NodeRef| tree.string_value(n));
        if self.ctx.lacks_instruction() {
            // functions.c:959-965: there is no instruction yet.
            self.ctx
                .note_fn_log("element-available() : internal error tctxt == NULL");
            return Ok(Value::Bool(false));
        }
        // functions.c:968-981 — split the QName, resolve the namespace.
        let (name, prefix) = split_qname(&arg);
        let ns_uri = match &prefix {
            // functions.c:969-975 — an unprefixed name uses the DEFAULT
            // namespace in scope at inst (`xmlSearchNs(inst->doc, inst,
            // NULL)`): the innermost "" declaration of the installed scope,
            // or NULL when there is none — xsltExtElementLookup(name, NULL)
            // returns NULL (extensions.c:1711) → false (probed E7 for a plain
            // stylesheet; bug-200/D3 for a template carrying xmlns=XSLT).
            None => self.ctx.call_site_default_ns_uri(),
            Some(p) => match arg_ns_uri(self.ctx, p) {
                Some(uri) => Some(uri),
                // functions.c:975-978 — `xsltTransformError` logs and CARRIES ON: NO `ctxt->error`,
                // so `nsURI` stays NULL and `xsltExtElementLookup(name, NULL)` returns NULL
                // (extensions.c:1710-1711) → false (probed E1-E10/U3 for the failing run, our
                // probes 8/11 for the walk).
                None => {
                    self.ctx
                        .note_fn_log(&format!("element-available() : prefix {p} is not bound"));
                    None
                }
            },
        };
        // functions.c:983-987 — the extension-element lookup: the 24 XSLT
        // instruction elements first (transform.c:6396), then the module table.
        // `xsltExtElementLookup` (extensions.c:1706-1724) reads
        // `ctxt->extElements` FIRST and then the module table, which is where a
        // HOST program's `xsltRegisterExtModuleElement` lands. We consult both
        // arms through [`HostExtLookupHook`] (the capi's hook reads the ctx-local
        // table first, then the module registry — the SAME two registries
        // [`TransformContext::host_ext`] dispatches from). `None` (every
        // CLI/library run) leaves the native EXSLT road UNCHANGED.
        let found = match ns_uri.as_deref() {
            Some(uri) if uri == XSLT_NS => XSLT_ELEMENTS.contains(&name.as_str()),
            // An EXSLT element answers element-available() only when it IS one of
            // the module's elements AND the module was registered (the registration
            // hook); with no hook the module's own elements are all on. A name that
            // is not one of the module's elements (a function, or nothing) stays false.
            Some(uri) if crate::extensions::is_exslt_namespace(uri) => {
                (crate::extensions::extras()
                    .lookup_element(uri, &name)
                    .is_some()
                    || self
                        .ctx
                        .host_ext_lookup
                        .as_ref()
                        .is_some_and(|hook| hook(&name, uri)))
                    && self.ctx.ext_registered(&name, uri)
            }
            Some(uri) => {
                crate::extensions::extras()
                    .lookup_element(uri, &name)
                    .is_some()
                    || self
                        .ctx
                        .host_ext_lookup
                        .as_ref()
                        .is_some_and(|hook| hook(&name, uri))
            }
            None => false,
        };
        Ok(Value::Bool(found))
    }
}

/// `xsltFunctionAvailableFunction` (functions.c:1005-1047). The argument is
/// converted to a string, then checked against `xmlXPathFunctionLookupNS`
/// (xpath.c:4893): an unprefixed name resolves in the context's funcHash (the
/// 27 core + the 9 libxslt XSLT functions); a prefixed name resolves in the
/// extension-module table. An unbound prefix logs its pair and falls back to the
/// NULL-namespace lookup.
pub(super) struct FunctionAvailableFn<'b, 'a> {
    pub(super) ctx: &'b TransformContext<'a>,
}

impl<'b, 'a> XsltFunction for FunctionAvailableFn<'b, 'a> {
    fn call(&self, tree: &dyn Tree, _state: &FnState, args: &[Value]) -> Result<Value, EvalError> {
        if args.len() != 1 {
            // functions.c:1010-1015 — xsltTransformError "function-available() :
            // expects one string arg".
            return Err(self
                .ctx
                .fn_error("function-available() : expects one string arg"));
        }
        // functions.c:1016-1022 — the arg is converted to a string.
        let arg = args[0].as_string(&|n: NodeRef| tree.string_value(n));
        // functions.c:1025-1034 — split the QName, resolve the prefix.
        let (name, prefix) = split_qname(&arg);
        let ns_uri = match &prefix {
            None => None,
            Some(p) => match arg_ns_uri(self.ctx, p) {
                Some(uri) => Some(uri),
                // functions.c:1029-1033 — `xsltTransformError` logs and CARRIES ON: NO
                // `ctxt->error`, so `nsURI` stays NULL and the lookup below runs with a NULL
                // namespace — `xmlXPathFunctionLookupNS(ctx, name, NULL)` (xpath.c:3767-3781) walks
                // the STANDARD table and then the funcHash with a NULL sub, which is the SAME
                // answer the unprefixed branch gives (probed F1-F17 for the failing run, our probes
                // 7/10 for the walk).
                None => {
                    self.ctx
                        .note_fn_log(&format!("function-available() : prefix {p} is not bound"));
                    None
                }
            },
        };
        // functions.c:1036-1040 — xmlXPathFunctionLookupNS: unprefixed → the
        // registered funcHash (core + XSLT); prefixed → the module table. The prefixed branch goes
        // through the WHOLE resolver, because libxslt
        // registers libexslt's functions into the same hash (extensions.c:631
        // fills `funcHash` for the EXSLT modules) and our `exsl:node-set` lives
        // on [`CtxtFns`], not in the static extras table.
        let found = match ns_uri.as_deref() {
            None => {
                CORE_FUNCTIONS.contains(&name.as_str()) || XSLT_FUNCTIONS.contains(&name.as_str())
            }
            // A `func:function` DEFINITION is registered into the same
            // funcHash at transform time (functions.c:78
            // `xsltRegisterExtFunction`, filled by `exsltFuncInit` :161), so
            // `function-available()` sees it.
            Some(uri) => {
                CtxtFns::new(self.ctx).lookup(&name, Some(uri)).is_some()
                    || self
                        .ctx
                        .style
                        .func_defs
                        .iter()
                        .any(|d| d.uri == uri && d.name == name)
            }
        };
        Ok(Value::Bool(found))
    }
}

/// `xsltUnparsedEntityURIFunction` (functions.c:575-611). The
/// argument is CONVERTED to a string (functions.c:586-592 — unlike
/// system-property's raw-type check; probed: a node-set arg uses its
/// string-value), then looked up in the **XPath context node's** entity table
/// through [`Document::entity_uri`] (`xmlGetDocEntity`, 2.11.9
/// entities.c:541-563): the entity's system URI when it has one, "" for an
/// undeclared name, an internal or predefined entity (URI NULL), a
/// parameter-entity name (PEs live in the separate `pentities` table, never
/// searched), an empty string, or an external-subset-only entity
/// under standalone="yes".
///
/// WHICH document. libxslt reads `ctxt->context->doc` (functions.c:600), NOT `ctxt->doc` (the
/// input). It is pinned to the input at context creation (transform.c:636) but EVERY road that
/// makes a node the current node re-points it to that node's OWN document and restores it
/// afterwards: apply-templates (transform.c:5094), for-each (:5554), variable and parameter
/// evaluation (variables.c:862), key-table init (keys.c:689) and the XPath node-set filter, i.e.
/// every PREDICATE (libxml2 2.11.9 xpath.c:11647 — "Also set the xpath document in case things like
/// key() are evaluated in the predicate"). So `xpctxt->doc` tracks `xpctxt->node`'s document, which
/// is [`FnState::node`]: a `document('res.xml')` context node answers the LOADED resource's table
/// (probed: the judge answers `res.png` where the input-pinned read answered `input.png`), and the
/// road restores the input's after the loop (p4). The two remaining escapes are unobservable here:
/// a namespace-node context (the C skips the re-point) and a fragment (whose table is empty either
/// way).
pub(super) struct UnparsedEntityUriFn<'b, 'a> {
    pub(super) ctx: &'b TransformContext<'a>,
}

impl<'b, 'a> XsltFunction for UnparsedEntityUriFn<'b, 'a> {
    fn call(&self, tree: &dyn Tree, state: &FnState, args: &[Value]) -> Result<Value, EvalError> {
        if args.len() != 1 {
            // functions.c:579-584 — the ONE registered-function arity site
            // raising xsltGenericError (stderr) instead of xsltTransformError:
            // a pure engine error, so number/@value SWALLOWS it (probe W9 —
            // unlike key()'s arity, functions.c:374-379). Select contexts still
            // fail (probed: 0 and 2 args both fail the transform).
            //
            // The LINE is logged too: `xsltGenericError` writes it through
            // `xsltGenericErrorContext`, so it is a BARE entry with NO `runtime error:` context
            // line and NO state change ([`TransformContext::note_bare_line`]). Answers it FIRST,
            // then the value-of pair. libxml2 sets `ctxt->error = XPATH_INVALID_ARITY` (:583)
            // BEFORE returning, so the FUNC op's value-count check (2.11.9 xpath.c:13197-13199)
            // does NOT trip: there is NO `XPath error : Stack usage error` beside it — unlike
            // libexslt's "cannot write to result tree", which pushes nothing and leaves
            // `ctxt->error` alone.
            self.ctx
                .note_bare_line("unparsed-entity-uri() : expects one string arg");
            return Err(EvalError::InvalidArity);
        }
        // functions.c:586-592 — the arg is converted to a string.
        let arg = args[0].as_string(&|n: NodeRef| tree.string_value(n));
        // functions.c:600-608 — the entity's URI, or "" (str == NULL is
        // unreachable: the conversion always yields a string). The
        // table is the XPATH CONTEXT's document's, not the input's —
        // [`TransformContext::call_site_doc`] answers it: the node's OWN
        // document, EXCEPT a namespace node, which keeps the enclosing road's
        // value (every re-point carries the `cur->type != XML_NAMESPACE_DECL`
        // guard).
        let doc = self.ctx.call_site_doc(state.node);
        let uri = self.ctx.entity_uri_in(doc, &arg);
        Ok(Value::Str(uri.unwrap_or_default()))
    }
}

/// `xsltFormatNumberFunction` (functions.c:619-698) —
/// `format-number(number, pattern[, decimal-format])`. The conversion itself
/// is [`crate::numbers::format_number_conversion`]; this is the CALL
/// SITE: the arity check, the third argument's QName resolution and the
/// decimal-format lookup.
///
/// WHICH FORMAT (functions.c:641/663): the TWO-argument form reads
/// `sheet->decimalFormat` — the PRINCIPAL style's DEFAULT (index 0 of
/// [`Stylesheet::decimal_formats`]). `tctxt->style` is pinned ONCE at context
/// creation (transform.c:635, called from :5871) and never swapped per
/// template, so a template running out of an IMPORT still reads the
/// principal's default — [`TransformContext::style`] is exactly that style.
///
/// The THIRD argument is cast to a string and split with [`split_qname`]
/// (`xsltSplitQName`, xsltutils.c:803-817: a LEADING ':' does NOT split, the
/// FIRST ':' does, so "a:b:c" → ("b:c", Some("a"))). A prefix resolves with
/// `xmlSearchNs(tctxt->inst->doc, tctxt->inst, prefix)` — the declarations in
/// scope at the INSTRUCTION node, NOT the stylesheet-wide gathered table:
/// probe P25 declares two formats under `urn:t1`/`urn:t2` and the gathered
/// `t` does not reach them ("No namespace found for QName 't:f'"), while P11
/// (bug-205's shape, `newns` on the `<xsl:template>`) and P26 (`newns`/`t` on
/// the literal `<o>`) both resolve. [`TransformContext::ns_scope`] IS that
/// list — [`Self::with_ns_scope`] installs it at every evaluation site.
///
/// The lookup is chain-aware ([`Stylesheet::decimal_format_by_qname`],
/// xslt.c:388-408): probe P14 reaches a format declared in an import, while
/// P15 shows an import's UNNAMED default is not (defaults are per style).
///
/// FAILURE — the two arms differ, and the difference is the CONTROL FLOW:
/// * an unresolvable prefix: "format-number : No namespace found for QName '%s:%s'" (probes
///   P6/P9/P10/P25). functions.c:650-657 LOGS and CARRIES ON — NO `ctxt->error` — so `ncname` is
///   NULL, the lookup is SKIPPED, `formatValues` stays the DEFAULT and the value IS PUSHED
///   ([`TransformContext::note_fn_log`]: the walk goes ON and a later `<xt:document>` writes its
///   file).
/// * a name no declaration answers: "format-number() : undeclared decimal
///   format '%s'". `formatValues` becomes
///   NULL, so nothing is pushed and `xmlXPathEvalExpr` returns NULL — the
///   caller fails a second time (a class-A raiser, [`Self::fn_error`]).
///
/// Both raise `state = XSLT_STATE_ERROR` (xsltutils.c:770-772), so the transform
/// fails either way — the difference is only WHAT the expression answers.
///
/// Every OTHER arity raises `xmlXPathErr(XPATH_INVALID_ARITY)` with NO
/// `xsltTransformError` — a pure engine error (probes P2/P3/P4 →
/// "XPath evaluation returned no result").
pub(super) struct FormatNumberFn<'b, 'a> {
    pub(super) ctx: &'b TransformContext<'a>,
}

impl<'b, 'a> XsltFunction for FormatNumberFn<'b, 'a> {
    fn call(&self, tree: &dyn Tree, _state: &FnState, args: &[Value]) -> Result<Value, EvalError> {
        let sv = |n: NodeRef| tree.string_value(n);
        if self.ctx.lacks_instruction() {
            // functions.c:636: without an instruction the function leaves its arguments on the stack, and
            // libxml2 wants exactly one value there.
            return match args {
                [one] => Ok(one.clone()),
                _ => Err(EvalError::StackError),
            };
        }
        // functions.c:640-673 — case 3 runs FIRST and falls through to case 2,
        // so the format lookup precedes the two conversions. Neither cast has
        // a side effect, so the order is unobservable; the unresolvable-prefix
        // arm carries on with the DEFAULT format exactly like the C does.
        let format_values: &DecimalFormat = match args.len() {
            // functions.c:641 — `formatValues = sheet->decimalFormat`.
            2 => self
                .ctx
                .style
                .decimal_formats
                .first()
                .expect("every style owns a DEFAULT decimal-format (xslt.c:769)"),
            3 => {
                let qname = args[2].as_string(&sv);
                let (ncname, prefix) = split_qname(&qname);
                let mut ns_uri: Option<String> = None;
                let mut skip_lookup = false;
                if let Some(p) = prefix {
                    match self.ctx.call_site_prefix_uri(&p) {
                        // :650-657 — the C LOGS and CARRIES ON (NO `ctxt->error`): `ncname` stays
                        // NULL, the lookup is SKIPPED and `formatValues` stays
                        // `sheet->decimalFormat` (:641), so the value IS pushed.
                        None => {
                            self.ctx.note_fn_log(&format!(
                                "format-number : No namespace found for QName '{p}:{ncname}'"
                            ));
                            skip_lookup = true;
                        }
                        Some(uri) => ns_uri = Some(uri),
                    }
                }
                if skip_lookup {
                    // :641 — the DEFAULT format, exactly the two-argument form.
                    self.ctx
                        .style
                        .decimal_formats
                        .first()
                        .expect("every style owns a DEFAULT decimal-format (xslt.c:769)")
                } else {
                    // :662-669 — chain-aware; NULL → the "undeclared" error, and
                    // NOTHING is pushed there, so the expression really returns
                    // NULL and the site fails (a class-A raiser).
                    match self
                        .ctx
                        .style
                        .decimal_format_by_qname(ns_uri.as_deref(), Some(&ncname))
                    {
                        Some(f) => f,
                        None => {
                            let error = self.ctx.fn_error(&format!(
                                "format-number() : undeclared decimal format '{qname}'"
                            ));
                            // It leaves without a result, which the engine notices
                            // (xpath.c:13197-13199).
                            self.ctx
                                .doc_failures
                                .borrow_mut()
                                .note_engine_line("XPath error : Stack usage error");
                            return Err(error);
                        }
                    }
                }
            }
            // :674-676 — XPATH_INVALID_ARITY only, no xsltTransformError, and raised through a REAL
            // `xmlXPathErr(ctxt, XPATH_INVALID_ARITY)` (:680) — libxslt's ONE such site — so
            // libxml2's table line prints and this is the ENGINE twin.
            _ => return Err(EvalError::EngineInvalidArity),
        };
        // :678-684 — the pattern casts to a string, the number to a number (an
        // empty string or an empty node-set is NaN → `noNumber`).
        let number = args[0].as_number(&sv);
        let format = args[1].as_string(&sv);
        Ok(Value::Str(format_number_conversion(
            format_values,
            &format,
            number,
        )))
    }
}

impl<'a> TransformContext<'a> {
    /// Resolve an ARGUMENT QName's prefix to its URI at the CALL SITE. Two C
    /// helpers land here and agree on the observable behaviour:
    /// * `xmlXPathNsLookup` (xpath.c:5135-5157) for a `key()` name — the magical "xml" prefix first
    ///   (case-sensitive), then the namespaces in scope at the call site. An unresolvable prefix
    ///   yields None — functions.c:466-470 prints "key() : prefix %s is not bound" and the TODO at
    ///   :464-466 asks "Shouldn't we stop here?"; it does NOT, so the caller LOGS the pair
    ///   ([`Self::note_fn_log`], state=ERROR → the run still fails) and carries on with `keyURI =
    ///   NULL`.
    /// * `xmlSearchNs(tctxt->inst->doc, tctxt->inst, prefix)` (tree.c:5743)
    ///   for `format-number()`'s third argument (functions.c:652) — the same
    ///   "xml" special case (tree.c:5669, case-sensitive; "XML"/"Xml" do NOT
    ///   resolve, probe P7 vs the gathered table) and the same in-scope walk.
    ///   Probe P25 pins the difference from the GATHERED table: two formats
    ///   under `urn:t1`/`urn:t2` are unreachable when `t` is not declared at
    ///   the instruction, even though the stylesheet gathers it.
    ///
    /// NO scope installed → NOTHING answers. `xmlXPathNsLookup`
    /// (xpath.c:4014-4024) reads `ctxt->namespaces` and THEN `ctxt->nsHash`;
    /// `nsHash` is ALWAYS NULL here, and the TWO sites that install no
    /// scope both put `namespaces = NULL` on the context:
    /// * the command-line parameter (variables.c:1591-1596 — "There is really
    ///   no in scope namespace for parameters on the command line"), and
    /// * `xsltEvalXPathStringNs` (templates.c:150-152, the `redirect:write`
    ///   @select — "TODO: do we need to propagate the namespaces here ?").
    ///
    /// With the stylesheet's table both would SUCCEED where libxslt fails ("key() : prefix p is not
    /// bound"); the two difftest
    /// cases `own/param-key-pfx` and `own/wselect-key-pfx`
    /// pin it.
    pub(super) fn call_site_prefix_uri(&self, prefix: &str) -> Option<String> {
        if prefix == "xml" {
            return Some(XML_NAMESPACE_URI.to_string());
        }
        if self.in_user_param.get() && safexslt_xpath::mode::fixed() {
            // As for the name of the parameter.
            let mut declared = self.style.namespaces.iter();
            return declared
                .find(|(p, _)| p.as_str() == prefix)
                .map(|(_, uri)| uri.to_string());
        }
        let scope = self.ns_scope.borrow();
        // xmlGetNsList order: innermost declaration first, so the FIRST match
        // wins (probe K8/K11: the call-site href beats the key element's).
        scope
            .as_ref()
            .and_then(|list| list.iter().find(|(p, _)| p == prefix))
            .map(|(_, uri)| uri.clone())
    }

    /// `xmlSearchNs(tctxt->inst->doc, tctxt->inst, NULL)` (tree.c:5743) for an
    /// UNPREFIXED `element-available()` name (functions.c:973): the DEFAULT
    /// namespace declaration in scope at the instruction node — the node's own
    /// declaration first, then each ancestor's, innermost wins. The installed
    /// [`TransformContext::ns_scope`] carries the default as `""`;
    /// with no scope installed (an unwired expression path) the gathered table
    /// stands in and has NO default (xsltGatherNamespaces skips it) → None →
    /// `xsltExtElementLookup(name, NULL)` returns NULL (extensions.c:1711) →
    /// the function answers false.
    pub(super) fn call_site_default_ns_uri(&self) -> Option<String> {
        self.ns_scope.borrow().as_ref().and_then(|scope| {
            scope
                .iter()
                .find(|(p, _)| p.is_empty())
                .map(|(_, uri)| uri.clone())
        })
    }

    /// The prefixes in scope at `node` of the STYLESHEET tree — libxslt's
    /// `xmlGetNsList(doc, inst)` (2.11.9 tree.c:6036-6081): the node's own
    /// declarations first, then each ancestor's, deduplicated by prefix so the
    /// innermost wins. The predefined `xml` namespace is never in the list
    /// (it lives in `doc->oldNs`) — [`Self::call_site_prefix_uri`] special-cases it.
    ///
    /// Built ONCE per node and memoized: libxslt precomputes the list at
    /// COMPILE time (`comp->nsList`, preproc.c:2349) and
    /// `xsltPreCompEval` (transform.c:375) only assigns the pointer per eval,
    /// and the stylesheet tree is read-only during the transform — so the list
    /// for a node never changes between evals of the same instruction.
    pub(super) fn in_scope_prefixes(&self, node: NodeId) -> NsScope {
        if let Some(cached) = self.ns_scope_memo.borrow().get(&node) {
            return Arc::clone(cached);
        }
        let registry = FragmentRegistry {
            frags: &self.fragments,
        };
        let view = TreeSet::new(&*self.style.doc, &registry);
        // Most elements declare nothing: their scope is the parent's.
        if let Some(parent) = view.parent(node)
            && (view.kind(node) != Kind::Element || view.ns_defs(node).is_empty())
        {
            let scope = self.in_scope_prefixes(parent);
            let mut memo = self.ns_scope_memo.borrow_mut();
            memo.insert(node, Arc::clone(&scope));
            return scope;
        }
        let scope = expression_scope(&view, node);
        self.ns_scope_memo
            .borrow_mut()
            .insert(node, Arc::clone(&scope));
        scope
    }

    /// Run `f` with `scope` installed as the namespaces in scope for the
    /// expression — libxslt puts the list on the XPath context for the
    /// duration of the evaluation and restores the caller's afterwards
    /// (transform.c:357-385), so nested calls stack.
    pub(super) fn with_scope<R>(&self, scope: NsScope, f: impl FnOnce() -> R) -> R {
        let old = self.ns_scope.replace(Some(scope));
        let res = f();
        *self.ns_scope.borrow_mut() = old;
        res
    }

    /// Run `f` with the key()-reference namespace scope installed as the
    /// declarations in scope at `inst` — the memoized [`Self::in_scope_prefixes`]
    /// list. Instructions whose compiled entry does NOT carry the list use
    /// this; `xsl:if`/`xsl:when` install the list on their [`CompiledTest`]
    /// and `xsl:value-of` on its [`CompiledValueOf`] directly (libxslt's
    /// precomp `nsList`, preproc.c:2343-2355), so their eval needs no
    /// per-eval lookup.
    pub(super) fn with_ns_scope<R>(&self, inst: NodeId, f: impl FnOnce() -> R) -> R {
        let scope = self.in_scope_prefixes(inst);
        self.with_scope(scope, f)
    }

    /// The [`PrefixResolver`] for an XPath expression evaluated HERE: the
    /// namespaces in scope at the instruction ([`Self::ns_scope`], installed by
    /// [`Self::with_ns_scope`]) and NOTHING else — see [`SiteNs`]. Build it
    /// INSIDE the `with_ns_scope` closure: the scope is frozen into the
    /// resolver at construction.
    pub(super) fn site_ns(&self) -> SiteNs<'_> {
        SiteNs {
            scope: self.ns_scope.borrow().clone(),
            // The transform is the sink for libxml2's own
            // unbound-reference line (xpath.c:13119-13123).
            sink: Some(self),
        }
    }
}
