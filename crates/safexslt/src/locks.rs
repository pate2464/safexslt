//! Locks that stay usable after a panic.

use std::sync::{Mutex, MutexGuard, PoisonError};

/// Locking for state that is still needed after a thread panicked while it held the lock.
///
/// The C library catches a panic at its border and answers an error. On the way there it frees what the run made, which
/// is behind the same locks: a second panic at that point would end the host program.
pub trait LockAnyway<T: ?Sized> {
    /// Lock, whether or not the thread that held the lock before panicked.
    fn lock_anyway(&self) -> MutexGuard<'_, T>;
}

impl<T: ?Sized> LockAnyway<T> for Mutex<T> {
    fn lock_anyway(&self) -> MutexGuard<'_, T> {
        self.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lock_works_after_a_panic() {
        let value = Mutex::new(1);
        let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut value = value.lock().unwrap();
            *value = 2;
            panic!("on purpose");
        }));
        assert!(panicked.is_err());
        assert!(value.lock().is_err());
        assert_eq!(*value.lock_anyway(), 2);
    }
}
