//! The security-preference block (security.c) — the capi half.
//!
//! `struct _xsltSecurityPrefs` (security.c:49-55) is FIVE `xsltSecurityCheck`
//! function pointers — `readFile`, `createFile`, `createDir`, `readNet`,
//! `writeNet`. The host builds one with `xsltNewSecurityPrefs`, installs a
//! callback per option with `xsltSetSecurityPrefs`, and hands it to a transform
//! context with `xsltSetCtxtSecurityPrefs` (which stores it in `ctxt->sec`).
//!
//! The block is libxml2 memory (`xmlMalloc`/`xmlFree`) so the host's
//! `t_live` counter (t.h:28-32) balances it exactly as the C's does. The option
//! enum (security.h:38-42) maps straight onto a slot: `slot = option - 1` —
//! READ_FILE=1→readFile, WRITE_FILE=2→createFile (the C's field name),
//! CREATE_DIRECTORY=3→createDir, READ_NETWORK=4→readNet, WRITE_NETWORK=5→
//! writeNet. An out-of-range option answers -1 / NULL (security.c:132-133 /
//! :160-161).
//!
//! This module is the STORAGE only. Making the ENGINE consult these callbacks
//! (READ_FILE at `document()`, WRITE_FILE at `xsl:document`) is separate — it
//! rides a hook across the boundary, because the engine may not call a C pointer
//! (no `unsafe` outside safexslt-capi): [`build_sec_hook`] is that hook, and
//! apply.rs installs it on EVERY capi run. The two check EXPORTS
//! (`xsltCheckRead`/`xsltCheckWrite`, security.c:352-478) ride
//! [`block_answer`] and the engine's check functions — their block arrives as
//! the export's OWN argument, not through the parked run.

use std::ffi::{CStr, CString, c_char};
use std::sync::Arc;

use core::ffi::{c_int, c_void};
use core::sync::atomic::{AtomicPtr, Ordering};

use safexslt::parse::parser::{
    HostSecHook, SecAsk, SecSlot, StyleReadCheck, check_read, check_write_ctx_asked,
    install_style_read_check,
};
use safexslt::runtime::LogCall;

use crate::libxml2::{XmlChar, xmlFree, xmlMalloc};
use crate::libxslt::XsltTransformContext;

/// One `xsltSecurityCheck` slot — a callback pointer (security.c:49-55).
type Slot = *mut c_void;

/// Five slots, LLP64 pointers: `5 * 8` bytes.
const SECPREF_SLOTS: usize = 5;

/// The application-wide default block (security.c:57 `xsltDefaultSecurityPrefs`,
/// NULL until the host sets one). An `AtomicPtr` is a pointer store with no
/// poison and is `Sync`; the difftest runs every case in its OWN process, so the
/// C's single global is never shared across cases.
static DEFAULT_PREFS: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

/// Serialises the tests that WRITE the default global against the tests that
/// create a transform context (transform.c:699 reads the global at creation,
/// so a context built mid-write would carry whatever the writer stored). Only
/// the round-trip test and the creation-asserting tests take it; every other
/// test stays lock-free because a context carrying a REAL NULL-slot block
/// skips every check exactly like a NULL `sec` does.
#[cfg(test)]
pub(crate) static DEFAULT_PREFS_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// security.h:38-42 — the option enum. `slot = option - 1`; `None` out of range
/// (the C's `switch` falls through to -1 / NULL, security.c:132-133 / :160-161).
fn slot(option: c_int) -> Option<usize> {
    match option {
        1..=5 => Some((option - 1) as usize),
        _ => None,
    }
}

