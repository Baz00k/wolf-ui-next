//! The launcher's icons: one variant per mark the app draws, in Heroicons' own path data.
//!
//! The Dioxus app got its icons from `dioxus-free-icons` (`hi_solid_icons`). Each [`Icon`] below
//! carries the exact `d` strings of the same Heroicons icon, so the Rune port draws the same
//! shapes instead of hand-built bars and boxes. Solid icons are the 20×20 `fill_rule="evenodd"`
//! paths; outline icons (unused today, supported for parity) are 24×24 strokes.
//!
//! Draw icons with [`icon`]: it renders inside the box it is given, never past it, so a glyph
//! cannot be clipped by its own element. That is what the old hand-drawn Back arrow got wrong:
//! two round-capped bars met at slightly different points, leaving a blunt, half-clipped tip.

use rune::{Color, El, FillRule, LineCap, Shape, el};

/// A mark the launcher draws. Variant order is the order the `icons` proof scene shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    /// Heroicons solid `HiArrowLeft` — the header Back button.
    ArrowLeft,
    /// Heroicons solid `HiCog` — the profiles header's settings entry.
    Cog,
    /// Heroicons solid `HiLogout` — the End session header button.
    Logout,
    /// Heroicons solid `HiX` — the dialog Cancel glyph.
    X,
    /// Heroicons solid `HiCheck` — the PIN dialog's submit glyph.
    Check,
    /// Heroicons solid `HiBackspace` — the numpad's Delete button.
    Backspace,
    /// Heroicons solid `HiTrash` — the numpad's Clear button.
    Trash,
    /// Heroicons solid `HiPlay` — app and lobby Start / Join actions.
    Play,
    /// Heroicons solid `HiStop` — app and lobby Stop actions.
    Stop,
    /// Heroicons solid `HiRefresh` — the Check update action.
    Refresh,
    /// Heroicons solid `HiDownload` — the Download action.
    Download,
    /// Heroicons solid `HiUser` — a profile without an avatar image.
    User,
    /// Heroicons solid `HiUserGroup` — a lobby avatar and the Start Co-op action.
    UserGroup,
    /// Heroicons solid `HiLockClosed` — PIN badges and the Add PIN action.
    LockClosed,
    /// Heroicons solid `HiCube` — the apps screen's coverless card fallback.
    Cube,
    /// Heroicons solid `HiChevronRight` — a settings row that opens a picker.
    ChevronRight,
}

impl Icon {
    /// Every variant, for exhaustive tests and the `icons` proof scene.
    #[cfg(any(test, feature = "dev-scenes"))]
    pub const ALL: &[Icon] = &[
        Icon::ArrowLeft,
        Icon::Cog,
        Icon::Logout,
        Icon::X,
        Icon::Check,
        Icon::Backspace,
        Icon::Trash,
        Icon::Play,
        Icon::Stop,
        Icon::Refresh,
        Icon::Download,
        Icon::User,
        Icon::UserGroup,
        Icon::LockClosed,
        Icon::Cube,
        Icon::ChevronRight,
    ];

    /// The Heroicons data this variant draws.
    fn spec(self) -> Spec {
        match self {
            Icon::ArrowLeft => Spec::solid(ARROW_LEFT),
            Icon::Cog => Spec::solid(COG),
            Icon::Logout => Spec::solid(LOGOUT),
            Icon::X => Spec::solid(X),
            Icon::Check => Spec::solid(CHECK),
            Icon::Backspace => Spec::solid(BACKSPACE),
            Icon::Trash => Spec::solid(TRASH),
            Icon::Play => Spec::solid(PLAY),
            Icon::Stop => Spec::solid(STOP),
            Icon::Refresh => Spec::solid(REFRESH),
            Icon::Download => Spec::solid(DOWNLOAD),
            Icon::User => Spec::solid(USER),
            Icon::UserGroup => Spec::solid(USER_GROUP),
            Icon::LockClosed => Spec::solid(LOCK_CLOSED),
            Icon::Cube => Spec::solid(CUBE),
            Icon::ChevronRight => Spec::solid(CHEVRON_RIGHT),
        }
    }
}

