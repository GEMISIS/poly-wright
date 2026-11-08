//! Drawing a [`PanelView`]: the header row, the layout, and each
//! component with its packs.
//!
//! Layouts take their natural height inside the panel's own vertical
//! scroll and never more than the room's width: a horizontal split
//! stacks when its halves would be too narrow, a grid drops columns,
//! views wrap or cut their text, and nothing scrolls sideways.

use std::sync::Arc;

use egui::{Id, Ui, vec2};
use panel_spec::slice::ModelSlice;
use panel_spec::spec::{Direction, Grid, Layout, Split, Tab};
use panel_spec::{Source, Where};
use serde_json::{Map, Value, json};

use super::{Instance, PanelView};
use crate::controls;
use crate::enforce::{Bound, apply_write, enforce};
use crate::fields::{humanize, plural};
use crate::host::{FrameOutput, PanelHost, RefreshRequest, Submission};
use crate::pack::{PackCx, PackOutput, RunRequest};
use crate::playback;
use crate::states;
use crate::theme::Theme;
use crate::view::{Props, SHARED, ViewCx, ViewNeeds, ViewResponse, panel_origin};
use crate::views::card;

/// The narrowest a pane of a split is allowed to be before it stacks.
pub const MIN_PANE: f32 = 220.0;
/// The narrowest a cell of a grid gets.
pub const MIN_CELL: f32 = 220.0;

/// The width a side-by-side pane is given before the other gets less:
/// a list of rows reads poorly narrower than this.
pub const COMFORTABLE_PANE: f32 = 320.0;
/// What side-by-side panes leave under them, for their cards' edges.
pub const PANE_INSET: f32 = 4.0;
/// The shortest a room is for each side-by-side pane to scroll on its own;
/// in less, the panes take their natural height in the panel's scroll.
pub const MIN_PANE_HEIGHT: f32 = 240.0;

/// One pane of a split: where it goes, how high it scrolls (none: it
/// takes its natural height), what it shows and its path in the layout.
struct Pane<'l> {
    rect: egui::Rect,
    scroll: Option<f32>,
    layout: &'l Layout,
    path: String,
}

/// The least height of each half of a vertical split before it stacks.
pub const MIN_HALF_HEIGHT: f32 = 180.0;

/// The heights of a vertical split's two panes in `room` with `gap`
/// between, `ratio` going to the first, each at least
/// [`MIN_HALF_HEIGHT`]; none when the room has no finite height or too
/// little for two. A pane that needs more than its share (`least`, each
/// pane's: an editor's pinned controls over the least of its view) takes
/// it from the other, as far as the other keeps its own least; when both
/// can't, the second (under, and so the one to fall out of view) wins,
/// squeezing the first down to [`MIN_SQUEEZED_HEIGHT`] (live run 13's
/// animation under its sheet, at 1200 x 800, was cropped with its
/// transport out of its pane while the sheet kept 180 points).
pub fn pane_heights(room: f32, gap: f32, ratio: f32, least: [f32; 2]) -> Option<(f32, f32)> {
    let left = room - gap;
    if !left.is_finite() || left < MIN_HALF_HEIGHT * 2.0 {
        return None;
    }
    let most = left - MIN_HALF_HEIGHT;
    let a = least[0].clamp(MIN_HALF_HEIGHT, most);
    let b = least[1].clamp(MIN_HALF_HEIGHT, left - MIN_SQUEEZED_HEIGHT);
    let floor = MIN_HALF_HEIGHT.min(left - b);
    let share = left * ratio.clamp(0.1, 0.9);
    let first = share.max(a).min(left - b).clamp(floor, most);
    // A first pane that needs more than [`MIN_HALF_HEIGHT`] leaves the
    // second (a sprite's whole notice over its pinned controls) takes it
    // from a second that needs less, down to [`MIN_SQUEEZED_HEIGHT`].
    let kept = least[1].max(MIN_SQUEEZED_HEIGHT);
    let first = match least[0] > most {
        true => first.max(least[0].min(left - kept)),
        false => first,
    };
    Some((first, left - first))
}

/// The least the first half of a vertical split keeps when the second
/// needs more than [`MIN_HALF_HEIGHT`] leaves it.
pub const MIN_SQUEEZED_HEIGHT: f32 = 120.0;

/// The least height a view keeps in a pane over its pinned controls when
/// the pane is sized: a row over its picture, the least picture and the
/// row under it.
pub const LEAST_VIEW: f32 = 200.0;
/// What a pane's card takes around what it holds.
pub const CARD_CHROME: f32 = 40.0;

/// The widths of a horizontal split's two panes in `total` with `gap`
/// between, `ratio` going to the first: a pane short of
/// [`COMFORTABLE_PANE`] takes it from the other while that one keeps as
/// much. A pane that needs more than its share (`least`, each pane's: a
/// table's columns, see [`crate::views::table::least_width`]) takes it
/// from the other, as far as the other keeps its own need and
/// [`MIN_PANE`]; when both need more than there is, each keeps its share
/// (live run 15's Level Maps at 1200 x 800: a five-column table in a 0.3
/// pane dropped its last column and cut its cells while the pane beside
/// it had slack).
pub fn pane_widths(total: f32, gap: f32, ratio: f32, least: [f32; 2]) -> (f32, f32) {
    let room = total - gap;
    let share = room * ratio.clamp(0.1, 0.9);
    let comfortable = COMFORTABLE_PANE.min(room / 2.0);
    let first = share.clamp(comfortable, (room - comfortable).max(comfortable));
    let second = room - first;
    // What a pane that `has` less than it `needs` takes from the other's
    // slack over its own need.
    let widened = |has: f32, needs: f32, other: f32, other_needs: f32| {
        let slack = other - other_needs.max(MIN_PANE);
        has + (needs - has).clamp(0.0, slack.max(0.0))
    };
    let first = widened(first, least[0], second, least[1]);
    let second = widened(room - first, least[1], first, least[0]);
    (room - second, second)
}

