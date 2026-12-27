//! The folders the user ran Antigravity in, for qcc to offer as projects.
//!
//! `~/.gemini/projects.json` names the projects the Gemini tools know, by path. The CLI keeps,
//! also by path, the conversation each workspace was last in, and that conversation's files say
//! when it was. Its `history.jsonl` also has the workspaces, next to what the user typed, so it
//! is not read; without it sessions cannot be counted.

use std::collections::BTreeMap;

use qcc_plugin_sdk::home::Home;
use qcc_plugin_sdk::types::AgentFolder;
use serde_json::Value;

const PROJECTS: &str = ".gemini/projects.json";
const LAST_CONVERSATIONS: &str = ".gemini/antigravity-cli/cache/last_conversations.json";
const CONVERSATIONS: &str = ".gemini/antigravity-cli/conversations";

pub fn list(home: &dyn Home) -> Vec<AgentFolder> {
    let mut folders: BTreeMap<String, AgentFolder> = BTreeMap::new();
    for (path, name) in object(home, PROJECTS, Some("projects")) {
        let name = name.as_str().filter(|name| !name.is_empty()).map(str::to_owned);
        folders.insert(path.clone(), AgentFolder { path, name, last_used: None, sessions: None });
    }
    let conversations = home.entries(CONVERSATIONS);
    for (path, id) in object(home, LAST_CONVERSATIONS, None) {
        // A conversation is a database with its journals beside it, all named by its id.
        let last_used = id.as_str().filter(|id| !id.is_empty()).and_then(|id| {
            conversations
                .iter()
                .filter(|entry| entry.name.starts_with(id))
                .map(|entry| entry.modified)
                .max()
        });
        let folder = folders.entry(path.clone()).or_insert_with(|| AgentFolder {
            path,
            name: None,
            last_used: None,
            sessions: None,
        });
        folder.last_used = folder.last_used.max(last_used);
    }
    folders.into_values().collect()
}

/// The entries of an object in a file, or of its `key`; none when it is not there or not one.
fn object(home: &dyn Home, path: &str, key: Option<&str>) -> Vec<(String, Value)> {
    let Some(Value::Object(mut object)) =
        home.read(path).and_then(|text| serde_json::from_str(&text).ok())
    else {
        return Vec::new();
    };
    if let Some(key) = key {
        let Some(Value::Object(inner)) = object.remove(key) else { return Vec::new() };
        object = inner;
    }
    object.into_iter().filter(|(path, _)| path.starts_with('/')).collect()
}

#[cfg(test)]
mod tests {
    use qcc_plugin_testkit::DirHome;

    use super::*;

    fn found(home: &DirHome) -> Vec<(String, Option<String>, Option<u64>)> {
        list(home).into_iter().map(|f| (f.path, f.name, f.last_used)).collect()
    }

    #[test]
    fn folders_come_from_the_projects_and_the_last_conversations() {
        let home = DirHome::new();
        home.write(PROJECTS, r#"{"projects": {"/work/app": "app", "/work/idle": ""}}"#);
        home.write(LAST_CONVERSATIONS, r#"{"/work/app": "abc", "/work/new": "def", "/x": 1}"#);
        home.write_at(&format!("{CONVERSATIONS}/abc.db"), "", 1_000);
        home.write_at(&format!("{CONVERSATIONS}/abc.db-wal"), "", 2_000);
        home.write_at(&format!("{CONVERSATIONS}/other.db"), "", 9_000);
        assert_eq!(
            found(&home),
            [
                ("/work/app".into(), Some("app".into()), Some(2_000)),
                ("/work/idle".into(), None, None),
                ("/work/new".into(), None, None),
                ("/x".into(), None, None),
            ]
        );
    }

    #[test]
    fn a_home_without_antigravity_has_no_folders() {
        let home = DirHome::new();
        assert!(list(&home).is_empty());
        home.write(PROJECTS, "[]");
        home.write(LAST_CONVERSATIONS, "{");
        assert!(list(&home).is_empty());
    }
}
