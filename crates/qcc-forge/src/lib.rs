//! What the plugins for code forges (GitLab, GitHub) share.
//!
//! - [`remote`]: where a git remote points, the host and the project's path;
//! - [`instances`]: the servers the user named in the `instances` setting, the
//!   secret with each one's token, and which of them a remote is on;
//! - [`tracker`]: a panel beside a thread that shows what a forge says about the
//!   thread's branch, kept fresh while it is on screen. A feature of a plugin is a
//!   [`tracker::Source`]: the requests it sends and how it reads the answers;
//! - [`refusals`]: the tokens servers refused, which are not sent again by themselves;
//! - [`panel`]: the frame of such a panel and the pieces its items are drawn from;
//! - [`watch`]: the watch on a thread's pull request, which wakes the agent when
//!   checks fail, a review or comment comes, or a conflict appears. The tracker
//!   keeps it going, with or without the panel on screen.
//!
//! The crate is built with the same SDK as any plugin and uses only the imports the
//! plugin's manifest is granted; it gives the forge plugins no way around them.

pub mod instances;
pub mod panel;
pub mod refusals;
pub use qcc_domain::remote;
pub mod tracker;
pub mod watch;

pub use instances::Instance;
pub use panel::{Context, Notice, Unresolved};
pub use tracker::{Ask, Source, Target, Tracker};
pub use watch::{Checks, FailedCheck, Remark, Snapshot, Watch};

/// A kind of forge, as its plugin and the user's settings know it.
#[derive(Debug)]
pub struct Forge {
    /// As the panel names it: `GitLab`.
    pub name: &'static str,
    /// The plugin's id, for the commands the panel suggests.
    pub plugin: &'static str,
    /// What the manifest's `secrets` permission allows: `GITLAB_`.
    pub secret_prefix: &'static str,
    pub default_secret: &'static str,
    /// The `instances` setting until the user changes it.
    pub default_instances: &'static str,
    /// The `instances` setting written the short way, for the hint when it is wrong.
    pub setting_example: &'static str,
    /// What token to store, as in "store one with the read_api scope".
    pub token_kind: &'static str,
}

#[cfg(test)]
mod tests {
    use super::Forge;

    pub const GITLAB: Forge = Forge {
        name: "GitLab",
        plugin: "gitlab",
        secret_prefix: "GITLAB_",
        default_secret: "GITLAB_TOKEN",
        default_instances: r#"[{"url":"https://gitlab.com"}]"#,
        setting_example: "https://gitlab.com, https://gitlab.example.com GITLAB_WORK_TOKEN",
        token_kind: "with the read_api scope",
    };
}
