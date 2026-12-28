use serde::{Deserialize, Serialize};

/// What a plugin may do. In a manifest this is what the plugin *requests*; what it
/// gets is the intersection with what the user granted.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
pub struct Permissions {
    /// Hand deltas to the core. Only providers need it.
    pub deltas: bool,
    /// A private key-value store.
    pub kv: bool,
    pub timers: bool,
    /// Create, drive and read threads: orchestration.
    pub threads: bool,
    /// Offer skills (instructions) to every agent session.
    pub skills: bool,
    /// Hear of every turn that ends, in any thread.
    pub turn_events: bool,
    /// Leave comments on lines of threads' changes and read them.
    pub comments: bool,
    /// Read files in threads' working directories and in the plugin's own folder.
    pub files: bool,
    /// Folders under the user's home, relative to it (`.config/opencode`), whose
    /// files the plugin may read through `files` (which it needs as well).
    pub home_files: Vec<String>,
    /// Write files in the plugin's own data folder (`own-files`).
    pub own_files: bool,
    /// Files in the temporary folder that agents write their commands' output to, which the
    /// plugin may read as they grow (`output-files`): `agent-{uid}/*/tasks/*.output`, where
    /// `{uid}` is the user's id and `*` any part of one name.
    pub output_files: Vec<String>,
    /// Hear of every thread's changes (`thread-changed` events): what each agent
    /// does, and the start of what it says, across all threads.
    pub thread_events: bool,
    /// Show the user notifications on their desktop and paired devices.
    pub notifications: bool,
    /// Add text to the start of every agent session (`session-opening`).
    pub session_context: bool,
    /// Turn agents' own memory off in their sessions, keeping theirs in its place
    /// (`session-context.replaces-memory`).
    pub native_memory: bool,
    /// Ask what a folder or a thread's folder belongs to (`project-keys`).
    pub project_keys: bool,
    /// Read what agents keep in their own memory, through their providers
    /// (`agent-memory`).
    pub read_native_memory: bool,
    /// Turn speech into text for the app's voice input (`transcription` events):
    /// the plugin hears the user's recordings.
    pub transcription: bool,
    /// List changes to review (`review` events): the plugin is told which
    /// repositories the user works in and names what is fetched into them.
    pub reviews: bool,
    /// Tell qcc which folders the user worked in with the plugin's agents
    /// (`list-folders`).
    pub agent_folders: bool,
    /// Executables the plugin may run, matched exactly against `spawn`'s `program`.
    pub process: Vec<String>,
    /// Names of the user's secrets the plugin may read: exact (`GITLAB_TOKEN`) or a
    /// prefix ending in `*` (`GITLAB_*`).
    pub secrets: Vec<String>,
    /// Origins the plugin may send HTTP requests to: `https://gitlab.com`,
    /// `https://*.example.com`, `https://*`; with `:port` only that port.
    pub http: Vec<String>,
}

impl Permissions {
    pub fn intersect(&self, other: &Self) -> Self {
        Self {
            deltas: self.deltas && other.deltas,
            kv: self.kv && other.kv,
            timers: self.timers && other.timers,
            threads: self.threads && other.threads,
            skills: self.skills && other.skills,
            turn_events: self.turn_events && other.turn_events,
            comments: self.comments && other.comments,
            files: self.files && other.files,
            home_files: self
                .home_files
                .iter()
                .filter(|dir| other.home_files.contains(dir))
                .cloned()
                .collect(),
            own_files: self.own_files && other.own_files,
            output_files: self
                .output_files
                .iter()
                .filter(|pattern| other.output_files.contains(pattern))
                .cloned()
                .collect(),
            thread_events: self.thread_events && other.thread_events,
            notifications: self.notifications && other.notifications,
            session_context: self.session_context && other.session_context,
            native_memory: self.native_memory && other.native_memory,
            project_keys: self.project_keys && other.project_keys,
            read_native_memory: self.read_native_memory && other.read_native_memory,
            transcription: self.transcription && other.transcription,
            reviews: self.reviews && other.reviews,
            agent_folders: self.agent_folders && other.agent_folders,
            process: self.process.iter().filter(|p| other.process.contains(p)).cloned().collect(),
            secrets: self.secrets.iter().filter(|s| other.secrets.contains(s)).cloned().collect(),
            http: self.http.iter().filter(|o| other.http.contains(o)).cloned().collect(),
        }
    }

    /// Whether the `secrets` permission names `name`, exactly or by a prefix
    /// pattern. A bare `*` is not a pattern: a plugin names what it reads.
    pub fn allows_secret(&self, name: &str) -> bool {
        self.secrets.iter().any(|allowed| match allowed.strip_suffix('*') {
            Some(prefix) => !prefix.is_empty() && name.starts_with(prefix),
            None => allowed == name,
        })
    }

