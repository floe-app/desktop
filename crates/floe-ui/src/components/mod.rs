//! Reusable pieces of the studio's panels. Like the primitives in `ui.rs`, they take
//! every colour and size from `design.rs`; unlike them, each one is a whole control.
mod inspector;
mod swatch;

pub use inspector::{section, slider_row};
pub use swatch::swatch;
