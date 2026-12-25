//! Starting a run: the public `apply_stylesheet...` functions and `strip-space` (transform.c, `xsltApplyStylesheetInternal`).

use super::*;

/// Transform `input` with `stylesheet` and return the result tree. The
/// caller serialises it (`serialize_document` with `style.version`).
/// Runs with libxslt's own recursion caps ([`Limits::default`]).
pub fn apply_stylesheet(
    style: &Stylesheet,
    input: &mut Document,
    params: &[Param],
) -> Result<Document, Error> {
    apply_stylesheet_with_limits(style, input, params, Limits::default(), None)
}

/// [`apply_stylesheet`] with the caller's recursion caps (xsltproc's
/// `--maxdepth` / `--maxvars` replace the `xsltMaxDepth` / `xsltMaxVars`
/// globals, and `xsltNewTransformContext` copies them onto the context at
/// transform.c:609/625 before anything is evaluated) and with xsltproc's `-o`
/// path (transform.c:5890-5893).
pub fn apply_stylesheet_with_limits(
    style: &Stylesheet,
    input: &mut Document,
    params: &[Param],
    limits: Limits,
    output_uri: Option<&str>,
) -> Result<Document, Error> {
    apply_stylesheet_with_opts(
        style,
        input,
        params,
        limits,
        output_uri,
        crate::parse::XSLT_PARSE_OPTIONS,
        // `ctxt->xinclude` stays 0 here: the library never calls
        // `xsltSetXIncludeDefault`, and xsltproc installs the flag itself.
        false,
        // Likewise `xsltSetDefaultSecurityPrefs` is a HOST call: a
        // library run keeps the memset block (every callback NULL).
        &SecurityPrefs::default(),
        // The library entry points never carry a result mirror.
        None,
        // Nor a live-context channel.
        None,
        // Nor a host-extension hook.
        None,
        // Nor a host-extension lookup hook.
        None,
        // Nor a host-security hook.
        None,
        // Nor a host-function hook — a library run registers none.
        None,
        // Nor a host-function membership hook.
        None,
        // Nor a host document-loader hook — a library run loads off the filesystem.
        None,
        // Nor an EXSLT registration hook — a library run has everything on.
        None,
    )
}