/// The geometry of one Heroicons icon: its view box, path data, and whether it is stroked.
#[derive(Clone, Copy)]
struct Spec {
    /// The width and height of the SVG view box (20 for solid Heroicons, 24 for outline).
    view: f32,
    /// One SVG `d` per `<path>` in the Dioxus icon.
    paths: &'static [&'static str],
    /// Stroke width in view-box units for an outline icon; `None` for a filled solid icon.
    stroke: Option<f32>,
}

impl Spec {
    /// A Heroicons solid icon: 20×20, filled with an even-odd rule.
    const fn solid(paths: &'static [&'static str]) -> Spec {
        Spec {
            view: 20.0,
            paths,
            stroke: None,
        }
    }

    /// A Heroicons outline icon: 24×24, stroked at `width` view-box units.
    ///
    /// Rune has no line-join knob; [`LineCap::Round`] also rounds every joint of a polyline,
    /// which is the round cap and join the outline set asks for.
    #[allow(dead_code)] // No outline icon is used yet; keep the renderer honest for the next one.
    const fn outline(paths: &'static [&'static str], width: f32) -> Spec {
        Spec {
            view: 24.0,
            paths,
            stroke: Some(width),
        }
    }
}

/// An icon drawn at `size` points square in `color`.
///
/// Solid icons paint their 20×20 fill on the icon's view box; outline icons stroke their 24×24
/// path. [`Shape`]'s view box stretches coordinates but not stroke widths, so an outline's width
/// is scaled from view-box units to points here.
pub fn icon(icon: Icon, size: f32, color: Color) -> El {
    let spec = icon.spec();
    el().key("glyph")
        .size(size, size)
        .a11y_hidden()
        .shape(paint(spec, size, color))
}

/// The [`Shape`] for one icon rendered at `size` points.
fn paint(spec: Spec, size: f32, color: Color) -> Shape {
    let mut shape = Shape::new().view_box(spec.view, spec.view);
    if let Some(width) = spec.stroke {
        let width = width * size / spec.view;
        for d in spec.paths {
            shape = shape.stroke_svg(d, width, LineCap::Round, color);
        }
    } else {
        for d in spec.paths {
            shape = shape.fill_svg_with(d, FillRule::EvenOdd, color);
        }
    }
    shape
}

// Heroicons solid 20×20 paths, copied verbatim from `dioxus-free-icons` `hi_solid_icons`.
// Multi-subpath icons rely on the even-odd rule for their cut-outs (the cog hub, the play wedge,
// the X centre) exactly as the SVGs' `fill_rule="evenodd"` does.

const ARROW_LEFT: &[&str] = &[
    "M9.70711 16.7071C9.31658 17.0976 8.68342 17.0976 8.29289 16.7071L2.29289 10.7071C1.90237 10.3166 1.90237 9.68342 2.29289 9.29289L8.29289 3.29289C8.68342 2.90237 9.31658 2.90237 9.70711 3.29289C10.0976 3.68342 10.0976 4.31658 9.70711 4.70711L5.41421 9H17C17.5523 9 18 9.44772 18 10C18 10.5523 17.5523 11 17 11L5.41421 11L9.70711 15.2929C10.0976 15.6834 10.0976 16.3166 9.70711 16.7071Z",
];

const COG: &[&str] = &[
    "M11.4892 3.17094C11.1102 1.60969 8.8898 1.60969 8.51078 3.17094C8.26594 4.17949 7.11045 4.65811 6.22416 4.11809C4.85218 3.28212 3.28212 4.85218 4.11809 6.22416C4.65811 7.11045 4.17949 8.26593 3.17094 8.51078C1.60969 8.8898 1.60969 11.1102 3.17094 11.4892C4.17949 11.7341 4.65811 12.8896 4.11809 13.7758C3.28212 15.1478 4.85218 16.7179 6.22417 15.8819C7.11045 15.3419 8.26594 15.8205 8.51078 16.8291C8.8898 18.3903 11.1102 18.3903 11.4892 16.8291C11.7341 15.8205 12.8896 15.3419 13.7758 15.8819C15.1478 16.7179 16.7179 15.1478 15.8819 13.7758C15.3419 12.8896 15.8205 11.7341 16.8291 11.4892C18.3903 11.1102 18.3903 8.8898 16.8291 8.51078C15.8205 8.26593 15.3419 7.11045 15.8819 6.22416C16.7179 4.85218 15.1478 3.28212 13.7758 4.11809C12.8896 4.65811 11.7341 4.17949 11.4892 3.17094ZM10 13C11.6569 13 13 11.6569 13 10C13 8.34315 11.6569 7 10 7C8.34315 7 7 8.34315 7 10C7 11.6569 8.34315 13 10 13Z",
];