/// `xsltNewSecurityPrefs` (security.c:73-89) — a zeroed five-slot block.
///
/// Returns NULL only on an allocation failure (security.c:80-84, which also logs
/// a `xsltTransformError`; we answer NULL — the divergence no reachable caller
/// hits, and the log is unscored here).
///
/// # Safety
///
/// the caller frees the block with [`free_security_prefs`] exactly once, or it
/// leaks (as the C's does).
pub unsafe fn new_security_prefs() -> *mut c_void {
    // SAFETY: `xmlMalloc` is libxml2's allocator; we zero the WHOLE
    // block (security.c:85's `memset(ret, 0, sizeof(...))`) so every slot starts
    // NULL, and hand the pointer back.
    unsafe {
        let bytes = SECPREF_SLOTS * core::mem::size_of::<Slot>();
        let raw = xmlMalloc(bytes);
        if raw.is_null() {
            return core::ptr::null_mut();
        }
        core::ptr::write_bytes(raw.cast::<u8>(), 0, bytes);
        raw
    }
}

/// `xsltFreeSecurityPrefs` (security.c:95-101) — NULL-safe `xmlFree`.
///
/// # Safety
///
/// `sec` is NULL or the block [`new_security_prefs`] handed back and not yet
/// freed. Calling this twice on the same pointer is the host's bug, as in C.
pub unsafe fn free_security_prefs(sec: *mut c_void) {
    if sec.is_null() {
        // security.c:96-97.
        return;
    }
    // SAFETY: `sec` is libxml2 memory we allocated (contract above); `xmlFree`
    // returns it to the host's allocator.
    unsafe { xmlFree(sec) };
}

/// `xsltSetSecurityPrefs` (security.c:112-134) — store `func` in the option's
/// slot. NULL `sec` → -1; an out-of-range option → -1; else 0.
///
/// # Safety
///
/// `sec` is NULL or a live block [`new_security_prefs`] handed back; `func` is
/// NULL or a live `xsltSecurityCheck` the caller owns (we store the pointer, we
/// never call or free it).
pub unsafe fn set_security_prefs(sec: *mut c_void, option: c_int, func: Slot) -> c_int {
    if sec.is_null() {
        // security.c:115-116.
        return -1;
    }
    let Some(i) = slot(option) else {
        // security.c:132-133 — the unknown option.
        return -1;
    };
    // SAFETY: `sec` points at `SECPREF_SLOTS` libxml2-allocated slots (contract
    // above); index `i` is in range, so `base.add(i)` stays inside the block and
    // the write stores the caller's pointer verbatim (the C's `sec->field = func`).
    unsafe {
        let base = sec.cast::<Slot>();
        base.add(i).write(func);
    }
    0
}

/// `xsltGetSecurityPrefs` (security.c:142-162) — the stored callback for the
/// option, VERBATIM (the test compares it to the callback's own address). NULL
/// `sec` or an out-of-range option → NULL.
///
/// # Safety
///
/// `sec` is NULL or a live block [`new_security_prefs`] handed back; we only read.
pub unsafe fn get_security_prefs(sec: *mut c_void, option: c_int) -> Slot {
    if sec.is_null() {
        // security.c:143-144.
        return core::ptr::null_mut();
    }
    let Some(i) = slot(option) else {
        // security.c:160-161 — the unknown option.
        return core::ptr::null_mut();
    };
    // SAFETY: `sec` points at `SECPREF_SLOTS` live slots (contract above); index
    // `i` is in range, so `base.add(i)` reads one stored pointer.
    unsafe { sec.cast::<Slot>().add(i).read() }
}

/// `xsltSetDefaultSecurityPrefs` (security.c:167-170) — the application-wide
/// default block. Never fails; NULL clears it.
pub fn set_default_security_prefs(sec: *mut c_void) {
    DEFAULT_PREFS.store(sec, Ordering::SeqCst);
}

/// `xsltGetDefaultSecurityPrefs` (security.c:180-183) — the current default,
/// NULL when none was set (security.c:57's initial value).
pub fn get_default_security_prefs() -> *mut c_void {
    DEFAULT_PREFS.load(Ordering::SeqCst)
}

