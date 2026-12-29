use qcc_domain::{McpServer, Project, ProjectId, SettingField, ThreadId};
use qcc_plugin_host::{Contribution, PluginHandle, PluginRequest};
use qcc_protocol::jsonrpc::{RpcError, codes};
use qcc_protocol::methods::{
    Empty, PROJECTS_UPDATED, ProgramStatus, ProjectCreateParams, ProjectDeleteParams,
    ProjectResult, ProjectUpdateParams, ProjectsUpdatedNotification, ReviewSettings,
    SETTINGS_UPDATED, Settings, SettingsResult, SettingsSetParams, SettingsUpdatedNotification,
};

use super::{Core, notify, now_ms};
use crate::remote::values;
use crate::{projects, settings};

impl Core {
    /// A connection of a paired device is given no values of variables and headers,
    /// and what it sends back in their place is exchanged for them.
    pub(super) fn settings_result_for(&self, connection: u64) -> SettingsResult {
        let mut result = self.settings_result();
        if self.connection_devices.contains_key(&connection) {
            values::conceal(&mut result.settings);
        }
        result
    }

    pub(super) fn settings_set_from(
        &mut self,
        connection: u64,
        mut p: SettingsSetParams,
    ) -> Result<SettingsResult, RpcError> {
        if self.connection_devices.contains_key(&connection) {
            values::reveal(&mut p.settings, &self.settings)
                .map_err(|message| RpcError::new(codes::INVALID_PARAMS, message))?;
        }
        self.settings_set(p)?;
        Ok(self.settings_result_for(connection))
    }

    pub(super) fn settings_set(
        &mut self,
        p: SettingsSetParams,
    ) -> Result<SettingsResult, RpcError> {
        let SettingsSetParams { settings: mut next } = p;
        // Turning plugins on and off starts and stops them; that takes its own methods.
        next.disabled_plugins = self.settings.disabled_plugins.clone();
        next.setup_completed = self.settings.setup_completed;
        next.voice = self.settings.voice.clone();
        next.reviews.settle();
        settings::check(&next).map_err(|message| RpcError::new(codes::INVALID_PARAMS, message))?;
        self.check_plugin_settings(&mut next)?;
        let before = self.settings.plugins.clone();
        // The qcc MCP servers of every thread, to bring running sessions along with
        // a change of them.
        let mcp_before: Vec<(ThreadId, Vec<McpServer>)> = self
            .supervisor
            .threads()
            .filter(|thread| !thread.archived)
            .map(|thread| (thread.id.clone(), self.thread_mcp(&thread.id)))
            .collect();
        self.save_settings(next)?;
        self.mcp_sync();
        // Another program may offer other models.
        self.models.clear();
        let changed: Vec<String> = self
            .host
            .plugins()
            .iter()
            .map(|plugin| plugin.id().to_owned())
            .filter(|id| before.get(id) != self.settings.plugins.get(id))
            .collect();
        for plugin in changed {
            self.post_plugin_settings(&plugin);
        }
        for (id, servers) in mcp_before {
            self.mcp_changed(&id, &servers);
        }
        self.mcp_statuses_everywhere();
        self.agents_changed();
        Ok(self.settings_result())
    }

    /// The only way the settings change once the daemon runs: they are written, taken
    /// into use and told to every watcher, whichever client or method changed them.
    pub(super) fn save_settings(&mut self, next: Settings) -> Result<(), RpcError> {
        self.settings_file.save(&next).map_err(|error| {
            RpcError::new(codes::INTERNAL_ERROR, format!("cannot save the settings: {error}"))
        })?;
        self.programs.set(next.programs.iter().map(|(name, path)| (name.clone(), path.into())));
        self.settings = next;
        self.settings_changed();
        Ok(())
    }

