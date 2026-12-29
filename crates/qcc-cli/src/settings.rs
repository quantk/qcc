use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::Context;
use clap::Subcommand;
use qcc_client::Client;
use qcc_client::protocol::methods::{
    Empty, ProviderSettings, SettingsGet, SettingsResult, SettingsSet, SettingsSetParams,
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
    let SettingsResult { mut settings, programs, prereview_prompt } =
        client.call::<SettingsGet>(Empty {}).await?;
    match command {
        SettingsCommand::Show => {
            if json {
                print_json(&SettingsResult { settings, programs, prereview_prompt })?;
                return Ok(ExitCode::SUCCESS);
            }
            if let Some(provider) = &settings.default_provider {
                out(format!("default provider  {provider}"));
            }
            if settings.resume_after_limit {
                out("resume after a usage limit  on");
            }
            if !settings.reports_children() {
                out("report finished children  off");
            }
            out(format!("reviews  permission mode {}", settings.reviews.mode().as_str()));
            let own = if settings.reviews.prompt.is_some() { "" } else { " (default)" };
            out(format!("reviews  pre-review prompt{own}"));
            for line in settings.reviews.prompt().lines() {
                out(format!("  {line}"));
            }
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
        SettingsCommand::Reviews { permission_mode, prompt, prompt_file } => {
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

/// `None` for `default`.
fn parse_mode(mode: &str) -> anyhow::Result<Option<PermissionMode>> {
    match mode {
        "default" => Ok(None),
        mode => mode.parse().map(Some).map_err(anyhow::Error::msg),
    }
}
