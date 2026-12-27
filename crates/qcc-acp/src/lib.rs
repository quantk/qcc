//! Shared Agent Client Protocol (ACP) bridge, model probe, disk catalog and plugin runner.
//!
//! Each ACP provider plugin describes its agent with [`Agent`] and delegates [`qcc_plugin_sdk::Plugin`]
//! callbacks to [`Acp`].

pub mod bridge;
pub mod catalog;
pub mod dialect;
mod listing;
pub mod models;
pub mod provider;

pub use catalog::{Catalog, Fs, Location, Place};
pub use dialect::{Dialect, Launch, Launched};
pub use models::{EffortSuffix, Format, ModelsListing};
pub use provider::{Acp, Agent, ExtraArgs, Folders, FoldersCommand, PermissionEnv, SessionUsage};
