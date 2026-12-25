//! Tests: errors 3.

use super::*;

#[test]
fn a_stopped_state_copies_nothing_through_the_default_rules() {
    // transform.c:1904. The result the default rules would build is nulled by
    // the apply-stylesheet net anyway (transform.c:6173), so this is not
    // observable on stdout — it is observable HERE, and it is what keeps a
    // later walk-time message from printing where libxslt would not.
    assert_eq!(default_walk(true), "");
}

#[test]
fn a_stopped_state_skips_a_called_templates_leading_params() {
    // transform.c:3111 — CHECK_STOPPED returns BEFORE the leading `xsl:param`
    // loop (:3160-3218), so the param's select is never evaluated and its
    // rejected uri is never RECORDED. `process_sequence` has no per-instruction
    // state check (libxslt breaks only at a terminating `xsl:message`,
    // transform.c:2994-3002), so `xsl:call-template` DOES run and reaches
    // `apply_xslt_template` — this is the one side effect the sequence
    // constructor's own guard does not already cover. The run still fails at
    // the net (transform.c:6173) with the EMPTY text.
    assert_eq!(called_param(true), "");
}

// --- The XSLT_STATE machine ----------------------------

// The failing global used by every test below: `<xsl:variable name="g"
// select="$nope"/>`. libxml2 reports `Variable 'nope' has not been declared`
// (variables.c:2349-2358) and `xmlXPathCompiledEval` returns NULL, so
// `xsltEvalGlobalVariable` logs "Evaluating global variable g failed" and
// raises the state (variables.c:1166-1173).

#[test]
fn a_failing_global_ends_the_run_in_the_stopped_state() {
    // variables.c:1173 — the gap an earlier change filed: a FAILING global is
    // XSLT_STATE_STOPPED, so `xsltApplyStylesheetInternal` nulls the result
    // (transform.c:6173) and xsltproc exits 10 (xsltproc.c:393-394), not 9
    // (:391-392, the ERROR-only mapping). difftest cannot see the exit code
    // (both sides fail), so this is the lock.
    let body = concat!(
        r#"<xsl:variable name="g" select="$nope"/>"#,
        r#"<xsl:template match="/"><out>TEXT</out></xsl:template>"#
    );
    let e = run_5("m215b-stop", body).unwrap_err();
    assert!(matches!(e, Error::Stopped(_)), "got {e:?}");
    // The text is the global's own logged failure, not a synthetic stop:
    // xsltTransformError runs BEFORE :1173 raises the state.
    //
    // It carries the site's `runtime error:` context line. The MESSAGE text is now libxslt's OWN:
    // variables.c:1073 replaced `elem->name` with `xsltComputingGlobalVarMarker` (:44) and :1169
    // reads it back on the FAILURE path, so the judge answers `Evaluating global variable
    // var/param being computed failed` — TWO spaces — and beside it the lookup hook's pair +
    // libxml2's `XPath error : Undefined variable` (FIVE lines, BYTE-MATCH). The scratch path is
    // not stable, so the file/line half is not pinned.
    assert!(
        e.verbatim()
            .contains("Variable 'nope' has not been declared.\nXPath error : Undefined variable"),
        "the hook's message and libxml2's line come first, got {}",
        e.verbatim()
    );
    assert!(
        e.verbatim().contains(
            "element variable\nEvaluating global variable  var/param being computed failed"
        ),
        "got {}",
        e.verbatim()
    );
    assert!(
        e.verbatim().starts_with("runtime error: file "),
        "the context line opens the entry, got {}",
        e.verbatim()
    );
    // No output is written: the state nulls the result at the END.
    assert!(!e.verbatim().contains("TEXT"), "got {}", e.verbatim());
}

#[test]
fn a_failing_globals_context_line_names_the_failing_declaration() {
    // variables.c:1166-1172 raises the failing global through
    // `xsltTransformError(ctxt, NULL, comp->inst, …)`: the node is the
    // DECLARING `<xsl:variable>` element ITSELF (not a NULL `inst`, which
    // would fall back to `ctxt->inst`, xsltutils.c:700-701), so
    // xsltPrintErrorContext names THAT element and ITS OWN line
    // (:715-727/780). The line is captured INSIDE [`Self::with_inst`], so a
    // LATER global's failure cannot inherit an earlier global's node.
    //
    // Discriminating power: `ok` on line 3 SUCCEEDS and `g` on line 4 fails, so an implementation
    // that read the wrong declaration would answer `line 3`. Probed `g-line4` (this exact shape —
    // the judge answers `… line 4 element variable`) and a probe (g1 at line 3,
    // g2 at line 4 — one pair per failing global). The scratch stylesheet (`doc_base_scratch`) puts
    // the body on line 3, so the two lines differ.
    let body = concat!(
        r#"<xsl:variable name="ok" select="1"/>"#,
        "\n",
        r#"<xsl:variable name="g" select="$nope"/>"#,
        "\n",
        r#"<xsl:template match="/"><out>TEXT</out></xsl:template>"#,
    );
    let e = run_5("m215b-global-line", body).unwrap_err();
    assert!(matches!(e, Error::Stopped(_)), "got {e:?}");
    // The message is libxslt's own marker text, so the pin is `line 4 element variable` +
    // `Evaluating global variable  var/param being computed failed` (BYTE-MATCH).
    assert!(
        e.verbatim().contains(
            "line 4 element variable\nEvaluating global variable  var/param being computed failed"
        ),
        "the line is the FAILING global's own, got {}",
        e.verbatim()
    );
}

#[test]
fn two_failing_globals_report_one_pair_each() {
    // The failing global is a LOGGED entry, so TWO failing globals print TWO triples, in
    // declaration order: the walk has no state check (variables.c:1345-1353), so `g2` is evaluated
    // after `g1` failed. Before this task the CLI reported only the FIRST global's error. our
    // probes `g-two-failing` / `g-three-failing` (the judge answers SIX lines for two and for a
    // third, succeeding global); difftest case `own/global-marker` is BYTE-MATCH on stderr.
    let body = concat!(
        r#"<xsl:variable name="ok" select="1"/>"#,
        "\n",
        r#"<xsl:variable name="g1" select="$nope1"/>"#,
        "\n",
        r#"<xsl:variable name="g2" select="$nope2"/>"#,
        "\n",
        r#"<xsl:template match="/"><out>TEXT</out></xsl:template>"#,
    );
    let e = run_5("m215cc-two", body).unwrap_err();
    let msg = e.verbatim();
    assert!(matches!(e, Error::Stopped(_)), "got {e:?}");
    assert_eq!(
        msg.matches("has not been declared.").count(),
        2,
        "got {msg}"
    );
    assert_eq!(
        msg.matches("XPath error : Undefined variable").count(),
        2,
        "got {msg}"
    );
    assert_eq!(msg.matches(GLOBAL_FAILURE).count(), 2, "got {msg}");
    // Each triple names ITS OWN declaration: `ok` on line 3 succeeds, so
    // `g1` is line 4 and `g2` line 5.
    assert!(msg.contains("line 4 element variable"), "got {msg}");
    assert!(msg.contains("line 5 element variable"), "got {msg}");
    assert!(!msg.contains("TEXT"), "got {msg}");
}

