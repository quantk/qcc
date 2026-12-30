use std::process::ExitCode;

use anyhow::{Context, bail};
use clap::{Args, Subcommand, ValueEnum};
use qcc_client::Client;
use qcc_client::protocol::desktop::{
    self, AgentsDepth, AgentsSort, Arrangement, BlockScope, DesktopCatalog, DesktopSettings,
    DesktopSlot, Destination, PlacedBlock, SIDE_PANEL_WIDTH, SIDEBAR_WIDTH, TIMELINE_TEXT_PERCENT,
    ZOOM_PERCENT,
};
use qcc_client::protocol::methods::{
    DESKTOP_DEVICE, DesktopGet, DesktopGetParams, DesktopResult, DesktopSet, DesktopSetParams,
    SendMode,
};
use serde::Serialize;

use crate::{out, print_json};

#[derive(Args)]
pub(crate) struct DesktopArgs {
    /// The device whose screen settings (zoom, timeline-text, sidebar-width,
    /// side-panel-width, vim-mode) to show or change: `desktop` (the app on this computer, the
    /// default) or a paired device's id or name (`qcc remote devices`). Other settings
    /// are shared by every device.
    #[arg(long, global = true, value_name = "ID|NAME")]
    device: Option<String>,
    #[command(subcommand)]
    command: DesktopCommand,
}

#[derive(Subcommand)]
pub(crate) enum DesktopCommand {
    /// Print every setting: its value, or the app's default.
    Show,
    /// Change a setting. Open windows follow at once.
    Set {
        key: Key,
        /// Percent for zoom and timeline-text (`125`, `125%`); pixels for widths;
        /// true or false for switches; queue or steer for delivery; direct or all
        /// for agents-depth; started, recent or status for agents-sort.
        value: String,
    },
    /// Go back to the app's default for a setting.
    Unset { key: Key },
    /// Go back to the app's defaults for everything, the layout included: the
    /// shared settings and the device's screen settings.
    Reset,
    /// Which blocks stand in which slots, and moving them.
    #[command(subcommand)]
    Layout(LayoutCommand),
}

#[derive(Subcommand)]
pub(crate) enum LayoutCommand {
    /// Every slot with its blocks in order, then the hidden ones.
    List,
    /// Put a block into a slot: at the end, or at --position.
    Move {
        /// The block's id or title (`metrics`, `Metrics`); `layout list` lists them.
        block: String,
        /// views, views.foot, sidebar, thread.tabs, thread.panel, thread.dock or
        /// thread.composer.
        slot: DesktopSlot,
        /// Where among the slot's blocks, 1 being the first. Default: the last.
        #[arg(long, alias = "order", value_name = "N")]
        position: Option<usize>,
        /// Place a block the app has not published (a plugin turned off).
        #[arg(long)]
        force: bool,
    },
    /// Keep a block at the left end of the panel beside a thread, next to the
    /// summary. `layout move <block> thread.panel` unpins it: then it opens as a tab
    /// from the panel's "+" menu.
    Pin {
        block: String,
        /// Where among the pinned blocks, 1 being the first. Default: the last.
        #[arg(long, value_name = "N")]
        position: Option<usize>,
        /// Pin a block the app has not published (a plugin turned off).
        #[arg(long)]
        force: bool,
    },
    /// Take a block out of the window. It stays in the app's settings to put back.
    Hide {
        block: String,
        #[arg(long)]
        force: bool,
    },
    /// Put a hidden block back where it stands by default.
    Show {
        block: String,
        #[arg(long)]
        force: bool,
    },
    /// Put a block back where it stands by default; without a block, the whole layout.
    Reset { block: Option<String> },
}

