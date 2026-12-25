//! The panic guard for the C ABI.
//!
//! A panic that unwinds out of an `extern "C" fn` aborts the host process —
//! the C ABI cannot carry a panic across the boundary (PHP-FPM, Python, ...
//! would all die). Every export runs its body through [`ffi_guard!`]: a panic
//! is caught here, one line names the function on stderr, and the export
//! answers the failure value libxslt itself returns for that return type
//! (NULL for pointers, -1 for integers).

use core::ffi::c_int;

/// The mode without the variable `SAFEXSLT_MODE`: which of the two packages this library is for.
pub(crate) const BUILT_FOR: ::safexslt::Mode = if cfg!(feature = "fixed") {
    ::safexslt::Mode::Fixed
} else {
    ::safexslt::Mode::Exact
};

/// The value an export answers when its body panics instead of returning.
///
/// One impl per return shape libxslt uses: the unit type answers nothing,
/// integers answer -1 (libxslt's error value, xsltutils.c), and every pointer
/// answers NULL.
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

// On Windows `c_long` IS `c_int` (LLP64), so the c_int impl covers it there;
// the two impls would collide on the same type.
#[cfg(not(windows))]
impl FfiFailure for core::ffi::c_long {
    fn ffi_failure() -> Self {
        -1
    }
}

impl<T> FfiFailure for *mut T {
    fn ffi_failure() -> Self {
        core::ptr::null_mut()
    }
}

impl<T> FfiFailure for *const T {
    fn ffi_failure() -> Self {
        core::ptr::null()
    }
}

/// The failure value of the return type, inferred from the call site.
pub(crate) fn ffi_failure<T: FfiFailure>() -> T {
    T::ffi_failure()
}

/// Runs one export's body, catching a panic so it cannot abort the host.
///
/// On a panic the export prints `safexslt: internal error in <name>` to
/// stderr and answers [`FfiFailure::ffi_failure`] for its return type; a
/// quiet body's value passes straight through. `return` inside the body keeps
/// its meaning: it answers from the closure, which is the value the export
/// returns.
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
    use super::{FfiFailure, ffi_failure};
    use core::ffi::{c_int, c_void};

    #[test]
    fn a_panicking_body_answers_the_integer_failure_value() {
        let v: c_int = ffi_guard!("guard_probe_int", { panic!("boom") });
        assert_eq!(v, -1);
    }

    #[test]
    fn a_panicking_pointer_body_answers_null() {
        let p: *mut c_void = ffi_guard!("guard_probe_ptr", { panic!("boom") });
        assert!(p.is_null());
        let q: *const c_void = ffi_guard!("guard_probe_cptr", { panic!("boom") });
        assert!(q.is_null());
    }

    #[test]
    fn a_panicking_void_body_answers_nothing() {
        // A real void export's body answers `()`; the `()` pin keeps the failure
        // value `()` instead of the never type a bare `panic!` body would infer.
        let _: () = ffi_guard!("guard_probe_void", { panic!("boom") });
    }

    #[test]
    fn a_quiet_body_passes_its_value_through() {
        let v: c_int = ffi_guard!("guard_probe_quiet", { 7 });
        assert_eq!(v, 7);
        let p: *mut c_void = ffi_guard!("guard_probe_quiet_ptr", { core::ptr::null_mut() });
        assert!(p.is_null());
    }

    #[test]
    fn a_return_inside_the_body_answers_its_value() {
        // The body's `return` leaves the closure, so the export still answers it.
        let v: c_int = ffi_guard!("guard_probe_return", {
            if true {
                return 3;
            }
            4
        });
        assert_eq!(v, 3);
    }

    #[test]
    fn the_failure_values_match_libxlts_conventions() {
        assert_eq!(<c_int as FfiFailure>::ffi_failure(), -1);
        assert!(ffi_failure::<*mut c_void>().is_null());
        assert!(ffi_failure::<*const c_void>().is_null());
    }
}
