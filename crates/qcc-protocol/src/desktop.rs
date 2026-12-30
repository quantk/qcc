//! What the user chose for the desktop app: its block layout, widths, scales and a
//! few defaults. The daemon keeps them so the CLI (and through it agents) can change
//! them and every open window follows at once.
//!
//! The blocks themselves are the app's: built-in modules and plugins' views. The app
//! publishes their catalog (`desktop.publish`), which the CLI checks names against.
//! The slots blocks stand in are fixed, and listed here.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::methods::SendMode;

/// The bounds the app keeps these within; `apps/desktop/src/state/layout.ts` and
/// `state/zoom.ts` hold the same.
pub const SIDEBAR_WIDTH: (u32, u32) = (200, 520);
pub const SIDE_PANEL_WIDTH: (u32, u32) = (260, 1000);
pub const ZOOM_PERCENT: (u32, u32) = (50, 200);
pub const TIMELINE_TEXT_PERCENT: (u32, u32) = (85, 150);

/// Every field absent means the app's default; only what the user changed is kept.
///
/// The fields of [`ScreenSettings`] are kept for each device apart, as they suit
/// its screen; the rest are shared by every device.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct DesktopSettings {
    /// Places chosen for blocks, by block id; a block not here stands where it
    /// says by default. Places of blocks the app does not have now are kept for
    /// when they come back.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub layout: BTreeMap<String, BlockPlacement>,
    /// In pixels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sidebar_width: Option<u32>,
    /// In pixels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side_panel_width: Option<u32>,
    /// The whole window's scale, in percent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zoom: Option<u32>,
    /// The timeline's text on top of `zoom`, in percent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeline_text: Option<u32>,
    /// The window is worked from the keyboard the way Vim is, with a mode for typing and
    /// one where letters are commands.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vim_mode: Option<bool>,
    /// The command that opens a file in the user's editor; `{file}`, `{line}` and
    /// `{column}` are filled in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub editor: Option<String>,
    /// Example plugins are listed with the rest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show_example_plugins: Option<bool>,
    /// The Files panel lists files git ignores.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show_ignored_files: Option<bool>,
    /// The timeline shows the agent's steps unfolded while it works on them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expand_steps: Option<bool>,
    /// What Enter does with a message while the agent works.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivery: Option<SendMode>,
    /// The Agents list shows archived agents.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agents_archived: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agents_depth: Option<AgentsDepth>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agents_sort: Option<AgentsSort>,
}

/// The settings each device keeps for itself: what suits a phone's screen does
/// not suit a monitor's, and it has no keyboard.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScreenSettings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sidebar_width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side_panel_width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zoom: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeline_text: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vim_mode: Option<bool>,
}

impl ScreenSettings {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

impl DesktopSettings {
    pub fn screen(&self) -> ScreenSettings {
        ScreenSettings {
            sidebar_width: self.sidebar_width,
            side_panel_width: self.side_panel_width,
            zoom: self.zoom,
            timeline_text: self.timeline_text,
            vim_mode: self.vim_mode,
        }
    }

    /// These settings without the screen's.
    pub fn shared(&self) -> DesktopSettings {
        self.clone().with_screen(ScreenSettings::default())
    }

    pub fn with_screen(self, screen: ScreenSettings) -> DesktopSettings {
        let ScreenSettings { sidebar_width, side_panel_width, zoom, timeline_text, vim_mode } =
            screen;
        DesktopSettings { sidebar_width, side_panel_width, zoom, timeline_text, vim_mode, ..self }
    }
}

/// Which descendants the Agents list shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum AgentsDepth {
    Direct,
    All,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum AgentsSort {
    Started,
    Recent,
    Status,
}

/// Where a block stands. `slot` null: hidden.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct BlockPlacement {
    pub slot: Option<DesktopSlot>,
    /// Lower first within the slot. In the side panel a negative one pins the block
    /// at the left end; the others are offered in its "+" menu.
    pub order: i32,
}

impl BlockPlacement {
    pub fn is_pinned(&self) -> bool {
        self.slot == Some(DesktopSlot::ThreadPanel) && self.order < 0
    }
}

/// Where [`move_block`] puts a block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Destination {
    Slot(DesktopSlot),
    /// The left end of the side panel, in view beside whatever is open there.
    Pinned,
    Hidden,
}