/// [`apply_stylesheet_with_limits`] with libxslt's `ctxt->parserOptions`. xsltproc.c:379/:448
/// install the command line's `options` global on the context through `xsltSetCtxtParseOptions`
/// BEFORE the run, and documents.c:372 is the only reader — so `--novalid` / `--nodtdattr` change
/// how a `document()` URI parsed DURING the transform is loaded (an ATTLIST default on the loaded
/// document disappears under either flag). The library entry points keep
/// [`crate::parse::XSLT_PARSE_OPTIONS`], which is what `xsltNewTransformContext` installs anyway
/// (transform.c:688).
///
/// `xinclude` is libxslt's `ctxt->xinclude` (xsltproc.c:381-382/:450-451,
/// installed from `--xinclude` AFTER `xsltSetCtxtParseOptions` wiped the default):
/// documents.c:329 then runs `xmlXIncludeProcessFlags(doc, ctxt->parserOptions)` on
/// EVERY freshly loaded `document()` resource, and DROPS the answer — so the pass is
/// lenient and a failing include leaves its element in the tree.
///
/// `sec` is libxslt's `ctxt->sec` (transform.c:697), the block
/// [`Self::document_elem`] checks every output name against
/// (transform.c:3488-3499). xsltproc.c:550-551 installs one application-wide and
/// :629-646 fills its slots from `--nowrite` / `--nomkdir` / `--writesubtree`, so
/// the CLI's block reaches the engine through here.
#[allow(clippy::too_many_arguments)]
pub fn apply_stylesheet_with_opts(
    style: &Stylesheet,
    input: &mut Document,
    params: &[Param],
    limits: Limits,
    output_uri: Option<&str>,
    opts: crate::parse::ParseOptions,
    xinclude: bool,
    sec: &SecurityPrefs,
    // The RESULT-TREE mirror: attached to the output
    // document at context build, so every result mutation is mirrored from
    // the first node on. `None` on every CLI/library run (the seam pays one
    // Option branch per mutation); the capi run attaches the
    // libxml2 mirror here.
    mirror: Option<crate::mirror::MirrorHandle>,
    // The LIVE-CONTEXT channel: fired ONCE with the
    // run's own context, after its globals ran. `None` on every CLI and library
    // run; only the capi passes one, so a host C callback made
    // DURING the run can reach the suspended `TransformContext`.
    live: Option<LiveContextSink>,
    // The HOST-EXTENSION hook ([`HostExtHook`]): the
    // engine consults it when the native EXSLT registry misses a marked extension
    // element (the dispatch site, transform.c:2837-2841). `None` on every CLI and
    // library run — one `Option` branch, the fallback road UNCHANGED; only
    // the capi run installs one.
    host_ext: Option<HostExtHook>,
    // The HOST-EXTENSION LOOKUP hook ([`HostExtLookupHook`]): the
    // registry `element-available()` answers through on its miss arm, the same
    // lookup the dispatch above runs (functions.c:983). `None` on every CLI and
    // library run — the native EXSLT road UNCHANGED; only the capi run installs one.
    host_ext_lookup: Option<HostExtLookupHook>,
    // The HOST-SECURITY hook ([`HostSecHook`]): when installed, the
    // engine asks IT instead of `sec` at the two check sites libxslt runs
    // `xsltCheckRead`/`xsltCheckWrite` from (documents.c:349-362,
    // transform.c:3488-3499) — libxslt has ONE block (`ctxt->sec`), and
    // `xsltSetCtxtSecurityPrefs` replaces it, exactly as the hook replaces `sec`
    // here. `None` on every CLI and library run — the engine's own block answers,
    // unchanged; only the capi run installs one.
    sec_hook: Option<HostSecHook>,
    // The HOST-FUNCTION hook ([`HostFnHook`]): the
    // engine runs it for a function the HOST program registered with
    // `xsltRegisterExtModuleFunction` (the resolver's last arm — functions.c
    // :79-82, extensions.c:1454-1481). `None` on every CLI and library run;
    // only the capi run installs one.
    host_fn: Option<HostFnHook>,
    // The HOST-FUNCTION membership hook ([`HostFnLookupHook`]): the
    // registry answer the resolver's last arm reads, so
    // `function-available("f:add")` (functions.c:1005-1047) is TRUE for a name
    // the host registered. `None` on every CLI and library run.
    host_fn_lookup: Option<HostFnLookupHook>,
    // The HOST document-LOADER hook ([`HostDocLoaderHook`]):
    // `xsltSetLoaderFunc`'s callback, which [`TransformContext::load_document`]
    // consults before the engine's file road (documents.c:372-373). `None` on
    // every CLI and library run and every loader-less capi run — the file road
    // UNCHANGED; only a capi run with a host loader installs one.
    doc_loader: Option<HostDocLoaderHook>,
    // The EXSLT REGISTRATION hook ([`ExtRegHook`]): the answer to "is this EXSLT
    // name registered?". `None` on every CLI/library run — everything is on; only
    // the capi run installs one.
    ext_reg: Option<ExtRegHook>,
) -> Result<Document, Error> {
    // `xsltApplyStripSpaces` (transform.c:6012-6013) runs at transform
    // start, BEFORE the global variables are evaluated (which happens inside
    // `TransformContext::new`, transform.c:6026) and before any template runs.
    // It mutates the input tree in place (libxslt unlinks + frees the blank
    // nodes). A no-op when the stylesheet declares no strip/preserve-space.
    apply_strip_spaces(input, style);
    input.complete();
    // A uri `xmlParseURI` rejects is RECORDED here and raised at the end:
    // libxslt pushes an EMPTY node-set and `goto error` without setting
    // `ctxt->error` (functions.c:297-302), so the walk continues and the failure
    // only nulls the result through `ctxt->state = XSLT_STATE_ERROR`
    // (xsltutils.c:770-772). G3/G7 report the parse message when nothing else
    // failed.
    //
    // A failed `document()` LOAD is NOT recorded and does NOT fail
    // anything. `xsltDocumentFunctionLoadDocument` takes `goto out_fragment` with no
    // `xsltTransformError` (functions.c:140-144), so the state stays OK and the
    // result is written.
    // `third_party/libxslt/tests/documents/missing-cache.out` is `<out/>` and
    // `test_bad.out` runs the `not($file)` branch.
    //
    // A rejection is only LOGGED by libxslt, so it competes with every other transform message by
    // ORDER and the oracle names the LAST (`_error_log.last_error`).
    // [`DocFailures::recorded_error`] weighs the events by the position each was noted at: a
    // rejection wins only when it is the LATER one. Probed A2 (an erroring global, then a
    // rejection) and A5/A11 (a rejection, then an error) are the two directions.
    //
    // The slot is created HERE and handed to the context, because
    // `TransformContext::new` runs `eval_globals`: a rejection recorded in a GLOBAL
    // does not fail `new`, and a DIFFERENT later global that errors makes `new`
    // return `Err`, which drops the context. The
    // slot outlives the transform, so it is still reported.
    let slot: FailedDocSlot = Rc::new(RefCell::new(DocFailures::default()));
    let ctx = match TransformContext::build(
        style,
        input,
        Rc::clone(&slot),
        params,
        limits,
        output_uri,
        opts,
        xinclude,
        sec.clone(),
        mirror,
        // The caller's hook rides through — `None` on the CLI/library
        // road (the fallback road unchanged); the capi run
        // passes the installed one. The LIVE-CONTEXT channel does NOT ride here:
        // it fires below, at the context's final home (the pointer must
        // outlive the walk, and `build` MOVES its local into this frame).
        host_ext,
        // The lookup hook rides through too — `None` on the
        // CLI/library road, the capi's registry answer on a capi run.
        host_ext_lookup,
        // The security hook rides through too — `None` on the
        // CLI/library road, the capi's block answer on a capi run.
        sec_hook,
        // The host-function hook rides through too — `None` on the
        // CLI/library road, the capi's callback on a capi run.
        host_fn,
        // The host-function membership hook rides through too.
        host_fn_lookup,
        // The host document-loader hook rides through too — `None` on the
        // CLI/library road, the capi's loader callback on a run that has one.
        doc_loader,
        // The EXSLT registration hook rides through too — `None` on the
        // CLI/library road, the capi's registry answer on a capi run.
        ext_reg,
        // A C host reads the other global variables even after one failed.
        if live.is_some() {
            Globals::Keep
        } else {
            Globals::Stop
        },
    ) {
        Ok(ctx) => ctx,
        // The context's own error loses to a recorded uri. It
        // also loses to a rejection recorded AFTER it — `eval_globals` keeps walking and notes
        // every error's position, so a rejection in a later
        // global is the last message the oracle's error log holds.
        // Nothing is noted here: an error from `eval_globals` is already noted, and
        // one from the compile pass precedes every record.
        Err(err) => return Err(start_failure(&slot, err)),
    };
    // The context stays at this place until the function returns, so the host may keep its address
    // until then.
    if let Some(sink) = &live {
        sink(RunStage::Start, &ctx);
    }
    let failed = ctx.start_error.take();
    let done = match failed {
        Some(err) => {
            ctx.save_profiling();
            Err(start_failure(&slot, err))
        }
        None => run_templates(&ctx, &slot),
    };
    if let Some(sink) = &live {
        sink(RunStage::End, &ctx);
    }
    done?;
    Ok(ctx.output.into_inner())
}

