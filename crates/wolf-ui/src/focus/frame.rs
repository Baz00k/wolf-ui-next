//! A Rune element read as the focus rules take it: the current screen's controls, with the shell's
//! structure (header layer, content wrappers, scroll viewports) resolved from element paths.

use std::collections::HashMap;

use rune::ElementInfo;
use wolf_ui_core::focus::{Area, Control, Viewport};

use crate::state::Screen;

pub(super) struct Frame<'e> {
    elements: &'e [ElementInfo],
    /// Element index by path, for ancestor walks.
    by_path: HashMap<&'e str, usize>,
    /// The path of the shown screen's content wrapper.
    own: Option<&'e str>,
    /// The paths of every screen's content wrapper in the read.
    content: Vec<&'e str>,
    /// The path of the shell's header layer.
    header: Option<&'e str>,
}

impl<'e> Frame<'e> {
    /// `elements` as a frame of `screen`, or `None` when the read was taken before `screen` showed
    /// and so belongs to the screen that was left.
    pub(super) fn of(screen: &Screen, elements: &'e [ElementInfo]) -> Option<Self> {
        let own_key = crate::shell::content_key(screen);
        let own = elements
            .iter()
            .find(|e| e.key.as_deref() == Some(own_key.as_str()))
            .map(|e| e.path.as_str());
        let content: Vec<&str> = elements
            .iter()
            .filter(|e| {
                e.key
                    .as_deref()
                    .is_some_and(|key| key.starts_with(crate::shell::CONTENT_PREFIX))
            })
            .map(|e| e.path.as_str())
            .collect();
        // A view rendered without the shell (unit tests, scenes drawing a body directly) has no
        // wrapper for any screen, and is accepted.
        if own.is_none() && !content.is_empty() {
            return None;
        }
        let header = elements
            .iter()
            .find(|e| e.key.as_deref() == Some(crate::shell::HEADER_KEY))
            .map(|e| e.path.as_str());
        let by_path = elements
            .iter()
            .enumerate()
            .map(|(index, e)| (e.path.as_str(), index))
            .collect();
        Some(Self {
            elements,
            by_path,
            own,
            content,
            header,
        })
    }

    /// The key Rune draws focused.
    pub(super) fn shown(&self) -> Option<&'e str> {
        self.elements
            .iter()
            .find(|e| e.focused)
            .and_then(|e| e.key.as_deref())
    }

    /// The keyed focusable controls, in tree order. Rune lists a disabled control as not
    /// focusable and keeps listing an element while it exits, though it is gone for focus.
    pub(super) fn controls(&self) -> impl Iterator<Item = Control<'e>> + '_ {
        self.elements.iter().filter_map(move |e| {
            if !e.focusable || e.exiting {
                return None;
            }
            let key = e.key.as_deref()?;
            // The frame that swaps screens still lists the outgoing content wrapper while its
            // tree unmounts, and its controls belong to the screen the user left. Only controls
            // inside this screen's wrapper, plus the shared chrome outside every wrapper, are on
            // show.
            if let Some(own) = self.own
                && self
                    .content
                    .iter()
                    .any(|content| *content != own && within(&e.path, content))
            {
                return None;
            }
            let area = if self.header.is_some_and(|header| within(&e.path, header)) {
                Area::Header
            } else {
                Area::Body
            };
            Some(Control {
                key,
                rect: e.rect,
                area,
                inert: e.inert,
                confirm: e.description.as_deref(),
                scrolled: e.scrolled,
                viewport: self.viewport(&e.path),
            })
        })
    }

    /// The nearest scroll viewport around the element at `path`. An unkeyed viewport is named by
    /// its path.
    fn viewport(&self, mut path: &str) -> Option<Viewport<'e>> {
        let viewport = loop {
            path = path.rsplit_once('/')?.0;
            let e = &self.elements[*self.by_path.get(path)?];
            if e.scroll_axes[0] || e.scroll_axes[1] {
                break e;
            }
        };
        Some(Viewport {
            key: viewport.key.as_deref().unwrap_or(&viewport.path),
            rect: viewport.rect,
            scrolled: viewport.scrolled,
            axes: viewport.scroll_axes,
        })
    }
}

/// Whether `path` is `root` or one of its descendants (element paths are `/`-joined).
fn within(path: &str, root: &str) -> bool {
    path == root
        || (path.len() > root.len()
            && path.starts_with(root)
            && path.as_bytes()[root.len()] == b'/')
}

#[cfg(test)]
mod tests {
    use rune::ElementInfo;
    use wolf_ui_core::focus::Area;

    use super::Frame;
    use crate::shell::HEADER_KEY;
    use crate::state::Screen;

    fn element(key: &str, path: &str, focusable: bool) -> ElementInfo {
        ElementInfo {
            key: Some(key.to_owned()),
            path: path.to_owned(),
            focusable,
            rect: [0.0, 0.0, 100.0, 50.0],
            ..ElementInfo::default()
        }
    }

    /// The frame that swaps Settings for Profiles: the outgoing wrapper is still listed while it
    /// unmounts.
    fn swapping_to_profiles() -> Vec<ElementInfo> {
        vec![
            element("shell/content/settings", "root/0", false),
            element("settings/row", "root/0/0", true),
            element("shell/content/profiles", "root/1", false),
            element("profiles/card", "root/1/0", true),
            element(HEADER_KEY, "root/2", false),
            element("shell/back", "root/2/0", true),
        ]
    }

    #[test]
    fn a_read_without_the_screens_wrapper_belongs_to_the_screen_left() {
        let profiles_only = vec![
            element("shell/content/profiles", "root/0", false),
            element("profiles/card", "root/0/0", true),
        ];
        assert!(Frame::of(&Screen::Settings, &profiles_only).is_none());
        assert!(
            Frame::of(&Screen::Profiles, &profiles_only).is_some(),
            "the screen's own read is kept"
        );
        let unframed = vec![element("grid/card-0", "root/0", true)];
        assert!(
            Frame::of(&Screen::Settings, &unframed).is_some(),
            "a view drawn without the shell has no wrapper to tell screens apart"
        );
    }

    #[test]
    fn controls_inside_the_outgoing_wrapper_are_dropped() {
        let elements = swapping_to_profiles();
        let frame = Frame::of(&Screen::Profiles, &elements).expect("the read shows Profiles");
        let controls: Vec<_> = frame.controls().map(|c| (c.key, c.area)).collect();
        assert_eq!(
            controls,
            [("profiles/card", Area::Body), ("shell/back", Area::Header)],
            "the outgoing screen's row is gone, the shared header stays"
        );
    }
}