/// Where the layout keeps its own view state (which tab each tab row
/// shows) among the components' states: a key no instance id can be
/// (instance ids are slot names and spec places, never with a NUL), so a
/// component's state can't collide with it.
pub const LAYOUT_STATE: &str = "\0layout";

/// Remember tab `at` for the tab row `path` in the layout's state `slot`,
/// whatever was there: anything that isn't the layout's own shape (a
/// saved state from elsewhere) is replaced, never indexed into.
pub fn set_tab(slot: &mut Value, path: &str, at: usize) {
    let mut layout = match slot.take() {
        Value::Object(map) => map,
        _ => serde_json::Map::new(),
    };
    let mut tabs = match layout.remove("tabs") {
        Some(Value::Object(map)) => map,
        _ => serde_json::Map::new(),
    };
    tabs.insert(path.to_owned(), json!(at));
    layout.insert("tabs".to_owned(), Value::Object(tabs));
    *slot = Value::Object(layout);
}

/// How many columns of at least `least` fit in `width` with `gap`
/// between, at most `asked`, at least one.
pub fn columns_that_fit(asked: usize, width: f32, gap: f32, least: f32) -> usize {
    let fit = (((width + gap) / (least + gap)).floor() as usize).max(1);
    asked.clamp(1, fit)
}

/// An agent's status in a header.
const STATUS: &str = "view.agent_status";

/// What a header entry is, for sharing a row: a button (no component), an
/// agent's status, or another component (`None`: on its own row).
fn row_kind(instance: &Instance) -> Option<bool> {
    match instance.component.as_deref() {
        None => Some(false),
        Some(STATUS) => Some(true),
        Some(_) => None,
    }
}

/// The header's entries in rows: each run of controller-only entries
/// (buttons) together, each run of agents' statuses together (live run
/// 10's Review panel gave five statuses a line each, 200 px of header),
/// and any other component on its own.
pub(crate) fn header_rows(header: &[Arc<Instance>]) -> Vec<&[Arc<Instance>]> {
    let mut rows = Vec::new();
    let mut start = 0;
    for at in 1..=header.len() {
        let joins = header.get(at).is_some_and(|next| {
            let kind = row_kind(next);
            kind.is_some() && kind == row_kind(&header[at - 1])
        });
        if !joins {
            rows.push(&header[start..at]);
            start = at;
        }
    }
    rows
}

