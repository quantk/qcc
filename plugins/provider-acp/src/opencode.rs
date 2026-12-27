//! What qcc knows of opencode beyond ACP: its permission rules, which qcc sets for a mode through
//! `OPENCODE_CONFIG_CONTENT`; its session export, which counts what a session spent; and how its
//! version says to list its models.
//!
//! The rules go into the environment of `opencode acp` before the agent tells its version, so they
//! are made for the version qcc last learned: from `opencode --version`, run before each model
//! listing, or from the `agentInfo` of an earlier session. Until then they are the ones safe on 1.x.
//!
//! opencode merges `OPENCODE_CONFIG_CONTENT` into its configuration last, key by key (verified on
//! 1.19.4 and 2.0.32): the user's other settings stay, and of `permission` the keys qcc names take
//! qcc's values. Rules are matched in the order of their keys and the last match wins, so a rule
//! the user wrote for a tool qcc does not name, under a `"*"` of the user's, may still hold.

use qcc_plugin_sdk::home::Home;
use qcc_plugin_sdk::types::{AgentFolder, PermissionMode, TokenUsage};

use qcc_acp::models::{Format, ModelsListing};
use serde::Deserialize;
use serde_json::{Map, Value, json};

pub const CONFIG_ENV: &str = "OPENCODE_CONFIG_CONTENT";

/// 2.0 dropped `models --verbose`. Its own `models` and `api` talk to a background service they
/// start and leave running, unless told `--standalone`.
pub fn models_listing(major: Option<u64>) -> ModelsListing {
    match major {
        Some(major) if major >= 2 => ModelsListing {
            args: &["api", "--standalone", "GET", "/api/model"],
            format: Format::Api,
        },
        _ => ModelsListing { args: &["models", "--verbose"], format: Format::Lines },
    }
}

/// Tools that only look; `read` asks for `.env` files, as opencode's own defaults do.
fn looking() -> Map<String, Value> {
    let rules = json!({
        "read": {"*": "allow", "*.env": "ask", "*.env.*": "ask", "*.env.example": "allow"},
        "grep": "allow",
        "glob": "allow",
        "list": "allow",
        "lsp": "allow",
        "skill": "allow",
        "todowrite": "allow",
        "todoread": "allow",
        "websearch": "allow",
        "codesearch": "allow",
    });
    let Value::Object(rules) = rules else { unreachable!("an object literal") };
    rules
}

fn bash(otherwise: &str) -> Value {
    let mut rules = Map::new();
    rules.insert("*".into(), otherwise.into());
    for command in qcc_plugin_sdk::READ_ONLY_COMMANDS {
        rules.insert(format!("{command}*"), "allow".into());
    }
    Value::Object(rules)
}

/// The sub-agents opencode ships. Before 2.0 a sub-agent's permission request never reaches the
/// client and its turn hangs, so in Ask they may only look; others are not started at all.
const SUBAGENTS: [&str; 2] = ["general", "explore"];

/// 2.0 renamed tools; its rules still take the old names, and the new ones are named too so that a
/// user's rule under a new name cannot loosen qcc's.
const RENAMED: [(&str, &str); 2] = [("bash", "shell"), ("task", "subagent")];

/// From 2.0 a sub-agent's permission requests reach the client, in its parent's session.
fn subagents_ask(major: Option<u64>) -> bool {
    major.is_some_and(|major| major >= 2)
}

fn with_new_names(permission: &mut Map<String, Value>) {
    for (old, new) in RENAMED {
        if let Some(rule) = permission.get(old).cloned() {
            permission.insert(new.into(), rule);
        }
    }
}

