//! Grouped list rows for settings-style pages: a section (a heading and a card of rows), and
//! rows that are one focus target each, with a title, a wrapping description and a trailing
//! value, switch, status or action label.
//!
//! A row is the whole hit and focus target, built on [`super::interactive::interactive`], so
//! A / Enter / Space / click / tap do one thing and the shared ring is the focus look. A busy row
//! stays focusable (a press is ignored) so focus never drops out from under the player while a
//! save or an update runs. Sizes are design points: the global UI scale ([`crate::theme::ui_scale`])
//! keeps them the same share of the screen at 1080p, 1440p and 4K; [`crate::theme::bp`] only
//! tightens them for canvases narrower than `sm:`.

use std::borrow::Cow;

use rune::{Color, El, TextStr, TextStyle, Tx, col, el, row, text};

use super::dialog::PointerHost;
use super::interactive::{Confirm, Control, Look, Ring, interactive};
use crate::theme::{border, bp, palette, radius, space};

/// Widest a list column grows at this window width (`None`: the full width).
pub fn column_max_width(width: f32) -> Option<f32> {
    bp::sm(width).then_some(1040.0)
}

struct Metrics {
    min_h: f32,
    pad_x: f32,
    pad_y: f32,
    title: TextStyle,
    description: TextStyle,
    value: TextStyle,
    heading: TextStyle,
    note: TextStyle,
}

fn metrics(width: f32) -> Metrics {
    let title = 20.0;
    let body = bp::at(width, 15.0, 16.0, 16.0, 16.0);
    let value = 18.0;
    let heading = 14.0;
    Metrics {
        min_h: bp::at(width, 80.0, 88.0, 88.0, 88.0),
        pad_x: bp::at(width, 16.0, 24.0, 24.0, 24.0),
        pad_y: bp::at(width, 14.0, 16.0, 16.0, 16.0),
        title: TextStyle::new(title, 600.0).lh(title * 1.25),
        description: TextStyle::new(body, 400.0).lh(body * 1.45),
        value: TextStyle::new(value, 500.0).lh(value * 1.25),
        heading: TextStyle::new(heading, 600.0)
            .lh(heading * 1.45)
            .tracking(heading * 0.05),
        note: TextStyle::new(body, 400.0).lh(body * 1.5),
    }
}

/// Colour of a trailing value or a note.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tone {
    #[default]
    Muted,
    Normal,
    Success,
    Error,
}

impl Tone {
    fn color(self) -> Color {
        let c = palette();
        match self {
            Self::Muted => c.muted_foreground,
            Self::Normal => c.foreground,
            Self::Success => c.success_text,
            Self::Error => c.destructive_foreground,
        }
    }
}

