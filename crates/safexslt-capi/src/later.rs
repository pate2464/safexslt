//! Tables between the host's nodes and ours that are only built when somebody looks something up.
//!
//! Most runs never call a function of the host, and for a small document filling the tables took longer than copying it.

use std::ops::Deref;
use std::sync::{Arc, LazyLock};

use safexslt::tree::NumberMap;

type Build<K, V> = Box<dyn FnOnce() -> NumberMap<K, V> + Send>;

/// A table that is built at its first use. Clones share it.
pub(crate) struct Later<K, V>(Arc<LazyLock<NumberMap<K, V>, Build<K, V>>>);

impl<K, V> Later<K, V> {
    /// The table that `build` makes.
    pub(crate) fn new(build: impl FnOnce() -> NumberMap<K, V> + Send + 'static) -> Self {
        Later(Arc::new(LazyLock::new(Box::new(build))))
    }
}

impl<K: 'static, V: 'static> Default for Later<K, V> {
    fn default() -> Self {
        Self::new(NumberMap::default)
    }
}

impl<K, V> Clone for Later<K, V> {
    fn clone(&self) -> Self {
        Later(Arc::clone(&self.0))
    }
}

impl<K, V> Deref for Later<K, V> {
    type Target = NumberMap<K, V>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn a_table_is_built_once_and_only_when_it_is_used() {
        static BUILT: AtomicUsize = AtomicUsize::new(0);
        let table = Later::new(|| {
            BUILT.fetch_add(1, Ordering::Relaxed);
            [(1u32, 2u32)].into_iter().collect()
        });
        let other = table.clone();
        assert_eq!(BUILT.load(Ordering::Relaxed), 0);
        assert_eq!(table.get(&1), Some(&2));
        assert_eq!(other.get(&3), None);
        assert_eq!(BUILT.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn the_default_table_is_empty() {
        assert!(Later::<u32, u32>::default().is_empty());
    }
}
