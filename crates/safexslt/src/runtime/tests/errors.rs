//! Tests: errors.

use super::*;

#[test]
fn apply_one_template_skips_the_body_on_a_stopped_context() {
    let style = compile(&sheet(
        r#"<xsl:template match="/"><o>hello</o></xsl:template>"#,
    ));
    let input = src("<r/>");
    let ctx = TransformContext::new(&style, &input).unwrap();
    let elem = style.registry.templates[0].elem;
    let body = style.doc.children(elem);
    // xsltInternals.h:1811 — CHECK_STOPPED returns BEFORE the body runs
    // (runtime.rs:7680), so nothing is written and the run still answers Ok.
    ctx.stopped.set(true);
    ctx.apply_one_template(input.root(), body).unwrap();
    let out = ctx.output.borrow();
    assert!(out.children(out.root()).is_empty());
}

#[test]
fn the_live_context_sink_fires_when_a_global_fails() {
    let style = compile(&sheet(
        r#"  <xsl:variable name="g" select="$q:nope"/>
  <xsl:template match="/"><out/></xsl:template>"#,
    ));
    let calls = std::sync::Arc::new(std::sync::Mutex::new(0usize));
    let seen = std::sync::Arc::clone(&calls);
    let sink: LiveContextSink = std::sync::Arc::new(move |_, ctx: &TransformContext<'_>| {
        assert!(ctx.is_stopped());
        *seen.lock().unwrap() += 1;
    });
    let mut doc = src("<r/>");
    let out = apply_stylesheet_with_opts(
        &style,
        &mut doc,
        &[],
        Limits::default(),
        None,
        crate::parse::XSLT_PARSE_OPTIONS,
        false,
        &SecurityPrefs::default(),
        None,
        Some(sink),
        // No host-extension hook on the sink tests.
        None,
        // Nor a lookup hook.
        None,
        // Nor a security hook.
        None,
        // Nor the host-function hooks.
        None,
        None,
        // Nor a host document loader.
        None,
        // Nor the EXSLT registration hook.
        None,
    );
    // A host can read the other global variables afterwards, so it is told at the start and at the end.
    assert!(out.is_err(), "a failing global fails the run");
    assert_eq!(*calls.lock().unwrap(), 2);
}

// The HOST-EXTENSION stop road: a host callback that writes
// `XSLT_STATE_STOPPED` itself (the C's callback returns `void` — the state
// assignment is the ONLY signal, transform.c:2905) must stop the ENGINE. The
// sink fires with the run's OWN context, so this is the shape a real hook
// takes: [`TransformContext::note_host_stopped`] raises the Cell (the walk
// breaks at its stop test) AND the final slot state (the run answers
// `Error::Stopped` through the road — rc 10, empty stdout,
// EMPTY text: libxslt logged nothing, the host wrote the state itself).
#[test]
fn note_host_stopped_stops_the_run() {
    let style = compile(&sheet(
        r#"<xsl:template match="/"><o>hi</o></xsl:template>"#,
    ));
    let sink: LiveContextSink = std::sync::Arc::new(|_, ctx: &TransformContext<'_>| {
        ctx.note_host_stopped();
    });
    let mut doc = src("<r/>");
    let out = apply_stylesheet_with_opts(
        &style,
        &mut doc,
        &[],
        Limits::default(),
        None,
        crate::parse::XSLT_PARSE_OPTIONS,
        false,
        &SecurityPrefs::default(),
        None,
        Some(sink),
        // No host-extension hook — the stop rides the sink.
        None,
        // Nor a lookup hook.
        None,
        // Nor a security hook.
        None,
        // Nor the host-function hooks.
        None,
        None,
        // Nor a host document loader.
        None,
        // Nor the EXSLT registration hook.
        None,
    );
    match out {
        Err(Error::Stopped(text)) => assert!(text.is_empty()),
        other => panic!("the run must answer Error::Stopped, got {other:?}"),
    }
}

