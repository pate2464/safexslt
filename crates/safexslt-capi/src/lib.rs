//! A C library with libxslt's public interface, so that programs linked against libxslt can use safexslt unchanged.
//!
//! The host passes and receives libxml2 documents: [`copyin`] and [`copyout`] translate between them and the engine's own tree. This is
//! the only crate that may contain `unsafe` code or import C functions.
//!
//! See ARCHITECTURE.md in the repository root, section "The C library".

// `expect` stays possible: its text says why the value is always there.
#![cfg_attr(not(test), deny(clippy::unwrap_used))]

// The panic guard's macro must be in scope before the modules whose exports
// run their bodies through it, so it is declared ahead of the alphabetical list.
#[macro_use]
mod guard;

pub mod apply;
pub mod avtex;
#[cfg(test)]
mod capi_corpus;
mod channel;
mod compexpr;
pub mod context;
pub mod copyin;
pub mod copyout;
mod cprintf;
pub mod documents;
// The macOS dylib argument chooser; test-only here (the build script includes the
// same file to emit the arguments), so production builds carry no dead code.
mod dtdout;
mod dtdtext;
#[cfg(test)]
mod dylib_args;
pub mod embedded;
pub mod errhook;
// The macOS exported-symbol list generator; test-only here (the build script
// includes the same file to write the list), so production builds carry no dead
// code.
#[cfg(test)]
mod exported_symbols;
mod exports;
pub mod extdata;
pub mod extreg;
pub mod fixup;
mod foreign;
mod frags;
pub mod globals;
pub mod hostext;
pub mod hostfn;
pub mod hostio;
pub mod hostsort;
mod later;
mod layout_checks;
pub mod lesser;
pub mod libxml2;
pub mod libxslt;
pub mod live;
pub mod loader;
pub mod memcount;
pub mod numbers;
pub mod params;
pub mod pattern;
pub mod precomp;
pub mod profrows;
pub mod pump;
pub mod rvt;
pub mod save;
pub mod seam;
pub mod secprefs;
pub mod sortfunc;
pub mod sortlocale;
pub mod sortresult;
pub mod sourceflags;
pub mod strip;
pub mod stylesheet;
pub mod template;
pub mod utils;
#[cfg(test)]
mod version_script;
mod worker;
pub mod xpatheval;
pub mod xpthooks;
pub mod xsltfuncs;

// apply      — xsltApplyStylesheet + xsltApplyStylesheetUser
// avtex      — xsltEvalAttrValueTemplate: the host's AVT read of an instruction attribute
// context    — xsltNewTransformContext + xsltFreeTransformContext + xsltSetCtxtParseOptions
// copyin     — copy-IN: host libxml2 doc → arena Document + the side table
// copyout    — copy-OUT: arena result Document → host libxml2 doc + the side table
// documents  — xsltNewDocument + xsltNewStyleDocument + xsltFindDocument: the ctxt/style document lists
// embedded   — xsltLoadStylesheetPI: the <?xml-stylesheet?> PI road
// errhook    — the error-handler storage + the handler selection the engine's sink runs
// exports    — the exported C ABI: every libxslt public symbol
// extdata    — the extension-module data road: style/ctxt extInfos + the four callbacks
// extreg     — the extension registry: module + element registration/lookup
// frags      — the host's copies of documents that only the engine has
// guard      — the panic guard: ffi_guard! + the failure value of each return shape
// hostext    — the HOST-EXTENSION hook: resolve + dispatch an ext element to the host's C callback
// hostfn     — the HOST-FUNCTION exchange's value road: argument/result ↔ libxml2 object conversion
// libxml2    — libxml2 interop foundation: mirrors + raw-dylib imports
// libxslt    — libxslt struct mirrors, GENERATED from xsltInternals.h
// live       — the LIVE-CONTEXT park: the run's context + the input's reverse table
// loader     — xsltSetLoaderFunc: the HOST document LOADER store + the hook the engine's document() road runs
// memcount   — the live-block counter: a counting allocator the repeated-build soak installs over libxml2's, so a leak shows up as growth
// numbers    — xsltFormatNumberConversion: the host's decimal-format chain read field by field
// params     — xsltEval/QuoteUserParams + xsltEval/QuoteOneUserParam
// pattern    — xsltCompilePattern + xsltTestCompMatchList + xsltFreeCompMatchList: the engine's compile_pattern/test_comp_match_list behind an opaque list
// profrows   — the profiling rows' per-context park: the two profiling exports read them back after a profiled run
// pump       — the caller-thread dispatch for HOST callbacks: the engine walk stays on the worker, the callback crosses to the caller's thread
// save       — xsltSaveResultToString + xsltSaveResultToFile
// seam       — the RESULT-TREE seam's capi twin mirror
// secprefs   — the security-preference block: the five slots + the default
// sortfunc   — xsltDoSortFunction + xsltDefaultSortFunction: the dispatch + the shell sort over the HOST's nodeList
// sortlocale — xsltSetSortFunc/SetCtxtSortFunc/SetCtxtLocaleHandlers + the creation-time locale defaults (the engine's collate shape)
// strip      — xsl:strip-space on the HOST's source doc, in place
// stylesheet — xsltParseStylesheetDoc + xsltFreeStylesheet
// template   — xsltApplyOneTemplate: a sequence constructor run outside the walk
// utils      — the pure xsltutils.c reads: GetNsProp/GetQNameURI/SplitQName/GetUTF8Char
// version_script — (test-only) the Linux link's symbol version script, parsed and pinned
// xpatheval  — xsltEvalXPathString/Ns + xsltEvalXPathPredicate: the host's XPath eval at ctxt->node
// xpthooks   — the xpathCtxt lookup hooks: varLookup/funcLookup bodies (xsltXPathVariableLookup/xsltXPathFunctionLookup shapes)
