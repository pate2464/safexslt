//! A C library with libexslt's public interface, so that programs linked against
//! libexslt can use safexslt unchanged: this crate builds `exslt.dll`, the drop-in
//! for the real `libexslt.dll`.
//!
//! Like the real library, the EXSLT functions exist for a C program only after it
//! called [`exsltRegisterAll`] or one of the per-module `exslt*Register` entry
//! points. Each register point hands the module's functions and elements to OUR
//! libxslt.dll (the `xslt*` names imported below), so the registration lands in the
//! same library the host transforms with.
//!
//! This is the only crate, besides `safexslt-capi`, that may contain `unsafe` code
//! or import C functions; it imports `xslt*` names from our libxslt.dll (never
//! libxslt's own XPath/parsing/serialising). See ARCHITECTURE.md in the repository
//! root.
//!
//! The common, crypto, dynamic, math, sets, strings, functions, saxon and
//! dates-and-times modules are ported; their registrations land in our
//! libxslt.dll. The version variables are real now.

// `expect` stays possible: its text says why the value is always there.
#![cfg_attr(not(test), deny(clippy::unwrap_used))]
// The export names keep libexslt's C names (exsltCommonRegister, ...).
#![allow(non_snake_case)]

// The panic guard's macro must be in scope before the exports whose bodies run
// through it, so it is declared ahead of everything else.
#[macro_use]
mod guard;

mod common;
mod crypto;
mod date;
mod date_dur;
mod date_fmt;
// The macOS dylib argument chooser; test-only here (the build script includes the
// same file to emit the arguments), so production builds carry no dead code.
#[cfg(test)]
mod dylib_args;
mod dynamic;
#[cfg(test)]
mod export_names;
mod functions;
// The eval-to-object road for `func:result` selects: the C imports and the
// engine dependency it evaluates with.
mod hosteval;
mod layout;
mod layout_checks;
mod math;
mod saxon;
mod sets;
mod strings;

use core::ffi::{c_char, c_int, c_void};

// ---------------------------------------------------------------------------
// Version variables (exported DATA symbols). The host reads these through the
// export table. Values are the judge's libexslt 0.8.25 over libxslt 1.1.45 and
// libxml2 2.11.9 (exslt.c:9-13; exsltconfig.h / xsltconfig.h / xmlversion.h).
// ---------------------------------------------------------------------------

/// `exsltLibraryVersion` (exslt.c:9): `LIBEXSLT_VERSION_STRING` + extra = "825".
/// A raw pointer is not `Sync`, so it is a `static mut` (the shape `safexslt-capi`
/// uses for `xsltEngineVersion`); readers go through an `unsafe` block.
#[unsafe(no_mangle)]
pub static mut exsltLibraryVersion: *const c_char = c"825".as_ptr();

/// `exsltLibexsltVersion` (exslt.c:11): `LIBEXSLT_VERSION` = 825.
#[unsafe(no_mangle)]
pub static exsltLibexsltVersion: c_int = 825;

/// `exsltLibxsltVersion` (exslt.c:12): `LIBXSLT_VERSION` = 10145.
#[unsafe(no_mangle)]
pub static exsltLibxsltVersion: c_int = 10145;

/// `exsltLibxmlVersion` (exslt.c:13): `LIBXML_VERSION` = 21109.
#[unsafe(no_mangle)]
pub static exsltLibxmlVersion: c_int = 21109;

// ---------------------------------------------------------------------------
// The libxslt imports. `exsltRegisterAll` calls `xsltInitGlobals` first (exslt.c:22),
// exactly as the real library does, so this crate reaches OUR libxslt.dll. The
// import links through raw-dylib against `libxslt.dll` (the drop-in name the
// host loads our library under) on Windows and through `-lxslt` elsewhere.
// ---------------------------------------------------------------------------
#[cfg_attr(windows, link(name = "libxslt", kind = "raw-dylib"))]
#[cfg_attr(not(windows), link(name = "xslt"))]
unsafe extern "C" {
    /// `xsltInitGlobals` (called at exslt.c:22): initialises libxslt's
    /// process-global extension registries. A no-op in our library today.
    pub fn xsltInitGlobals();
}

// ---------------------------------------------------------------------------
// The per-module register entry points (exslt.h:81-91). Each hands its module to
// our libxslt.dll. Every module is ported now; each export runs its module's
// registration.
// ---------------------------------------------------------------------------

/// `exsltCommonRegister` (common.c:112-124): registers `node-set`,
/// `object-type` and the `exsl:document` element under
/// EXSLT_COMMON_NAMESPACE — the port lives in [`crate::common`].
#[unsafe(no_mangle)]
pub extern "C" fn exsltCommonRegister() {
    ffi_guard!("exsltCommonRegister", common::register_common())
}

