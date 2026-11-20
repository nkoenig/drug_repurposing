//! Work that must not freeze the window: store reads, gene lookups, runs.
//!
//! Each task gets its own thread and a single-threaded tokio runtime, so the
//! pipeline's futures need not be `Send` and the UI thread never blocks on a
//! network call. A finished task wakes the window to draw its result.

use std::future::Future;
use std::sync::mpsc;

/// A value being computed off the UI thread.
pub struct Task<T> {
    rx: mpsc::Receiver<T>,
    done: Option<T>,
}

impl<T: Send + 'static> Task<T> {
    pub fn spawn<F, Fut>(ctx: &egui::Context, make: F) -> Self
    where
        F: FnOnce() -> Fut + Send + 'static,
        Fut: Future<Output = T>,
    {
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("a current-thread runtime always builds");
            let out = rt.block_on(make());
            let _ = tx.send(out);
            ctx.request_repaint();
        });
        Self { rx, done: None }
    }

    /// A task that is already finished, for tests and for values in hand.
    pub fn ready(value: T) -> Self {
        let (_tx, rx) = mpsc::channel();
        Self {
            rx,
            done: Some(value),
        }
    }

    /// The result, once there is one.
    pub fn poll(&mut self) -> Option<&T> {
        if self.done.is_none()
            && let Ok(v) = self.rx.try_recv()
        {
            self.done = Some(v);
        }
        self.done.as_ref()
    }

    pub fn take(&mut self) -> Option<T> {
        self.poll();
        self.done.take()
    }

    pub fn is_pending(&mut self) -> bool {
        self.poll().is_none()
    }
}

/// Run a future to completion on a fresh current-thread runtime, blocking.
/// For reads that take milliseconds (a store query) and tests.
pub fn block_on<Fut: Future>(fut: Fut) -> Fut::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a current-thread runtime always builds")
        .block_on(fut)
}