impl Destination {
    fn slot(self) -> Option<DesktopSlot> {
        match self {
            Self::Slot(slot) => Some(slot),
            Self::Pinned => Some(DesktopSlot::ThreadPanel),
            Self::Hidden => None,
        }
    }
}

/// The places of the window blocks stand in.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, specta::Type,
)]
pub enum DesktopSlot {
    #[serde(rename = "views")]
    Views,
    #[serde(rename = "views.foot")]
    ViewsFoot,
    #[serde(rename = "sidebar")]
    Sidebar,
    #[serde(rename = "thread.tabs")]
    ThreadTabs,
    #[serde(rename = "thread.panel")]
    ThreadPanel,
    #[serde(rename = "thread.dock")]
    ThreadDock,
    #[serde(rename = "thread.composer")]
    ThreadComposer,
}

impl DesktopSlot {
    /// In the order the app's settings list them.
    pub const ALL: [DesktopSlot; 7] = [
        Self::Views,
        Self::ViewsFoot,
        Self::Sidebar,
        Self::ThreadTabs,
        Self::ThreadPanel,
        Self::ThreadDock,
        Self::ThreadComposer,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Views => "views",
            Self::ViewsFoot => "views.foot",
            Self::Sidebar => "sidebar",
            Self::ThreadTabs => "thread.tabs",
            Self::ThreadPanel => "thread.panel",
            Self::ThreadDock => "thread.dock",
            Self::ThreadComposer => "thread.composer",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Views => "screens: buttons at the top of the sidebar",
            Self::ViewsFoot => "setup screens: buttons at the foot of the sidebar",
            Self::Sidebar => "sections at the bottom of the sidebar",
            Self::ThreadTabs => "tabs over the conversation, in its place",
            Self::ThreadPanel => "the panel beside a thread: its \"+\" menu, or pinned",
            Self::ThreadDock => "panels pinned above the composer",
            Self::ThreadComposer => "chips beside the composer",
        }
    }

    /// A thread slot has a thread to show, so a thread's block fits there; app
    /// blocks fit anywhere.
    pub fn provides(self) -> BlockScope {
        match self {
            Self::Views | Self::ViewsFoot | Self::Sidebar => BlockScope::App,
            _ => BlockScope::Thread,
        }
    }

    pub fn fits(self, scope: BlockScope) -> bool {
        scope == BlockScope::App || self.provides() == BlockScope::Thread
    }
}

impl std::fmt::Display for DesktopSlot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::str::FromStr for DesktopSlot {
    type Err = String;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        Self::ALL.into_iter().find(|slot| slot.as_str() == name).ok_or_else(|| {
            let known: Vec<&str> = Self::ALL.iter().map(|slot| slot.as_str()).collect();
            format!("{name:?} is not a slot; slots are {}", known.join(", "))
        })
    }
}

/// What a block shows: something of the app, or something of one thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum BlockScope {
    App,
    Thread,
}

/// The blocks the app has, as it last published them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct DesktopCatalog {
    pub blocks: Vec<DesktopBlock>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct DesktopBlock {
    pub id: String,
    pub title: String,
    pub scope: BlockScope,
    /// Where it stands unless the layout says otherwise.
    pub placement: BlockPlacement,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    /// The plugin that contributes it; absent for the app's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin: Option<String>,
}

impl DesktopCatalog {
    pub fn block(&self, id: &str) -> Option<&DesktopBlock> {
        self.blocks.iter().find(|block| block.id == id)
    }
}

fn within(name: &str, value: Option<u32>, (min, max): (u32, u32)) -> Result<(), String> {
    match value {
        Some(value) if !(min..=max).contains(&value) => {
            Err(format!("{name} must be between {min} and {max}, not {value}"))
        }
        _ => Ok(()),
    }
}

impl DesktopSettings {
    /// What the app could not show. Places of blocks the catalog does not name are
    /// not checked: the block may be a plugin's that is off now.
    pub fn check(&self, catalog: Option<&DesktopCatalog>) -> Result<(), String> {
        within("the sidebar width", self.sidebar_width, SIDEBAR_WIDTH)?;
        within("the side panel width", self.side_panel_width, SIDE_PANEL_WIDTH)?;
        within("the zoom", self.zoom, ZOOM_PERCENT)?;
        within("the timeline text size", self.timeline_text, TIMELINE_TEXT_PERCENT)?;
        if let Some(editor) = &self.editor
            && (editor.trim().is_empty() || editor.contains('\n'))
        {
            return Err("the editor command must be one line, not empty".into());
        }
        for (id, placement) in &self.layout {
            if id.trim().is_empty() {
                return Err("a block id cannot be empty".into());
            }
            let (Some(slot), Some(block)) = (placement.slot, catalog.and_then(|c| c.block(id)))
            else {
                continue;
            };
            if !slot.fits(block.scope) {
                return Err(format!(
                    "{id} shows one thread's content and cannot stand in {slot}, which has no \
                     thread; put it in a thread slot (thread.tabs, thread.panel, thread.dock, \
                     thread.composer)"
                ));
            }
        }
        Ok(())
    }
}

