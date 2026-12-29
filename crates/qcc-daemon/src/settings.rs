use std::path::{Path, PathBuf};

use qcc_domain::McpTransport;
use qcc_protocol::methods::Settings;

use crate::user_file::UserFile;

/// A longer one is a mistake, such as a wrong file.
const PROMPT_MAX_CHARS: usize = 20_000;

/// The daemon's settings and the file they are kept in.
pub(crate) fn open(path: PathBuf) -> (UserFile<Settings>, Settings) {
    UserFile::open(path, parse)
}

/// What an older qcc wrote is brought up to date: an agent the user hid is one they
/// turned off.
fn parse(text: &str) -> serde_json::Result<Settings> {
    let mut value: serde_json::Value = serde_json::from_str(text)?;
    if let Some(providers) = value.get_mut("providers").and_then(|p| p.as_object_mut()) {
        for provider in providers.values_mut().filter_map(|p| p.as_object_mut()) {
            if provider.remove("hidden") == Some(true.into()) && !provider.contains_key("enabled") {
                provider.insert("enabled".into(), false.into());
            }
        }
    }
    if value.is_null() {
        return Ok(Settings::default());
    }
    serde_json::from_value(value)
}

pub(crate) fn check(settings: &Settings) -> Result<(), String> {
    if settings.reviews.prompt().chars().count() > PROMPT_MAX_CHARS {
        return Err(format!(
            "the prompt of a pre-review is longer than {PROMPT_MAX_CHARS} characters"
        ));
    }
    if let Some(dir) = settings.reviews.clones_dir.as_deref().map(Path::new) {
        // Paths in it are compared with others as they are written.
        let plain = !dir.components().any(|part| matches!(part, std::path::Component::ParentDir));
        if !dir.is_absolute() || !plain {
            return Err(format!(
                "the folder repositories are cloned into must be an absolute path without `..`, \
                 not {}",
                dir.display()
            ));
        }
        if dir.exists() && !dir.is_dir() {
            return Err(format!("{} is not a folder", dir.display()));
        }
    }
    for (name, path) in &settings.programs {
        if name.is_empty() || name.contains('/') {
            return Err(format!("{name:?} is not a program name"));
        }
        if !Path::new(path).is_absolute() {
            return Err(format!("the path of {name} must be absolute, not {path:?}"));
        }
    }
    for (provider, provider_settings) in &settings.providers {
        for name in provider_settings.env.keys() {
            check_variable(name).map_err(|error| format!("{error} ({provider})"))?;
        }
    }
    for (name, server) in &settings.mcp_servers {
        // Agents put the name into tool names and config keys (`mcp_servers.<name>`).
        let valid = !name.is_empty()
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
        if !valid {
            return Err(format!(
                "{name:?} is not an MCP server name: use letters, digits, `_` and `-`"
            ));
        }
        match &server.transport {
            McpTransport::Stdio { .. } if server.oauth.is_some() => {
                return Err(format!(
                    "the MCP server {name} is a program: only HTTP servers sign in"
                ));
            }
            McpTransport::Stdio { command, env, .. } => {
                if command.trim().is_empty() {
                    return Err(format!("the MCP server {name} has no command"));
                }
                for variable in env.keys() {
                    check_variable(variable)
                        .map_err(|error| format!("{error} (MCP server {name})"))?;
                }
            }
            McpTransport::Http { url, headers } => {
                if !(url.starts_with("http://") || url.starts_with("https://")) {
                    return Err(format!(
                        "the URL of the MCP server {name} must be http(s), not {url:?}"
                    ));
                }
                if let Some(header) = headers.keys().find(|header| {
                    header.is_empty() || !header.chars().all(|c| c.is_ascii_graphic() && c != ':')
                }) {
                    return Err(format!("{header:?} is not a header name (MCP server {name})"));
                }
                if let Some(secret) =
                    server.oauth.as_ref().and_then(|oauth| oauth.client_secret.as_deref())
                {
                    qcc_domain::check_secret_name(secret)
                        .map_err(|error| format!("{error} (MCP server {name})"))?;
                }
            }
        }
    }
    Ok(())
}