    fn settings_changed(&mut self) {
        if self.watchers.is_empty() {
            return;
        }
        let result = self.settings_result();
        let mut concealed = result.clone();
        values::conceal(&mut concealed.settings);
        let devices = &self.connection_devices;
        self.watchers.retain(|watcher| {
            let subscription = watcher.subscription;
            let shown =
                if devices.contains_key(&watcher.connection) { &concealed } else { &result };
            let params = SettingsUpdatedNotification { subscription, result: shown.clone() };
            notify(&watcher.out, SETTINGS_UPDATED, params)
        });
    }

    /// The settings of a plugin that is loaded must be its own and fit them, and
    /// are kept in their normal form. Those of a plugin not loaded now are kept as
    /// they are, for when it is back.
    fn check_plugin_settings(&self, settings: &mut Settings) -> Result<(), RpcError> {
        let providers: Vec<String> =
            self.host.providers().map(|(_, info)| info.id.to_string()).collect();
        let providers: Vec<&str> = providers.iter().map(String::as_str).collect();
        for (id, values) in &mut settings.plugins {
            let Some(plugin) = self.host.plugin(id) else {
                continue;
            };
            let fields = setting_fields(plugin);
            for (name, value) in values {
                let field = fields.iter().find(|field| &field.id == name).ok_or_else(|| {
                    RpcError::new(
                        codes::INVALID_PARAMS,
                        format!("plugin {id} has no setting {name:?}"),
                    )
                })?;
                let secret_allowed = |name: &str| plugin.permissions().allows_secret(name);
                if let Some(problem) = field.problem(value, &providers, &secret_allowed) {
                    return Err(RpcError::new(codes::INVALID_PARAMS, format!("{id}: {problem}")));
                }
                *value = field.normalized(value);
            }
        }
        Ok(())
    }

    /// Tell a plugin its settings, defaults filled in. Nothing for a plugin without.
    pub(super) fn post_plugin_settings(&self, id: &str) {
        let Some(plugin) = self.host.plugin(id) else {
            return;
        };
        let fields = setting_fields(plugin);
        if fields.is_empty() {
            return;
        }
        let set = self.settings.plugins.get(id);
        let values = fields
            .iter()
            .filter_map(|field| {
                let value = set.and_then(|set| set.get(&field.id)).or(field.default.as_ref())?;
                Some((field.id.clone(), value.clone()))
            })
            .collect();
        if plugin.post(PluginRequest::Settings(values)).is_err() {
            tracing::warn!(plugin = id, "cannot tell the plugin its settings: it is gone");
        }
    }

    pub(super) fn settings_result(&self) -> SettingsResult {
        let mut programs: Vec<ProgramStatus> = Vec::new();
        for plugin in self.host.plugins() {
            for name in &plugin.permissions().process {
                match programs.iter_mut().find(|program| &program.name == name) {
                    Some(program) => program.plugins.push(plugin.id().to_owned()),
                    None => {
                        let (path, error) =
                            match qcc_plugin_host::resolve_program(name, &self.programs) {
                                Ok(path) => (Some(path.display().to_string()), None),
                                Err(error) => (None, Some(error)),
                            };
                        programs.push(ProgramStatus {
                            name: name.clone(),
                            plugins: vec![plugin.id().to_owned()],
                            path,
                            error,
                        });
                    }
                }
            }
        }
        programs.sort_by(|a, b| a.name.cmp(&b.name));
        SettingsResult {
            settings: self.settings.clone(),
            programs,
            prereview_prompt: ReviewSettings::DEFAULT_PROMPT.to_owned(),
            review_clones_dir: self.config.review_clones_dir().display().to_string(),
        }
    }

    pub(super) fn project(&self, id: &ProjectId) -> Result<&Project, RpcError> {
        self.projects.iter().find(|project| &project.id == id).ok_or_else(|| {
            RpcError::new(codes::INVALID_PARAMS, format!("project {id} does not exist"))
        })
    }

