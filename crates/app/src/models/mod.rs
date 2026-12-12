//! Models: the dialog that connects pi to them, and models run here or on one's own devices.
//!
//! The Models dialog is [`dialog`]. Beside it are what the app learned about models' thinking
//! ([`thinking_notes`]), and the models one runs oneself: [`local`] on this computer (the
//! `local_models` crate's suggestions), [`device`] on another device over SSH, and the [`lights`]
//! in the model picker that say whether their servers answer. [`store`] keeps the small
//! downloadable models of speech to text and conversation names.

pub mod device;
pub mod dialog;
pub mod lights;
pub mod local;
pub mod store;
pub mod thinking_notes;