/// `exsltCryptoRegister` (crypto.c:775-792): registers the five crypto functions
/// (`md4`, `md5`, `sha1`, `rc4_encrypt`, `rc4_decrypt`) under
/// EXSLT_CRYPTO_NAMESPACE — the port lives in [`crate::crypto`].
#[unsafe(no_mangle)]
pub extern "C" fn exsltCryptoRegister() {
    ffi_guard!("exsltCryptoRegister", crypto::register_crypto())
}

/// `exsltMathRegister` (math.c:1027-1083): registers the eighteen math functions
/// under EXSLT_MATH_NAMESPACE — the port lives in [`crate::math`].
#[unsafe(no_mangle)]
pub extern "C" fn exsltMathRegister() {
    ffi_guard!("exsltMathRegister", math::register_math())
}

/// `exsltSetsRegister` (sets.c:258-278): registers the six sets functions
/// under EXSLT_SETS_NAMESPACE — the port lives in [`crate::sets`].
#[unsafe(no_mangle)]
pub extern "C" fn exsltSetsRegister() {
    ffi_guard!("exsltSetsRegister", sets::register_sets())
}

/// `exsltFuncRegister` (functions.c:822-837): registers `func:function` and
/// `func:result` under EXSLT_FUNCTIONS_NAMESPACE — the port lives in
/// [`crate::functions`].
#[unsafe(no_mangle)]
pub extern "C" fn exsltFuncRegister() {
    ffi_guard!("exsltFuncRegister", functions::register_func())
}

/// `exsltStrRegister` (strings.c:820-846): registers the eight strings functions
/// under EXSLT_STRINGS_NAMESPACE — the port lives in [`crate::strings`].
#[unsafe(no_mangle)]
pub extern "C" fn exsltStrRegister() {
    ffi_guard!("exsltStrRegister", strings::register_str())
}

/// `exsltDateRegister` (date.c:3760-3838): registers the dates-and-times module
/// under EXSLT_DATE_NAMESPACE — the port lives in [`crate::date`].
#[unsafe(no_mangle)]
pub extern "C" fn exsltDateRegister() {
    ffi_guard!("exsltDateRegister", date::register_date())
}

/// `exsltSaxonRegister` (saxon.c:298-318): registers the saxon module — its
/// per-transform compiled-expression cache and the five functions (`expression`,
/// `eval`, `evaluate`, `line-number`, `systemId`) under SAXON_NAMESPACE
/// (exslt.h:79) — the port lives in [`crate::saxon`].
#[unsafe(no_mangle)]
pub extern "C" fn exsltSaxonRegister() {
    ffi_guard!("exsltSaxonRegister", saxon::register_saxon())
}

/// `exsltDynRegister` (dynamic.c:287-296): registers `evaluate` and `map`
/// under EXSLT_DYNAMIC_NAMESPACE — the port lives in [`crate::dynamic`].
#[unsafe(no_mangle)]
pub extern "C" fn exsltDynRegister() {
    ffi_guard!("exsltDynRegister", dynamic::register_dyn())
}

/// `exsltRegisterAll` (exslt.c:20-34): initialises libxslt's globals, then
/// registers every module. The order matches exslt.c exactly.
#[unsafe(no_mangle)]
pub extern "C" fn exsltRegisterAll() {
    ffi_guard!("exsltRegisterAll", {
        // SAFETY: [`xsltInitGlobals`] is libxslt's own idempotent init; calling it
        // through the import is the same call exslt.c:22 makes.
        unsafe {
            xsltInitGlobals();
        }
        exsltCommonRegister();
        exsltCryptoRegister();
        exsltMathRegister();
        exsltSetsRegister();
        exsltFuncRegister();
        exsltStrRegister();
        exsltDateRegister();
        exsltSaxonRegister();
        exsltDynRegister();
    })
}

// ---------------------------------------------------------------------------
// The per-context XPath register entry points (exslt.h:95-102). Each registers its
// module's functions under a caller-chosen prefix in one XPath context, for use
// OUTSIDE XSLT. A missing context or prefix answers libexslt's failure value (-1,
// date.c:3955) — the same value the real library answers in that case.
// ---------------------------------------------------------------------------