const LOGOUT: &[&str] = &[
    "M3 3C2.44772 3 2 3.44772 2 4V16C2 16.5523 2.44772 17 3 17C3.55228 17 4 16.5523 4 16V4C4 3.44772 3.55228 3 3 3ZM13.2929 12.2929C12.9024 12.6834 12.9024 13.3166 13.2929 13.7071C13.6834 14.0976 14.3166 14.0976 14.7071 13.7071L17.7071 10.7071C17.8946 10.5196 18 10.2652 18 10C18 9.73478 17.8946 9.48043 17.7071 9.29289L14.7071 6.29289C14.3166 5.90237 13.6834 5.90237 13.2929 6.29289C12.9024 6.68342 12.9024 7.31658 13.2929 7.70711L14.5858 9L7 9C6.44771 9 6 9.44772 6 10C6 10.5523 6.44772 11 7 11H14.5858L13.2929 12.2929Z",
];

const X: &[&str] = &[
    "M4.29289 4.29289C4.68342 3.90237 5.31658 3.90237 5.70711 4.29289L10 8.58579L14.2929 4.29289C14.6834 3.90237 15.3166 3.90237 15.7071 4.29289C16.0976 4.68342 16.0976 5.31658 15.7071 5.70711L11.4142 10L15.7071 14.2929C16.0976 14.6834 16.0976 15.3166 15.7071 15.7071C15.3166 16.0976 14.6834 16.0976 14.2929 15.7071L10 11.4142L5.70711 15.7071C5.31658 16.0976 4.68342 16.0976 4.29289 15.7071C3.90237 15.3166 3.90237 14.6834 4.29289 14.2929L8.58579 10L4.29289 5.70711C3.90237 5.31658 3.90237 4.68342 4.29289 4.29289Z",
];

const CHEVRON_RIGHT: &[&str] = &[
    "M7.29289 14.7071C6.90237 14.3166 6.90237 13.6834 7.29289 13.2929L10.5858 10L7.29289 6.70711C6.90237 6.31658 6.90237 5.68342 7.29289 5.29289C7.68342 4.90237 8.31658 4.90237 8.70711 5.29289L12.7071 9.29289C13.0976 9.68342 13.0976 10.3166 12.7071 10.7071L8.70711 14.7071C8.31658 15.0976 7.68342 15.0976 7.29289 14.7071Z",
];

const CHECK: &[&str] = &[
    "M16.7071 5.29289C17.0976 5.68342 17.0976 6.31658 16.7071 6.70711L8.70711 14.7071C8.31658 15.0976 7.68342 15.0976 7.29289 14.7071L3.29289 10.7071C2.90237 10.3166 2.90237 9.68342 3.29289 9.29289C3.68342 8.90237 4.31658 8.90237 4.70711 9.29289L8 12.5858L15.2929 5.29289C15.6834 4.90237 16.3166 4.90237 16.7071 5.29289Z",
];