impl PanelView {
    /// Draw everything.
    pub(super) fn draw(&mut self, ui: &mut Ui, host: &dyn PanelHost, out: &mut FrameOutput) {
        let theme = Arc::clone(&self.theme);
        let theme: &Theme = &theme;
        egui::ScrollArea::vertical()
            .id_salt(("panel", &self.spec.panel_id))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = theme.section_gap / 2.0;
                states::forget_notices(ui);
                let header = self.header_now();
                // A run of buttons (entries with no component: ctl.create,
                // ctl.invoke, ctl.run) shares one row that wraps when
                // narrow, as does a run of agents' statuses; any other
                // component has its own line.
                for run in header_rows(&header) {
                    match run {
                        [one] if row_kind(one).is_none() => {
                            self.instance(ui, host, one, theme, false, out);
                        }
                        blocks => self.button_row(ui, host, blocks, theme, out),
                    }
                }
                let body: Vec<Arc<Instance>> = self
                    .instances
                    .iter()
                    .filter(|instance| !instance.header)
                    .cloned()
                    .collect();
                match self.layout.clone() {
                    Ok(layout) => {
                        self.layout(ui, host, &layout, "root", theme, out);
                        let placed = layout.slots();
                        for instance in &body {
                            let in_layout = instance
                                .slot
                                .as_deref()
                                .is_some_and(|slot| placed.contains(&slot));
                            if !in_layout {
                                self.instance(ui, host, instance, theme, true, out);
                            }
                        }
                    }
                    Err(error) => {
                        states::error(ui, theme, &error);
                        for instance in &body {
                            self.instance(ui, host, instance, theme, true, out);
                        }
                    }
                }
            });
    }

    /// A row of header buttons that wraps when narrow. Each button is a
    /// block of its own (a button, its state, its Stop), which egui can't
    /// measure before drawing, so a block goes to the next line when the
    /// width it took last frame doesn't fit in what is left of this one.
    fn button_row(
        &mut self,
        ui: &mut Ui,
        host: &dyn PanelHost,
        buttons: &[Arc<Instance>],
        theme: &Theme,
        out: &mut FrameOutput,
    ) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(theme.group_gap, theme.gap);
            let left = ui.max_rect().left();
            for instance in buttons {
                let id = Id::unique(("header button", &self.spec.panel_id, &instance.id));
                let last: Option<f32> = ui.data(|data| data.get_temp(id));
                let x = ui.cursor().min.x;
                let room = ui.max_rect().right() - x;
                if x > left + 0.5 && last.is_some_and(|width| width > room) {
                    ui.end_row();
                }
                let width = ui
                    .scope(|ui| self.instance(ui, host, instance, theme, false, out))
                    .response
                    .rect
                    .width();
                if last.is_none_or(|known| (known - width).abs() > 0.5) {
                    ui.data_mut(|data| data.insert_temp(id, width));
                    ui.ctx().request_repaint();
                }
            }
        });
    }

    /// One layout node; `path` names it for its view state (tabs).
    fn layout(
        &mut self,
        ui: &mut Ui,
        host: &dyn PanelHost,
        layout: &Layout,
        path: &str,
        theme: &Theme,
        out: &mut FrameOutput,
    ) {
        match layout {
            // Templates are expanded before drawing; one left over says so
            // instead of leaving a blank.
            Layout::Template { template, .. } => states::error(
                ui,
                theme,
                &panel_spec::PanelError::new(
                    panel_spec::ErrorCode::LayoutSlotMismatch,
                    format!("the {template} template here was not expanded, so it cannot be drawn"),
                )
                .expected("templates expanded by the presets before drawing"),
            ),
            Layout::Single(slot) => self.slot(ui, host, slot, theme, out),
            Layout::Split(split) => self.split(ui, host, split, path, theme, out),
            Layout::Tabs(tabs) => self.tabs(ui, host, tabs, path, theme, out),
            Layout::Grid(grid) => self.grid(ui, host, grid, path, theme, out),
        }
    }

    /// The components that fill `slot`, stacked.
    fn slot(
        &mut self,
        ui: &mut Ui,
        host: &dyn PanelHost,
        slot: &str,
        theme: &Theme,
        out: &mut FrameOutput,
    ) {
        self.slot_filling(ui, host, slot, theme, false, out);
    }

    /// The one component in `slot`, when it holds just one.
    fn lone_instance(&self, slot: &str) -> Option<Arc<Instance>> {
        let here = self.in_slot(slot);
        (here.len() == 1).then(|| Arc::clone(&here[0]))
    }

    /// The components in `slot`, in order.
    fn in_slot(&self, slot: &str) -> Vec<Arc<Instance>> {
        self.instances
            .iter()
            .filter(|instance| !instance.header && instance.slot.as_deref() == Some(slot))
            .cloned()
            .collect()
    }

    /// The components that fill `slot`, stacked; with `fill`, a lone one
    /// takes the room's height.
    fn slot_filling(
        &mut self,
        ui: &mut Ui,
        host: &dyn PanelHost,
        slot: &str,
        theme: &Theme,
        fill: bool,
        out: &mut FrameOutput,
    ) {
        let here = self.in_slot(slot);
        let fill = fill && here.len() == 1;
        for instance in &here {
            self.framed(ui, host, instance, theme, fill, out);
        }
    }

    /// Two layouts side by side, or one over the other, each in its own
    /// pane; stacked at their natural heights when the room is too
    /// narrow (side by side) or too short (one over the other).
    ///
    /// Side by side, each pane gets the room's height, as a single slot
    /// would: a pane given none squeezes its scrolling views (a text
    /// editor, a long table) to their least. One over the other, the first
    /// gets up to its share and the second what is left, so the second is
    /// on screen however long the first is (live run 9's Pixel Art strip
    /// and fields started below the fold). With room enough, each pane
    /// scrolls on its own, so a long detail never pushes the list (or its
    /// own controls) out of the window.
    fn split(
        &mut self,
        ui: &mut Ui,
        host: &dyn PanelHost,
        split: &Split,
        path: &str,
        theme: &Theme,
        out: &mut FrameOutput,
    ) {
        let gap = theme.group_gap;
        // A hair is left under the panes so their cards' bottom edges
        // show inside the panel's own scroll.
        let room = ui.available_height() - PANE_INSET;
        let total = ui.available_width();
        let ratio = split.ratio as f32;
        // What each half said it needs last frame, along the split.
        let least = |axis: &str| {
            ["a", "b"].map(|half| {
                let id = least_id(&self.spec.panel_id, &format!("{path}/{half}"), axis);
                ui.data(|data| data.get_temp(id)).unwrap_or(0.0)
            })
        };
        let panes = match split.direction {
            Direction::Horizontal => {
                let (first, second) = pane_widths(total, gap, ratio, least(WIDTH));
                (first >= MIN_PANE && second >= MIN_PANE).then_some((first, second))
            }
            Direction::Vertical => pane_heights(room, gap, ratio, least(HEIGHT)),
        };
        let Some((first, second)) = panes else {
            self.layout(ui, host, &split.a, &format!("{path}/a"), theme, out);
            self.layout(ui, host, &split.b, &format!("{path}/b"), theme, out);
            return;
        };
        let top = ui.cursor().min;
        let bottom = match split.direction {
            Direction::Horizontal => {
                let scroll = (room.is_finite() && room >= MIN_PANE_HEIGHT).then_some(room);
                let a = Pane {
                    rect: egui::Rect::from_min_size(top, vec2(first, room)),
                    scroll,
                    layout: &split.a,
                    path: format!("{path}/a"),
                };
                let left = top.x + first + gap;
                let b = Pane {
                    rect: egui::Rect::from_min_size(egui::pos2(left, top.y), vec2(second, room)),
                    scroll,
                    layout: &split.b,
                    path: format!("{path}/b"),
                };
                let a = self.pane_in(ui, host, a, theme, out);
                a.max(self.pane_in(ui, host, b, theme, out))
            }
            Direction::Vertical => {
                let a = Pane {
                    rect: egui::Rect::from_min_size(top, vec2(total, first)),
                    scroll: Some(first),
                    layout: &split.a,
                    path: format!("{path}/a"),
                };
                // What the first pane didn't use goes to the second.
                let below = self.pane_in(ui, host, a, theme, out) + gap;
                let height = top.y + room - below;
                let b = Pane {
                    rect: egui::Rect::from_min_size(egui::pos2(top.x, below), vec2(total, height)),
                    scroll: Some(height),
                    layout: &split.b,
                    path: format!("{path}/b"),
                };
                self.pane_in(ui, host, b, theme, out)
            }
        };
        ui.advance_cursor_after_rect(egui::Rect::from_min_max(
            top,
            egui::pos2(top.x + total, bottom),
        ));
    }

    /// Draw a pane of a split, clipped to its width (a pane whose content
    /// can't shrink to fit, such as a strip of frames or a row of buttons,
    /// is cut at its edge, never pushing the other pane past the room)
    /// and, given a scroll height, scrolling on its own within it; the
    /// bottom of what it drew.
    fn pane_in(
        &mut self,
        ui: &mut Ui,
        host: &dyn PanelHost,
        pane: Pane<'_>,
        theme: &Theme,
        out: &mut FrameOutput,
    ) -> f32 {
        let Pane {
            rect,
            scroll,
            layout,
            path,
        } = pane;
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(&path)
                .max_rect(rect)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        let clip = ui.clip_rect();
        child.set_clip_rect(egui::Rect::from_x_y_ranges(
            rect.left().max(clip.left())..=rect.right().min(clip.right()),
            clip.y_range(),
        ));
        child.set_width(rect.width());
        // What the pane needs at least, for the split to size it next
        // frame; a pane in it counts towards its own and this one's.
        let outer = std::mem::take(&mut self.pane_least);
        let outer_short = self.pane_short.take();
        // A pane of one component keeps its card where the pane is and
        // scrolls inside it: scrolled with the card, its edge left and
        // what scrolled ran up to the pane's edge bare (live run 11's
        // Level Editor fields).
        let lone = match layout {
            Layout::Single(slot) => self.lone_instance(slot),
            _ => None,
        };
        match (scroll, lone) {
            (Some(_), Some(instance)) => {
                card(&mut child, theme, |ui| {
                    let inner = ui.available_height().max(0.0);
                    ui.set_min_height(inner);
                    egui::ScrollArea::vertical()
                        .id_salt(("pane", &path))
                        .max_height(inner)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            self.instance_body(ui, host, &instance, theme, true, out);
                        });
                });
            }
            (Some(height), None) => {
                egui::ScrollArea::vertical()
                    .id_salt(("pane", &path))
                    .max_height(height)
                    .auto_shrink([false, true])
                    .show(&mut child, |ui| {
                        ui.set_width(ui.available_width());
                        self.pane(ui, host, layout, &path, theme, out);
                    });
            }
            (None, _) => self.pane(&mut child, host, layout, &path, theme, out),
        }
        let least = std::mem::replace(&mut self.pane_least, 0.0);
        self.pane_least = outer.max(least);
        remember(ui, least_id(&self.spec.panel_id, &path, HEIGHT), least);
        // The width it needs: its own, and what its view is short of it.
        let short = self.pane_short.take();
        let width = short.map_or(0.0, |short| rect.width() + short);
        remember(ui, least_id(&self.spec.panel_id, &path, WIDTH), width);
        self.pane_short = outer_short.into_iter().chain(short).reduce(f32::max);
        child.min_rect().bottom()
    }

    /// One pane of a side-by-side split: a lone component in it fills the
    /// pane's height (a list runs to the bottom); anything else is laid
    /// out as usual.
    fn pane(
        &mut self,
        ui: &mut Ui,
        host: &dyn PanelHost,
        layout: &Layout,
        path: &str,
        theme: &Theme,
        out: &mut FrameOutput,
    ) {
        match layout {
            Layout::Single(slot) => self.slot_filling(ui, host, slot, theme, true, out),
            _ => self.layout(ui, host, layout, path, theme, out),
        }
    }

    /// Which of the `count` tabs at `path` is open.
    fn tab_at(&self, path: &str, count: usize) -> usize {
        self.state
            .components
            .get(LAYOUT_STATE)
            .and_then(|layout| layout.get("tabs")?.get(path))
            .and_then(Value::as_u64)
            .map_or(0, |at| at as usize)
            .min(count.saturating_sub(1))
    }

    /// The slots of `layout` (at `path`) on screen: in a tabs node, only
    /// the open tab's.
    fn on_screen<'l>(&self, layout: &'l Layout, path: &str, out: &mut Vec<&'l str>) {
        match layout {
            Layout::Single(slot) => out.push(slot),
            Layout::Split(split) => {
                self.on_screen(&split.a, &format!("{path}/a"), out);
                self.on_screen(&split.b, &format!("{path}/b"), out);
            }
            Layout::Grid(grid) => {
                for (at, cell) in grid.cells.iter().enumerate() {
                    self.on_screen(cell, &format!("{path}/{at}"), out);
                }
            }
            Layout::Tabs(tabs) => {
                let at = self.tab_at(path, tabs.len());
                if let Some(tab) = tabs.get(at) {
                    self.on_screen(&tab.content, &format!("{path}/tab{at}"), out);
                }
            }
            Layout::Template { .. } => {}
        }
    }

    /// The header's entries to draw now. An entry whose buttons work on
    /// selections only views in tabs show (`item: $hero`, `select: hero`)
    /// is drawn while a tab with one of those views is open: on another
    /// tab, what it would work on is not on screen. An agent's status
    /// (`view.agent_status` on `agent/<id>`) goes with that agent's
    /// buttons in the header: drawn while one of them is, always when it
    /// has none (live run 7's Sound Designer showed on the Music tab).
    pub(crate) fn header_now(&self) -> Vec<Arc<Instance>> {
        let header: Vec<&Arc<Instance>> = self
            .instances
            .iter()
            .filter(|instance| instance.header)
            .collect();
        let Ok(layout) = &self.layout else {
            return header.into_iter().cloned().collect();
        };
        let placed = layout.slots();
        let mut shown = Vec::new();
        self.on_screen(layout, "root", &mut shown);
        let components = &self.spec.components;
        let entries = &self.spec.header;
        let drawn: Vec<bool> = entries
            .iter()
            .map(|entry| {
                let targets = entry.button_targets();
                let showing: Vec<&str> = components
                    .iter()
                    .filter(|view| targets.iter().any(|name| view.shows_selection(name)))
                    .filter_map(|view| view.slot.as_deref())
                    .collect();
                // A view outside the layout is drawn under it, always.
                showing.is_empty()
                    || showing
                        .iter()
                        .any(|slot| shown.contains(slot) || !placed.contains(slot))
            })
            .collect();
        let with_status = |at: usize| {
            let Some(agent) = status_of(&entries[at]) else {
                return drawn[at];
            };
            let buttons: Vec<bool> = entries
                .iter()
                .zip(&drawn)
                .filter(|(entry, _)| invokes(entry, agent))
                .map(|(_, drawn)| *drawn)
                .collect();
            buttons.is_empty() || buttons.contains(&true)
        };
        header
            .into_iter()
            .zip(0..entries.len())
            .filter(|(_, at)| with_status(*at))
            .map(|(instance, _)| Arc::clone(instance))
            .collect()
    }

    /// A row of tabs over the selected one's content.
    fn tabs(
        &mut self,
        ui: &mut Ui,
        host: &dyn PanelHost,
        tabs: &[Tab],
        path: &str,
        theme: &Theme,
        out: &mut FrameOutput,
    ) {
        let mut at = self.tab_at(path, tabs.len());
        let labels: Vec<String> = tabs.iter().map(|tab| tab.title.clone()).collect();
        let id = Id::unique(("tabs", &self.spec.panel_id, path));
        if controls::tabs(ui, id, &labels, &mut at).changed() {
            let layout = self
                .state
                .components
                .entry(LAYOUT_STATE.to_owned())
                .or_insert(Value::Null);
            set_tab(layout, path, at);
        }
        ui.add_space(theme.gap);
        if let Some(tab) = tabs.get(at) {
            self.layout(
                ui,
                host,
                &tab.content,
                &format!("{path}/tab{at}"),
                theme,
                out,
            );
        }
    }

    /// Cells in rows, as many columns as fit. In a room with an end, the
    /// rows share it, each cell a pane that scrolls on its own, so a long
    /// cell never pushes the next row below the fold (live run 10's Code
    /// & Data tab); in a room too short for that, each row takes its
    /// natural height.
    fn grid(
        &mut self,
        ui: &mut Ui,
        host: &dyn PanelHost,
        grid: &Grid,
        path: &str,
        theme: &Theme,
        out: &mut FrameOutput,
    ) {
        let gap = theme.group_gap;
        let width = ui.available_width();
        let across = columns_that_fit(grid.cols.max(1) as usize, width, gap, MIN_CELL);
        let cell = (width - gap * (across - 1) as f32) / across as f32;
        let rows = grid.cells.len().div_ceil(across);
        if let Some(height) = row_height(ui.available_height() - PANE_INSET, gap, rows) {
            let top = ui.cursor().min;
            let mut bottom = top.y;
            for (at, layout) in grid.cells.iter().enumerate() {
                let (row, column) = ((at / across) as f32, (at % across) as f32);
                let min = top + vec2(column * (cell + gap), row * (height + gap));
                let pane = Pane {
                    rect: egui::Rect::from_min_size(min, vec2(cell, height)),
                    scroll: Some(height),
                    layout,
                    path: format!("{path}/{at}"),
                };
                bottom = bottom.max(self.pane_in(ui, host, pane, theme, out));
            }
            ui.advance_cursor_after_rect(egui::Rect::from_min_max(
                top,
                egui::pos2(top.x + width, bottom),
            ));
            return;
        }
        for (row, cells) in grid.cells.chunks(across).enumerate() {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for (column, layout) in cells.iter().enumerate() {
                    ui.allocate_ui_with_layout(
                        vec2(cell, 0.0),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.set_width(cell);
                            let at = row * across + column;
                            self.layout(ui, host, layout, &format!("{path}/{at}"), theme, out);
                        },
                    );
                }
            });
        }
    }

    /// One component instance: its problems, its view, its packs' inputs
    /// and controls. `framed` draws it on a card.
    fn instance(
        &mut self,
        ui: &mut Ui,
        host: &dyn PanelHost,
        instance: &Arc<Instance>,
        theme: &Theme,
        framed: bool,
        out: &mut FrameOutput,
    ) {
        if framed {
            self.framed(ui, host, instance, theme, false, out);
        } else {
            self.instance_body(ui, host, instance, theme, false, out);
        }
    }

    /// An instance on a card; with `fill`, the card and the view in it
    /// take the room's height.
    fn framed(
        &mut self,
        ui: &mut Ui,
        host: &dyn PanelHost,
        instance: &Arc<Instance>,
        theme: &Theme,
        fill: bool,
        out: &mut FrameOutput,
    ) {
        card(ui, theme, |ui| {
            if fill {
                // What is left of the room: inside the card, which already
                // stands its padding and outline off the room's edges.
                ui.set_min_height(ui.available_height().max(0.0));
            }
            self.instance_body(ui, host, instance, theme, fill, out);
        });
    }

    /// The inside of an instance.
    fn instance_body(
        &mut self,
        ui: &mut Ui,
        host: &dyn PanelHost,
        instance: &Arc<Instance>,
        theme: &Theme,
        fill: bool,
        out: &mut FrameOutput,
    ) {
        ui.push_id(&instance.id, |ui| {
            for problem in &instance.problems {
                states::error(ui, theme, problem);
            }
            if let Some(error) = &instance.fatal {
                states::error(ui, theme, error);
                return;
            }
            let registry = Arc::clone(&self.registry);
            // Every instance was resolved before drawing; the placeholder
            // is only what a lookup falls back to.
            let slice = self
                .slices
                .get(&instance.id)
                .map_or(Arc::clone(&self.placeholder), Arc::clone);
            let linked = self.linked.get(&instance.id).map(Arc::clone);
            let linked = linked.as_deref();
            let mut needs = ViewNeeds::default();
            for attached in &instance.packs {
                registry
                    .pack_or_none(&attached.spec.id)
                    .configure(&attached.pack, &mut needs);
            }
            let selected: Vec<String> = instance
                .packs
                .iter()
                .filter_map(|attached| attached.pack.param_str("into"))
                .flat_map(|name| self.state.selected(name).to_vec())
                .collect();
            let hint = self.empty_hint(instance);
            let id = Id::unique((&self.spec.panel_id, &instance.id));
            let region = instance
                .packs
                .iter()
                .filter(|attached| attached.spec.selects_region)
                .filter_map(|attached| attached.pack.param_str("into"))
                .find_map(|name| self.state.region(name).cloned());
            let saved = self
                .state
                .playback
                .get(&instance.id)
                .copied()
                .unwrap_or_default();
            let playback = playback::live(ui.ctx(), id.with("clock"), saved);
            if playback.playing {
                ui.ctx().request_repaint();
            }
            let binding = instance.binding.as_ref();
            let scope = super::scope::PanelScope {
                slices: &self.slices,
                kind_items: &self.kind_items,
                instances: &self.instances,
                host,
            };
            let wanted: Vec<usize> = instance
                .packs
                .iter()
                .enumerate()
                .filter(|(_, attached)| {
                    let cx = PackCx {
                        theme,
                        host,
                        instance: &instance.id,
                        id: id.with(&attached.spec.id),
                        attached: &attached.pack,
                        decls: &self.spec.selections,
                        binding,
                        props: &instance.props,
                        playback,
                        linked,
                        scope: &scope,
                    };
                    registry
                        .pack_or_none(&attached.spec.id)
                        .has_affordances(&cx, &slice)
                })
                .map(|(at, _)| at)
                .collect();
            // A view alone in a pane with its own height fills it; its
            // packs' controls are pinned under it, so they never scroll
            // out of the pane: the view gets what they leave (their
            // height, from the last frame) and fits itself to that.
            let alone = fill;
            let under = id.with("controls under");
            let pinned = pinned_room(ui, theme, alone && !wanted.is_empty(), under);
            let fill = (fill && wanted.is_empty()) || pinned.is_some();
            let mut response = ViewResponse::default();
            // How tall the view drew this frame: what it needs, when it
            // says none and doesn't grow to its room.
            let mut drawn = 0.0;
            // A heavy transform with nothing yet waits on a person: only
            // their press starts it, and until then nothing runs, so it
            // says so calmly instead of showing a spinner.
            let pending = matches!(slice.as_ref(), ModelSlice::Pending);
            if !pending {
                self.refreshing.remove(&instance.id);
            }
            let waiting = binding
                .filter(|_| instance.heavy && pending && !self.refreshing.contains(&instance.id));
            if let Some(binding) = waiting {
                if states::not_computed(ui, theme) {
                    self.refreshing.insert(instance.id.clone());
                    out.refreshes.push(RefreshRequest {
                        component: instance.id.clone(),
                        binding: binding.clone(),
                    });
                }
            } else if let Some(component) = &instance.component {
                let view = registry.view_or_none(component);
                let mut state = self
                    .state
                    .components
                    .remove(&instance.id)
                    .unwrap_or(Value::Null);
                let cx = ViewCx {
                    theme,
                    host,
                    id,
                    needs: &needs,
                    selected: &selected,
                    empty_hint: &hint,
                    region: region.as_ref(),
                    playback,
                    linked,
                    fill,
                    alone,
                };
                // The panel's picked tiles and frames, handed in for the
                // frame.
                let shared: Vec<Option<Value>> = SHARED
                    .iter()
                    .map(|(kept, _)| self.state.components.get(*kept).cloned())
                    .collect();
                for ((_, lent), value) in SHARED.iter().zip(&shared) {
                    let Some(value) = value else { continue };
                    let mut view = state.as_object().cloned().unwrap_or_default();
                    view.insert((*lent).to_owned(), value.clone());
                    state = Value::Object(view);
                }
                let props = Props::new(&instance.props);
                (response, drawn) = match pinned {
                    // A view taller than the room it is left scrolls in
                    // it, so the controls pinned under it stay in view.
                    Some(height) => {
                        let height = height.max(crate::view::whole_height(ui, id));
                        let shown = egui::ScrollArea::vertical()
                            .id_salt(id.with("pinned view"))
                            .max_height(height)
                            .auto_shrink([false, true])
                            .show(ui, |ui| view.render(ui, &cx, &slice, &props, &mut state));
                        // One that took all of it grows to its room.
                        let filled = shown.content_size.y >= height - 1.0;
                        (
                            shown.inner,
                            if filled {
                                LEAST_VIEW
                            } else {
                                shown.content_size.y
                            },
                        )
                    }
                    None => {
                        let start = ui.cursor().top();
                        let response = view.render(ui, &cx, &slice, &props, &mut state);
                        (response, ui.cursor().top() - start)
                    }
                };
                // What it is short of the width it needs, for the split
                // beside it to widen its pane by.
                if alone && let Some(width) = crate::view::least_width(ui, id) {
                    let short = width - ui.available_width();
                    self.pane_short = Some(short);
                }
                for ((kept, lent), before) in SHARED.iter().zip(&shared) {
                    let now = state.as_object_mut().and_then(|view| view.remove(*lent));
                    if let Some(now) = now.filter(|now| Some(now) != before.as_ref()) {
                        self.state.components.insert((*kept).to_owned(), now);
                    }
                }
                if state == Value::Object(Map::new()) {
                    state = Value::Null;
                }
                if !state.is_null() {
                    self.state.components.insert(instance.id.clone(), state);
                }
            }
            if let Some(mut surface) = response.surface.clone() {
                surface.component = instance.id.clone();
                out.surfaces.push(surface);
            }
            // A click no pack takes asks the host to open what was
            // clicked (live run 11's Build Progress tasks did nothing).
            if instance.packs.is_empty()
                && let Some(key) = &response.clicked
            {
                out.opens.push(key.clone());
            }
            let mut outputs: Vec<(usize, PackOutput)> = Vec::new();
            for (at, attached) in instance.packs.iter().enumerate() {
                let cx = PackCx {
                    theme,
                    host,
                    instance: &instance.id,
                    id: id.with(&attached.spec.id),
                    attached: &attached.pack,
                    decls: &self.spec.selections,
                    binding,
                    props: &instance.props,
                    playback,
                    linked,
                    scope: &scope,
                };
                let behavior = registry.pack_or_none(&attached.spec.id);
                outputs.push((
                    at,
                    behavior.handle_input(&cx, &mut self.state, &slice, &response),
                ));
            }
            let said = crate::view::least_height(ui, id);
            let mut controls_height = None;
            if !wanted.is_empty() {
                // A button in the header's row sits in it as it is.
                if !(instance.header && instance.component.is_none()) {
                    ui.add_space(theme.gap);
                }
                let controls = ui.vertical(|ui| {
                    for at in wanted {
                        let attached = &instance.packs[at];
                        let cx = PackCx {
                            theme,
                            host,
                            instance: &instance.id,
                            id: id.with((&attached.spec.id, "affordance")),
                            attached: &attached.pack,
                            decls: &self.spec.selections,
                            binding,
                            props: &instance.props,
                            playback,
                            linked,
                            scope: &scope,
                        };
                        let output = registry.pack_or_none(&attached.spec.id).affordances(
                            ui,
                            &cx,
                            &mut self.state,
                            &slice,
                        );
                        outputs.push((at, output));
                    }
                });
                if alone {
                    let height = controls.response.rect.height() + theme.gap;
                    remember(ui, under, height);
                    controls_height = Some(height);
                }
            }
            if alone && let Some(least) = pane_least(said, drawn, controls_height) {
                self.pane_least = self.pane_least.max(least + CARD_CHROME);
            }
            let bound = Bound {
                slice: &slice,
                binding,
            };
            let moved = self.absorb(instance, bound, outputs, out);
            if moved {
                ui.ctx().request_repaint();
            }
        });
    }

    /// What to say when a component has nothing to show.
    fn empty_hint(&self, instance: &Instance) -> String {
        match instance.binding.as_ref().map(|binding| &binding.source) {
            Some(Source::Items { kind, .. }) => {
                format!("No {} yet", plural(&humanize(kind).to_lowercase()))
            }
            _ => "Nothing to show yet".to_owned(),
        }
    }

    /// Check each pack's output against its catalog entry and hand what
    /// is allowed to the host; whether a selection changed.
    fn absorb(
        &mut self,
        instance: &Instance,
        bound: Bound<'_>,
        outputs: Vec<(usize, PackOutput)>,
        out: &mut FrameOutput,
    ) -> bool {
        let mut changed: Vec<String> = Vec::new();
        for (at, output) in outputs {
            if output.is_empty() {
                continue;
            }
            let attached = &instance.packs[at];
            let (output, errors) = enforce(
                &self.spec.panel_id,
                &instance.id,
                &attached.pack,
                &attached.spec,
                &self.spec.selections,
                bound,
                output,
            );
            out.errors.extend(errors);
            out.errors.extend(output.errors.into_iter().map(|error| {
                let at = Where::clone(&error.at).panel(&self.spec.panel_id);
                error.at(at)
            }));
            for write in output.selection_writes {
                let name = write.name.clone();
                if apply_write(&mut self.state, write) {
                    changed.push(name);
                }
            }
            if !output.mutations.is_empty() {
                out.submissions.push(Submission {
                    origin: panel_origin(&self.spec.panel_id),
                    component: instance.id.clone(),
                    pack: attached.spec.id.clone(),
                    mutations: output.mutations,
                });
            }
            out.invokes.extend(output.invoke);
            out.stops.extend(output.stop);
            out.rechecks.extend(output.recheck);
            out.runs.extend(output.run.map(|run| RunRequest {
                component: instance.id.clone(),
                ..run
            }));
            self.wait_on(output.pending_create);
        }
        if changed.is_empty() {
            return false;
        }
        self.mark_dependents(&changed);
        out.selections_changed.extend(changed);
        true
    }
}