/// The settings `set` and `unset` change, by their CLI names.
#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
pub(crate) enum Key {
    /// Scale of the whole window, in percent.
    Zoom,
    /// Size of the timeline's text on top of the zoom, in percent.
    TimelineText,
    /// Width of the sidebar, in pixels.
    SidebarWidth,
    /// Width of the side panel beside a thread, in pixels.
    SidePanelWidth,
    /// Work the window from the keyboard the way Vim is.
    VimMode,
    /// Command that opens a file in an editor; `{file}`, `{line}` and `{column}`
    /// are filled in.
    Editor,
    /// List example plugins with the rest.
    ShowExamplePlugins,
    /// List files git ignores in the Files panel.
    ShowIgnoredFiles,
    /// Show the agent's steps unfolded while it works on them.
    ExpandSteps,
    /// What Enter does while the agent works: queue or steer.
    Delivery,
    /// The Agents list shows archived agents.
    AgentsArchived,
    /// Which descendants the Agents list shows: direct or all.
    AgentsDepth,
    /// How the Agents list is sorted: started, recent or status.
    AgentsSort,
}

const KEYS: [Key; 13] = [
    Key::Zoom,
    Key::TimelineText,
    Key::SidebarWidth,
    Key::SidePanelWidth,
    Key::VimMode,
    Key::Editor,
    Key::ShowExamplePlugins,
    Key::ShowIgnoredFiles,
    Key::ExpandSteps,
    Key::Delivery,
    Key::AgentsArchived,
    Key::AgentsDepth,
    Key::AgentsSort,
];

impl Key {
    /// Kept for each device apart, as [`desktop::ScreenSettings`].
    fn per_device(self) -> bool {
        matches!(
            self,
            Key::Zoom | Key::TimelineText | Key::SidebarWidth | Key::SidePanelWidth | Key::VimMode
        )
    }

    fn name(self) -> String {
        self.to_possible_value().expect("no key is skipped").get_name().to_owned()
    }

    /// The value set, or none for the default.
    fn value(self, settings: &DesktopSettings) -> Option<String> {
        let percent = |value: Option<u32>| value.map(|value| format!("{value}%"));
        match self {
            Key::Zoom => percent(settings.zoom),
            Key::TimelineText => percent(settings.timeline_text),
            Key::SidebarWidth => settings.sidebar_width.map(|width| width.to_string()),
            Key::SidePanelWidth => settings.side_panel_width.map(|width| width.to_string()),
            Key::VimMode => settings.vim_mode.map(|on| on.to_string()),
            Key::Editor => settings.editor.clone(),
            Key::ShowExamplePlugins => settings.show_example_plugins.map(|on| on.to_string()),
            Key::ShowIgnoredFiles => settings.show_ignored_files.map(|on| on.to_string()),
            Key::ExpandSteps => settings.expand_steps.map(|on| on.to_string()),
            Key::Delivery => settings.delivery.map(|mode| send_mode_name(mode).to_owned()),
            Key::AgentsArchived => settings.agents_archived.map(|on| on.to_string()),
            Key::AgentsDepth => settings.agents_depth.map(|depth| depth_name(depth).to_owned()),
            Key::AgentsSort => settings.agents_sort.map(|sort| sort_name(sort).to_owned()),
        }
    }

