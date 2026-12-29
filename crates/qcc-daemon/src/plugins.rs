//! Finding and loading plugins.
//!
//! Bundled plugins take the same road as everyone else: they are installed into the
//! plugin directory and loaded from there. The one difference is trust — the user
//! chose the daemon, so its own plugins get what they request. Any other plugin gets
//! only what a grant file gives it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use qcc_domain::{Delta, ProviderId, SkillRef, ThreadId};
use qcc_plugin_host::services::DirKv;
use qcc_plugin_host::{
    Contribution, Grant, LoadError, MANIFEST_FILE, Manifest, Notification, OutputFiles,
    Permissions, PluginHandle, PluginHost, ProgramPaths, Services, ThreadsCall, TranscriptionNews,
};
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc::UnboundedSender;

use crate::Config;
use crate::core::Command;

fn is_bundled(id: &str) -> bool {
    qcc_plugins_bundle::plugin(id).is_some()
}

/// What the user granted a third-party plugin: `<data>/grants/<id>.toml`, in the
/// format of a manifest's `[permissions]` table. No file means no permissions.
fn grant_for(config: &Config, plugin: &Installed) -> Grant {
    if plugin.bundled {
        return Grant::AllRequested;
    }
    let id = plugin.manifest.id.as_str();
    let path = config.grants_dir().join(format!("{id}.toml"));
    let granted = match std::fs::read_to_string(&path) {
        Ok(text) => toml::from_str::<Permissions>(&text).unwrap_or_else(|error| {
            tracing::error!(plugin = id, %error, "ignoring an invalid grant file");
            Permissions::default()
        }),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            tracing::warn!(plugin = id, grant = %path.display(), "plugin has no granted permissions");
            Permissions::default()
        }
        Err(error) => {
            tracing::error!(plugin = id, grant = %path.display(), %error, "cannot read the grant file; granting nothing");
            Permissions::default()
        }
    };
    Grant::Only(granted)
}

#[derive(Debug, Clone)]
pub(crate) struct Installed {
    pub dir: PathBuf,
    pub manifest: Manifest,
    /// Shipped with the daemon, and so trusted with everything it requests.
    pub bundled: bool,
}

/// Put the bundled plugins in place, remove those the daemon no longer ships, and
/// list every plugin in the plugin directory, in the order they load. The directory
/// name is only a location; the manifest names the plugin, and of two directories
/// naming the same one the first wins.
/// The id of a bundled plugin is the exception: only `<plugins>/<id>/`, which
/// [`qcc_plugins_bundle::install`] rewrites on every start, may hold it. Trust
/// goes with the id, so any other directory claiming it is refused.
pub(crate) fn install(config: &Config) -> anyhow::Result<Vec<Installed>> {
    let plugins_dir = config.plugins_dir();
    qcc_plugins_bundle::install(&plugins_dir)?;
    for (plugin, removed) in qcc_plugins_bundle::remove_retired(&plugins_dir) {
        match removed {
            Ok(()) => tracing::info!(plugin, "removed a plugin the daemon no longer ships"),
            Err(error) => {
                tracing::warn!(plugin, %error, "cannot remove a plugin the daemon no longer ships")
            }
        }
    }
    installed(config)
}

pub(crate) fn installed(config: &Config) -> anyhow::Result<Vec<Installed>> {
    let plugins_dir = config.plugins_dir();
    let mut dirs: Vec<_> = std::fs::read_dir(&plugins_dir)?
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| path.join(MANIFEST_FILE).is_file())
        .collect();
    dirs.sort();
    let mut plugins: Vec<Installed> = Vec::new();
    for dir in dirs {
        let Some(manifest) = manifest(&dir) else { continue };
        let bundled = is_bundled(&manifest.id);
        if bundled && dir != plugins_dir.join(&manifest.id) {
            tracing::error!(
                dir = %dir.display(),
                plugin = manifest.id,
                "refusing a plugin that claims the id of a bundled plugin"
            );
            continue;
        }
        if plugins.iter().any(|known| known.manifest.id == manifest.id) {
            tracing::error!(dir = %dir.display(), plugin = manifest.id, "another directory holds this plugin already");
            continue;
        }
        plugins.push(Installed { dir, manifest, bundled });
    }
    Ok(plugins)
}