/// The answer of a run that ended before its first template: `err` or what was reported after it.
fn start_failure(slot: &FailedDocSlot, err: Error) -> Error {
    // `failed` is TRUE here by construction — the context's own
    // error is already a logged event — so a message recorded while the
    // globals ran can still beat it (probe A4's shape, in a global).
    //
    // A STOPPED run reports its winner as `Error::Stopped`
    // so sxsltproc exits 10 (xsltproc.c:393-394).
    //
    // The substitute's text no longer rides to the CLI for the
    // PRINT: a terminating message's content is logged by
    // [`DocFailures::note_message`] and [`emit_log_entry`] writes it at its
    // own instruction (xsltutils.c:522-524), so the bytes and their order
    // are the C's (probe S6/Q2: `GMSG`). The text still rides in the
    // `Error` for the library's sake.
    let d = slot.borrow();
    let reported = d.recorded_error(true);
    // The FINAL state decides the exit code — STOPPED →
    // 10, ERROR → 9 (xsltproc.c:391-394). It wraps the context's OWN error
    // too, not only a recorded substitute: a FAILING global is a STOPPED
    // site (variables.c:1173) and nothing is recorded beside it, so
    // `reported` is None .
    // A recorded winner carries the WHOLE log, not only its
    // own entry: xsltproc prints EVERY logged message.
    //
    // The context's OWN error carries the WHOLE log too. [`DocFailures::recorded_error`]
    // only ever answers an entry that has a last-wins FIELD, so a sheet whose entries are
    // plain log pairs (a rejection in one global and a FAILING global in the next, our
    // probes `g-then-reject`; two failing globals, `g-two-failing`) answers `None` — and
    // the CLI then printed the context's error alone instead of the log the judge answers.
    let log = d.log_text();
    // `logged` says whether the entries went to stderr at
    // RECORD time already; [`final_report`] prints the winner's own text
    // only when nothing did.
    let logged = log.is_some();
    let winner = match reported {
        Some(e) => with_logged_text(e, log),
        None => with_logged_text(err, log),
    };
    final_report(winner, logged, d.state == XsltState::Stopped)
}