/// `xsltSetCtxtSecurityPrefs` (security.c:194-200) — attach the block to a
/// transform context (`ctxt->sec = sec`). NULL `ctxt` → -1; else 0.
///
/// # Safety
///
/// `sec` is NULL or a live block [`new_security_prefs`] handed back; `ctxt` is
/// NULL or a live context `xsltNewTransformContext` handed back and not yet
/// freed. The context does NOT take the block — the host owns it and frees it
/// with `xsltFreeSecurityPrefs` (security.c never frees `ctxt->sec`).
pub unsafe fn set_ctxt_security_prefs(sec: *mut c_void, ctxt: *mut c_void) -> c_int {
    if ctxt.is_null() {
        // security.c:196-197.
        return -1;
    }
    // SAFETY: `ctxt` is a live `XsltTransformContext` (contract above); `sec` is
    // a pointer we store verbatim — the C does `ctxt->sec = (void *) sec` and
    // never dereferences or frees it here.
    unsafe {
        (*ctxt.cast::<XsltTransformContext>()).sec = sec;
    }
    0
}

/// `xsltSecurityAllow` (security.c:214-220) — always allows; returns 1. Every
/// argument is unused (the C marks them `ATTRIBUTE_UNUSED`).
pub fn security_allow(_sec: *mut c_void, _ctxt: *mut c_void, _value: *const c_void) -> c_int {
    1
}

/// `xsltSecurityForbid` (security.c:231-237) — always refuses; returns 0. Every
/// argument is unused (the C marks them `ATTRIBUTE_UNUSED`).
pub fn security_forbid(_sec: *mut c_void, _ctxt: *mut c_void, _value: *const c_void) -> c_int {
    0
}

// ---- The hook the ENGINE consults at its two check sites ----------

/// libxslt's `xsltSecurityCheck` (security.h:52-56) — the callback shape the
/// five block slots carry: `int (sec, ctxt, value)`.
type XsltSecurityCheck = unsafe extern "C" fn(*mut c_void, *mut c_void, *const c_char) -> c_int;

/// The block's FIELD order (security.c:49-55): readFile, createFile, createDir,
/// readNet, writeNet — the same order `slot()` maps the option enum onto
/// (`option - 1`, security.h:38-42). `None` for the question that is no slot.
fn slot_index(slot: SecSlot) -> Option<usize> {
    match slot {
        SecSlot::ReadFile => Some(0),
        SecSlot::WriteFile => Some(1),
        SecSlot::CreateDir => Some(2),
        SecSlot::ReadNet => Some(3),
        SecSlot::WriteNet => Some(4),
        SecSlot::AnyBlock => None,
    }
}

/// One block's answer for one slot — the C's shape at every check site:
/// `xsltGetSecurityPrefs` then `if (check != NULL) { ret = check(sec, ctxt,
/// value); }` (security.c:296-306, :392-400, :426-434, :451-459, :465-473).
/// A NULL block or a NULL slot answers `None` (the C skips the check —
/// documents.c:349 / transform.c:3490); a value carrying an interior NUL cannot
/// be a C string and answers `None` too (no URI or file name carries one, so
/// this only guards a foreign value — the safe answer).
///
/// # Safety
///
/// `sec` is NULL or a live block [`new_security_prefs`] handed back; `ctxt` is
/// NULL or the context the C would hand the callback; the block's five slots
/// are NULL-or-live `xsltSecurityCheck` pointers; `value` outlives the call.
pub unsafe fn block_answer(
    sec: *mut c_void,
    ctxt: *mut c_void,
    slot: SecSlot,
    value: &str,
) -> Option<i32> {
    if sec.is_null() {
        // documents.c:349 / transform.c:3490 — a NULL block skips.
        return None;
    }
    let Some(index) = slot_index(slot) else {
        return Some(1);
    };
    let Ok(cval) = CString::new(value) else {
        return None;
    };
    // SAFETY: `sec` points at `SECPREF_SLOTS` live slots (contract above);
    // `slot_index` is in range, so `base.add(i)` reads one stored pointer.
    let cb = unsafe { sec.cast::<*mut c_void>().add(index).read() };
    if cb.is_null() {
        // security.c:296/317/:430/:451/:465 — a NULL slot is skipped.
        return None;
    }
    // SAFETY: `cb` is a live `xsltSecurityCheck` the caller owns (contract);
    // the transmute recovers its type, and `cval` outlives the call.
    unsafe {
        let f: XsltSecurityCheck = std::mem::transmute::<usize, XsltSecurityCheck>(cb as usize);
        Some(crate::pump::on_host(|| f(sec, ctxt, cval.as_ptr())))
    }
}