/// `exsltDateXpathCtxtRegister` (date.c:3845-3956): registers the date module's
/// functions in `ctxt` under `prefix`, for use outside XSLT — the port lives in
/// [`crate::date`].
#[unsafe(no_mangle)]
pub extern "C" fn exsltDateXpathCtxtRegister(ctxt: *mut c_void, prefix: *const c_char) -> c_int {
    ffi_guard!(
        "exsltDateXpathCtxtRegister",
        date::register_date_xpath_ctxt(ctxt, prefix)
    )
}

/// `exsltMathXpathCtxtRegister` (math.c:1090-1173): registers the math module's
/// functions in `ctxt` under `prefix`, for use outside XSLT — the port lives in
/// [`crate::math`].
#[unsafe(no_mangle)]
pub extern "C" fn exsltMathXpathCtxtRegister(ctxt: *mut c_void, prefix: *const c_char) -> c_int {
    ffi_guard!(
        "exsltMathXpathCtxtRegister",
        math::register_math_xpath_ctxt(ctxt, prefix)
    )
}

/// `exsltSetsXpathCtxtRegister` (sets.c:285-320): registers the six sets
/// functions in `ctxt` under `prefix`, for use outside XSLT — the port lives in
/// [`crate::sets`].
#[unsafe(no_mangle)]
pub extern "C" fn exsltSetsXpathCtxtRegister(ctxt: *mut c_void, prefix: *const c_char) -> c_int {
    ffi_guard!(
        "exsltSetsXpathCtxtRegister",
        sets::register_sets_xpath_ctxt(ctxt, prefix)
    )
}

/// `exsltStrXpathCtxtRegister` (strings.c:853-884): registers the strings
/// module's five context-safe functions in `ctxt` under `prefix`, for use
/// outside XSLT — the port lives in [`crate::strings`].
#[unsafe(no_mangle)]
pub extern "C" fn exsltStrXpathCtxtRegister(ctxt: *mut c_void, prefix: *const c_char) -> c_int {
    ffi_guard!(
        "exsltStrXpathCtxtRegister",
        strings::register_str_xpath_ctxt(ctxt, prefix)
    )
}

// ---------------------------------------------------------------------------
// Test-only: serialize the tests that touch libxslt's GLOBAL extension
// registry. Several tests register the same entries and look them up, and
// libxslt's own mutex only exists after `xsltInitGlobals`, so concurrent
// tests would race on the global hash (an element lookup can return NULL
// mid-update). One test at a time keeps the registry deterministic.
// ---------------------------------------------------------------------------

#[cfg(test)]
pub(crate) static EXSLT_REG_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Take the registry lock, recovering from a poisoned lock so a panic in one
/// test does not cascade into the others as a confusing "poisoned" message.
#[cfg(test)]
pub(crate) fn exslt_reg_lock() -> std::sync::MutexGuard<'static, ()> {
    match EXSLT_REG_LOCK.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::ffi::CStr;

    #[test]
    fn the_version_variables_carry_the_libexslt_values() {
        assert_eq!(exsltLibexsltVersion, 825);
        assert_eq!(exsltLibxsltVersion, 10145);
        assert_eq!(exsltLibxmlVersion, 21109);
        // SAFETY: [`exsltLibraryVersion`] is a NUL-terminated static C string.
        assert_eq!(
            unsafe { CStr::from_ptr(exsltLibraryVersion) }
                .to_str()
                .unwrap(),
            "825"
        );
    }

    #[test]
    fn the_saxon_register_export_runs_without_a_panicking_body() {
        // Every module's registration is pinned in its own module (those write
        // the global registry, so they ride the lock there); this call only
        // proves the saxon export's body runs without panicking.
        let _guard = crate::exslt_reg_lock();
        exsltSaxonRegister();
    }

    #[test]
    fn register_all_runs_without_a_panicking_body() {
        // Serializes against the other registry-touching tests (see the lock).
        let _guard = crate::exslt_reg_lock();
        // On Windows this rides the xsltInitGlobals import; the test process has
        // the real libxslt.dll on PATH (the gate puts third_party/capi/bin there),
        // and xsltInitGlobals is idempotent, so the call is safe here.
        exsltRegisterAll();
    }

    #[test]
    fn the_xpath_ctxt_registers_answer_the_failure_value() {
        assert_eq!(
            exsltDateXpathCtxtRegister(core::ptr::null_mut(), core::ptr::null()),
            -1
        );
        assert_eq!(
            exsltMathXpathCtxtRegister(core::ptr::null_mut(), core::ptr::null()),
            -1
        );
        assert_eq!(
            exsltSetsXpathCtxtRegister(core::ptr::null_mut(), core::ptr::null()),
            -1
        );
        assert_eq!(
            exsltStrXpathCtxtRegister(core::ptr::null_mut(), core::ptr::null()),
            -1
        );
    }
}