/// Run the templates, and tell from the messages whether there is a result.
fn run_templates(ctx: &TransformContext<'_>, slot: &FailedDocSlot) -> Result<(), Error> {
    let run_result = ctx.run();
    // The run's own error IS the last event our engine sees — it stops at
    // the first `Err` — so note its position before deciding. A rejection recorded
    // earlier then loses (probe2 H3/H4), and one recorded later
    // cannot exist.
    if run_result.is_err() {
        slot.borrow_mut().note_transform_error();
    }
    // The run's own error is the last event our engine sees (it stops at
    // the first `Err`), so a message logged during the run always loses to it. What
    // a message CAN beat is a recorded REJECTION: that one set
    // `ctxt->state = XSLT_STATE_ERROR` (xsltutils.c:770-772) and the result is nulled
    // at the END, so the transform fails and the oracle raises `last_error` — which,
    // with the message logged after it, is the message content. A message
    // alone sets no state (:519-526 never touches it), so `failed` stays false and
    // the transform SUCCEEDS (probe A12: rc=0 on both sides).
    let failed = run_result.is_err() || slot.borrow().forces_failure();
    // transform.c:6166: `xsltSaveProfiling(ctxt, profile)` runs at the END of the walk, BEFORE the
    // state nulling (:6171-6175), so a STOPPED or ERROR run STILL answers the table (rc 10 + the
    // table + `no result for input.xml`). `None` without the flag, so a plain run prints nothing
    // here.
    //
    ctx.save_profiling();
    // A STOPPED run's reported error is `Error::Stopped` (exit 10,
    // xsltproc.c:393-394); the substitute's text rides along as above (probes
    // S1/S4: the content wins and the CLI prints it once). The recorded_error
    // result is bound to a local FIRST — borrowing the slot again inside the
    // `if let` would double-borrow the RefCell.
    // The FINAL state decides the exit code, so it is read once
    // and applied to whichever error is reported.
    let stopped = slot.borrow().state == XsltState::Stopped;
    let reported = slot.borrow().recorded_error(failed);
    if let Some(e) = reported {
        // The reported winner's text becomes the WHOLE log (every
        // entry, in order): xsltproc prints EVERY logged message, it does not
        // pick one. `None` (nothing logged) keeps the winner unchanged.
        //
        // The log now ALSO holds the variable-lookup hook's pair and libxml2's `XPath error :
        // Undefined variable`, so a sheet that records a winner prints the hook's lines beside it
        // (a probe's shape).
        let log = slot.borrow().log_text();
        // Every kind of recorded error was printed when it was recorded, a message too, which
        // the log doesn't have when it didn't end the run.
        return Err(report_under_state(with_logged_text(e, log), stopped));
    }
    // A stop with no recorded winner (an EMPTY terminating message)
    // propagates the run's own `Error::Stopped("")` — libxslt logged nothing.
    // The same rule wraps ANY run error under a STOPPED state, so a
    // STOPPED site reports exit 10 whatever text won the log.
    //
    // This arm takes the log, because every site that raises there also logs: [`Self::stop_site`]
    // pushes its own pair (the failing
    // local variable, the apply-templates / for-each selects, the value-of road, the sort cap and
    // the STOPPED AVT road), the for-each non-node-set arm pushes through
    // [`DocFailures::note_logged_pair`], and the sites libxslt logs NOTHING for (`xsl:if` /
    // `xsl:when` / the sort key, `stop_silent`; `xsl:copy-of`, `stop_keep`) keep an EMPTY text and
    // are replaced by whatever the walk logged before them — which is exactly what the judge
    // answers.
    let log = slot.borrow().log_text();
    // The entries printed at RECORD time; [`final_report`] prints the
    // run's own text only when the log was EMPTY (a site libxslt raises without
    // logging through this log — the depth guard is the shape today).
    let logged = log.is_some();
    if let Err(e) = run_result {
        return Err(final_report(with_logged_text(e, log), logged, stopped));
    }
    // transform.c:6171-6174: `xsltApplyStylesheetInternal`
    // nulls the result for ANY state != OK. A run that finished Ok under a
    // STOPPED state therefore still FAILS (rc 10, empty stdout, xsltproc's
    // "no result for"). The state can now be set WITHOUT an Err: a failing
    // runtime-AVT expression notes STOPPED silently (templates.c:166) and the
    // walk continues past the skipped chunk — e.g. `<xsl:number format="{1+}"/>`.
    // libxslt logged nothing beside it, so the text is empty and the CLI prints
    // nothing but "no result for".
    //
    // The log reaches THIS arm too. The walk went ON past the silent stop, so everything logged
    // BEFORE it is still a message xsltproc prints: a probe (`<xsl:number
    // format="{$nope}"/>`) answers the judge's THREE hook lines, rc 10, while an EMPTY log keeps
    // the empty text (an empty terminating message).
    if stopped {
        // Nothing to print here: a NON-EMPTY log already went to
        // stderr at RECORD time (every entry, in order), and an EMPTY log carries
        // an EMPTY text (an empty terminating message, probe S5 — libxslt logged
        // nothing, templates.c:223-224 → xsltutils.c:519 skipped).
        return Err(Error::Stopped(slot.borrow().log_text().unwrap_or_default()));
    }
    // transform.c:6171-6175: `xsltApplyStylesheetInternal` nulls the result for ANY state != OK,
    // NOT only for STOPPED. The arm above covers STOPPED; this one is the ERROR half of the same
    // rule, and it is what keeps the run failing once a site logs its pair WITHOUT unwinding:
    // `xsltTestCompMatchDirect` answers -1 for a registered function's `xsltTransformError`
    // (pattern.c:572-576), `xsltGetTemplate` only stops on `== 1` (:2342-2350) and
    // `xsltApplyTemplates`'s per-node loop has NO state check (transform.c:5070-5101), so the walk
    // goes ON and logs ONE PAIR PER CANDIDATE. Swallowing the matcher's `Err` without this arm
    // would answer rc 0 WITH OUTPUT — answer rc 9 and empty stdout.
    //
    // Nothing is printed here: every site that raises the state pushes its entry
    // first, so the log is never empty under an ERROR state (and an empty text
    // would print nothing anyway — sxsltproc's `Runtime` arm is silent).
    if slot.borrow().state == XsltState::Error {
        return Err(Error::Runtime(log.unwrap_or_default()));
    }
    Ok(())
}

