//! The first run: the folders the user worked in with their agents, projects made of
//! them, and whether the setup that offers this is still due.

use qcc_domain::{AgentFolder, Project, ProjectId, ProviderId};
use qcc_plugin_host::{Outcome, PluginRequest, ProviderRequest};
use qcc_protocol::jsonrpc::{RpcError, codes};
use qcc_protocol::methods::{
    DiscoverError, ProjectDiscoverResult, ProjectImportParams, ProjectImportResult, SetupStatus,
};

use super::{Core, PROVIDER_QUERY_TIMEOUT, Responder, now_ms};
use crate::{discover, projects, settings};

impl Core {
    /// Asks every installed agent that can tell its folders, all at once; one that
    /// fails or hangs costs only its own.
    pub(super) fn project_discover(&mut self, responder: Responder) {
        let targets: Vec<_> = self
            .host
            .providers()
            .filter(|(plugin, info)| {
                info.capabilities.list_folders && plugin.permissions().agent_folders
            })
            .filter(|(_, info)| self.check_installed(&info.id).is_ok())
            .map(|(plugin, info)| (info.id.clone(), plugin.clone()))
            .collect();
        let places = discover::Places::new(self.config.home(), &self.config.data_dir);
        let projects = self.projects.clone();
        let now = now_ms();
        tokio::spawn(async move {
            let reads: Vec<_> = targets
                .into_iter()
                .map(|(provider, plugin)| {
                    tokio::spawn(async move {
                        let request = PluginRequest::Provider {
                            provider: provider.clone(),
                            request: ProviderRequest::ListFolders,
                        };
                        let result =
                            tokio::time::timeout(PROVIDER_QUERY_TIMEOUT, plugin.call(request));
                        let result: Result<Vec<AgentFolder>, String> = match result.await {
                            Ok(Ok(Outcome::Folders(folders))) => Ok(folders),
                            Ok(Ok(other)) => Err(format!("the provider answered with {other:?}")),
                            Ok(Err(error)) => Err(error.to_string()),
                            Err(_) => Err(format!(
                                "the provider did not list its folders within {} s",
                                PROVIDER_QUERY_TIMEOUT.as_secs()
                            )),
                        };
                        (provider, result)
                    })
                })
                .collect();
            let mut told: Vec<(ProviderId, Vec<AgentFolder>)> = Vec::new();
            let mut errors = Vec::new();
            for read in reads {
                match read.await {
                    Ok((provider, Ok(folders))) => told.push((provider, folders)),
                    Ok((provider, Err(message))) => {
                        errors.push(DiscoverError { provider, message });
                    }
                    Err(error) => tracing::warn!(%error, "listing an agent's folders failed"),
                }
            }
            let cleaned = tokio::task::spawn_blocking(move || {
                discover::folders(told, &places, &projects, now)
            });
            responder.reply(match cleaned.await {
                Ok(folders) => Ok(ProjectDiscoverResult { folders, errors }),
                Err(error) => Err(RpcError::new(codes::INTERNAL_ERROR, error.to_string())),
            });
        });
    }

    /// A project for each folder that is in none yet. Nothing is made unless every
    /// folder can be.
    pub(super) fn project_import(
        &mut self,
        p: ProjectImportParams,
    ) -> Result<ProjectImportResult, RpcError> {
        let invalid = |message| RpcError::new(codes::INVALID_PARAMS, message);
        let mut names: Vec<String> = self.projects.iter().map(|p| p.name.clone()).collect();
        let mut folders: Vec<String> =
            self.projects.iter().flat_map(|p| p.folders.iter().cloned()).collect();
        let mut made = Vec::new();
        for folder in p.folders {
            let base = std::path::Path::new(&folder.path).file_name();
            let wished = folder
                .name
                .as_deref()
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .or_else(|| base.and_then(|name| name.to_str()))
                .unwrap_or(&folder.path);
            let (name, checked) =
                projects::check(wished, std::slice::from_ref(&folder.path)).map_err(invalid)?;
            if checked.iter().all(|folder| folders.contains(folder)) {
                continue;
            }
            let name = discover::free_name(&name, &checked[0], &names);
            names.push(name.clone());
            folders.extend(checked.iter().cloned());
            made.push(Project {
                id: ProjectId(format!("prj_{}", uuid::Uuid::now_v7().simple())),
                name,
                folders: checked,
                created_at: now_ms(),
                icon: None,
                color: None,
            });
        }
        for project in &made {
            self.save_project(project.clone())?;
        }
        Ok(ProjectImportResult { projects: made })
    }

    /// Whether the user has anything yet. Threads that plugins keep for themselves
    /// are not theirs.
    fn has_work(&self) -> bool {
        !self.projects.is_empty() || self.supervisor.threads().any(|thread| !thread.hidden)
    }

    pub(super) fn setup_status(&self) -> SetupStatus {
        let completed = self.settings.setup_completed;
        SetupStatus { completed, pending: !completed && !self.has_work() }
    }

    pub(super) fn setup_complete(&mut self) -> Result<SetupStatus, RpcError> {
        if !self.settings.setup_completed {
            let mut next = self.settings.clone();
            next.setup_completed = true;
            settings::save(&self.config.settings(), &next).map_err(|error| {
                RpcError::new(codes::INTERNAL_ERROR, format!("cannot save the settings: {error}"))
            })?;
            self.settings = next;
        }
        Ok(self.setup_status())
    }

    /// Someone who used qcc before there was a setup is past it, whatever they delete
    /// later.
    pub(super) fn settle_setup(&mut self) {
        if !self.settings.setup_completed
            && self.has_work()
            && let Err(error) = self.setup_complete()
        {
            tracing::warn!(error = error.message, "cannot mark the setup as done");
        }
    }
}