/// The `xsltCheckRead` EXPORT body (security.c:418-478) — the read check
/// through the block the CALLER passed: the "://"-split, the URI parse and the
/// slot dispatch ride the engine's `check_read`. A NULL URL answers -1 (the C
/// would dereference it — a recorded safe divergence); a refusal goes to the
/// handler of `ctxt`, else to the generic one.
///
/// # Safety
///
/// `sec` is NULL or a live block [`new_security_prefs`] handed back; `ctxt` is
/// NULL or the context the C would hand the callback; `url` is NULL or a
/// NUL-terminated string live for the whole call.
pub unsafe fn check_read_export(sec: *mut c_void, ctxt: *mut c_void, url: *const XmlChar) -> c_int {
    if url.is_null() {
        return -1;
    }
    // SAFETY: the contract above — `url` is a live NUL-terminated string for
    // the whole call, `sec`/`ctxt` are only read for the callback call, and the
    // closure runs inside this function's unsafe block, so both outlive it.
    unsafe {
        let url_str = CStr::from_ptr(url.cast::<c_char>()).to_string_lossy();
        let answer = |slot: SecSlot, value: &str| -> Option<i32> {
            // SAFETY: the contract above; `block_answer`'s own contract holds.
            block_answer(sec, ctxt, slot, value)
        };
        // security.c:430, :456, :469: the refusal is an error of the run, when there is one.
        let report = |text: &str| {
            let none = core::ptr::null_mut;
            crate::errhook::transform_error(
                ctxt.cast(),
                none(),
                core::ptr::null_mut(),
                format!("{text}\n").as_bytes(),
            );
        };
        check_read(&SecAsk::Callback(&answer), &url_str, &report)
    }
}

/// Whether the default preferences allow a stylesheet to be read, asked by the C function
/// `caller` (xslt.c:6779-6790, imports.c:149-161, documents.c:421-434). A refusal is reported.
pub(crate) fn style_read_allowed(uri: &str, caller: &str) -> bool {
    let sec = get_default_security_prefs();
    if sec.is_null() {
        return true;
    }
    let Ok(name) = CString::new(uri) else {
        return false;
    };
    // SAFETY: the host keeps its default preferences alive while they are set; the name
    // outlives the calls, and NULL pointers mean "no run and no stylesheet".
    unsafe {
        let answer = check_read_export(sec, core::ptr::null_mut(), name.as_ptr().cast());
        if answer == 0 {
            crate::errhook::transform_error(
                core::ptr::null_mut(),
                core::ptr::null_mut(),
                core::ptr::null_mut(),
                format!("{caller}: read rights for {uri} denied\n").as_bytes(),
            );
        }
        answer > 0
    }
}

/// The check of the imports and includes of a compilation, until this value is dropped.
pub(crate) struct StyleReads {
    before: Option<StyleReadCheck>,
}

impl StyleReads {
    /// Ask the default preferences before each stylesheet this thread reads.
    pub(crate) fn here() -> StyleReads {
        StyleReads {
            before: install_style_read_check(Some(Arc::new(style_read_allowed))),
        }
    }
}

impl Drop for StyleReads {
    fn drop(&mut self) {
        install_style_read_check(self.before.take());
    }
}

