//! The caller-thread dispatch for HOST callbacks.
//!
//! libxslt calls every registered host function synchronously from the
//! transform — on the thread that entered `xsltApplyStylesheet`. The engine
//! walk runs on the 64 MiB worker (the stack guard's budget — a Rust frame per
//! level overflows the host's stack before the depth guard fires), so a callback
//! dispatched straight from there runs on a thread the host never saw: PHP 8.3
//! compares the C stack pointer against its own thread's recorded stack and
//! aborts a userland call from any other thread ("Maximum call stack size of
//! ... reached"), and a host's thread-affine state (PHP's executor globals, a
//! Python thread state) is simply wrong there. The walk stays on the worker;
//! only the callback crosses.
//!
//! The two ends: [`PumpEnd`] rides the worker (an `Arc`, `Send + Sync` — the
//! hooks hold it) and blocks on every `dispatch`; [`Pump`] stays on the
//! caller's thread (a `Receiver` is `Send` but not `Sync`, so it never crosses)
//! and serves the jobs until the run answers `Done`. A NESTED run (a callback
//! that applies another stylesheet) builds its OWN pair on the caller's thread
//! and serves it there, so the two never cross: the outer worker stays blocked
//! while the inner run completes, exactly as libxslt's synchronous re-entry
//! would.
//!
//! What crosses is ONLY the callback call itself: every libxml2 object the
//! callback reads was built and its context fields set BEFORE the dispatch, and
//! read back AFTER it, so the channel's send/recv ordering is the only
//! synchronization either side needs. The job carries the callback's code
//! address and its arguments as `usize`s (a raw pointer is not `Send`).

use std::any::Any;
use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};

/// One message on the worker → caller channel: a callback to run (with its own
/// answer channel — the ack rides the job, so neither end holds a receiver it
/// cannot share), or the end of the run (the worker's last word — `serve` stops
/// here and the caller joins).
enum Msg {
    Call {
        job: Box<dyn FnOnce() + Send>,
        ack: Sender<Reply>,
    },
    /// The worker finished what the callback asked it to do.
    BackDone,
    Done,
}

/// What the caller tells the waiting worker: the callback ended, or it needs something of
/// the run, whose state belongs to the worker's thread.
enum Reply {
    Ended,
    Back(Box<dyn FnOnce() + Send>),
}

thread_local! {
    /// The callbacks this thread is running for a worker, innermost last.
    static SERVING: RefCell<Vec<Serving>> = const { RefCell::new(Vec::new()) };
    /// The way to the host of the run that this thread works for.
    static HOST: RefCell<Option<Arc<PumpEnd>>> = const { RefCell::new(None) };
}

/// Set the way to the host for [`on_host`]. `None` when the run is over.
pub(crate) fn work_for(host: Option<Arc<PumpEnd>>) {
    HOST.with(|slot| *slot.borrow_mut() = host);
}

/// One callback being run: how to reach its worker, and where the worker answers.
#[derive(Clone)]
struct Serving {
    ack: Sender<Reply>,
    pump: *const Pump,
}

/// Lets a closure cross to the other thread although it holds raw pointers.
struct Crossing<T>(T);

// SAFETY: only [`crossing`] makes one, and it waits until the other thread is done with
// it. So the two threads never use what is inside at the same time.
unsafe impl<T> Send for Crossing<T> {}

impl<T> Crossing<T> {
    fn into_inner(self) -> T {
        self.0
    }
}

/// Run `f` where the transform's state is. In a callback that was moved to the caller's
/// thread that is the waiting worker, everywhere else this thread.
pub(crate) fn on_worker<R>(f: impl FnOnce() -> R) -> R {
    let Some(serving) = SERVING.with(|slot| slot.borrow().last().cloned()) else {
        return f();
    };
    crossing(f, |job| {
        if serving.ack.send(Reply::Back(job)).is_ok() {
            // SAFETY: the pump is serving the callback that called this function.
            unsafe { (*serving.pump).serve_until_back_done() };
        }
    })
}