    /// What the app does with nothing set.
    fn default(self) -> &'static str {
        match self {
            Key::Zoom | Key::TimelineText => "100%",
            Key::SidebarWidth => "280",
            Key::SidePanelWidth => "half of the room",
            Key::Editor => "(found on the system)",
            Key::VimMode
            | Key::ShowExamplePlugins
            | Key::ShowIgnoredFiles
            | Key::ExpandSteps
            | Key::AgentsArchived => "false",
            Key::Delivery => "queue",
            Key::AgentsDepth => "all",
            Key::AgentsSort => "started",
        }
    }

    fn set(self, settings: &mut DesktopSettings, value: &str) -> anyhow::Result<()> {
        match self {
            Key::Zoom => settings.zoom = Some(percent(value, ZOOM_PERCENT)?),
            Key::TimelineText => {
                settings.timeline_text = Some(percent(value, TIMELINE_TEXT_PERCENT)?);
            }
            Key::SidebarWidth => settings.sidebar_width = Some(pixels(value, SIDEBAR_WIDTH)?),
            Key::SidePanelWidth => {
                settings.side_panel_width = Some(pixels(value, SIDE_PANEL_WIDTH)?);
            }
            Key::VimMode => settings.vim_mode = Some(switch(value)?),
            Key::Editor => {
                let command = value.trim();
                if command.is_empty() {
                    bail!(
                        "the editor command is empty; `qcc desktop unset editor` goes back to the default"
                    );
                }
                settings.editor = Some(command.to_owned());
            }
            Key::ShowExamplePlugins => settings.show_example_plugins = Some(switch(value)?),
            Key::ShowIgnoredFiles => settings.show_ignored_files = Some(switch(value)?),
            Key::ExpandSteps => settings.expand_steps = Some(switch(value)?),
            Key::AgentsArchived => settings.agents_archived = Some(switch(value)?),
            Key::Delivery => {
                settings.delivery = Some(match value {
                    "queue" => SendMode::Queue,
                    "steer" => SendMode::Steer,
                    _ => bail!("delivery is queue or steer, not {value:?}"),
                });
            }
            Key::AgentsDepth => {
                settings.agents_depth = Some(match value {
                    "direct" => AgentsDepth::Direct,
                    "all" => AgentsDepth::All,
                    _ => bail!("agents-depth is direct or all, not {value:?}"),
                });
            }
            Key::AgentsSort => {
                settings.agents_sort = Some(match value {
                    "started" => AgentsSort::Started,
                    "recent" => AgentsSort::Recent,
                    "status" => AgentsSort::Status,
                    _ => bail!("agents-sort is started, recent or status, not {value:?}"),
                });
            }
        }
        Ok(())
    }

    fn unset(self, settings: &mut DesktopSettings) {
        match self {
            Key::Zoom => settings.zoom = None,
            Key::TimelineText => settings.timeline_text = None,
            Key::SidebarWidth => settings.sidebar_width = None,
            Key::SidePanelWidth => settings.side_panel_width = None,
            Key::VimMode => settings.vim_mode = None,
            Key::Editor => settings.editor = None,
            Key::ShowExamplePlugins => settings.show_example_plugins = None,
            Key::ShowIgnoredFiles => settings.show_ignored_files = None,
            Key::ExpandSteps => settings.expand_steps = None,
            Key::Delivery => settings.delivery = None,
            Key::AgentsArchived => settings.agents_archived = None,
            Key::AgentsDepth => settings.agents_depth = None,
            Key::AgentsSort => settings.agents_sort = None,
        }
    }
}

fn send_mode_name(mode: SendMode) -> &'static str {
    match mode {
        SendMode::Queue => "queue",
        SendMode::Steer => "steer",
    }
}

fn depth_name(depth: AgentsDepth) -> &'static str {
    match depth {
        AgentsDepth::Direct => "direct",
        AgentsDepth::All => "all",
    }
}

fn sort_name(sort: AgentsSort) -> &'static str {
    match sort {
        AgentsSort::Started => "started",
        AgentsSort::Recent => "recent",
        AgentsSort::Status => "status",
    }
}

fn bounded(value: u32, (min, max): (u32, u32), unit: &str) -> anyhow::Result<u32> {
    if !(min..=max).contains(&value) {
        bail!("{value}{unit} is out of bounds: from {min}{unit} to {max}{unit}");
    }
    Ok(value)
}

/// `125`, `125%` and `1.25` are all 125%.
fn percent(value: &str, bounds: (u32, u32)) -> anyhow::Result<u32> {
    let text = value.trim().trim_end_matches('%');
    let number: f64 = text.parse().with_context(|| format!("{value:?} is not a percentage"))?;
    let number = if text.contains('.') && number <= 10.0 { number * 100.0 } else { number };
    bounded(number.round() as u32, bounds, "%")
}

