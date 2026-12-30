use base64::Engine as _;
use qcc_domain::{Thread, ThreadState};
use qcc_plugin_host::UiRequest;
use qcc_protocol::jsonrpc::{RpcError, codes};
use qcc_protocol::methods::{
    AgentList, AttentionSet, AutomationCreate, AutomationDelete, AutomationList, AutomationRunNow,
    AutomationRuns, AutomationSetEnabled, AutomationUpdate, BrowserAnswer, BrowserHost, BrowserRun,
    CommandList, CommandRun, CommentAdd, CommentDelete, CommentList, CommentResolve, DaemonStatus,
    DaemonStatusResult, DesktopGet, DesktopPublish, DesktopSet, Empty, InteractionResolve,
    McpEndpoint, McpLogin, McpLoginFinish, McpLogout, McpProbe, McpStatus, PluginDisable,
    PluginEnable, PluginList, ProjectCreate, ProjectDelete, ProjectDiscover, ProjectImport,
    ProjectList, ProjectListResult, ProjectUpdate, ProviderCommands, ProviderModels,
    ProviderRateLimits, ProviderSkills, PushStatus, PushSubscribe, PushUnsubscribe,
    ReviewApprovalGet, ReviewApprove, ReviewAsk, ReviewBeginComment, ReviewBegun, ReviewCheck,
    ReviewCheckComment, ReviewCleanup, ReviewClones, ReviewDeleteQuestion, ReviewDiscussionsGet,
    ReviewDraftComment, ReviewEditComment, ReviewEndPrompt, ReviewFind, ReviewGet, ReviewLinesUrl,
    ReviewLinkComment, ReviewList, ReviewPrereview, ReviewPutCommentAside, ReviewResolve,
    ReviewRestoreComment, ReviewRewriteComment, ReviewSee, ReviewSendComment,
    ReviewSetFindingDismissed, ReviewSetFindingsHidden, ReviewSetQuestionDone, ReviewSetSeverity,
    ReviewSetViewed, ReviewStart, ReviewStopCheck, ReviewStopClone, ReviewStopComment,
    ReviewSubmit, ReviewTakeBackApproval, ReviewUpdate, ReviewWritePrompt, SecretAnswer, SecretAsk,
    SecretDelete, SecretList, SecretReveal, SecretSet, SettingsGet, SettingsSet, SetupComplete,
    SetupGet, SkillList, SkillRead, ThreadArchive, ThreadAttachment, ThreadCancelResume,
    ThreadChanges, ThreadCompact, ThreadDeliver, ThreadDiff, ThreadEvents, ThreadFileLink,
    ThreadFork, ThreadGet, ThreadGetParams, ThreadIsolate, ThreadItemOutput, ThreadList,
    ThreadListArchived, ThreadListArchivedParams, ThreadListDir, ThreadListParams,
    ThreadListResult, ThreadPaths, ThreadReadFile, ThreadReadFileRange, ThreadRename,
    ThreadReportStopped, ThreadReset, ThreadRewind, ThreadRewindPreview, ThreadSearch, ThreadSend,
    ThreadSetAgent, ThreadSetAutoResume, ThreadSetMcp, ThreadSetMode, ThreadSetParent,
    ThreadSetProject, ThreadSetSkill, ThreadSpawn, ThreadStat, ThreadStop, ThreadStopTask,
    ThreadTurns, ThreadUnqueue, ThreadUnsubscribe, ThreadUnsubscribeParams, ThreadWait,
    ThreadWatch, ThreadWatchParams, UiAction, UiActionParams, UiAsset, UiAssetParams,
    UiAssetResult, UiContributions, UiRender, UiRenderItem, UiRenderItemParams, UiRenderParams,
    UsageHistory, UsageHistoryResult, UsageTools, UsageToolsResult, VoiceAudio, VoiceCancel,
    VoiceChoose, VoiceFinish, VoiceInstall, VoiceOpen, VoiceStatus, VoiceStopInstall,
    VoiceTranscribe, VoiceUninstall,
};
use qcc_protocol::{Method, PROTOCOL_VERSION};
use serde_json::Value;

use super::environments::Query;
use super::{Core, Responder, Subscriber, listing, params};
use crate::plugins;