/// `xsltApplyStripSpaces` (transform.c:5652): remove the ignorable (all-blank)
/// text-node children from the input elements that [`elem_space_stripped`]
/// (the chain-aware `xsltFindElemSpaceHandling`, imports.c:349) marks for
/// stripping. libxslt walks the tree in document order starting at
/// the ROOT ELEMENT (`xmlDocGetRootElement`, :6013); only ELEMENT nodes have
/// children in our tree (attributes/namespace declarations hang off separate
/// lists), so the walk reduces to a pre-order recursion over elements: strip the
/// element's blank text children, THEN recurse into the remaining children (the
/// C strips `current`'s children before descending into `current->children`,
/// :5664-5694). Non-blank text, comments and PIs are never removed.
pub(super) fn apply_strip_spaces(doc: &mut Document, style: &Stylesheet) {
    // Chain-aware gate — `xsltNeedElemSpaceHandling` (imports.c:322)
    // returns 1 as soon as ANY style in the import chain has declarations; the
    // per-style approximation (entries or stripAll) is observationally
    // equivalent (a seen-but-empty declaration strips nothing either way).
    let chain = style.import_chain();
    if !chain_needs_space_handling(&chain) {
        return;
    }
    if let Some(root) = first_element_child(doc, doc.root()) {
        strip_subtree(doc, &chain, root);
    }
}