fn pixels(value: &str, bounds: (u32, u32)) -> anyhow::Result<u32> {
    let text = value.trim().trim_end_matches("px");
    let number = text.parse().with_context(|| format!("{value:?} is not a width in pixels"))?;
    bounded(number, bounds, "px")
}

fn switch(value: &str) -> anyhow::Result<bool> {
    match value {
        "true" | "on" | "yes" | "1" => Ok(true),
        "false" | "off" | "no" | "0" => Ok(false),
        _ => bail!("{value:?} is not true or false"),
    }
}

/// The block a name means: its id, or else a title, case aside. Without a catalog,
/// or with `force`, a name the catalog lacks is taken as an id.
fn block_id(catalog: Option<&DesktopCatalog>, name: &str, force: bool) -> anyhow::Result<String> {
    let Some(catalog) = catalog.filter(|catalog| !catalog.blocks.is_empty()) else {
        return Ok(name.to_owned());
    };
    if catalog.block(name).is_some() {
        return Ok(name.to_owned());
    }
    let titled: Vec<_> =
        catalog.blocks.iter().filter(|block| block.title.eq_ignore_ascii_case(name)).collect();
    match titled.as_slice() {
        [block] => Ok(block.id.clone()),
        [] if force => Ok(name.to_owned()),
        [] => bail!(
            "the app has no block {name:?}; `qcc desktop layout list` lists them (--force \
             places it anyway, for a plugin's block that is off now)"
        ),
        many => {
            let ids: Vec<&str> = many.iter().map(|block| block.id.as_str()).collect();
            bail!("{name:?} is the title of several blocks; name one by id: {}", ids.join(", "))
        }
    }
}

#[derive(Serialize)]
struct LayoutJson {
    /// False until the app has published its blocks; then only stored places show.
    published: bool,
    #[serde(flatten)]
    arrangement: Arrangement,
}

pub(crate) async fn run(
    client: &Client,
    args: DesktopArgs,
    json: bool,
) -> anyhow::Result<ExitCode> {
    let DesktopArgs { device, command } = args;
    let DesktopResult { mut settings, device: shown, catalog } =
        client.call::<DesktopGet>(DesktopGetParams { device: device.clone() }).await?;
    match command {
        DesktopCommand::Show => {
            if json {
                print_json(&DesktopResult { settings, device: shown, catalog })?;
                return Ok(ExitCode::SUCCESS);
            }
            let name = if shown.id == DESKTOP_DEVICE {
                shown.id.clone()
            } else {
                format!("{} ({})", shown.name, shown.id)
            };
            out(format!("{:<22} {name}", "device"));
            for key in KEYS {
                let value = match key.value(&settings) {
                    Some(value) => value,
                    None => format!("{}  (default)", key.default()),
                };
                let scope = if key.per_device() { "  [this device]" } else { "" };
                out(format!("{:<22} {value}{scope}", key.name()));
            }
            let moved = settings.layout.len();
            out(format!(
                "{:<22} {}",
                "layout",
                if moved == 0 {
                    "default (`qcc desktop layout list` shows it)".to_owned()
                } else {
                    format!("{moved} block(s) moved (`qcc desktop layout list` shows them)")
                }
            ));
            return Ok(ExitCode::SUCCESS);
        }
        DesktopCommand::Set { key, value } => key.set(&mut settings, &value)?,
        DesktopCommand::Unset { key } => key.unset(&mut settings),
        DesktopCommand::Reset => settings = DesktopSettings::default(),
        DesktopCommand::Layout(LayoutCommand::List) => {
            print_layout(&settings, catalog.as_ref(), json)?;
            return Ok(ExitCode::SUCCESS);
        }
        DesktopCommand::Layout(command) => {
            settings.layout = change_layout(&settings, catalog.as_ref(), command)?;
        }
    }
    let result = client.call::<DesktopSet>(DesktopSetParams { settings, device }).await?;
    if json {
        print_json(&result)?;
    }
    Ok(ExitCode::SUCCESS)
}

