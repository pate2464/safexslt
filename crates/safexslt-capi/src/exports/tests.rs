//! Unit tests of `exports.rs`.

use super::*;
use crate::libxml2::XmlXPathContext;

#[test]
fn globals_carry_libxlts_defaults() {
    let _guard = crate::apply::tests::lock();
    unsafe {
        assert_eq!(core::ptr::addr_of!(xsltMaxDepth).read(), 3000);
        assert_eq!(core::ptr::addr_of!(xsltMaxVars).read(), 15000);
        assert_eq!(core::ptr::addr_of!(xsltLibxsltVersion).read(), 10145);
        assert_eq!(core::ptr::addr_of!(xsltLibxmlVersion).read(), 21109);
        assert_eq!(core::ptr::addr_of!(xslDebugStatus).read(), 0);
        assert!(
            core::ptr::addr_of!(xsltGenericErrorContext)
                .read()
                .is_null()
        );
        // The engine version string is real — the CMake build's
        // LIBXSLT_VERSION_STRING is the NUMBER "10145", not "1.1.45".
        let ev = core::ptr::addr_of!(xsltEngineVersion).read();
        assert!(!ev.is_null());
        assert_eq!(core::ffi::CStr::from_ptr(ev).to_bytes(), b"10145");
    }
}

#[test]
fn stubs_return_libxlts_error_values() {
    let _guard = crate::apply::tests::lock();
    // The two REGISTER roads answer a mirror even for a NULL pair: documents.c:208
    // and :247 guard the LIST link, not the allocation, so a NULL context/style
    // is legal and the entry comes back unlinked. The READ road is the one that
    // rejects (documents.c:475-476).
    let unlinked = xsltNewDocument(core::ptr::null_mut(), core::ptr::null_mut());
    let style_unlinked = xsltNewStyleDocument(core::ptr::null_mut(), core::ptr::null_mut());
    assert!(!unlinked.is_null());
    assert!(!style_unlinked.is_null());
    // SAFETY: both mirrors are ours and nothing links them (NULL owner), so
    // handing them straight back to libxml2's allocator is balanced.
    unsafe {
        crate::libxml2::xmlFree(unlinked.cast::<c_void>());
        crate::libxml2::xmlFree(style_unlinked.cast::<c_void>());
    }
    assert!(xsltFindDocument(core::ptr::null_mut(), core::ptr::null_mut()).is_null());
    assert_eq!(
        xsltParseStylesheetImport(core::ptr::null_mut(), core::ptr::null_mut()),
        -1
    );
    xsltFreeDocuments(core::ptr::null_mut());
    xsltFreeStyleDocuments(core::ptr::null_mut());
    xsltFreeKeys(core::ptr::null_mut());
}

/// `xsltXPathGetTransformContext` (extensions.c:1405-1410) — the transform
/// context IS the parser context's OWN xpath context's `extra`, which the host
/// ext-FUNCTION exchange writes before the call. The two NULL guards answer
/// NULL; a live pair answers the `extra` it carries.
#[test]
fn the_transform_context_comes_back_through_the_parser_context() {
    let _guard = crate::apply::tests::lock();
    // SAFETY: both structs are POD mirrors (raw pointers and ints), so the
    // all-zero bit pattern is valid; the pointers handed to the export are
    // references to stack locals alive for the whole call, and the sentinel is
    // never dereferenced (only compared).
    unsafe {
        assert!(xsltXPathGetTransformContext(core::ptr::null_mut()).is_null());

        let mut pctxt: XmlXPathParserContext = core::mem::zeroed();
        // A NULL `context` answers NULL (the C's second guard).
        assert!(
            xsltXPathGetTransformContext(core::ptr::from_mut(&mut pctxt).cast::<c_void>())
                .is_null()
        );

        let mut xpath: XmlXPathContext = core::mem::zeroed();
        let sentinel = 0x5EEDusize as *mut c_void;
        xpath.extra = sentinel;
        pctxt.context = &mut xpath;
        assert_eq!(
            xsltXPathGetTransformContext(core::ptr::from_mut(&mut pctxt).cast::<c_void>()),
            sentinel,
            "the `extra` the exchange wrote comes back"
        );
    }
}