/// Call a function of the host, on the thread it called the library on. libxslt has only that
/// one, and a host may keep something there: an interpreter's state, or libxml2's own variables.
pub(crate) fn on_host<R>(f: impl FnOnce() -> R) -> R {
    let Some(host) = HOST.with(|slot| slot.borrow().clone()) else {
        return f();
    };
    crossing(f, |job| host.dispatch(job))
}

/// Run `f` on another thread: `send` hands it over and returns when it is over.
fn crossing<R>(f: impl FnOnce() -> R, send: impl FnOnce(Box<dyn FnOnce() + Send>)) -> R {
    let mut answer: Option<std::thread::Result<R>> = None;
    let out = &raw mut answer;
    let crossing = Crossing((f, out));
    let job: Box<dyn FnOnce() + '_> = Box::new(move || {
        let (f, out) = crossing.into_inner();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
        // SAFETY: `answer` lives until this function returns, which is after the job.
        unsafe { *out = Some(result) };
    });
    // SAFETY: the job only borrows what lives in this frame. `send` does not return before the
    // other thread said that the job is over, or is gone together with the job. The job is
    // `Send` by the argument at [`Crossing`].
    let job = unsafe {
        std::mem::transmute::<Box<dyn FnOnce() + '_>, Box<dyn FnOnce() + Send + 'static>>(job)
    };
    send(job);
    match answer {
        Some(Ok(value)) => value,
        Some(Err(panic)) => std::panic::resume_unwind(panic),
        None => panic!("the other thread of the transform is gone"),
    }
}

/// The worker's end of one run's dispatch. `Send + Sync` — the hook closures
/// hold it in an `Arc` for the run's whole life, and the run body sends `Done`
/// through it.
pub struct PumpEnd {
    tx: Sender<Msg>,
    inline: std::sync::Arc<AtomicBool>,
}

impl PumpEnd {
    /// Run `job` on the caller's thread and return once it has. In inline mode
    /// (no worker was spawned) the job runs on the current thread instead —
    /// there is nobody to cross to.
    pub fn dispatch(&self, job: Box<dyn FnOnce() + Send>) {
        if self.inline.load(Ordering::Acquire) {
            job();
            return;
        }
        // The caller is blocked in `serve` for the whole run, so the send
        // cannot fail while a run is live; a failed send means the pump is
        // dead and there is nothing to wait for.
        let (ack_tx, ack_rx) = channel();
        if self.tx.send(Msg::Call { job, ack: ack_tx }).is_err() {
            return;
        }
        // The ack answers AFTER the job returned, which is the ordering edge
        // the worker's post-call reads (the value stack, the raised error)
        // depend on.
        // Meanwhile the callback may need this thread.
        while let Ok(Reply::Back(job)) = ack_rx.recv() {
            job();
            let _ = self.tx.send(Msg::BackDone);
        }
    }

    /// The run's end-of-run signal — sent after the run's cleanup, so the
    /// caller serves nothing more and joins a worker that is about to end.
    pub fn send_done(&self) {
        let _ = self.tx.send(Msg::Done);
    }
}

/// The caller's end of one run's dispatch. Never crosses a thread: a
/// `Receiver` is `Send` but not `Sync`, and only the caller's thread — the one
/// the host entered — serves the jobs.
pub struct Pump {
    rx: Receiver<Msg>,
    inline: std::sync::Arc<AtomicBool>,
}

impl Pump {
    /// A fresh pair for one run: the caller keeps this end, the worker and the
    /// hooks get [`PumpEnd`].
    pub fn new() -> (Pump, PumpEnd) {
        let (tx, rx) = channel();
        let inline = std::sync::Arc::new(AtomicBool::new(false));
        (
            Pump {
                rx,
                inline: std::sync::Arc::clone(&inline),
            },
            PumpEnd { tx, inline },
        )
    }

