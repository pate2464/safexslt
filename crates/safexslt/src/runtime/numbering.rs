//! `xsl:number`: collecting the count for each level; the formatting is in `numbers.rs`.

use super::*;

impl<'a> TransformContext<'a> {
    /// `xsltNumber` (transform.c:4597-4641) — the namespace-scope wrapper: :4622-4640 installs
    /// `comp->nsList` (the `xmlGetNsList` of the `xsl:number` element, preproc.c:2349) on the
    /// xpathCtxt around the WHOLE `xsltNumberFormat`, so BOTH the `@value` expression and the
    /// `@count` / `@from` level walks resolve a `key()` reference prefix at the instruction
    /// (probed: the oracle fails on an unbound prefix and prefers the innermost declaration).
    pub(super) fn number(&self, context_node: NodeId, inst: NodeId) -> Result<(), Error> {
        self.with_ns_scope(inst, || self.number_inner(context_node, inst))
    }

    /// `xsltNumberFormat` (numbers.c:769-887), the body [`Self::number`]
    /// runs under the instruction's namespace scope. The format is static
    /// (no `{`) or re-evaluated
    /// as an AVT at `context_node` — the sequence context node (`ctxt->node`,
    /// templates.c:149) with the stylesheet's namespace list (templates.c:339,
    /// the path); an AVT eval failure sets XSLT_STATE_STOPPED
    /// (templates.c:166) → the [`Err`] propagates. The value comes from
    /// `number(<value>)` evaluated at `context_node` ([`number_get_value`] —
    /// an eval failure is NOT a transform failure: nothing is inserted). The
    /// result text is ALWAYS inserted (numbers.c:874 — `xsltCopyTextString`
    /// with noescape=0, even an empty buffer, which serializes to nothing).
    pub(super) fn number_inner(&self, context_node: NodeId, inst: NodeId) -> Result<(), Error> {
        let comp = self
            .numbers
            .get(&inst)
            .ok_or_else(|| Error::Runtime("xsl:number : compilation failed".into()))?;
        // numbers.c:778-794 — the format. format=None ⟺ present WITH '{'
        // (dynamic); the C's has_format==0 early return (:785-786) is
        // unreachable (absent → format=Some(""), static).
        let tokens = match &comp.format {
            Some(f) => tokenize_format(f),
            None => match self.eval_attr_template(inst, "format", Some(XSLT_NS))? {
                // :790-791 — a NULL AVT result inserts NOTHING (but still
                // reaches :874 with the empty buffer — unreachable through
                // eval_attr_template for a present attribute; ported anyway).
                None => return Ok(()),
                Some(f) => tokenize_format(&f),
            },
        };
        let mut out = String::new();
        // :803-861 — value / level.
        if let Some(value) = &comp.value {
            if let Some(number) = self.number_get_value(context_node, value)? {
                insert_numbers(comp, &[number], &tokens, &mut out);
            }
        } else if let Some(level) = &comp.level {
            // The level walks match count/from patterns over the transform's
            // tree view with variables ALLOWED (numbers.c:850 — bug-214).
            let vars = CtxtVars {
                ctx: self,
                base: self.vars_base.get(),
            };
            // The count/from patterns run on the transform's xpathCtxt
            // too (numbers.c:588 → xsltTestCompMatchList), so registered
            // functions inside a count pattern's predicate resolve through it.
            let fns = CtxtFns::new(self);
            let registry = FragmentRegistry {
                frags: &self.fragments,
            };
            let view = TreeSet::new(self.input, &registry);
            let context_size = self.context_size.get();
            let proximity_position = self.proximity_position.get();
            match level.as_str() {
                // :818-831 — max=1; insert iff amount == 1.
                "single" => {
                    let numbers = get_multiple_level_keys(
                        &view,
                        context_node,
                        comp.count_pat.as_deref(),
                        comp.from_pat.as_deref(),
                        Some(&vars),
                        context_size,
                        proximity_position,
                        1,
                        // A KEY step inside count/from resolves through
                        // the transform's key tables.
                        Some(self),
                        Some(&fns),
                    )
                    .map_err(|e| Error::Runtime(format!("{e:?}")))?;
                    if numbers.len() == 1 {
                        insert_numbers(comp, &numbers, &tokens, &mut out);
                    }
                }
                // :832-847 — the 1024-slot array; insert iff amount > 0.
                "multiple" => {
                    let numbers = get_multiple_level_keys(
                        &view,
                        context_node,
                        comp.count_pat.as_deref(),
                        comp.from_pat.as_deref(),
                        Some(&vars),
                        context_size,
                        proximity_position,
                        MAX_NUMBERS,
                        Some(self),
                        Some(&fns),
                    )
                    .map_err(|e| Error::Runtime(format!("{e:?}")))?;
                    if !numbers.is_empty() {
                        insert_numbers(comp, &numbers, &tokens, &mut out);
                    }
                }
                // :848-861 — GetAnyLevel ALWAYS returns exactly one amount
                // (possibly 0 → "0"), so the insert is unconditional.
                "any" => {
                    let numbers = get_any_level_keys(
                        &view,
                        context_node,
                        comp.count_pat.as_deref(),
                        comp.from_pat.as_deref(),
                        Some(&vars),
                        context_size,
                        proximity_position,
                        Some(self),
                        Some(&fns),
                    )
                    .map_err(|e| Error::Runtime(format!("{e:?}")))?;
                    if !numbers.is_empty() {
                        insert_numbers(comp, &numbers, &tokens, &mut out);
                    }
                }
                // Unreachable: the compile-time default (:1499-1505) makes the
                // level always one of the three when @value is absent.
                _ => {}
            }
            // These patterns can use variables, so the next instruction asks anew. Only the first alternative of a
            // pattern does (numbers.c:863-871, `xsltCompMatchClearCache`): the others keep their nodes.
            for pattern in [&comp.count_pat, &comp.from_pat].into_iter().flatten() {
                if let Some(first) = pattern.first() {
                    self.forget(crate::matcher::pattern_key(first));
                }
            }
        }
        // :874 — xsltCopyTextString(ctxt, ctxt->insert, content, 0): ALWAYS,
        // even when nothing was inserted (empty text serializes to nothing;
        // under a cdata-section element an empty string still makes an empty
        // CDATA node → `<![CDATA[]>`).
        let insert = self.insert.get();
        self.push_result_text(insert, &out, false, false);
        Ok(())
    }

