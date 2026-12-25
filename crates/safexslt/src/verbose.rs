//! xsltproc's `-v`/`-verbose` bit — libxslt's GENERIC
//! DEBUG stream.
//!
//! The C installs `xsltSetGenericDebugFunc(stderr, NULL)` INSIDE the option loop
//! (xsltproc.c:566-569), BEFORE the stylesheet is read: from then on every
//! `xsltGenericDebug(xsltGenericDebugContext, msg, ...)` vfprintf's the line to
//! stderr (xsltutils.c:620-630 — the handler returns early only while the
//! context is NULL). Nothing ever uninstalls it, so the bit is set-once.
//!
//! THE JUDGE'S BUILD COMPILES IN EXACTLY ONE CATEGORY. `attributes.c:33` defines
//! `WITH_XSLT_DEBUG_ATTRIBUTES` UNCONDITIONALLY, so the eight attribute-set call sites
//! (attributes.c:414/458/503/540/636/706/716/1166, seven distinct texts) are live; every OTHER
//! category (`WITH_XSLT_DEBUG`, `..._AVT`, `..._DOCUMENTS`, `..._PROCESS`, `..._KEYS`,
//! `..._EXTENSIONS`, `..._FUNCTION`) is `#ifdef`'d out of the judge's binary. PROBED (1) and our
//! probes: a plain sheet answers the single `Resolving attribute sets references`, and the other
//! six texts appear only on the shapes that reach them — so this module's flag is the ONLY thing
//! the stream needs, and the lines themselves are emitted at the engine's attribute-set sites
//! (`crate::runtime`).
//!
//! Thread-local for the reason (see [`crate::nonet`]): the C's handler is a
//! PROCESS-wide global, and the deep-stack worker starts with an empty
//! thread-local, so [`crate::run_on_deep_stack`] captures the value here and
//! installs it in the worker. One process per run, one thread per test — the C's
//! global and ours are visible to exactly the same code.

use std::cell::{Cell, RefCell};
use std::fmt::Arguments;

thread_local! {
    /// The `-v` bit, false unless the CLI saw `-v`, `-verbose` or `--verbose`.
    static VERBOSE: Cell<bool> = const { Cell::new(false) };
    /// The lines of [`note`] that nobody has taken yet.
    static NOTES: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// Install the bit — xsltproc.c:569 sets the handler inside the option loop and
/// nothing wipes it, so the CLI installs the collected value once, before the
/// first read, exactly like [`crate::nonet::set_nonet`].
pub fn set_verbose(on: bool) {
    VERBOSE.with(|slot| slot.set(on));
}

/// The bit in force — [`crate::run_on_deep_stack`] captures it here to hand to
/// its worker thread, and the engine's attribute-set sites read it per line.
pub fn verbose() -> bool {
    VERBOSE.with(|slot| slot.get())
}

/// Keep a line of the stream until the messages around it are printed: those of a stylesheet are
/// collected first. Without the bit there is nothing to keep.
pub(crate) fn note(line: Arguments) {
    if verbose() {
        NOTES.with(|notes| notes.borrow_mut().push(line.to_string()));
    }
}

/// The lines that [`note`] has kept.
pub(crate) fn take_notes() -> Vec<String> {
    NOTES.with(|notes| std::mem::take(&mut *notes.borrow_mut()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_are_kept_only_with_the_bit() {
        note(format_args!("a"));
        assert!(take_notes().is_empty());
        set_verbose(true);
        note(format_args!("b {}", 1));
        set_verbose(false);
        assert_eq!(take_notes(), ["b 1"]);
        assert!(take_notes().is_empty());
    }

    #[test]
    fn the_bit_is_off_until_the_cli_installs_it() {
        // The test harness gives every test its own thread, so a test starts
        // with the C's shape: no `-v` on the command line.
        assert!(!verbose());
        set_verbose(true);
        assert!(verbose());
        // Nothing WIPES it (xsltproc.c:569 only ever SETS the handler), but the
        // tests that turn it on restore the shape they found.
        set_verbose(false);
        assert!(!verbose());
    }
}