#[test]
fn the_hooks_pair_and_libxlss_xpath_line_come_before_the_failing_globals_pair() {
    // The ORDER of the three raisers of one failing global:
    //   1. the lookup hook (variables.c:2349-2358), raised DURING the eval,
    //      under the context line of `ctxt->inst` — which
    //      xsltEvaluateGlobalVariable pinned to `comp->inst` at :1105;
    //   2. libxml2's `XPath error : Undefined variable` (2.11.9 xpath.c:
    //      13112 `XP_ERROR0` → :705 `xmlXPathErr` → :610's table entry),
    //      raised because the lookup returned NULL;
    //   3. the site (variables.c:1166-1172), after the eval.
    // Our resolver RAISES instead of returning NULL, so 1 and 2 are logged together at the hook
    // ([`Self::note_undeclared_variable`]) — the judge answers the same order.
    let body = concat!(
        r#"<xsl:variable name="g" select="$nope"/>"#,
        r#"<xsl:template match="/"><out>TEXT</out></xsl:template>"#,
    );
    let e = run_5("m215cc-order", body).unwrap_err();
    let msg = e.verbatim();
    let hook = msg
        .find("Variable 'nope' has not been declared.")
        .unwrap_or_else(|| panic!("the hook's message is missing, got {msg}"));
    let xpath = msg
        .find("XPath error : Undefined variable")
        .unwrap_or_else(|| panic!("libxml2's line is missing, got {msg}"));
    let site = msg
        .find(GLOBAL_FAILURE)
        .unwrap_or_else(|| panic!("{GLOBAL_FAILURE} is missing"));
    assert!(
        hook < xpath && xpath < site,
        "the order is wrong, got {msg}"
    );
    // The hook's context line and the site's are the SAME instruction
    // (`comp->inst`), so the pair repeats verbatim.
    assert_eq!(msg.matches("element variable\n").count(), 2, "got {msg}");
}

#[test]
fn a_rejected_global_and_a_failing_global_log_both_pairs_in_order() {
    // A REJECTION does not fail the global: functions.c: 300-301 pushes an EMPTY node-set and `goto
    // error` without setting `ctxt->error`, so `g` succeeds and the walk reaches `h`. xsltproc
    // prints EVERY logged message, so the rejection is still there, BEFORE `h`'s triple. The old
    // last-wins rule reported only `h`. a probe (the judge answers SEVEN lines);
    // difftest case `own/global-reject-order` is BYTE-MATCH.
    let body = concat!(
        r#"<xsl:variable name="g" select="document('da ta.xml')"/>"#,
        "\n",
        r#"<xsl:variable name="h" select="$nope"/>"#,
        "\n",
        r#"<xsl:template match="/"><out>TEXT</out></xsl:template>"#,
    );
    let e = run_5("m215cc-reject-order", body).unwrap_err();
    let msg = e.verbatim();
    let reject = msg
        .find("document() : failed to parse URI 'da ta.xml'")
        .unwrap_or_else(|| panic!("the rejection is missing, got {msg}"));
    let site = msg
        .find(GLOBAL_FAILURE)
        .unwrap_or_else(|| panic!("{GLOBAL_FAILURE} is missing"));
    assert!(reject < site, "the rejection must come first, got {msg}");
    assert!(
        msg.contains("Variable 'nope' has not been declared."),
        "got {msg}"
    );
    assert!(matches!(e, Error::Stopped(_)), "got {e:?}");
}

#[test]
fn a_failing_global_skips_every_later_sequence_constructor() {
    // CHECK_STOPPED (xsltInternals.h:1811) — the state's effect on the WALK, not just the exit
    // code. The later global's RTF body is skipped, so its message is never logged and the template
    // never runs (transform.c:2354/3324); probed P2's dump has no message entry where g1's body
    // says `<xsl:message>MSG1`.
    let body = concat!(
        r#"<xsl:variable name="g" select="$nope"/>"#,
        r#"<xsl:variable name="h"><xsl:message>MSG1</xsl:message></xsl:variable>"#,
        r#"<xsl:template match="/"><out><xsl:message>MSG2</xsl:message></out></xsl:template>"#,
    );
    let msg = err_3("m215b-skip", body);
    assert!(
        !msg.contains("MSG1") && !msg.contains("MSG2"),
        "a skipped body must log nothing, got {msg}"
    );
}

#[test]
fn a_transform_error_raises_the_state_only_from_ok() {
    // xsltutils.c:770-772 — `if (ctxt->state == XSLT_STATE_OK)
    // ctxt->state = XSLT_STATE_ERROR;`. The handler ALWAYS logs (it never
    // checks the state to decide that), but it refuses to OVERWRITE a non-OK
    // one, so a STOPPED site keeps its state and the exit code stays 10.
    let mut d = DocFailures::default();
    assert_eq!(d.state, XsltState::Ok);
    d.note_transform_error();
    assert_eq!(d.state, XsltState::Error);
    d.note_stop_after_error(); // the variables.c:1166-1173 shape
    assert_eq!(d.state, XsltState::Stopped);
    d.note_transform_error(); // a GENUINE error after the stop
    assert!(d.err_seq > 0, "the error is still LOGGED");
    assert_eq!(
        d.state,
        XsltState::Stopped,
        "but the state is not overwritten"
    );
}

#[test]
fn a_rejected_uri_raises_the_error_state_but_never_overwrites_a_stop() {
    // functions.c:299 raises a rejected uri through `xsltTransformError`, so
    // it follows the same rule. [`DocFailures::forces_failure`] already
    // reported the failure; this keeps the STATE honest so a later STOPPED
    // site still decides the exit code.
    let mut d = DocFailures::default();
    d.note_parse("da ta1.xml", None);
    assert_eq!(d.state, XsltState::Error);
    assert!(d.forces_failure());
    d.note_stop_after_error();
    d.note_parse("da ta2.xml", None);
    assert_eq!(d.state, XsltState::Stopped);
    assert_eq!(d.parse_seq, 2, "both rejections are still logged");
}

