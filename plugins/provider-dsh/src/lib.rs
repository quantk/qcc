//! Agent Client Protocol provider for DeepSeek Harness (`dsh --profile acp`).
//!
//! Verified against dsh 0.3.0-rc.5 (the recordings in `fixtures/`). Every process is started with
//! a patch of the profile (`--patch`) that mounts `overlay.mjs`: the permission modes of qcc and
//! the choice of the signed-in account's model, which dsh's own settings and environment do not
//! give, and qcc's skills in the catalog of dsh's `skill` tool.

mod folders;

use qcc_acp::{Acp, Agent, Catalog, Dialect, Folders, Launch, Launched, Location, Place};
use qcc_plugin_sdk::READ_ONLY_COMMANDS;
use qcc_plugin_sdk::prelude::*;
use serde_json::{Value, json};

/// Where `dsh` looks for skills, what wins first; it runs no slash commands over ACP. Home
/// folders must be named in `home-files` in `plugin.toml`.
const DSH_CATALOG: Catalog = Catalog {
    skills: &[
        Location { place: Place::Project, path: ".dsh/skills" },
        Location { place: Place::Project, path: ".agents/skills" },
        Location { place: Place::Home, path: ".dsh/skills" },
        Location { place: Place::Home, path: ".agents/skills" },
    ],
    commands: &[],
    configs: &[],
    builtin: &[],
};

const DIALECT: Dialect = Dialect {
    launch,
    models_from_session: true,
    model_id,
    tool_call,
    explain,
    mcp_server,
    mcp_failure,
    whole_messages: true,
    loads_skill,
};

const AGENTS: &[Agent] = &[Agent {
    id: "dsh",
    name: "DeepSeek Harness",
    program: "dsh",
    args: &["--profile", "acp"],
    extra_args: None,
    version_args: None,
    models: None,
    permission_modes: &[
        PermissionMode::ReadOnly,
        PermissionMode::Ask,
        PermissionMode::AcceptEdits,
        PermissionMode::Full,
    ],
    permission_env: None,
    start_warning: None,
    session_mode: None,
    server_password_env: None,
    session_usage: None,
    fork: false,
    compact_command: None,
    untitled_prefix: None,
    icon: Some(include_str!("../icon.svg")),
    catalog: Some(&DSH_CATALOG),
    install: "npm install -g @deepseek-ai/dsh",
    url: Some("https://www.npmjs.com/package/@deepseek-ai/dsh"),
    folders: Some(&Folders { files: Some(folders::list), command: None }),
    live_output: false,
    dialect: DIALECT,
}];

/// The overlay's name of the mode. `default`: a resumed session keeps the knobs of an earlier
/// mode in its log, so it has to be put back to the user's settings.
fn mode_name(mode: Option<PermissionMode>, resume: bool) -> Result<&'static str, String> {
    Ok(match mode {
        Some(PermissionMode::ReadOnly) => "read-only",
        Some(PermissionMode::Ask) => "ask",
        Some(PermissionMode::AcceptEdits) => "accept-edits",
        Some(PermissionMode::Full) => "full",
        Some(PermissionMode::Auto) => {
            return Err("DeepSeek Harness has no automatic reviewer: pick another mode".into());
        }
        None if resume => "default",
        None => "",
    })
}

fn file_url(path: &str) -> String {
    let path = path.replace('\\', "/");
    let mut url = String::from("file://");
    if !path.starts_with('/') {
        url.push('/');
    }
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~/:".contains(&byte) {
            url.push(char::from(byte));
        } else {
            url.push_str(&format!("%{byte:02X}"));
        }
    }
    url
}

/// dsh takes names of words joined by single hyphens and needs a description; any other skill
/// stays in the list of the session context.
fn loads_skill(skill: &SkillRef) -> bool {
    !skill.description.is_empty()
        && skill.name.split('-').all(|word| {
            !word.is_empty() && word.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        })
}

/// The patch of the `acp` profile. The ACP bridge is held back until the overlay is up, so that
/// dsh serves no session without it.
fn patch(overlay: &str, listing: bool) -> String {
    let mut patch = format!(
        "# Written by qcc for every start of dsh.\n\
         - insert:\n    \
             - id: qcc\n      \
               name: '{}'\n\
         - id: acp\n  \
           inject: [acpAppStartup, qccPermissions]\n",
        file_url(overlay)
    );
    if listing {
        // The session that lists the models stays out of the user's history.
        patch.push_str(
            "- id: session-persistence-jsonl\n  \
               config:\n    \
                 root: !!js process.env.QCC_DSH_SCRATCH + '/sessions'\n\
             - id: session-projection-cache\n  \
               disabled: true\n",
        );
    }
    patch
}