fn check_variable(name: &str) -> Result<(), String> {
    let valid = name.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if !valid {
        return Err(format!("{name:?} is not a variable name"));
    }
    // The loader's variables would let a setting change what runs.
    if name.starts_with("LD_") || name.starts_with("DYLD_") || name.starts_with("QCC_") {
        return Err(format!("{name} cannot be set for an agent"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use qcc_domain::ProviderId;
    use qcc_protocol::methods::{McpServerSettings, ProviderSettings};

    use super::*;

    #[test]
    fn an_agent_hidden_by_an_older_qcc_stays_turned_off() {
        let settings = parse(
            r#"{"default_provider": "codex", "providers": {
                "claude-code": {"hidden": true, "model": "opus"},
                "codex": {"hidden": false},
                "dsh": {"hidden": true, "enabled": true}
            }}"#,
        )
        .unwrap();
        let enabled = |id: &str| settings.providers[&ProviderId::new(id)].enabled;
        assert_eq!(enabled("claude-code"), Some(false));
        assert_eq!(enabled("codex"), None);
        assert_eq!(enabled("dsh"), Some(true));
        assert_eq!(
            settings.providers[&ProviderId::new("claude-code")].model.as_deref(),
            Some("opus")
        );
        assert_eq!(settings.default_provider, Some(ProviderId::new("codex")));
        assert!(parse("{ not json").is_err());
    }

    #[test]
    fn settings_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let (mut file, mut settings) = open(path.clone());
        assert_eq!(settings, Settings::default());
        settings.programs.insert("claude".into(), "/opt/claude".into());
        file.save(&settings).unwrap();
        assert_eq!(open(path).1, settings);
    }

    #[test]
    fn what_cannot_work_is_refused() {
        let with_env = |name: &str| {
            let mut settings = Settings::default();
            let mut provider = ProviderSettings::default();
            provider.env.insert(name.into(), "x".into());
            settings.providers.insert(ProviderId::new("codex"), provider);
            check(&settings)
        };
        assert!(with_env("OPENAI_API_KEY").is_ok());
        assert!(with_env("LD_PRELOAD").is_err());
        assert!(with_env("QCC_SOCKET").is_err());
        assert!(with_env("1BAD").is_err());

        let mut settings = Settings::default();
        settings.programs.insert("claude".into(), "relative/claude".into());
        assert!(check(&settings).is_err());
    }

    #[test]
    fn mcp_servers_that_cannot_work_are_refused() {
        let with_server = |name: &str, transport: McpTransport| {
            let mut settings = Settings::default();
            settings
                .mcp_servers
                .insert(name.into(), McpServerSettings { transport, oauth: None, disabled: false });
            check(&settings)
        };
        let stdio = |command: &str, env: &[&str]| McpTransport::Stdio {
            command: command.into(),
            args: Vec::new(),
            env: env.iter().map(|name| ((*name).to_owned(), "x".to_owned())).collect(),
        };
        let http = |url: &str, header: &str| McpTransport::Http {
            url: url.into(),
            headers: [(header.to_owned(), "x".to_owned())].into(),
        };
        assert!(with_server("docs_2-x", stdio("npx", &["API_KEY"])).is_ok());
        assert!(with_server("docs", http("https://example.com/mcp", "Authorization")).is_ok());
        assert!(with_server("my docs", stdio("npx", &[])).is_err());
        assert!(with_server("a.b", stdio("npx", &[])).is_err());
        assert!(with_server("docs", stdio(" ", &[])).is_err());
        assert!(with_server("docs", stdio("npx", &["LD_PRELOAD"])).is_err());
        assert!(with_server("docs", http("ftp://example.com", "X")).is_err());
        assert!(with_server("docs", http("https://example.com", "Bad: name")).is_err());
    }
}
