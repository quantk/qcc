//! Which agents are there to use: an agent is offered when the user turned it on, or,
//! having chosen nothing, when its program is found.

use qcc_domain::{AgentProgram, ProviderId, ProviderInfo};
use qcc_plugin_host::{PluginHandle, resolve_program};
use qcc_protocol::jsonrpc::{RpcError, codes};
use qcc_protocol::methods::{
    AGENTS_UPDATED, AgentListResult, AgentProgramStatus, AgentStatus, AgentsUpdatedNotification,
};

use super::{Core, notify};

impl Core {
    /// Looks for every agent's program now. Watchers hear of an answer that differs from the
    /// last one they could have heard of, so that a program one client found is news to all.
    pub(super) fn agent_list(&mut self) -> AgentListResult {
        let result = self.agents();
        if self.agents_told.as_ref() != Some(&result) {
            self.agents_told = Some(result.clone());
            self.watchers.retain(|watcher| {
                let subscription = watcher.subscription;
                let params = AgentsUpdatedNotification { subscription, result: result.clone() };
                notify(&watcher.out, AGENTS_UPDATED, params)
            });
        }
        result
    }

    /// After the settings or the plugins changed. Nothing is looked for when nobody watches.
    pub(super) fn agents_changed(&mut self) {
        if !self.watchers.is_empty() {
            self.agent_list();
        }
    }

    pub(super) fn agents(&self) -> AgentListResult {
        let agents: Vec<AgentStatus> =
            self.host.providers().map(|(plugin, info)| self.agent(plugin, info)).collect();
        let usable = |agent: &&AgentStatus| agent.enabled && agent.installed;
        let named = self.settings.default_provider.as_ref();
        let default_provider = agents
            .iter()
            .filter(usable)
            .find(|agent| Some(&agent.provider) == named)
            .or_else(|| agents.iter().filter(usable).find(|agent| !agent.example))
            .map(|agent| agent.provider.clone());
        AgentListResult { agents, default_provider }
    }

    fn agent(&self, plugin: &PluginHandle, info: &ProviderInfo) -> AgentStatus {
        let program = info.program.as_ref().map(|program| self.program_status(plugin, program));
        let installed = program.as_ref().is_none_or(|program| program.path.is_some());
        let choice = self.settings.providers.get(&info.id).and_then(|p| p.enabled);
        AgentStatus {
            provider: info.id.clone(),
            name: info.name.clone(),
            example: plugin.manifest().example,
            program,
            installed,
            choice,
            enabled: choice.unwrap_or(installed),
        }
    }

    fn program_status(&self, plugin: &PluginHandle, program: &AgentProgram) -> AgentProgramStatus {
        // Only a program the plugin may run is looked for: its word is no way to ask what
        // else the machine has.
        let found = if plugin.permissions().process.iter().any(|name| name == &program.name) {
            resolve_program(&program.name, &self.programs)
        } else {
            Err(format!("plugin {} may not run {:?}", plugin.id(), program.name))
        };
        let (path, error) = match found {
            Ok(path) => (Some(path.display().to_string()), None),
            Err(error) => (None, Some(error)),
        };
        AgentProgramStatus {
            name: program.name.clone(),
            path,
            error,
            install: program.install.clone(),
            url: program.url.clone(),
        }
    }

    /// Whether the agent's program is there, or why not and what to do about it. An agent no
    /// plugin provides passes: that is another error, told where the agent is looked up.
    pub(super) fn check_installed(&self, provider: &ProviderId) -> Result<(), RpcError> {
        let Some((plugin, info)) = self.host.provider(provider) else { return Ok(()) };
        let Some(program) = self.agent(plugin, info).program else { return Ok(()) };
        if program.path.is_some() {
            return Ok(());
        }
        Err(RpcError::new(
            codes::INVALID_PARAMS,
            format!(
                "{} is not installed: {}. Install it with `{}`, or say where the program is \
                 with `qcc settings program {} <path>`",
                info.name,
                program.error.unwrap_or_default(),
                program.install,
                program.name,
            ),
        ))
    }
}
