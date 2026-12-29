use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::Context;
use clap::Subcommand;
use qcc_client::Client;
use qcc_client::protocol::methods::{
    AgentList, AgentListResult, Empty, ProviderSettings, ReviewAgent, SettingsGet, SettingsResult,
    SettingsSet, SettingsSetParams, WorktreeCleanup,
};
use qcc_domain::{PermissionMode, ProviderId};

use crate::browser::or_stdin;
use crate::{absolute, out, print_json};

#[derive(Subcommand)]
pub(crate) enum SettingsCommand {
    /// Print the settings and which file each agent program is.
    Show,
    /// Run this file whenever a plugin runs the program NAME (`claude`, `codex`,
    /// `opencode`, `agy`, `agent`); without a path, go back to looking it up on PATH.
    Program { name: String, path: Option<PathBuf> },
    /// The agent new threads get when none is named; `none` to unset.
    DefaultProvider { provider: String },
    /// Whether a thread whose turn a usage limit cut off goes on by itself once the
    /// limit starts over (`on` or `off`). A thread can be set otherwise with
    /// `qcc thread auto-resume`.
    ResumeAfterLimit { state: String },
    /// Whether a thread an agent started with a prompt tells that agent when it
    /// finishes, with a message qcc sends the parent (`on` or `off`; on unless set
    /// off). `qcc thread spawn --notify/--no-notify` sets one thread otherwise.
    ReportChildren { state: String },
    /// How agents work on the changes you review.
    Reviews {
        /// The agent each new review starts with, for the pre-review and the questions;
        /// `default` for the one last picked in the app. Another agent than the one set
        /// starts at its own model and effort. Reviews started already keep theirs.
        #[arg(long, value_name = "AGENT")]
        provider: Option<String>,
        /// The model of that agent; `default` for the one its new threads get.
        #[arg(long)]
        model: Option<String>,
        /// The effort of that agent; `default` for the one its new threads get.
        #[arg(long, value_name = "LEVEL")]
        effort: Option<String>,
        /// The permission mode of new reviews and of every new question; an agent
        /// without it gets the nearest stricter one it has. `default` for `auto`.
        #[arg(long, value_name = "MODE")]
        permission_mode: Option<String>,
        /// What every agent is asked to do in a pre-review; `-` reads it from standard
        /// input, `default` goes back to qcc's own. qcc adds the change and the form of
        /// the answer to it. One that starts with a `/command` runs that command.
        #[arg(long, value_name = "TEXT")]
        prompt: Option<String>,
        /// Read the prompt from this file.
        #[arg(long, value_name = "PATH", conflicts_with = "prompt")]
        prompt_file: Option<PathBuf>,
        /// Whether a change is opened from the folder of a qcc project that has its
        /// repository (`on` or `off`; on unless set off). qcc clones the others itself.
        #[arg(long, value_name = "on|off")]
        use_projects: Option<String>,
        /// The folder repositories are cloned into; `default` for the one in qcc's data
        /// folder. Clones made before stay where they are and in use.
        #[arg(long, value_name = "PATH")]
        clones_dir: Option<PathBuf>,
        /// When the directory of a review is deleted and the review archived: `ended`, some
        /// time after its change is merged or closed (the default), or `never`.
        #[arg(long, value_name = "ended|never")]
        delete_worktrees: Option<String>,
        /// The days without a review after which a clone is deleted; `never`, or `default`
        /// for 30.
        #[arg(long, value_name = "DAYS")]
        delete_clones_after: Option<String>,
    },
    /// Defaults and environment of one agent's threads.
    Provider {
        provider: String,
        /// The model new threads get; `default` to unset.
        #[arg(long)]
        model: Option<String>,
        /// The effort new threads get; `default` to unset.
        #[arg(long, value_name = "LEVEL")]
        effort: Option<String>,
        /// The permission mode new threads get; `default` to unset.
        #[arg(long, value_name = "MODE")]
        permission_mode: Option<String>,
        /// A variable every session of this agent sees: NAME=VALUE. Repeatable.
        #[arg(long = "env", value_name = "NAME=VALUE")]
        env: Vec<String>,
        /// Stop setting this variable. Repeatable.
        #[arg(long = "unset-env", value_name = "NAME")]
        unset_env: Vec<String>,
        /// Whether the agent is offered for new threads: `on`, `off`, or `auto` to
        /// offer it exactly when its program is installed (`qcc provider list`).
        #[arg(long, value_name = "on|off|auto")]
        enabled: Option<String>,
    },
}