/// The agent a header entry shows the status of (`view.agent_status`
/// bound to `agent/<id>`), by id.
/// The least height a view keeps over its pinned controls: in less, the
/// view takes its natural height and the pane scrolls.
pub const MIN_PINNED_VIEW: f32 = 64.0;

/// The height a view alone in a pane gets over its packs' controls, when
/// it has `controls` and the room has an end: the room less what the
/// controls took last frame (kept at `under`), when that leaves at least
/// [`MIN_PINNED_VIEW`].
fn pinned_room(ui: &Ui, theme: &Theme, controls: bool, under: Id) -> Option<f32> {
    let room = ui.available_height();
    if !controls || !room.is_finite() {
        return None;
    }
    let below: f32 = ui.data(|data| data.get_temp(under)).unwrap_or(0.0);
    let left = room - below - theme.gap;
    (left >= MIN_PINNED_VIEW).then_some(left)
}

/// What a view alone in a pane needs of it, under its card: its packs'
/// controls (`controls`, when it has any) and the view's own least: what
/// it says it needs (`said`, at least [`LEAST_VIEW`]: a canvas with a row
/// of pictures over it, a code editor's rows), else, under controls, what
/// it drew (`drawn`, up to [`LEAST_VIEW`]: a command's card is a few
/// lines, not a canvas). `None` when it says nothing and has no controls:
/// it takes what the split shares out.
pub fn pane_least(said: Option<f32>, drawn: f32, controls: Option<f32>) -> Option<f32> {
    let view = match (said, controls) {
        (Some(least), _) => least.max(LEAST_VIEW),
        (None, Some(_)) => drawn.min(LEAST_VIEW),
        (None, None) => return None,
    };
    Some(controls.unwrap_or(0.0) + view)
}

