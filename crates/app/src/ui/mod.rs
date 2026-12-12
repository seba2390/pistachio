//! The UI pieces that need the app's own state, beside the shared ones in the `widgets` crate:
//! download buttons and progress (they ask whether the internet can be reached), the cards of
//! other devices, this computer's hardware facts, and syntax colors for code ([`syntax`] fixes
//! the grammars, [`code_highlight`] colors lines with the chosen Code colors).

pub mod code_highlight;
pub mod devices;
pub mod download;
pub mod hardware;
pub mod syntax;