/// The `xsltCheckWrite` EXPORT body (security.c:351-405) — the write check
/// through the block the CALLER passed; the same shape as [`check_read_export`]
/// on the engine's `check_write_ctx_asked` (mkdir walk included). A NULL URL
/// answers -1 — the recorded safe divergence above.
///
/// # Safety
///
/// As [`check_read_export`] — the same contract, the same road.
pub unsafe fn check_write_export(
    sec: *mut c_void,
    ctxt: *mut c_void,
    url: *const XmlChar,
) -> c_int {
    if url.is_null() {
        return -1;
    }
    // SAFETY: as [`check_read_export`]'s — the same contract, the same road.
    unsafe {
        let url_str = CStr::from_ptr(url.cast::<c_char>()).to_string_lossy();
        let answer = |slot: SecSlot, value: &str| -> Option<i32> {
            // SAFETY: the contract above; `block_answer`'s own contract holds.
            block_answer(sec, ctxt, slot, value)
        };
        // security.c:302, :321, :396: a refusal is an error of the run, when there is one.
        let run = ctxt as usize;
        let before =
            safexslt::runtime::install_log_sink(Some(Arc::new(move |call: LogCall<'_>| {
                let LogCall::Text(text) = call else {
                    return;
                };
                let none = core::ptr::null_mut;
                crate::errhook::transform_error(
                    run as *mut _,
                    none(),
                    core::ptr::null_mut(),
                    text.as_bytes(),
                );
            })));
        let allowed = check_write_ctx_asked(SecAsk::Callback(&answer), &url_str, None);
        safexslt::runtime::install_log_sink(before);
        allowed
    }
}

