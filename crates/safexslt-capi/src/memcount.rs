//! The live-block counter for the repeated-build soak.
//!
//! A long soak asks whether one stylesheet, applied over and over, keeps its memory
//! FLAT — a run of hours must end with the memory it had after ten minutes. libxml2
//! only sees its own allocations through its allocator, so the counter installs a set
//! of counting functions over the allocator libxml2 is using now (`xmlMemSetup`,
//! xmlmemory.c:971), counts every block libxml2 hands out, and puts the originals
//! back afterwards. What a leak shows up in is the number of LIVE blocks (allocated
//! minus freed): a repeated build that keeps L blocks per round grows the counter by
//! L each round, while a balanced one stays flat.
//!
//! The counting functions delegate to the allocator libxml2 was using BEFORE the
//! install (saved once, in the [`ORIG_*`] locks below), so every block is still
//! allocated and freed by libxml2's own allocator — swapping the allocator
//! mid-process is sound only because the two sets are the same underlying one. A
//! counting function may NOT read `xmlMalloc`/`xmlFree` back: after the install those
//! pointers ARE the counting functions, so reading them would recurse.
//!
//! `xmlStrdup` does not ride the strdup pointer: it goes `xmlStrdup` -> `xmlStrndup`
//! -> `xmlMallocAtomic` (xmlstring.c:44-75), and `xmlMemSetup` points
//! `xmlMallocAtomic` at the malloc function (xmlmemory.c:988), so a strdup is counted
//! by [`count_malloc`]. [`count_strdup`] is still installed (the setup requires all
//! four) and is correct for any caller that reaches `xmlMemStrdup` directly.
//!
//! TEST/SOAK-ONLY in practice: [`install`] swaps the process-global libxml2
//! allocator, so a run that uses it must hold the test lock and restore on the way
//! out — the [`Counting`] guard restores even when the run panics.

use core::ffi::c_void;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicIsize, Ordering};

use crate::libxml2::{XmlChar, XmlFreeFn, XmlMallocFn, XmlReallocFn, xmlMemSetup};

/// The allocator libxml2 used before the first install, saved once so the counting
/// functions can delegate to it.
static ORIG_FREE: OnceLock<XmlFreeFn> = OnceLock::new();
static ORIG_MALLOC: OnceLock<XmlMallocFn> = OnceLock::new();
static ORIG_REALLOC: OnceLock<XmlReallocFn> = OnceLock::new();
static ORIG_STRDUP: OnceLock<crate::libxml2::XmlStrdupFn> = OnceLock::new();

// The counters are PER-THREAD. libxml2's allocator is process-global (`xmlMemSetup`
// repoints one set of function pointers for the whole process), so a counter shared
// across threads would be polluted by libxml2 work running on OTHER threads — a
// parallel test suite, or a host with its own threads. Each thread therefore counts
// only the blocks IT allocates and frees. A repeated build runs on one thread, so a
// leak still shows up as growth in that thread's counter; what it cannot do is have
// another thread's libxml2 work ride the count.
thread_local! {
    // Live libxml2 blocks on this thread: one added per successful allocation, one
    // removed per free.
    static LIVE: AtomicIsize = const { AtomicIsize::new(0) };
    // Total libxml2 allocations this thread has seen since the last install (a free
    // never lowers it). A run that shows 0 here allocated nothing through libxml2,
    // which would mean the counter is not intercepting that run's allocator.
    static TOTAL: AtomicIsize = const { AtomicIsize::new(0) };
}

/// The number of libxml2 blocks currently live under the counting allocator ON THIS
/// THREAD.
pub fn live() -> isize {
    LIVE.with(|a| a.load(Ordering::Relaxed))
}

/// The total number of libxml2 allocations THIS THREAD has seen since the last
/// install (frees never lower it). A run that shows 0 here allocated nothing
/// through libxml2 — the counter is not intercepting that run.
pub fn total() -> isize {
    TOTAL.with(|a| a.load(Ordering::Relaxed))
}

unsafe extern "C" fn count_malloc(size: usize) -> *mut c_void {
    // SAFETY: the original allocator was saved by `install` before the swap, and it
    // is libxml2's own allocator, so it hands out a block exactly as libxml2 expects.
    let malloc = *ORIG_MALLOC
        .get()
        .expect("install saves the original allocator");
    let p = unsafe { malloc(size) };
    if !p.is_null() {
        LIVE.with(|a| {
            a.fetch_add(1, Ordering::Relaxed);
        });
        TOTAL.with(|a| {
            a.fetch_add(1, Ordering::Relaxed);
        });
    }
    p
}

unsafe extern "C" fn count_free(p: *mut c_void) {
    if p.is_null() {
        return;
    }
    LIVE.with(|a| {
        a.fetch_sub(1, Ordering::Relaxed);
    });
    // SAFETY: as `count_malloc` — the block came from the original allocator.
    let free = *ORIG_FREE
        .get()
        .expect("install saves the original allocator");
    unsafe { free(p) };
}