/// The configuration that makes opencode enforce `mode`, for opencode of major version `major`
/// (`None`: not known). `None` for a mode qcc gives it no rules for.
///
/// Ask: whatever has side effects is asked about (`"*"` first, then what only looks). Only the
/// sub-agents opencode ships may run, under rules of qcc's: from 2.0 the same as the main agent's;
/// before 2.0, or when the version is not known, they may only look.
/// Full: everything is allowed, so nothing is asked; tools are named too, so that a rule of the
/// user's for one of them cannot ask or refuse.
pub fn rules(mode: PermissionMode, major: Option<u64>) -> Option<Value> {
    let renamed = subagents_ask(major);
    match mode {
        PermissionMode::Ask => {
            let mut permission = Map::new();
            permission.insert("*".into(), "ask".into());
            permission.extend(looking());
            permission.insert("edit".into(), "ask".into());
            permission.insert("webfetch".into(), "ask".into());
            permission.insert("bash".into(), bash("ask"));
            let mut task = Map::new();
            task.insert("*".into(), "deny".into());
            for name in SUBAGENTS {
                task.insert(name.into(), "allow".into());
            }
            permission.insert("task".into(), Value::Object(task));
            if renamed {
                with_new_names(&mut permission);
            }
            let subagent = if subagents_ask(major) {
                permission.clone()
            } else {
                let mut looking_only = Map::new();
                looking_only.insert("*".into(), "deny".into());
                looking_only.extend(looking());
                looking_only.insert(
                    "read".into(),
                    json!({"*": "allow", "*.env": "deny", "*.env.*": "deny", "*.env.example": "allow"}),
                );
                looking_only.insert("bash".into(), bash("deny"));
                looking_only
            };
            let agents: Map<String, Value> = SUBAGENTS
                .iter()
                .map(|name| ((*name).to_owned(), json!({"permission": subagent})))
                .collect();
            Some(json!({"permission": permission, "agent": agents}))
        }
        PermissionMode::Full => {
            let mut permission = Map::new();
            for tool in
                ["*", "read", "edit", "bash", "webfetch", "external_directory", "task", "doom_loop"]
            {
                permission.insert(tool.into(), "allow".into());
            }
            if renamed {
                with_new_names(&mut permission);
            }
            Some(json!({"permission": permission}))
        }
        PermissionMode::ReadOnly | PermissionMode::AcceptEdits | PermissionMode::Auto => None,
    }
}

/// Put the rules for `mode` into `env`, keeping the user's own `OPENCODE_CONFIG_CONTENT` (set for
/// the agent in qcc's settings) but for what the rules name. Returns a warning for the user.
pub fn apply_rules(
    mode: PermissionMode,
    major: Option<u64>,
    env: &mut Vec<(String, String)>,
) -> Option<String> {
    let rules = rules(mode, major)?;
    let mut warning = None;
    let mut config = match env.iter().rposition(|(name, _)| name == CONFIG_ENV) {
        Some(at) => match serde_json::from_str::<Value>(&env.remove(at).1) {
            Ok(Value::Object(config)) => config,
            _ => {
                warning = Some(format!(
                    "{CONFIG_ENV} set for opencode is not a JSON object; qcc's permission rules \
                     replace it"
                ));
                Map::new()
            }
        },
        None => Map::new(),
    };
    env.retain(|(name, _)| name != CONFIG_ENV);
    let Value::Object(rules) = rules else { unreachable!("rules are an object") };
    for (key, value) in rules {
        match (key.as_str(), value) {
            ("agent", Value::Object(agents)) => {
                let mine = config.entry("agent").or_insert_with(|| json!({}));
                if !mine.is_object() {
                    *mine = json!({});
                }
                let mine = mine.as_object_mut().expect("made an object above");
                for (name, agent) in agents {
                    let entry = mine.entry(name).or_insert_with(|| json!({}));
                    match (entry.as_object_mut(), agent.get("permission")) {
                        (Some(entry), Some(permission)) => {
                            entry.insert("permission".into(), permission.clone());
                        }
                        _ => *entry = agent,
                    }
                }
            }
            (_, value) => {
                config.insert(key, value);
            }
        }
    }
    env.push((CONFIG_ENV.into(), Value::Object(config).to_string()));
    warning
}

#[derive(Deserialize)]
struct Export {
    messages: Vec<Message>,
}

#[derive(Deserialize)]
struct Message {
    info: Info,
}

#[derive(Deserialize)]
struct Info {
    role: String,
    tokens: Option<Tokens>,
}