#[test]
fn stubs_return_error_values() {
    let _guard = crate::apply::tests::lock();
    // templates.h
    // Wired — templates.c:67-71's guard answers 0 for a NULL
    // context (`xsltTransformError(NULL)` is a no-op), so the stub's -1 was
    // wrong once the body landed (the note below is the same shape).
    assert_eq!(
        xsltEvalXPathPredicate(
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            0
        ),
        0
    );
    assert!(
        xsltEvalTemplateString(
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            core::ptr::null_mut()
        )
        .is_null()
    );
    // Wired — NULL answers NULL on both the stub and the guard.
    assert!(xsltEvalXPathString(core::ptr::null_mut(), core::ptr::null_mut()).is_null());

    // variables.h
    assert_eq!(xsltEvalGlobalVariables(core::ptr::null_mut()), -1);
    // Wired — variables.c:1690-1691 answers 0 for NULL params, so
    // the stub's -1 was wrong even before the body landed.
    assert_eq!(
        xsltEvalUserParams(core::ptr::null_mut(), core::ptr::null_mut()),
        0
    );
    assert!(
        xsltVariableLookup(
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            core::ptr::null_mut()
        )
        .is_null()
    );
    assert!(
        xsltXPathVariableLookup(
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            core::ptr::null_mut()
        )
        .is_null()
    );
}

#[test]
fn stubs_return_error_values_2() {
    let _guard = crate::apply::tests::lock();
    // extensions.h — module registration, function/element lookup, prefix+URI checks
    assert_eq!(
        xsltRegisterExtModule(
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            core::ptr::null_mut()
        ),
        -1
    );
    assert_eq!(
        xsltRegisterExtModuleFull(
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            core::ptr::null_mut()
        ),
        -1
    );
    assert_eq!(xsltUnregisterExtModule(core::ptr::null_mut()), -1);
    assert!(xsltGetExtData(core::ptr::null_mut(), core::ptr::null_mut()).is_null());
    assert!(xsltStyleGetExtData(core::ptr::null_mut(), core::ptr::null_mut()).is_null());
    assert!(
        xsltStyleStylesheetLevelGetExtData(core::ptr::null_mut(), core::ptr::null_mut()).is_null()
    );
    assert!(xsltExtModuleFunctionLookup(core::ptr::null_mut(), core::ptr::null_mut()).is_null());
    assert!(
        xsltNewElemPreComp(
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            core::ptr::null_mut()
        )
        .is_null()
    );
    assert_eq!(
        xsltRegisterExtModuleFunction(
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            core::ptr::null_mut()
        ),
        -1
    );
    assert_eq!(xsltInitCtxtExts(core::ptr::null_mut()), -1);
    assert_eq!(
        xsltCheckExtURI(core::ptr::null_mut(), core::ptr::null_mut()),
        0
    );
    assert_eq!(
        xsltCheckExtPrefix(core::ptr::null_mut(), core::ptr::null_mut()),
        0
    );
    xsltInitGlobals();
    xsltRegisterTestModule();
    xsltShutdownExts(core::ptr::null_mut());
    xsltShutdownCtxtExts(core::ptr::null_mut());
}

#[test]
fn the_list_of_extensions_has_the_names_of_the_host() {
    let _guard = crate::apply::tests::lock();
    crate::extreg::unregister_all();
    let text = || String::from_utf8(crate::extreg::registered_names()).unwrap();
    assert!(text().contains("\nNo registered extension functions\n\nNo registered top-level"));
    let marker = core::ptr::dangling_mut::<c_void>();
    let (name, uri) = (
        c"f".as_ptr().cast::<c_void>(),
        c"urn:x".as_ptr().cast::<c_void>(),
    );
    // SAFETY: the strings live on, and nobody calls the function.
    unsafe { crate::extreg::register_function(name, uri, marker) };
    xsltRegisterTestModule();
    assert!(text().contains(
        "\nRegistered extension functions:\n{urn:x}f\n{http://xmlsoft.org/XSLT/}test\n\nNo registered top"
    ));
    crate::extreg::unregister_all();
}