#[test]
fn a_rejection_carries_its_context_line_into_the_log() {
    // functions.c:296-299 raises the rejection with `xsltTransformError(tctxt, NULL, NULL, …)`:
    // `node` is NULL, so the handler prints `xsltPrintErrorContext`'s line from `ctxt->inst`
    // (xsltutils.c:700-701) BEFORE the message (:780). The context line and the message travel
    // together as ONE logged entry, so the log and [`DocFailures::parse_error`] carry the identical
    // pair. The judge answers exactly this shape (probed: `runtime error: file … line 3 element
    // variable` + `document() : failed to parse URI '…'`).
    let mut d = DocFailures::default();
    d.note_parse(
        "da ta.xml",
        Some("runtime error: file style.xsl line 3 element variable".to_string()),
    );
    let pair = "runtime error: file style.xsl line 3 element variable\n\
                    document() : failed to parse URI 'da ta.xml'";
    assert_eq!(d.recorded_error(true).unwrap().verbatim(), pair);
    assert_eq!(d.log_text().unwrap(), pair, "the log carries the same pair");
}

#[test]
fn a_refused_write_forces_the_failure_and_names_the_filename() {
    // transform.c:3489-3497: `ret == 0` is logged through
    // `xsltTransformError` ("xsltDocumentElem: write rights for %s denied")
    // and raises the state from OK (xsltutils.c:770-772), so transform.c:
    // 6171-6174 nulls the result and the run fails. `ret < 0` (a FAILED
    // mkdir) logs NOTHING (:3491 — only `ret == 0` prints), so the element is
    // skipped silently and nothing is recorded.
    let mut d = DocFailures::default();
    assert!(!d.forces_failure());
    d.note_write_denied("p1.xml", None);
    assert!(d.forces_failure());
    assert_eq!(d.state, XsltState::Error);
    let e = d
        .recorded_error(true)
        .expect("the denial is the only event");
    assert_eq!(
        e.verbatim(),
        "xsltDocumentElem: write rights for p1.xml denied"
    );
}

#[test]
fn a_zero_segment_avt_records_its_entry_and_forces_the_failure() {
    // templates.c:809-830: `xsltEvalAVT` returning NULL logs
    // libxslt's OWN text and then `goto error`, which only RETURNS. No
    // expression ran, so the state was still OK and `xsltTransformError`
    // raises it to XSLT_STATE_ERROR (xsltutils.c:770-772); transform.c:6171-
    // 6174 nulls the result at the END. The walk goes ON, so the run finishes
    // `Ok` under a non-OK state — the entry must be listed in `forces_failure`
    // beside a refused write, exactly like one.
    let mut d = DocFailures::default();
    assert!(!d.forces_failure());
    // `None` is the no-element shape (the library tests note the
    // site without an owning element), which prints the message alone.
    d.note_avt_error(
        "Internal error: Failed to evaluate the AVT of attribute 'foo'.",
        None,
    );
    assert!(d.forces_failure());
    assert_eq!(d.state, XsltState::Error);
    let e = d
        .recorded_error(true)
        .expect("the AVT site is the only event");
    assert_eq!(
        e.verbatim(),
        "Internal error: Failed to evaluate the AVT of attribute 'foo'."
    );
}

#[test]
fn a_zero_segment_avt_entry_carries_its_context_line_into_the_log() {
    // templates.c:812-822 raises the site through `xsltTransformError(ctxt, NULL, attr->parent,
    // …)`, so xsltPrintErrorContext prints `runtime error: file <url> line <n> element <name>` from
    // the element OWNING the attribute BEFORE the message (xsltutils.c:697/715-727/780). The two
    // travel together as ONE logged entry, and `avt_error()` builds the SAME string, so the
    // reported error and the log cannot drift. Probed `zs-alone`: the judge answers exactly this
    // pair.
    let mut d = DocFailures::default();
    d.note_avt_error(
        "Internal error: Failed to evaluate the AVT of attribute 'foo'.",
        Some("runtime error: file a.xsl line 3 element out".to_string()),
    );
    let e = d
        .recorded_error(true)
        .expect("the AVT site is the only event");
    assert_eq!(
        e.verbatim(),
        "runtime error: file a.xsl line 3 element out\n\
             Internal error: Failed to evaluate the AVT of attribute 'foo'."
    );
    // The LOG carries the same pair, so a sheet with ONE entry prints
    // exactly what it printed before, plus the context line.
    assert_eq!(d.log_text().expect("the entry is logged"), e.verbatim());
}

#[test]
fn an_unexpected_element_entry_forces_the_failure_and_names_the_text() {
    // transform.c:2798-2801: the "Unexpected XSLT element 'param'."
    // site logs through xsltTransformError, which raises the state from OK
    // (xsltutils.c:770-772), and `goto skip_children` (:2802) goes ON, so the
    // run finishes `Ok` under a non-OK state and transform.c:6173-6176 nulls
    // the result at the END. The entry must be listed in `forces_failure`
    // beside a refused write, exactly like one.
    let mut d = DocFailures::default();
    assert!(!d.forces_failure());
    d.note_unexpected(
        Some("runtime error: file style.xsl line 4 element param".to_string()),
        "Unexpected XSLT element 'param'.",
    );
    assert!(d.forces_failure());
    assert_eq!(d.state, XsltState::Error);
    let e = d
        .recorded_error(true)
        .expect("the unexpected entry is the only event");
    assert_eq!(
        e.verbatim(),
        "runtime error: file style.xsl line 4 element param\nUnexpected XSLT element 'param'."
    );
}

#[test]
fn the_log_keeps_every_entry_in_the_order_it_was_logged() {
    // xsltproc prints EVERY message the handler receives, in order;
    // the per-kind fields are LAST-WINS only because the old model reported
    // `_error_log.last_error`. Three entries of three kinds must come out in
    // the order they were noted, joined by the newline the C's own
    // `error(errctx, "%s", str)` calls produce.
    let mut d = DocFailures::default();
    assert!(d.log_text().is_none(), "an empty log reports nothing");
    d.note_unexpected(
        Some("runtime error: element param".to_string()),
        "Unexpected XSLT element 'param'.",
    );
    d.note_parse("da ta.xml", None);
    d.note_write_denied("o1.xml", None);
    assert_eq!(
        d.log_text().unwrap(),
        "runtime error: element param\nUnexpected XSLT element 'param'.\n\
             document() : failed to parse URI 'da ta.xml'\n\
             xsltDocumentElem: write rights for o1.xml denied"
    );
    // The LAST-WINS winner is unchanged by the log: the write is last.
    assert_eq!(
        d.recorded_error(true).unwrap().verbatim(),
        "xsltDocumentElem: write rights for o1.xml denied"
    );
}