pub(crate) async fn run(
    client: &Client,
    command: SettingsCommand,
    json: bool,
) -> anyhow::Result<ExitCode> {
    let shown = client.call::<SettingsGet>(Empty {}).await?;
    let mut settings = shown.settings.clone();
    match command {
        SettingsCommand::Show => {
            if json {
                print_json(&shown)?;
                return Ok(ExitCode::SUCCESS);
            }
            let SettingsResult { settings, programs, review_clones_dir, .. } = shown;
            if let Some(provider) = &settings.default_provider {
                out(format!("default provider  {provider}"));
            }
            if settings.resume_after_limit {
                out("resume after a usage limit  on");
            }
            if !settings.reports_children() {
                out("report finished children  off");
            }
            out(format!("reviews  agent {}", agent_line(settings.reviews.agent.as_ref())));
            out(format!("reviews  permission mode {}", settings.reviews.mode().as_str()));
            let own = if settings.reviews.prompt.is_some() { "" } else { " (default)" };
            out(format!("reviews  pre-review prompt{own}"));
            for line in settings.reviews.prompt().lines() {
                out(format!("  {line}"));
            }
            let reviews = &settings.reviews;
            let projects = if reviews.uses_projects() { "on" } else { "off" };
            out(format!("reviews  repositories of projects  {projects}"));
            let dir = reviews.clones_dir.as_ref().unwrap_or(&review_clones_dir);
            out(format!("reviews  others are cloned into  {dir}"));
            let worktrees =
                if reviews.deletes_worktrees() { "when merged or closed" } else { "never" };
            out(format!("reviews  directories are deleted  {worktrees}"));
            let clones = reviews.clone_days().map(|days| format!("unused for {days} days"));
            let clones = clones.unwrap_or_else(|| "never".to_owned());
            out(format!("reviews  clones are deleted  {clones}"));
            for program in &programs {
                let at = match (&program.path, &program.error) {
                    (Some(path), _) => path.clone(),
                    (None, Some(error)) => format!("({error})"),
                    (None, None) => "(not found)".to_owned(),
                };
                let set =
                    if settings.programs.contains_key(&program.name) { "  (set)" } else { "" };
                out(format!("program  {:<10} {at}{set}", program.name));
            }
            for (provider, defaults) in &settings.providers {
                out(format!("provider {provider}"));
                if let Some(model) = &defaults.model {
                    out(format!("  model            {model}"));
                }
                if let Some(effort) = &defaults.effort {
                    out(format!("  effort           {effort}"));
                }
                if let Some(mode) = defaults.permission_mode {
                    out(format!("  permission mode  {}", mode.as_str()));
                }
                for name in defaults.env.keys() {
                    out(format!("  env              {name}"));
                }
                if let Some(enabled) = defaults.enabled {
                    out(format!("  enabled          {}", if enabled { "on" } else { "off" }));
                }
            }
            return Ok(ExitCode::SUCCESS);
        }
        SettingsCommand::Program { name, path } => match path {
            Some(path) => {
                settings.programs.insert(name, absolute(path)?);
            }
            None => {
                settings.programs.remove(&name);
            }
        },
        SettingsCommand::DefaultProvider { provider } => {
            settings.default_provider = (provider != "none").then(|| ProviderId::new(provider));
        }
        SettingsCommand::ResumeAfterLimit { state } => {
            settings.resume_after_limit = match state.as_str() {
                "on" => true,
                "off" => false,
                other => anyhow::bail!("{other:?} is not `on` or `off`"),
            };
        }
        SettingsCommand::ReportChildren { state } => {
            settings.report_children = match state.as_str() {
                "on" => None,
                "off" => Some(false),
                other => anyhow::bail!("{other:?} is not `on` or `off`"),
            };
        }
        SettingsCommand::Reviews {
            provider,
            model,
            effort,
            permission_mode,
            prompt,
            prompt_file,
            use_projects,
            clones_dir,
            delete_worktrees,
            delete_clones_after,
        } => {
            if let Some(provider) = provider {
                settings.reviews.agent = match provider.as_str() {
                    "default" => None,
                    _ => Some(review_agent(client, settings.reviews.agent, &provider).await?),
                };
            }
            if model.is_some() || effort.is_some() {
                let agent = settings.reviews.agent.as_mut().context(
                    "no agent is set for reviews, so its model and effort mean nothing: name it \
                     with --provider",
                )?;
                if let Some(model) = model {
                    agent.model = (model != "default").then_some(model);
                }
                if let Some(effort) = effort {
                    agent.effort = (effort != "default").then_some(effort);
                }
            }
            if let Some(mode) = permission_mode {
                settings.reviews.permission_mode = parse_mode(&mode)?;
            }
            let prompt = match (prompt, prompt_file) {
                (_, Some(path)) => Some(
                    std::fs::read_to_string(&path)
                        .with_context(|| format!("cannot read {}", path.display()))?,
                ),
                (Some(prompt), None) if prompt == "default" => Some(String::new()),
                (Some(prompt), None) => Some(or_stdin(prompt)?),
                (None, None) => None,
            };
            if let Some(prompt) = prompt {
                settings.reviews.prompt = Some(prompt.trim().to_owned());
            }
            if let Some(state) = use_projects {
                settings.reviews.use_projects = match state.as_str() {
                    "on" => None,
                    "off" => Some(false),
                    other => anyhow::bail!("{other:?} is not `on` or `off`"),
                };
            }
            if let Some(dir) = clones_dir {
                let own = (dir != Path::new("default")).then(|| absolute(dir)).transpose()?;
                settings.reviews.clones_dir = own;
            }
            if let Some(when) = delete_worktrees {
                settings.reviews.delete_worktrees = match when.as_str() {
                    "ended" => None,
                    "never" => Some(WorktreeCleanup::Never),
                    other => anyhow::bail!("{other:?} is not `ended` or `never`"),
                };
            }
            if let Some(days) = delete_clones_after {
                settings.reviews.delete_clones_after = match days.as_str() {
                    "default" => None,
                    "never" => Some(0),
                    days => match days.parse() {
                        Ok(days) if days > 0 => Some(days),
                        _ => {
                            anyhow::bail!("{days:?} is not a number of days, `never` or `default`")
                        }
                    },
                };
            }
        }
        SettingsCommand::Provider {
            provider,
            model,
            effort,
            permission_mode,
            env,
            unset_env,
            enabled,
        } => {
            let defaults = settings.providers.entry(ProviderId::new(provider)).or_default();
            if let Some(model) = model {
                defaults.model = (model != "default").then_some(model);
            }
            if let Some(effort) = effort {
                defaults.effort = (effort != "default").then_some(effort);
            }
            if let Some(mode) = permission_mode {
                defaults.permission_mode = parse_mode(&mode)?;
            }
            for pair in env {
                let (name, value) =
                    pair.split_once('=').with_context(|| format!("{pair:?} is not NAME=VALUE"))?;
                defaults.env.insert(name.to_owned(), value.to_owned());
            }
            for name in unset_env {
                defaults.env.remove(&name);
            }
            if let Some(enabled) = enabled {
                defaults.enabled = match enabled.as_str() {
                    "on" => Some(true),
                    "off" => Some(false),
                    "auto" => None,
                    other => anyhow::bail!("{other:?} is not `on`, `off` or `auto`"),
                };
            }
        }
    }
    settings.providers.retain(|_, defaults| *defaults != ProviderSettings::default());
    let result = client.call::<SettingsSet>(SettingsSetParams { settings }).await?;
    if json {
        print_json(&result)?;
    }
    Ok(ExitCode::SUCCESS)
}