#[test]
fn stubs_return_error_values_3() {
    let _guard = crate::apply::tests::lock();
    // transform.h — XInclude defaults, context lifecycle, stylesheet runs
    xsltSetXIncludeDefault(0);
    assert_eq!(xsltGetXIncludeDefault(), 0);
    assert!(xsltNewTransformContext(core::ptr::null_mut(), core::ptr::null_mut()).is_null());
    xsltFreeTransformContext(core::ptr::null_mut());
    assert!(
        xsltApplyStylesheet(
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            core::ptr::null_mut()
        )
        .is_null()
    );
    assert!(
        xsltApplyStylesheetUser(
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            core::ptr::null_mut()
        )
        .is_null()
    );
    assert!(
        xsltProfileStylesheet(
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            core::ptr::null_mut()
        )
        .is_null()
    );
    assert_eq!(
        xsltRunStylesheet(
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            core::ptr::null_mut()
        ),
        -1
    );
    assert_eq!(
        xsltRunStylesheetUser(
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            core::ptr::null_mut()
        ),
        -1
    );
    xsltApplyOneTemplate(
        core::ptr::null_mut(),
        core::ptr::null_mut(),
        core::ptr::null_mut(),
        core::ptr::null_mut(),
        core::ptr::null_mut(),
    );
    xsltProcessOneNode(
        core::ptr::null_mut(),
        core::ptr::null_mut(),
        core::ptr::null_mut(),
    );
    xsltApplyStripSpaces(core::ptr::null_mut(), core::ptr::null_mut());

    // the per-element hooks share one shape (ctxt, node, inst, comp)
    xsltChoose(
        core::ptr::null_mut(),
        core::ptr::null_mut(),
        core::ptr::null_mut(),
        core::ptr::null_mut(),
    );
    xsltForEach(
        core::ptr::null_mut(),
        core::ptr::null_mut(),
        core::ptr::null_mut(),
        core::ptr::null_mut(),
    );
    xsltIf(
        core::ptr::null_mut(),
        core::ptr::null_mut(),
        core::ptr::null_mut(),
        core::ptr::null_mut(),
    );
    xsltCopyOf(
        core::ptr::null_mut(),
        core::ptr::null_mut(),
        core::ptr::null_mut(),
        core::ptr::null_mut(),
    );
    xsltNumber(
        core::ptr::null_mut(),
        core::ptr::null_mut(),
        core::ptr::null_mut(),
        core::ptr::null_mut(),
    );
    xsltRegisterAllElement(core::ptr::null_mut());

    assert!(
        xsltCopyTextString(
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            0
        )
        .is_null()
    );
    assert_eq!(
        xsltLocalVariablePush(core::ptr::null_mut(), core::ptr::null_mut(), 0),
        -1
    );
    xsltLocalVariablePop(core::ptr::null_mut(), 0, 0);
    xslHandleDebugger(
        core::ptr::null_mut(),
        core::ptr::null_mut(),
        core::ptr::null_mut(),
        core::ptr::null_mut(),
    );
}