/// A block as the layout places it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlacedBlock {
    pub id: String,
    /// Absent for a block the layout names but the catalog does not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<BlockScope>,
    pub placement: BlockPlacement,
    /// The layout moved it from its default place.
    pub moved: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlotBlocks {
    pub slot: DesktopSlot,
    /// In order.
    pub blocks: Vec<PlacedBlock>,
}

impl Arrangement {
    pub fn slot(&self, slot: DesktopSlot) -> &[PlacedBlock] {
        self.slots.iter().find(|s| s.slot == slot).map_or(&[], |s| &s.blocks)
    }

    /// Where the layout puts a block of the catalog.
    pub fn block(&self, id: &str) -> Option<&PlacedBlock> {
        self.slots.iter().flat_map(|s| &s.blocks).chain(&self.hidden).find(|b| b.id == id)
    }
}

/// The layout as the app draws it, mirroring `arrange` in
/// `apps/desktop/src/state/blocks.ts`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Arrangement {
    /// Every slot, in order.
    pub slots: Vec<SlotBlocks>,
    pub hidden: Vec<PlacedBlock>,
    /// Places kept for blocks the app does not have now.
    pub absent: Vec<PlacedBlock>,
}

/// A stored place that no longer fits the block is ignored, as in the app.
fn placement_of(block: &DesktopBlock, layout: &BTreeMap<String, BlockPlacement>) -> BlockPlacement {
    match layout.get(&block.id) {
        Some(chosen) if chosen.slot.is_none_or(|slot| slot.fits(block.scope)) => *chosen,
        _ => block.placement,
    }
}

pub fn arrange(catalog: &DesktopCatalog, layout: &BTreeMap<String, BlockPlacement>) -> Arrangement {
    let mut placed: Vec<PlacedBlock> = catalog
        .blocks
        .iter()
        .map(|block| {
            let placement = placement_of(block, layout);
            PlacedBlock {
                id: block.id.clone(),
                title: Some(block.title.clone()),
                scope: Some(block.scope),
                placement,
                moved: placement != block.placement,
            }
        })
        .collect();
    placed.sort_by(|a, b| a.placement.order.cmp(&b.placement.order).then_with(|| a.id.cmp(&b.id)));
    let mut slots: Vec<SlotBlocks> = DesktopSlot::ALL
        .iter()
        .map(|slot| SlotBlocks { slot: *slot, blocks: Vec::new() })
        .collect();
    let mut hidden = Vec::new();
    for block in placed {
        match block.placement.slot {
            Some(slot) => {
                slots.iter_mut().find(|s| s.slot == slot).expect("every slot").blocks.push(block)
            }
            None => hidden.push(block),
        }
    }
    hidden.sort_by(|a, b| a.id.cmp(&b.id));
    let absent = layout
        .iter()
        .filter(|(id, _)| catalog.block(id).is_none())
        .map(|(id, placement)| PlacedBlock {
            id: id.clone(),
            title: None,
            scope: None,
            placement: *placement,
            moved: true,
        })
        .collect();
    Arrangement { slots, hidden, absent }
}

/// Gaps between orders, so a block arriving later can stand between.
const STEP: i32 = 10;

