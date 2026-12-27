//! The folders the user ran DeepSeek Harness in, for qcc to offer as projects: the workspaces of
//! `~/.dsh/storages/workspace.json`, each with its title, when it was last changed and the ids
//! of its sessions.

use std::collections::BTreeMap;

use qcc_plugin_sdk::home::{Home, timestamp};
use qcc_plugin_sdk::types::AgentFolder;
use serde::Deserialize;

const WORKSPACES: &str = ".dsh/storages/workspace.json";

#[derive(Deserialize)]
struct Storage {
    tables: Tables,
}

#[derive(Deserialize)]
struct Tables {
    #[serde(default)]
    workspaces: BTreeMap<String, serde_json::Value>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Workspace {
    path: String,
    title: Option<String>,
    updated_at: Option<String>,
    session_ids: Option<Vec<serde_json::Value>>,
}

pub fn list(home: &dyn Home) -> Vec<AgentFolder> {
    let Some(storage) =
        home.read(WORKSPACES).and_then(|text| serde_json::from_str::<Storage>(&text).ok())
    else {
        return Vec::new();
    };
    storage
        .tables
        .workspaces
        .into_values()
        // One workspace of an unexpected shape does not cost the others.
        .filter_map(|value| serde_json::from_value::<Workspace>(value).ok())
        .map(|workspace| AgentFolder {
            path: workspace.path,
            name: workspace.title.filter(|title| !title.is_empty()),
            last_used: workspace.updated_at.as_deref().and_then(timestamp),
            sessions: workspace.session_ids.and_then(|ids| u32::try_from(ids.len()).ok()),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use qcc_plugin_testkit::DirHome;

    use super::*;

    #[test]
    fn folders_are_the_workspaces() {
        let home = DirHome::new();
        assert!(list(&home).is_empty());
        home.write(
            WORKSPACES,
            r#"{"global": {}, "unit": {}, "tables": {"workspaces": {
                "a": {"path": "/work/app", "title": "app", "sessionIds": ["1", "2"],
                      "createdAt": "2026-10-01T00:00:00.000Z",
                      "updatedAt": "1970-01-01T00:00:02Z"},
                "b": {"path": "/work/bare"},
                "c": {"title": "no path"}
            }}}"#,
        );
        let found: Vec<_> =
            list(&home).into_iter().map(|f| (f.path, f.name, f.last_used, f.sessions)).collect();
        assert_eq!(
            found,
            [
                ("/work/app".into(), Some("app".into()), Some(2_000), Some(2)),
                ("/work/bare".into(), None, None, None),
            ]
        );
        home.write(WORKSPACES, "not json");
        assert!(list(&home).is_empty());
    }
}