#[test]
fn a_message_is_a_log_entry_only_when_it_was_not_printed_at_record_time() {
    // `message()` writes a NON-terminating content to stderr AT RECORD TIME (:10730-10738), so
    // logging it too would print it twice. A TERMINATING message skips that print (:10752-10756)
    // and defers the content to the CLI, so it IS an entry.
    let mut printed = DocFailures::default();
    printed.note_message("MSGTEXT", true);
    assert!(
        printed.log_text().is_none(),
        "a printed message is not an entry"
    );
    assert_eq!(printed.msg.as_deref(), Some("MSGTEXT"));

    let mut deferred = DocFailures::default();
    deferred.note_message("FATAL", false);
    assert_eq!(deferred.log_text().unwrap(), "FATAL");
    assert_eq!(deferred.msg.as_deref(), Some("FATAL"));
}

#[test]
fn log_entry_bytes_gain_only_the_newline_libxslt_would_add() {
    // xsltutils.c:781 hands the handler a format string that ends
    // in `\n`, and :523-524 adds one to a message only when its last byte is
    // not already `\n`. An entry built by `render_entry` never ends in one
    // (`strip_eol`), so it gains a newline; a terminating `xsl:message` whose
    // content already ends in `\n` gains NOTHING.
    assert_eq!(log_entry_bytes("MSG1"), "MSG1\n");
    assert_eq!(log_entry_bytes("MSG1\n"), "MSG1\n");
    assert_eq!(
        log_entry_bytes(
            "runtime error: file s.xsl line 3 element variable\n\
                            document() : failed to parse URI 'da ta.xml'"
        ),
        "runtime error: file s.xsl line 3 element variable\n\
             document() : failed to parse URI 'da ta.xml'\n"
    );
}

#[test]
fn an_unlogged_text_keeps_the_rule_its_own_arm_applied() {
    // The CLI's two arms printed DIFFERENTLY, and `final_report`
    // must reproduce both byte for byte: `Runtime` always gains a newline (an
    // EMPTY text printed a bare line), `Stopped` gains one only when it is
    // non-empty and not already newline-terminated.
    assert_eq!(
        unlogged_stderr(&Error::Runtime("boom".into())).as_deref(),
        Some("boom\n")
    );
    assert_eq!(
        unlogged_stderr(&Error::Runtime(String::new())).as_deref(),
        Some("\n"),
        "the CLI's `eprintln!` printed a bare line for an empty text"
    );
    assert_eq!(
        unlogged_stderr(&Error::Stopped(
            "xsltApplySequenceConstructor: A potential\n\
                                          infinite template recursion was detected.\n"
                .into()
        ))
        .as_deref(),
        Some(
            "xsltApplySequenceConstructor: A potential\n\
                  infinite template recursion was detected.\n"
        ),
        "the depth guard's text already ends in its format string's newline"
    );
    assert_eq!(
        unlogged_stderr(&Error::Stopped(String::new())).as_deref(),
        None
    );
    assert_eq!(
        unlogged_stderr(&Error::Stylesheet("x".into())).as_deref(),
        None
    );
    assert_eq!(
        unlogged_stderr(&Error::XInclude("x".into())).as_deref(),
        None
    );
}

#[test]
fn final_report_settles_the_state_and_leaves_a_logged_text_alone() {
    // `logged` is the ONLY thing the print depends on: a sheet whose
    // entries went to stderr at RECORD time keeps its winner's text for the
    // library and gets no second print, while an EMPTY log still carries the
    // site's own text (the depth guard is that shape today).
    let logged = final_report(Error::Runtime("boom".into()), true, false);
    assert!(matches!(logged, Error::Runtime(ref t) if t == "boom"));
    let stopped = final_report(Error::Runtime("boom".into()), false, true);
    assert!(
        matches!(stopped, Error::Stopped(ref t) if t == "boom"),
        "the FINAL state decides the exit code, whatever the log said"
    );
    let plain = final_report(Error::Runtime("boom".into()), false, false);
    assert!(matches!(plain, Error::Runtime(ref t) if t == "boom"));
    let empty = final_report(Error::Stopped(String::new()), true, true);
    assert!(matches!(empty, Error::Stopped(ref t) if t.is_empty()));
}

#[test]
fn the_write_entry_carries_its_context_line_into_the_log() {
    // The `runtime error:` context line and the denial travel
    // together as ONE logged entry (xsltutils.c:780), so the log holds the
    // joined text and `write_error` builds the SAME string from it.
    let mut d = DocFailures::default();
    d.note_write_denied(
        "o1.xml",
        Some("runtime error: element document".to_string()),
    );
    assert_eq!(
        d.log_text().unwrap(),
        "runtime error: element document\n\
             xsltDocumentElem: write rights for o1.xml denied"
    );
    assert_eq!(
        d.recorded_error(true).unwrap().verbatim(),
        d.log_text().unwrap()
    );
}

#[test]
fn a_refused_write_carries_the_error_context_prefix() {
    // The C's handler prints the `runtime error:` context line
    // BEFORE the message (xsltutils.c:780 → xsltPrintErrorContext), so the two
    // travel together as one logged entry. The prefix is the instruction's
    // file/line/name; without it (the library tests above) the message stands
    // alone, exactly as before.
    let mut d = DocFailures::default();
    d.note_write_denied(
        "p1.xml",
        Some("runtime error: file style.xsl line 5 element document".to_string()),
    );
    let e = d
        .recorded_error(true)
        .expect("the denial is the only event");
    assert_eq!(
        e.verbatim(),
        "runtime error: file style.xsl line 5 element document\nxsltDocumentElem: write rights for p1.xml denied"
    );
}

#[test]
fn a_refused_write_does_not_consume_the_terminating_message_stop() {
    // `stopped` marks the synthetic `xsl:message @terminate="yes"` stop, which
    // libxslt NEVER logs (xsltutils.c:527-528). A refusal IS logged, so it
    // takes its `seq` (like [`DocFailures::note_parse`]) and leaves the flag
    // for the next `note_transform_error` to consume.
    let mut d = DocFailures::default();
    d.note_stopped();
    d.note_write_denied("p1.xml", None);
    assert_eq!(d.write_seq, 1, "the denial is LOGGED, not swallowed");
    d.note_transform_error(); // the stop's own error: NOT logged
    assert_eq!(d.err_seq, 0, "the consume rule still applies");
    assert_eq!(
        d.state,
        XsltState::Stopped,
        "the denial never overwrites a STOPPED state"
    );
}