const BACKSPACE: &[&str] = &[
    "M6.70711 4.87868C7.26972 4.31607 8.03278 4 8.82843 4H15C16.6569 4 18 5.34315 18 7V13C18 14.6569 16.6569 16 15 16H8.82843C8.03278 16 7.26972 15.6839 6.70711 15.1213L2.29289 10.7071C2.10536 10.5196 2 10.2652 2 10C2 9.73478 2.10536 9.48043 2.29289 9.29289L6.70711 4.87868ZM10.7071 7.29289C10.3166 6.90237 9.68342 6.90237 9.29289 7.29289C8.90237 7.68342 8.90237 8.31658 9.29289 8.70711L10.5858 10L9.29289 11.2929C8.90237 11.6834 8.90237 12.3166 9.29289 12.7071C9.68342 13.0976 10.3166 13.0976 10.7071 12.7071L12 11.4142L13.2929 12.7071C13.6834 13.0976 14.3166 13.0976 14.7071 12.7071C15.0976 12.3166 15.0976 11.6834 14.7071 11.2929L13.4142 10L14.7071 8.70711C15.0976 8.31658 15.0976 7.68342 14.7071 7.29289C14.3166 6.90237 13.6834 6.90237 13.2929 7.29289L12 8.58579L10.7071 7.29289Z",
];

const TRASH: &[&str] = &[
    "M9 2C8.62123 2 8.27497 2.214 8.10557 2.55279L7.38197 4H4C3.44772 4 3 4.44772 3 5C3 5.55228 3.44772 6 4 6L4 16C4 17.1046 4.89543 18 6 18H14C15.1046 18 16 17.1046 16 16V6C16.5523 6 17 5.55228 17 5C17 4.44772 16.5523 4 16 4H12.618L11.8944 2.55279C11.725 2.214 11.3788 2 11 2H9ZM7 8C7 7.44772 7.44772 7 8 7C8.55228 7 9 7.44772 9 8V14C9 14.5523 8.55228 15 8 15C7.44772 15 7 14.5523 7 14V8ZM12 7C11.4477 7 11 7.44772 11 8V14C11 14.5523 11.4477 15 12 15C12.5523 15 13 14.5523 13 14V8C13 7.44772 12.5523 7 12 7Z",
];

const PLAY: &[&str] = &[
    "M10 18C14.4183 18 18 14.4183 18 10C18 5.58172 14.4183 2 10 2C5.58172 2 2 5.58172 2 10C2 14.4183 5.58172 18 10 18ZM9.5547 7.16795C9.24784 6.96338 8.8533 6.94431 8.52814 7.11833C8.20298 7.29235 8 7.63121 8 8V12C8 12.3688 8.20298 12.7077 8.52814 12.8817C8.8533 13.0557 9.24784 13.0366 9.5547 12.8321L12.5547 10.8321C12.8329 10.6466 13 10.3344 13 10C13 9.66565 12.8329 9.35342 12.5547 9.16795L9.5547 7.16795Z",
];

const STOP: &[&str] = &[
    "M10 18C14.4183 18 18 14.4183 18 10C18 5.58172 14.4183 2 10 2C5.58172 2 2 5.58172 2 10C2 14.4183 5.58172 18 10 18ZM8 7C7.44772 7 7 7.44772 7 8V12C7 12.5523 7.44772 13 8 13H12C12.5523 13 13 12.5523 13 12V8C13 7.44772 12.5523 7 12 7H8Z",
];

const REFRESH: &[&str] = &[
    "M4 2C4.55228 2 5 2.44772 5 3V5.10125C6.27009 3.80489 8.04052 3 10 3C13.0494 3 15.641 4.94932 16.6014 7.66675C16.7855 8.18747 16.5126 8.75879 15.9918 8.94284C15.4711 9.12689 14.8998 8.85396 14.7157 8.33325C14.0289 6.38991 12.1755 5 10 5C8.36507 5 6.91204 5.78502 5.99935 7H9C9.55228 7 10 7.44772 10 8C10 8.55228 9.55228 9 9 9H4C3.44772 9 3 8.55228 3 8V3C3 2.44772 3.44772 2 4 2ZM4.00817 11.0572C4.52888 10.8731 5.1002 11.146 5.28425 11.6668C5.97112 13.6101 7.82453 15 10 15C11.6349 15 13.088 14.215 14.0006 13L11 13C10.4477 13 10 12.5523 10 12C10 11.4477 10.4477 11 11 11H16C16.2652 11 16.5196 11.1054 16.7071 11.2929C16.8946 11.4804 17 11.7348 17 12V17C17 17.5523 16.5523 18 16 18C15.4477 18 15 17.5523 15 17V14.8987C13.7299 16.1951 11.9595 17 10 17C6.95059 17 4.35905 15.0507 3.39857 12.3332C3.21452 11.8125 3.48745 11.2412 4.00817 11.0572Z",
];

