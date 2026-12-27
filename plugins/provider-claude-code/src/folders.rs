//! The folders the user ran Claude Code in, for qcc to offer as projects.
//!
//! Two places name them. `~/.claude/projects/<slug>/` holds the sessions of one
//! folder, a `<session>.jsonl` each: when the latest was written is when the folder
//! was last used. The slug is the path with every character but letters and digits
//! made `-`, which cannot be turned back. `~/.claude.json` keys its `projects` by
//! path, so a slug is told apart by it, and only where no path fits is the start of
//! a session read for its `cwd`. That file also holds the account and MCP servers,
//! so only the names of `projects` are asked for.

use std::collections::{BTreeMap, BTreeSet};

use qcc_plugin_sdk::home::{Entry, Home, first_cwd};
use qcc_plugin_sdk::types::AgentFolder;

const PROJECTS: &str = ".claude/projects";
const CONFIG: &str = ".claude.json";
/// How much of a session is read to learn its folder.
const SESSION_HEAD: u32 = 64 * 1024;
/// Sessions asked, latest first, before a folder's path is given up on.
const SESSIONS_ASKED: usize = 3;

pub fn list(home: &dyn Home) -> Vec<AgentFolder> {
    let known = home.keys(CONFIG, Some("projects"));
    let mut by_slug: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    for path in &known {
        by_slug.entry(slug(path)).or_default().push(path);
    }
    let mut folders = Vec::new();
    let mut listed = BTreeSet::new();
    for dir in home.entries(PROJECTS).into_iter().filter(|entry| entry.is_dir) {
        let dir_path = format!("{PROJECTS}/{}", dir.name);
        let mut sessions: Vec<Entry> = home
            .entries(&dir_path)
            .into_iter()
            // `agent-*` logs belong to the sub-agents of a session, not sessions.
            .filter(|entry| {
                !entry.is_dir && entry.name.ends_with(".jsonl") && !entry.name.starts_with("agent-")
            })
            .collect();
        sessions.sort_by_key(|session| std::cmp::Reverse(session.modified));
        let Some(latest) = sessions.first() else { continue };
        let path = match by_slug.get(&dir.name).map(Vec::as_slice) {
            Some([only]) => Some((*only).to_owned()),
            _ => sessions.iter().take(SESSIONS_ASKED).find_map(|session| {
                let head = home.head(&format!("{dir_path}/{}", session.name), SESSION_HEAD)?;
                first_cwd(&head)
            }),
        };
        let Some(path) = path else { continue };
        listed.insert(path.clone());
        folders.push(AgentFolder {
            path,
            name: None,
            last_used: Some(latest.modified),
            sessions: u32::try_from(sessions.len()).ok(),
        });
    }
    folders.extend(
        known.into_iter().filter(|path| !listed.contains(path)).map(|path| AgentFolder {
            path,
            name: None,
            last_used: None,
            sessions: None,
        }),
    );
    folders
}

/// How Claude Code names the folder of a project's sessions. Very long paths are
/// cut and given a hash, which no path then matches: their sessions are read.
fn slug(path: &str) -> String {
    path.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect()
}

#[cfg(test)]
mod tests {
    use qcc_plugin_testkit::DirHome;

    use super::*;

    fn found(home: &DirHome) -> Vec<(String, Option<u64>, Option<u32>)> {
        let mut folders: Vec<_> = list(home)
            .into_iter()
            .map(|folder| (folder.path, folder.last_used, folder.sessions))
            .collect();
        folders.sort();
        folders
    }

    #[test]
    fn folders_come_from_sessions_and_the_config() {
        let home = DirHome::new();
        home.write(
            ".claude.json",
            r#"{"oauthAccount": {"token": "s3cret"},
                "projects": {"/work/app": {}, "/work/never-run": {}, "/w/a-b": {}, "/w/a/b": {}}}"#,
        );
        // Named by the config: its sessions are not read, so they may hold anything.
        home.write_at(".claude/projects/-work-app/1.jsonl", "not read", 1_000);
        home.write_at(".claude/projects/-work-app/2.jsonl", "not read", 3_000);
        home.write_at(".claude/projects/-work-app/agent-x.jsonl", "a sub-agent", 9_000);
        // Two paths of one slug: the session says which.
        home.write_at(".claude/projects/-w-a-b/1.jsonl", "{\"cwd\":\"/w/a/b\"}\n", 2_000);
        // Not in the config at all.
        home.write_at(
            ".claude/projects/-other/1.jsonl",
            "{\"type\":\"summary\"}\n{\"cwd\":\"/other\",\"x\":1}\n",
            4_000,
        );
        // Nothing but memory, and nothing that says where: neither is a folder.
        home.write(".claude/projects/-memory/memory/a.md", "x");
        home.write_at(".claude/projects/-lost/1.jsonl", "{\"type\":\"summary\"}\n", 5_000);

        assert_eq!(
            found(&home),
            [
                ("/other".to_owned(), Some(4_000), Some(1)),
                ("/w/a-b".to_owned(), None, None),
                ("/w/a/b".to_owned(), Some(2_000), Some(1)),
                ("/work/app".to_owned(), Some(3_000), Some(2)),
                ("/work/never-run".to_owned(), None, None),
            ]
        );
    }

    #[test]
    fn a_home_without_claude_has_no_folders() {
        let home = DirHome::new();
        assert!(list(&home).is_empty());
        home.write(".claude.json", "{ not json");
        assert!(list(&home).is_empty());
    }
}
