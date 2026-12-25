//! How deep the evaluation is that runs on this thread.
//!
//! libxml2 counts the operations that are running in `xmlXPathContext.depth` and refuses to go deeper than
//! [`crate::eval::MAX_RECURSION_DEPTH`]. A transform has one such context, so the count goes on when a function evaluates
//! expressions itself: that ends a `func:function` which calls itself, and a function of a host program that does.

use std::cell::Cell;

thread_local! {
    static CURRENT: Cell<usize> = const { Cell::new(0) };
    static COMPILE_START: Cell<usize> = const { Cell::new(0) };
}

/// The number of operations that are running, 0 outside a function call.
pub fn current() -> usize {
    CURRENT.with(Cell::get)
}

/// Go on counting from `depth` until the answer is dropped.
#[must_use = "the old count comes back when this is dropped"]
pub fn enter(depth: usize) -> Entered {
    Entered(CURRENT.with(|slot| slot.replace(depth)))
}

/// Puts the count back that was there before [`enter`].
pub struct Entered(usize);

impl Drop for Entered {
    fn drop(&mut self) {
        CURRENT.with(|slot| slot.set(self.0));
    }
}

/// Where the parser starts to count: 0 except in [`compile_here`].
pub(crate) fn compile_start() -> usize {
    COMPILE_START.with(Cell::get)
}

/// Compile text with the context of the running evaluation, as `dyn:evaluate` does it. Compiling counts in the same
/// place, so text that is fine outside a function may be too much deep inside one.
pub fn compile_here<T>(compile: impl FnOnce() -> T) -> T {
    let old = COMPILE_START.with(|slot| slot.replace(current()));
    let answer = compile();
    COMPILE_START.with(|slot| slot.set(old));
    answer
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_count_comes_back_after_nested_calls() {
        assert_eq!(current(), 0);
        {
            let _outer = enter(7);
            {
                let _inner = enter(12);
                assert_eq!(current(), 12);
            }
            assert_eq!(current(), 7);
        }
        assert_eq!(current(), 0);
    }

    #[test]
    fn only_text_of_a_running_evaluation_is_compiled_from_there() {
        use crate::eval::MAX_RECURSION_DEPTH;
        let _inside = enter(MAX_RECURSION_DEPTH - 10);
        let compile = |text: &str| crate::parser::parse(text).is_ok();
        assert!(compile("f((1))"));
        assert!(compile_here(|| compile("1 + 1")));
        assert!(!compile_here(|| compile("(1)")));
        assert!(compile("(1)"));
    }
}