const DOWNLOAD: &[&str] = &[
    "M3 17C3 16.4477 3.44772 16 4 16H16C16.5523 16 17 16.4477 17 17C17 17.5523 16.5523 18 16 18H4C3.44772 18 3 17.5523 3 17ZM6.29289 9.29289C6.68342 8.90237 7.31658 8.90237 7.70711 9.29289L9 10.5858L9 3C9 2.44772 9.44771 2 10 2C10.5523 2 11 2.44771 11 3L11 10.5858L12.2929 9.29289C12.6834 8.90237 13.3166 8.90237 13.7071 9.29289C14.0976 9.68342 14.0976 10.3166 13.7071 10.7071L10.7071 13.7071C10.5196 13.8946 10.2652 14 10 14C9.73478 14 9.48043 13.8946 9.29289 13.7071L6.29289 10.7071C5.90237 10.3166 5.90237 9.68342 6.29289 9.29289Z",
];

const USER: &[&str] = &[
    "M10 9C11.6569 9 13 7.65685 13 6C13 4.34315 11.6569 3 10 3C8.34315 3 7 4.34315 7 6C7 7.65685 8.34315 9 10 9ZM3 18C3 14.134 6.13401 11 10 11C13.866 11 17 14.134 17 18H3Z",
];

const USER_GROUP: &[&str] = &[
    "M13 6C13 7.65685 11.6569 9 10 9C8.34315 9 7 7.65685 7 6C7 4.34315 8.34315 3 10 3C11.6569 3 13 4.34315 13 6Z",
    "M18 8C18 9.10457 17.1046 10 16 10C14.8954 10 14 9.10457 14 8C14 6.89543 14.8954 6 16 6C17.1046 6 18 6.89543 18 8Z",
    "M14 15C14 12.7909 12.2091 11 10 11C7.79086 11 6 12.7909 6 15V18H14V15Z",
    "M6 8C6 9.10457 5.10457 10 4 10C2.89543 10 2 9.10457 2 8C2 6.89543 2.89543 6 4 6C5.10457 6 6 6.89543 6 8Z",
    "M16 18V15C16 13.9459 15.7282 12.9552 15.2507 12.0943C15.4902 12.0327 15.7413 12 16 12C17.6569 12 19 13.3431 19 15V18H16Z",
    "M4.74926 12.0943C4.27185 12.9552 4 13.9459 4 15V18H1V15C1 13.3431 2.34315 12 4 12C4.25871 12 4.50977 12.0327 4.74926 12.0943Z",
];

const LOCK_CLOSED: &[&str] = &[
    "M5 9V7C5 4.23858 7.23858 2 10 2C12.7614 2 15 4.23858 15 7V9C16.1046 9 17 9.89543 17 11V16C17 17.1046 16.1046 18 15 18H5C3.89543 18 3 17.1046 3 16V11C3 9.89543 3.89543 9 5 9ZM13 7V9H7V7C7 5.34315 8.34315 4 10 4C11.6569 4 13 5.34315 13 7Z",
];

const CUBE: &[&str] = &[
    "M11 17C11 17.3466 11.1795 17.6684 11.4743 17.8507C11.7691 18.0329 12.1372 18.0494 12.4472 17.8944L16.4472 15.8944C16.786 15.725 17 15.3788 17 15V9.23607C17 8.88949 16.8205 8.56762 16.5257 8.38542C16.2309 8.20321 15.8628 8.18665 15.5528 8.34164L11.5528 10.3416C11.214 10.511 11 10.8573 11 11.2361V17Z",
    "M15.2111 6.27639C15.5499 6.107 15.7639 5.76074 15.7639 5.38197C15.7639 5.00319 15.5499 4.65693 15.2111 4.48754L10.4472 2.10557C10.1657 1.96481 9.83431 1.96481 9.55279 2.10557L4.78885 4.48754C4.45007 4.65693 4.23607 5.00319 4.23607 5.38197C4.23607 5.76074 4.45007 6.107 4.78885 6.27639L9.55279 8.65836C9.83431 8.79912 10.1657 8.79912 10.4472 8.65836L15.2111 6.27639Z",
    "M4.44721 8.34164C4.13723 8.18665 3.76909 8.20321 3.47427 8.38542C3.17945 8.56762 3 8.88949 3 9.23607V15C3 15.3788 3.214 15.725 3.55279 15.8944L7.55279 17.8944C7.86277 18.0494 8.23091 18.0329 8.52573 17.8507C8.82055 17.6684 9 17.3466 9 17V11.2361C9 10.8573 8.786 10.511 8.44721 10.3416L4.44721 8.34164Z",
];