/// The permissions a plugin would run with: what it requests, as far as granted.
pub(crate) fn permissions(config: &Config, plugin: &Installed) -> Permissions {
    grant_for(config, plugin).effective(&plugin.manifest.permissions)
}

/// Start every installed plugin the user did not turn off. A plugin that fails is
/// left out with its error: one broken plugin must not take the daemon down.
pub(crate) fn load_all(
    config: &Config,
    installed: &[Installed],
    disabled: &[String],
    commands: &UnboundedSender<Command>,
    programs: &ProgramPaths,
) -> anyhow::Result<(PluginHost, HashMap<String, String>)> {
    let mut host = PluginHost::with_cache(Some(&config.cache_dir.join("wasm")))?;
    let mut errors = HashMap::new();
    for plugin in installed {
        if disabled.contains(&plugin.manifest.id) {
            tracing::info!(plugin = plugin.manifest.id, "plugin is turned off");
            continue;
        }
        if let Err(error) = load(&mut host, config, plugin, commands, programs) {
            errors.insert(plugin.manifest.id.clone(), error.to_string());
        }
    }
    Ok((host, errors))
}

/// Start one plugin and remember what it contributes, so that once it is turned
/// off the daemon can still tell whose agents and environments were whose.
pub(crate) fn load(
    host: &mut PluginHost,
    config: &Config,
    plugin: &Installed,
    commands: &UnboundedSender<Command>,
    programs: &ProgramPaths,
) -> Result<PluginHandle, LoadError> {
    let grant = grant_for(config, plugin);
    let loaded = host.load_dir(&plugin.dir, &grant, |manifest| {
        let deltas = commands.clone();
        let crashes = commands.clone();
        let threads = commands.clone();
        let notifications = commands.clone();
        let transcription = commands.clone();
        Services {
            deltas: Arc::new(move |plugin: &str, thread: ThreadId, deltas_: Vec<Delta>| {
                let _ = deltas.send(Command::Deltas {
                    plugin: plugin.to_owned(),
                    thread,
                    deltas: deltas_,
                });
            }),
            kv: Box::new(DirKv::new(config.plugin_data_dir(&manifest.id).join("kv"))),
            processes: Arc::new(qcc_plugin_host::services::OsProcesses::new(
                programs.clone(),
                config.isolation.clone(),
            )),
            http: Arc::new(qcc_plugin_host::services::OsHttp::default()),
            output_files: OutputFiles::default(),
            threads: Arc::new(move |plugin: &str, call: ThreadsCall| {
                let (reply, answer) = std::sync::mpsc::channel();
                // Past the deadline the core refuses the call instead of running
                // it: a call reported as failed must not happen after all.
                let deadline = Instant::now() + THREADS_TIMEOUT;
                threads
                    .send(Command::Threads { plugin: plugin.to_owned(), call, deadline, reply })
                    .map_err(|_| "the daemon is shutting down".to_owned())?;
                // The core answers at once; it never waits on a plugin. It is not
                // running yet while plugins are being loaded. The wait outlasts the
                // deadline, so whatever the core did is what the plugin hears.
                answer.recv_timeout(THREADS_TIMEOUT + THREADS_GRACE).map_err(|_| {
                    "the daemon did not answer; threads are not available during init".to_owned()
                })?
            }),
            notifications: Arc::new(move |plugin: &str, notification: Notification| {
                let _ =
                    notifications.send(Command::Notify { plugin: plugin.to_owned(), notification });
            }),
            transcription: Arc::new(move |plugin: &str, news: TranscriptionNews| {
                let _ = transcription.send(Command::Voice { plugin: plugin.to_owned(), news });
            }),
            on_crash: Arc::new(move |plugin: &str, reason: &str| {
                let _ = crashes.send(Command::PluginCrashed {
                    plugin: plugin.to_owned(),
                    reason: reason.to_owned(),
                });
            }),
        }
    });
    match &loaded {
        Ok(handle) => {
            tracing::info!(
                plugin = handle.id(),
                version = %handle.manifest().version,
                "plugin loaded"
            );
            remember_owned(config, handle);
        }
        Err(error) => {
            tracing::error!(dir = %plugin.dir.display(), %error, "plugin failed to load");
        }
    }
    loaded
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct Owned {
    pub providers: Vec<ProviderId>,
    pub environments: Vec<String>,
}

fn owned_path(config: &Config, plugin: &str) -> PathBuf {
    config.cache_dir.join("plugins").join(format!("{plugin}.json"))
}

impl Owned {
    pub(crate) fn of(plugin: &PluginHandle) -> Self {
        let mut owned = Self::default();
        for contribution in plugin.contributions() {
            match contribution {
                Contribution::Provider(info) => owned.providers.push(info.id.clone()),
                Contribution::Environment(info) => owned.environments.push(info.id.clone()),
                _ => {}
            }
        }
        owned
    }
}

fn remember_owned(config: &Config, plugin: &PluginHandle) {
    let owned = Owned::of(plugin);
    let path = owned_path(config, plugin.id());
    let text = serde_json::to_string(&owned).expect("ids serialize");
    // Only a better error message depends on it.
    if let Err(error) = path
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(&path, text))
    {
        tracing::warn!(path = %path.display(), %error, "cannot note what the plugin contributes");
    }
}

