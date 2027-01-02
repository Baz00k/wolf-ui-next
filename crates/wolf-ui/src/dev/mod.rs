//! Development-only code: the headless scenes (`--scene <name>`) and the fixture data they and the
//! tests load. Compiled for tests and for `--features dev-scenes` (`mise run scene`); the release
//! image never contains it.

pub mod fixtures;
pub mod scenes;

pub use scenes::SCENES;
