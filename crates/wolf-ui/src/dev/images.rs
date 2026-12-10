//! The `images` scene: icons, covers, the loading placeholder and the monogram fallback drawn
//! through the real `images` widgets from fixture files, plus the cache's decode counters.

use rune::tok::type_;
use rune::{Color, El, TextStyle, col, el, row, text};

use crate::images::{AVATAR, COVER, avatar, cover, stats};
use crate::state::State;

use super::DevScreen;

/// `--scene images`: loaded icons at the sizes the cards use, a loading placeholder and the
/// monogram fallback, plus the decoded-bytes footer. Reads fixtures, never the network.
pub fn scene(s: &mut State) {
    super::show(s, DevScreen::Images);
    s.images.fixtures = true;
    // A path that stays "in flight" forever: the loading placeholder.
    s.images.mark_pending(LOADING);
    // A path that fails: the monogram fallback. (A miss in fixture mode fails on demand, but mark
    // it so the scene is explicit about what it is proving.)
    s.images.mark_failed(MISSING);
}

const ORANGE: &str = "icons/orange.png";
const GREEN: &str = "icons/green.png";
const BLUE: &str = "icons/blue.png";
const PURPLE: &str = "icons/purple.png";
const BALL: &str =
    "https://raw.githubusercontent.com/games-on-whales/wolf/stable/docs/images/test_ball_icon.png";
const LOADING: &str = "icons/still-loading.png";
const MISSING: &str = "icons/no-such-icon.png";

pub fn view(s: &State) -> El {
    let bg = Color {
        r: 0.055,
        g: 0.058,
        b: 0.066,
        a: 1.0,
    };
    let fg = Color::WHITE;
    let dim = Color::WHITE.alpha(0.55);
    let rule = Color::WHITE.alpha(0.08);

    let heading = |title: &'static str, sub: String| {
        col()
            .gap(2.0)
            .child(text(title).font(TextStyle::new(20.0, 600.0)).color(fg))
            .child(text(sub).font(type_::LABEL).color(dim))
    };
    let caption = |label: &'static str| text(label).font(type_::LABEL).color(dim);
    let tile = |key: &'static str, el: El, label: &'static str| {
        col().key(key).gap(8.0).child(el).child(caption(label))
    };

    let avatars = row()
        .gap(28.0)
        .child(tile(
            "avatar-orange",
            avatar(s, Some(ORANGE), AVATAR, "Orange"),
            "orange.png",
        ))
        .child(tile(
            "avatar-green",
            avatar(s, Some(GREEN), AVATAR, "Green"),
            "green.png",
        ))
        .child(tile(
            "avatar-blue",
            avatar(s, Some(BLUE), AVATAR, "Blue"),
            "blue.png",
        ))
        .child(tile(
            "avatar-purple",
            avatar(s, Some(PURPLE), AVATAR, "Purple"),
            "purple.png",
        ))
        .child(tile(
            "avatar-fallback",
            avatar(s, Some(MISSING), AVATAR, "Alice"),
            "Alice · fallback",
        ));

    let covers = row()
        .gap(24.0)
        .child(tile(
            "cover-ball",
            cover(s, Some(BALL), COVER, "Test Ball"),
            "Test Ball · 600×800 → cover",
        ))
        .child(tile(
            "cover-orange",
            cover(s, Some(ORANGE), COVER, "Wolf UI"),
            "Wolf UI · cover",
        ))
        .child(tile(
            "cover-purple",
            cover(s, Some(PURPLE), COVER, "Moonlight"),
            "Moonlight · cover",
        ));

    let states = row()
        .gap(24.0)
        .child(tile(
            "state-ready",
            avatar(s, Some(GREEN), AVATAR, "Loaded"),
            "loaded",
        ))
        .child(tile(
            "state-loading",
            avatar(s, Some(LOADING), AVATAR, "Loading"),
            "loading placeholder",
        ))
        .child(tile(
            "state-fallback",
            avatar(s, Some(MISSING), AVATAR, "No icon"),
            "fallback monogram",
        ));

    let stats = stats(s);
    let footer = format!(
        "{} entries · {} ready · {} failed · {} decodes · {} fetches · {:.1} KiB decoded",
        stats.entries,
        stats.ready,
        stats.failed,
        stats.loads,
        stats.fetches,
        stats.decoded_bytes as f32 / 1024.0
    );

    col()
        .w_full()
        .h_full()
        .px(48.0)
        .py(28.0)
        .gap(18.0)
        .fill(bg)
        .child(
            col()
                .gap(4.0)
                .child(text("Icons & covers").font(TextStyle::new(30.0, 700.0)).color(fg))
                .child(
                    text("Profiles, apps and lobbies · Wolf API get-icon → ImageCache decode off-thread · fixtures in headless runs")
                        .font(type_::BODY)
                        .color(dim),
                ),
        )
        .child(el().h(1.0).w_full().fill(rule))
        .child(heading("Profile avatars", format!("{AVATAR:.0} pt circle · PersonaCard h-44 w-44 rounded-full")))
        .child(avatars)
        .child(heading("App covers", format!("{:.0}×{:.0} pt · AppCard aspect-[3/4] rounded-lg", COVER.0, COVER.1)))
        .child(covers)
        .child(heading("States", "while the fetch/decode runs, and when it fails".to_owned()))
        .child(states)
        .child(el().grow(1.0))
        .child(el().h(1.0).w_full().fill(rule))
        .child(
            row()
                .w_full()
                .gap(24.0)
                .child(text(footer).font(type_::MONO_CAPTION).color(dim))
                .child(el().grow(1.0))
                .child(text("fixtures/images/ · headless snapshots at 2×").font(type_::MONO_CAPTION).color(dim.alpha(0.7))),
        )
}
