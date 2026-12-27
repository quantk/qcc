//! What Claude Code keeps in its own memory, read for qcc to take over.
//!
//! Claude Code keeps a folder per project, `~/.claude/projects/<slug>/memory/`: a
//! file per entry with a frontmatter (`name`, `description`, `metadata.type`, …)
//! and `MEMORY.md`, an index of them. The slug is the project's path with every
//! character but letters and digits made `-`, which cannot be turned back into the
//! path; the folder is taken instead from the `cwd` the sessions next to it ran in.

use std::collections::BTreeMap;

use qcc_plugin_sdk::files::{self, Root};
use qcc_plugin_sdk::home::timestamp;
use qcc_plugin_sdk::types::{MemoryKind, NativeMemoryItem, NativeMemoryReport, NativeMemorySkip};

const PROJECTS: &str = ".claude/projects";
/// Sessions asked where they ran, per project: enough to agree on one folder.
const SESSIONS_ASKED: usize = 8;
/// A session's first lines name its `cwd`; this much of the file is plenty.
const SESSION_HEAD: u32 = 64 * 1024;

/// Where the reader gets files: the `files` import, or a folder in tests.
pub trait Home {
    fn list(&mut self, dir: &str) -> Vec<String>;
    fn read(&mut self, path: &str) -> Option<String>;
    fn head(&mut self, path: &str, max_bytes: u32) -> Option<String>;
}

/// The user's home through the `files` import.
pub struct HostHome;

impl Home for HostHome {
    fn list(&mut self, dir: &str) -> Vec<String> {
        files::list(&Root::Home, dir).unwrap_or_default()
    }

    fn read(&mut self, path: &str) -> Option<String> {
        files::read(&Root::Home, path).ok().flatten()
    }

    fn head(&mut self, path: &str, max_bytes: u32) -> Option<String> {
        files::head(&Root::Home, path, max_bytes).ok().flatten()
    }
}

pub fn read(home: &mut dyn Home) -> NativeMemoryReport {
    let mut report = NativeMemoryReport { items: Vec::new(), skipped: Vec::new() };
    // A folder linked under an old slug lists the same files again.
    let mut seen: BTreeMap<(Option<String>, String, String), String> = BTreeMap::new();
    for slug in home.list(PROJECTS) {
        let dir = format!("{PROJECTS}/{slug}/memory");
        let names: Vec<String> = home
            .list(&dir)
            .into_iter()
            .filter(|name| name.ends_with(".md") && name != "MEMORY.md")
            .collect();
        if names.is_empty() {
            continue;
        }
        let project = session_cwd(home, &format!("{PROJECTS}/{slug}"));
        let index = home.read(&format!("{dir}/MEMORY.md")).map(|text| index_titles(&text));
        for name in names {
            let origin = format!("~/{dir}/{name}");
            let Some(text) = home.read(&format!("{dir}/{name}")) else {
                report.skipped.push(skip(origin, "cannot be read"));
                continue;
            };
            let title = index.as_ref().and_then(|titles| titles.get(&name)).cloned();
            match entry(&origin, &text, title) {
                Ok(mut item) => {
                    // `type: user` holds everywhere; the rest is the project's.
                    if !is_users(&text) {
                        match &project {
                            Some(cwd) => item.dir = Some(cwd.clone()),
                            None => {
                                report.skipped.push(skip(
                                    origin,
                                    "no session of this project says which folder it is",
                                ));
                                continue;
                            }
                        }
                    }
                    let key = (item.dir.clone(), item.title.clone(), item.body.clone());
                    if let Some(first) = seen.get(&key) {
                        report.skipped.push(skip(origin, format!("the same as {first}")));
                        continue;
                    }
                    seen.insert(key, item.origin.clone());
                    report.items.push(item);
                }
                Err(reason) => report.skipped.push(skip(origin, reason)),
            }
        }
    }
    report
}

fn skip(origin: String, reason: impl Into<String>) -> NativeMemorySkip {
    NativeMemorySkip { origin, reason: reason.into() }
}

/// The folder most of the project's sessions ran in.
fn session_cwd(home: &mut dyn Home, dir: &str) -> Option<String> {
    let sessions: Vec<String> =
        home.list(dir).into_iter().filter(|name| name.ends_with(".jsonl")).collect();
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for name in sessions.iter().rev().take(SESSIONS_ASKED) {
        let Some(head) = home.head(&format!("{dir}/{name}"), SESSION_HEAD) else { continue };
        if let Some(cwd) = first_cwd(&head) {
            *counts.entry(cwd).or_default() += 1;
        }
    }
    counts.into_iter().max_by_key(|(_, count)| *count).map(|(cwd, _)| cwd)
}

/// The `cwd` of the first whole line of a session that names one.
fn first_cwd(head: &str) -> Option<String> {
    head.lines().find_map(|line| {
        let value: serde_json::Value = serde_json::from_str(line).ok()?;
        value.get("cwd")?.as_str().filter(|cwd| cwd.starts_with('/')).map(str::to_owned)
    })
}

