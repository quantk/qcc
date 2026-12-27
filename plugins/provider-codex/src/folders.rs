//! The folders the user ran Codex in, for qcc to offer as projects.
//!
//! `~/.codex/sessions/<year>/<month>/<day>/rollout-<time>-<id>.jsonl` holds one
//! session each, whose first line (`session_meta`) says where it ran; when the file
//! was written is when the folder was last used. `~/.codex/config.toml` names the
//! folders the user decided about trusting, in `[projects."<path>"]` tables, with
//! no time. It may hold keys of MCP servers, so only the names of those tables are
//! asked for.

use std::collections::BTreeMap;

use qcc_plugin_sdk::home::{Home, first_cwd};
use qcc_plugin_sdk::types::AgentFolder;

const SESSIONS: &str = ".codex/sessions";
const CONFIG: &str = ".codex/config.toml";
/// Where the session's first line names its folder; what follows is the session.
const SESSION_HEAD: u32 = 8 * 1024;
/// The latest sessions looked at: enough for the folders still in use.
const MAX_SESSIONS: usize = 500;

pub fn list(home: &dyn Home) -> Vec<AgentFolder> {
    // By folder: the latest write and the number of sessions.
    let mut used: BTreeMap<String, (u64, u32)> = BTreeMap::new();
    let mut left = MAX_SESSIONS;
    'walk: for year in folders_latest_first(home, SESSIONS) {
        for month in folders_latest_first(home, &year) {
            for day in folders_latest_first(home, &month) {
                // Named by the time they started, so the last sorts latest.
                for session in home.entries(&day).into_iter().rev() {
                    if session.is_dir || !session.name.ends_with(".jsonl") {
                        continue;
                    }
                    let Some(rest) = left.checked_sub(1) else { break 'walk };
                    left = rest;
                    let path = format!("{day}/{}", session.name);
                    let Some(cwd) = home.head(&path, SESSION_HEAD).as_deref().and_then(first_cwd)
                    else {
                        continue;
                    };
                    let (latest, count) = used.entry(cwd).or_default();
                    *latest = (*latest).max(session.modified);
                    *count += 1;
                }
            }
        }
    }
    let trusted: Vec<String> = home
        .keys(CONFIG, Some("projects"))
        .into_iter()
        .filter(|path| !used.contains_key(path))
        .collect();
    used.into_iter()
        .map(|(path, (last_used, sessions))| AgentFolder {
            path,
            name: None,
            last_used: Some(last_used),
            sessions: Some(sessions),
        })
        .chain(trusted.into_iter().map(|path| AgentFolder {
            path,
            name: None,
            last_used: None,
            sessions: None,
        }))
        .collect()
}

fn folders_latest_first(home: &dyn Home, dir: &str) -> Vec<String> {
    home.entries(dir)
        .into_iter()
        .rev()
        .filter(|entry| entry.is_dir)
        .map(|entry| format!("{dir}/{}", entry.name))
        .collect()
}

#[cfg(test)]
mod tests {
    use qcc_plugin_testkit::DirHome;

    use super::*;

    fn meta(cwd: &str) -> String {
        // The instructions make the first line far longer than what is read.
        format!(
            "{{\"timestamp\":\"2026-11-01T10:00:00Z\",\"type\":\"session_meta\",\"payload\":\
             {{\"id\":\"x\",\"cwd\":\"{cwd}\",\"instructions\":\"{}\"}}}}\n",
            "a".repeat(20_000)
        )
    }

    #[test]
    fn folders_come_from_sessions_and_the_trusted_ones() {
        let home = DirHome::new();
        home.write_at(".codex/sessions/2026/11/01/rollout-a.jsonl", &meta("/work/app"), 1_000);
        home.write_at(".codex/sessions/2026/12/02/rollout-b.jsonl", &meta("/work/app"), 5_000);
        home.write_at(".codex/sessions/2025/01/01/rollout-c.jsonl", &meta("/old"), 500);
        home.write_at(".codex/sessions/2026/12/02/rollout-d.jsonl", "{}\n", 6_000);
        home.write(
            ".codex/config.toml",
            "[mcp_servers.x.env]\nKEY = \"s3cret\"\n[projects.\"/work/app\"]\n\
             trust_level = \"trusted\"\n[projects.\"/trusted only\"]\ntrust_level = \"trusted\"\n",
        );

        let found: Vec<_> = list(&home)
            .into_iter()
            .map(|folder| (folder.path, folder.last_used, folder.sessions))
            .collect();
        assert_eq!(
            found,
            [
                ("/old".to_owned(), Some(500), Some(1)),
                ("/work/app".to_owned(), Some(5_000), Some(2)),
                ("/trusted only".to_owned(), None, None),
            ]
        );
    }

    #[test]
    fn a_home_without_codex_has_no_folders() {
        assert!(list(&DirHome::new()).is_empty());
    }
}
