//! Bridge between the async Wolf API (tokio) and Rune's single-threaded state.
//!
//! Only a change the view reads rebuilds and redraws, so a refresh that finds nothing new costs
//! no frame. Never block the UI thread on the network.
//!
//! Long-lived work (the Wolf event listener, image pulls) is spawned with [`Api::spawn`] and
//! pushes its own updates through [`commit`].

use std::future::Future;
use std::sync::Arc;

use rune::{AppHandle, Tx};

use crate::domain::Outcome;
use crate::domain::events::EventUpdate;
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

/// Request the poll hook when this session's joined lobby changed, returning the update to
/// commit. Requesting before [`commit`] lets the same frame rebuild with the timer's new state.
pub(crate) fn event_update(tx: &mut Tx, applied: EventUpdate) -> Update {
    if applied.joined_lobby_changed {
        tx.request_poll();
    }
    applied.update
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
        // A screen still waiting for its entry control gets it when the data builds it.
        crate::focus::data_landed(s, tx, crate::screens::entry_focus);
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
        Self::with_client(handle, wolf_api::client().expect("build Wolf API client"))
    }

    /// [`Api::start`] with a given client (tests point it at a stand-in Wolf).
    pub fn with_client(handle: AppHandle<State>, client: wolf_api::WolfApi) -> Self {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            // Only the image cache's file IO uses the blocking pool: a grid of covers reads
            // through two threads instead of one thread per cover. Idle threads exit after 10 s.
            .max_blocking_threads(2)
            .thread_name("wolf-api")
            .enable_all()
            .build()
            .expect("tokio runtime");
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

    /// Spawn a long-lived task (the Wolf event listener, an image pull) that pushes its own
    /// updates through [`commit`].
    pub fn spawn<Fut>(&self, make: impl FnOnce(Arc<wolf_api::WolfApi>, AppHandle<State>) -> Fut)
    where
        Fut: Future<Output = ()> + Send + 'static,
    {
        self.runtime
            .spawn(make(self.client.clone(), self.handle.clone()));
    }
}
