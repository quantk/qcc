//! The desktop app's settings live in the daemon and change through the
//! `qcc desktop` CLI; this plugin only tells agents how, with the `qcc-desktop`
//! skill. The `qcc-charts` skill tells them what the app's timeline draws from a
//! reply.

use qcc_plugin_sdk::prelude::*;

const SKILL_NAME: &str = "qcc-desktop";
const SKILL_BODY: &str = include_str!("../SKILL.md");
const CHARTS_NAME: &str = "qcc-charts";
const CHARTS_BODY: &str = include_str!("../CHARTS.md");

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
                description: "The qcc app draws ```chart, ```mermaid and ```html blocks of a \
                          reply. Read it before writing a chart, or when numbers would \
                          read better as one."
                    .into(),
                body: CHARTS_BODY.into(),
                on_request: false,
            },
        ]
    }
}

qcc_plugin_sdk::export_plugin!(Desktop);