unsafe extern "C" fn count_realloc(p: *mut c_void, size: usize) -> *mut c_void {
    // SAFETY: the original allocator reallocates exactly as libxml2 expects.
    let realloc = *ORIG_REALLOC
        .get()
        .expect("install saves the original allocator");
    let q = unsafe { realloc(p, size) };
    // Only a NULL -> non-null realloc adds a live block (a grow-in-place or a move
    // keeps the count); this mirrors the C counter's `if (!p && q)` rule (t.h:31).
    if p.is_null() && !q.is_null() {
        LIVE.with(|a| {
            a.fetch_add(1, Ordering::Relaxed);
        });
    }
    q
}

unsafe extern "C" fn count_strdup(s: *const XmlChar) -> *mut XmlChar {
    if s.is_null() {
        return core::ptr::null_mut();
    }
    let mut n = 0usize;
    // SAFETY: `s` is a NUL-terminated C string (libxml2's contract for every strdup
    // caller), so scanning to the NUL consumes a finite prefix.
    unsafe {
        while *s.add(n) != 0 {
            n += 1;
        }
    }
    // SAFETY: `count_malloc` is this module's own counting allocator (installed over
    // libxml2's), so it hands out `n + 1` counted bytes.
    let p = unsafe { count_malloc(n + 1) } as *mut XmlChar;
    if !p.is_null() {
        // SAFETY: `count_malloc` returned `n + 1` writable bytes; `s` has at least
        // `n + 1` readable bytes (the NUL included).
        unsafe {
            for i in 0..=n {
                *p.add(i) = *s.add(i);
            }
        }
    }
    p
}

/// Swap libxml2's allocator for the counting one and reset the counter to zero.
///
/// The originals are saved the first time (they are libxml2's default allocator, and
/// a [`Counting`] guard always restores them, so every install sees the same set).
pub fn install() {
    // SAFETY: reading libxml2's allocator data symbols gives the current function
    // pointers. This runs BEFORE `xmlMemSetup`, so they are libxml2's default
    // allocator, not the counting functions the swap is about to install.
    let (f, m, r, s) = unsafe {
        (
            crate::libxml2::xmlFree,
            crate::libxml2::xmlMalloc,
            crate::libxml2::xmlRealloc,
            crate::libxml2::xmlMemStrdup,
        )
    };
    ORIG_FREE.get_or_init(|| f);
    ORIG_MALLOC.get_or_init(|| m);
    ORIG_REALLOC.get_or_init(|| r);
    ORIG_STRDUP.get_or_init(|| s);
    LIVE.with(|a| a.store(0, Ordering::Relaxed));
    TOTAL.with(|a| a.store(0, Ordering::Relaxed));
    // SAFETY: `xmlMemSetup` repoints libxml2's allocator at the counting functions;
    // they delegate to the saved originals, so every block is still allocated and
    // freed by libxml2's own allocator and the counter stays exact.
    unsafe { xmlMemSetup(count_free, count_malloc, count_realloc, count_strdup) };
}

/// Put libxml2's original allocator back. Safe to call when nothing was installed.
pub fn restore() {
    if ORIG_FREE.get().is_none() {
        return;
    }
    // SAFETY: the originals were saved by `install` and are libxml2's own allocator.
    unsafe {
        xmlMemSetup(
            *ORIG_FREE.get().expect("install ran"),
            *ORIG_MALLOC.get().expect("install ran"),
            *ORIG_REALLOC.get().expect("install ran"),
            *ORIG_STRDUP.get().expect("install ran"),
        );
    }
}

/// An installed counting allocator: restores libxml2's original allocator on drop,
/// so a panic inside the measured run cannot leave the counting allocator in place.
pub struct Counting;

impl Counting {
    /// Install the counting allocator; the returned guard restores it on drop.
    pub fn install() -> Counting {
        install();
        Counting
    }
}

impl Drop for Counting {
    fn drop(&mut self) {
        restore();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apply::tests::lock;
    use crate::libxml2::{xmlFree, xmlMalloc, xmlStrdup};

    /// The counter counts a malloc and its free, and a strdup, exactly: each block
    /// the counting allocator hands out is one live block until it is freed. This
    /// pins the facility itself; the repeated-build road rides it in `capi_corpus`.
    #[test]
    fn the_counter_counts_blocks_and_their_frees() {
        let _guard = lock();
        // SAFETY: the counting allocator is installed over libxml2's own and
        // restored by the guard; the blocks are ours for the whole test.
        let counting = Counting::install();
        unsafe {
            assert_eq!(live(), 0, "the counter starts at zero");
            let a = xmlMalloc(32);
            assert!(!a.is_null());
            assert_eq!(live(), 1, "one live block after a malloc");
            let b = xmlStrdup(c"hello".as_ptr().cast::<XmlChar>());
            assert!(!b.is_null());
            assert_eq!(live(), 2, "a strdup is one more live block");
            xmlFree(a);
            assert_eq!(live(), 1, "freeing takes it back down");
            xmlFree(b.cast::<c_void>());
            assert_eq!(live(), 0, "and the last free empties it");
        }
        drop(counting);
        assert_eq!(
            live(),
            0,
            "the guard restored the allocator; the counter is idle"
        );
    }
}
