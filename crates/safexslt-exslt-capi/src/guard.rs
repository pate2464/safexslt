//! The panic guard for the exslt C ABI.
//!
//! A panic that unwinds out of an `extern "C" fn` aborts the host process — the
//! C ABI cannot carry a panic across the boundary. Every export runs its body
//! through [`ffi_guard!`]: a panic is caught here, one line names the function
//! on stderr, and the export answers the failure value libexslt itself returns
//! for that return type. This is the exslt twin of `safexslt-capi`'s guard; the
//! two crates cannot share one (no crate may depend on `safexslt-capi`), so the
//! shape is repeated here.

use core::ffi::c_int;

/// The mode without the variable `SAFEXSLT_MODE`: which of the two packages this library is for.
pub(crate) const BUILT_FOR: ::safexslt::Mode = if cfg!(feature = "fixed") {
    ::safexslt::Mode::Fixed
} else {
    ::safexslt::Mode::Exact
};

/// The value an export answers when its body panics instead of returning.
///
/// One impl per return shape libexslt uses: the unit type answers nothing, and
/// integers answer -1 (libxslt's error value).
pub(crate) trait FfiFailure {
    /// The failure value this return type answers on a panic.
    fn ffi_failure() -> Self;
}

impl FfiFailure for () {
    fn ffi_failure() {}
}

impl FfiFailure for c_int {
    fn ffi_failure() -> Self {
        -1
    }
}

/// The failure value of the return type, inferred from the call site.
pub(crate) fn ffi_failure<T: FfiFailure>() -> T {
    T::ffi_failure()
}

/// Runs one export's body, catching a panic so it cannot abort the host.
///
/// On a panic the export prints `safexslt: internal error in <name>` to stderr
/// and answers [`FfiFailure::ffi_failure`] for its return type; a quiet body's
/// value passes straight through. `return` inside the body keeps its meaning:
/// it answers from the closure, which is the value the export returns.
macro_rules! ffi_guard {
    ($name:expr, $body:expr) => {{
        ::safexslt::Mode::read_environment($crate::guard::BUILT_FOR);
        match ::std::panic::catch_unwind(::std::panic::AssertUnwindSafe(|| $body)) {
            ::core::result::Result::Ok(value) => value,
            ::core::result::Result::Err(_) => {
                eprintln!("safexslt: internal error in {}", $name);
                $crate::guard::ffi_failure()
            }
        }
    }};
}

#[cfg(test)]
mod tests {
    use super::FfiFailure;
    use core::ffi::c_int;

    #[test]
    fn a_panicking_void_body_answers_nothing() {
        let _: () = ffi_guard!("guard_probe_void", { panic!("boom") });
    }

    #[test]
    fn a_panicking_int_body_answers_minus_one() {
        let v: c_int = ffi_guard!("guard_probe_int", { panic!("boom") });
        assert_eq!(v, -1);
    }

    #[test]
    fn the_failure_values_match_libxlts_conventions() {
        assert_eq!(<c_int as FfiFailure>::ffi_failure(), -1);
    }
}
