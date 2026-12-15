//! Scoped scheduling for the interpreter and the optional Rust backend.
use std::sync::{
    Mutex, OnceLock,
    atomic::{AtomicUsize, Ordering},
};

static WORKERS: AtomicUsize = AtomicUsize::new(0);
static CAP: OnceLock<usize> = OnceLock::new();

struct Permit;
impl Drop for Permit {
    fn drop(&mut self) {
        WORKERS.fetch_sub(1, Ordering::Relaxed);
    }
}

pub(crate) fn join<A: Send, B>(
    left: impl FnOnce() -> A + Send,
    right: impl FnOnce() -> B,
) -> (A, B) {
    let cap = *CAP.get_or_init(|| std::thread::available_parallelism().map_or(1, usize::from));
    if WORKERS
        .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
            (n < cap).then_some(n + 1)
        })
        .is_err()
    {
        return (left(), right());
    }
    let _permit = Permit;
    let task = Mutex::new(Some(left));
    let run = || {
        let f = task.lock().unwrap().take().unwrap();
        f()
    };
    std::thread::scope(
        |scope| match std::thread::Builder::new().spawn_scoped(scope, run) {
            Ok(thread) => {
                let b = right();
                (
                    thread
                        .join()
                        .unwrap_or_else(|e| std::panic::resume_unwind(e)),
                    b,
                )
            }
            Err(_) => (run(), right()),
        },
    )
}
