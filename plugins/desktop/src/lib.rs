//! The desktop app's settings live in the daemon and change through the
//! `qcc desktop` CLI; this plugin only tells agents how, with the `qcc-desktop`
//! skill. Every session also starts with a short list of what the app's timeline
//! draws from a reply, and the `qcc-charts` skill holds the details. The
//! `qcc-browser` skill is about the page beside the thread and `qcc browser`, and
//! `qcc-terminal` about the thread's terminals and `qcc terminal`.

use qcc_plugin_sdk::prelude::*;

const SKILL_NAME: &str = "qcc-desktop";
const SKILL_BODY: &str = include_str!("../SKILL.md");
const CHARTS_NAME: &str = "qcc-charts";
const CHARTS_BODY: &str = include_str!("../CHARTS.md");
const BROWSER_NAME: &str = "qcc-browser";
const BROWSER_BODY: &str = include_str!("../BROWSER.md");
const TERMINAL_NAME: &str = "qcc-terminal";
const TERMINAL_BODY: &str = include_str!("../TERMINAL.md");
/// Part of every session's context, so it has to stay short.
const TIMELINE: &str = include_str!("../CONTEXT.md");

#[derive(Default)]
struct Desktop;

impl Plugin for Desktop {
    fn skills(&self) -> Vec<SkillInfo> {
        vec![
            SkillInfo {
                name: SKILL_NAME.into(),
                description: "How to look at and change the qcc desktop app for the user: move, \
                          hide or reset its blocks (tabs, panels, screens), set zoom, widths, \
                          editor and other preferences with `qcc desktop`. Read it when the \
                          user asks to change how the qcc app looks or is arranged."
                    .into(),
                body: SKILL_BODY.into(),
                on_request: false,
            },
            SkillInfo {
                name: CHARTS_NAME.into(),
                description: "The format of the ```chart blocks the qcc app draws, and when \
                          to pick a chart, table, diagram or page. Read it before writing \
                          a chart."
                    .into(),
                body: CHARTS_BODY.into(),
                on_request: false,
            },
            SkillInfo {
                name: BROWSER_NAME.into(),
                description: "How to see and use a web page in the qcc app's browser, the \
                          same page the user has beside the thread: open, snapshot, \
                          click, type and take screenshots with `qcc browser`. Read it \
                          to check a frontend change or look at a dev server."
                    .into(),
                body: BROWSER_BODY.into(),
                on_request: false,
            },
            SkillInfo {
                name: TERMINAL_NAME.into(),
                description: "How to use the terminals the user has beside the thread in the \
                          qcc app: run dev servers, logs, watching tests, REPLs and \
                          interactive programs where both of you see them and can type, \
                          with `qcc terminal`. Read it before starting something that \
                          keeps running or asks for input; ordinary commands stay in \
                          your own shell."
                    .into(),
                body: TERMINAL_BODY.into(),
                on_request: false,
            },
        ]
    }

    fn on_session_opening(&mut self, _opening: SessionOpening) -> Result<SessionContext, String> {
        Ok(SessionContext { text: Some(TIMELINE.trim_end().into()), replaces_memory: false })
    }
}

qcc_plugin_sdk::export_plugin!(Desktop);