    /// Whether the `http` permission lets a request go to `scheme://host:port`.
    /// `host` is compared without case; `port` is the one the request uses.
    pub fn allows_origin(&self, scheme: &str, host: &str, port: u16) -> bool {
        let host = host.to_ascii_lowercase();
        self.http.iter().any(|allowed| {
            let Some((allowed_scheme, rest)) = allowed.split_once("://") else {
                return false;
            };
            if !allowed_scheme.eq_ignore_ascii_case(scheme) {
                return false;
            }
            let rest = rest.strip_suffix('/').unwrap_or(rest);
            let (allowed_host, allowed_port) = match rest.rsplit_once(':') {
                Some((host, port)) => match port.parse::<u16>() {
                    Ok(port) => (host, Some(port)),
                    Err(_) => return false,
                },
                None => (rest, None),
            };
            if allowed_port.is_some_and(|allowed| allowed != port) {
                return false;
            }
            let allowed_host = allowed_host.to_ascii_lowercase();
            match allowed_host.strip_prefix('*') {
                Some("") => true,
                Some(suffix) => suffix.starts_with('.') && host.ends_with(suffix),
                None => allowed_host == host,
            }
        })
    }

    /// Whether `path`, relative to the home folder, is inside one of the folders
    /// `home_files` names. The path is taken as written: one with `..` or an
    /// absolute one is never inside.
    pub fn allows_home_path(&self, path: &str) -> bool {
        use std::path::{Component, Path};
        let path = Path::new(path);
        if !path.components().all(|c| matches!(c, Component::Normal(_) | Component::CurDir)) {
            return false;
        }
        let path: std::path::PathBuf =
            path.components().filter(|c| matches!(c, Component::Normal(_))).collect();
        self.home_files.iter().any(|dir| {
            let dir = Path::new(dir);
            dir.components().all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
                && dir.components().next().is_some()
                && path.starts_with(dir)
        })
    }

    pub fn allows_process(&self, program: &str) -> bool {
        self.process.iter().any(|allowed| allowed == program)
    }
}

/// The user's side of the permission handshake.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Grant {
    /// Everything the manifest requests. For plugins shipped with the daemon.
    AllRequested,
    Only(Permissions),
}

impl Grant {
    pub fn effective(&self, requested: &Permissions) -> Permissions {
        match self {
            Self::AllRequested => requested.clone(),
            Self::Only(granted) => requested.intersect(granted),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn home_paths_stay_inside_the_named_folders() {
        let permissions = Permissions {
            home_files: vec![".config/opencode".into(), ".claude/skills".into()],
            ..Permissions::default()
        };
        for allowed in
            [".config/opencode", ".config/opencode/skills/x/SKILL.md", "./.claude/skills/a.md"]
        {
            assert!(permissions.allows_home_path(allowed), "{allowed}");
        }
        for refused in [
            ".config",
            ".config/opencode-other/x",
            ".config/opencode/../../.ssh/id_rsa",
            "/home/user/.config/opencode",
            ".ssh/id_rsa",
            "",
        ] {
            assert!(!permissions.allows_home_path(refused), "{refused}");
        }
        assert!(!Permissions::default().allows_home_path(".config/opencode"));
        // A grant narrows the folders like any other permission.
        let granted =
            Permissions { home_files: vec![".claude/skills".into()], ..Permissions::default() };
        assert_eq!(permissions.intersect(&granted).home_files, [".claude/skills"]);
    }

    #[test]
    fn secrets_are_named_exactly_or_by_a_prefix() {
        let permissions = Permissions {
            secrets: vec!["GITLAB_*".into(), "SENTRY_DSN".into(), "*".into()],
            ..Permissions::default()
        };
        for allowed in ["GITLAB_TOKEN", "GITLAB_WORK_TOKEN", "SENTRY_DSN"] {
            assert!(permissions.allows_secret(allowed), "{allowed}");
        }
        for refused in ["GITHUB_TOKEN", "GITLAB", "SENTRY_DSN_2", "OPENAI_API_KEY", ""] {
            assert!(!permissions.allows_secret(refused), "{refused}");
        }
        assert!(!Permissions::default().allows_secret("GITLAB_TOKEN"));
        let granted = Permissions { secrets: vec!["SENTRY_DSN".into()], ..Permissions::default() };
        assert!(!permissions.intersect(&granted).allows_secret("GITLAB_TOKEN"));
    }

    #[test]
    fn origins_match_by_scheme_host_and_port() {
        let permissions = Permissions {
            http: vec![
                "https://gitlab.com".into(),
                "https://*.example.com".into(),
                "http://localhost:8080".into(),
            ],
            ..Permissions::default()
        };
        for (scheme, host, port) in [
            ("https", "gitlab.com", 443),
            ("https", "GitLab.com", 8443),
            ("https", "git.example.com", 443),
            ("https", "a.b.example.com", 443),
            ("http", "localhost", 8080),
        ] {
            assert!(permissions.allows_origin(scheme, host, port), "{scheme}://{host}:{port}");
        }
        for (scheme, host, port) in [
            ("http", "gitlab.com", 80),
            ("https", "gitlab.com.evil.net", 443),
            ("https", "example.com", 443),
            ("https", "notexample.com", 443),
            ("http", "localhost", 8081),
            ("https", "localhost", 8080),
        ] {
            assert!(!permissions.allows_origin(scheme, host, port), "{scheme}://{host}:{port}");
        }
        let any = Permissions { http: vec!["https://*".into()], ..Permissions::default() };
        assert!(any.allows_origin("https", "gitlab.internal", 443));
        assert!(!any.allows_origin("http", "gitlab.internal", 80));
        assert!(!Permissions::default().allows_origin("https", "gitlab.com", 443));
    }
}
