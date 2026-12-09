//! Bridge between the async Wolf API (tokio) and Rune's single-threaded state.
//!
//! `api.run(future, apply)` runs `future` on a small tokio runtime and then applies the result
//! to `State` on the UI thread. `apply` says what it did ([`Update`]): only a change the view reads
//! rebuilds and redraws, so a refresh that finds nothing new costs no frame. Never block the UI
//! thread on the network.
//!
//! `api.spawn` is for long-lived work (the Wolf event listener, image pulls) that pushes its own
//! updates through [`commit`].

use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use rune::{AppHandle, Tx};

use crate::domain::Outcome;
use crate::state::State;

/// What applying a background result did to [`State`].
#[derive(Debug)]
pub enum Update {
    /// Nothing the view reads changed: no rebuild, no redraw.
    Unchanged,
    /// The view reads something that changed: rebuild once, without motion.
    Changed,
    /// An action finished. The UI layer reacts (toast, focus, dialog) through
    /// [`crate::state::react`], which says whether that changed the view.
    Done(Outcome),
}

impl From<bool> for Update {
    fn from(changed: bool) -> Self {
        if changed {
            Self::Changed
        } else {
            Self::Unchanged
        }
    }
}

/// Commit an [`Update`] inside an `AppHandle::update_if`: returns whether the view must rebuild.
pub fn commit(s: &mut State, tx: &mut Tx, update: Update) -> bool {
    let changed = match update {
        Update::Unchanged => false,
        Update::Changed => true,
        Update::Done(outcome) => crate::state::react(s, tx, outcome),
    };
    if changed {
        // Data landing is not authored motion: snap to it (toasts still animate their entrance).
        tx.instant();
    }
    changed
}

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

    /// Run `make(client)` off the UI thread, then `apply(state, tx, output)` on it and
    /// [`commit`] what it reports.
    pub fn run<F, Fut, T>(
        &self,
        make: F,
        apply: impl FnOnce(&mut State, &mut Tx, T) -> Update + Send + 'static,
    ) where
        F: FnOnce(Arc<wolf_api::WolfApi>) -> Fut,
        Fut: Future<Output = T> + Send + 'static,
        T: Send + 'static,
    {
        let fut = make(self.client.clone());
        let handle = self.handle.clone();
        self.runtime.spawn(async move {
            let out = fut.await;
            handle.update_if(move |s, tx| {
                let update = apply(s, tx, out);
                commit(s, tx, update)
            });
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