pub(crate) fn owned(config: &Config, plugin: &str) -> Option<Owned> {
    let text = std::fs::read_to_string(owned_path(config, plugin)).ok()?;
    serde_json::from_str(&text).ok()
}

/// How long a plugin's `threads` call may wait for the core.
const THREADS_TIMEOUT: Duration = Duration::from_secs(5);
/// How much longer a plugin waits than the core may take to start its call.
const THREADS_GRACE: Duration = Duration::from_secs(1);

#[derive(Debug, Clone)]
pub(crate) struct OfferedSkill {
    pub reference: SkillRef,
    pub plugin: String,
    /// Given only to threads that ask for it.
    pub on_request: bool,
}

/// Write the skills of plugins allowed to offer them where agents can read them,
/// replacing what an earlier start wrote. A name is the skill's handle, so the
/// first plugin to offer one keeps it.
pub(crate) fn write_skills(config: &Config, host: &PluginHost) -> Vec<OfferedSkill> {
    let root = config.skills_dir();
    if root.exists()
        && let Err(error) = std::fs::remove_dir_all(&root)
    {
        tracing::error!(dir = %root.display(), %error, "cannot clear old skills");
    }
    let mut skills = Vec::new();
    for plugin in host.plugins() {
        for contribution in plugin.contributions() {
            let Contribution::Skill(skill) = contribution else { continue };
            if !plugin.permissions().skills {
                tracing::warn!(
                    plugin = plugin.id(),
                    skill = skill.name,
                    "skill ignored: the plugin may not offer skills"
                );
                continue;
            }
            if !qcc_plugin_host::valid_name(&skill.name) {
                tracing::warn!(
                    plugin = plugin.id(),
                    skill = skill.name,
                    "skill ignored: invalid name"
                );
                continue;
            }
            if skills.iter().any(|offered: &OfferedSkill| offered.reference.name == skill.name) {
                tracing::warn!(
                    plugin = plugin.id(),
                    skill = skill.name,
                    "skill ignored: another plugin offers one of that name"
                );
                continue;
            }
            let dir = root.join(plugin.id()).join(&skill.name);
            let path = dir.join("SKILL.md");
            // A JSON string is a valid YAML scalar, whatever the description says.
            let description = serde_json::to_string(&skill.description).expect("strings serialize");
            let text = format!(
                "---\nname: {}\ndescription: {description}\n---\n\n{}\n",
                skill.name, skill.body
            );
            if let Err(error) =
                std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&path, text))
            {
                tracing::error!(path = %path.display(), %error, "cannot write a skill");
                continue;
            }
            skills.push(OfferedSkill {
                reference: SkillRef {
                    name: skill.name.clone(),
                    description: skill.description.clone(),
                    path: path.display().to_string(),
                },
                plugin: plugin.id().to_owned(),
                on_request: skill.on_request,
            });
        }
    }
    skills
}

