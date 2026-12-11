//! The UI pieces that need the app's own state, beside the shared ones in the `widgets` crate:
//! download buttons and progress (they ask whether the internet can be reached), the cards of
//! other devices, and this computer's hardware facts.

pub mod devices;
pub mod download;
pub mod hardware;
