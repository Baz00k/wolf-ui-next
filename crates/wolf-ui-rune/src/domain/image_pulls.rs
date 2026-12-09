//! Docker image pulls (download / update) with progress, outcomes and result toasts.
//! Ported from `crates/wolf-ui/src/domain/image_pulls.rs` without Dioxus.
//!
//! Pulls are keyed by image reference and live in [`crate::domain::DomainState`], so they outlive
//! the dialog or screen that started them. Progress updates push into state and only redraw when
//! the whole percent changes.

use std::collections::HashMap;

use crate::api::Update;
use crate::domain::{Loadable, Outcome};
use crate::state::State;

/// Why an image is being pulled. Decides the progress label and how the result is announced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PullKind {
    Download,
    Update,
    /// Wolf UI checking its own image at startup. Only a new image is worth interrupting for.
    StartupUpdate,
}

impl PullKind {
    pub const fn progress_label(self) -> &'static str {
        match self {
            Self::Download => "Downloading",
            Self::Update | Self::StartupUpdate => "Updating",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PullOutcome {
    Downloaded,
    UpToDate,
    Failed,
}

impl PullOutcome {
    /// Whether the image is usable afterwards.
    pub const fn is_success(self) -> bool {
        matches!(self, Self::Downloaded | Self::UpToDate)
    }
}

/// Where one image's pull stands: running with its whole-percent progress, or finished.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pull {
    Active { kind: PullKind, progress: u8 },
    Finished(PullOutcome),
}

/// Every image pull this run started, keyed by image reference: one entry per image, so an image
/// can't be active without progress or keep a stale entry in a second map.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImagePullsState {
    pulls: HashMap<String, Pull>,
}

impl ImagePullsState {
    /// Mark `image` as pulling from 0%. False when it already is.
    pub fn start(&mut self, image: &str, kind: PullKind) -> bool {
        if self.is_pulling(image) {
            return false;
        }
        self.pulls
            .insert(image.to_owned(), Pull::Active { kind, progress: 0 });
        true
    }

    /// Record an active pull's progress. Returns whether the whole percent changed.
    pub fn set_progress(&mut self, image: &str, percent: u8) -> bool {
        match self.pulls.get_mut(image) {
            Some(Pull::Active { progress, .. }) if *progress != percent => {
                *progress = percent;
                true
            }
            _ => false,
        }
    }

    /// The pull ended: keep its outcome.
    pub fn finish(&mut self, image: &str, outcome: PullOutcome) {
        self.pulls.insert(image.to_owned(), Pull::Finished(outcome));
    }

    pub fn kind(&self, image: &str) -> Option<PullKind> {
        match self.pulls.get(image) {
            Some(Pull::Active { kind, .. }) => Some(*kind),
            _ => None,
        }
    }

    pub fn is_pulling(&self, image: &str) -> bool {
        self.kind(image).is_some()
    }

    pub fn progress(&self, image: &str) -> u8 {
        match self.pulls.get(image) {
            Some(Pull::Active { progress, .. }) => *progress,
            _ => 0,
        }
    }

    /// The latest finished pull's outcome. A pull that is running again has none until it ends.
    pub fn outcome(&self, image: &str) -> Option<PullOutcome> {
        match self.pulls.get(image) {
            Some(Pull::Finished(outcome)) => Some(*outcome),
            _ => None,
        }
    }

    #[cfg(test)]
    pub fn is_active(&self) -> bool {
        self.active().next().is_some()
    }

    /// Running pulls: image, kind, progress (any order).
    #[cfg(any(test, feature = "dev-scenes"))]
    pub fn active(&self) -> impl Iterator<Item = (&str, PullKind, u8)> {
        self.pulls.iter().filter_map(|(image, pull)| match pull {
            Pull::Active { kind, progress } => Some((image.as_str(), *kind, *progress)),
            Pull::Finished(_) => None,
        })
    }

    /// Finished pulls: image and outcome (any order).
    #[cfg(any(test, feature = "dev-scenes"))]
    pub fn outcomes(&self) -> impl Iterator<Item = (&str, PullOutcome)> {
        self.pulls.iter().filter_map(|(image, pull)| match pull {
            Pull::Finished(outcome) => Some((image.as_str(), *outcome)),
            Pull::Active { .. } => None,
        })
    }

    /// Marks `images` present for every image whose latest pull succeeded.
    pub fn mark_pulled(&self, images: &mut HashMap<String, bool>) {
        for (image, exists) in images.iter_mut() {
            if self.outcome(image).is_some_and(PullOutcome::is_success) {
                *exists = true;
            }
        }
    }
}

/// Starts pulling `image` in the background. `title` names it in the result toast.
/// Starting a pull for an image that is already pulling does nothing.
pub fn start_image_pull(s: &mut State, image: String, kind: PullKind, title: String) {
    if s.domain.pulls.is_pulling(&image) {
        return;
    }
    let Some(api) = s.api.clone() else {
        return;
    };

    s.domain.pulls.start(&image, kind);

    let task_image = image.clone();
    api.spawn(move |client, handle| async move {
        let progress_image = task_image.clone();
        let progress_handle = handle.clone();
        let result = pull_image(&client, &progress_image, |value| {
            let percent = value.round() as u8;
            let image = progress_image.clone();
            progress_handle.update_if(move |s, _tx| s.domain.pulls.set_progress(&image, percent));
        })
        .await;

        let outcome = match result {
            Ok(true) => PullOutcome::Downloaded,
            Ok(false) => PullOutcome::UpToDate,
            Err(error) => {
                tracing::warn!(image = %task_image, %error, "image pull failed");
                PullOutcome::Failed
            }
        };

        handle.update_if(move |s, tx| {
            s.domain.pulls.finish(&task_image, outcome);
            if outcome.is_success() {
                mark_pulled_everywhere(s, &task_image);
            }
            s.domain.apps_revision = s.domain.apps_revision.wrapping_add(1);
            let finished = Outcome::PullFinished {
                kind,
                title,
                outcome,
            };
            crate::api::commit(s, tx, Update::Done(finished))
        });
    });
}

