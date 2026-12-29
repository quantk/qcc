//! The daemon API.
//!
//! Line-delimited JSON-RPC 2.0 over a unix socket. Every method is a type
//! implementing [`Method`], so the daemon and its clients share one definition of
//! names, parameters and results.

#[macro_use]
mod macros;
pub mod browser;
pub mod desktop;
pub mod jsonrpc;
pub mod methods;
pub mod paths;
pub mod reviews;
pub mod terminal;

use serde::Serialize;
use serde::de::DeserializeOwned;

/// Bumped whenever a method is added or changed. Clients compare it with
/// `daemon.status` on connecting, so a daemon left running from an older build is
/// reported as such instead of failing one unknown method at a time.
pub const PROTOCOL_VERSION: u32 = 58;

/// A request method: its wire name and the shapes it carries.
pub trait Method {
    const NAME: &'static str;
    type Params: Serialize + DeserializeOwned;
    type Result: Serialize + DeserializeOwned;
}
