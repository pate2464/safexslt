//! Where the engine's messages go: to the error stream, like libxslt's, or into a string.

use std::cell::RefCell;
use std::fmt::{Arguments, Write};
use std::io::Write as _;

thread_local! {
    /// The text written since [`capture`], while there is one.
    static CAPTURED: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Write a message as it is. Marked bytes (see [`crate::serialize::raw_marker_keep`]) come out as the
/// bytes they stand for.
pub(crate) fn text(message: Arguments) {
    let printed = CAPTURED.with(|slot| match slot.borrow_mut().as_mut() {
        Some(text) => text.write_fmt(message).is_ok(),
        None => false,
    });
    if !printed {
        let mut bytes = message.to_string().into_bytes();
        crate::serialize::collapse_raw_markers(&mut bytes);
        // A closed error stream is no reason to stop.
        let _ = std::io::stderr().write_all(&bytes);
    }
}

/// Write a message and a line end.
pub(crate) fn line(message: Arguments) {
    text(format_args!("{message}\n"));
}

/// Run `f` and answer what it wrote on this thread along with its result.
pub(crate) fn capture<T>(f: impl FnOnce() -> T) -> (T, String) {
    /// Puts the outer capture back, also when `f` panics.
    struct Restore(Option<String>);
    impl Drop for Restore {
        fn drop(&mut self) {
            CAPTURED.with(|slot| slot.replace(self.0.take()));
        }
    }
    let _restore = Restore(CAPTURED.with(|slot| slot.replace(Some(String::new()))));
    let value = f();
    let text = CAPTURED.with(|slot| slot.take()).unwrap_or_default();
    (value, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captured_text_is_answered_and_the_outer_capture_goes_on() {
        let ((), outer) = capture(|| {
            line(format_args!("a{}", 1));
            let (value, inner) = capture(|| {
                text(format_args!("inner"));
                7
            });
            assert_eq!((value, inner.as_str()), (7, "inner"));
            text(format_args!("b"));
        });
        assert_eq!(outer, "a1\nb");
    }

    #[test]
    fn a_panic_ends_the_capture() {
        let ((), text) = capture(|| {
            let caught = std::panic::catch_unwind(|| capture(|| panic!("on purpose")));
            assert!(caught.is_err());
            line(format_args!("after"));
        });
        assert_eq!(text, "after\n");
    }
}