#[test]
fn a_denial_competes_with_the_message_and_the_run_error_by_order() {
    // The oracle names the LAST logged entry, and a denial is one.
    let mut d = DocFailures::default();
    d.note_write_denied("p1.xml", None);
    d.note_message("MSGTEXT", true);
    assert_eq!(
        d.recorded_error(true).unwrap().verbatim(),
        "MSGTEXT",
        "a LATER message wins"
    );

    let mut later = DocFailures::default();
    later.note_message("MSGTEXT", true);
    later.note_write_denied("p1.xml", None);
    assert!(
        later
            .recorded_error(true)
            .unwrap()
            .verbatim()
            .contains("write rights"),
        "a LATER denial wins over the message"
    );

    // A denial BEFORE the run's own error loses to it: apply_stylesheet notes
    // that error's position before deciding, so nothing recorded is reported
    // and the caller raises the run's error.
    let mut first = DocFailures::default();
    first.note_write_denied("p1.xml", None);
    first.note_transform_error();
    assert!(first.recorded_error(true).is_none());
}

#[test]
fn a_terminating_message_and_a_failing_global_agree_on_the_stopped_state() {
    // The two stop paths must not fight. g0's terminating message raises
    // `stopped` (the log-ordering flag, xsltutils.c:527-528) AND the final
    // state; g1 then FAILS and raises the state again through
    // `note_stop_after_error`. Both end in STOPPED, so the CLI exits 10
    // either way (xsltproc.c:393-394) and neither produces the synthetic
    // `xsl:message : terminate` text an earlier change removed.
    //
    // WHICH text wins is NOT asserted: libxslt names the LAST logged entry
    // and our engine keeps the FIRST global's error, a known
    // divergence.
    let body = concat!(
        r#"<xsl:variable name="g0"><xsl:message terminate="yes">GMSG</xsl:message></xsl:variable>"#,
        r#"<xsl:variable name="g" select="$nope"/>"#,
        r#"<xsl:template match="/"><out/></xsl:template>"#,
    );
    let e = run_5("m215b-both", body).unwrap_err();
    assert!(matches!(e, Error::Stopped(_)), "got {e:?}");
    assert!(
        !e.verbatim().contains("terminate"),
        "the synthetic stop text is gone, got {}",
        e.verbatim()
    );
}

#[test]
fn a_rejection_and_a_run_road_site_reach_the_log_in_order() {
    // The run arm of `apply_stylesheet` takes the WHOLE log, so a rejection logged while the
    // globals ran is printed BEFORE the template's own pair, and the template's site pushes its
    // pair too (`stop_site` is a log site). Before this step the run arm printed the run's error
    // alone and the rejection was never seen on this road. a probe / probe3
    // `t-apply-undef`.
    let xsl = sheet(
        r#"<xsl:variable name="g" select="document('da ta.xml')"/>
<xsl:template match="/"><xsl:apply-templates select="$nope"/></xsl:template>"#,
    );
    match run(&xsl, "<doc/>") {
        Err(Error::Stopped(text)) => {
            assert!(
                text.starts_with(
                    "runtime error: element variable\n\
                                     document() : failed to parse URI 'da ta.xml'\n"
                ),
                "the rejection must come FIRST, got {text:?}"
            );
            assert!(
                text.ends_with(&format!(
                    "{}\nruntime error: element apply-templates\n\
                         Failed to evaluate the 'select' expression.",
                    hook_pair("apply-templates")
                )),
                "the site's pair must come LAST, got {text:?}"
            );
        }
        other => panic!("expected the STOPPED site, got {other:?}"),
    }
}

#[test]
fn a_failing_local_variable_is_a_stopped_site_with_libxlts_text() {
    // variables.c:924-929 — xsltTransformError FIRST (which sets state=ERROR, xsltutils.c:770-772)
    // THEN `ctxt->state = XSLT_STATE_STOPPED`, so the result is nulled at the END
    // (transform.c:6173) and xsltproc exits 10 (xsltproc.c:393-394) instead of 9. difftest cannot
    // see the exit code (both sides fail), so this is the lock. The
    // site is a LOG entry now: the run arm prints the WHOLE log, so the hook's pair comes FIRST and
    // the site's own pair (under the DECLARING `<xsl:variable>`'s context line, variables.c:926
    // `comp->inst`) comes SECOND. BYTE-MATCHES.
    let xsl = sheet(&local_var("v"));
    match run(&xsl, "<doc/>") {
        Err(Error::Stopped(text)) => assert_eq!(
            text,
            format!(
                "{}\nruntime error: element variable\n\
                     Failed to evaluate the expression of variable 'v'.",
                hook_pair("variable")
            )
        ),
        other => panic!("expected the STOPPED site, got {other:?}"),
    }
}

#[test]
fn a_failing_local_variable_names_its_own_variable() {
    // The `%s` is the variable's OWN name (variables.c:928, `variable->name`),
    // not the select's text and not a synthetic stop — two variables in the
    // same template keep their own names. The log now carries the
    // hook's pair in FRONT of it, so the name is pinned by `ends_with`.
    let xsl = sheet(
        r#"<xsl:template match="/"><out><xsl:variable name="first" select="$nope"/><xsl:value-of select="$first"/></out></xsl:template>"#,
    );
    let e = run(&xsl, "<doc/>").unwrap_err();
    assert!(
        e.verbatim()
            .ends_with("Failed to evaluate the expression of variable 'first'."),
        "got {}",
        e.verbatim()
    );
}

#[test]
fn a_failing_with_param_names_the_with_param_element_not_the_call_template() {
    // variables.c:925-928 passes `comp->inst`, the DECLARING element, NOT `ctxt->inst`. A local
    // `<xsl:variable>` has `ctxt->inst` pinned to it by the sequence constructor
    // (transform.c:2781), so the two agree there; but an `<xsl:with-param>` is evaluated from
    // xsltCallTemplate (transform.c:4784), where `ctxt->inst` is still the call-template. The
    // SITE's context line must therefore name the with-param element. The lookup hook
    // (variables.c:2358-2364) uses `ctxt->inst`, so its line STILL names `call-template` — the two
    // differ on purpose. BYTE-MATCHES the judge (hook line `element call-template`, site line
    // `element with-param`, rc 10).
    let xsl = sheet(
        r#"<xsl:template match="/"><xsl:call-template name="t"><xsl:with-param name="p" select="$nope"/></xsl:call-template></xsl:template><xsl:template name="t"><o><xsl:value-of select="$p"/></o></xsl:template>"#,
    );
    match run(&xsl, "<doc/>") {
        Err(Error::Stopped(text)) => assert_eq!(
            text,
            format!(
                "{}\nruntime error: element with-param\n\
                     Failed to evaluate the expression of variable 'p'.",
                hook_pair_for("call-template", "nope")
            )
        ),
        other => panic!("expected the STOPPED site, got {other:?}"),
    }
}

