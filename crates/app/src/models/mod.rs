//! The models one runs oneself: [`local`] on this computer (the `local_models` crate's
//! suggestions), [`device`] on another device over SSH, and the [`lights`] in the model picker
//! that say whether their servers answer.

pub mod device;
pub mod lights;
pub mod local;