#[test]
fn stubs_return_error_values_4() {
    let _guard = crate::apply::tests::lock();
    // xsltInternals.h — stylesheet parsing, RVT management, AVT compilation,
    // keys, decimal formats. Every one of the header's 40 XSLTPUBFUN names is
    // exercised (the 7 under #ifdef XSLT_REFACTORED are extras the real DLL lacks).
    // pointer returns -> NULL
    let empty = xsltNewStylesheet();
    assert!(!empty.is_null());
    xsltFreeStylesheet(empty.cast());
    assert!(xsltParseStylesheetFile(core::ptr::null_mut()).is_null());
    assert!(xsltDecimalFormatGetByName(core::ptr::null_mut(), core::ptr::null_mut()).is_null());
    assert!(
        xsltDecimalFormatGetByQName(
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            core::ptr::null_mut()
        )
        .is_null()
    );
    assert!(xsltParseStylesheetProcess(core::ptr::null_mut(), core::ptr::null_mut()).is_null());
    assert!(xsltParseStylesheetDoc(core::ptr::null_mut()).is_null());
    assert!(xsltParseStylesheetImportedDoc(core::ptr::null_mut(), core::ptr::null_mut()).is_null());
    assert!(xsltLoadStylesheetPI(core::ptr::null_mut()).is_null());
    assert!(xsltCreateRVT(core::ptr::null_mut()).is_null());
    assert!(
        xsltEvalAVT(
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            core::ptr::null_mut()
        )
        .is_null()
    );
    // int returns -> -1
    assert_eq!(xsltIsBlank(core::ptr::null_mut()), 1);
    assert_eq!(
        xsltParseStylesheetUser(core::ptr::null_mut(), core::ptr::null_mut()),
        -1
    );
    assert_eq!(
        xsltFormatNumberConversion(
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            0.0,
            core::ptr::null_mut()
        ),
        -1
    );
    assert_eq!(xsltAllocateExtra(core::ptr::null_mut()), -1);
    assert_eq!(xsltAllocateExtraCtxt(core::ptr::null_mut()), -1);
    assert_eq!(
        xsltRegisterTmpRVT(core::ptr::null_mut(), core::ptr::null_mut()),
        -1
    );
    assert_eq!(
        xsltRegisterLocalRVT(core::ptr::null_mut(), core::ptr::null_mut()),
        -1
    );
    assert_eq!(
        xsltRegisterPersistRVT(core::ptr::null_mut(), core::ptr::null_mut()),
        -1
    );
    assert_eq!(
        xsltExtensionInstructionResultRegister(core::ptr::null_mut(), core::ptr::null_mut()),
        0
    );
    assert_eq!(
        xsltExtensionInstructionResultFinalize(core::ptr::null_mut()),
        -1
    );
    assert_eq!(
        xsltFlagRVTs(core::ptr::null_mut(), core::ptr::null_mut(), 0),
        -1
    );
    assert_eq!(
        xsltInitCtxtKey(
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            core::ptr::null_mut()
        ),
        -1
    );
    assert_eq!(xsltInitAllDocKeys(core::ptr::null_mut()), -1);
    // void returns
    xsltFreeStylesheet(core::ptr::null_mut());
    xsltFreeStackElemList(core::ptr::null_mut());
    xsltParseStylesheetOutput(core::ptr::null_mut(), core::ptr::null_mut());
    xsltNumberFormat(
        core::ptr::null_mut(),
        core::ptr::null_mut(),
        core::ptr::null_mut(),
    );
    xsltParseTemplateContent(core::ptr::null_mut(), core::ptr::null_mut());
    xsltFreeRVTs(core::ptr::null_mut());
    xsltReleaseRVT(core::ptr::null_mut(), core::ptr::null_mut());
    xsltCompileAttr(core::ptr::null_mut(), core::ptr::null_mut());
    xsltFreeAVTList(core::ptr::null_mut());
    xsltUninit();
    // the 7 #ifdef XSLT_REFACTORED extras (the real 1.1.45 DLL does not export them)
    assert!(xsltPointerListCreate(0).is_null());
    xsltPointerListFree(core::ptr::null_mut());
    xsltPointerListClear(core::ptr::null_mut());
    assert_eq!(
        xsltPointerListAddSize(core::ptr::null_mut(), core::ptr::null_mut(), 0),
        -1
    );
    xsltParseSequenceConstructor(core::ptr::null_mut(), core::ptr::null_mut());
    assert_eq!(
        xsltParseAnyXSLTElem(core::ptr::null_mut(), core::ptr::null_mut()),
        -1
    );
    assert_eq!(
        xsltRestoreDocumentNamespaces(core::ptr::null_mut(), core::ptr::null_mut()),
        -1
    );
}

