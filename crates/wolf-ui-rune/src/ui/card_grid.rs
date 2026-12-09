//! The Dioxus `CardGrid` track math the profiles and apps grids share:
//! `repeat(auto-fit | auto-fill, minmax(min(100%, 14rem), 18rem))`, `sm:minmax(18rem, 22rem)`,
//! with `gap-4 p-2`, `sm:gap-6 sm:p-4` and `md:gap-8 md:p-5`.
//!
//! Every size is a plain rem (16 pt), so the grid does not follow the couch scale. Each screen
//! builds its own rows from these numbers: profiles collapses the tracks no card occupies
//! (`auto-fit`), the apps library keeps them (`auto-fill`).

use crate::theme::{bp, space};

/// The grid's spacing and track bounds at one window width.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CardGrid {
    /// `gap-4 sm:gap-6 md:gap-8`.
    pub gap: f32,
    /// The grid's own padding, `p-2 sm:p-4 md:p-5`.
    pub pad: f32,
    /// One track's `minmax()` bounds.
    min_track: f32,
    max_track: f32,
}

impl CardGrid {
    pub fn at(window_width: f32) -> Self {
        let (gap, pad) = if bp::md(window_width) {
            (space::S8, space::S5)
        } else if bp::sm(window_width) {
            (space::S6, space::S4)
        } else {
            (space::S4, space::S2)
        };
        let (min_track, max_track) = if bp::sm(window_width) {
            (288.0, 352.0)
        } else {
            (224.0, 288.0)
        };
        Self {
            gap,
            pad,
            min_track,
            max_track,
        }
    }

    /// How many tracks the auto-repeat creates in `content` points (the grid's content box), at
    /// most `max_columns`.
    ///
    /// CSS counts auto-repeated tracks at their **maximum** size when that size is definite:
    /// `floor((content + gap) / (max + gap))`, not the minimum. `minmax(288px, 352px)` therefore
    /// fits four tracks in 1752 pt (not five), which is what WebKitGTK draws at 1920.
    pub fn capacity(&self, content: f32, max_columns: usize) -> usize {
        let content = content.max(80.0);
        (((content + self.gap) / (self.max_track + self.gap)).floor() as usize)
            .clamp(1, max_columns)
    }

    /// The width of each of `tracks` tracks sharing `content` points: the free space is shared
    /// equally up to the track maximum, and floored so fractional tracks cannot overflow the row.
    pub fn track_width(&self, content: f32, tracks: usize) -> f32 {
        let content = content.max(80.0);
        let n = tracks.max(1) as f32;
        ((content - self.gap * (n - 1.0)) / n)
            .clamp(self.min_track, self.max_track)
            .floor()
    }

    /// The width `tracks` tracks of `track` points span, gaps included.
    pub fn span(&self, track: f32, tracks: usize) -> f32 {
        track * tracks as f32 + self.gap * tracks.saturating_sub(1) as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracks_follow_the_dioxus_breakpoints() {
        // 1920: the 1752 pt content fits four 22 rem tracks; every card reaches the cap.
        let grid = CardGrid::at(1920.0);
        assert_eq!((grid.gap, grid.pad), (space::S8, space::S5));
        assert_eq!(grid.capacity(1752.0, 6), 4);
        assert_eq!(grid.track_width(1752.0, 4), 352.0);
        // Fewer cards than tracks still stop at the track maximum.
        assert_eq!(grid.track_width(1752.0, 2), 352.0);
        // `max_columns` caps a wide row.
        assert_eq!(CardGrid::at(3840.0).capacity(3600.0, 5), 5);
        // Below `sm:` the 14–18 rem ramp applies.
        let narrow = CardGrid::at(800.0);
        assert_eq!((narrow.gap, narrow.pad), (space::S4, space::S2));
        assert!(narrow.track_width(712.0, 3) <= 288.0);
        assert_eq!(narrow.capacity(40.0, 5), 1, "never fewer than one track");
    }
}
