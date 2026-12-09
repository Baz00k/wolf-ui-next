//! Where an icon's bytes come from: the persistent disk cache first, then Wolf's `get-icon`,
//! which also revalidates a disk hit (the BLAKE3 hash of the bytes; Wolf sends no ETag). Both run
//! off the UI thread through [`Api::run`]; their results land back in [`ImagesState`].

use std::sync::Arc;

use crate::api::{Api, Update};
use crate::image_cache::{Cached, DiskCache, Hash, content_hash};

use super::{Entry, ImagesState};

impl ImagesState {
    /// A fetch landed. `cached` is the hash of the bytes already drawn from the disk cache when
    /// this fetch is a revalidation, `None` when it is the first load.
    pub(super) fn finish_fetch(
        &self,
        key: &Arc<str>,
        px: f32,
        fetched: Fetched,
        cached: Option<Hash>,
    ) {
        self.inflight.borrow_mut().remove(key);
        let Some(cached) = cached else {
            let bytes: Arc<[u8]> = match fetched {
                Fetched::Bytes { bytes, .. } if !bytes.is_empty() => bytes,
                _ => {
                    self.entries.borrow_mut().insert(key.clone(), Entry::Failed);
                    return;
                }
            };
            let image = self.load(bytes.clone(), px);
            self.entries.borrow_mut().insert(
                key.clone(),
                Entry::Ready {
                    image,
                    px,
                    bytes,
                    previous: None,
                },
            );
            return;
        };
        match fetched {
            Fetched::Bytes { hash, .. } if hash == cached => {}
            Fetched::Bytes { bytes, .. } if !bytes.is_empty() => {
                // The cover changed in Wolf: decode the new bytes at the size the entry draws at
                // now, and keep drawing the cached pixels until they are ready.
                let (px, previous) = match self.entries.borrow().get(key) {
                    Some(Entry::Ready {
                        image,
                        px,
                        previous,
                        ..
                    }) => {
                        let shown = image.size().map(|_| image.pixels().clone());
                        (*px, shown.or_else(|| previous.clone()))
                    }
                    _ => (px, None),
                };
                self.refreshed.set(self.refreshed.get() + 1);
                let image = self.load(bytes.clone(), px);
                self.entries.borrow_mut().insert(
                    key.clone(),
                    Entry::Ready {
                        image,
                        px,
                        bytes,
                        previous,
                    },
                );
            }
            Fetched::Gone => {
                self.entries.borrow_mut().insert(key.clone(), Entry::Failed);
            }
            // Offline, Wolf restarting, or an empty answer: the cached cover stays.
            Fetched::Bytes { .. } | Fetched::Failed => {}
        }
    }

    /// The persistent cache answered the first request for `key`. A hit starts decoding the
    /// cached bytes and returns their hash, which the fetch that follows revalidates against; a
    /// miss returns `None` and the fetch is a first load.
    pub(super) fn finish_disk_read(
        &self,
        key: &Arc<str>,
        px: f32,
        cached: Option<Cached>,
    ) -> Option<Hash> {
        let cached = cached?;
        self.inflight.borrow_mut().remove(key);
        self.disk_hits.set(self.disk_hits.get() + 1);
        let image = self.load(cached.bytes.clone(), px);
        self.entries.borrow_mut().insert(
            key.clone(),
            Entry::Ready {
                image,
                px,
                bytes: cached.bytes,
                previous: None,
            },
        );
        Some(cached.hash)
    }

    pub(super) fn start_fetch(&self, api: &Api, key: Arc<str>, px: f32, cached: Option<Hash>) {
        if cached.is_none() {
            self.inflight.borrow_mut().insert(key.clone());
        }
        self.fetches.set(self.fetches.get() + 1);
        spawn_fetch(api, self.disk(), key, px, cached);
    }
}

/// Read the persistent cache off the UI thread, then draw a hit or fetch a miss.
pub(super) fn spawn_disk_read(api: &Api, disk: Arc<DiskCache>, key: Arc<str>, px: f32) {
    let path = key.clone();
    let api_for_apply = api.clone();
    api.run(
        move |_| async move {
            tokio::task::spawn_blocking(move || disk.read(&path))
                .await
                .ok()
                .flatten()
        },
        // Nothing on screen changes yet (a hit's decode commits the view when it lands).
        move |s, _tx, cached| {
            let revalidate = s.images.finish_disk_read(&key, px, cached);
            s.images.start_fetch(&api_for_apply, key, px, revalidate);
            Update::Unchanged
        },
    );
}