fn environment(launch: &Launch<'_>, own: &str) -> Result<Vec<(String, String)>, String> {
    let scratch = if launch.listing { format!("{own}/listing") } else { String::new() };
    // Empty for a listing, which has no thread to ask about.
    let skills = if launch.listing {
        String::new()
    } else {
        let skill =
            |s: &SkillRef| json!({"name": s.name, "description": s.description, "path": s.path});
        Value::from_iter(launch.skills.iter().map(skill)).to_string()
    };
    let variables = [
        ("QCC_DSH_MODE", mode_name(launch.mode, launch.resume)?.to_owned()),
        ("QCC_DSH_LOOKING", json!(READ_ONLY_COMMANDS).to_string()),
        ("QCC_DSH_ROOTS", json!(launch.extra_dirs).to_string()),
        ("QCC_DSH_SCRATCH", scratch),
        ("QCC_DSH_SKILLS", skills),
    ];
    Ok(variables.map(|(name, value)| (name.to_owned(), value)).into())
}

fn launch(launch: &Launch<'_>) -> Result<Launched, String> {
    let overlay = own_files::write("overlay.mjs", include_str!("overlay.mjs"))?;
    let name = if launch.listing { "listing.patch.yml" } else { "session.patch.yml" };
    let file = own_files::write(name, &patch(&overlay, launch.listing))?;
    let own = overlay.rsplit_once(['/', '\\']).map_or(".", |(folder, _)| folder);
    Ok(Launched {
        args: vec!["--patch".into(), file],
        env: environment(launch, own)?,
        listing_cwd: Some(own.to_owned()),
    })
}

/// A value of the `model` option is the JSON of `[provider, model]`.
fn model_id(value: &str) -> String {
    serde_json::from_str::<[String; 2]>(value)
        .map_or_else(|_| value.to_owned(), |[provider, model]| format!("{provider}/{model}"))
}

/// The absolute form of a path as a tool names it, against the session's directory.
fn absolute(path: &str, cwd: &str) -> String {
    if path.starts_with('/') { path.to_owned() } else { format!("{cwd}/{path}") }
}

/// `apply_patch` names its files in the patch itself; the first one stands for the change.
fn patched(patch: &str) -> (Option<&str>, String) {
    let mut path = None;
    let mut diff = Vec::new();
    for line in patch.lines() {
        match line.strip_prefix("*** ") {
            Some(header) => {
                if let Some((_, file)) = header.split_once(" File: ") {
                    path = path.or(Some(file.trim()));
                }
            }
            None => diff.push(line),
        }
    }
    (path, diff.join("\n"))
}

/// Takes `[exit code: N]` off the end of a command's output; dsh reports such a command as
/// completed and says the code only there.
fn exit_note(call: &mut Value) {
    let mut code = None;
    for entry in call["content"].as_array_mut().into_iter().flatten() {
        let Some(text) = entry["content"]["text"].as_str() else { continue };
        let Some((output, note)) = text.trim_end().rsplit_once("[exit code: ") else { continue };
        let Some(number) = note.strip_suffix(']').and_then(|n| n.parse::<i64>().ok()) else {
            continue;
        };
        code = Some(number);
        entry["content"]["text"] = output.trim_end().into();
    }
    if let Some(code) = code {
        call["rawOutput"] = json!({"exitCode": code});
    }
}

/// dsh names every call by its tool and gives it the kind `other`.
fn tool_call(call: &mut Value, cwd: &str) {
    exit_note(call);
    let Some(name) = call["title"].as_str().map(str::to_owned) else { return };
    let input = &mut call["rawInput"];
    let file = input["file_path"].as_str().map(|path| absolute(path, cwd));
    let kind = match name.as_str() {
        "bash" => "execute",
        "read" | "read_image" => "read",
        "write" | "edit" => "edit",
        "apply_patch" => {
            if let Some((path, diff)) = input["input"].as_str().map(patched) {
                let path = path.map(|path| absolute(path, cwd));
                input["path"] = path.into();
                input["diff"] = diff.into();
            }
            "edit"
        }
        "grep" | "glob" => "search",
        "web_search" => {
            let queries: Vec<&str> = input["queries"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect();
            if !queries.is_empty() {
                input["query"] = queries.join("; ").into();
            }
            "search"
        }
        // Its steps are not sent over ACP: the call is all that is seen of it.
        "subagent" | "subagent_fork" => {
            if input.is_object() {
                input["subagent_type"] = name.as_str().into();
            }
            return;
        }
        _ => return,
    };
    if let Some(file) = file {
        input["path"] = file.into();
    }
    call["kind"] = kind.into();
}

fn explain(error: &str) -> Option<&'static str> {
    const SIGNED_OUT: [&str; 4] = [
        "no API key for provider route",
        "MISSING_CREDENTIAL",
        "ACCOUNT_SIGN_IN_REQUIRED",
        "Sign in to DeepSeek",
    ];
    SIGNED_OUT.iter().any(|sign| error.contains(sign)).then_some(
        "Sign DeepSeek Harness in: run `dsh web` and either sign in with your DeepSeek account or \
         save an API key (Settings → Models), or give qcc the key: \
         `qcc settings provider dsh --env DEEPSEEK_API_KEY=…`.",
    )
}

/// dsh starts only programs named by an absolute path.
fn mcp_server(server: &mut Value) {
    let Some(command) = server["command"].as_str().filter(|command| !command.starts_with('/'))
    else {
        return;
    };
    let mut args = vec![Value::from(command)];
    args.extend(server["args"].as_array().into_iter().flatten().cloned());
    server["command"] = "/usr/bin/env".into();
    server["args"] = args.into();
}