#[test]
fn stubs_return_error_values_5() {
    let _alone = crate::apply::tests::lock();
    // xsltutils.h — property lookup, debug trace, error handlers, sorting,
    // QName handling, serialization, XPath compile, profiler, debugger. Every
    // one of the header's 39 XSLTPUBFUN names is exercised (the 4 under
    // #ifdef WITH_DEBUGGER — xsltSetDebuggerStatus, xsltSetDebuggerCallbacks,
    // xslAddCall, xslDropCall — are extras the real DLL does not export).
    // pointer returns -> NULL
    assert!(
        xsltGetNsProp(
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            core::ptr::null_mut()
        )
        .is_null()
    );
    assert!(
        xsltGetCNsProp(
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            core::ptr::null_mut()
        )
        .is_null()
    );
    assert!(xsltComputeSortResult(core::ptr::null_mut(), core::ptr::null_mut()).is_null());
    assert!(
        xsltSplitQName(
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            core::ptr::null_mut()
        )
        .is_null()
    );
    assert!(xsltGetQNameURI(core::ptr::null_mut(), core::ptr::null_mut()).is_null());
    assert!(
        xsltGetQNameURI2(
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            core::ptr::null_mut()
        )
        .is_null()
    );
    assert!(xsltXPathCompile(core::ptr::null_mut(), core::ptr::null_mut()).is_null());
    assert!(xsltXPathCompileFlags(core::ptr::null_mut(), core::ptr::null_mut(), 0).is_null());
    assert!(xsltGetProfileInformation(core::ptr::null_mut()).is_null());
    // int returns -> -1
    assert_eq!(
        xsltGetUTF8Char(core::ptr::null_mut(), core::ptr::null_mut()),
        -1
    );
    assert_eq!(
        xsltGetUTF8CharZ(core::ptr::null_mut(), core::ptr::null_mut()),
        -1
    );
    assert_eq!(xsltDebugGetDefaultTrace(), -1);
    assert_eq!(xsltSetCtxtParseOptions(core::ptr::null_mut(), 0), -1);
    assert_eq!(
        xsltSaveResultTo(
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            core::ptr::null_mut()
        ),
        -1
    );
    assert_eq!(
        xsltSaveResultToFilename(
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            0
        ),
        -1
    );
    assert_eq!(
        xsltSaveResultToFile(
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            core::ptr::null_mut()
        ),
        -1
    );
    assert_eq!(
        xsltSaveResultToFd(0, core::ptr::null_mut(), core::ptr::null_mut()),
        -1
    );
    assert_eq!(
        xsltSaveResultToString(
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            core::ptr::null_mut()
        ),
        -1
    );
    assert_eq!(xsltGetDebuggerStatus(), 0);
    assert_eq!(xsltSetDebuggerCallbacks(0, core::ptr::null_mut()), -1);
    assert!(xsltTimestamp() >= 0);
    // void returns
    xsltDebugSetDefaultTrace(-1);
    xsltPrintErrorContext(
        core::ptr::null_mut(),
        core::ptr::null_mut(),
        core::ptr::null_mut(),
    );
    xsltMessage(
        core::ptr::null_mut(),
        core::ptr::null_mut(),
        core::ptr::null_mut(),
    );
    xsltSetGenericErrorFunc(core::ptr::null_mut(), core::ptr::null_mut());
    xsltSetGenericDebugFunc(core::ptr::null_mut(), core::ptr::null_mut());
    xsltSetTransformErrorFunc(
        core::ptr::null_mut(),
        core::ptr::null_mut(),
        core::ptr::null_mut(),
    );
    // SAFETY: a format without conversions takes no arguments; every pointer may be NULL.
    unsafe {
        xsltTransformError(
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            c"a message of the export test\n".as_ptr(),
        );
    }
    xsltDocumentSortFunction(core::ptr::null_mut());
    // The global sort handler is process-wide (xsltutils.c:1430); the lock
    // serialises this reset against sortlocale's handler test.
    let _guard = crate::sortlocale::SORT_FUNC_LOCK
        .lock()
        .expect("sort func lock");
    xsltSetSortFunc(core::ptr::null_mut());
    drop(_guard);
    xsltSetCtxtSortFunc(core::ptr::null_mut(), core::ptr::null_mut());
    xsltSetCtxtLocaleHandlers(
        core::ptr::null_mut(),
        core::ptr::null_mut(),
        core::ptr::null_mut(),
        core::ptr::null_mut(),
    );
    xsltDefaultSortFunction(core::ptr::null_mut(), core::ptr::null_mut(), 0);
    xsltDoSortFunction(core::ptr::null_mut(), core::ptr::null_mut(), 0);
    xsltSaveProfiling(core::ptr::null_mut(), core::ptr::null_mut());
    xsltCalibrateAdjust(0);
    xsltSetDebuggerStatus(0);
    xslDropCall();
}

/// A CStr literal as an `xmlChar *` (the pointee signedness differs, the
/// pointer does not).
fn cz(s: &core::ffi::CStr) -> *const XmlChar {
    s.as_ptr() as *const XmlChar
}

