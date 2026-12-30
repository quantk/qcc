//! The TypeScript side of the daemon API is generated from the Rust types and
//! committed. This test fails when the committed file is stale;
//! `QCC_UPDATE_TS=1 cargo test -p qcc-protocol --test typescript` rewrites it.

use std::path::Path;

use qcc_protocol::Method;
use qcc_protocol::jsonrpc::RpcError;
use qcc_protocol::methods::*;
use specta::Types;
use specta_typescript::Typescript;
use specta_util::Remapper;

const GENERATED: &str = "../../apps/desktop/src/api/protocol.gen.ts";

struct Api {
    types: Types,
    methods: Vec<(&'static str, &'static str, &'static str)>,
}

fn short_name<T>() -> &'static str {
    std::any::type_name::<T>().rsplit("::").next().expect("a type has a name")
}

impl Api {
    fn method<M: Method>(mut self) -> Self
    where
        M::Params: specta::Type,
        M::Result: specta::Type,
    {
        self.types = self.types.register::<M::Params>().register::<M::Result>();
        self.methods.push((M::NAME, short_name::<M::Params>(), short_name::<M::Result>()));
        self
    }
}

fn generate() -> String {
    let api = Api { types: Types::default(), methods: Vec::new() }
        .method::<DaemonStatus>()
        .method::<ThreadSpawn>()
        .method::<ThreadSend>()
        .method::<ThreadUnqueue>()
        .method::<ThreadAttachment>()
        .method::<ThreadSetMode>()
        .method::<ThreadSetAutoResume>()
        .method::<ThreadCancelResume>()
        .method::<ThreadSetMcp>()
        .method::<ThreadSetSkill>()
        .method::<ThreadReset>()
        .method::<ThreadTurns>()
        .method::<ThreadFork>()
        .method::<ThreadRewind>()
        .method::<ThreadRewindPreview>()
        .method::<ThreadCompact>()
        .method::<SkillList>()
        .method::<SkillRead>()
        .method::<ThreadSetAgent>()
        .method::<ThreadSetProject>()
        .method::<ThreadSetParent>()
        .method::<ThreadRename>()
        .method::<ProjectList>()
        .method::<UsageHistory>()
        .method::<UsageTools>()
        .method::<ProjectCreate>()
        .method::<ProjectUpdate>()
        .method::<ProjectDelete>()
        .method::<AutomationList>()
        .method::<AutomationCreate>()
        .method::<AutomationUpdate>()
        .method::<AutomationSetEnabled>()
        .method::<AutomationDelete>()
        .method::<AutomationRunNow>()
        .method::<AutomationRuns>()
        .method::<ThreadStop>()
        .method::<ThreadStopTask>()
        .method::<ThreadReportStopped>()
        .method::<ThreadList>()
        .method::<ThreadWatch>()
        .method::<ThreadListArchived>()
        .method::<ThreadGet>()
        .method::<ThreadArchive>()
        .method::<ThreadChanges>()
        .method::<ThreadPaths>()
        .method::<ThreadReadFile>()
        .method::<ThreadReadFileRange>()
        .method::<ThreadFileLink>()
        .method::<ThreadListDir>()
        .method::<ThreadStat>()
        .method::<ThreadSearch>()
        .method::<ProviderCommands>()
        .method::<ThreadDiff>()
        .method::<ThreadDeliver>()
        .method::<ThreadIsolate>()
        .method::<CommentList>()
        .method::<CommentAdd>()
        .method::<CommentResolve>()
        .method::<CommentDelete>()
        .method::<ThreadWait>()
        .method::<ThreadEvents>()
        .method::<ThreadItemOutput>()
        .method::<ThreadUnsubscribe>()
        .method::<InteractionResolve>()
        .method::<SecretList>()
        .method::<SecretSet>()
        .method::<SecretDelete>()
        .method::<SecretReveal>()
        .method::<SecretAsk>()
        .method::<SecretAnswer>()
        .method::<McpStatus>()
        .method::<McpProbe>()
        .method::<McpLogin>()
        .method::<McpLoginFinish>()
        .method::<McpLogout>()
        .method::<McpEndpoint>()
        .method::<PluginList>()
        .method::<PluginEnable>()
        .method::<PluginDisable>()
        .method::<ProviderModels>()
        .method::<ProviderSkills>()
        .method::<ProviderRateLimits>()
        .method::<VoiceStatus>()
        .method::<VoiceTranscribe>()
        .method::<ReviewList>()
        .method::<ReviewGet>()
        .method::<ReviewFind>()
        .method::<ReviewStart>()
        .method::<ReviewSetViewed>()
        .method::<ReviewUpdate>()
        .method::<ReviewPrereview>()
        .method::<ReviewSetFindingDismissed>()
        .method::<ReviewSetFindingsHidden>()
        .method::<ReviewAsk>()
        .method::<ReviewSetQuestionDone>()
        .method::<ReviewDeleteQuestion>()
        .method::<ReviewDraftComment>()
        .method::<ReviewBeginComment>()
        .method::<ReviewPutCommentAside>()
        .method::<ReviewRewriteComment>()
        .method::<ReviewStopComment>()
        .method::<ReviewEditComment>()
        .method::<ReviewRestoreComment>()
        .method::<ReviewLinkComment>()
        .method::<ReviewLinesUrl>()
        .method::<ReviewSendComment>()
        .method::<ReviewCheckComment>()
        .method::<ReviewBegun>()
        .method::<ReviewSubmit>()
        .method::<ReviewApprovalGet>()
        .method::<ReviewApprove>()
        .method::<ReviewTakeBackApproval>()
        .method::<ReviewDiscussionsGet>()
        .method::<ReviewResolve>()
        .method::<ReviewSee>()
        .method::<ReviewSetSeverity>()
        .method::<ReviewCheck>()
        .method::<ReviewStopCheck>()
        .method::<ReviewWritePrompt>()
        .method::<ReviewEndPrompt>()
        .method::<ReviewStopClone>()
        .method::<ReviewClones>()
        .method::<ReviewCleanup>()
        .method::<VoiceChoose>()
        .method::<VoiceInstall>()
        .method::<VoiceStopInstall>()
        .method::<VoiceUninstall>()
        .method::<VoiceOpen>()
        .method::<VoiceAudio>()
        .method::<VoiceFinish>()
        .method::<VoiceCancel>()
        .method::<SettingsGet>()
        .method::<SettingsSet>()
        .method::<AgentList>()
        .method::<ProjectDiscover>()
        .method::<ProjectImport>()
        .method::<SetupGet>()
        .method::<SetupComplete>()
        .method::<DesktopGet>()
        .method::<DesktopSet>()
        .method::<DesktopPublish>()
        .method::<BrowserHost>()
        .method::<BrowserRun>()
        .method::<BrowserAnswer>()
        .method::<TerminalWatch>()
        .method::<TerminalOpen>()
        .method::<TerminalAttach>()
        .method::<TerminalDetach>()
        .method::<TerminalAck>()
        .method::<TerminalInput>()
        .method::<TerminalResize>()
        .method::<TerminalSetColors>()
        .method::<TerminalClose>()
        .method::<TerminalAnswer>()
        .method::<TerminalSetShared>()
        .method::<TerminalAgent>()
        .method::<CommandList>()
        .method::<CommandRun>()
        .method::<UiContributions>()
        .method::<UiRender>()
        .method::<UiAction>()
        .method::<UiRenderItem>()
        .method::<UiAsset>()
        .method::<RemoteStatus>()
        .method::<RemoteEnable>()
        .method::<RemoteDisable>()
        .method::<RemotePair>()
        .method::<RemoteRevoke>()
        .method::<PushStatus>()
        .method::<PushSubscribe>()
        .method::<PushUnsubscribe>()
        .method::<AttentionSet>();
    let types = api
        .types
        .register::<ThreadEventNotification>()
        .register::<ThreadOutputNotification>()
        .register::<ThreadUpdatedNotification>()
        .register::<ProjectsUpdatedNotification>()
        .register::<AgentsUpdatedNotification>()
        .register::<VoiceUpdatedNotification>()
        .register::<VoiceLiveNotification>()
        .register::<AutomationsUpdatedNotification>()
        .register::<CommentsUpdatedNotification>()
        .register::<ReviewDiscussionsChangedNotification>()
        .register::<SecretsUpdatedNotification>()
        .register::<McpAuthUpdatedNotification>()
        .register::<DesktopUpdatedNotification>()
        .register::<SettingsUpdatedNotification>()
        .register::<BrowserRequestNotification>()
        .register::<BrowserCancelledNotification>()
        .register::<BrowserDoneNotification>()
        .register::<TerminalListNotification>()
        .register::<TerminalUpdatedNotification>()
        .register::<TerminalClosedNotification>()
        .register::<TerminalSnapshotNotification>()
        .register::<TerminalOutputNotification>()
        .register::<TerminalResizedNotification>()
        .register::<PluginsUpdatedNotification>()
        .register::<LimitsUpdatedNotification>()
        .register::<UiChangedNotification>()
        .register::<NotificationShowNotification>()
        .register::<ThreadArchiveProgressNotification>()
        .register::<RpcError>();
    // Sequence numbers, timestamps and token counts stay far below 2^53.
    let types = Remapper::new().dangerous_bigints_as_number().remap_types(types);

    let mut out = Typescript::default()
        .header("// Generated from crates/qcc-protocol by its `typescript` test. Do not edit.")
        .export(&types, specta_serde::Format)
        .expect("the protocol types export to TypeScript");
    out.push_str(
        "\n/** What a paired device is given in place of a value kept on the computer. */\n",
    );
    out.push_str(&format!("export const HIDDEN_VALUE_PREFIX = \"{HIDDEN_VALUE_PREFIX}\";\n"));
    out.push_str("\n/** Every request method: its parameters and its result. */\n");
    out.push_str("export type Methods = {\n");
    for (name, params, result) in &api.methods {
        out.push_str(&format!("\t\"{name}\": {{ params: {params}; result: {result} }},\n"));
    }
    out.push_str("};\n\n/** Notifications the daemon pushes, by method name. */\n");
    out.push_str("export type Notifications = {\n");
    out.push_str(&format!("\t\"{THREAD_EVENT}\": ThreadEventNotification,\n"));
    out.push_str(&format!("\t\"{THREAD_OUTPUT}\": ThreadOutputNotification,\n"));
    out.push_str(&format!("\t\"{THREAD_UPDATED}\": ThreadUpdatedNotification,\n"));
    out.push_str(&format!("\t\"{PROJECTS_UPDATED}\": ProjectsUpdatedNotification,\n"));
    out.push_str(&format!("\t\"{AGENTS_UPDATED}\": AgentsUpdatedNotification,\n"));
    out.push_str(&format!("\t\"{VOICE_UPDATED}\": VoiceUpdatedNotification,\n"));
    out.push_str(&format!("\t\"{VOICE_LIVE}\": VoiceLiveNotification,\n"));
    out.push_str(&format!("\t\"{AUTOMATIONS_UPDATED}\": AutomationsUpdatedNotification,\n"));
    out.push_str(&format!("\t\"{COMMENTS_UPDATED}\": CommentsUpdatedNotification,\n"));
    out.push_str(&format!(
        "\t\"{REVIEW_DISCUSSIONS_CHANGED}\": ReviewDiscussionsChangedNotification,\n"
    ));
    out.push_str(&format!("\t\"{SECRETS_UPDATED}\": SecretsUpdatedNotification,\n"));
    out.push_str(&format!("\t\"{MCP_AUTH_UPDATED}\": McpAuthUpdatedNotification,\n"));
    out.push_str(&format!("\t\"{DESKTOP_UPDATED}\": DesktopUpdatedNotification,\n"));
    out.push_str(&format!("\t\"{SETTINGS_UPDATED}\": SettingsUpdatedNotification,\n"));
    out.push_str(&format!("\t\"{BROWSER_REQUEST}\": BrowserRequestNotification,\n"));
    out.push_str(&format!("\t\"{BROWSER_CANCELLED}\": BrowserCancelledNotification,\n"));
    out.push_str(&format!("\t\"{BROWSER_DONE}\": BrowserDoneNotification,\n"));
    out.push_str(&format!("\t\"{TERMINAL_LIST}\": TerminalListNotification,\n"));
    out.push_str(&format!("\t\"{TERMINAL_UPDATED}\": TerminalUpdatedNotification,\n"));
    out.push_str(&format!("\t\"{TERMINAL_CLOSED}\": TerminalClosedNotification,\n"));
    out.push_str(&format!("\t\"{TERMINAL_SNAPSHOT}\": TerminalSnapshotNotification,\n"));
    out.push_str(&format!("\t\"{TERMINAL_OUTPUT}\": TerminalOutputNotification,\n"));
    out.push_str(&format!("\t\"{TERMINAL_RESIZED}\": TerminalResizedNotification,\n"));
    out.push_str(&format!("\t\"{PLUGINS_UPDATED}\": PluginsUpdatedNotification,\n"));
    out.push_str(&format!("\t\"{LIMITS_UPDATED}\": LimitsUpdatedNotification,\n"));
    out.push_str(&format!("\t\"{UI_CHANGED}\": UiChangedNotification,\n"));
    out.push_str(&format!("\t\"{NOTIFICATION_SHOW}\": NotificationShowNotification,\n"));
    out.push_str(&format!("\t\"{THREAD_ARCHIVE_PROGRESS}\": ThreadArchiveProgressNotification,\n"));
    out.push_str("};\n");
    out
}

#[test]
fn generated_typescript_is_up_to_date() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(GENERATED);
    let generated = generate();
    if std::env::var_os("QCC_UPDATE_TS").is_some() {
        std::fs::write(&path, &generated).expect("the generated file is writable");
        return;
    }
    let committed = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        committed == generated,
        "{} is stale; run `QCC_UPDATE_TS=1 cargo test -p qcc-protocol --test typescript`",
        path.display()
    );
}