#[derive(Deserialize)]
struct Tokens {
    #[serde(default)]
    input: u64,
    #[serde(default)]
    output: u64,
    #[serde(default)]
    reasoning: u64,
    #[serde(default)]
    cache: Cache,
}

#[derive(Default, Deserialize)]
struct Cache {
    #[serde(default)]
    read: u64,
    #[serde(default)]
    write: u64,
}

/// What a session spent, from `opencode export <session>`: every request is an assistant message
/// with its tokens. Reasoning counts as output; reads and writes of the cache as cached input.
pub fn exported_usage(export: &[u8]) -> Result<TokenUsage, String> {
    let export: Export = serde_json::from_slice(export)
        .map_err(|error| format!("cannot read opencode's session export: {error}"))?;
    let mut total = TokenUsage { input_tokens: 0, output_tokens: 0, cached_input_tokens: None };
    for tokens in export
        .messages
        .iter()
        .filter(|message| message.info.role == "assistant")
        .filter_map(|message| message.info.tokens.as_ref())
    {
        total.input_tokens += tokens.input;
        total.output_tokens += tokens.output + tokens.reasoning;
        let cached = tokens.cache.read + tokens.cache.write;
        if cached > 0 || total.cached_input_tokens.is_some() {
            total.cached_input_tokens = Some(total.cached_input_tokens.unwrap_or(0) + cached);
        }
    }
    Ok(total)
}

/// Where opencode before its database kept a file a project.
const STORED_PROJECTS: &str = ".local/share/opencode/storage/project";

/// A project as opencode's `GET /api/project` and its older files describe it. Both say when in
/// milliseconds.
#[derive(Deserialize)]
struct Project {
    canonical: Option<String>,
    worktree: Option<String>,
    name: Option<String>,
    #[serde(default)]
    time: ProjectTime,
}

#[derive(Default, Deserialize)]
struct ProjectTime {
    active: Option<u64>,
    updated: Option<u64>,
    created: Option<u64>,
    archived: Option<u64>,
}

impl Project {
    /// `None` for one the user archived. Sessions are not counted: opencode lists them with their
    /// titles, which say what they were about.
    fn folder(self) -> Option<AgentFolder> {
        if self.time.archived.is_some() {
            return None;
        }
        Some(AgentFolder {
            path: self.canonical.or(self.worktree)?,
            name: self.name.filter(|name| !name.is_empty()),
            last_used: self.time.active.or(self.time.updated).or(self.time.created),
            sessions: None,
        })
    }
}

/// The projects `opencode api --standalone GET /api/project` printed.
pub fn listed_folders(output: &str) -> Result<Vec<AgentFolder>, String> {
    let projects: Vec<Project> = serde_json::from_str(output.trim()).map_err(|error| {
        // Where it failed, not what was there: the output is not quoted into logs.
        format!(
            "opencode did not print its projects (line {}, column {})",
            error.line(),
            error.column()
        )
    })?;
    Ok(projects.into_iter().filter_map(Project::folder).collect())
}