/// The test's refusing callback (security.c:231-237's shape).
unsafe extern "C" fn refuse(_sec: *mut c_void, _ctxt: *mut c_void, _value: *const c_char) -> c_int {
    0
}

/// The two check exports answer through the block the HOST passed
/// (security.c:351-478): a NULL URL answers -1 (the C would dereference it —
/// the recorded safe divergence), a NULL block skips every check (1), and a
/// forbidding slot refuses (0). The refusal lines print on stderr (unscored).
#[test]
fn the_check_exports_answer_the_passed_block() {
    let _guard = crate::apply::tests::lock();
    // SAFETY: the block is ours (freed once below); the callback is this
    // module's; the NULL ctxt is never called (the block's slots decide).
    unsafe {
        // NULL URL → -1 on both roads.
        assert_eq!(
            xsltCheckRead(
                core::ptr::null_mut(),
                core::ptr::null_mut(),
                core::ptr::null()
            ),
            -1
        );
        assert_eq!(
            xsltCheckWrite(
                core::ptr::null_mut(),
                core::ptr::null_mut(),
                core::ptr::null()
            ),
            -1
        );
        // A NULL block skips every check: the read answers 1 (:436), and the
        // write's network arm (:392-401) skips too — no directory is created.
        assert_eq!(
            xsltCheckRead(core::ptr::null_mut(), core::ptr::null_mut(), cz(c"a.xml")),
            1
        );
        assert_eq!(
            xsltCheckWrite(
                core::ptr::null_mut(),
                core::ptr::null_mut(),
                cz(c"http://h/o.xml")
            ),
            1
        );
        // READ_FILE = 1 (security.h:38) forbids a local read (:424-436): 0.
        let sec = crate::secprefs::new_security_prefs();
        assert!(!sec.is_null());
        assert_eq!(
            crate::secprefs::set_security_prefs(sec, 1, refuse as *const () as *mut c_void),
            0
        );
        assert_eq!(xsltCheckRead(sec, core::ptr::null_mut(), cz(c"a.xml")), 0);
        // WRITE_FILE = 2 forbids the write (:296-306): 0 — the check fires
        // BEFORE the directory walk, so nothing is created and the cwd is not
        // touched.
        assert_eq!(
            crate::secprefs::set_security_prefs(sec, 2, refuse as *const () as *mut c_void),
            0
        );
        assert_eq!(xsltCheckWrite(sec, core::ptr::null_mut(), cz(c"o.xml")), 0);
        crate::secprefs::free_security_prefs(sec);
    }
}

/// Every export in the export tables runs its body under the panic guard: a
/// body that does not start with `ffi_guard!` would let a panic unwind into
/// the host and abort the process. The scan mirrors the gate's own check
/// (whitespace and `//` comment lines may precede the guard).
#[test]
fn every_export_body_runs_under_the_panic_guard() {
    let _guard = crate::apply::tests::lock();
    for (file, src) in [
        ("exports.rs", include_str!("../exports.rs")),
        ("exports/tail.rs", include_str!("tail.rs")),
    ] {
        let needle = "pub extern \"C\" fn ";
        let total = src.matches(needle).count();
        let mut unwrapped: Vec<&str> = Vec::new();
        let mut scanned = 0;
        let mut rest = src;
        while let Some(i) = rest.find(needle) {
            scanned += 1;
            let after = &rest[i + "pub extern \"C\" fn ".len()..];
            let name = after.split('(').next().unwrap_or(after);
            let brace = match after.find('{') {
                Some(b) => b,
                None => break,
            };
            let mut body = &after[brace + 1..];
            loop {
                let trimmed = body.trim_start();
                match trimmed.strip_prefix("//").and_then(|c| c.find('\n')) {
                    // The newline index is relative to the text AFTER the two slashes.
                    Some(nl) => body = &trimmed[nl + 2..],
                    None => {
                        if !trimmed.starts_with("ffi_guard!") {
                            unwrapped.push(name);
                        }
                        break;
                    }
                }
            }
            rest = &after[brace + 1..];
        }
        // The scan must have seen every export: a shorter walk would pass vacuously.
        assert_eq!(scanned, total, "{file}: the guard scan walked past exports");
        assert!(
            unwrapped.is_empty(),
            "{file}: exports without the guard: {unwrapped:?}"
        );
    }
}
