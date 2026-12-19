//! The launcher's icons, Heroicons v2 solid 20 via `icondata_hi`.
//!
//! Each static is a [`rune::Icon`] named after the Heroicons v2 glyph it draws. Add one with a
//! `pub static` line.
//!
//! Draw icons with [`icon`]: Rune fits each one into the square element it sizes.

use rune::{Color, El, Icon as RuneIcon};

const fn solid(name: &'static str, data: &'static str) -> RuneIcon {
    RuneIcon {
        name,
        view: 20.0,
        body: data,
    }
}

/// The header Back button.
pub static ARROW_LEFT: RuneIcon =
    solid("heroicons-arrow-left", icondata_hi::HiArrowLeftSolidMd.data);

/// The profiles header's settings entry.
pub static COG_6_TOOTH: RuneIcon = solid(
    "heroicons-cog-6-tooth",
    icondata_hi::HiCog6ToothSolidMd.data,
);

/// The End session header button.
pub static ARROW_RIGHT_START_ON_RECTANGLE: RuneIcon = solid(
    "heroicons-arrow-right-start-on-rectangle",
    icondata_hi::HiArrowRightStartOnRectangleSolidMd.data,
);

/// The dialog Cancel glyph.
pub static X_MARK: RuneIcon = solid("heroicons-x-mark", icondata_hi::HiXMarkSolidMd.data);

/// The PIN dialog's submit glyph.
pub static CHECK: RuneIcon = solid("heroicons-check", icondata_hi::HiCheckSolidMd.data);

/// The numpad's Delete button.
pub static BACKSPACE: RuneIcon = solid("heroicons-backspace", icondata_hi::HiBackspaceSolidMd.data);

/// The numpad's Clear button.
pub static TRASH: RuneIcon = solid("heroicons-trash", icondata_hi::HiTrashSolidMd.data);

/// App and lobby Start / Join actions.
pub static PLAY_CIRCLE: RuneIcon = solid(
    "heroicons-play-circle",
    icondata_hi::HiPlayCircleSolidMd.data,
);

/// App and lobby Stop actions.
pub static STOP_CIRCLE: RuneIcon = solid(
    "heroicons-stop-circle",
    icondata_hi::HiStopCircleSolidMd.data,
);

/// The Check update action.
pub static ARROW_PATH: RuneIcon =
    solid("heroicons-arrow-path", icondata_hi::HiArrowPathSolidMd.data);

/// The Download action.
pub static ARROW_DOWN_TRAY: RuneIcon = solid(
    "heroicons-arrow-down-tray",
    icondata_hi::HiArrowDownTraySolidMd.data,
);

/// A profile without an avatar image.
pub static USER: RuneIcon = solid("heroicons-user", icondata_hi::HiUserSolidMd.data);

/// A lobby avatar and the Start Co-op action.
pub static USER_GROUP: RuneIcon =
    solid("heroicons-user-group", icondata_hi::HiUserGroupSolidMd.data);

/// PIN badges and the Add PIN action.
pub static LOCK_CLOSED: RuneIcon = solid(
    "heroicons-lock-closed",
    icondata_hi::HiLockClosedSolidMd.data,
);

/// The apps screen's coverless card fallback.
pub static CUBE: RuneIcon = solid("heroicons-cube", icondata_hi::HiCubeSolidMd.data);

/// A settings row that opens a picker.
pub static CHEVRON_RIGHT: RuneIcon = solid(
    "heroicons-chevron-right",
    icondata_hi::HiChevronRightSolidMd.data,
);

/// An icon drawn at `size` points square in `color`.
pub fn icon(glyph: &'static RuneIcon, size: f32, color: Color) -> El {
    rune::icon(glyph, size)
        .key("glyph")
        .color(color)
        .a11y_hidden()
}