#[test]
fn non_node_set_select_is_a_stopped_site() {
    // :4903-4908 — "did not evaluate to a node set" is logged AND :4906 raises `ctxt->state =
    // XSLT_STATE_STOPPED`, so this code reports it as `Error::Stopped` with libxslt's own text
    // (xsltproc exits 10, xsltproc.c:393-394) instead of a plain Runtime error (rc 9). The site is
    // a LOG entry now, so the run arm prints the WHOLE log: the `runtime error:` context line of
    // `inst` (the C passes it, transform.c:4904) rides in front, and the format string's trailing
    // `\n` is stripped. BYTE-MATCHES.
    let xsl =
        sheet(r#"  <xsl:template match="/"><xsl:apply-templates select="1"/></xsl:template>"#);
    match run(&xsl, "<doc/>") {
        Err(Error::Stopped(text)) => assert_eq!(
            text,
            "runtime error: element apply-templates\n\
                 The 'select' expression did not evaluate to a node set."
        ),
        other => panic!("expected the STOPPED site, got {other:?}"),
    }
}

#[test]
fn runaway_recursion_is_stopped_at_max_depth_not_crashed() {
    // transform.c:2360 stops a runaway `xsl:apply-templates` at
    // xsltMaxDepth = 3000 (transform.c:72). The check is ported
    // (apply_sequence_constructor), but reaching it needs stack: a Rust
    // frame per level costs far more than libxslt's C frame, so on the
    // default thread stack the run dies with STATUS_STACK_OVERFLOW instead
    // of erroring. `transform` runs the pipeline on a 64 MiB thread
    // (lib.rs TRANSFORM_STACK), which is what makes this test pass — go
    // through `transform`, not `apply_stylesheet`, to cover that.
    let xsl =
        sheet(r#"  <xsl:template match="/"><xsl:apply-templates select="."/></xsl:template>"#);
    match crate::transform(xsl.as_bytes(), "rec.xsl", b"<doc/>", "in.xml", &[]) {
        Err(e) => {
            // The STOPPED state carries libxslt's EXACT
            // sequence-constructor text (transform.c:2362-2367) — sxsltproc
            // prints it and exits 10 (xsltproc.c:393-394). The site
            // is a LOG entry, so the `runtime error:` context line of the
            // sequence constructor's FIRST node comes first and the message's
            // trailing \n is stripped (`strip_eol`).
            assert!(matches!(e, Error::Stopped(_)), "got {e:?}");
            let msg = e.to_string();
            assert!(
                msg.starts_with(
                    "runtime error: file rec.xsl line 3 element apply-templates\n\
                         xsltApplySequenceConstructor: A potential infinite template \
                         recursion was detected.\n"
                ),
                "{msg}"
            );
            assert!(msg.ends_with("(currently set to 3000)."), "{msg}");
        }
        Ok(out) => {
            panic!(
                "expected the depth guard to stop the run, got {} bytes",
                out.len()
            )
        }
    }
}

#[test]
fn the_stack_guard_stops_a_runaway_before_the_worker_stack_overflows() {
    // The count guard fires at `max_depth`, but a Rust frame per level costs far more than
    // libxslt's C frame: with the count set to an unreachable value, a runaway
    // `xsl:apply-templates` outgrows the 64 MiB worker stack before any count fires —
    // STATUS_STACK_OVERFLOW aborts the process instead of erroring (--maxdepth 50000/200000
    // overflow ours; the judge crashes at those values too, so the difftest cannot see the
    // difference). `exhausted()` (stack.rs) must answer the depth-guard error first. The run goes
    // through `transform_with_limits`, the CLI's road, so it rides the worker thread that installs
    // the anchor.
    let xsl =
        sheet(r#"  <xsl:template match="/"><xsl:apply-templates select="."/></xsl:template>"#);
    match crate::transform_with_limits(
        xsl.as_bytes(),
        "rec.xsl",
        b"<doc/>",
        "in.xml",
        &[],
        Limits {
            max_depth: usize::MAX,
            ..Limits::default()
        },
    ) {
        Err(e) => {
            assert!(matches!(e, Error::Stopped(_)), "got {e:?}");
            let msg = e.to_string();
            assert!(
                msg.contains("A potential infinite template recursion was detected."),
                "{msg}"
            );
        }
        Ok(out) => {
            panic!(
                "expected the stack guard to stop the run, got {} bytes",
                out.len()
            )
        }
    }
}

#[test]
fn a_rejection_before_the_depth_guard_keeps_its_place_in_the_log() {
    // The guard is a LOG SITE now, so a `document()` rejection recorded during the globals keeps
    // its own entry AHEAD of it instead of losing to a CLI-side print (the judge answers the loader
    // row, then the guard's pair). A uri `xmlParseURI` rejects — the space in `da ta.xml` — is the
    // REJECTION road (functions.c:296-299); a merely un-loadable one is not recorded.
    let xsl = sheet(
        r#"<xsl:variable name="g" select="document('da ta.xml')"/>
  <xsl:template match="/"><xsl:apply-templates select="."/></xsl:template>"#,
    );
    let style = compile(&xsl);
    let doc = src("<doc/>");
    let mut ctx = TransformContext::new(&style, &doc).unwrap();
    ctx.max_depth = 3;
    ctx.run().unwrap_err();
    let log = ctx.doc_failures.borrow().log.clone();
    assert_eq!(log.len(), 2, "{log:?}");
    assert!(log[0].contains("da ta.xml"), "{log:?}");
    assert!(
        log[1].starts_with("runtime error: element apply-templates\n"),
        "{log:?}"
    );
}

#[test]
fn an_unbound_prefix_logs_libxmls_line_before_the_sites_pair() {
    // The C writes the line AT THE OP, so it lands BEFORE whatever the site the expression belongs
    // to logs — here the FAILING GLOBAL's pair (variables.c:1166-1172). V-global.
    let xsl = sheet(
        r#"  <xsl:variable name="g" select="$q:nope"/>
  <xsl:template match="/"><out/></xsl:template>"#,
    );
    let e = run(&xsl, "<doc/>").unwrap_err();
    let text = e.verbatim();
    let at = text
        .find(UNBOUND_VAR_LINE)
        .unwrap_or_else(|| panic!("the line is missing: {text}"));
    let pair = text
        .find("Evaluating global variable")
        .unwrap_or_else(|| panic!("the pair is missing: {text}"));
    assert!(at < pair, "the op's line comes FIRST: {text}");
    assert!(
        text.contains("Evaluating global variable  var/param being computed failed"),
        "the failing global's text is unchanged: {text}"
    );
}

#[test]
fn a_bound_prefix_logs_the_hook_pair_and_no_unbound_line() {
    // CONTROL: `p` IS declared (`sheet` declares `xmlns:p`), so the reference resolves and the
    // lookup hook answers instead — no `xmlXPathCompOpEval:` line. C-bound-undeclared.
    let xsl =
        sheet(r#"  <xsl:template match="/"><xsl:if test="$p:nope">Y</xsl:if></xsl:template>"#);
    let e = run(&xsl, "<doc/>").unwrap_err();
    let text = e.verbatim();
    assert!(
        !text.contains("xmlXPathCompOpEval:"),
        "a bound prefix logs no unbound line: {text}"
    );
    assert!(
        text.contains("Variable '{urn:p}nope' has not been declared."),
        "the hook's pair is still there: {text}"
    );
}

#[test]
fn an_unbound_function_prefix_logs_the_function_line() {
    // :13172-13176 — the FUNCTION op writes the twin with `function`. The shape is an AVT (an
    // ATTRIBUTE value): `{...}` in element TEXT is literal, so a text chunk never evaluates. F-func
    // / f-func-unknown.
    let xsl = sheet(r#"  <xsl:template match="/"><out a="{zz:nope()}"/></xsl:template>"#);
    let e = run(&xsl, "<doc/>").unwrap_err();
    let text = e.verbatim();
    assert!(
        text.contains("xmlXPathCompOpEval: function nope bound to undefined prefix zz"),
        "the FUNCTION road logs its own line: {text}"
    );
}

#[test]
fn an_unbound_node_test_logs_libxmls_line_before_the_sites_pair() {
    // The C RAISES at the axis op (`XP_ERROR0` -> `xmlXPathErr`), so the line lands BEFORE whatever
    // the site the expression belongs to logs — here the for-each's `Failed to evaluate the
    // 'select' expression` pair. Fe-nodetest.
    let xsl = sheet(
        r#"  <xsl:template match="/"><xsl:for-each select="q:a"><o/></xsl:for-each></xsl:template>"#,
    );
    let e = run(&xsl, "<doc/>").unwrap_err();
    let text = e.verbatim();
    let at = text
        .find(UNBOUND_NODE_TEST_LINE)
        .unwrap_or_else(|| panic!("the line is missing: {text}"));
    let pair = text
        .find("Failed to evaluate the 'select' expression")
        .unwrap_or_else(|| panic!("the pair is missing: {text}"));
    assert!(at < pair, "the raise's line comes FIRST: {text}");
}

#[test]
fn a_multi_step_unbound_node_test_logs_the_line_once() {
    // `xmlXPathErr` reports only the FIRST error (:719-720), and the evaluator unwinds at the first
    // `Err`, so a multi-step expression logs ONE line — no extra once-per-evaluation guard is
    // needed. Fe-two-steps / fe-two-steps-b / fe-union / fe-union-b.
    let xsl = sheet(
        r#"  <xsl:template match="/"><xsl:for-each select="q:a/q:b"><o/></xsl:for-each></xsl:template>"#,
    );
    let e = run(&xsl, "<doc/>").unwrap_err();
    let text = e.verbatim();
    assert_eq!(
        text.matches(UNBOUND_NODE_TEST_LINE).count(),
        1,
        "one line per evaluation: {text}"
    );
}

#[test]
fn a_bound_node_test_answers_empty_and_logs_nothing() {
    // CONTROL: `p` IS declared (`sheet` declares `xmlns:p`), so the node test resolves and the
    // evaluation answers an EMPTY node set — the transform SUCCEEDS, so no error and no line.
    // C-bound.
    let xsl = sheet(
        r#"  <xsl:template match="/"><xsl:for-each select="p:a"><o/></xsl:for-each></xsl:template>"#,
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(text_of(&out), "", "the bound node test answers empty");
}

#[test]
fn an_unbound_node_test_in_a_predicate_logs_the_line() {
    // The predicate is a NESTED evaluation of the SAME expression; the raise still goes through
    // `xmlXPathErr`, so the line is logged. The outer step must MATCH so the predicate runs (`a`
    // from the root is empty). Pred-doc / pred-desc / pred-vo / pred-if.
    let xsl = sheet(
        r#"  <xsl:template match="/"><xsl:for-each select="doc/a[q:b]"><o/></xsl:for-each></xsl:template>"#,
    );
    let e = run(&xsl, "<doc><a>1</a><a>2</a></doc>").unwrap_err();
    let text = e.verbatim();
    assert!(
        text.contains(UNBOUND_NODE_TEST_LINE),
        "the predicate's raise logs the line: {text}"
    );
}

#[test]
fn depth_limit_stops_the_transform() {
    // :2360-2371 — a self-recursive template hits the depth check.
    let xsl =
        sheet(r#"  <xsl:template match="/"><xsl:apply-templates select="."/></xsl:template>"#);
    let style = compile(&xsl);
    let doc = src("<doc/>");
    let mut ctx = TransformContext::new(&style, &doc).unwrap();
    ctx.max_depth = 3;
    assert!(ctx.run().is_err());
}

#[test]
fn unimplemented_instructions_error() {
    // Literal result elements and xsl:for-each are handled elsewhere, and the
    // leading xsl:sort is separate — none errors here any more (see the sort tests below).
    let xsl = sheet(
        r#"  <xsl:template match="/"><xsl:for-each select="doc"><xsl:sort select="."/></xsl:for-each></xsl:template>"#,
    );
    assert!(run(&xsl, "<doc/>").is_ok());
    // xsl:message is IMPLEMENTED, partly (the stderr write, see
    // `message_writes_to_stderr_and_produces_no_nodes`), so it no longer
    // errors: it produces an EMPTY result. A local variable with content is
    // NO LONGER an example either — this code builds the fragment (see the
    // fragment_value_* tests below).
    let xsl2 = sheet(r#"  <xsl:template match="/"><xsl:message>hi</xsl:message></xsl:template>"#);
    let out = run(&xsl2, "<doc/>").unwrap();
    assert_eq!(ser(&out), "");
}

#[test]
fn element_dynamic_unbound_prefix_is_a_runtime_error() {
    // e13: a dynamic name with an undeclared prefix → runtime error.
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><xsl:variable name="v">p:foo</xsl:variable><xsl:element name="{$v}"/></xsl:template>"#,
        "",
    );
    assert!(run(&xsl, "<doc/>").is_err());
}

// ------------------------------------------------------------------
// xsl:message and xsl:apply-imports — the two
// instructions general/bug-156 needs once imported templates match.
// ------------------------------------------------------------------

#[test]
fn a_message_produces_no_result_nodes() {
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out><xsl:message>hi</xsl:message>tail</out></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    // The message goes to the ERROR stream only; the surrounding literal
    // result element is unaffected.
    assert_eq!(ser(&out), "<out>tail</out>\n");
}

#[test]
fn a_message_evaluates_its_content_as_a_sequence_constructor() {
    // xsltEvalTemplateString runs the CONTENT (not an AVT) — a value-of
    // inside contributes its text.
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><xsl:message><xsl:value-of select="'a'"/>b</xsl:message>ok</xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "ok\n");
}

#[test]
fn a_terminating_message_stops_the_transform() {
    // @terminate="yes" → XSLT_STATE_STOPPED (:527): the run fails.
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out><xsl:message terminate="yes">stop</xsl:message></out></xsl:template>"#,
        "",
    );
    assert!(run(&xsl, "<doc/>").is_err());
    // "no" continues, an invalid value is an error.
    let xsl2 = sheet_ns(
        r#"  <xsl:template match="/"><out><xsl:message terminate="no">go</xsl:message></out></xsl:template>"#,
        "",
    );
    let out = run(&xsl2, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<out/>\n");
    let xsl3 = sheet_ns(
        r#"  <xsl:template match="/"><xsl:message terminate="maybe">x</xsl:message></xsl:template>"#,
        "",
    );
    assert!(run(&xsl3, "<doc/>").is_err());
}

#[test]
fn apply_imports_without_a_current_template_rule_is_an_error() {
    // transform.c:4674-4682 — no current rule (xsl:for-each clears it,
    // :5460-5461) → the run fails.
    let dir = attr_scratch("apply-imports-norule");
    std::fs::write(dir.join("inc.xsl"), sheet("")).unwrap();
    std::fs::write(
            dir.join("style.xsl"),
            import_sheet(
                &["inc.xsl"],
                r#"  <xsl:template match="/"><out><xsl:for-each select="foo"><xsl:apply-imports/></xsl:for-each></out></xsl:template>"#,
            ),
        )
        .unwrap();
    assert!(run_attr_scratch(&dir, "<foo/>").is_err());
}

#[test]
fn the_user_param_pair_uses_a_bare_runtime_error_context_line() {
    // p01: node NULL AND ctxt->inst NULL (params evaluate before any
    // instruction) → xsltPrintErrorContext prints the BARE type word
    // (xsltutils.c:726-727), not a file/line/element line.
    assert_eq!(
        crate::compile::error_context_line("runtime error", None, 0, ""),
        "runtime error"
    );
}

#[test]
fn extension_element_without_fallback_errors() {
    // probe C: transform.c:2869-2873 — no fallback → "failed to find
    // extension" (xsltTransformError sets state=ERROR → fatal).
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><ext:e/></xsl:template>"#,
        " xmlns:ext=\"urn:ext\" extension-element-prefixes=\"ext\"",
    );
    assert!(matches!(run(&xsl, "<doc/>"), Err(Error::Runtime(_))));
}

#[test]
fn a_host_ext_hook_error_fails_the_run() {
    // `Some(Err(e))` — the host transform failed; the engine raises `e`
    // (transform.c:2843's error road, the same shape the native miss takes).
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><r><ext:e/></r></xsl:template>"#,
        " xmlns:ext=\"urn:ext\" extension-element-prefixes=\"ext\"",
    );
    let style = compile(&xsl);
    let doc = src("<doc/>");
    let mut ctx = TransformContext::new(&style, &doc).unwrap();
    let hook: HostExtHook =
        Arc::new(|_c, _n, _cur, _href| Some(Err(Error::Runtime("host boom".into()))));
    ctx.host_ext = Some(hook);
    let err = ctx.run().unwrap_err();
    assert!(
        matches!(err, Error::Runtime(ref m) if m == "host boom"),
        "{err}"
    );
}

#[test]
fn unknown_xsl_element_without_fallback_is_not_an_error() {
    // transform.c:2750-2752 — "was not compiled" is xsltGenericError
    // (stderr-only), NOT xsltTransformError: no fallback → success, the
    // element contributes nothing. Contrast extension_element_without_
    // fallback_errors (the extension arm DOES error, :2869-2873).
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><r><xsl:bogus>own text</xsl:bogus></r></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<r/>\n");
}

/// The key-length arm logs the C's OWN pair, and NOTHING else: crypto.c:624 / :720 push the EMPTY
/// STRING, so the XPath evaluation SUCCEEDS and libxslt's `xsl:value-of` never reaches its "XPath
/// evaluation returned no result." arm. our probes (the judge) answers exactly the pair plus `no
/// result for <input>`, rc 10; is the decrypt twin, whose text still says "Encrypt" (the C's
/// copy-paste at :717).
#[test]
fn the_long_key_logs_the_c_s_pair_and_no_site_line_beside_it() {
    for (fn_name, key) in [
        ("crypto:rc4_encrypt", "K".repeat(129)),
        ("crypto:rc4_decrypt", "L".repeat(129)),
    ] {
        let xsl = sheet_ns(
            &format!(
                r#"  <xsl:template match="/"><out><xsl:value-of select="{f}('{k}','data')"/></out></xsl:template>"#,
                f = fn_name,
                k = key,
            ),
            CRYPTO,
        );
        let err = run(&xsl, "<doc/>").unwrap_err();
        // STOPPED, not ERROR: the arm set XSLT_STATE_STOPPED (:623 / :719).
        assert!(matches!(err, Error::Stopped(_)), "{fn_name}: {err:?}");
        let text = err.verbatim();
        assert!(
            text.contains("exsltCryptoRc4EncryptFunction: key size too long or key broken"),
            "{fn_name}: {text}"
        );
        assert!(
            !text.contains("XPath evaluation returned no result."),
            "{fn_name}: {text}"
        );
        // The context line names `ctxt->inst` — the `xsl:value-of` element,
        // exactly what crypto.c:621's `tctxt->inst` hands the handler.
        assert!(text.contains("element value-of"), "{fn_name}: {text}");
    }
}

/// The STOPPED state skips the REST of the body, the way CHECK_STOPPED does (transform.c:2354).
/// Puts an `xsl:message` after the call and the judge prints nothing for it; a `$nope` after the
/// call would log "has not been declared." if the walk went on.
#[test]
fn the_long_key_stops_the_walk_like_check_stopped() {
    let xsl = sheet_ns(
        &format!(
            r#"  <xsl:template match="/"><out><xsl:value-of select="crypto:rc4_encrypt('{k}','data')"/><xsl:value-of select="$nope"/></out></xsl:template>"#,
            k = "K".repeat(129),
        ),
        CRYPTO,
    );
    let err = run(&xsl, "<doc/>").unwrap_err();
    let text = err.verbatim();
    assert!(text.contains("key size too long or key broken"), "{text}");
    assert!(
        !text.contains("has not been declared."),
        "the walk went on past the stop: {text}"
    );
}

// ---- The save-failure road's stderr --------------------------

#[test]
fn a_failed_document_open_answers_the_prefix_and_the_message() {
    // Probed: `href="blk.txt/o.xml"` with blk.txt a FILE. The name parses, so BOTH attempts run
    // (the unescaped one, xmlIO-2.11.9.c:2659-2690, AND the raw one, :2696-2727) and each failed
    // open answers its own `I/O error` line (xmlFileOpenW → xmlIOErr(0, path), :920) BEFORE
    // xsltTransformError's context line and message (transform.c:3839-3842 + xsltutils.c:780). The
    // library tests have no stylesheet URL, so the prefix is name-only.
    //
    // The two lines are raised AT the attempt (stderr), so the
    // MESSAGE carries the prefix and its own text only; the stderr BYTES of
    // this road are unchanged (lines, prefix, message). own/ioerr-doc-recovery
    // and own/ioerr-doc-file-parent check them under `--messages`.
    let blk = tmp_path("ioerr-blk");
    std::fs::write(&blk, b"blocker").unwrap();
    let _guard = FileGuard(blk.clone());
    let href = format!("{blk}/o.xml");
    let xsl = sheet_ns(
        &format!(
            r#"<xsl:template match="/"><r><xt:document href="{href}"><d>d</d></xt:document></r></xsl:template>"#
        ),
        XT,
    );
    let err = run(&xsl, "<doc/>").unwrap_err();
    assert_eq!(
        err.verbatim(),
        format!("runtime error: element document\nxsltDocumentElem: unable to save to {href}"),
        "got {:?}",
        err.verbatim()
    );
}

#[test]
fn a_failed_append_save_carries_the_prefix_and_no_io_line() {
    // transform.c:3826-3835: the append branch's `fopen` is the
    // CRT's, NOT libxml2's, so NO I/O error line rides it — but
    // xsltTransformError still prints the context line before the message
    // (:3839-3842 + xsltutils.c:780).
    let blk = tmp_path("ioerr-app-blk");
    std::fs::write(&blk, b"blocker").unwrap();
    let _guard = FileGuard(blk.clone());
    let href = format!("{blk}/o.xml");
    let xsl = sheet_ns(
        &format!(
            r#"<xsl:template match="/"><r><xt:document href="{href}" append="true"><d>d</d></xt:document></r></xsl:template>"#
        ),
        XT,
    );
    let err = run(&xsl, "<doc/>").unwrap_err();
    assert_eq!(
        err.verbatim(),
        format!("runtime error: element document\nxsltDocumentElem: unable to save to {href}"),
        "got {:?}",
        err.verbatim()
    );
}

// ---- The HOST security hook at the two check sites --------------

#[test]
fn a_host_hook_that_refuses_a_write_fails_the_run_and_writes_nothing() {
    // transform.c:3490-3497 under a HOST block: the hook answers the
    // WRITE_FILE check (security.c:296-306), a 0 is the refusal — the same
    // LOGGED entry + state ERROR the CLI's block raises, the element is
    // SKIPPED (no file at all) and the run ends `Err` (transform.c:6171-
    // 6174 nulls the result). The engine's own block is NOT consulted —
    // libxslt has ONE block.
    let path = tmp_path("sec-hook-refused");
    let _guard = FileGuard(path.clone());
    let xsl = sheet_ns(
        &format!(
            r#"<xsl:template match="/"><r><xt:document href="{path}"><d>d</d></xt:document></r></xsl:template>"#
        ),
        XT,
    );
    let hook: HostSecHook = std::sync::Arc::new(|_slot, _value| Some(0));
    let err = run_sec_hooked(&xsl, "<doc/>", hook).unwrap_err();
    assert!(
        err.verbatim().contains("write rights for"),
        "expected the denial, got {err:?}"
    );
    assert!(
        !std::path::Path::new(&path).exists(),
        "the refused file must NOT be written: {path}"
    );
}

#[test]
fn a_host_hook_that_refuses_a_read_fails_the_run() {
    // documents.c:349-362 — the hook answers the READ_FILE check BEFORE the
    // load: a 0 logs "xsltLoadDocument: read rights for %s denied" (a LOGGED
    // entry, state OK→ERROR, xsltutils.c:770-772) and RETURNS NULL — the
    // caller pushes an EMPTY node-set (functions.c:140-144, the shape)
    // and the walk goes on, so the run fails only at the END. The file
    // EXISTS here, so the refusal is the ONLY reason the run fails.
    let path = tmp_path("sec-hook-read-refused");
    let _guard = FileGuard(path.clone());
    std::fs::write(&path, "<d>d</d>").unwrap();
    let xsl = sheet(&format!(
        r#"<xsl:template match="/"><o><xsl:copy-of select="document('{path}')"/></o></xsl:template>"#
    ));
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let rec = std::sync::Arc::clone(&seen);
    let hook: HostSecHook = std::sync::Arc::new(move |slot, value| {
        rec.lock().unwrap().push((slot, value.to_string()));
        Some(0)
    });
    let out = run_sec_hooked(&xsl, "<doc/>", hook);
    assert_eq!(
        *seen.lock().unwrap(),
        vec![(crate::parse::parser::SecSlot::ReadFile, path.clone())],
        "the hook answered the READ_FILE check on the RAW uri (security.c:424-428)"
    );
    let err = out.unwrap_err();
    assert!(
        err.verbatim().contains("read rights for"),
        "expected the read denial, got {err:?}"
    );
}

#[test]
fn write_prefixed_select_always_fails() {
    // probe 4 A/B/C: evaluation runs with namespaces=NULL (templates.c:150
    // TODO) — even a root-declared matching prefix fails → error.
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><r><redirect:write select="d:a">w</redirect:write></r></xsl:template>"#,
        " xmlns:redirect=\"org.apache.xalan.xslt.extensions.Redirect\" extension-element-prefixes=\"redirect\" xmlns:d=\"urn:d\"",
    );
    assert!(run(&xsl, "<doc xmlns:d=\"urn:d\"><d:a>hi</d:a></doc>").is_err());
}

// ------------------------------------------------------------------
// xsltDocumentElem's SIX `xsltTransformError` warning arms (transform.c:3558 method / :3592
// standalone / :3609 indent / :3626 omit-xml-declaration / :3703 xhtml / :3723 unsupported method).
// The rule: an arm that logs and sets NEITHER `ctxt->error` NOR `XSLT_STATE_STOPPED` must LOG AND
// CARRY ON, so a LATER `<xt:document>` still writes its file. Measures every one against the judge:
// 14 of 16 shapes BYTE-MATCH on rc, stdout, files AND stderr (the two that differ are stderr-only
// on a both-succeed / both-fail case and (not ported)).
// ------------------------------------------------------------------

#[test]
fn an_unsupported_method_logs_its_pair_and_lets_the_walk_continue() {
    // transform.c:3722-3726 — a BOUND prefix whose local part is not
    // xml/html/text/xhtml LOGS "unsupported method (%s)" and `goto error`
    // (:3850-3863, a plain return). The pair only flips `ctxt->state`
    // OK→ERROR (xsltutils.c:770-772), so THIS element writes NO file — but
    // the WALK goes ON and the next element does. probe14 B1: the judge
    // answers rc 9 with `out.xml` on disk while our old immediate `Err`
    // unwind wrote NOTHING (the wrong-output class).
    let self_path = tmp_path("docmethod-bound-self");
    let _self_guard = FileGuard(self_path.clone());
    let child = tmp_path("docmethod-bound-child");
    let _child_guard = FileGuard(child.clone());
    let xsl = sheet_ns(
        &format!(
            r#"<xsl:template match="/"><r><xt:document href="{self_path}" method="p:bar"><d>d</d></xt:document><xt:document href="{child}"><d>d</d></xt:document></r></xsl:template>"#
        ),
        &format!("{XT} xmlns:p=\"urn:p\""),
    );
    let err = run(&xsl, "<doc/>").unwrap_err();
    assert!(
        err.verbatim()
            .contains("xsltDocumentElem: unsupported method (bar)"),
        "expected the dispatch pair, got {err:?}"
    );
    assert!(
        !std::path::Path::new(&self_path).exists(),
        "the failing element must write NOTHING (goto error, :3726)"
    );
    assert!(read_path(&child).contains("<d>d</d>"));
}

#[test]
fn an_invalid_method_logs_its_pair_and_lets_the_walk_continue() {
    // transform.c:3556-3561 — an unprefixed value that is not
    // xml/html/text LOGS "invalid value for method" and CARRIES ON (:3544
    // already NULLed `style->method`, so the element serializes as XML and
    // writes its own file). probe14 A1: the judge answers rc 9 with BOTH
    // files; the old deferral unwound before the next element.
    let own = tmp_path("docmethod-invalid-own");
    let _own_guard = FileGuard(own.clone());
    let child = tmp_path("docmethod-invalid-child");
    let _child_guard = FileGuard(child.clone());
    let xsl = sheet_ns(
        &format!(
            r#"<xsl:template match="/"><r><xt:document href="{own}" method="bar"><d>d</d></xt:document><xt:document href="{child}"><d>d</d></xt:document></r></xsl:template>"#
        ),
        XT,
    );
    let err = run(&xsl, "<doc/>").unwrap_err();
    assert!(
        err.verbatim().contains("invalid value for method: bar"),
        "expected the invalid-value pair, got {err:?}"
    );
    assert_eq!(read_path(&own), "<?xml version=\"1.0\"?>\n<d>d</d>\n");
    assert!(read_path(&child).contains("<d>d</d>"));
}

#[test]
fn an_unsupported_xhtml_method_logs_its_pair_and_lets_the_walk_continue() {
    // transform.c:3702-3710 — "xhtml" LOGS "unsupported method xhtml" and does
    // NOT `goto error`: `ctxt->type = XSLT_OUTPUT_HTML` and
    // `htmlNewDocNoDtD`, so the element RUNS and the save takes the XHTML arm. probe14 D1: the
    // judge answers rc 9 with BOTH
    // files — the html dump AND the later element's.
    let own = tmp_path("docmethod-xhtml-own");
    let _own_guard = FileGuard(own.clone());
    let child = tmp_path("docmethod-xhtml-child");
    let _child_guard = FileGuard(child.clone());
    let xsl = sheet_ns(
        &format!(
            r#"<xsl:template match="/"><r><xt:document href="{own}" method="p:xhtml"><d>d</d></xt:document><xt:document href="{child}"><d>d</d></xt:document></r></xsl:template>"#
        ),
        &format!("{XT} xmlns:p=\"urn:p\""),
    );
    let err = run(&xsl, "<doc/>").unwrap_err();
    assert!(
        err.verbatim()
            .contains("xsltDocumentElem: unsupported method xhtml"),
        "expected the xhtml pair, got {err:?}"
    );
    assert!(read_path(&own).contains("<d>d</d>"));
    assert!(read_path(&child).contains("<d>d</d>"));
}

#[test]
fn the_attribute_pairs_are_logged_before_the_dispatch_pair() {
    // The DISPATCH (transform.c:3684-3727) runs AFTER every
    // attribute read (:3520-3673), so its two pairs come LAST. probe14 J1/K1
    // byte-match the judge's stderr; E1 is the control where the @method pair
    // (:3558, read at :3536) is logged BEFORE @indent's (:3609). The ORDER is
    // the assertion: the C's log keeps every entry in the order it was
    // logged, and `verbatim()` carries the whole log.
    for (name, attrs, first, second) in [
        // E1: an unprefixed bad method (:3558) then a bad indent (:3609).
        (
            "e1",
            r#"method="bar" indent="maybe""#,
            "invalid value for method: bar",
            "invalid value for indent: maybe",
        ),
        // J1: a bad indent (:3609) then the DISPATCH's "unsupported method".
        (
            "j1",
            r#"method="p:bar" indent="maybe""#,
            "invalid value for indent: maybe",
            "xsltDocumentElem: unsupported method (bar)",
        ),
        // K1: the same for the "xhtml" dispatch arm (:3703).
        (
            "k1",
            r#"method="p:xhtml" indent="maybe""#,
            "invalid value for indent: maybe",
            "xsltDocumentElem: unsupported method xhtml",
        ),
    ] {
        let path = tmp_path(&format!("docmethod-order-{name}"));
        let _guard = FileGuard(path.clone());
        let xsl = sheet_ns(
            &format!(
                r#"<xsl:template match="/"><r><xt:document href="{path}" {attrs}><d>d</d></xt:document></r></xsl:template>"#
            ),
            &format!("{XT} xmlns:p=\"urn:p\""),
        );
        let err = run(&xsl, "<doc/>").unwrap_err();
        let text = err.verbatim().to_string();
        let a = text
            .find(first)
            .unwrap_or_else(|| panic!("{name}: {first:?} missing from {text:?}"));
        let b = text
            .find(second)
            .unwrap_or_else(|| panic!("{name}: {second:?} missing from {text:?}"));
        assert!(
            a < b,
            "{name}: {first:?} must be logged before {second:?}, got {text:?}"
        );
    }
}

#[test]
fn failing_href_avt_follows_through_to_not_found() {
    // Probe o01: the runtime-AVT compile failure emits
    // libxml2's block, sets STOPPED SILENTLY (templates.c:166) and hands NULL
    // back, so the @href read is NULL; transform.c:3439-3448 falls through to
    // @file/@href (none here) and the element logs "not found" with its
    // context line (:3459-3462 + xsltutils.c:780). The final state is
    // STOPPED → the winner is reported as Error::Stopped (rc 10). No
    // stylesheet URL in the unit test → the context line is name-only.
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><r><xt:document href="{1+}">d</xt:document></r></xsl:template>"#,
        XT,
    );
    match run(&xsl, "<doc/>") {
        Err(Error::Stopped(text)) => assert_eq!(
            text,
            "runtime error: element document\nxsltDocumentElem: href/URI-Reference not found"
        ),
        other => panic!("expected the STOPPED href error, got {other:?}"),
    }
}

#[test]
fn failing_select_avt_follows_through_to_not_found() {
    // Probe w01: the write arm's @select is an XPath
    // EXPRESSION (transform.c:3419-3438); its compile failure leaves
    // URL = NULL (:3437) and the same fall-through reaches "not found".
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><r><redirect:write select="1+"/></r></xsl:template>"#,
        REDIRECT,
    );
    match run(&xsl, "<doc/>") {
        Err(Error::Stopped(text)) => assert_eq!(
            text,
            "runtime error: element write\nxsltDocumentElem: href/URI-Reference not found"
        ),
        other => panic!("expected the STOPPED href error, got {other:?}"),
    }
}

#[test]
fn stopped_state_nulls_an_ok_run() {
    // transform.c:6171-6174: ANY state != OK nulls the
    // result at the END. A failing runtime-AVT (templates.c:166) sets
    // STOPPED without an Err and the walk completes (numbers.c:790-791
    // inserts nothing), so the net turns the Ok into Error::Stopped("") —
    // rc 10, empty stdout, nothing printed beside "no result for".
    let xsl =
        sheet(r#"<xsl:template match="/"><out><xsl:number format="{1+}"/></out></xsl:template>"#);
    match run(&xsl, "<doc/>") {
        Err(Error::Stopped(text)) => assert_eq!(text, ""),
        other => panic!("expected the empty STOPPED net error, got {other:?}"),
    }
}

#[test]
fn a_failing_avt_skips_a_later_body_entirely() {
    // CHECK_STOPPED (transform.c:2354, the Cell
    // note_silent_stop raises) reads the state templates.c:166 set, so every
    // LATER sequence-constructor entry is SKIPPED: the for-each body's
    // value-of never runs. Without the skip the run would carry the
    // value-of site's text instead of the net's EMPTY one.
    let xsl = sheet(
        r#"<xsl:variable name="v"><a>hi</a></xsl:variable>
<xsl:template match="/"><out><xsl:number format="{1+}"/><xsl:for-each select="//b"><xsl:value-of select="$v//a"/></xsl:for-each></out></xsl:template>"#,
    );
    match run(&xsl, "<doc><b/></doc>") {
        Err(Error::Stopped(text)) => assert_eq!(text, ""),
        other => panic!("expected the empty STOPPED net error, got {other:?}"),
    }
}

#[test]
fn a_failing_serialization_avt_writes_no_file() {
    // transform.c:3745 builds the result through a
    // sequence constructor, which CHECK_STOPPED skips once templates.c:166
    // stopped the state; the EMPTY result writes NOTHING (non-append,
    // xsltutils.c:1748-1749) and the run still fails at the net
    // (transform.c:6173) with rc 10.
    let path = tmp_path("m216f22x-nofile");
    let _guard = FileGuard(path.clone());
    let xsl = sheet_ns(
        &format!(
            r#"<xsl:template match="/"><xt:document href="{path}" version="{{1+}}"><c>c</c></xt:document></xsl:template>"#
        ),
        XT,
    );
    match run(&xsl, "<doc/>") {
        Err(Error::Stopped(text)) => assert_eq!(text, ""),
        other => panic!("expected the empty STOPPED net error, got {other:?}"),
    }
    assert!(
        !std::path::Path::new(&path).exists(),
        "no file may be written under a stopped state"
    );
}

#[test]
fn empty_href_fails_url_computation() {
    // compute_filename("") → None → "URL computation failed for " (probes 7 round 2, 4 round 3).
    // The arm ALSO carries the `runtime error:` context line — xsltTransformError runs
    // xsltPrintErrorContext for EVERY arm that raises here (xsltutils.c:780), and the judge prints
    // it. The test doc carries no URL, so the context line is the name-only form.
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><r><xt:document href="">d</xt:document></r></xsl:template>"#,
        XT,
    );
    match run(&xsl, "<doc/>") {
        Err(Error::Runtime(text)) => assert_eq!(
            text,
            "runtime error: element document\nxsltDocumentElem: URL computation failed for "
        ),
        other => panic!("expected the Runtime URL error, got {other:?}"),
    }
}

#[test]
fn avt_href_unmatched_open_brace_fails() {
    // templates.c:318-322 — the context state goes to ERROR, so
    // xsltApplyStylesheetInternal (transform.c:6173) nulls the result.
    // The arm LOGS and returns instead of unwinding, so the
    // href it accumulated ("…{x.xml") IS still written — the guard removes
    // it. The failure itself is unchanged.
    let written = "../../target/extdoc-ut-{x.xml";
    let _guard = FileGuard(written.to_string());
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><r><xt:document href="../../target/extdoc-ut-{x.xml">d</xt:document></r></xsl:template>"#,
        XT,
    );
    assert!(run(&xsl, "<doc/>").is_err());
}

