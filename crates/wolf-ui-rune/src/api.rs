//! Bridge between the async Wolf API (tokio) and Rune's single-threaded state.
//!
//! `api.run(future, apply)` runs `future` on a small tokio runtime and then applies the result
//! to `State` on the UI thread via `AppHandle::update`. Never block the UI thread on the network.

use std::future::Future;
use std::sync::Arc;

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
            .thread_name("wolf-api")
            .enable_all()
            .build()
            .expect("tokio runtime");
        let client = wolf_api::client().expect("build Wolf API client");
        Self { client: Arc::new(client), runtime: Arc::new(runtime), handle }
    }

    /// Run `make(client)` off the UI thread, then `apply(state, tx, output)` on it.
    pub fn run<F, Fut, T>(&self, make: F, apply: impl FnOnce(&mut State, &mut Tx, T) + Send + 'static)
    where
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
        self.runtime.spawn(make(self.client.clone(), self.handle.clone()));
    }
}
