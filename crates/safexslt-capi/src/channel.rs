//! Messages between the host's thread and the engine's: the few parts of `std::sync::mpsc` that this library needs.
//!
//! On macOS a thread that waits in `mpsc` uses a semaphore of the system that belongs to the thread and stays for its
//! whole life. After a `fork` it is invalid in the child, and the next wait there ends the process. Here everything a
//! wait needs belongs to the channel, and a child makes new channels.
//!
//! Waking a thread takes about as long as a small transformation, so whoever waits looks for a moment before it sleeps.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use safexslt::locks::LockAnyway;

/// How long a receiver looks before it sleeps.
const LOOK: Duration = Duration::from_micros(100);

struct Shared<T> {
    queue: Mutex<Queue<T>>,
    filled: Condvar,
    /// Changes with everything a receiver waits for, so that it can look without the lock.
    changes: AtomicUsize,
}

struct Queue<T> {
    messages: VecDeque<T>,
    senders: usize,
    receiver: bool,
}

impl<T> Shared<T> {
    /// Change the queue and wake the receiver.
    fn change<R>(&self, change: impl FnOnce(&mut Queue<T>) -> R) -> R {
        let mut queue = self.queue.lock_anyway();
        let result = change(&mut queue);
        self.changes.fetch_add(1, Ordering::Release);
        drop(queue);
        self.filled.notify_one();
        result
    }
}

/// The end that sends. The receiver learns when the last one is gone.
pub(crate) struct Sender<T>(Arc<Shared<T>>);

/// The end that receives.
pub(crate) struct Receiver<T>(Arc<Shared<T>>);

/// The other end is gone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Closed;

/// Why nothing came in time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Late {
    /// Something may still come.
    Timeout,
    /// The last sender is gone.
    Closed,
}

/// Make a channel.
pub(crate) fn channel<T>() -> (Sender<T>, Receiver<T>) {
    let shared = Arc::new(Shared {
        queue: Mutex::new(Queue {
            messages: VecDeque::new(),
            senders: 1,
            receiver: true,
        }),
        filled: Condvar::new(),
        changes: AtomicUsize::new(0),
    });
    (Sender(Arc::clone(&shared)), Receiver(shared))
}

impl<T> Sender<T> {
    /// Send a message. Without a receiver it is dropped.
    pub(crate) fn send(&self, message: T) -> Result<(), Closed> {
        self.0.change(|queue| {
            if !queue.receiver {
                return Err(Closed);
            }
            queue.messages.push_back(message);
            Ok(())
        })
    }
}

impl<T> Clone for Sender<T> {
    fn clone(&self) -> Self {
        self.0.queue.lock_anyway().senders += 1;
        Sender(Arc::clone(&self.0))
    }
}

impl<T> Drop for Sender<T> {
    fn drop(&mut self) {
        self.0.change(|queue| queue.senders -= 1);
    }
}

impl<T> Receiver<T> {
    /// The next message, however long it takes.
    pub(crate) fn recv(&self) -> Result<T, Closed> {
        self.wait(None).map_err(|_| Closed)
    }

    /// The next message, if it comes within `time`.
    pub(crate) fn recv_timeout(&self, time: Duration) -> Result<T, Late> {
        self.wait(Some(time))
    }

    fn wait(&self, time: Option<Duration>) -> Result<T, Late> {
        let start = Instant::now();
        loop {
            let seen = self.0.changes.load(Ordering::Acquire);
            if let Some(result) = take(&mut self.0.queue.lock_anyway()) {
                return result;
            }
            while self.0.changes.load(Ordering::Acquire) == seen {
                if start.elapsed() >= look() {
                    return self.sleep(time.map(|time| start + time));
                }
                std::hint::spin_loop();
            }
        }
    }

    fn sleep(&self, end: Option<Instant>) -> Result<T, Late> {
        let mut queue = self.0.queue.lock_anyway();
        loop {
            if let Some(result) = take(&mut queue) {
                return result;
            }
            queue = match end.map(|end| end.saturating_duration_since(Instant::now())) {
                None => self.0.filled.wait(queue).unwrap_or_else(|e| e.into_inner()),
                Some(Duration::ZERO) => return Err(Late::Timeout),
                Some(left) => {
                    let woken = self.0.filled.wait_timeout(queue, left);
                    woken.unwrap_or_else(|e| e.into_inner()).0
                }
            };
        }
    }
}

/// How long to look: not at all with a single processor, where the sender can only go on when we sleep.
fn look() -> Duration {
    static TIME: OnceLock<Duration> = OnceLock::new();
    *TIME.get_or_init(|| {
        let several = std::thread::available_parallelism().is_ok_and(|n| n.get() > 1);
        if several { LOOK } else { Duration::ZERO }
    })
}

/// What a receiver gets now, if anything.
fn take<T>(queue: &mut MutexGuard<'_, Queue<T>>) -> Option<Result<T, Late>> {
    match queue.messages.pop_front() {
        Some(message) => Some(Ok(message)),
        None if queue.senders == 0 => Some(Err(Late::Closed)),
        None => None,
    }
}

impl<T> Drop for Receiver<T> {
    fn drop(&mut self) {
        // The messages may own senders of this channel, so they go after the lock.
        let left = {
            let mut queue = self.0.queue.lock_anyway();
            queue.receiver = false;
            std::mem::take(&mut queue.messages)
        };
        drop(left);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_arrive_in_order_and_then_the_end() {
        let (tx, rx) = channel();
        let second = tx.clone();
        tx.send(1).unwrap();
        second.send(2).unwrap();
        drop(tx);
        assert_eq!((rx.recv(), rx.recv()), (Ok(1), Ok(2)));
        assert_eq!(rx.recv_timeout(Duration::ZERO), Err(Late::Timeout));
        drop(second);
        assert_eq!(rx.recv(), Err(Closed));
        assert_eq!(rx.recv_timeout(Duration::ZERO), Err(Late::Closed));
    }

    #[test]
    fn a_message_without_a_receiver_is_dropped() {
        let (tx, rx) = channel();
        let kept = Arc::new(());
        tx.send(Arc::clone(&kept)).unwrap();
        drop(rx);
        assert_eq!(Arc::strong_count(&kept), 1);
        assert_eq!(tx.send(Arc::clone(&kept)), Err(Closed));
        assert_eq!(Arc::strong_count(&kept), 1);
    }

    #[test]
    fn a_sleeping_receiver_wakes_up() {
        for pause in [0, 10, 100, 2000] {
            let (tx, rx) = channel();
            let (back, answers) = channel();
            let other = std::thread::spawn(move || {
                while let Ok(n) = rx.recv() {
                    back.send(n + 1).unwrap();
                }
            });
            for n in 0..20 {
                std::thread::sleep(Duration::from_micros(pause));
                tx.send(n).unwrap();
                assert_eq!(answers.recv(), Ok(n + 1));
            }
            drop(tx);
            assert_eq!(answers.recv(), Err(Closed));
            other.join().unwrap();
        }
    }

    #[test]
    fn many_senders() {
        let (tx, rx) = channel();
        std::thread::scope(|scope| {
            for _ in 0..8 {
                let tx = tx.clone();
                scope.spawn(move || (0..500).for_each(|n| tx.send(n).unwrap()));
            }
            drop(tx);
            let mut sum = 0;
            while let Ok(n) = rx.recv() {
                sum += n;
            }
            assert_eq!(sum, 8 * (499 * 500 / 2));
        });
    }
}