    /// `xsltNumberFormatGetValue` (numbers.c:727-758): evaluate
    /// `number(<value>)` with the context node temporarily set to `node`
    /// (:745) — the same semantics as [`eval_expr`] (the caller's
    /// proximity/size as-is, the transform's vars/funcs), under the
    /// `xsl:number` element's namespace scope (transform.c:4633 installs `comp->nsList` around the
    /// whole
    /// `xsltNumberFormat`).
    ///
    /// A COMPILE failure or an XPath-engine eval failure returns `Ok(None)`: the C's
    /// `xmlXPathEvalExpression` NULL leaves amount 0 (:808) and NOTHING is inserted, WITHOUT
    /// stopping the transform (probed V1 unknown function, V8 undefined prefix in a node test —
    /// both OK, empty). The exceptions are the sites that raise `xsltTransformError` themselves
    /// (probed probe1): an UNDEFINED VARIABLE reference, prefixed or not (variables.c:2349-2358 —
    /// W12/W18), key()'s arity (functions.c:374-379 W13/W14) and unbound reference prefix,
    /// generate-id()'s non-node-set arg and arity (:727-731/:745-749 W1/W2), system-property()'s
    /// arity and non-string arg (:849-860 W4/W5/W31), element-available()'s arity (:944-949 W7),
    /// function-available()'s arity (:1010-1015 W8). Each sets state=ERROR (xsltutils.c:762-772),
    /// so the transform FAILS in the end, but it goes on until then and can report more. The
    /// functions raise that state themselves, so nothing is propagated here. The expression is
    /// always a `number(...)` call, so the result is always a number (NaN included); the 0.0 arm
    /// mirrors `obj->floatval` for a non-number object and is defensive.
    pub(super) fn number_get_value(
        &self,
        context_node: NodeId,
        value: &str,
    ) -> Result<Option<f64>, Error> {
        // numbers.c:746 — xmlXPathEvalExpression compiles the
        // synthesized "number(<value>)"; a parse failure raises libxml2's block
        // (probe n01: the expression line + a caret under the ')'), and the
        // amount stays 0 with NOTHING inserted (:808) — the transform continues.
        // The synthesized text contains '(', so the stream gate is a no-op and
        // the hand parser runs directly (streampat.rs doc).
        let synthesized = format!("number({value})");
        let parsed = match parser::parse_located(&synthesized) {
            Ok(p) => p,
            Err(le) => {
                emit_eval_xpath_error(&synthesized, &le);
                return Ok(None);
            }
        };
        match self.eval_expr_kind(context_node, &parsed, compiled_op_depth(&parsed)) {
            Ok(Value::Number(n)) => Ok(Some(n)),
            Ok(_) => Ok(Some(0.0)),
            Err(_) => Ok(None),
        }
    }
}