/// The projects of an opencode too old to be asked.
pub fn stored_folders(home: &dyn Home) -> Vec<AgentFolder> {
    home.entries(STORED_PROJECTS)
        .into_iter()
        .filter(|entry| !entry.is_dir && entry.name.ends_with(".json"))
        .filter_map(|entry| home.read(&format!("{STORED_PROJECTS}/{}", entry.name)))
        .filter_map(|text| serde_json::from_str::<Project>(&text).ok())
        .filter_map(Project::folder)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(env: &[(String, String)]) -> Value {
        let found: Vec<_> = env.iter().filter(|(name, _)| name == CONFIG_ENV).collect();
        assert_eq!(found.len(), 1, "{env:?}");
        serde_json::from_str(&found[0].1).unwrap()
    }

    #[test]
    fn ask_asks_about_side_effects_and_lets_looking_go() {
        let rules = rules(PermissionMode::Ask, Some(1)).unwrap();
        let permission = &rules["permission"];
        // `"*"` comes first: opencode lets the last matching rule win.
        assert_eq!(permission.as_object().unwrap().keys().next().map(String::as_str), Some("*"));
        assert_eq!(permission["*"], "ask");
        for tool in ["edit", "webfetch"] {
            assert_eq!(permission[tool], "ask", "{tool}");
        }
        for tool in ["grep", "glob", "list", "todowrite"] {
            assert_eq!(permission[tool], "allow", "{tool}");
        }
        assert_eq!(permission["read"]["*"], "allow");
        assert_eq!(permission["read"]["*.env"], "ask");
        assert_eq!(permission["bash"]["*"], "ask");
        assert_eq!(permission["bash"]["git status*"], "allow");
        assert_eq!(
            permission["task"],
            json!({"*": "deny", "general": "allow", "explore": "allow"})
        );
        assert!(permission.get("shell").is_none(), "1.x has no shell tool");
        // Sub-agents only look: a request of theirs would hang opencode 1.x. So they do when the
        // version is not known.
        assert_eq!(rules, super::rules(PermissionMode::Ask, None).unwrap());
        for agent in SUBAGENTS {
            let rules = &rules["agent"][agent]["permission"];
            assert_eq!(rules["*"], "deny");
            assert_eq!(rules["bash"]["*"], "deny");
            assert_eq!(rules["bash"]["git diff*"], "allow");
            assert_eq!(rules["read"]["*.env"], "deny");
            assert_eq!(rules["grep"], "allow");
        }
    }

    #[test]
    fn full_allows_everything_and_the_agent_s_default_gets_no_rules() {
        let full = rules(PermissionMode::Full, None).unwrap();
        assert!(full["permission"].as_object().unwrap().values().all(|rule| rule == "allow"));
        assert_eq!(full["permission"]["*"], "allow");
        assert_eq!(full["permission"]["external_directory"], "allow");
        assert!(full.get("agent").is_none());
        let mut env = vec![("QCC_THREAD_ID".to_owned(), "t".to_owned())];
        for mode in [PermissionMode::ReadOnly, PermissionMode::AcceptEdits, PermissionMode::Auto] {
            assert_eq!(rules(mode, Some(2)), None);
            assert_eq!(apply_rules(mode, Some(2), &mut env), None);
        }
        assert_eq!(env.len(), 1, "nothing is set for modes without rules");
    }

    #[test]
    fn the_user_s_config_content_keeps_all_but_what_the_rules_name() {
        let user = json!({
            "model": "zai/glm",
            "instructions": ["RULES.md"],
            "permission": {"edit": "allow"},
            "agent": {"general": {"model": "x", "permission": {"*": "allow"}}, "mine": {"prompt": "p"}},
        });
        let mut env = vec![
            (CONFIG_ENV.to_owned(), user.to_string()),
            ("QCC_THREAD_ID".to_owned(), "t".to_owned()),
        ];
        assert_eq!(apply_rules(PermissionMode::Ask, Some(1), &mut env), None);
        let merged = config(&env);
        let rules = rules(PermissionMode::Ask, Some(1)).unwrap();
        assert_eq!(merged["model"], "zai/glm");
        assert_eq!(merged["instructions"], json!(["RULES.md"]));
        assert_eq!(merged["permission"], rules["permission"]);
        assert_eq!(merged["agent"]["general"]["model"], "x");
        assert_eq!(
            merged["agent"]["general"]["permission"],
            rules["agent"]["general"]["permission"]
        );
        assert_eq!(merged["agent"]["explore"], rules["agent"]["explore"]);
        assert_eq!(merged["agent"]["mine"], json!({"prompt": "p"}));

        let mut broken = vec![(CONFIG_ENV.to_owned(), "{ // jsonc\n}".to_owned())];
        assert!(apply_rules(PermissionMode::Full, None, &mut broken).is_some());
        assert_eq!(config(&broken), rules_of(PermissionMode::Full));
    }

    fn rules_of(mode: PermissionMode) -> Value {
        rules(mode, None).unwrap()
    }

    #[test]
    fn from_2_0_sub_agents_ask_as_the_main_agent_does() {
        let rules = rules(PermissionMode::Ask, Some(2)).unwrap();
        let permission = &rules["permission"];
        assert_eq!(permission["*"], "ask");
        assert_eq!(permission["shell"], permission["bash"]);
        assert_eq!(permission["subagent"], permission["task"]);
        assert_eq!(permission["task"]["*"], "deny");
        for agent in SUBAGENTS {
            assert_eq!(&rules["agent"][agent]["permission"], permission, "{agent}");
        }
        let full = super::rules(PermissionMode::Full, Some(2)).unwrap();
        assert_eq!(full["permission"]["shell"], "allow");
        assert_eq!(full["permission"]["subagent"], "allow");
    }

    #[test]
    fn the_version_decides_how_models_are_listed() {
        assert_eq!(models_listing(Some(1)).format, Format::Lines);
        assert_eq!(models_listing(None).args, ["models", "--verbose"]);
        let two = models_listing(Some(2));
        assert_eq!(two.format, Format::Api);
        // Without `--standalone` it would start opencode's background service and leave it.
        assert!(two.args.contains(&"--standalone"), "{:?}", two.args);
    }

    #[test]
    fn an_export_sums_every_request_of_the_session() {
        // Abridged from `opencode export` of a 1.19.4 session: a turn of three requests.
        let export = br#"{"info": {"id": "ses_1"}, "messages": [
            {"info": {"role": "user", "id": "msg_1"}, "parts": [{"type": "text", "text": "go"}]},
            {"info": {"role": "assistant", "tokens": {"total": 13156, "input": 13040, "output": 27,
                "reasoning": 89, "cache": {"write": 0, "read": 0}}, "cost": 0}, "parts": []},
            {"info": {"role": "assistant", "tokens": {"total": 13199, "input": 372, "output": 27,
                "reasoning": 0, "cache": {"write": 0, "read": 12800}}}, "parts": []},
            {"info": {"role": "assistant", "tokens": {"total": 13221, "input": 413, "output": 8,
                "reasoning": 0, "cache": {"write": 5, "read": 12800}}}, "parts": []}]}"#;
        assert_eq!(
            exported_usage(export),
            Ok(TokenUsage {
                input_tokens: 13825,
                output_tokens: 151,
                cached_input_tokens: Some(25605)
            })
        );
        let empty = br#"{"messages": [{"info": {"role": "user"}}]}"#;
        assert_eq!(
            exported_usage(empty),
            Ok(TokenUsage { input_tokens: 0, output_tokens: 0, cached_input_tokens: None })
        );
        assert!(exported_usage(b"Error: session not found").is_err());
    }

    fn told(folders: Vec<AgentFolder>) -> Vec<(String, Option<String>, Option<u64>)> {
        folders.into_iter().map(|f| (f.path, f.name, f.last_used)).collect()
    }

    #[test]
    fn the_projects_the_api_prints_are_folders() {
        let output = r#"[{"id":"a","canonical":"/work/app","name":"App","vcs":"git",
            "time":{"created":1,"updated":2,"active":3},"sandboxes":[]},
            {"id":"b","canonical":"/work/lib","time":{"created":4},"sandboxes":[]}]
        "#;
        assert_eq!(
            told(listed_folders(output).unwrap()),
            [
                ("/work/app".into(), Some("App".into()), Some(3)),
                ("/work/lib".into(), None, Some(4)),
            ]
        );
        let error = listed_folders("Error: no such route").unwrap_err();
        assert!(!error.contains("route"), "{error}");
    }

    #[test]
    fn older_projects_are_read_from_their_files() {
        let home = qcc_plugin_testkit::DirHome::new();
        let dir = ".local/share/opencode/storage/project";
        home.write(
            &format!("{dir}/a.json"),
            r#"{"id":"a","worktree":"/work/app","time":{"created":1,"updated":2}}"#,
        );
        home.write(
            &format!("{dir}/b.json"),
            r#"{"id":"b","worktree":"/work/old","time":{"created":1,"archived":2}}"#,
        );
        home.write(&format!("{dir}/c.json"), "broken");
        assert_eq!(told(stored_folders(&home)), [("/work/app".into(), None, Some(2))]);
    }
}