#[test]
fn avt_href_unmatched_close_brace_fails() {
    // templates.c:364-367 — a stray '}' AFTER a valid
    // expression also fails, even though the scan keeps the earlier text.
    // The arm LOGS and CARRIES ON, so the href the scan
    // accumulated ("…1y}z.xml") IS still written — the guard removes it.
    let written = "../../target/extdoc-ut-1y}z.xml";
    let _guard = FileGuard(written.to_string());
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><r><xt:document href="../../target/extdoc-ut-{1}y}z.xml">d</xt:document></r></xsl:template>"#,
        XT,
    );
    assert!(run(&xsl, "<doc/>").is_err());
}

#[test]
fn avt_href_bad_expression_fails() {
    // probe a3 — the compile of "{1 +}" fails inside the expression, so
    // the transform stops.
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><r><xt:document href="../../target/extdoc-ut-{1 +}x.xml">d</xt:document></r></xsl:template>"#,
        XT,
    );
    assert!(run(&xsl, "<doc/>").is_err());
}

#[test]
fn avt_href_undefined_variable_fails() {
    // probe a4 — an undefined variable is a compile failure here too.
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><r><xt:document href="../../target/extdoc-ut-{$nope}x.xml">d</xt:document></r></xsl:template>"#,
        XT,
    );
    assert!(run(&xsl, "<doc/>").is_err());
}