/// `xmlDocGetRootElement`: the first element child of `node`.
pub(super) fn first_element_child(doc: &Document, node: NodeId) -> Option<NodeId> {
    doc.children(node)
        .iter()
        .copied()
        .find(|&c| doc.get(c).kind == NodeKind::Element)
}

/// Pre-order strip: remove `node`'s blank text children when it needs stripping,
/// then go on with its element children. They wait in a list, because a deep tree would use up
/// the stack.
pub(super) fn strip_subtree(doc: &mut Document, chain: &[&Stylesheet], node: NodeId) {
    // libxslt forgets that `xml:space` in the document wins (XSLT 3.4). What an element says holds for all below it.
    let fixed = safexslt_xpath::mode::fixed();
    let mut left = vec![(node, fixed && crate::compile::space_preserve(doc, node))];
    while let Some((node, outer)) = left.pop() {
        let kept = fixed && crate::compile::own_space(doc, node).unwrap_or(outer);
        if !kept && elem_space_stripped(doc, chain, node) {
            for c in doc.children(node).to_vec() {
                if doc.get(c).kind == NodeKind::Text
                    && is_blank(doc.get(c).value.as_deref().unwrap_or(""))
                {
                    doc.unlink(c);
                }
            }
        }
        let elements = doc.children(node).iter().rev();
        let elements = elements.filter(|&&c| doc.get(c).kind == NodeKind::Element);
        left.extend(elements.map(|&c| (c, kept)));
    }
}

/// `xsltFindElemSpaceHandling` (imports.c:349-383) across the import chain:
/// per style in precedence order, an entry match for the element wins;
/// otherwise `stripAll == 1` → strip, `stripAll == -1` → preserve; a style
/// with neither continues to the next style. Chain exhausted → preserve (0).
pub(super) fn elem_space_stripped(doc: &Document, chain: &[&Stylesheet], node: NodeId) -> bool {
    chain_elem_space_stripped(
        chain,
        doc.get(node).name.as_bytes(),
        doc.namespace_uri(node).map(str::as_bytes),
    )
}
