//! Which agents there are to use, and which one a new thread gets when none is named.

use anyhow::bail;
use qcc_client::Client;
use qcc_client::protocol::methods::{AgentList, AgentListResult, AgentStatus, Empty};
use qcc_domain::ProviderId;

use crate::{out, print_json};

pub(crate) async fn list(client: &Client, json: bool) -> anyhow::Result<()> {
    let result = client.call::<AgentList>(Empty {}).await?;
    if json {
        return print_json(&result);
    }
    let width = |of: fn(&AgentStatus) -> usize| result.agents.iter().map(of).max().unwrap_or(0);
    let ids = width(|agent| agent.provider.as_str().len());
    for agent in &result.agents {
        let default = result.default_provider.as_ref() == Some(&agent.provider);
        let mut marks = Vec::new();
        if agent.choice.is_some() {
            marks.push("set");
        }
        if default {
            marks.push("default");
        }
        if agent.example {
            marks.push("example");
        }
        let place = match &agent.program {
            None => "runs no program".to_owned(),
            Some(program) => match &program.path {
                Some(path) => path.clone(),
                None => format!("not installed: {}", program.install),
            },
        };
        out(format!(
            "{:<ids$}  {:<3}  {:<15}  {place}",
            agent.provider.as_str(),
            if agent.enabled { "on" } else { "off" },
            marks.join(", "),
        ));
    }
    Ok(())
}

/// The agent for a new thread or automation that names none.
pub(crate) async fn default_provider(client: &Client) -> anyhow::Result<ProviderId> {
    let result = client.call::<AgentList>(Empty {}).await?;
    match result.default_provider {
        Some(provider) => Ok(provider),
        None => bail!("{}", nothing_to_use(&result)),
    }
}

/// Why no agent can be the default, and what to do about it.
fn nothing_to_use(result: &AgentListResult) -> String {
    let real = || result.agents.iter().filter(|agent| !agent.example);
    if real().any(|agent| agent.installed) {
        return "every installed agent is turned off: turn one on with \
                `qcc settings provider <ID> --enabled on`, or name one with --provider"
            .to_owned();
    }
    let ways: String = real()
        .filter_map(|agent| {
            let program = agent.program.as_ref()?;
            Some(format!("\n  {}: {}", agent.name, program.install))
        })
        .collect();
    if ways.is_empty() {
        return "no plugin provides an agent; see `qcc plugin list`".to_owned();
    }
    format!("no agent is installed. Install one, then run this again:{ways}")
}