#[test]
fn a_failing_for_each_select_is_a_stopped_site() {
    // transform.c:5486-5488 — the select's evaluation returned NULL: libxslt's
    // own text AND the state. The context line
    // names `inst` (the sequence constructor pins `ctxt->inst`, transform.c:
    // 2761) and the hook's pair precedes it. our probes
    // `t-for-each-undef` BYTE-MATCHES.
    let xsl = sheet(
        r#"<xsl:template match="/"><out><xsl:for-each select="$nope"><o/></xsl:for-each></out></xsl:template>"#,
    );
    match run(&xsl, "<doc/>") {
        Err(Error::Stopped(text)) => assert_eq!(
            text,
            format!(
                "{}\nruntime error: element for-each\n\
                     Failed to evaluate the 'select' expression.",
                hook_pair("for-each")
            )
        ),
        other => panic!("expected the STOPPED site, got {other:?}"),
    }
}

#[test]
fn for_each_non_node_set_select_stays_an_error_like_libxslt() {
    // transform.c:5476-5483 — the ASYMMETRY this code keeps on purpose: the non-node-set arm logs
    // "… does not evaluate to a node set." and `goto error` WITHOUT setting the state, so it stays
    // `Runtime` (rc 9) while apply-templates' twin (:4903-4908) stops. Do not "fix" it. The arm is
    // a LOG entry now, under `inst`'s context line (a probe BYTE-MATCHES: `…
    // line 3 element for-each` + the bare message, rc 9).
    let xsl = sheet(
        r#"<xsl:template match="/"><out><xsl:for-each select="1"><o/></xsl:for-each></out></xsl:template>"#,
    );
    match run(&xsl, "<doc/>") {
        Err(Error::Runtime(text)) => assert_eq!(
            text,
            "runtime error: element for-each\n\
                 The 'select' expression does not evaluate to a node set."
        ),
        other => panic!("expected the ERROR state, got {other:?}"),
    }
}

#[test]
fn a_failing_apply_templates_select_is_a_stopped_site() {
    // transform.c:4916-4918 — our engine unwinds at the first `Err`, so BOTH C arms (the NULL
    // result at :4915 and a non-node-set at :4902) land on the same two Rust arms; the eval-failure
    // arm carries :4917's text. The hook's pair precedes it under `inst`'s context line.
    // BYTE-MATCHES.
    let xsl = sheet(
        r#"<xsl:template match="/"><out><xsl:apply-templates select="$nope"/></out></xsl:template>"#,
    );
    match run(&xsl, "<doc/>") {
        Err(Error::Stopped(text)) => assert_eq!(
            text,
            format!(
                "{}\nruntime error: element apply-templates\n\
                     Failed to evaluate the 'select' expression.",
                hook_pair("apply-templates")
            )
        ),
        other => panic!("expected the STOPPED site, got {other:?}"),
    }
}

#[test]
fn stop_site_raises_the_state_without_taking_a_log_place() {
    // The shape every site above uses: libxslt logs through xsltTransformError
    // FIRST and only THEN sets the state, so the message keeps its `seq` (the
    // caller notes it once the run returns `Err`) and `note_stop_after_error`
    // must NOT consume a second place — unlike `note_stopped`, whose message is
    // never logged (xsltutils.c:527-528).
    let mut d = DocFailures::default();
    let before = d.err_seq;
    d.note_stop_after_error();
    assert_eq!(d.state, XsltState::Stopped);
    assert_eq!(d.err_seq, before, "no log place was taken");
    d.note_transform_error(); // apply_stylesheet notes the run's own error
    assert_eq!(d.state, XsltState::Stopped, "the state is not overwritten");
    assert!(d.err_seq > before, "the logged error still takes its place");
}

#[test]
fn a_silent_stop_leaves_an_earlier_rejection_as_the_last_logged_event() {
    // The NO-LOG-PLACE note `stop_silent` uses
    // (`DocFailures::note_stopped`): libxslt logs NOTHING at the xsl:if site
    // (transform.c:5342-5345), so a rejection logged BEFORE it — `document()`
    // with a uri `xmlParseURI` rejects (a space) — stays the LAST logged event
    // and wins the report. Had the site used `note_stop_after_error`
    // (`stop_site`'s note), the run's error would take a log place, `err_seq`
    // would pass `parse_seq`, and the report would fall back to the EMPTY
    // `Stopped` instead. This locks the note choice (rc stays 10 either way).
    let xsl = sheet(
        r#"<xsl:template match="/"><xsl:variable name="u" select="document('da ta')"/><xsl:if test="$nope">Y</xsl:if></xsl:template>"#,
    );
    match run(&xsl, "<doc/>") {
        Err(Error::Stopped(text)) => assert!(
            text.contains("failed to parse URI 'da ta'"),
            "the earlier rejection must stay the last logged event, got {text:?}"
        ),
        other => panic!("expected the STOPPED site, got {other:?}"),
    }
}

/// A `xsl:param` AFTER a non-param instruction of the same template: the
/// leading-param loop stops at the `xsl:if`, so the param reaches the
/// sequence constructor and the run FAILS (transform.c:2798-2800).
#[test]
fn param_after_an_instruction_of_the_same_template_fails_the_run() {
    let xsl = sheet(
        r#"  <xsl:template match="doc"><xsl:if test="true()">A</xsl:if><xsl:param name="p" select="'P'"/><xsl:value-of select="$p"/></xsl:template>"#,
    );
    assert!(run(&xsl, "<doc/>").is_err());
}

/// The same after a LITERAL RESULT ELEMENT — the leading loop does not skip
/// literal elements (xslt.c:5090 / transform.c:3163), so the param is not
/// leading either.
#[test]
fn param_after_a_literal_result_element_fails_the_run() {
    let xsl = sheet(
        r#"  <xsl:template match="doc"><out/><xsl:param name="p" select="'P'"/></xsl:template>"#,
    );
    assert!(run(&xsl, "<doc/>").is_err());
}

/// A param NESTED inside another instruction: the clean-up loop descends
/// (xslt.c:5052-5057), so it is precomputed exactly like a template-level
/// one and fails the same way.
#[test]
fn param_nested_in_an_instruction_fails_the_run() {
    for body in [
        r#"<xsl:if test="true()">A<xsl:param name="p" select="'P'"/>B</xsl:if>"#,
        r#"<xsl:choose><xsl:when test="true()">A<xsl:param name="p" select="'P'"/>B</xsl:when></xsl:choose>"#,
        r#"<out><xsl:param name="p" select="'P'"/></out>"#,
    ] {
        let xsl = sheet(&format!(
            "  <xsl:template match=\"doc\">{body}</xsl:template>"
        ));
        assert!(
            run(&xsl, "<doc/>").is_err(),
            "expected a failure for {body}"
        );
    }
}

