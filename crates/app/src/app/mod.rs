//! The app itself, beneath every feature: configuration, saved settings, theme, keys, logs.
//!
//! It holds how the app was started ([`config`]), its own settings and the UI state it remembers,
//! the theme, window-level actions and their keys, small settings files, whether the internet can
//! be reached, crash reports, the log file, one instance at a time, and response-time measurements.
//!
//! Features build on this; this builds on no feature (see `tests/layers.rs` for the few
//! settings types it borrows).

pub mod actions;
pub mod assets;
pub mod config;
pub mod crash;
pub mod logfile;
pub mod online;
pub mod perf;
pub mod persist;
pub mod settings;
pub mod single_instance;
pub mod theme;
pub mod ui_state;
