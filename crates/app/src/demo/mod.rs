//! Demo mode's storyboard and cursor, for recording videos of the real UI.
//!
//! `PISTACHIO_DEMO=<storyboard.toml>` drives the real UI through the storyboard.
//!
//! Controls the storyboard points at are *marked* ([`widgets::marks`]): in demo mode a mark
//! records the control's on-screen bounds during prepaint, so the runner
//! (`window/demo_runner.rs`, as it drives the main window) can glide its cursor there and click
//! it with synthetic in-window mouse events (never OS input). Outside demo mode the helpers
//! leave the UI untouched.

mod cursor;
pub mod script;

pub use cursor::DemoCursor;
pub use script::Storyboard;
