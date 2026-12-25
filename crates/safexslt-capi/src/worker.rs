//! Threads with a large stack that wait for the next run.
//!
//! The engine runs on a thread of its own, because a host's stack is too small for deep recursion. Starting one takes
//! longer than a small transformation, so a thread stays for the next run. It is never needed for correctness: whenever
//! something about a waiting thread is in doubt, the run gets a new one.
//!
//! * After a `fork` the child has the list but not the threads. Each entry knows its process.
//! * On Unix an idle thread ends after [`IDLE`]. Programs there look at the number of their threads (Python warns about a
//!   `fork` when there are several), and the library may be unloaded.
//! * On Windows an idle thread waits for ever. Nobody forks there, and a thread that never wakes up can't return into a
//!   library that was unloaded meanwhile. For the same reason nothing ends the threads when the list goes away.
//! * A thread whose run panicked or went deep is not kept: the first may have left something behind, the second holds on
//!   to the memory of its stack.

use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Mutex, TryLockError};
use std::time::Duration;

use safexslt::locks::LockAnyway;

type Job = Box<dyn FnOnce() + Send>;

/// How long a thread waits for the next run, where it does not wait for ever.
const IDLE: Option<Duration> = if cfg!(windows) {
    None
} else {
    Some(Duration::from_millis(100))
};

/// So many threads wait at most. More runs than that at the same time start new threads.
const MOST: usize = 16;

/// A run that used more stack than this does not leave its thread behind.
const DEEP: usize = 1024 * 1024;

/// The threads that wait, the last one used at the end.
static WAITING: Mutex<Vec<Worker>> = Mutex::new(Vec::new());

/// The way to a thread that waits.
struct Worker {
    jobs: Sender<Job>,
    /// Its number in this process.
    number: u64,
    process: u32,
}

impl Worker {
    /// Start a thread. None when the system has no room for its stack.
    fn start() -> Option<Self> {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let number = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let (jobs, todo) = channel();
        std::thread::Builder::new()
            .stack_size(safexslt::TRANSFORM_STACK)
            .spawn(move || work(&todo, number))
            .ok()?;
        Some(Worker {
            jobs,
            number,
            process: std::process::id(),
        })
    }

    /// Take a waiting thread, or start one.
    fn get() -> Option<Self> {
        // Another thread may have held the lock at the moment of a `fork`, and then nobody ever opens it in the child.
        let mut waiting = match WAITING.try_lock() {
            Ok(waiting) => waiting,
            Err(TryLockError::Poisoned(e)) => e.into_inner(),
            Err(TryLockError::WouldBlock) => return Self::start(),
        };
        if waiting
            .last()
            .is_some_and(|w| w.process != std::process::id())
        {
            // Dropping them would touch what the parent's threads left half done.
            std::mem::forget(std::mem::take(&mut *waiting));
        }
        let found = waiting.pop();
        drop(waiting);
        found.or_else(Self::start)
    }

    /// Let the thread wait for the next run. Without a place in the list it ends.
    fn keep(self) {
        if let Ok(mut waiting) = WAITING.try_lock()
            && waiting.len() < MOST
        {
            waiting.push(self);
        }
    }
}

/// The life of a thread: one job after the other, until nobody can send one any more.
fn work(todo: &Receiver<Job>, number: u64) {
    loop {
        let job = match IDLE {
            None => todo.recv().ok(),
            Some(idle) => match todo.recv_timeout(idle) {
                Ok(job) => Some(job),
                Err(RecvTimeoutError::Disconnected) => None,
                Err(RecvTimeoutError::Timeout) => {
                    let mut waiting = WAITING.lock_anyway();
                    if let Some(at) = waiting.iter().position(|w| w.number == number) {
                        waiting.remove(at);
                        return;
                    }
                    // Somebody has just taken this thread, so a job is on its way.
                    continue;
                }
            },
        };
        let Some(job) = job else { return };
        // The caller learns about a panic from the answer that doesn't come.
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(job)).is_err() {
            return;
        }
    }
}

/// Run `job` on a thread with a large stack and do `meanwhile` on this one, which must return when the job has ended.
/// The job says whether its thread is good for another run. When there is no thread, the job comes back.
pub(crate) fn run<T: Send, J: FnOnce() -> (T, bool) + Send>(
    job: J,
    meanwhile: impl FnOnce(),
) -> Result<T, J> {
    let Some(worker) = Worker::get() else {
        return Err(job);
    };
    let (answer, answers) = channel();
    let job: Box<dyn FnOnce() + Send + '_> = Box::new(move || {
        let (value, good) = job();
        let shallow = safexslt::deepest_stack() < DEEP;
        // Nothing borrowed is left here: `job` was used up by its call.
        let _ = answer.send((value, good && shallow));
    });
    /// Waits until the job is over, also when `meanwhile` panics: the job uses what this thread's caller lent it.
    struct Wait<'a, T>(&'a Receiver<(T, bool)>, Option<(T, bool)>);
    impl<T> Wait<'_, T> {
        fn now(&mut self) {
            if self.1.is_none() {
                self.1 = self.0.recv().ok();
            }
        }
    }
    impl<T> Drop for Wait<'_, T> {
        fn drop(&mut self) {
            self.now();
        }
    }
    let mut wait = Wait(&answers, None);
    // SAFETY: only the lifetime changes. The job ends before this function does, because `wait` waits for its answer or
    // for the end of the sender in it, on every way out. Both come after the job's own part is used up or dropped.
    let job: Job = unsafe { std::mem::transmute::<Box<dyn FnOnce() + Send + '_>, Job>(job) };
    // A thread in the list, or a new one, is always there to take it.
    let sent = worker.jobs.send(job);
    drop(sent);
    meanwhile();
    wait.now();
    let (value, good) = wait.1.take().expect("the transform thread answers");
    if good {
        worker.keep();
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread::ThreadId;

    fn here(good: bool) -> ThreadId {
        run(|| (std::thread::current().id(), good), || ())
            .ok()
            .expect("a thread")
    }

    /// Other tests take threads from the same list, so this asks for one reuse in many tries.
    #[test]
    fn a_thread_is_used_again() {
        assert!((0..200).any(|_| here(true) == here(true)));
    }

    #[test]
    fn a_bad_thread_is_not_used_again() {
        let bad = here(false);
        assert!((0..50).all(|_| here(true) != bad));
    }

    #[test]
    fn a_job_may_borrow() {
        let text = String::from("lent");
        let mut seen = false;
        let length = run(|| (text.len(), true), || seen = true);
        assert_eq!(length.ok(), Some(4));
        assert!(seen);
    }

    #[test]
    fn a_panic_reaches_the_caller_and_the_next_job_works() {
        let hit = std::panic::catch_unwind(|| {
            run(|| -> ((), bool) { panic!("on purpose") }, || ()).is_ok()
        });
        assert!(hit.is_err());
        here(true);
    }

    #[test]
    fn many_at_once() {
        std::thread::scope(|scope| {
            for i in 0..40_u32 {
                scope.spawn(move || {
                    for k in 0..25 {
                        assert_eq!(run(|| (i * k, true), || ()).ok(), Some(i * k));
                    }
                });
            }
        });
        assert!(WAITING.lock_anyway().len() <= MOST);
    }

    #[cfg(unix)]
    #[test]
    fn an_idle_thread_ends() {
        here(true);
        // Other tests keep the list busy; at some point nothing is left.
        let empty = (0..100).any(|_| {
            std::thread::sleep(Duration::from_millis(100));
            WAITING.lock_anyway().is_empty()
        });
        assert!(empty);
    }
}