    pub(super) fn project_create(
        &mut self,
        p: ProjectCreateParams,
    ) -> Result<ProjectResult, RpcError> {
        let (name, folders) = projects::check(&p.name, &p.folders)
            .map_err(|message| RpcError::new(codes::INVALID_PARAMS, message))?;
        let project = Project {
            id: ProjectId(format!("prj_{}", uuid::Uuid::now_v7().simple())),
            name,
            folders,
            created_at: now_ms(),
            icon: projects::check_icon(p.icon)
                .map_err(|message| RpcError::new(codes::INVALID_PARAMS, message))?,
            color: p.color,
        };
        self.save_project(project.clone())?;
        Ok(ProjectResult { project })
    }

    pub(super) fn project_update(
        &mut self,
        p: ProjectUpdateParams,
    ) -> Result<ProjectResult, RpcError> {
        let current = self.project(&p.id)?.clone();
        let (name, folders) = projects::check(
            p.name.as_deref().unwrap_or(&current.name),
            p.folders.as_deref().unwrap_or(&current.folders),
        )
        .map_err(|message| RpcError::new(codes::INVALID_PARAMS, message))?;
        let icon = match p.icon {
            Some(icon) => projects::check_icon(icon)
                .map_err(|message| RpcError::new(codes::INVALID_PARAMS, message))?,
            None => current.icon.clone(),
        };
        let color = p.color.unwrap_or(current.color);
        let project = Project { name, folders, icon, color, ..current };
        self.save_project(project.clone())?;
        Ok(ProjectResult { project })
    }

    pub(super) fn project_delete(&mut self, p: ProjectDeleteParams) -> Result<Empty, RpcError> {
        self.project(&p.id)?;
        self.store
            .delete_project(&p.id)
            .map_err(|error| RpcError::new(codes::INTERNAL_ERROR, error.to_string()))?;
        self.projects.retain(|project| project.id != p.id);
        self.delete_project_secrets(&p.id);
        // Its threads stay, outside any project.
        let members: Vec<ThreadId> = self
            .supervisor
            .threads()
            .filter(|thread| thread.project.as_ref() == Some(&p.id))
            .map(|thread| thread.id.clone())
            .collect();
        let now = now_ms();
        for id in members {
            if let Ok(engine) = self.supervisor.engine(&id) {
                let events = engine.set_project(None, now);
                self.commit(events);
            }
        }
        self.projects_changed();
        Ok(Empty {})
    }

    /// Store a new or changed project, then let threads outside any project that
    /// work in one of its folders join it.
    pub(super) fn save_project(&mut self, project: Project) -> Result<(), RpcError> {
        self.store
            .save_project(&project)
            .map_err(|error| RpcError::new(codes::INTERNAL_ERROR, error.to_string()))?;
        match self.projects.iter_mut().find(|known| known.id == project.id) {
            Some(known) => *known = project.clone(),
            None => self.projects.push(project.clone()),
        }
        self.adopt_clones();
        let joining: Vec<ThreadId> = self
            .supervisor
            .threads()
            .filter(|thread| thread.project.is_none() && !thread.archived)
            .filter(|thread| {
                let dir = thread.environment.as_ref().map_or(&thread.cwd, |env| &env.source_dir);
                !self.is_disposable(dir)
                    && qcc_domain::project_of(&self.projects, dir).map(|found| &found.id)
                        == Some(&project.id)
            })
            .map(|thread| thread.id.clone())
            .collect();
        let now = now_ms();
        for id in joining {
            if let Ok(engine) = self.supervisor.engine(&id) {
                let events = engine.set_project(Some(project.id.clone()), now);
                self.commit(events);
            }
        }
        self.projects_changed();
        Ok(())
    }

    fn projects_changed(&mut self) {
        let projects = self.projects.clone();
        self.watchers.retain(|watcher| {
            let subscription = watcher.subscription;
            let params = ProjectsUpdatedNotification { subscription, projects: projects.clone() };
            notify(&watcher.out, PROJECTS_UPDATED, params)
        });
    }
}

fn setting_fields(plugin: &PluginHandle) -> Vec<SettingField> {
    plugin
        .contributions()
        .iter()
        .filter_map(|contribution| match contribution {
            Contribution::Setting(field) => Some(field.clone()),
            _ => None,
        })
        .collect()
}