/// The height each of `rows` rows of a grid gets in `room` with `gap`
/// between: an equal share, when that is at least [`MIN_HALF_HEIGHT`];
/// none in a room with no end or too short.
pub fn row_height(room: f32, gap: f32, rows: usize) -> Option<f32> {
    let share = (room - gap * rows.saturating_sub(1) as f32) / rows.max(1) as f32;
    (share.is_finite() && share >= MIN_HALF_HEIGHT).then_some(share)
}

/// The axis of a pane's least kept under [`least_id`]: its height.
const HEIGHT: &str = "height";
/// The axis of a pane's least kept under [`least_id`]: its width.
const WIDTH: &str = "width";

/// Where the least `axis` of the pane at `path` of `panel` is kept.
fn least_id(panel: &str, path: &str, axis: &str) -> Id {
    Id::unique(("pane least", panel, path, axis))
}

/// Keep `least` at `id` for the next frame, drawing again when it moved.
fn remember(ui: &Ui, id: Id, least: f32) {
    let known: Option<f32> = ui.data(|data| data.get_temp(id));
    if known.is_none_or(|known| (known - least).abs() > 0.5) {
        ui.data_mut(|data| data.insert_temp(id, least));
        ui.ctx().request_repaint();
    }
}

fn status_of(entry: &panel_spec::ComponentInstance) -> Option<&str> {
    if entry.component.as_deref() != Some(STATUS) {
        return None;
    }
    match entry.bind.as_ref().map(|bind| &bind.source) {
        Some(Source::Item(panel_spec::binding::ItemRef::Key(key))) => key.strip_prefix("agent/"),
        _ => None,
    }
}

/// Whether a header entry has a button that starts the agent `agent`.
fn invokes(entry: &panel_spec::ComponentInstance, agent: &str) -> bool {
    entry
        .controllers
        .iter()
        .any(|pack| pack.id == "ctl.invoke" && pack.param_str("agent") == Some(agent))
}

#[cfg(test)]
mod tests;