/// The titles `MEMORY.md` gives files: `- [Title](file.md) — hook`.
fn index_titles(text: &str) -> BTreeMap<String, String> {
    text.lines()
        .filter_map(|line| {
            let rest = line.trim_start().strip_prefix("- [")?;
            let (title, rest) = rest.split_once("](")?;
            let (file, _) = rest.split_once(')')?;
            Some((file.trim().to_owned(), title.trim().to_owned()))
        })
        .collect()
}

/// A file's frontmatter, flattened: `metadata.type` is `type`.
fn frontmatter(text: &str) -> Option<(BTreeMap<String, String>, &str)> {
    let rest = text.strip_prefix("---")?.trim_start_matches(['\r']).strip_prefix('\n')?;
    let end = rest.find("\n---")?;
    let (head, body) = (&rest[..end], &rest[end + 4..]);
    let body = body.split_once('\n').map_or("", |(_, body)| body);
    let fields = head
        .lines()
        .filter_map(|line| {
            let (key, value) = line.split_once(':')?;
            let value = unquoted(value.trim());
            (!value.is_empty()).then(|| (key.trim().to_owned(), value.to_owned()))
        })
        .collect();
    Some((fields, body))
}

/// A YAML scalar without the quotes around it, if it has them.
fn unquoted(value: &str) -> &str {
    for quote in ['"', '\''] {
        if let Some(inner) = value.strip_prefix(quote).and_then(|rest| rest.strip_suffix(quote)) {
            return inner.trim();
        }
    }
    value
}

fn is_users(text: &str) -> bool {
    frontmatter(text).is_some_and(|(fields, _)| fields.get("type").is_some_and(|t| t == "user"))
}

/// One memory file as an item, its folder left for the caller to fill in.
pub fn entry(
    origin: &str,
    text: &str,
    index_title: Option<String>,
) -> Result<NativeMemoryItem, &'static str> {
    let (fields, body) = frontmatter(text).ok_or("has no frontmatter")?;
    let kind = match fields.get("type").map(String::as_str) {
        Some("user" | "feedback") => MemoryKind::Preference,
        Some("project") => MemoryKind::Fact,
        Some("reference") => MemoryKind::Reference,
        _ => return Err("its type is none of user, feedback, project, reference"),
    };
    let name = fields.get("name").cloned();
    let title = fields
        .get("description")
        .cloned()
        .or(index_title)
        .or_else(|| name.clone())
        .ok_or("has neither a description nor a name")?;
    let mut why = None;
    let mut lines = Vec::new();
    for line in body.lines() {
        match line.trim_start().strip_prefix("**Why:**") {
            Some(reason) if why.is_none() => why = Some(reason.trim().to_owned()),
            _ => lines.push(line),
        }
    }
    Ok(NativeMemoryItem {
        origin: origin.to_owned(),
        kind,
        title,
        body: lines.join("\n").trim().to_owned(),
        why: why.filter(|why| !why.is_empty()),
        tags: name.into_iter().collect(),
        dir: None,
        user_without_dir: false,
        created_at: fields.get("modified").and_then(|time| timestamp(time)),
        session: fields.get("originSessionId").cloned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_becomes_an_item_with_its_reason_apart() {
        let text = "---\nname: short-answers\ndescription: Answer in short sentences\nmetadata:\n  \
                    type: feedback\n  originSessionId: s-1\n  modified: 2026-11-01T07:58:56.174Z\n---\n\n\
                    Keep answers short.\n\n**Why:** the user reads on a phone.\n**How to apply:** always.\n";
        let item = entry("~/x.md", text, None).unwrap();
        assert_eq!(item.kind, MemoryKind::Preference);
        assert_eq!(item.title, "Answer in short sentences");
        assert_eq!(item.why.as_deref(), Some("the user reads on a phone."));
        assert_eq!(item.body, "Keep answers short.\n\n**How to apply:** always.");
        assert_eq!(item.tags, ["short-answers"]);
        assert_eq!(item.session.as_deref(), Some("s-1"));
        assert_eq!(item.created_at, Some(1_793_519_936_174));
        assert!(entry("~/x.md", "no frontmatter", None).is_err());
    }

    #[test]
    fn the_index_names_files() {
        let titles = index_titles("# Memory\n- [Deploy target](deploy.md) — where it goes\n");
        assert_eq!(titles.get("deploy.md").map(String::as_str), Some("Deploy target"));
    }

    #[test]
    fn a_session_names_its_folder_in_a_line() {
        let head = "{\"type\":\"summary\"}\n{\"cwd\":\"/work/app\",\"x\":1}\n{\"cwd\":\"/cut";
        assert_eq!(first_cwd(head).as_deref(), Some("/work/app"));
    }
}