impl Core {
    pub(super) fn rpc(&mut self, connection: u64, method: &str, raw: Value, responder: Responder) {
        match method {
            DaemonStatus::NAME => responder.reply(Ok(DaemonStatusResult {
                version: env!("CARGO_PKG_VERSION").into(),
                protocol: PROTOCOL_VERSION,
                pid: std::process::id(),
                data_dir: self.config.data_dir.display().to_string(),
                socket: self.config.socket.display().to_string(),
            })),
            ThreadSpawn::NAME => {
                let result = params::<ThreadSpawn>(raw).and_then(|p| self.thread_spawn(p));
                responder.reply(result);
            }
            ThreadAttachment::NAME => match params::<ThreadAttachment>(raw) {
                Ok(p) => self.thread_attachment(p, responder),
                Err(error) => responder.reply::<Empty>(Err(error)),
            },
            ThreadTurns::NAME => {
                let result = params::<ThreadTurns>(raw).and_then(|p| self.thread_turns(p));
                responder.reply(result);
            }
            ThreadFork::NAME => match params::<ThreadFork>(raw) {
                Ok(p) => self.thread_fork(p, responder),
                Err(error) => responder.reply::<Empty>(Err(error)),
            },
            ThreadRewind::NAME => match params::<ThreadRewind>(raw) {
                Ok(p) => self.thread_rewind(p, responder),
                Err(error) => responder.reply::<Empty>(Err(error)),
            },
            ThreadRewindPreview::NAME => match params::<ThreadRewindPreview>(raw) {
                Ok(p) => self.thread_rewind_preview(p, responder),
                Err(error) => responder.reply::<Empty>(Err(error)),
            },
            ThreadSend::NAME => {
                let result = params::<ThreadSend>(raw).and_then(|p| self.thread_send(p));
                responder.reply(result);
            }
            ThreadSetMcp::NAME => {
                let result = params::<ThreadSetMcp>(raw).and_then(|p| self.thread_set_mcp(p));
                responder.reply(result);
            }
            ThreadSetAutoResume::NAME => {
                let result =
                    params::<ThreadSetAutoResume>(raw).and_then(|p| self.thread_set_auto_resume(p));
                responder.reply(result);
            }
            ThreadCancelResume::NAME => {
                let result =
                    params::<ThreadCancelResume>(raw).and_then(|p| self.thread_cancel_resume(p));
                responder.reply(result);
            }
            ThreadSetMode::NAME => {
                let result = params::<ThreadSetMode>(raw).and_then(|p| self.thread_set_mode(p));
                responder.reply(result);
            }
            SettingsGet::NAME => responder.reply(Ok(self.settings_result_for(connection))),
            AgentList::NAME => responder.reply(Ok(self.agent_list())),
            ProjectDiscover::NAME => self.project_discover(responder),
            ProjectImport::NAME => {
                let result = params::<ProjectImport>(raw).and_then(|p| self.project_import(p));
                responder.reply(result);
            }
            SetupGet::NAME => responder.reply(Ok(self.setup_status())),
            SetupComplete::NAME => {
                let result = self.setup_complete();
                responder.reply(result);
            }
            DesktopGet::NAME => {
                let result =
                    params::<DesktopGet>(raw).and_then(|p| self.desktop_get(connection, p));
                responder.reply(result);
            }
            DesktopSet::NAME => {
                let result =
                    params::<DesktopSet>(raw).and_then(|p| self.desktop_set(connection, p));
                responder.reply(result);
            }
            DesktopPublish::NAME => {
                let result = params::<DesktopPublish>(raw).and_then(|p| self.desktop_publish(p));
                responder.reply(result);
            }
            BrowserHost::NAME => {
                let out = responder.out();
                let result =
                    params::<BrowserHost>(raw).and_then(|_| self.browser_host(connection, out));
                responder.reply(result);
            }
            BrowserRun::NAME => match params::<BrowserRun>(raw) {
                Ok(p) => self.browser_run(connection, p, responder),
                Err(error) => responder.reply::<Empty>(Err(error)),
            },
            BrowserAnswer::NAME => {
                let result =
                    params::<BrowserAnswer>(raw).and_then(|p| self.browser_answer(connection, p));
                responder.reply(result);
            }
            SettingsSet::NAME => {
                let result =
                    params::<SettingsSet>(raw).and_then(|p| self.settings_set_from(connection, p));
                responder.reply(result);
            }
            ThreadDeliver::NAME => match params::<ThreadDeliver>(raw) {
                Ok(p) => self.thread_deliver(p, responder),
                Err(error) => responder.reply::<Empty>(Err(error)),
            },
            ThreadIsolate::NAME => {
                let result = params::<ThreadIsolate>(raw).and_then(|p| self.thread_isolate(p));
                responder.reply(result);
            }
            ThreadRename::NAME => {
                let result = params::<ThreadRename>(raw).and_then(|p| self.thread_rename(p));
                responder.reply(result);
            }
            ThreadSetParent::NAME => {
                let result = params::<ThreadSetParent>(raw).and_then(|p| self.thread_set_parent(p));
                responder.reply(result);
            }
            ThreadSetProject::NAME => {
                let result =
                    params::<ThreadSetProject>(raw).and_then(|p| self.thread_set_project(p));
                responder.reply(result);
            }
            CommentList::NAME => {
                let result = params::<CommentList>(raw).and_then(|p| self.comment_list(p));
                responder.reply(result);
            }
            CommentAdd::NAME => {
                let result = params::<CommentAdd>(raw).and_then(|p| self.comment_add(p));
                responder.reply(result);
            }
            CommentResolve::NAME => {
                let result = params::<CommentResolve>(raw).and_then(|p| self.comment_resolve(p));
                responder.reply(result);
            }
            CommentDelete::NAME => {
                let result = params::<CommentDelete>(raw).and_then(|p| self.comment_delete(p));
                responder.reply(result);
            }
            UsageHistory::NAME => {
                let result = self
                    .store
                    .usage_history()
                    .map(|buckets| UsageHistoryResult {
                        bucket_ms: qcc_store::USAGE_BUCKET_MS,
                        buckets,
                    })
                    .map_err(|error| RpcError::new(codes::INTERNAL_ERROR, error.to_string()));
                responder.reply(result);
            }
            UsageTools::NAME => {
                let result = self
                    .store
                    .tool_history()
                    .map(|buckets| UsageToolsResult {
                        bucket_ms: qcc_store::USAGE_BUCKET_MS,
                        buckets,
                    })
                    .map_err(|error| RpcError::new(codes::INTERNAL_ERROR, error.to_string()));
                responder.reply(result);
            }
            ProjectList::NAME => {
                responder.reply(Ok(ProjectListResult { projects: self.projects.clone() }));
            }
            ProjectCreate::NAME => {
                let result = params::<ProjectCreate>(raw).and_then(|p| self.project_create(p));
                responder.reply(result);
            }
            ProjectUpdate::NAME => {
                let result = params::<ProjectUpdate>(raw).and_then(|p| self.project_update(p));
                responder.reply(result);
            }
            ProjectDelete::NAME => {
                let result = params::<ProjectDelete>(raw).and_then(|p| self.project_delete(p));
                responder.reply(result);
            }
            AutomationList::NAME => responder.reply(Ok(self.automation_list())),
            AutomationCreate::NAME => {
                let result =
                    params::<AutomationCreate>(raw).and_then(|p| self.automation_create(p));
                responder.reply(result);
            }
            AutomationUpdate::NAME => {
                let result =
                    params::<AutomationUpdate>(raw).and_then(|p| self.automation_update(p));
                responder.reply(result);
            }
            AutomationSetEnabled::NAME => {
                let result = params::<AutomationSetEnabled>(raw)
                    .and_then(|p| self.automation_set_enabled(p));
                responder.reply(result);
            }
            AutomationDelete::NAME => {
                let result =
                    params::<AutomationDelete>(raw).and_then(|p| self.automation_delete(p));
                responder.reply(result);
            }
            AutomationRunNow::NAME => {
                let result =
                    params::<AutomationRunNow>(raw).and_then(|p| self.automation_run_now(p));
                responder.reply(result);
            }
            AutomationRuns::NAME => {
                let result = params::<AutomationRuns>(raw).and_then(|p| self.automation_runs(p));
                responder.reply(result);
            }
            ThreadUnqueue::NAME => {
                let result = params::<ThreadUnqueue>(raw).and_then(|p| self.thread_unqueue(p));
                responder.reply(result);
            }
            ThreadSetSkill::NAME => {
                let result = params::<ThreadSetSkill>(raw).and_then(|p| self.thread_set_skill(p));
                responder.reply(result);
            }
            ThreadReset::NAME => match params::<ThreadReset>(raw) {
                Ok(p) => self.thread_reset(p, responder),
                Err(error) => responder.reply::<Empty>(Err(error)),
            },
            ThreadCompact::NAME => {
                let result = params::<ThreadCompact>(raw).and_then(|p| self.thread_compact(p));
                responder.reply(result);
            }
            SkillList::NAME => {
                let result = params::<SkillList>(raw).map(|Empty {}| self.skill_list());
                responder.reply(result);
            }
            SkillRead::NAME => match params::<SkillRead>(raw) {
                Ok(p) => self.skill_read(p, responder),
                Err(error) => responder.reply::<Empty>(Err(error)),
            },
            ThreadSetAgent::NAME => {
                let result = params::<ThreadSetAgent>(raw).and_then(|p| self.thread_set_agent(p));
                responder.reply(result);
            }
            ThreadStop::NAME => match params::<ThreadStop>(raw) {
                Ok(p) => self.thread_stop(p, responder),
                Err(error) => responder.reply::<Empty>(Err(error)),
            },
            ThreadStopTask::NAME => match params::<ThreadStopTask>(raw) {
                Ok(p) => self.thread_stop_task(p, responder),
                Err(error) => responder.reply::<Empty>(Err(error)),
            },
            ThreadReportStopped::NAME => {
                let result =
                    params::<ThreadReportStopped>(raw).and_then(|p| self.thread_report_stopped(p));
                responder.reply(result);
            }
            ThreadList::NAME => {
                let result = params::<ThreadList>(raw).map(
                    |ThreadListParams { include_archived, state }| {
                        let archived = include_archived || state == Some(ThreadState::Archived);
                        let mut threads: Vec<_> = self
                            .supervisor
                            .threads()
                            .filter(|thread| archived || !thread.archived)
                            .cloned()
                            .collect();
                        if let Some(state) = state {
                            threads.retain(|thread| self.thread_state(&thread.id) == Some(state));
                        }
                        ThreadListResult { threads: oldest_first(threads) }
                    },
                );
                responder.reply(result);
            }
            ThreadWatch::NAME => match params::<ThreadWatch>(raw) {
                Ok(ThreadWatchParams { subscription }) => {
                    let out = responder.out();
                    let threads = oldest_first(listing::on_screen(self.supervisor.threads()));
                    responder.reply(Ok(ThreadListResult { threads }));
                    // Registered in the same step as the listing, so no change is missed.
                    if let Some(out) = out {
                        self.watchers.push(Subscriber { connection, subscription, out });
                    }
                }
                Err(error) => responder.reply::<Empty>(Err(error)),
            },
            ThreadListArchived::NAME => {
                let result =
                    params::<ThreadListArchived>(raw).map(|ThreadListArchivedParams { have }| {
                        listing::archived(self.supervisor.threads(), have.as_deref())
                    });
                responder.reply(result);
            }
            ThreadArchive::NAME => match params::<ThreadArchive>(raw) {
                Ok(p) => self.thread_archive(p, responder),
                Err(error) => responder.reply::<Empty>(Err(error)),
            },
            ThreadChanges::NAME => match params::<ThreadChanges>(raw) {
                Ok(p) => self.environment_query(
                    &p.thread_id,
                    p.scope,
                    Query::Files { renames: p.renames },
                    responder,
                ),
                Err(error) => responder.reply::<Empty>(Err(error)),
            },
            ThreadPaths::NAME => match params::<ThreadPaths>(raw) {
                Ok(p) => self.thread_paths(p, responder),
                Err(error) => responder.reply::<Empty>(Err(error)),
            },
            ThreadReadFile::NAME => match params::<ThreadReadFile>(raw) {
                Ok(p) => self.thread_read_file(p, responder),
                Err(error) => responder.reply::<Empty>(Err(error)),
            },
            ThreadReadFileRange::NAME => match params::<ThreadReadFileRange>(raw) {
                Ok(p) => self.thread_read_file_range(p, responder),
                Err(error) => responder.reply::<Empty>(Err(error)),
            },
            ThreadFileLink::NAME => match params::<ThreadFileLink>(raw) {
                Ok(p) => self.thread_file_link(connection, p, responder),
                Err(error) => responder.reply::<Empty>(Err(error)),
            },
            ThreadListDir::NAME => match params::<ThreadListDir>(raw) {
                Ok(p) => self.thread_list_dir(p, responder),
                Err(error) => responder.reply::<Empty>(Err(error)),
            },
            ThreadSearch::NAME => match params::<ThreadSearch>(raw) {
                Ok(p) => self.thread_search(p, responder),
                Err(error) => responder.reply::<Empty>(Err(error)),
            },
            ThreadStat::NAME => match params::<ThreadStat>(raw) {
                Ok(p) => self.thread_stat(p, responder),
                Err(error) => responder.reply::<Empty>(Err(error)),
            },
            ThreadDiff::NAME => match params::<ThreadDiff>(raw) {
                Ok(p) => self.environment_query(
                    &p.thread_id,
                    p.scope,
                    Query::Diff { paths: p.paths, moved: p.moved, full: p.full },
                    responder,
                ),
                Err(error) => responder.reply::<Empty>(Err(error)),
            },
            ThreadGet::NAME => {
                let result = params::<ThreadGet>(raw)
                    .and_then(|ThreadGetParams { thread_id }| self.thread_result(&thread_id));
                responder.reply(result);
            }
            ThreadWait::NAME => match params::<ThreadWait>(raw) {
                Ok(p) => self.thread_wait(connection, p, responder),
                Err(error) => responder.reply::<Empty>(Err(error)),
            },
            ThreadEvents::NAME => match params::<ThreadEvents>(raw) {
                Ok(p) => self.thread_events(connection, p, responder),
                Err(error) => responder.reply::<Empty>(Err(error)),
            },
            ThreadItemOutput::NAME => {
                let result =
                    params::<ThreadItemOutput>(raw).and_then(|p| self.thread_item_output(p));
                responder.reply(result);
            }
            ThreadUnsubscribe::NAME => {
                let result = params::<ThreadUnsubscribe>(raw).map(
                    |ThreadUnsubscribeParams { subscription }| {
                        for subscribers in self.subscribers.values_mut() {
                            subscribers.retain(|s| {
                                s.connection != connection || s.subscription != subscription
                            });
                        }
                        self.watchers.retain(|watcher| {
                            watcher.connection != connection || watcher.subscription != subscription
                        });
                        Empty {}
                    },
                );
                responder.reply(result);
            }
            SecretList::NAME => responder.reply(Ok(self.secret_list())),
            SecretSet::NAME => match params::<SecretSet>(raw) {
                Ok(p) => self.secret_set(p, responder),
                Err(error) => responder.reply::<Empty>(Err(error)),
            },
            SecretDelete::NAME => match params::<SecretDelete>(raw) {
                Ok(p) => self.secret_delete(p, responder),
                Err(error) => responder.reply::<Empty>(Err(error)),
            },
            McpStatus::NAME => responder.reply(Ok(self.mcp.status())),
            McpProbe::NAME => match params::<McpProbe>(raw) {
                Ok(p) => self.mcp_probe(p, responder),
                Err(error) => responder.reply::<Empty>(Err(error)),
            },
            McpLogin::NAME => match params::<McpLogin>(raw) {
                Ok(p) => self.mcp_login(p, responder),
                Err(error) => responder.reply::<Empty>(Err(error)),
            },
            McpLoginFinish::NAME => match params::<McpLoginFinish>(raw) {
                Ok(p) => self.mcp_login_finish(p, responder),
                Err(error) => responder.reply::<Empty>(Err(error)),
            },
            McpLogout::NAME => {
                let result = params::<McpLogout>(raw).and_then(|p| self.mcp_logout(p));
                responder.reply(result);
            }
            McpEndpoint::NAME => {
                let result = params::<McpEndpoint>(raw).and_then(|p| self.mcp_endpoint(p));
                responder.reply(result);
            }
            SecretReveal::NAME => match params::<SecretReveal>(raw) {
                Ok(p) => self.secret_reveal(p, responder),
                Err(error) => responder.reply::<Empty>(Err(error)),
            },
            SecretAsk::NAME => match params::<SecretAsk>(raw) {
                Ok(p) => self.secret_ask(connection, p, responder),
                Err(error) => responder.reply::<Empty>(Err(error)),
            },
            SecretAnswer::NAME => match params::<SecretAnswer>(raw) {
                Ok(p) => self.secret_answer(p, responder),
                Err(error) => responder.reply::<Empty>(Err(error)),
            },
            InteractionResolve::NAME => {
                let result =
                    params::<InteractionResolve>(raw).and_then(|p| self.interaction_resolve(p));
                responder.reply(result);
            }
            PluginList::NAME => responder.reply(Ok(self.plugin_list())),
            PluginEnable::NAME => {
                let result = params::<PluginEnable>(raw).and_then(|p| self.plugin_enable(p));
                responder.reply(result);
            }
            PluginDisable::NAME => {
                let result = params::<PluginDisable>(raw).and_then(|p| self.plugin_disable(p));
                responder.reply(result);
            }
            ProviderModels::NAME => match params::<ProviderModels>(raw) {
                Ok(p) => self.provider_models(p, responder),
                Err(error) => responder.reply::<Empty>(Err(error)),
            },
            ProviderSkills::NAME => match params::<ProviderSkills>(raw) {
                Ok(p) => self.provider_skills(p, responder),
                Err(error) => responder.reply::<Empty>(Err(error)),
            },
            ProviderCommands::NAME => match params::<ProviderCommands>(raw) {
                Ok(p) => self.provider_commands(p, responder),
                Err(error) => responder.reply::<Empty>(Err(error)),
            },
            ProviderRateLimits::NAME => match params::<ProviderRateLimits>(raw) {
                Ok(p) => self.provider_limits(p, responder),
                Err(error) => responder.reply::<Empty>(Err(error)),
            },
            VoiceStatus::NAME => self.voice_status(responder),
            VoiceTranscribe::NAME => match params::<VoiceTranscribe>(raw) {
                Ok(p) => self.voice_transcribe(p, responder),
                Err(error) => responder.reply::<Empty>(Err(error)),
            },
            ReviewList::NAME => match params::<ReviewList>(raw) {
                Ok(p) => self.review_list(p, responder),
                Err(error) => responder.reply::<Empty>(Err(error)),
            },
            ReviewGet::NAME => match params::<ReviewGet>(raw) {
                Ok(p) => self.review_get(p, responder),
                Err(error) => responder.reply::<Empty>(Err(error)),
            },
            ReviewFind::NAME => match params::<ReviewFind>(raw) {
                Ok(p) => self.review_find(p, responder),
                Err(error) => responder.reply::<Empty>(Err(error)),
            },
            ReviewStart::NAME => match params::<ReviewStart>(raw) {
                Ok(p) => self.review_start(p, responder),
                Err(error) => responder.reply::<Empty>(Err(error)),
            },
            ReviewPrereview::NAME => {
                let result = params::<ReviewPrereview>(raw).and_then(|p| self.review_prereview(p));
                responder.reply(result);
            }
            ReviewSetFindingDismissed::NAME => {
                let result = params::<ReviewSetFindingDismissed>(raw)
                    .and_then(|p| self.review_set_finding_dismissed(p));
                responder.reply(result);
            }
            ReviewSetFindingsHidden::NAME => {
                let result = params::<ReviewSetFindingsHidden>(raw)
                    .and_then(|p| self.review_set_findings_hidden(p));
                responder.reply(result);
            }
            ReviewSetViewed::NAME => {
                let result = params::<ReviewSetViewed>(raw).and_then(|p| self.review_set_viewed(p));
                responder.reply(result);
            }
            ReviewUpdate::NAME => match params::<ReviewUpdate>(raw) {
                Ok(p) => self.review_update(p, responder),
                Err(error) => responder.reply::<Empty>(Err(error)),
            },
            ReviewAsk::NAME => match params::<ReviewAsk>(raw) {
                Ok(p) => self.review_ask(p, responder),
                Err(error) => responder.reply::<Empty>(Err(error)),
            },
            ReviewPutCommentAside::NAME => {
                let result = params::<ReviewPutCommentAside>(raw)
                    .and_then(|p| self.review_put_comment_aside(p));
                responder.reply(result);
            }
            ReviewRewriteComment::NAME => {
                let result = params::<ReviewRewriteComment>(raw)
                    .and_then(|p| self.review_rewrite_comment(p));
                responder.reply(result);
            }
            ReviewDraftComment::NAME => {
                let result =
                    params::<ReviewDraftComment>(raw).and_then(|p| self.review_draft_comment(p));
                responder.reply(result);
            }
            ReviewBeginComment::NAME => {
                let result =
                    params::<ReviewBeginComment>(raw).and_then(|p| self.review_begin_comment(p));
                responder.reply(result);
            }
            ReviewStopComment::NAME => {
                let result =
                    params::<ReviewStopComment>(raw).and_then(|p| self.review_stop_comment(p));
                responder.reply(result);
            }
            ReviewEditComment::NAME => {
                let result =
                    params::<ReviewEditComment>(raw).and_then(|p| self.review_edit_comment(p));
                responder.reply(result);
            }
            ReviewRestoreComment::NAME => {
                let result = params::<ReviewRestoreComment>(raw)
                    .and_then(|p| self.review_restore_comment(p));
                responder.reply(result);
            }
            ReviewLinkComment::NAME => {
                let result =
                    params::<ReviewLinkComment>(raw).and_then(|p| self.review_link_comment(p));
                responder.reply(result);
            }
            ReviewLinesUrl::NAME => match params::<ReviewLinesUrl>(raw) {
                Ok(p) => self.review_lines_url(p, responder),
                Err(error) => responder.reply::<Empty>(Err(error)),
            },
            ReviewSendComment::NAME => {
                let result =
                    params::<ReviewSendComment>(raw).and_then(|p| self.review_send_comment(p));
                responder.reply(result);
            }
            ReviewCheckComment::NAME => match params::<ReviewCheckComment>(raw) {
                Ok(p) => self.review_check_comment(p, responder),
                Err(error) => responder.reply::<Empty>(Err(error)),
            },
            ReviewBegun::NAME => match params::<ReviewBegun>(raw) {
                Ok(p) => self.review_begun(p, responder),
                Err(error) => responder.reply::<Empty>(Err(error)),
            },
            ReviewSubmit::NAME => {
                let result = params::<ReviewSubmit>(raw).and_then(|p| self.review_submit(p));
                responder.reply(result);
            }
            ReviewApprovalGet::NAME => match params::<ReviewApprovalGet>(raw) {
                Ok(p) => self.review_approval(p, responder),
                Err(error) => responder.reply::<Empty>(Err(error)),
            },
            ReviewApprove::NAME => match params::<ReviewApprove>(raw) {
                Ok(p) => self.review_approve(p, responder),
                Err(error) => responder.reply::<Empty>(Err(error)),
            },
            ReviewTakeBackApproval::NAME => match params::<ReviewTakeBackApproval>(raw) {
                Ok(p) => self.review_take_back_approval(p, responder),
                Err(error) => responder.reply::<Empty>(Err(error)),
            },
            ReviewDiscussionsGet::NAME => match params::<ReviewDiscussionsGet>(raw) {
                Ok(p) => self.review_discussions(p, responder),
                Err(error) => responder.reply::<Empty>(Err(error)),
            },
            ReviewResolve::NAME => match params::<ReviewResolve>(raw) {
                Ok(p) => self.review_resolve(p, responder),
                Err(error) => responder.reply::<Empty>(Err(error)),
            },
            ReviewCheck::NAME => {
                let result = params::<ReviewCheck>(raw).and_then(|p| self.review_check(p));
                responder.reply(result);
            }
            ReviewStopCheck::NAME => {
                let result =
                    params::<ReviewStopCheck>(raw).and_then(|p| self.review_stop_check(&p));
                responder.reply(result);
            }
            ReviewSee::NAME => {
                let result = params::<ReviewSee>(raw).and_then(|p| self.review_see(p));
                responder.reply(result);
            }
            ReviewSetSeverity::NAME => {
                let result =
                    params::<ReviewSetSeverity>(raw).and_then(|p| self.review_set_severity(p));
                responder.reply(result);
            }
            ReviewWritePrompt::NAME => {
                let result =
                    params::<ReviewWritePrompt>(raw).and_then(|p| self.review_write_prompt(p));
                responder.reply(result);
            }
            ReviewEndPrompt::NAME => match params::<ReviewEndPrompt>(raw) {
                Ok(p) => self.review_end_prompt(p, responder),
                Err(error) => responder.reply::<Empty>(Err(error)),
            },
            ReviewStopClone::NAME => {
                let result = params::<ReviewStopClone>(raw).and_then(|p| self.review_stop_clone(p));
                responder.reply(result);
            }
            ReviewClones::NAME => self.review_clones(responder),
            ReviewCleanup::NAME => match params::<ReviewCleanup>(raw) {
                Ok(p) => self.review_cleanup(p, responder),
                Err(error) => responder.reply::<Empty>(Err(error)),
            },
            ReviewSetQuestionDone::NAME => {
                let result = params::<ReviewSetQuestionDone>(raw)
                    .and_then(|p| self.review_set_question_done(p));
                responder.reply(result);
            }
            ReviewDeleteQuestion::NAME => match params::<ReviewDeleteQuestion>(raw) {
                Ok(p) => self.review_delete_question(p, responder),
                Err(error) => responder.reply::<Empty>(Err(error)),
            },
            VoiceChoose::NAME => match params::<VoiceChoose>(raw) {
                Ok(p) => self.voice_choose(p, responder),
                Err(error) => responder.reply::<Empty>(Err(error)),
            },
            VoiceInstall::NAME => {
                responder.reply(params::<VoiceInstall>(raw).and_then(|p| self.voice_install(p)));
            }
            VoiceStopInstall::NAME => match params::<VoiceStopInstall>(raw) {
                Ok(p) => self.voice_stop_install(p, responder),
                Err(error) => responder.reply::<Empty>(Err(error)),
            },
            VoiceUninstall::NAME => match params::<VoiceUninstall>(raw) {
                Ok(p) => self.voice_uninstall(p, responder),
                Err(error) => responder.reply::<Empty>(Err(error)),
            },
            VoiceOpen::NAME => self.voice_open(connection, responder),
            VoiceAudio::NAME => {
                let result =
                    params::<VoiceAudio>(raw).and_then(|p| self.voice_audio(connection, p));
                responder.reply(result);
            }
            VoiceFinish::NAME => match params::<VoiceFinish>(raw) {
                Ok(p) => self.voice_finish(connection, p, responder),
                Err(error) => responder.reply::<Empty>(Err(error)),
            },
            VoiceCancel::NAME => {
                let result = params::<VoiceCancel>(raw).map(|p| self.voice_cancel(connection, p));
                responder.reply(result);
            }
            CommandList::NAME => responder.reply(Ok(self.command_list())),
            CommandRun::NAME => match params::<CommandRun>(raw) {
                Ok(p) => self.command_run(p, responder),
                Err(error) => responder.reply::<Empty>(Err(error)),
            },
            UiContributions::NAME => responder.reply(Ok(self.ui_contributions())),
            UiRender::NAME => match params::<UiRender>(raw) {
                Ok(UiRenderParams { plugin, view, thread_id }) => {
                    let request = UiRequest::Render { view: view.clone(), thread: thread_id };
                    self.ui_call(&plugin, Some(&view), None, request, responder);
                }
                Err(error) => responder.reply::<Empty>(Err(error)),
            },
            UiAction::NAME => match params::<UiAction>(raw) {
                Ok(UiActionParams { plugin, view, thread_id, action, value }) => {
                    let request =
                        UiRequest::Action { view: view.clone(), thread: thread_id, action, value };
                    self.ui_call(&plugin, Some(&view), None, request, responder);
                }
                Err(error) => responder.reply::<Empty>(Err(error)),
            },
            UiAsset::NAME => {
                let result = params::<UiAsset>(raw).and_then(|UiAssetParams { plugin, path }| {
                    let error = |message: String| RpcError::new(codes::PLUGIN_ERROR, message);
                    let handle = self
                        .host
                        .plugin(&plugin)
                        .ok_or_else(|| error(format!("no plugin {plugin:?} is loaded")))?;
                    let installed = self
                        .installed
                        .iter()
                        .find(|installed| installed.manifest.id == plugin)
                        .ok_or_else(|| error(format!("plugin {plugin:?} is not installed")))?;
                    let (data, content_type) =
                        plugins::read_asset(&installed.dir, handle.manifest(), &path)
                            .map_err(error)?;
                    Ok(UiAssetResult {
                        data: base64::engine::general_purpose::STANDARD.encode(data),
                        content_type: content_type.to_owned(),
                    })
                });
                responder.reply(result);
            }
            UiRenderItem::NAME => match params::<UiRenderItem>(raw) {
                Ok(UiRenderItemParams { plugin, kind, payload }) => {
                    let request =
                        UiRequest::RenderItem { kind: kind.clone(), payload: payload.to_string() };
                    self.ui_call(&plugin, None, Some(&kind), request, responder);
                }
                Err(error) => responder.reply::<Empty>(Err(error)),
            },
            remote if remote.starts_with("remote.") => {
                if let Some(responder) = self.remote_rpc(remote, raw, responder) {
                    unknown_method(remote, responder);
                }
            }
            PushStatus::NAME => {
                let result = params::<PushStatus>(raw).and_then(|_| self.push_status(connection));
                responder.reply(result);
            }
            PushSubscribe::NAME => {
                let result =
                    params::<PushSubscribe>(raw).and_then(|p| self.push_subscribe(connection, p));
                responder.reply(result);
            }
            PushUnsubscribe::NAME => {
                let result =
                    params::<PushUnsubscribe>(raw).and_then(|_| self.push_unsubscribe(connection));
                responder.reply(result);
            }
            AttentionSet::NAME => {
                let result = params::<AttentionSet>(raw).map(|p| self.attention_set(connection, p));
                responder.reply(result);
            }
            unknown => unknown_method(unknown, responder),
        }
    }
}

/// Threads in the order they were created, ties broken by id so the order is stable.
pub(super) fn oldest_first(mut threads: Vec<Thread>) -> Vec<Thread> {
    threads.sort_by(|a, b| (a.created_at, &a.id).cmp(&(b.created_at, &b.id)));
    threads
}

fn unknown_method(method: &str, responder: Responder) {
    responder.reply::<Empty>(Err(RpcError::new(
        codes::METHOD_NOT_FOUND,
        format!("unknown method {method:?}"),
    )));
}