/// Move `id` to `index` among the other blocks there (the end when absent), as
/// `moveBlock` in the app does; the side panel's pinned blocks and the rest of it
/// count apart. Every block there gets its order written down, so the order seen is
/// the order that stays, and places equal to a block's default are dropped.
///
/// A block the catalog does not name is placed as asked, after the others
/// unless `index` says otherwise.
pub fn move_block(
    catalog: &DesktopCatalog,
    layout: &BTreeMap<String, BlockPlacement>,
    id: &str,
    to: Destination,
    index: Option<usize>,
) -> Result<BTreeMap<String, BlockPlacement>, String> {
    if let (Some(block), Some(slot)) = (catalog.block(id), to.slot())
        && !slot.fits(block.scope)
    {
        return Err(format!(
            "{id} shows one thread's content and cannot stand in {slot}, which has no thread"
        ));
    }
    let mut next = layout.clone();
    let Some(slot) = to.slot() else {
        next.insert(id.to_owned(), BlockPlacement { slot: None, order: 0 });
        return Ok(prune(catalog, next));
    };
    // Blocks the app does not have now stand in the slot too, by their kept order.
    let pinned = to == Destination::Pinned;
    let mut members: Vec<(i32, String)> = arrange(catalog, layout)
        .slot(slot)
        .iter()
        .filter(|b| b.placement.is_pinned() == pinned)
        .map(|b| (b.placement.order, b.id.clone()))
        .collect();
    members.extend(
        layout
            .iter()
            .filter(|(other, place)| {
                catalog.block(other).is_none()
                    && place.slot == Some(slot)
                    && place.is_pinned() == pinned
            })
            .map(|(other, place)| (place.order, other.clone())),
    );
    members.sort();
    let mut others: Vec<String> =
        members.into_iter().map(|(_, other)| other).filter(|other| other != id).collect();
    let at = index.unwrap_or(others.len()).min(others.len());
    others.insert(at, id.to_owned());
    let order_of = |position: usize| i32::try_from(position).unwrap_or(i32::MAX / STEP) * STEP;
    let first = if pinned { -order_of(others.len()) } else { 0 };
    for (position, member) in others.into_iter().enumerate() {
        let order = first + order_of(position);
        next.insert(member, BlockPlacement { slot: Some(slot), order });
    }
    Ok(prune(catalog, next))
}