#[test]
fn avt_failing_expression_in_a_serialization_attribute_fails() {
    // transform.c:3509+ — `version` is read through the same AVT path, so
    // a failing template fails the transform even though the attribute is
    // only fed to the serializer.
    let path = tmp_path("o");
    let _guard = FileGuard(path.clone());
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><r><xt:document href="../../target/extdoc-ut-o.xml" version="{1 +}">d</xt:document></r></xsl:template>"#,
        XT,
    );
    assert!(run(&xsl, "<doc/>").is_err());
}

#[test]
fn invalid_method_standalone_indent_omit_fail() {
    // probes 27/28/31 round 1: the C errors (state=ERROR → FAIL) but still
    // writes the file; we Err without writing — same exit code.
    for (attr, value) in [
        ("method", "bogus"),
        ("standalone", "maybe"),
        ("indent", "maybe"),
        ("omit-xml-declaration", "maybe"),
    ] {
        let path = tmp_path(&format!("bad-{attr}"));
        let _guard = FileGuard(path.clone());
        let xsl = sheet_ns(
            &format!(
                r#"<xsl:template match="/"><r><xt:document href="{path}" {attr}="{value}">d</xt:document></r></xsl:template>"#
            ),
            XT,
        );
        assert!(run(&xsl, "<doc/>").is_err(), "{attr}={value}");
    }
}