/// dsh names the server it could not reach, a long name shortened to its start and a hash.
fn mcp_failure(error: &str, server: &str) -> bool {
    let shown = match server.get(..20) {
        Some(start) if server.len() > 32 => format!("mcp-client({start}_"),
        _ => format!("mcp-client({server}):"),
    };
    error.contains(&shown)
}

struct DshPlugin(Acp);

impl Default for DshPlugin {
    fn default() -> Self {
        Self(Acp::new(AGENTS))
    }
}

impl Plugin for DshPlugin {
    fn providers(&mut self) -> Vec<&mut dyn Provider> {
        self.0.providers()
    }

    fn on_process(&mut self, event: ProcessEvent) {
        self.0.on_process(event);
    }

    fn on_timer(&mut self, timer: u64) {
        self.0.on_timer(timer);
    }
}

qcc_plugin_sdk::export_plugin!(DshPlugin);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_mode_has_its_name_in_the_overlay() {
        use PermissionMode::{AcceptEdits, Ask, Auto, Full, ReadOnly};
        for resume in [false, true] {
            assert_eq!(mode_name(Some(ReadOnly), resume), Ok("read-only"));
            assert_eq!(mode_name(Some(Ask), resume), Ok("ask"));
            assert_eq!(mode_name(Some(AcceptEdits), resume), Ok("accept-edits"));
            assert_eq!(mode_name(Some(Full), resume), Ok("full"));
            assert!(mode_name(Some(Auto), resume).is_err());
        }
        assert_eq!(mode_name(None, false), Ok(""));
        assert_eq!(mode_name(None, true), Ok("default"));
    }

    #[test]
    fn every_offered_mode_is_one_the_overlay_knows() {
        let overlay = include_str!("overlay.mjs");
        for mode in AGENTS[0].permission_modes {
            let name = mode_name(Some(*mode), false).unwrap();
            let key =
                if name.contains('-') { format!("'{name}': {{") } else { format!("{name}: {{") };
            assert!(overlay.contains(&key), "{name} has no knobs in the overlay");
        }
    }

    #[test]
    fn a_listing_keeps_its_session_out_of_the_history() {
        let session = patch("/data/plugin-data/provider-dsh/overlay.mjs", false);
        assert!(session.contains("name: 'file:///data/plugin-data/provider-dsh/overlay.mjs'"));
        assert!(!session.contains("session-persistence"));
        let listing = patch("/o.mjs", true);
        assert!(listing.contains("QCC_DSH_SCRATCH + '/sessions'"));
    }

    #[test]
    fn a_session_gets_its_skills_and_a_listing_none() {
        let skills = [SkillRef {
            name: "qcc-browser".into(),
            description: "Pages".into(),
            path: "/s/SKILL.md".into(),
        }];
        let told = |listing| {
            let launch =
                Launch { mode: None, resume: false, listing, extra_dirs: &[], skills: &skills };
            let env = environment(&launch, "/own").unwrap();
            env.into_iter().find(|(name, _)| name == "QCC_DSH_SKILLS").unwrap().1
        };
        let session: Value = serde_json::from_str(&told(false)).unwrap();
        assert_eq!(
            session,
            json!([{"name": "qcc-browser", "description": "Pages", "path": "/s/SKILL.md"}])
        );
        assert_eq!(told(true), "");
    }

    #[test]
    fn only_skills_dsh_can_name_go_to_its_tool() {
        let skill = |name: &str, description: &str| {
            loads_skill(&SkillRef {
                name: name.into(),
                description: description.into(),
                path: String::new(),
            })
        };
        assert!(skill("qcc-browser", "Pages"));
        assert!(!skill("two--hyphens", "x"));
        assert!(!skill("trailing-", "x"));
        assert!(!skill("quiet", ""));
    }

    #[test]
    fn a_path_becomes_a_url() {
        assert_eq!(file_url("/a b/c#'.mjs"), "file:///a%20b/c%23%27.mjs");
        assert_eq!(file_url(r"C:\q\o.mjs"), "file:///C:/q/o.mjs");
    }

    #[test]
    fn a_model_value_reads_as_provider_and_model() {
        assert_eq!(
            model_id(r#"["deepseek-account","deepseek-flash"]"#),
            "deepseek-account/deepseek-flash"
        );
        assert_eq!(model_id("plain"), "plain");
    }

    #[test]
    fn a_long_server_name_is_matched_by_its_start() {
        assert!(mcp_failure("mcp-client(docs): initial connection failed", "docs"));
        assert!(!mcp_failure("mcp-client(docs): initial connection failed", "doc"));
        let long = "a-very-long-name-of-a-server-indeed";
        assert!(mcp_failure("mcp-client(a-very-long-name-of-_2154fb6b): x", long));
    }

    #[test]
    fn a_patch_names_its_file_and_lines() {
        let (path, diff) =
            patched("*** Begin Patch\n*** Update File: a.rs\n@@\n-x\n+y\n*** End Patch");
        assert_eq!(path, Some("a.rs"));
        assert_eq!(diff, "@@\n-x\n+y");
    }
}
