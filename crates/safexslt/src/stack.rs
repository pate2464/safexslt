//! The stack-usage guard for the engine's deep recursion.
//!
//! libxslt's own guard (`xsltMaxDepth`, transform.c:72) counts template calls, and it fires before
//! libxslt's C frames exhaust the stack — a C frame per level is a few hundred bytes. A Rust frame
//! per level costs far more (measured on this engine: ~1.4-6 KiB), so a user-raised `--maxdepth`
//! (xsltproc.c:713-735) can outgrow the 64 MiB worker stack (`TRANSFORM_STACK` in lib.rs) BEFORE
//! the count guard fires: the run dies with STATUS_STACK_OVERFLOW (0xC00000FD, seen at
//! 50000 and 200000) instead of answering the depth-guard error. The judge crashes at those values too,
//! so no difftest case can see the difference — but a crash must become a normal error, so every
//! recursion site also asks [`exhausted`].
//!
//! The measurement needs no platform call. [`install_anchor`] records the
//! address of a local in the worker's top frame; every site compares the
//! address of its own local against it. Stacks grow toward LOWER addresses on
//! every platform we build for (Windows/Linux/macOS on x86/x64/arm/aarch64),
//! so the consumed bytes are `anchor - current`. An anchor of 0 — a thread no
//! worker installed one on, e.g. a unit test driving `TransformContext`
//! directly — disables the guard (consumed stays 0).

use std::cell::Cell;

thread_local! {
    /// The address of the worker's top-frame local, 0 until [`install_anchor`]
    /// runs on this thread.
    static ANCHOR: Cell<usize> = const { Cell::new(0) };
    /// The largest answer of [`consumed`] since then.
    static DEEPEST: Cell<usize> = const { Cell::new(0) };
}

/// The headroom kept back from [`crate::TRANSFORM_STACK`]: the frames between
/// the anchor and the first template body (parse + compile of the
/// stylesheet), the error road after the guard fires (`stop_site`, the debug
/// dump, the `Err` unwind out of the worker), and one more recursion cycle
/// past the firing point.
const HEADROOM: usize = 8 * 1024 * 1024;

/// The bytes of stack a run may consume from the anchor before [`exhausted`]
/// answers `true` — [`crate::TRANSFORM_STACK`] minus [`HEADROOM`].
pub const CONSUMED_LIMIT: usize = crate::TRANSFORM_STACK - HEADROOM;

/// Install the anchor on the CURRENT thread: the address of a local in this
/// frame becomes the top of the measured stack range. [`crate::run_on_deep_stack`]
/// calls it at the top of its worker closure (and on the calling thread when
/// the worker could not be spawned — there the stack is smaller than
/// [`crate::TRANSFORM_STACK`], so the limit may never be reached and the guard
/// is best-effort).
pub fn install_anchor() {
    let anchor = 0usize;
    let addr = &anchor as *const usize as usize;
    ANCHOR.with(|a| a.set(addr));
    DEEPEST.set(0);
}

/// The bytes of stack consumed since [`install_anchor`] on this thread: the
/// distance from the anchor down to this call's frame. 0 when no anchor is
/// installed (the guard is off), and 0 again if the probe ever lands ABOVE the
/// anchor — that would mean the stack grew upward, which no platform we build
/// for does; answering 0 keeps the guard off instead of using a bogus number.
pub fn consumed() -> usize {
    ANCHOR.with(|a| {
        let anchor = a.get();
        if anchor == 0 {
            return 0;
        }
        let probe = 0usize;
        let addr = &probe as *const usize as usize;
        let bytes = anchor.saturating_sub(addr);
        if bytes > DEEPEST.get() {
            DEEPEST.set(bytes);
        }
        bytes
    })
}

/// The most stack that any recursion site found used since [`install_anchor`] on this thread.
pub fn deepest() -> usize {
    DEEPEST.get()
}

/// True when the run has consumed [`CONSUMED_LIMIT`] bytes of stack since
/// [`install_anchor`]. The recursion sites answer their depth-guard error on
/// this instead of descending one frame further into an overflow.
pub fn exhausted() -> bool {
    consumed() >= CONSUMED_LIMIT
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_anchor_means_no_guard() {
        // A fresh thread (libtest's) has no anchor: consumed stays 0 and the
        // guard never fires, so a test driving the engine directly is unaffected.
        assert_eq!(consumed(), 0);
        assert!(!exhausted());
    }

    #[test]
    fn consumed_grows_as_the_stack_deepens() {
        install_anchor();
        // 200 frames of a forced 512-byte local sit clearly below the anchor
        // (the stack grows toward lower addresses), so consumed is positive;
        // ~100 KiB is far below the limit, so the guard stays off.
        fn descend(n: usize) -> usize {
            if n == 0 {
                return consumed();
            }
            let frame = [0usize; 64];
            std::hint::black_box(&frame);
            descend(n - 1)
        }
        assert!(
            descend(200) > 0,
            "the stack must grow toward lower addresses"
        );
        assert!(!exhausted());
        assert!(deepest() > consumed());
        install_anchor();
        assert_eq!(deepest(), 0);
    }
}