fn index(position: Option<usize>) -> anyhow::Result<Option<usize>> {
    match position {
        Some(0) => bail!("positions start at 1"),
        _ => Ok(position.map(|position| position - 1)),
    }
}

fn change_layout(
    settings: &DesktopSettings,
    catalog: Option<&DesktopCatalog>,
    command: LayoutCommand,
) -> anyhow::Result<std::collections::BTreeMap<String, desktop::BlockPlacement>> {
    let empty = DesktopCatalog::default();
    let known = catalog.unwrap_or(&empty);
    let layout = &settings.layout;
    let moved = match command {
        LayoutCommand::List => unreachable!("listing changes nothing"),
        LayoutCommand::Move { block, slot, position, force } => {
            let id = block_id(catalog, &block, force)?;
            desktop::move_block(known, layout, &id, Destination::Slot(slot), index(position)?)
        }
        LayoutCommand::Pin { block, position, force } => {
            let id = block_id(catalog, &block, force)?;
            desktop::move_block(known, layout, &id, Destination::Pinned, index(position)?)
        }
        LayoutCommand::Hide { block, force } => {
            let id = block_id(catalog, &block, force)?;
            desktop::move_block(known, layout, &id, Destination::Hidden, None)
        }
        LayoutCommand::Show { block, force } => {
            let id = block_id(catalog, &block, force)?;
            let mut next = layout.clone();
            next.remove(&id);
            if let Some(block) = known.block(&id)
                && block.placement.slot.is_none()
            {
                bail!(
                    "{id} has no place by default; put it somewhere with `qcc desktop layout \
                     move {id} <slot>`"
                );
            }
            Ok(next)
        }
        LayoutCommand::Reset { block: None } => Ok(Default::default()),
        LayoutCommand::Reset { block: Some(block) } => {
            let id = block_id(catalog, &block, true)?;
            let mut next = layout.clone();
            next.remove(&id);
            Ok(next)
        }
    };
    moved.map_err(anyhow::Error::msg)
}

fn print_layout(
    settings: &DesktopSettings,
    catalog: Option<&DesktopCatalog>,
    json: bool,
) -> anyhow::Result<()> {
    let empty = DesktopCatalog::default();
    let arrangement = desktop::arrange(catalog.unwrap_or(&empty), &settings.layout);
    if json {
        return print_json(&LayoutJson { published: catalog.is_some(), arrangement });
    }
    if catalog.is_none() {
        out("The app has not published its blocks yet: only places set here are shown.");
        out("");
    }
    let line = |block: &PlacedBlock| {
        let title = block.title.as_deref().unwrap_or("");
        let mut tags = Vec::new();
        if block.scope == Some(BlockScope::Thread) {
            tags.push("thread");
        }
        if block.placement.is_pinned() {
            tags.push("pinned");
        }
        if block.moved {
            tags.push("moved");
        }
        let tags = if tags.is_empty() { String::new() } else { format!("  ({})", tags.join(", ")) };
        format!("  {:<24} {title}{tags}", block.id)
    };
    for slots in &arrangement.slots {
        let slot = slots.slot;
        let kind = match slot.provides() {
            BlockScope::App => "app",
            BlockScope::Thread => "thread",
        };
        out(format!("{slot}  [{kind}] {}", slot.description()));
        if slots.blocks.is_empty() {
            out("  (empty)");
        }
        for block in &slots.blocks {
            out(line(block));
        }
    }
    out("hidden");
    if arrangement.hidden.is_empty() {
        out("  (none)");
    }
    for block in &arrangement.hidden {
        out(line(block));
    }
    if !arrangement.absent.is_empty() {
        out("kept for blocks the app does not have now");
        for block in &arrangement.absent {
            let place = block.placement.slot.map_or("hidden".to_owned(), |slot| slot.to_string());
            out(format!("  {:<24} {place}", block.id));
        }
    }
    Ok(())
}