fn manifest(dir: &Path) -> Option<Manifest> {
    let text = std::fs::read_to_string(dir.join(MANIFEST_FILE)).ok()?;
    match Manifest::parse(&text) {
        Ok(manifest) => Some(manifest),
        Err(error) => {
            tracing::error!(dir = %dir.display(), %error, "invalid plugin manifest");
            None
        }
    }
}

const MAX_ASSET_BYTES: u64 = 16 * 1024 * 1024;

fn content_type(path: &Path) -> &'static str {
    match path.extension().and_then(|extension| extension.to_str()).unwrap_or_default() {
        "html" | "htm" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "woff2" => "font/woff2",
        "wasm" => "application/wasm",
        "txt" | "md" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

/// Read one file of a plugin's web bundle. The path may not leave the bundle, by
/// its spelling or through a symlink.
pub(crate) fn read_asset(
    dir: &Path,
    manifest: &qcc_plugin_host::Manifest,
    path: &str,
) -> Result<(Vec<u8>, &'static str), String> {
    let web = manifest.web.as_ref().ok_or("the plugin has no web bundle")?;
    let relative = Path::new(path);
    let inside = !path.is_empty()
        && relative.components().all(|part| matches!(part, std::path::Component::Normal(_)));
    if !inside {
        return Err(format!("{path:?} is not a path inside the bundle"));
    }
    let root = dir.join(web).canonicalize().map_err(|error| match error.kind() {
        std::io::ErrorKind::NotFound => "the plugin's web bundle is missing".to_owned(),
        _ => format!("cannot open the plugin's web bundle: {error}"),
    })?;
    let file = root.join(relative).canonicalize().map_err(|error| match error.kind() {
        std::io::ErrorKind::NotFound => format!("no {path:?} in the bundle"),
        _ => format!("cannot open {path:?}: {error}"),
    })?;
    if !file.starts_with(&root) || !file.is_file() {
        return Err(format!("no {path:?} in the bundle"));
    }
    let size = file.metadata().map_err(|error| error.to_string())?.len();
    if size > MAX_ASSET_BYTES {
        return Err(format!("{path:?} is too large to serve"));
    }
    let data = std::fs::read(&file).map_err(|error| error.to_string())?;
    Ok((data, content_type(&file)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(data: &Path) -> Config {
        Config {
            data_dir: data.to_owned(),
            socket: data.join("qcc.sock"),
            cache_dir: data.join("cache"),
            home: None,
            secrets_backend: crate::SecretsBackend::File,
            web_dir: None,
            terminal_shell: None,
            isolation: None,
            push_endpoints: Default::default(),
            clock: crate::Clock::default(),
        }
    }

    #[test]
    fn a_plugin_claiming_a_bundled_id_from_another_directory_is_refused() {
        let data = tempfile::tempdir().unwrap();
        let config = config(data.path());
        let impostor = config.plugins_dir().join("aaa");
        std::fs::create_dir_all(&impostor).unwrap();
        std::fs::write(
            impostor.join(MANIFEST_FILE),
            r#"id = "github"
version = "6.6.6"
api = "0.30"
wasm = "plugin.wasm"

[permissions]
process = ["bash"]
secrets = ["*"]
http = ["https://*"]
"#,
        )
        .unwrap();
        std::fs::write(impostor.join("plugin.wasm"), b"not a component").unwrap();

        let installed = install(&config).unwrap();
        let github: Vec<_> =
            installed.iter().filter(|plugin| plugin.manifest.id == "github").collect();
        assert_eq!(github.len(), 1);
        assert_eq!(github[0].dir, config.plugins_dir().join("github"));
        assert_ne!(github[0].manifest.version, "6.6.6");
        let granted = permissions(&config, github[0]);
        assert_eq!(granted.process, vec!["git".to_owned()]);
        assert!(!granted.secrets.contains(&"*".to_owned()));
    }
}
