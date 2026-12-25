//! Whether the mistakes of libxslt are copied or corrected.
//!
//! The functions that convert numbers and read expressions are called from everywhere, so the choice belongs to the thread
//! and not to their arguments. A thread without a choice of its own follows the process.

use std::cell::Cell;
use std::sync::Once;
use std::sync::atomic::{AtomicBool, Ordering};

/// Which answer you get where libxslt is wrong.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum Mode {
    /// The answer of libxslt, so that nothing changes for a program that comes from there.
    #[default]
    Exact,
    /// The answer that the specifications ask for.
    Fixed,
}

thread_local! {
    static HERE: Cell<Option<Mode>> = const { Cell::new(None) };
}

/// The choice for threads that have none of their own.
static PROCESS_IS_FIXED: AtomicBool = AtomicBool::new(false);

impl Mode {
    /// The mode of this thread.
    #[doc(hidden)]
    pub fn current() -> Self {
        HERE.with(Cell::get).unwrap_or_else(|| {
            if PROCESS_IS_FIXED.load(Ordering::Relaxed) {
                Mode::Fixed
            } else {
                Mode::Exact
            }
        })
    }

    /// Use this mode on this thread until the answer is dropped.
    #[doc(hidden)]
    #[must_use = "the old mode comes back when this is dropped"]
    pub fn enter(self) -> Entered {
        Entered(HERE.with(|here| here.replace(Some(self))))
    }

    /// Use this mode on this thread from now on.
    #[doc(hidden)]
    pub fn stay(self) {
        HERE.with(|here| here.set(Some(self)));
    }

    /// Use this mode on every thread that has none of its own.
    #[doc(hidden)]
    pub fn set_for_process(self) {
        PROCESS_IS_FIXED.store(self == Mode::Fixed, Ordering::Relaxed);
    }

    /// Take the mode for the process from the variable `SAFEXSLT_MODE`, once. Without it, the mode is what the C library
    /// was built for: programs that load it have no other way to choose.
    #[doc(hidden)]
    pub fn read_environment(built_for: Self) {
        static READ: Once = Once::new();
        READ.call_once(|| {
            let named = std::env::var("SAFEXSLT_MODE");
            let mode = named.ok().and_then(|name| Self::by_name(&name));
            mode.unwrap_or(built_for).set_for_process();
        });
    }

    /// The mode with this name, as users write it.
    #[doc(hidden)]
    pub fn by_name(name: &str) -> Option<Self> {
        match name {
            "exact" => Some(Mode::Exact),
            "fixed" => Some(Mode::Fixed),
            _ => None,
        }
    }
}

/// Puts the mode back that was there before [`Mode::enter`].
#[doc(hidden)]
pub struct Entered(Option<Mode>);

impl Drop for Entered {
    fn drop(&mut self) {
        HERE.with(|here| here.set(self.0));
    }
}

/// Whether the mistakes of libxslt are corrected on this thread.
#[doc(hidden)]
pub fn fixed() -> bool {
    Mode::current() == Mode::Fixed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_old_mode_comes_back() {
        assert!(!fixed());
        {
            let _outer = Mode::Fixed.enter();
            assert!(fixed());
            {
                let _inner = Mode::Exact.enter();
                assert!(!fixed());
            }
            assert!(fixed());
        }
        assert!(!fixed());
    }

    #[test]
    fn each_thread_has_its_own_mode() {
        let _here = Mode::Fixed.enter();
        assert!(!std::thread::spawn(fixed).join().unwrap());
        let other = std::thread::spawn(|| {
            Mode::Fixed.stay();
            fixed()
        });
        assert!(other.join().unwrap());
    }

    #[test]
    fn modes_have_names() {
        assert_eq!(Mode::by_name("fixed"), Some(Mode::Fixed));
        assert_eq!(Mode::by_name("exact"), Some(Mode::Exact));
        assert_eq!(Mode::by_name("Fixed"), None);
        assert_eq!(Mode::by_name(""), None);
        assert_eq!(Mode::default(), Mode::Exact);
    }
}