/// A leading param followed by a SECOND (misplaced) one fails too: the
/// first is consumed by the leading loop, the second is not.
#[test]
fn a_second_param_after_an_instruction_fails_the_run() {
    let xsl = sheet(
        r#"  <xsl:template match="doc"><xsl:param name="p" select="'L'"/><xsl:if test="true()">A</xsl:if><xsl:param name="q" select="'M'"/><xsl:value-of select="$p"/><xsl:value-of select="$q"/></xsl:template>"#,
    );
    assert!(run(&xsl, "<doc/>").is_err());
}

#[test]
fn two_misplaced_params_report_one_pair_per_hit() {
    // The residual an earlier change filed: xsltproc prints EVERY logged message in order, it does
    // not pick one. transform.c:2798-2801 logs a pair PER hit and `goto skip_children` (:2802) goes
    // ON, so TWO misplaced params answer TWO pairs (probed: the judge answers both, we answered
    // only the last).
    let xsl = sheet(
        r#"  <xsl:template match="doc"><xsl:if test="true()">A</xsl:if><xsl:param name="p" select="'P'"/><xsl:param name="q" select="'Q'"/><out/></xsl:template>"#,
    );
    match run(&xsl, "<doc/>") {
        Err(Error::Runtime(text)) => {
            let hits = text.matches("Unexpected XSLT element 'param'.").count();
            assert_eq!(hits, 2, "one pair PER hit, got {text:?}");
        }
        other => panic!("expected the Runtime unexpected-element error, got {other:?}"),
    }
}

/// preproc.c:1610-1625 — a `@mode` failure does NOT leave the element: the
/// `@select` block still runs and its pair lands BEHIND the mode's
/// (probe `own/apply-order`; the `({kind})` suffix is the
/// pre-existing.15c debt, so that one line differs).
#[test]
fn engine_start_apply_templates_mode_failure_does_not_stop_the_select_arm() {
    let xsl = sheet(
        r#"  <xsl:template match="/"><out><xsl:apply-templates select="a b" mode="zz:m"/></out></xsl:template>"#,
    );
    let text = engine_error_text(&xsl);
    let mode = text
        .find("No namespace bound to prefix 'zz'.")
        .expect("the mode pair");
    let block = text.find("XPath error :").expect("libxml2's block");
    let select = text
        .find("XSLT-apply-templates: could not compile select expression")
        .expect("the select pair");
    assert!(mode < block && block < select, "{text}");
}

/// preproc.c:1274-1279 — `xsltGetQNameProperty`'s missing-`@name` arm does NOT
/// return: the `@select` compile and the children arm still run.
#[test]
fn a_missing_name_does_not_stop_the_select_and_children_arms() {
    let xsl = sheet(
        r#"  <xsl:template match="/"><xsl:variable select="1"><out/></xsl:variable></xsl:template>"#,
    );
    assert_eq!(
        engine_error_text(&xsl),
        "compilation error: element variable\n\
             The attribute 'name' is missing.\n\
             compilation error: element variable\n\
             XSLT-variable: There must be no child nodes, since the attribute 'select' was \
             specified."
    );
}

/// preproc.c:1373-1378 — a `xsl:with-param`'s children arm is a WARNING with
/// the with-param wording (no quotes, no period), and it follows the FAILED
/// SELECT pair (:1366-1370) even though that one rejected the load.
#[test]
fn with_param_records_its_own_wording_after_the_failed_select() {
    let xsl = sheet(
        r#"  <xsl:template match="/"><xsl:call-template name="t"><xsl:with-param name="v" select="1+"><a/></xsl:with-param></xsl:call-template></xsl:template>
  <xsl:template name="t"><out/></xsl:template>"#,
    );
    assert_eq!(
        engine_error_text(&xsl),
        "XPath error : Invalid expression\n\
             compilation error: element with-param\n\
             XSLT-with-param: Failed to compile select expression '1+'\n\
             compilation error: element with-param\n\
             XSLT-with-param: The content should be empty since the attribute select is present."
    );
}

/// Probe r21 — one bad select per TEMPLATE: the walk leaves the first
/// template and reaches the second.
#[test]
fn engine_start_walks_past_a_failed_template_to_the_next_one() {
    let xsl = sheet(
        r#"  <xsl:template match="/"><out><xsl:value-of select="1+"/></out></xsl:template>
  <xsl:template match="b"><out><xsl:value-of select="a b"/></out></xsl:template>"#,
    );
    let text = engine_error_text(&xsl);
    assert!(text.contains("select expression '1+'"), "{text}");
    assert!(text.contains("select expression 'a b'"), "{text}");
    // The FIRST payload comes first.
    assert!(text.find("'1+'") < text.find("'a b'"), "{text}");
}

/// Probe r22 — a bad key written BEFORE the template that holds a bad
/// select: the walk reaches it and the KEY's payloads come FIRST, exactly
/// like the judge (xslt.c:6172-6245 dispatches per top-level element).
#[test]
fn engine_start_reaches_the_key_pass_after_a_failed_template() {
    let xsl = sheet(
        r#"<xsl:key name="k" match="i a" use="@@"/>
  <xsl:template match="/"><out><xsl:value-of select="1+"/></out></xsl:template>"#,
    );
    let text = engine_error_text(&xsl);
    assert!(
        text.contains("'match' pattern compilation failed"),
        "{text}"
    );
    assert!(
        text.contains("'use' expression compilation failed"),
        "{text}"
    );
    assert!(text.contains("select expression '1+'"), "{text}");
    // DOCUMENT order, not kind order — both key payloads
    // precede the template's (the judge answers exactly this on r22).
    assert!(
        text.find("'match' pattern") < text.find("'1+'")
            && text.find("'use' expression") < text.find("'1+'"),
        "{text}"
    );
}

