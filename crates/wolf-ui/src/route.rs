// `Routable` wraps each dynamic segment's parse error in a variant. For
// `String` segments that error is `Infallible`, so rustc flags the generated
// constructor as an unreachable call. The derive emits its impls outside the
// enum, so the allow has to cover this whole module.
#![allow(unreachable_code)]

use dioxus::prelude::*;

use crate::views::{
    AppLayout, ProfileApps, Profiles, Settings, SettingsImageUpdates, SettingsLayout,
};

#[derive(Debug, Clone, Routable, PartialEq)]
pub enum Route {
    #[layout(AppLayout)]
    #[route("/")]
    Profiles {},

    #[route("/profiles/:profile_id/apps")]
    ProfileApps { profile_id: String },

    #[layout(SettingsLayout)]
    #[route("/settings")]
    Settings {},

    #[route("/settings/image-updates")]
    SettingsImageUpdates {},
}