/// What a `get-icon` request came back with.
#[derive(Clone)]
pub(super) enum Fetched {
    Bytes {
        bytes: Arc<[u8]>,
        hash: Hash,
    },
    /// Wolf has no such icon: a 404 for a local icon path. (For a URL Wolf also answers 404 when
    /// the download fails, so that stays [`Fetched::Failed`].)
    Gone,
    Failed,
}

impl Fetched {
    pub(super) fn from_result(path: &str, result: Result<Vec<u8>, wolf_api::ApiError>) -> Fetched {
        match result {
            Ok(bytes) => {
                let bytes: Arc<[u8]> = bytes.into();
                Fetched::Bytes {
                    hash: content_hash(&bytes),
                    bytes,
                }
            }
            Err(error) if is_gone(path, http_status(&error)) => Fetched::Gone,
            Err(_) => Fetched::Failed,
        }
    }
}

/// Fetch `key` from Wolf. Hashing and the disk update happen on the runtime, not the UI thread.
/// `cached` is the hash already drawn from disk (a revalidation) or `None` (a first load).
fn spawn_fetch(
    api: &Api,
    disk: Option<Arc<DiskCache>>,
    key: Arc<str>,
    px: f32,
    cached: Option<Hash>,
) {
    let path = key.clone();
    api.run(
        move |client| async move {
            let fetched = Fetched::from_result(&path, client.utils().icon(&path).await);
            if let Some(disk) = disk
                && needs_disk_update(&fetched, cached)
            {
                let fetched = fetched.clone();
                let _ = tokio::task::spawn_blocking(move || {
                    update_disk(&disk, &path, &fetched, cached);
                })
                .await;
            }
            fetched
        },
        move |s, _tx, fetched| {
            let unchanged = cached.is_some()
                && matches!(&fetched, Fetched::Bytes { hash, .. } if Some(*hash) == cached);
            s.images.finish_fetch(&key, px, fetched, cached);
            // A revalidation that found the same bytes changes nothing on screen: no rebuild.
            Update::from(!unchanged)
        },
    );
}

/// Whether Wolf's answer differs from what the disk holds: new or changed bytes, or a gone icon.
fn needs_disk_update(fetched: &Fetched, cached: Option<Hash>) -> bool {
    match fetched {
        Fetched::Bytes { bytes, hash } => !bytes.is_empty() && Some(*hash) != cached,
        Fetched::Gone => cached.is_some(),
        Fetched::Failed => false,
    }
}

/// Keep the disk in step with what Wolf answered (blocking IO: runs on the blocking pool).
pub(super) fn update_disk(disk: &DiskCache, path: &str, fetched: &Fetched, cached: Option<Hash>) {
    if !needs_disk_update(fetched, cached) {
        return;
    }
    match fetched {
        Fetched::Bytes { bytes, hash } => {
            if let Err(error) = disk.write(path, bytes, hash) {
                tracing::debug!(%error, dir = %disk.dir().display(), "image cache write failed");
            }
        }
        Fetched::Gone => disk.remove(path),
        Fetched::Failed => {}
    }
}

fn http_status(error: &wolf_api::ApiError) -> Option<u16> {
    match error {
        wolf_api::ApiError::Status { status, .. } | wolf_api::ApiError::Wolf { status, .. } => {
            Some(status.as_u16())
        }
        _ => None,
    }
}

/// Wolf reads relative and absolute icon paths from its own disk, so a 404 means the file is
/// gone. For a URL Wolf also answers 404 when its download fails (offline), so it never is.
pub(super) fn is_gone(path: &str, status: Option<u16>) -> bool {
    status == Some(404) && !path.starts_with("http")
}

/// Test seam for the API's apply step: the bytes are in, off-thread decode starts, and the
/// decode-completion waker commits the view later (see `wake_on_load`).
#[cfg(test)]
pub fn finish_fetch_for_test(
    s: &crate::state::State,
    path: &str,
    px: f32,
    result: Result<Vec<u8>, wolf_api::ApiError>,
) {
    s.images.finish_fetch(
        &Arc::from(path),
        px,
        Fetched::from_result(path, result),
        None,
    );
}