/// What sits at the right end of a row.
#[derive(Debug, Clone, PartialEq)]
pub enum Trailing {
    /// The current choice and a chevron: pressing opens a picker.
    Choice(Cow<'static, str>),
    /// A switch plus "On"/"Off", so colour never carries the state alone.
    Toggle(bool),
    /// A status word in a tone (an action row's state).
    Status(Cow<'static, str>, Tone),
    /// What pressing the row does, drawn like a secondary button ("Check for updates") so an
    /// action row reads as pressable. Only the row takes focus; this is its label.
    Action(Cow<'static, str>),
    /// A short word and a spinner: the row's action is running. The spinner takes the chevron's
    /// place, so a choice that starts saving doesn't move.
    Busy(Cow<'static, str>),
    /// [`Self::Busy`] with a known percentage, also drawn as a bar along the bottom of the row.
    Progress(Cow<'static, str>, u8),
}

/// Padding above and below a [`Trailing::Action`] label.
const ACTION_PAD_Y: f32 = space::S2;

/// One focusable row. Build with [`ListRow::new`], finish with [`ListRow::on_press_tx`].
pub struct ListRow {
    key: String,
    title: String,
    description: Option<Cow<'static, str>>,
    note: Option<(Cow<'static, str>, Tone)>,
    trailing: Option<Trailing>,
    action_label: String,
    confirm: Confirm,
    width: f32,
}

impl ListRow {
    /// `width` is the window width (row metrics follow its breakpoint).
    pub fn new(key: impl Into<String>, title: impl Into<String>, width: f32) -> Self {
        let title = title.into();
        Self {
            key: key.into(),
            action_label: title.clone(),
            confirm: Confirm::Name,
            title,
            description: None,
            note: None,
            trailing: None,
            width,
        }
    }

    pub fn description(mut self, description: impl Into<Cow<'static, str>>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// A line under the description in its own tone ("Applies the next time you connect").
    pub fn note(mut self, note: impl Into<Cow<'static, str>>, tone: Tone) -> Self {
        self.note = Some((note.into(), tone));
        self
    }

    pub fn trailing(mut self, trailing: Trailing) -> Self {
        self.trailing = Some(trailing);
        self
    }

    /// The accessible name. The footer shows it as the Confirm hint unless [`Self::confirm`]
    /// declares a verb of its own.
    pub fn action_label(mut self, label: impl Into<String>) -> Self {
        self.action_label = label.into();
        self
    }

    /// What the footer promises Confirm does on this row ("Turn off interface sounds" is a
    /// "Turn off"). Defaults to the accessible name.
    pub fn confirm(mut self, confirm: Confirm) -> Self {
        self.confirm = confirm;
        self
    }

    pub fn on_press_tx<S: PointerHost>(self, on_press: impl Fn(&mut S, &mut Tx) + 'static) -> El {
        let busy = matches!(
            self.trailing,
            Some(Trailing::Busy(_) | Trailing::Progress(..))
        );
        let toggle = match self.trailing {
            Some(Trailing::Toggle(on)) => Some(on),
            _ => None,
        };
        let key = self.key.clone();
        let label = self.action_label.clone();
        let confirm = self.confirm;
        let content = self.content(false);

        let mut row = interactive(
            Control::new(key, label, Look::Bare, Ring::Control).confirm(confirm),
            on_press,
        )
        .radius(radius::LG)
        .press_scale(0.985)
        .child(content)
        .w_full();
        if busy {
            row = row.aria_disabled(true);
        }
        if let Some(on) = toggle {
            row = row.role("switch").checked(on);
        }
        row
    }

    /// The same row while its value loads: real title and description (so the height is exactly
    /// the loaded row's, even when text wraps), a placeholder where the value goes, and no focus.
    pub fn loading(self) -> El {
        let key = self.key.clone();
        el().key(key)
            .w_full()
            .a11y_hidden()
            .child(self.content(true))
    }

    fn content(self, loading: bool) -> El {
        let m = metrics(self.width);
        let c = palette();

        // Title and value share the first line; description and note run the full width below,
        // so their wrapping never depends on the value's width (a loading row is exactly as
        // tall as the loaded one).
        let bar = match self.trailing {
            Some(Trailing::Progress(_, value)) => Some(value),
            _ => None,
        };
        let mut line = row()
            .key("line")
            .w_full()
            .items_center()
            .gap(space::S4)
            .child(
                text(self.title)
                    .key("title")
                    .font(m.title)
                    .color(if loading {
                        c.muted_foreground
                    } else {
                        c.foreground
                    })
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .wrap(),
            );
        if loading {
            // A label drawn as a button is taller than plain text; hold its height.
            let pad = match self.trailing {
                Some(Trailing::Action(_)) => ACTION_PAD_Y,
                _ => 0.0,
            };
            let height = m.value.line_height + pad * 2.0;
            line = line.child(
                el().h(height)
                    .center()
                    .child(crate::ui::skeleton_still(96.0, m.value.size)),
            );
        } else if let Some(trailing) = self.trailing {
            line = line.child(trailing_el(trailing, &m));
        }

        let mut text_col = col().key("text").w_full().gap(space::S1).child(line);
        if let Some(description) = self.description {
            text_col = text_col.child(
                text(row_text(description))
                    .key("description")
                    .font(m.description)
                    .color(c.muted_foreground)
                    .wrap(),
            );
        }
        if let Some((note, tone)) = self.note {
            text_col = text_col.child(
                text(row_text(note))
                    .key("note")
                    .font(m.description)
                    .color(tone.color())
                    .wrap(),
            );
        }

        let mut content = col()
            .key("content")
            .w_full()
            .min_h(m.min_h)
            .justify_center()
            .gap(space::S3)
            .px(m.pad_x)
            .py(m.pad_y)
            .child(text_col);
        if let Some(value) = bar {
            // Out of the layout, in the row's bottom padding: the title stays where it was when
            // the bar comes and goes.
            content = content.child(
                col()
                    .key("bar")
                    .absolute(0.0, 0.0)
                    .w_full()
                    .h_full()
                    .justify_end()
                    .px(m.pad_x)
                    .pb(space::S3)
                    .child(crate::ui::progress(value)),
            );
        }
        content
    }
}

/// Row text without a copy: literals stay borrowed, built strings hand over their buffer.
fn row_text(s: Cow<'static, str>) -> TextStr {
    match s {
        Cow::Borrowed(s) => TextStr::from_static(s),
        Cow::Owned(s) => TextStr::from(s),
    }
}

fn trailing_el(trailing: Trailing, m: &Metrics) -> El {
    let c = palette();
    let value_text = |value: Cow<'static, str>, color: Color| {
        text(row_text(value))
            .key("value")
            .font(m.value)
            .color(color)
            .a11y_hidden()
    };
    let group = row().key("trailing").items_center().gap(space::S3);
    match trailing {
        Trailing::Choice(value) => group
            .child(value_text(value, c.foreground))
            .child(chevron(20.0, c.muted_foreground)),
        Trailing::Toggle(on) => group
            .child(value_text(
                Cow::Borrowed(if on { "On" } else { "Off" }),
                if on { c.foreground } else { c.muted_foreground },
            ))
            .child(switch(on)),
        Trailing::Status(value, tone) => group.child(value_text(value, tone.color())),
        Trailing::Action(label) => group.child(
            el().key("action")
                .a11y_hidden()
                .px(space::S5)
                .py(ACTION_PAD_Y)
                .radius(radius::LG)
                .fill(c.secondary)
                .border(border::HAIRLINE, c.border)
                .child(value_text(label, c.secondary_foreground)),
        ),
        Trailing::Busy(value) => group
            .child(value_text(value, c.foreground))
            .child(crate::ui::spinner(20.0, c.foreground)),
        Trailing::Progress(value, percent) => group
            .child(
                row()
                    .key("progress")
                    .gap(space::S1)
                    .child(value_text(value, c.foreground))
                    .child(crate::ui::percent(percent, m.value, c.foreground)),
            )
            .child(crate::ui::spinner(20.0, c.foreground)),
    }
}

/// Heroicons `ChevronRight`: this row opens a picker.
fn chevron(size: f32, color: Color) -> El {
    el().key("chevron")
        .size(size, size)
        .a11y_hidden()
        .child(super::icon::icon(&super::icon::CHEVRON_RIGHT, size, color))
}

/// A pill switch: knob right and filled when on.
fn switch(on: bool) -> El {
    let c = palette();
    let (w, h) = (52.0, 30.0);
    let knob = h - 8.0;
    let inset = 4.0;
    let (track, knob_fill, track_border) = if on {
        (c.primary, c.primary_foreground, c.primary)
    } else {
        (c.muted, c.muted_foreground, c.border)
    };
    el().key("switch")
        .a11y_hidden()
        .size(w, h)
        .radius(radius::FULL)
        .fill(track)
        .border(border::HAIRLINE, track_border)
        .child(
            el().key("knob")
                .absolute(if on { w - knob - inset } else { inset }, inset)
                .size(knob, knob)
                .radius(radius::FULL)
                .fill(knob_fill),
        )
}

/// A row-sized message inside a section that nothing can act on ("not available here"). Not
/// focusable. Errors that can be retried are a [`ListRow`] instead, so the retry is a full-width
/// target in the column like every other row.
pub fn notice_row(
    key: impl rune::IntoMemoKey,
    message: impl rune::IntoTextStr,
    tone: Tone,
    width: f32,
) -> El {
    let m = metrics(width);
    col()
        .key(key)
        .w_full()
        .min_h(m.min_h)
        .justify_center()
        .px(m.pad_x)
        .py(m.pad_y)
        .child(
            text(message)
                .key("message")
                .font(m.note)
                .color(tone.color())
                .wrap(),
        )
}

/// A section: an uppercase heading, then the rows in a card with hairline dividers.
pub fn section(key: impl Into<String>, heading: &str, rows: Vec<El>, width: f32) -> El {
    let m = metrics(width);
    let c = palette();
    let key = key.into();

    let head = el().key("head").w_full().px(space::S1).child(
        text(heading.to_string())
            .key("heading")
            .role("heading")
            .font(m.heading)
            .color(c.muted_foreground)
            .text_case(rune::TextCase::Uppercase),
    );

    let count = rows.len();
    let mut list = col().key("rows").w_full().padding(space::S1_5);
    for (i, row) in rows.into_iter().enumerate() {
        list = list.child(row);
        if i + 1 < count {
            list = list.child(
                el().key(format!("divider-{i}"))
                    .w_full()
                    .px(m.pad_x)
                    .a11y_hidden()
                    .child(el().key("rule").w_full().h(1.0).fill(c.border_soft)),
            );
        }
    }

    col()
        .key(key.clone())
        .w_full()
        .gap(space::S3)
        .child(head)
        .child(super::card(format!("{key}/card"), list))
}