#[test]
fn recursive_global_definition_fails() {
    // a references itself → the recursion marker (variables.c:1923) → the
    // expression fails → the transform fails (libxslt: STOPPED).
    let xsl = sheet(
        r#"  <xsl:variable name="a" select="$a"/>
  <xsl:template match="/"><xsl:apply-templates/></xsl:template>"#,
    );
    assert!(run(&xsl, "<doc/>").is_err());
}

#[test]
fn a_duplicate_local_variable_logs_its_pair_and_lets_the_walk_continue() {
    // variables.c:1858-1863 is a LOG-ONLY raiser, NOT a failure: `xsltTransformError` raises the
    // STATE only (xsltutils.c:770-772), `CHECK_STOPPED` tests STOPPED (xsltInternals.h:1811), and
    // the arm `return(0)` — SUCCESS, so the variable is NOT pushed and the walk goes ON. The OLD
    // test asserted `is_err()`, which was the trap: one failing element cannot show
    // unwind-vs-continue. V1/V2 and probe18 W7: the judge answers rc 9, empty stdout and `out.xml`
    // holding the FIRST value; before the fix our `Err` unwind wrote NOTHING.
    //
    // The run STILL fails (the pair raises the state), so the variable is
    // unobservable — the FILE is the pin.
    let child = tmp_path("var-redef");
    let _guard = FileGuard(child.clone());
    let xsl = sheet_ns(
        &format!(
            r#"<xsl:template match="/"><xsl:variable name="v" select="1"/><xsl:variable name="v" select="2"/><xt:document href="{child}"><v><xsl:value-of select="$v"/></v></xt:document></xsl:template>"#
        ),
        XT,
    );
    let err = run(&xsl, "<doc/>").unwrap_err();
    assert!(
        err.verbatim()
            .contains("XSLT-variable: Redefinition of variable 'v'."),
        "expected the redefinition pair, got {err:?}"
    );
    let written = read_path(&child);
    assert!(
        written.contains("<v>1</v>"),
        "the FIRST value must survive and the write AFTER must still happen, \
             got {written:?}"
    );
}

#[test]
fn a_duplicate_local_param_logs_its_pair_and_lets_the_walk_continue() {
    // variables.c:1864-1870, the SAME class on the leading `xsl:param` road (transform.c:3207 →
    // `xsltParseStylesheetParam` → `xsltRegisterVariable(..., 1)`). V5: the judge answers rc 9 +
    // `files=['out.xml']`, our `Err` wrote NOTHING. The node is `comp->inst` — the param element
    // itself — and `self.inst` is NOT set on this road, so the pair goes through
    // [`TransformContext::note_fn_log_at`].
    let child = tmp_path("param-redef");
    let _guard = FileGuard(child.clone());
    let xsl = sheet_ns(
        &format!(
            r#"<xsl:template match="/"><xsl:param name="p" select="1"/><xsl:param name="p" select="2"/><xt:document href="{child}"><p><xsl:value-of select="$p"/></p></xt:document></xsl:template>"#
        ),
        XT,
    );
    let err = run(&xsl, "<doc/>").unwrap_err();
    assert!(
        err.verbatim()
            .contains("XSLT-param: Redefinition of parameter 'p'."),
        "expected the redefinition pair, got {err:?}"
    );
    let written = read_path(&child);
    assert!(
        written.contains("<p>1</p>"),
        "the FIRST value must survive and the write AFTER must still happen, \
             got {written:?}"
    );
}

#[test]
fn a_malformed_param_name_logs_its_pair_and_lets_the_walk_continue() {
    // variables.c:1495-1501 is a LOG-ONLY raiser: `xsltTransformError` raises the STATE OK→ERROR
    // only (xsltutils.c:770-772), the arm sets NEITHER `ctxt->error` NOR `XSLT_STATE_STOPPED`, and
    // it CARRIES ON with the RAW name (brace INCLUDED) and `href` NULL. The walk therefore goes ON
    // and a later `<xt:document>` STILL WRITES ITS FILE: X1 answers rc 9 + `files=['out.xml']` on
    // the judge while our `Err` unwind wrote NOTHING. The run still fails (the pair raises the
    // state), so the name is unobservable — the FILE is the pin.
    //
    // The C passes `node = NULL`, and `ctxt->inst` is NULL on this road
    // (transform.c:6019-6020 runs the params before ANY instruction), so the
    // context line is the BARE `runtime error` (xsltutils.c:726-727).
    let child = tmp_path("m215db5b-malformed");
    let _guard = FileGuard(child.clone());
    let xsl = sheet_ns(
        &format!(
            r#"<xsl:template match="/"><xt:document href="{child}"><d>d</d></xt:document></xsl:template>"#
        ),
        XT,
    );
    let params = [Param::xpath("{foo", "1")];
    let err = run_params(&xsl, "<doc/>", &params).unwrap_err();
    let text = err.verbatim();
    assert!(
        text.contains("runtime error\nuser param : malformed parameter name : {foo"),
        "expected the pair under its BARE context line, got {text:?}"
    );
    let written = read_path(&child);
    assert!(
        written.contains("<d>d</d>"),
        "the write AFTER the logged param must still happen, got {written:?}"
    );
}

#[test]
fn a_repeated_param_logs_its_pair_twice_and_keeps_the_first_value() {
    // A REPEAT `--param` reaches BOTH arms: :1527-1531 from
    // `xmlHashLookup2` and :1660-1665 from `xmlHashAddEntry2`. The C logs at
    // :1530, CARRIES ON through the evaluation, and then `xmlHashAddEntry2`
    // finds the existing entry with `update == 0` (hash.c:417 → :438-446): it
    // returns 0, `xmlHashAddEntry2` turns that into -1, :1662 FREES the new
    // elem and :1663 logs the pair a SECOND time. So the FIRST value survives.
    // probe19 X6/X12: rc 9, the pair TWICE, and `out.xml` holds `<v>1</v>`.
    let child = tmp_path("m215db5b-repeat");
    let _guard = FileGuard(child.clone());
    let xsl = sheet_ns(
        &format!(
            r#"<xsl:param name="a" select="'decl'"/>
<xsl:template match="/"><xt:document href="{child}"><v><xsl:value-of select="$a"/></v></xt:document></xsl:template>"#
        ),
        XT,
    );
    let params = [Param::xpath("a", "1"), Param::xpath("a", "2")];
    let err = run_params(&xsl, "<doc/>", &params).unwrap_err();
    let text = err.verbatim();
    assert_eq!(
        text.matches("Global parameter a already defined").count(),
        2,
        "both arms must log, got {text:?}"
    );
    let written = read_path(&child);
    assert!(
        written.contains("<v>1</v>"),
        "the FIRST value must survive (xmlHashUpdateInternal's update is 0), \
             got {written:?}"
    );
}

