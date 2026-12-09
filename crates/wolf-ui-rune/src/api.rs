//! Bridge between the async Wolf API (tokio) and Rune's single-threaded state.
//!
//! `api.run(future, apply)` runs `future` on a small tokio runtime and then applies the result
//! to `State` on the UI thread via `AppHandle::update`. Never block the UI thread on the network.
//!
//! `api.spawn` is for long-lived work (the SSE event listener). `api.spawn_cancellable` hands
//! the task a [`Cancel`] and returns a [`Task`] that aborts it when dropped, so a listener's
//! lifetime follows the screen/profile that started it.

use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use rune::{AppHandle, Tx};

use crate::state::State;

#[derive(Clone)]
pub struct Api {
    pub client: Arc<wolf_api::WolfApi>,
    runtime: Arc<tokio::runtime::Runtime>,
    handle: AppHandle<State>,
}

impl Api {
    pub fn start(handle: AppHandle<State>) -> Self {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            // Only the image cache's file IO uses the blocking pool: a grid of covers reads
            // through two threads instead of one thread per cover. Idle threads exit after 10 s.
            .max_blocking_threads(2)
            .thread_name("wolf-api")
            .enable_all()
            .build()
            .expect("tokio runtime");
        let client = wolf_api::client().expect("build Wolf API client");
        Self {
            client: Arc::new(client),
            runtime: Arc::new(runtime),
            handle,
        }
    }

    /// Run `make(client)` off the UI thread, then `apply(state, tx, output)` on it.
    pub fn run<F, Fut, T>(
        &self,
        make: F,
        apply: impl FnOnce(&mut State, &mut Tx, T) + Send + 'static,
    ) where
        F: FnOnce(Arc<wolf_api::WolfApi>) -> Fut,
        Fut: Future<Output = T> + Send + 'static,
        T: Send + 'static,
    {
        let fut = make(self.client.clone());
        let handle = self.handle.clone();
        self.runtime.spawn(async move {
            let out = fut.await;
            handle.update(move |s, tx| apply(s, tx, out));
        });
    }

    /// Spawn a long-lived task (e.g. the SSE event listener) that pushes updates itself.
    pub fn spawn<Fut>(&self, make: impl FnOnce(Arc<wolf_api::WolfApi>, AppHandle<State>) -> Fut)
    where
        Fut: Future<Output = ()> + Send + 'static,
    {
        self.runtime
            .spawn(make(self.client.clone(), self.handle.clone()));
    }

    /// Like [`Api::spawn`], but the task gets a [`Cancel`] flag and is aborted when the returned
    /// [`Task`] is dropped (or [`Task::cancel`] is called). Store the `Task` in state: replacing it
    /// when the screen/profile changes cancels the previous listener.
    pub fn spawn_cancellable<Fut>(
        &self,
        make: impl FnOnce(Arc<wolf_api::WolfApi>, AppHandle<State>, Cancel) -> Fut,
    ) -> Task
    where
        Fut: Future<Output = ()> + Send + 'static,
    {
        let cancel = Cancel::default();
        let fut = make(self.client.clone(), self.handle.clone(), cancel.clone());
        let join = self.runtime.spawn(fut);
        Task {
            cancel,
            abort: join.abort_handle(),
        }
    }
}

/// Cooperative cancellation flag handed to tasks started with
/// [`Api::spawn_cancellable`]. Long-lived loops check it so they stop even between two events.
#[derive(Clone, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

/// Handle to a task started with [`Api::spawn_cancellable`]. Dropping it cancels the task.
pub struct Task {
    cancel: Cancel,
    abort: tokio::task::AbortHandle,
}

impl Drop for Task {
    fn drop(&mut self) {
        self.cancel.cancel();
        self.abort.abort();
    }
}