fn agent_line(agent: Option<&ReviewAgent>) -> String {
    let Some(ReviewAgent { provider, model, effort }) = agent else {
        return "last picked (none is set)".to_owned();
    };
    let model = model.as_ref().map(|model| format!(", model {model}")).unwrap_or_default();
    let effort = effort.as_ref().map(|effort| format!(", effort {effort}")).unwrap_or_default();
    format!("{provider}{model}{effort}")
}

/// The agent named for reviews, with the model and effort it had there. One that cannot run
/// now is taken all the same, as it may be back, but not without a word.
async fn review_agent(
    client: &Client,
    before: Option<ReviewAgent>,
    provider: &str,
) -> anyhow::Result<ReviewAgent> {
    let AgentListResult { agents, .. } = client.call::<AgentList>(Empty {}).await?;
    let Some(agent) = agents.iter().find(|agent| agent.provider.as_str() == provider) else {
        let known: Vec<&str> = agents.iter().map(|agent| agent.provider.as_str()).collect();
        anyhow::bail!("{provider:?} is not an agent qcc has; it has {}", known.join(", "));
    };
    let why = match (agent.installed, agent.enabled) {
        (false, _) => Some("not installed"),
        (true, false) => Some("turned off in the settings of agents"),
        (true, true) => None,
    };
    if let Some(why) = why {
        eprintln!(
            "note: {} is {why}; until that changes, reviews start as if none were set",
            agent.name
        );
    }
    let same = before.filter(|before| before.provider == agent.provider);
    Ok(same.unwrap_or_else(|| ReviewAgent {
        provider: agent.provider.clone(),
        model: None,
        effort: None,
    }))
}

/// `None` for `default`.
fn parse_mode(mode: &str) -> anyhow::Result<Option<PermissionMode>> {
    match mode {
        "default" => Ok(None),
        mode => mode.parse().map(Some).map_err(anyhow::Error::msg),
    }
}