#[test]
fn undefined_variable_fails() {
    let xsl =
        sheet(r#"  <xsl:template match="/"><xsl:apply-templates select="$nope"/></xsl:template>"#);
    assert!(run(&xsl, "<doc/>").is_err());
}

#[test]
fn max_vars_check_stops_the_transform() {
    // transform.c:3113 — varsNr >= maxTemplateVars halts. A self-recursive
    // template that pushes a variable each level reaches the limit.
    let xsl = sheet(
        r#"  <xsl:template match="/">
    <xsl:variable name="v" select="1"/>
    <xsl:apply-templates select="."/></xsl:template>"#,
    );
    let style = compile(&xsl);
    let doc = src("<doc/>");
    let mut ctx = TransformContext::new(&style, &doc).unwrap();
    ctx.max_vars = 2;
    let e = ctx.run().unwrap_err();
    // The STOPPED state carries libxslt's EXACT vars-guard
    // text (transform.c:3115-3120) — sxsltproc exits 10. The site
    // is a LOG entry, so `xsltPrintErrorContext`'s line comes FIRST
    // (xsltutils.c:780) and the message's trailing \n is stripped
    // (`strip_eol`), the CLI putting it back when it prints.
    assert!(matches!(e, Error::Stopped(_)), "got {e:?}");
    assert_eq!(
        e.to_string(),
        "runtime error: element variable\n\
             xsltApplyXSLTTemplate: A potential infinite template recursion was detected.\n\
             You can adjust maxTemplateVars (--maxvars) in order to raise the maximum number of \
             variables/params (currently set to 2)."
    );
}

#[test]
fn call_template_missing_template_is_an_error() {
    let xsl =
        sheet(r#"<xsl:template match="/"><xsl:call-template name="missing"/></xsl:template>"#);
    assert!(matches!(run(&xsl, "<doc/>"), Err(Error::Runtime(_))));
}

#[test]
fn recursive_rtf_global_definition_fails() {
    // A (RTF) references b (RTF) and b references a — a cycle
    // through the ON-DEMAND path. The per-global computing marker
    // (variables.c:1073) makes the innermost lookup return None → the
    // transform fails (libxslt: "Recursive definition" → STOPPED). Guards
    // the recursion marker for the RTF direction (the select self-reference
    // is pinned by `recursive_global_definition_fails`).
    let xsl = sheet(
        r#"<xsl:variable name="a"><xsl:value-of select="$b"/></xsl:variable>
<xsl:variable name="b"><xsl:value-of select="$a"/></xsl:variable>
<xsl:template match="/"/>
"#,
    );
    assert!(run(&xsl, "<doc/>").is_err());
}

#[test]
fn xptr_over_reports_the_cascade_raises_for_xinclude() {
    // The `<xi:include xpointer="…">` road evaluates over a FRESH context whose `error` handler is
    // NULL, so libxml2 prints the nine-site family through `xmlGenericError` (error.c:649-651). The
    // raises come back from `xptr_over` so `Ctxt::select` prints them BEFORE the "XPointer
    // evaluation failed" line.
    let doc = src("<root><a n=\"1\">ATXT</a><b>BXT</b></root>");
    // an unknown scheme: the `parser ` channel, no dump block (:1081-1082)
    let (nodes, raises, _) = xptr_over(&doc, "foo(bar)");
    assert!(nodes.is_empty());
    assert_eq!(
        raises.iter().map(XptrRaise::lines).collect::<Vec<_>>(),
        vec![vec!["parser error : unsupported scheme 'foo'"]]
    );
    // CONTROL: a good fragment raises nothing and still selects
    let (nodes, raises, _) = xptr_over(&doc, "xpointer(/root/a)");
    assert_eq!(nodes.len(), 1);
    assert!(raises.is_empty());
}

#[test]
fn copy_attribute_after_children_fails() {
    // xsltShallowCopyAttr (:1173-1178): "Attribute nodes must be added
    // before any child nodes to an element." — xsltTransformError sets
    // state=ERROR → the transform fails (immediate Err). Probed:
    // the oracle raises exactly this message.
    let xsl = sheet(
        r#"  <xsl:template match="@*"><xsl:copy/></xsl:template>
  <xsl:template match="/"><w>t<xsl:apply-templates select="//e/@a"/></w></xsl:template>"#,
    );
    let err = run(&xsl, "<e a=\"v\"/>").unwrap_err();
    assert!(
        err.to_string()
            .contains("Attribute nodes must be added before any child nodes")
    );
}

#[test]
fn copy_attribute_onto_non_element_fails() {
    // The insert point is the result ROOT here → "Cannot add an attribute
    // node to a non-element node." (:1167-1171). Probed: the oracle
    // raises exactly this message.
    let xsl = sheet(
        r#"  <xsl:template match="@*"><xsl:copy/></xsl:template>
  <xsl:template match="/"><xsl:apply-templates select="//e/@a"/></xsl:template>"#,
    );
    let err = run(&xsl, "<e a=\"v\"/>").unwrap_err();
    assert!(
        err.to_string()
            .contains("Cannot add an attribute node to a non-element node")
    );
}

#[test]
fn copy_namespace_node_logs_its_pair_and_non_element_insert() {
    // A non-element insert silently does nothing (:1529-1530 — no error is logged); an element WITH
    // children is the LOG-ONLY class (:1532-1536): the C logs the pair and returns NULL and the
    // WALK goes ON. The old `unwrap_err()` assertion was The trap (probed: the judge answers rc 9 +
    // the later file where our unwind wrote NOTHING).
    let xsl = sheet(r#"  <xsl:template match="doc"/>"#);
    let style = compile(&xsl);
    let input = src("<a xmlns:t=\"urn:t\"/>");
    let ctx = TransformContext::new(&style, &input).unwrap();
    let inst = style.registry.templates[0].elem;
    let a = input.first_child(input.root()).unwrap();
    let ns_t = input.namespace_decl(a, "t").unwrap();
    let root = ctx.output.borrow().root();
    // non-element insert (the result root): nothing happens, no error.
    ctx.insert.set(root);
    ctx.copy_node(ns_t, inst).unwrap();
    assert_eq!(ctx.output.borrow().namespace_declarations(root).len(), 0);
    // element with children: LOG and RETURN — the decl is NOT added, the
    // pair is logged and the state flips OK->ERROR (xsltutils.c:770-772).
    let w = ctx.output.borrow_mut().new_element(root, "w");
    ctx.output.borrow_mut().push_text(w, "x");
    ctx.insert.set(w);
    ctx.copy_node(ns_t, inst).unwrap();
    assert_eq!(ctx.output.borrow().namespace_declarations(w).len(), 0);
    let df = ctx.doc_failures.borrow();
    assert_eq!(df.state, XsltState::Error);
    assert!(
        df.log
            .iter()
            .any(|e| e.contains("Namespace nodes must be added before"))
    );
}

#[test]
fn a_namespace_node_copy_of_after_children_logs_its_pair_and_lets_the_walk_continue() {
    // transform.c:1532-1536: an ns node copied onto an insert that already has children LOGS and
    // RETURNs. The LOG-ONLY class: the pair raises the STATE OK->ERROR only (xsltutils.c:770-772),
    // so the WALK goes ON and a later <xt:document> STILL writes its file. N1/N2: the judge answers
    // rc 9 + files=['out.xml'] + the pair TWICE (the namespace axis returns the declared prefix AND
    // the implicit xml) while our Err unwind wrote NOTHING and dropped the context line. The
    // declaration must be PREFIXED — a default xmlns puts the nodes in a namespace the unprefixed
    // select never matches (the wrong-road trap).
    let child = tmp_path("nsnode-children");
    let _guard = FileGuard(child.clone());
    let xsl = sheet_ns(
        &format!(
            r#"<xsl:template match="/"><out>x<xsl:copy-of select="r/namespace::*"/><xt:document href="{child}"><d>d</d></xt:document></out></xsl:template>"#
        ),
        XT,
    );
    let err = run(&xsl, "<r xmlns:n=\"urn:n\"><a/></r>").unwrap_err();
    assert!(
        err.verbatim().contains(
            "element copy-of\n\
                 Namespace nodes must be added before any child nodes are added to an element."
        ),
        "expected :1532-1536's pair WITH its context line, got {err:?}"
    );
    assert!(
        read_path(&child).contains("<d>d</d>"),
        "the write AFTER the failing copy-of must still happen"
    );
}

#[test]
fn an_attribute_copy_of_onto_an_element_with_children_logs_its_pair_and_lets_the_walk_continue() {
    // transform.c:1173-1177: an attribute copied onto an insert that already has children LOGS and
    // RETURNs (BOTH the copy-of :4452 and the xsl:copy :3967 roads — probe11 A1/A2). The LOG-ONLY
    // class: A1 — the judge answers rc 9 + files=['out.xml'] while our Err unwind wrote NOTHING.
    let child = tmp_path("attrcopy-children");
    let _guard = FileGuard(child.clone());
    let xsl = sheet_ns(
        &format!(
            r#"<xsl:template match="/"><out>x<xsl:copy-of select="r/a/@*"/><xt:document href="{child}"><d>d</d></xt:document></out></xsl:template>"#
        ),
        XT,
    );
    let err = run(&xsl, "<r><a foo=\"v\"/></r>").unwrap_err();
    assert!(
        err.verbatim().contains(
            "element copy-of\n\
                 Attribute nodes must be added before any child nodes to an element."
        ),
        "expected :1173-1177's pair WITH its context line, got {err:?}"
    );
    assert!(
        read_path(&child).contains("<d>d</d>"),
        "the write AFTER the failing copy-of must still happen"
    );
}

#[test]
fn an_attribute_copy_of_onto_a_non_element_logs_its_pair_and_lets_the_walk_continue() {
    // transform.c:1167-1171: the top-level insert is the result ROOT (a non-element), so the
    // attribute copy LOGS and RETURNs. The LOG-ONLY class — A3: the judge answers rc 9 +
    // files=['out.xml'] while our Err unwind wrote NOTHING.
    let child = tmp_path("attrcopy-nonelem");
    let _guard = FileGuard(child.clone());
    let xsl = sheet_ns(
        &format!(
            r#"<xsl:template match="/"><xsl:copy-of select="r/a/@*"/><xt:document href="{child}"><d>d</d></xt:document></xsl:template>"#
        ),
        XT,
    );
    let err = run(&xsl, "<r><a foo=\"v\"/></r>").unwrap_err();
    assert!(
        err.verbatim().contains(
            "element copy-of\n\
                 Cannot add an attribute node to a non-element node."
        ),
        "expected :1167-1171's pair WITH its context line, got {err:?}"
    );
    assert!(
        read_path(&child).contains("<d>d</d>"),
        "the write AFTER the failing copy-of must still happen"
    );
}

#[test]
fn avt_with_no_segments_fails_the_transform() {
    // probe p4/p4b/p5: `}`, `a}b` and `{}` compile but evaluate to NULL →
    // templates.c:810-827 "Failed to evaluate the AVT" → the transform fails.
    for value in ["}", "a}b", "{}"] {
        let xsl = sheet_ns(
            &format!(r#"<xsl:template match="/"><foo a="{value}"/></xsl:template>"#),
            "",
        );
        assert!(run(&xsl, "<doc/>").is_err(), "value {value}");
    }
}

#[test]
fn avt_expression_failure_fails_the_transform() {
    // probe p7/p7b/r1: an undefined function or variable →
    // xsltEvalXPathStringNs sets state=STOPPED → transform.c:6173 nulls the
    // result, even when another segment succeeded.
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><foo a="x{nosuchfn()}y"/></xsl:template>"#,
        "",
    );
    assert!(run(&xsl, "<doc/>").is_err());
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><foo a="{$nope}"/></xsl:template>"#,
        "",
    );
    assert!(run(&xsl, "<doc/>").is_err());
}

#[test]
fn for_each_non_node_set_select_fails() {
    // transform.c:5476 — a scalar select is not a node set → the run fails.
    let xsl = sheet(
        r#"  <xsl:template match="/"><xsl:for-each select="string(doc)"><xsl:value-of select="."/></xsl:for-each></xsl:template>"#,
    );
    assert!(run(&xsl, "<doc/>").is_err());
}

#[test]
fn for_each_failing_select_fails_the_transform() {
    let xsl = sheet(
        r#"  <xsl:template match="/"><xsl:for-each select="$nope"><xsl:value-of select="."/></xsl:for-each></xsl:template>"#,
    );
    assert!(run(&xsl, "<doc/>").is_err());
}

#[test]
fn if_failing_test_fails_the_transform() {
    // transform.c:5342-5345 (XSLT_FAST_IF, DEFINED xsltInternals.h:73) — `res == -1` → `ctxt->state
    // = XSLT_STATE_STOPPED; goto error;` with NOTHING logged (the `error:` label just returns;
    // :5381/:5385 are dead `#else` code), so the result is nulled (transform.c:6173). The failing
    // test raises the EMPTY `Stopped` — libxslt printed nothing here — via `stop_silent`'s
    // no-log-place note, not the old `Runtime` wrap (rc 9). The site itself still logs NOTHING, but
    // the run arm now prints the WHOLE log, and the expression's undeclared `$nope` made the lookup
    // hook log its pair + libxml2's line BEFORE this site (a probe BYTE-MATCHES:
    // exactly those THREE lines, rc 10). The empty text is replaced by the log.
    let xsl = sheet(r#"  <xsl:template match="/"><xsl:if test="$nope">Y</xsl:if></xsl:template>"#);
    match run(&xsl, "<doc/>") {
        Err(Error::Stopped(text)) => {
            assert_eq!(text, hook_pair("if"), "the hook's pair is the whole log")
        }
        other => panic!("expected the STOPPED site, got {other:?}"),
    }
}

#[test]
fn when_failing_test_is_a_stopped_site_with_no_text() {
    // transform.c:5211-5214 (XSLT_FAST_IF) — xsltChoose's `res == -1` arm: the
    // same empty STOPPED as xsl:if (the `#else` arm at :5236 is dead code).
    // `stop_silent`, the no-log-place note. `$nope` is an undeclared
    // variable → `EvalError::UndefinedVariable` → the eval fails.
    // The run arm prints the WHOLE log now, so the hook's pair
    // arrives in its place. The context line names `choose`, NOT `when`:
    // `xsltChoose` evaluates each `when`'s test WITHOUT re-pinning
    // `ctxt->inst` (transform.c:5209-5214), so xsltPrintErrorContext still
    // names the instruction the sequence constructor pinned.
    let xsl = sheet(
        r#"  <xsl:template match="/"><xsl:choose><xsl:when test="$nope">Y</xsl:when></xsl:choose></xsl:template>"#,
    );
    match run(&xsl, "<doc/>") {
        Err(Error::Stopped(text)) => {
            assert_eq!(
                text,
                hook_pair("choose"),
                "the hook's pair is the whole log"
            )
        }
        other => panic!("expected the STOPPED site, got {other:?}"),
    }
}

#[test]
fn choose_stops_at_the_first_non_when_child() {
    // transform.c:5182 — the walk ends at the first child that is not an
    // xsl:when, and :5255 only tests THAT one node: it is a text child
    // here (xsl:text is de-elementised at load), not the otherwise, so
    // nothing is chosen and nothing runs.
    let xsl = sheet(
        r#"  <xsl:template match="/">[<xsl:choose><xsl:when test="false()">A</xsl:when><xsl:text>B</xsl:text><xsl:otherwise>C</xsl:otherwise></xsl:choose>]</xsl:template>"#,
    );
    assert_eq!(text_of(&run(&xsl, "<doc/>").unwrap()), "[]");
}

#[test]
fn choose_without_content_is_an_error() {
    // transform.c:5152-5156 — xsltTransformError → the run fails.
    let xsl = sheet(r#"  <xsl:template match="/"><xsl:choose/></xsl:template>"#);
    assert!(run(&xsl, "<doc/>").is_err());
}

#[test]
fn stray_when_outside_a_choose_fails_the_transform() {
    // preproc.c:1714 xsltWhenComp sets psvi but XSLT_FUNC_WHEN carries no
    // func (preproc.c:359-360) → transform.c:2798-2801 "Unexpected XSLT
    // element 'when'." → xsltTransformError → the run fails.
    let xsl = sheet(
        r#"  <xsl:template match="/"><r><xsl:when test="true()">A</xsl:when></r></xsl:template>"#,
    );
    assert!(run(&xsl, "<doc/>").is_err());
}

#[test]
fn comment_with_double_dash_fails_the_transform() {
    let xsl = sheet(
        r#"  <xsl:template match="/"><root><xsl:comment>--</xsl:comment></root></xsl:template>"#,
    );
    assert!(run(&xsl, "<doc/>").is_err());
}

#[test]
fn comment_with_trailing_dash_fails_the_transform() {
    let xsl = sheet(
        r#"  <xsl:template match="/"><root><xsl:comment>a-</xsl:comment></root></xsl:template>"#,
    );
    assert!(run(&xsl, "<doc/>").is_err());
}

#[test]
fn pi_dynamic_name_with_an_undefined_variable_fails() {
    // `{$nope}` — the AVT expression fails → the name is NULL → the
    // transform fails (probed: "name is missing").
    let xsl = sheet(
        r#"  <xsl:template match="/"><root><xsl:processing-instruction name="{$nope}">x</xsl:processing-instruction></root></xsl:template>"#,
    );
    assert!(run(&xsl, "<doc/>").is_err());
}

#[test]
fn pi_content_with_question_gt_fails() {
    // transform.c:4343 — '?>' within the content is an error.
    let xsl = sheet(
        r#"  <xsl:template match="/"><root><xsl:processing-instruction name="foo">a?>b</xsl:processing-instruction></root></xsl:template>"#,
    );
    assert!(run(&xsl, "<doc/>").is_err());
}

#[test]
fn attribute_dynamic_xmlns_name_is_a_runtime_error() {
    // probe 10 — attributes.c:864-869 (the COMPILE check cannot see it).
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><xsl:variable name="v" select="'xmlns'"/><r><xsl:attribute name="{$v}">v</xsl:attribute></r></xsl:template>"#,
        "",
    );
    assert!(run(&xsl, "<doc/>").is_err());
}

#[test]
fn attribute_after_children_is_a_runtime_error() {
    // probe 15 — attributes.c:823-833.
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><r>x<xsl:attribute name="a">v</xsl:attribute></r></xsl:template>"#,
        "",
    );
    assert!(run(&xsl, "<doc/>").is_err());
}

#[test]
fn attribute_prefixed_dynamic_name_with_a_foreign_binding_is_a_runtime_error() {
    // probe B — the compile read is name-only (sees f:name), the runtime
    // read is XSLT_NAMESPACE (does not) → "name is missing".
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><xsl:variable name="v" select="'a'"/><r><xsl:attribute f:name="{$v}">v</xsl:attribute></r></xsl:template>"#,
        " xmlns:f=\"urn:f\"",
    );
    assert!(run(&xsl, "<doc/>").is_err());
}

#[test]
fn a_failing_copy_of_select_is_a_stopped_site() {
    // transform.c:4503-4506: `res == NULL` (the select's evaluation FAILED) is `ctxt->state =
    // XSLT_STATE_STOPPED;` with NO `xsltTransformError` of its own. The STATE decides the exit code
    // (10, not 9 — probed case 1); before this step the raw XPath error rode out as `Runtime`.
    // `$nope` is an undeclared variable, so `xsltPreCompEval` returns NULL. The TEXT is the run's
    // own error and is The business, so only the variant and the state are locked here.
    let xsl = sheet(
        r#"  <xsl:template match="/"><out><xsl:copy-of select="$nope"/></out></xsl:template>"#,
    );
    match run(&xsl, "<doc/>") {
        Err(Error::Stopped(_)) => {}
        other => panic!("expected the STOPPED site, got {other:?}"),
    }
}

#[test]
fn an_earlier_rejection_loses_to_a_failing_copy_of_select() {
    // The log-ordering half of the site (both probed against the real oracle): the copy-of's
    // failing select is logged by whoever raised it, so the RUN's error is the last entry and an
    // earlier `document()` URI rejection loses. A [`TransformContext::stop_silent`] here would
    // consume the run error's log place and let the rejection win — that is what broke
    // `an_error_after_a_rejected_uri_beats_the_record` when it was first tried.
    let xsl = sheet(
        r#"  <xsl:variable name="g" select="document('da ta.xml')"/>
  <xsl:template match="/"><xsl:copy-of select="$nope"/></xsl:template>"#,
    );
    // The copy-of site logs NOTHING of its own (transform.c:4503-4506), so its `XPath evaluation
    // failed: {e:?}` text — OURS, never libxslt's — is REPLACED by the log, and the earlier
    // rejection is still there in FRONT of it. The judge answers exactly that (the hook's THREE
    // lines under `… element copy-of`, rc 10, and nothing else). The discriminating power this test
    // kept is the ORDER plus the disappearance of our own text.
    match run(&xsl, "<doc/>") {
        Err(Error::Stopped(text)) => {
            assert!(
                text.contains("failed to parse URI 'da ta.xml'"),
                "the earlier rejection must still be logged, got {text:?}"
            );
            assert!(
                text.contains(&format!(
                    "failed to parse URI 'da ta.xml'\n{}",
                    hook_pair("copy-of")
                )),
                "the hook's pair must come AFTER it, got {text:?}"
            );
            assert!(
                !text.contains("XPath evaluation failed"),
                "our own text must be gone, got {text:?}"
            );
        }
        other => panic!("expected the STOPPED site, got {other:?}"),
    }
}

#[test]
fn a_failing_avt_is_a_stopped_site_with_libxlts_own_text() {
    // templates.c:805-830 (`xsltAttrListTemplateProcess`):
    // `xsltEvalAVT` returning NULL logs libxslt's OWN text and only then
    // `goto error`. An earlier change split that NULL into TWO shapes; this test
    // covers the one where an expression RAN and returned NULL, so
    // `xsltEvalXPathStringNs` already set STOPPED (templates.c:166) and
    // `xsltTransformError` does NOT overwrite it (xsltutils.c:770-772) →
    // rc 10. Probe case 2 confirms the oracle reports exactly
    // "Internal error: Failed to evaluate the AVT of attribute 'foo'.".
    //
    // The text now ALSO carries the `runtime error:` context
    // line. templates.c:809-830 raises BOTH NULL shapes of `xsltEvalAVT`
    // through the SAME `xsltTransformError(ctxt, NULL, attr->parent, …)`, so
    // the STOPPED road gets the line the ZERO-SEGMENT road got in
    // This stylesheet is compiled from a STRING, so the doc has
    // NO URL and xsltPrintErrorContext's branch selection (xsltutils.c:715-
    // 727) lands on the name-only branch — `runtime error: element out`; the
    // judge's own file answers the full `file … line … element …` form. The C format string's
    // trailing `\n` is STRIPPED here: [`Error::Stopped`] adds one only when the text is not already
    // newline-terminated (sxsltproc main.rs), so the bytes are unchanged. The run arm prints the
    // WHOLE log, so the lookup hook's pair (raised DURING the AVT's expression,
    // variables.c:2349-2358) comes FIRST under `out`'s own context line, then the site's pair.
    // BYTE-MATCH the judge's FIVE lines.
    let xsl = sheet(r#"  <xsl:template match="/"><out foo="{$nope}">x</out></xsl:template>"#);
    match run(&xsl, "<doc/>") {
        Err(Error::Stopped(text)) => assert_eq!(
            text,
            format!(
                "{}\nruntime error: element out\n\
                     Internal error: Failed to evaluate the AVT of attribute 'foo'.",
                hook_pair("out")
            ),
            "libxslt's own text under its context line (templates.c:817-822)"
        ),
        other => panic!("expected the STOPPED site, got {other:?}"),
    }
    // The namespace form (:812-816) spells the attribute `{href}name`.
    let xsl_ns = sheet_ns(
        r#"<xsl:template match="/"><out d:foo="{$nope}">x</out></xsl:template>"#,
        r#" xmlns:d="urn:d""#,
    );
    match run(&xsl_ns, "<doc/>") {
        Err(Error::Stopped(text)) => assert_eq!(
            text,
            format!(
                "{}\nruntime error: element out\n\
                     Internal error: Failed to evaluate the AVT of attribute '{{urn:d}}foo'.",
                hook_pair("out")
            )
        ),
        other => panic!("expected the STOPPED site, got {other:?}"),
    }
    // TWO expressions, both NULL (probe `two-exprs-fail`): the C's `ret` stays
    // NULL because the empty placeholder between them is `xmlStrcat(NULL, "")`
    // — a NO-OP (xmlstring.c:427-428) — so the site STILL logs. This is what
    // pins [`accum`] over [`concat`] in the text arm of `Avt::eval`.
    let xsl_two =
        sheet(r#"  <xsl:template match="/"><out foo="{$nope}{$nope2}">x</out></xsl:template>"#);
    // The hook fires ONCE PER expression, so TWO pairs precede the site's own (our probes
    // `avt-two-undef` BYTE-MATCHES the judge's SEVEN lines). The placeholder still must not start
    // the accumulator — the site's text is the pair below, once.
    match run(&xsl_two, "<doc/>") {
        Err(Error::Stopped(text)) => assert_eq!(
            text,
            format!(
                "{}\n{}\nruntime error: element out\n\
                     Internal error: Failed to evaluate the AVT of attribute 'foo'.",
                hook_pair("out"),
                hook_pair_for("out", "nope2")
            ),
            "the placeholder must not start the accumulator"
        ),
        other => panic!("expected the STOPPED site, got {other:?}"),
    }
}

#[test]
fn a_zero_segment_avt_is_an_error_site_not_a_stopped_one() {
    // The OTHER NULL shape. `foo="{}"` compiles to ZERO segments (attrvt.c:236-241) and a stray `}`
    // stops the scan (attrvt.c:321-325), so `xsltEvalAVT` never calls `xsltEvalXPathStringNs`: the
    // state is still OK when templates.c:812-822 logs, and `xsltTransformError` raises OK →
    // XSLT_STATE_ERROR (xsltutils.c:770-772) → xsltproc exits **9**, not 10. Probed
    // `empty-template`: oracle rc 9, ours used to answer 10. The TEXT is the STOPPED shape's minus
    // its trailing newline, which [`Error::Runtime`]'s `eprintln!` supplies.
    //
    // The entry now ALSO carries its `runtime error:` context line (templates.c:812-822 passes
    // `attr->parent`, so the line names the element OWNING the attribute). This test's stylesheet
    // is compiled from a STRING, so the doc has NO URL and xsltPrintErrorContext's branch selection
    // (xsltutils.c:715-727) lands on `runtime error: element out`; the judge's own file carries the
    // full `file … line … element …` form. The assertion pins the SHAPE.
    for body in [r#"<out foo="{}">x</out>"#, r#"<out foo="}">x</out>"#] {
        let xsl = sheet(&format!(
            "  <xsl:template match=\"/\">{body}</xsl:template>"
        ));
        match run(&xsl, "<doc/>") {
            Err(Error::Runtime(text)) => {
                assert!(
                        text.ends_with(
                            "element out\nInternal error: Failed to evaluate the AVT of attribute 'foo'."
                        ),
                        "the context line rides in front of libxslt's own text, got {text:?}"
                    );
                assert!(
                    text.starts_with("runtime error:"),
                    "the entry opens with the context line, got {text:?}"
                );
            }
            other => panic!("expected the ERROR site for {body}, got {other:?}"),
        }
    }
}

#[test]
fn a_partial_avt_keeps_the_literals_and_logs_nothing() {
    // attrvt.c:390-399 SKIPS a NULL expression chunk and the loop CARRIES ON, so `ret` is NON-NULL
    // as soon as any literal chunk landed: templates.c:828-830 assigns it and logs NOTHING at the
    // site. The state is still STOPPED (templates.c:166), so the run fails — rc 10. Probed:
    // `literal-first`, `literal-last`, `literal-mid` and `ns-attr-lit` all show the oracle silent
    // at the SITE, where b-2b-3a reported libxslt's message anyway.
    //
    // The SITE still logs nothing, but the walk goes ON under a STOPPED state and the log reaches
    // `apply_stylesheet`'s LAST arm now, so the lookup hook's lines (raised DURING the skipped
    // chunk) are printed. BYTE-MATCH the judge: one pair per expression, rc 10.
    for (body, want) in [
        (r#"<out foo="a{$nope}">x</out>"#, hook_pair("out")),
        (r#"<out foo="{$nope}b">x</out>"#, hook_pair("out")),
        (r#"<out foo="a{$nope}b">x</out>"#, hook_pair("out")),
        (
            r#"<out foo="{$nope}b{$nope2}">x</out>"#,
            format!("{}\n{}", hook_pair("out"), hook_pair_for("out", "nope2")),
        ),
    ] {
        let xsl = sheet(&format!(
            "  <xsl:template match=\"/\">{body}</xsl:template>"
        ));
        match run(&xsl, "<doc/>") {
            Err(Error::Stopped(text)) => assert_eq!(
                text, want,
                "the site logs nothing; the hook's pair is the log, for {body}"
            ),
            other => panic!("expected the silent STOPPED site for {body}, got {other:?}"),
        }
    }
}

#[test]
fn a_working_avt_is_unaffected_by_the_stop_site() {
    // Control for the two tests above: a template that evaluates fine keeps
    // producing output, so the new `map_err` cannot fire on the happy path.
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><out foo="a{'x'}b"><xsl:copy-of select="doc/c"/></out></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc><c>hi</c></doc>").unwrap();
    assert_eq!(ser(&out), "<out foo=\"axb\"><c>hi</c></out>\n");
}

#[test]
fn an_unbound_key_name_prefix_fails_the_transform() {
    // functions.c:462-466 — xmlXPathNsLookup finds nothing, the message is
    // printed and `xsltTransformError` sets state=ERROR (xsltutils.c:770-
    // 772) even though the TODO at :464 asks "Shouldn't we stop here?".
    // The oracle FAILS — and so do we, through the STATE, not through a raise: an earlier change
    // ported the C's carry-on (`keyURI` stays NULL, the walk goes ON), which is why the pair is now
    // logged with its own text instead of the bare prefix.
    let xsl = sheet_ns(
        r#"<xsl:key name="k" match="i" use="@n"/>
  <xsl:template match="/"><r><v><xsl:value-of select="count(key('zz:k','1'))"/></v></r></xsl:template>"#,
        "",
    );
    assert!(run(&xsl, "<r><i n='1'/></r>").is_err());
}

#[test]
fn an_unbound_key_name_prefix_logs_its_pair_and_lets_the_walk_continue() {
    // functions.c:460-466 is the FIFTH LOG-ONLY arm: the TODO at :464-466 asks "Shouldn't we stop
    // here?" and the C does NOT stop, so `keyURI` stays NULL and the WALK GOES ON. 2/4: the judge
    // answers rc 9, empty stdout and files=['out.xml']; an `Err` unwind wrote NOTHING (and logged
    // the bare prefix `q` instead of the pair). The run still fails through the state, so the
    // node-set the lookup answers is unobservable — the FILE is the pin.
    let child = tmp_path("fnlog-key");
    let _guard = FileGuard(child.clone());
    let xsl = sheet_ns(
        &format!(
            r#"<xsl:key name="k" match="i" use="@n"/><xsl:template match="/"><r><xsl:value-of select="key('zz:k','1')"/></r><xt:document href="{child}"><d>d</d></xt:document></xsl:template>"#
        ),
        XT,
    );
    let err = run(&xsl, "<r><i n='1'/></r>").unwrap_err();
    assert!(
        err.verbatim().contains("key() : prefix zz is not bound"),
        "expected the key pair, got {err:?}"
    );
    assert!(
        read_path(&child).contains("<d>d</d>"),
        "the write AFTER the failing key() must still happen"
    );
}

#[test]
fn an_unbound_number_value_key_prefix_fails_the_transform() {
    // functions.c:462-470 → xsltTransformError → state=ERROR (xsltutils.c:
    // 762-772), so number_get_value propagates ONLY TransformError (probe
    // N1: the oracle FAILS, it does not emit an empty amount).
    let xsl = sheet_ns(
        r#"<xsl:key name="k" match="i" use="@n"/>
  <xsl:template match="/"><v><xsl:number value="count(key('zz:k','1'))"/></v></xsl:template>"#,
        "",
    );
    assert!(run(&xsl, "<r><i n='1'/></r>").is_err());
}