#[cfg(test)]
mod tests {
    use rune::shape::Op;

    use super::*;

    /// The painted bounds of `spec` at `size`, in points relative to the icon's top-left corner.
    ///
    /// It reads the same [`Shape::ops`] the renderer paints: fill contours are already flattened
    /// by the SVG parser, and a stroke's width is expanded by half on each side. This is the
    /// geometry that would be clipped by the icon's box, so a test on it is exact for any size.
    fn painted_bounds(spec: Spec, size: f32) -> Option<([f32; 2], [f32; 2])> {
        let scale = size / spec.view;
        let mut min = [f32::INFINITY; 2];
        let mut max = [f32::NEG_INFINITY; 2];
        let mut include = |p: [f32; 2], grow: f32| {
            for axis in 0..2 {
                min[axis] = min[axis].min(p[axis] * scale - grow);
                max[axis] = max[axis].max(p[axis] * scale + grow);
            }
        };
        for op in &paint(spec, size, Color::WHITE).ops {
            match op {
                Op::FillCompound { contours, .. } => {
                    for p in contours.iter().flatten() {
                        include(*p, 0.0);
                    }
                }
                Op::Stroke { points, width, .. } => {
                    for p in points {
                        include(*p, width * 0.5);
                    }
                }
                _ => {}
            }
        }
        min[0].is_finite().then_some((min, max))
    }

    /// Heroicons keep every mark inside its own view box. Drawing them at their view box, scaled
    /// to the requested size, must therefore never paint past the icon element: the old
    /// hand-drawn Back arrow is the regression this guards against, and a new icon whose path
    /// leaves the box fails here instead of showing up clipped on a TV.
    #[test]
    fn every_icon_paints_inside_its_box() {
        for &icon in Icon::ALL {
            assert!(!icon.spec().paths.is_empty(), "{icon:?} has no paths");
            for size in [14.0, 20.0, 28.0, 32.0, 64.0, 96.0] {
                let (min, max) = painted_bounds(icon.spec(), size)
                    .unwrap_or_else(|| panic!("{icon:?} paints nothing at {size} pt"));
                assert!(
                    min[0] >= 0.0 && min[1] >= 0.0 && max[0] <= size && max[1] <= size,
                    "{icon:?} at {size} pt paints outside its box: {min:?}..{max:?}"
                );
            }
        }
    }

    /// The outline half of the system: a 24×24 stroke is scaled into the icon's points (view-box
    /// units are not points once the element is a different size), and its caps stay inside too.
    #[test]
    fn outline_strokes_scale_to_the_element() {
        let spec = Spec::outline(&["M4 12H20"], 2.0);
        assert_eq!(spec.view, 24.0);
        let shape = paint(spec, 48.0, Color::WHITE);
        let Op::Stroke { width, .. } = &shape.ops[0] else {
            panic!("an outline path paints a stroke");
        };
        assert!(
            (width - 4.0).abs() < f32::EPSILON,
            "2 view-box units at 48 pt is 4 pt, got {width}"
        );
        let (min, max) = painted_bounds(spec, 48.0).expect("the sample paints");
        assert!(
            min[0] >= 0.0 && min[1] >= 0.0 && max[0] <= 48.0 && max[1] <= 48.0,
            "an outline's half-widths stay inside its box: {min:?}..{max:?}"
        );
    }
}