fn prune(
    catalog: &DesktopCatalog,
    mut layout: BTreeMap<String, BlockPlacement>,
) -> BTreeMap<String, BlockPlacement> {
    layout.retain(|id, placement| {
        catalog.block(id).is_none_or(|block| block.placement != *placement)
    });
    layout
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(id: &str, scope: BlockScope, slot: Option<DesktopSlot>, order: i32) -> DesktopBlock {
        DesktopBlock {
            id: id.into(),
            title: id.to_uppercase(),
            scope,
            placement: BlockPlacement { slot, order },
            hint: None,
            plugin: None,
        }
    }

    fn catalog() -> DesktopCatalog {
        DesktopCatalog {
            blocks: vec![
                block("threads", BlockScope::App, Some(DesktopSlot::Views), 0),
                block("metrics", BlockScope::App, Some(DesktopSlot::Views), 10),
                block("files", BlockScope::Thread, Some(DesktopSlot::ThreadPanel), 0),
                block("changes", BlockScope::Thread, Some(DesktopSlot::ThreadPanel), 10),
                block("extra", BlockScope::App, None, 0),
            ],
        }
    }

    fn ids(arrangement: &Arrangement, slot: DesktopSlot) -> Vec<String> {
        arrangement.slot(slot).iter().map(|block| block.id.clone()).collect()
    }

    #[test]
    fn slots_have_the_apps_names() {
        for slot in DesktopSlot::ALL {
            assert_eq!(serde_json::to_value(slot).unwrap(), slot.as_str());
            assert_eq!(slot.as_str().parse::<DesktopSlot>(), Ok(slot));
        }
        assert!("nowhere".parse::<DesktopSlot>().unwrap_err().contains("thread.panel"));
    }

    #[test]
    fn moving_a_block_writes_down_the_slots_order_and_forgets_defaults() {
        let catalog = catalog();
        let layout = BTreeMap::new();
        let moved =
            move_block(&catalog, &layout, "metrics", Destination::Slot(DesktopSlot::Sidebar), None)
                .unwrap();
        assert_eq!(moved.len(), 1);
        assert_eq!(moved["metrics"], BlockPlacement { slot: Some(DesktopSlot::Sidebar), order: 0 });
        let arrangement = arrange(&catalog, &moved);
        assert_eq!(ids(&arrangement, DesktopSlot::Sidebar), ["metrics"]);
        assert!(arrangement.block("metrics").is_some_and(|b| b.moved));

        let first = move_block(
            &catalog,
            &layout,
            "changes",
            Destination::Slot(DesktopSlot::ThreadPanel),
            Some(0),
        )
        .unwrap();
        assert_eq!(ids(&arrange(&catalog, &first), DesktopSlot::ThreadPanel), ["changes", "files"]);

        // Back where it stood by default: nothing is left to remember.
        let back =
            move_block(&catalog, &moved, "metrics", Destination::Slot(DesktopSlot::Views), None)
                .unwrap();
        assert!(back.is_empty());
    }

    #[test]
    fn pinned_blocks_of_the_side_panel_are_ordered_apart() {
        let catalog = catalog();
        let pin = |layout: &BTreeMap<_, _>, id, index| {
            move_block(&catalog, layout, id, Destination::Pinned, index).unwrap()
        };
        let one = pin(&BTreeMap::new(), "changes", None);
        assert_eq!(one["changes"].order, -10);
        // The one that did not move keeps its default place.
        assert_eq!(one.len(), 1);
        let both = pin(&one, "files", Some(0));
        assert_eq!((both["files"].order, both["changes"].order), (-20, -10));
        assert!(arrange(&catalog, &both).block("files").unwrap().placement.is_pinned());

        let panel = Destination::Slot(DesktopSlot::ThreadPanel);
        let back = move_block(&catalog, &both, "files", panel, None).unwrap();
        assert_eq!(back, one);
    }

    #[test]
    fn a_thread_block_stays_out_of_app_slots() {
        let catalog = catalog();
        let error = move_block(
            &catalog,
            &BTreeMap::new(),
            "files",
            Destination::Slot(DesktopSlot::Sidebar),
            None,
        )
        .unwrap_err();
        assert!(error.contains("files"), "{error}");

        let mut settings = DesktopSettings::default();
        settings
            .layout
            .insert("files".into(), BlockPlacement { slot: Some(DesktopSlot::Views), order: 0 });
        assert!(settings.check(Some(&catalog)).is_err());
        // Without a catalog the block's scope is unknown, so the place is kept.
        assert!(settings.check(None).is_ok());
    }

    #[test]
    fn hiding_and_showing() {
        let catalog = catalog();
        let hidden =
            move_block(&catalog, &BTreeMap::new(), "metrics", Destination::Hidden, None).unwrap();
        let arrangement = arrange(&catalog, &hidden);
        assert_eq!(ids(&arrangement, DesktopSlot::Views), ["threads"]);
        let hidden_ids: Vec<&str> = arrangement.hidden.iter().map(|b| b.id.as_str()).collect();
        assert_eq!(hidden_ids, ["extra", "metrics"]);
    }

    #[test]
    fn places_of_absent_blocks_are_kept_and_counted() {
        let catalog = catalog();
        let mut layout = BTreeMap::new();
        layout.insert(
            "plugin.view".to_owned(),
            BlockPlacement { slot: Some(DesktopSlot::Sidebar), order: 0 },
        );
        let moved =
            move_block(&catalog, &layout, "metrics", Destination::Slot(DesktopSlot::Sidebar), None)
                .unwrap();
        assert_eq!(moved["plugin.view"].order, 0);
        assert_eq!(moved["metrics"].order, 10);
        assert_eq!(arrange(&catalog, &moved).absent.len(), 1);

        // Unknown to an empty catalog, a block is still placed as asked.
        let blind = move_block(
            &DesktopCatalog::default(),
            &BTreeMap::new(),
            "metrics",
            Destination::Slot(DesktopSlot::Sidebar),
            None,
        )
        .unwrap();
        assert_eq!(blind["metrics"].slot, Some(DesktopSlot::Sidebar));
    }

    #[test]
    fn screen_settings_split_off_and_back() {
        let settings = DesktopSettings {
            zoom: Some(125),
            sidebar_width: Some(300),
            editor: Some("code".into()),
            ..Default::default()
        };
        let screen = settings.screen();
        assert_eq!(
            screen,
            ScreenSettings { zoom: Some(125), sidebar_width: Some(300), ..Default::default() }
        );
        let shared = settings.shared();
        assert_eq!(shared, DesktopSettings { editor: Some("code".into()), ..Default::default() });
        assert_eq!(shared.with_screen(screen), settings);
    }

    #[test]
    fn values_out_of_bounds_are_refused() {
        let settings = DesktopSettings { zoom: Some(500), ..Default::default() };
        assert!(settings.check(None).unwrap_err().contains("zoom"));
        let settings = DesktopSettings { sidebar_width: Some(300), ..Default::default() };
        assert!(settings.check(None).is_ok());
        let settings = DesktopSettings { editor: Some("  ".into()), ..Default::default() };
        assert!(settings.check(None).is_err());
    }
}