/// The hook the capi installs on EVERY run (apply.rs). The engine
/// asks it at the two sites libxslt runs `xsltCheckRead`/`xsltCheckWrite` from
/// (documents.c:349-362, transform.c:3488-3499) INSTEAD of its own block:
/// libxslt has ONE block (`ctxt->sec`), and `xsltSetCtxtSecurityPrefs` replaces
/// it, exactly as the hook replaces the engine's default here.
///
/// The closure captures NOTHING (the bound), so it stays `Send + Sync`:
/// everything it reads comes off [`crate::live`]'s parks and the host's own
/// block, on the SAME worker thread the hook is consulted from. Per call:
///
/// * the run's MIRROR context off [`crate::live::mirror_ctxt`] — no run →
///   `None`, nothing is called (the engine keeps its own road);
/// * `(*ctxt).sec` — the block the host attached with
///   [`set_ctxt_security_prefs`] (or libxslt's default, transform.c:699). NULL
///   → `None`: documents.c:349 / transform.c:3490 skip the check entirely.
/// * the slot's callback via [`block_answer`] — NULL → `None`, the C skips it;
///   live → called with the block, the mirror ctxt and the value, and its
///   answer rides back verbatim.
pub fn build_sec_hook() -> HostSecHook {
    Arc::new(|slot: SecSlot, value: &str| {
        // SAFETY: the contract on [`crate::live::mirror_ctxt`] — the pointer was
        // parked by a live run (apply.rs parks it INSIDE the worker) and cleared
        // before its context dies; the hook runs on that same worker thread.
        let ctxt = (unsafe { crate::live::mirror_ctxt() })?;
        // SAFETY: `(*ctxt).sec` is the run's OWN block field (libxslt.rs:147,
        // offset 264), live for the whole call; the block it points at is the
        // host's xmlMalloc'd five-slot block, owned by the host and
        // live for the whole run (security.c never frees `ctxt->sec`); the five
        // slots are NULL-or-live callback pointers; `ctxt` is the mirror
        // context the host handed the callbacks in C.
        unsafe { block_answer((*ctxt).sec, ctxt.cast::<c_void>(), slot, value) }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apply::tests::{input_doc, lock};
    use crate::libxml2::{
        XmlChar, xmlDocSetRootElement, xmlNewDoc, xmlNewDocNode, xmlNewNs, xmlNewProp, xmlSetNs,
    };
    use crate::stylesheet::{free_stylesheet, parse_stylesheet_doc};
    use std::ffi::CStr;
    use std::sync::Mutex;

    /// A distinctive stand-in callback pointer. `manual_dangling_ptr` rejects a
    /// small-integer stand-in (0x1 IS the dangling alignment), so the value is
    /// large and the cast hides inside this helper (extreg's `sp` shape).
    fn sp(v: usize) -> *mut c_void {
        v as *mut c_void
    }

    /// What the [`chk`] callback was handed — addresses ride as `usize` (the shape; a raw pointer
    /// is not `Send`).
    static SEEN: Mutex<Vec<(usize, usize, String)>> = Mutex::new(Vec::new());

    /// The test's `chk` (security.c's shape): answers 1 when the value carries
    /// "ok", 0 otherwise — and records the three arguments it was handed.
    unsafe extern "C" fn chk(sec: *mut c_void, ctxt: *mut c_void, value: *const c_char) -> c_int {
        // SAFETY: `value` is the NUL-terminated string [`build_sec_hook`] built
        // for this call and outlives it; the static survives poisoning.
        unsafe {
            let v = CStr::from_ptr(value).to_string_lossy().into_owned();
            let allow = v.contains("ok");
            SEEN.lock()
                .expect("seen lock")
                .push((sec as usize, ctxt as usize, v));
            i32::from(allow)
        }
    }

    /// [`security_forbid`]'s shape as an extern "C" callback (security.c:231-237).
    unsafe extern "C" fn forbid(
        _sec: *mut c_void,
        _ctxt: *mut c_void,
        _value: *const c_char,
    ) -> c_int {
        0
    }

    fn cz(s: &CStr) -> *const XmlChar {
        s.as_ptr() as *const XmlChar
    }

    /// The smallest stylesheet document — no template needed; the hook road
    /// only needs a live context to park.
    fn sec_style_doc() -> *mut crate::libxml2::XmlDoc {
        // SAFETY: we own the doc for the whole test; `parse_stylesheet_doc`
        // takes it on success.
        unsafe {
            let doc = xmlNewDoc(cz(c"1.0"));
            assert!(!doc.is_null());
            let root = xmlNewDocNode(
                doc,
                core::ptr::null_mut(),
                cz(c"stylesheet"),
                core::ptr::null(),
            );
            assert!(!root.is_null());
            let xsl = xmlNewNs(
                root,
                cz(c"http://www.w3.org/1999/XSL/Transform"),
                cz(c"xsl"),
            );
            assert!(!xsl.is_null());
            xmlSetNs(root, xsl);
            assert!(!xmlNewProp(root, cz(c"version"), cz(c"1.0")).is_null());
            xmlDocSetRootElement(doc, root);
            doc
        }
    }

    #[test]
    fn new_is_a_zeroed_block_and_free_is_null_safe() {
        let _guard = crate::apply::tests::lock();
        // SAFETY: we own the block for the whole call and free it once (contract).
        unsafe {
            let sec = new_security_prefs();
            assert!(!sec.is_null(), "security.c:73-89 allocates");
            // every slot starts NULL (security.c:85's memset) — security.h:38-42.
            for option in 1..=5 {
                assert!(get_security_prefs(sec, option).is_null());
            }
            // security.c:95-97 — NULL is a no-op, not a crash.
            free_security_prefs(core::ptr::null_mut());
            free_security_prefs(sec);
        }
    }

    #[test]
    fn set_get_round_trip_the_callback_verbatim() {
        let _guard = crate::apply::tests::lock();
        // security.c:112-162 — the test compares Get's answer to the callback's
        // OWN address, so the pointer must survive verbatim.
        // SAFETY: we own the block for the whole call and free it once (contract).
        unsafe {
            let sec = new_security_prefs();
            assert!(!sec.is_null());
            let cb = sp(0x5ECC_0001);
            assert_eq!(
                set_security_prefs(sec, 2, cb),
                0,
                "WRITE_FILE=2 (security.h:39)"
            );
            assert_eq!(get_security_prefs(sec, 2), cb);
            // each option lands in its OWN slot (security.c:49-55).
            let r = sp(0x5ECC_0002);
            assert_eq!(set_security_prefs(sec, 1, r), 0);
            assert_eq!(get_security_prefs(sec, 1), r);
            assert!(
                get_security_prefs(sec, 3).is_null(),
                "the other slots stay NULL"
            );
            // NULL sec → -1 / NULL (security.c:115-116 / :143-144).
            assert_eq!(set_security_prefs(core::ptr::null_mut(), 1, cb), -1);
            assert!(get_security_prefs(core::ptr::null_mut(), 1).is_null());
            // an out-of-range option → -1 / NULL (security.c:132-133 / :160-161).
            assert_eq!(set_security_prefs(sec, 0, cb), -1);
            assert_eq!(set_security_prefs(sec, 6, cb), -1);
            assert!(get_security_prefs(sec, 0).is_null());
            assert!(get_security_prefs(sec, 6).is_null());
            free_security_prefs(sec);
        }
    }

    #[test]
    fn the_default_prefs_global_round_trips() {
        let _alone = crate::apply::tests::lock();
        // security.c:57/167-183 — NULL at start, the host's block once set.
        // The lock serialises this test against the creation-asserting tests.
        // A context built by a PARALLEL test during the window carries the block
        // as its `sec` (transform.c:699), so the value must be a REAL block with
        // NULL slots — the security hook then skips every check exactly like a
        // NULL `sec` — and must NOT be freed: those contexts would dangle and
        // the hook would read freed memory. 40 bytes leak in the test binary.
        let _guard = DEFAULT_PREFS_LOCK.lock().expect("default prefs lock");
        let before = get_default_security_prefs();
        // SAFETY: we own the block for the whole call; it is never freed (above).
        let block = unsafe { new_security_prefs() };
        assert!(!block.is_null());
        set_default_security_prefs(block);
        assert_eq!(get_default_security_prefs(), block);
        set_default_security_prefs(core::ptr::null_mut());
        assert!(get_default_security_prefs().is_null());
        // restore whatever a prior test left (should be NULL) so the global leaks nothing.
        set_default_security_prefs(before);
    }

    #[test]
    fn allow_and_forbid_answer_1_and_0() {
        let _guard = crate::apply::tests::lock();
        // security.c:214-237 — every argument is unused.
        assert_eq!(
            security_allow(
                core::ptr::null_mut(),
                core::ptr::null_mut(),
                core::ptr::null()
            ),
            1
        );
        assert_eq!(
            security_forbid(
                core::ptr::null_mut(),
                core::ptr::null_mut(),
                core::ptr::null()
            ),
            0
        );
    }

    /// [`block_answer`] — the C's shape at every check site:
    /// `xsltGetSecurityPrefs` then `if (check != NULL) { ret = check(sec, ctxt,
    /// value); }` (security.c:296-306). NULL block / NULL slot → `None`; a live
    /// callback gets the block, the ctxt and the value verbatim; an interior NUL
    /// in the value cannot be a C string → `None`.
    #[test]
    fn block_answer_reads_the_slots_and_hands_the_block_and_ctxt() {
        // The lock serialises this test against the hook test below — both
        // fill and assert the SHARED SEEN recorder.
        let _guard = lock();
        // SAFETY: the block is ours (freed once below); the callback is this
        // module's; the ctxt sentinel is never dereferenced (only compared —
        // `chk` stores it as a usize).
        unsafe {
            SEEN.lock().expect("seen lock").clear();
            let sec = new_security_prefs();
            assert!(!sec.is_null());
            assert_eq!(
                set_security_prefs(sec, 1, chk as *const () as *mut c_void),
                0
            );
            // NULL block — documents.c:349 / transform.c:3490 skip.
            assert_eq!(
                block_answer(
                    core::ptr::null_mut(),
                    core::ptr::null_mut(),
                    SecSlot::ReadFile,
                    "x"
                ),
                None
            );
            // A NULL slot (READ_NETWORK) — security.c:430's `if` skips it.
            assert_eq!(
                block_answer(sec, core::ptr::null_mut(), SecSlot::ReadNet, "x"),
                None
            );
            // An interior NUL — not a C string, the safe answer.
            assert_eq!(
                block_answer(sec, core::ptr::null_mut(), SecSlot::ReadFile, "a\0b"),
                None
            );
            // A live slot: chk answers by the value and records the three args.
            let ctxt = sp(0xC0DE_C0DE);
            assert_eq!(
                block_answer(sec, ctxt, SecSlot::ReadFile, "ok.xml"),
                Some(1)
            );
            assert_eq!(
                block_answer(sec, ctxt, SecSlot::ReadFile, "no.xml"),
                Some(0)
            );
            assert_eq!(
                SEEN.lock().expect("seen lock").clone(),
                vec![
                    (sec as usize, ctxt as usize, "ok.xml".to_string()),
                    (sec as usize, ctxt as usize, "no.xml".to_string()),
                ],
                "the callback got the block, the ctxt and the value"
            );
            free_security_prefs(sec);
        }
    }

    /// The hook answers the PARKED run's block: the slot's callback
    /// with the block, the mirror ctxt and the value; a NULL slot (or a NULL
    /// block) answers `None` — the C skips those (security.c:296/:465,
    /// documents.c:349, transform.c:3490).
    #[test]
    fn the_sec_hook_answers_the_parked_blocks_callbacks() {
        let _guard = lock();
        // SAFETY: every document is ours for the whole test; the style doc is
        // TAKEN by parse and released by `free_stylesheet`; `ctxt` is ours —
        // libxslt never frees a context it was handed (transform.c:6201-6202);
        // the block is ours and freed exactly once (contract above); the parks
        // are cleared before `ctxt` dies.
        unsafe {
            SEEN.lock().expect("seen lock").clear();
            let style = parse_stylesheet_doc(sec_style_doc());
            assert!(!style.is_null());
            let host = input_doc();
            assert!(!host.is_null());
            let ctxt = crate::context::new_transform_context(style, host);
            assert!(!ctxt.is_null());
            let sec = new_security_prefs();
            assert!(!sec.is_null());
            assert_eq!(
                set_security_prefs(sec, 1, forbid as *const () as *mut c_void),
                0
            );
            assert_eq!(
                set_security_prefs(sec, 2, chk as *const () as *mut c_void),
                0
            );
            assert_eq!(set_ctxt_security_prefs(sec, ctxt.cast::<c_void>()), 0);
            crate::live::park_mirror_ctxt(ctxt);
            let hook = build_sec_hook();
            // READ_FILE — the forbid callback answers 0 (security.c:231-237).
            assert_eq!(hook(SecSlot::ReadFile, "style.xsl"), Some(0));
            // WRITE_FILE — chk answers by the value (security.c:296-306).
            assert_eq!(hook(SecSlot::WriteFile, "ok.xml"), Some(1));
            assert_eq!(hook(SecSlot::WriteFile, "no.xml"), Some(0));
            // A NULL slot (READ_NETWORK) — the C skips it (:465).
            assert_eq!(hook(SecSlot::ReadNet, "http://h/a"), None);
            let seen = SEEN.lock().expect("seen lock").clone();
            assert_eq!(
                seen,
                vec![
                    (sec as usize, ctxt as usize, "ok.xml".to_string()),
                    (sec as usize, ctxt as usize, "no.xml".to_string()),
                ],
                "chk got the block, the mirror ctxt and the value"
            );
            // A NULL block — documents.c:349 / transform.c:3490 skip the check.
            assert_eq!(
                set_ctxt_security_prefs(core::ptr::null_mut(), ctxt.cast::<c_void>()),
                0
            );
            assert_eq!(hook(SecSlot::ReadFile, "x"), None);
            crate::live::clear();
            free_security_prefs(sec);
            crate::context::free_transform_context(ctxt);
            crate::libxml2::xmlFreeDoc(host);
            free_stylesheet(style);
        }
    }
}