async fn pull_image(
    api: &wolf_api::WolfApi,
    image: &str,
    on_progress: impl FnMut(f64),
) -> Result<bool, String> {
    let docker = api.docker();
    let downloaded = docker
        .pull_image(image, on_progress)
        .await
        .map_err(|error| error.to_string())?;
    let exists = docker
        .image_exists(image)
        .await
        .map_err(|error| error.to_string())?;
    if !exists {
        return Err("Wolf reported pull success, but the image is still missing.".to_string());
    }
    Ok(downloaded)
}

/// What the player is told about a finished pull. `None` means stay quiet: a startup check that
/// found nothing new (or could not check) is not worth interrupting anyone for.
pub fn pull_message(kind: PullKind, title: &str, outcome: PullOutcome) -> Option<String> {
    match (kind, outcome) {
        (PullKind::Download, PullOutcome::Downloaded | PullOutcome::UpToDate) => {
            Some(format!("{title} downloaded."))
        }
        (PullKind::Download, PullOutcome::Failed) => {
            Some(format!("{title} download failed. Try again."))
        }
        (PullKind::Update, PullOutcome::Downloaded) => Some(format!("{title} updated.")),
        (PullKind::Update, PullOutcome::UpToDate) => Some(format!("{title} is up to date.")),
        (PullKind::Update, PullOutcome::Failed) => {
            Some(format!("{title} update failed. Try again."))
        }
        (PullKind::StartupUpdate, PullOutcome::Downloaded) => Some(format!(
            "A new {title} was downloaded. Restart to apply the update."
        )),
        (PullKind::StartupUpdate, PullOutcome::UpToDate | PullOutcome::Failed) => None,
    }
}

fn mark_pulled_everywhere(s: &mut State, image: &str) {
    for data in s
        .domain
        .profile_apps
        .values_mut()
        .filter_map(Loadable::ready_mut)
    {
        if let Some(exists) = data.images.get_mut(image) {
            *exists = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn successful_pulls_mark_images_present() {
        let mut images = HashMap::from([
            ("downloaded".to_string(), false),
            ("up-to-date".to_string(), false),
            ("failed".to_string(), false),
            ("pulling".to_string(), false),
            ("untouched".to_string(), false),
        ]);
        let mut pulls = ImagePullsState::default();
        pulls.finish("downloaded", PullOutcome::Downloaded);
        pulls.finish("up-to-date", PullOutcome::UpToDate);
        pulls.finish("failed", PullOutcome::Failed);
        pulls.finish("not-listed", PullOutcome::Downloaded);
        pulls.start("pulling", PullKind::Download);

        pulls.mark_pulled(&mut images);

        assert!(images["downloaded"]);
        assert!(images["up-to-date"]);
        assert!(!images["failed"]);
        assert!(!images["pulling"]);
        assert!(!images["untouched"]);
        assert!(!images.contains_key("not-listed"));
    }

    #[test]
    fn pulls_state_reports_progress_and_outcomes() {
        let mut pulls = ImagePullsState::default();
        assert!(pulls.start("image", PullKind::Download));
        assert!(!pulls.start("image", PullKind::Update), "already pulling");
        assert!(pulls.set_progress("image", 42));
        assert!(!pulls.set_progress("image", 42), "same percent: no change");
        assert!(!pulls.set_progress("other", 10), "not pulling: ignored");

        assert!(pulls.is_active());
        assert!(pulls.is_pulling("image"));
        assert_eq!(pulls.kind("image"), Some(PullKind::Download));
        assert_eq!(pulls.progress("image"), 42);
        assert_eq!(pulls.progress("other"), 0);
        assert_eq!(pulls.outcome("image"), None);

        pulls.finish("image", PullOutcome::Failed);
        assert!(!pulls.is_active());
        assert!(!pulls.is_pulling("image"));
        assert_eq!(pulls.progress("image"), 0);
        assert_eq!(pulls.outcome("image"), Some(PullOutcome::Failed));

        assert!(
            pulls.start("image", PullKind::Download),
            "a failed image can be pulled again"
        );
        assert_eq!(pulls.outcome("image"), None);
    }

    #[test]
    fn progress_labels_match_the_dioxus_app() {
        assert_eq!(PullKind::Download.progress_label(), "Downloading");
        assert_eq!(PullKind::Update.progress_label(), "Updating");
        assert_eq!(PullKind::StartupUpdate.progress_label(), "Updating");
    }

    #[test]
    fn result_messages_match_the_dioxus_app() {
        let download = PullKind::Download;
        let update = PullKind::Update;
        let startup = PullKind::StartupUpdate;
        let title = "Wolf UI image";

        assert_eq!(
            pull_message(download, title, PullOutcome::Downloaded).as_deref(),
            Some("Wolf UI image downloaded.")
        );
        assert_eq!(
            pull_message(download, title, PullOutcome::Failed).as_deref(),
            Some("Wolf UI image download failed. Try again.")
        );
        assert_eq!(
            pull_message(update, title, PullOutcome::UpToDate).as_deref(),
            Some("Wolf UI image is up to date.")
        );
        assert_eq!(
            pull_message(startup, title, PullOutcome::Downloaded).as_deref(),
            Some("A new Wolf UI image was downloaded. Restart to apply the update.")
        );
        assert_eq!(pull_message(startup, title, PullOutcome::UpToDate), None);
        assert_eq!(pull_message(startup, title, PullOutcome::Failed), None);
    }
}