    /// Serve jobs until the run answers `Done`.
    ///
    /// A job is the callback call alone (host code), so it cannot raise a Rust
    /// panic; the guard is belt-and-braces — a panic must never leave the
    /// worker waiting on the ack (the run would hang), so the ack goes out
    /// first and the panic is re-raised only after the loop ends and the caller
    /// is free to unwind.
    pub fn serve(&self) {
        let mut panicked: Option<Box<dyn Any + Send>> = None;
        while let Ok(msg) = self.rx.recv() {
            match msg {
                Msg::Call { job, ack } => panicked = self.run(job, ack).or(panicked),
                Msg::BackDone => {}
                Msg::Done => break,
            }
        }
        if let Some(p) = panicked {
            std::panic::resume_unwind(p);
        }
    }

    /// Run one callback and tell the worker that it ended. The answer is its panic.
    fn run(
        &self,
        job: Box<dyn FnOnce() + Send>,
        ack: Sender<Reply>,
    ) -> Option<Box<dyn Any + Send>> {
        SERVING.with(|slot| {
            slot.borrow_mut().push(Serving {
                ack: ack.clone(),
                pump: self,
            });
        });
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job));
        SERVING.with(|slot| slot.borrow_mut().pop());
        let _ = ack.send(Reply::Ended);
        result.err()
    }

    /// Wait for the worker to do what a callback asked for. That work may call the host
    /// again, on this thread.
    fn serve_until_back_done(&self) {
        while let Ok(msg) = self.rx.recv() {
            match msg {
                Msg::Call { job, ack } => {
                    if let Some(panic) = self.run(job, ack) {
                        std::panic::resume_unwind(panic);
                    }
                }
                Msg::BackDone | Msg::Done => break,
            }
        }
    }

    /// Put the pump in inline mode: every `dispatch` runs its job on the
    /// current thread. Only the spawn-failed fallback sets it, before the
    /// engine starts on that thread.
    pub fn set_inline(&self) {
        self.inline.store(true, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::AtomicUsize;
    use std::thread;

    /// A dispatch runs the job on the CALLER's thread, not the worker's — the
    /// whole point of the pump (a host checks its own thread).
    #[test]
    fn the_job_runs_on_the_calling_thread() {
        let (pump, end) = Pump::new();
        let caller_id = thread::current().id();
        let seen = Arc::new(AtomicUsize::new(0));
        let seen_w = Arc::clone(&seen);
        let end_w = end;
        let worker = thread::spawn(move || {
            let id_before = thread::current().id();
            end_w.dispatch(Box::new(move || {
                // 1 = ran on the caller, 2 = ran on the worker.
                if thread::current().id() == caller_id {
                    seen_w.store(1, Ordering::SeqCst);
                } else {
                    seen_w.store(2, Ordering::SeqCst);
                }
                assert_ne!(id_before, thread::current().id());
            }));
            end_w.send_done();
        });
        pump.serve();
        worker.join().unwrap();
        assert_eq!(seen.load(Ordering::SeqCst), 1, "the job ran on the caller");
    }

    /// A function of the host runs on the caller's thread and its answer comes back; without a run it stays.
    #[test]
    fn on_host_crosses_and_brings_the_answer_back() {
        let here = thread::current().id();
        assert_eq!(on_host(|| thread::current().id()), here);
        let (pump, end) = Pump::new();
        let end = Arc::new(end);
        let worker = thread::spawn(move || {
            work_for(Some(Arc::clone(&end)));
            let ran_on = on_host(|| thread::current().id());
            work_for(None);
            end.send_done();
            ran_on
        });
        pump.serve();
        assert_eq!(worker.join().unwrap(), here);
    }

    /// Several dispatches in order, each answered before the next.
    #[test]
    fn dispatches_run_in_order_and_each_is_answered() {
        let (pump, end) = Pump::new();
        let order = Arc::new(std::sync::Mutex::new(Vec::new()));
        let order_w = Arc::clone(&order);
        let worker = thread::spawn(move || {
            for i in 0..5 {
                let order_w = Arc::clone(&order_w);
                end.dispatch(Box::new(move || order_w.lock().unwrap().push(i)));
            }
            end.send_done();
        });
        pump.serve();
        worker.join().unwrap();
        assert_eq!(*order.lock().unwrap(), vec![0, 1, 2, 3, 4]);
    }

    /// Inline mode (the spawn-failed fallback): the job runs where it stands,
    /// with no server and no hang.
    #[test]
    fn inline_mode_runs_the_job_on_the_current_thread() {
        let (pump, end) = Pump::new();
        pump.set_inline();
        let ran = Arc::new(AtomicUsize::new(0));
        let ran_w = Arc::clone(&ran);
        end.dispatch(Box::new(move || {
            ran_w.store(1, Ordering::SeqCst);
        }));
        assert_eq!(ran.load(Ordering::SeqCst), 1);
        // Done is buffered and never served — dropping both ends frees them.
        end.send_done();
    }

    /// A job that panics still answers the ack (the worker must not hang); the
    /// panic is re-raised by `serve` once the loop ends.
    #[test]
    fn a_panicking_job_still_answers_and_serve_re_raises() {
        let (pump, end) = Pump::new();
        let worker = thread::spawn(move || {
            end.dispatch(Box::new(|| panic!("job panic")));
            end.send_done();
        });
        let served = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| pump.serve()));
        assert!(served.is_err(), "serve re-raises the job's panic");
        worker.join().unwrap();
    }

    /// The nested-run shape: a job that runs ANOTHER pump on the caller's
    /// thread completes while the outer worker stays blocked — the outer
    /// dispatch is answered after the inner run ends.
    #[test]
    fn a_nested_pump_serves_on_the_caller_thread() {
        let (outer, outer_end) = Pump::new();
        let inner_done = Arc::new(AtomicUsize::new(0));
        let inner_done_w = Arc::clone(&inner_done);
        let worker = thread::spawn(move || {
            // The nested run's own pair: its caller end rides the job (a
            // Receiver is Send — moving it into the job is sound), its worker
            // end spawns the nested worker.
            let (inner_pump, inner_end) = Pump::new();
            let done = Arc::clone(&inner_done_w);
            outer_end.dispatch(Box::new(move || {
                let nested = thread::spawn(move || {
                    inner_end.dispatch(Box::new(move || {
                        done.store(1, Ordering::SeqCst);
                    }));
                    inner_end.send_done();
                });
                inner_pump.serve();
                nested.join().unwrap();
            }));
            outer_end.send_done();
        });
        outer.serve();
        worker.join().unwrap();
        assert_eq!(inner_done.load(Ordering::SeqCst), 1);
    }

    /// A callback asks the worker for something, and that calls the host once more.
    #[test]
    fn a_callback_can_run_something_on_the_worker() {
        let (pump, end) = Pump::new();
        let end = Arc::new(end);
        let end_w = Arc::clone(&end);
        let caller = thread::current().id();
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen_w = Arc::clone(&seen);
        let worker = thread::spawn(move || {
            let here = thread::current().id();
            let end_in = Arc::clone(&end_w);
            end_w.dispatch(Box::new(move || {
                let local = 5;
                let sum = on_worker(|| {
                    assert_eq!(thread::current().id(), here);
                    let seen_in = Arc::clone(&seen_w);
                    end_in.dispatch(Box::new(move || {
                        assert_eq!(thread::current().id(), caller);
                        let inner = on_worker(|| thread::current().id() == here);
                        seen_in.lock().unwrap().push(i32::from(inner));
                    }));
                    local + 1
                });
                assert_eq!(thread::current().id(), caller);
                seen_w.lock().unwrap().push(sum);
            }));
            end_w.send_done();
        });
        pump.serve();
        worker.join().unwrap();
        assert_eq!(*seen.lock().unwrap(), vec![1, 6]);
        assert_eq!(on_worker(|| 3), 3, "outside a callback it runs here");
    }
}