#[test]
fn the_parser_error_block_is_the_prefix_line_window_and_caret() {
    // B1: an EMPTY document fatals at offset 0, so `cur` IS the buffer's NUL —
    // the window is EMPTY and the caret sits at column 0, on line 1.
    assert_eq!(
        block(Some("style.xsl"), "", 0, "Document is empty"),
        vec![
            "style.xsl:1: parser error : Document is empty".to_string(),
            String::new(),
            "^".to_string(),
        ]
    );
    // B5: `<doc/>x\n` — `cur` is just past the `>` at offset 6, on line 1, so
    // the whole line is the window and the caret is 6 spaces + `^`.
    assert_eq!(
        block(
            Some("style.xsl"),
            "<doc/>x\n",
            6,
            "Extra content at the end of the document"
        ),
        vec![
            "style.xsl:1: parser error : Extra content at the end of the document".to_string(),
            "<doc/>x".to_string(),
            "      ^".to_string(),
        ]
    );
    // B4: the line STARTS with two blanks, so the window keeps them and the
    // caret is indented to match (col = cur - line start).
    assert_eq!(
        block(
            Some("style.xsl"),
            "<doc/>\n  hello\n",
            9,
            "Extra content at the end of the document"
        ),
        vec![
            "style.xsl:2: parser error : Extra content at the end of the document".to_string(),
            "  hello".to_string(),
            "  ^".to_string(),
        ]
    );
    // B11: `\n\n\n` fatals at offset 3 — three LFs consumed, so line 4.
    assert_eq!(
        block(
            Some("style.xsl"),
            "\n\n\n",
            3,
            "Start tag expected, '<' not found"
        ),
        vec![
            "style.xsl:4: parser error : Start tag expected, '<' not found".to_string(),
            String::new(),
            "^".to_string(),
        ]
    );
    // A document with NO filename takes the `Entity: line {n}: ` branch
    // (error.c:344-346), the same one road G's warning uses.
    assert_eq!(
        block(None, "", 0, "Document is empty"),
        vec![
            "Entity: line 1: parser error : Document is empty".to_string(),
            String::new(),
            "^".to_string(),
        ]
    );
    // An offset past the end is clamped to the buffer's length: the window is
    // then the WHOLE (single-line) document and the caret its last column.
    assert_eq!(
        block(Some("a.xsl"), "<a/>", 99, "Document is empty"),
        vec![
            "a.xsl:1: parser error : Document is empty".to_string(),
            "<a/>".to_string(),
            "    ^".to_string(),
        ]
    );
}

// --- The handler sink dispatch ------------------------------

/// What a program's handler prints for one call.
pub(crate) fn printed(call: LogCall<'_>) -> String {
    match call {
        LogCall::Place(place) => format!("{place}\n"),
        LogCall::Text(text) => text.to_string(),
        LogCall::LineEnd => "\n".to_string(),
    }
}

#[test]
fn the_template_listing_is_cut_into_the_handler_calls_of_c() {
    let mut calls = Vec::new();
    let dump = "Templates:\n#0 name t name / \n#1 \nVariables:\n#0\nvar v \np2 \n";
    debug_dump_pieces(dump, &mut |piece| calls.push(piece.to_string()));
    assert_eq!(
        calls,
        [
            "Templates:\n",
            "#0 ",
            "name t ",
            "name / ",
            "\n",
            "#1 ",
            "\n",
            "Variables:\n",
            "#0\n",
            "var ",
            "v ",
            "\n",
            "p2 ",
            "\n",
        ]
    );
}

#[test]
fn the_sink_sees_a_transform_error_as_two_handler_calls() {
    // xsltutils.c:761-785 — xsltTransformError calls the handler TWICE: the
    // PrintErrorContext line (:780), then the message (:782). The sink must
    // deliver exactly that shape; cap() in the host's errors.c prints one line
    // per call, so the two halves become two output lines.
    use std::sync::{Arc, Mutex};
    let calls: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let rec = Arc::clone(&calls);
    install_log_sink(Some(Arc::new(move |call: LogCall<'_>| {
        rec.lock().unwrap().push(printed(call));
    })));
    emit_transform_error(
        Some("runtime error: file style.xsl line 1 element value-of"),
        "Variable 'nope' has not been declared.",
    );
    install_log_sink(None);
    let got = calls.lock().unwrap().clone();
    assert_eq!(
        got,
        vec![
            "runtime error: file style.xsl line 1 element value-of\n".to_string(),
            "Variable 'nope' has not been declared.\n".to_string(),
        ]
    );
}

#[test]
fn the_sink_sees_a_message_as_content_then_a_second_newline_call() {
    // xsltutils.c:519-525 — xsltMessage passes the content as its own call
    // (even when empty), then "\n" as a second one only when the content is
    // non-empty and does not already end with one.
    use std::sync::{Arc, Mutex};
    let calls: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let rec = Arc::clone(&calls);
    install_log_sink(Some(Arc::new(move |call: LogCall<'_>| {
        rec.lock().unwrap().push(printed(call));
    })));
    emit_message("hello x");
    emit_message("already ends\n");
    emit_message("");
    install_log_sink(None);
    let got = calls.lock().unwrap().clone();
    assert_eq!(
        got,
        vec![
            "hello x".to_string(),
            "\n".to_string(),
            "already ends\n".to_string(),
            "".to_string(),
        ]
    );
}

#[test]
fn a_prefixless_transform_error_is_a_single_call() {
    // With no context line (prefix None — production callers always build one
    // through error_context_line, so this is the synthetic-site shape) the sink
    // makes ONE call carrying just the message: the same bytes the None branch's
    // single eprint! wrote before the sink existed.
    use std::sync::{Arc, Mutex};
    let calls: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let rec = Arc::clone(&calls);
    install_log_sink(Some(Arc::new(move |call: LogCall<'_>| {
        rec.lock().unwrap().push(printed(call));
    })));
    emit_transform_error(None, "text without a context line");
    install_log_sink(None);
    let got = calls.lock().unwrap().clone();
    assert_eq!(got, vec!["text without a context line\n".to_string()]);
}

/// error.c:206, :228-233: the caret counts bytes, and the window holds at most 80 of them
/// without cutting a character.
#[test]
fn the_caret_of_a_parser_error_counts_bytes() {
    let context = |text: &str, pos| {
        let chars: Vec<char> = text.chars().collect();
        parser_warning_context(&chars, pos)
    };
    assert_eq!(context("é€<a>", 3), ("é€<a>".into(), "      ^".into()));
    assert_eq!(context("a\n\t<b", 4), ("\t<b".into(), "\t ^".into()));
    let (line, caret) = context(&"€".repeat(60), 50);
    assert_eq!((line.chars().count(), caret.len()), (26, 79));
}

/// With a sink an error of the parser arrives as a record and leaves no rows behind.
#[test]
fn a_parser_error_reaches_the_sink_as_a_record() {
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let log = std::sync::Arc::clone(&seen);
    let before = install_bare_sink(Some(std::sync::Arc::new(move |line: BareLine<'_>| {
        if let BareLine::Parser(e) = line {
            log.lock().unwrap().push(e.clone());
        }
    })));
    let opts = crate::parse::parser::XSLT_PARSE_OPTIONS;
    let result = crate::parse::parser::parse_at(b"<r>\n<a><b></r>", Some("x.xml"), opts);
    install_bare_sink(before);
    assert!(matches!(result, Err(Error::XmlBlock(_, rows)) if rows.is_empty()));
    let seen = seen.lock().unwrap();
    let first = &seen[0];
    assert_eq!(
        (first.code, first.line, first.column, first.number),
        (76, 2, 11, 2)
    );
    assert_eq!(first.names, [Some("b".into()), Some("r".into()), None]);
    assert_eq!(
        first.message,
        "Opening and ending tag mismatch: b line 2 and r\n"
    );
    assert_eq!(first.context[0], "<a><b></r>");
}
