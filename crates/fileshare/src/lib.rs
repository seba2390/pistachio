//! Shared projects on a device of your own, instead of Google Drive.
//!
//! The server (`pistachio-fileshare serve`) runs on that device, without root, in one folder
//! (`~/.pistachio/fileshare` when Pistachio installs it over SSH). It keeps each project's files
//! and who may read or change them ([`store`]), and answers over [iroh](https://iroh.computer):
//! connections by public key through routers, end to end encrypted, with no open port, VPN or
//! certificate. Each Pistachio installation has a key of its own, and a member *is* a key: the
//! server knows who asks from the connection itself, and checks every request against the
//! project's members ([`server`]).
//!
//! The device's owner is set when the server is installed (`pistachio-fileshare init --owner`);
//! they make projects and invite people. An invitation is a link with a one-time secret
//! ([`invite`]); opening it, the invited Pistachio sends the secret with its own key, and that
//! key becomes the member.
//!
//! Files are opened through a handle to the project's folder ([`cap_std`]), never by path, so
//! no name can lead out of it; and the server confines itself to its folder with the app's
//! sandbox ([`confine`]).

pub mod cli;
pub mod client;
pub mod confine;
pub mod invite;
pub mod local;
pub mod names;
pub mod protocol;
pub mod server;
pub mod store;

pub use client::{Client, Host};
pub use protocol::{Access, Entry, ErrorCode, Member, ProjectInfo, Request, Response, ServerError};

/// The protocol's name on iroh connections.
pub const ALPN: &[u8] = b"pistachio/fileshare/1";

/// The server's version (the app's).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The server program's name.
pub const BIN: &str = "pistachio-fileshare";

/// Random bytes as lowercase hex.
pub fn random_hex(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    getrandom::fill(&mut buf).expect("the system's random numbers");
    hex(&buf)
}

/// `bytes` as lowercase hex.
pub fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut out, byte| {
            let _ = write!(out, "{byte:02x}");
            out
        })
}

/// Seconds since 1970.
pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}
