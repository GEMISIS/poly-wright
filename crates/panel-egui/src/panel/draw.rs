//! Drawing a [`PanelView`]: the header row, the layout, and each
//! component with its packs.
//!
//! Layouts are sized by what their content needs ([`panes`]) inside the
//! panel's own vertical scroll, and never more than the room's width: a
//! horizontal split stacks when its halves would be too narrow, a grid
//! drops columns, views wrap or cut their text, and nothing scrolls
//! sideways. Each node says what it needs ([`Need`]) as it is drawn.

use std::sync::Arc;

use egui::{Id, Ui, vec2};
use panel_spec::slice::{ModelSlice, Playback};
use panel_spec::spec::Layout;
use panel_spec::{Source, Where};
use serde_json::{Map, Value, json};

use super::need::{Need, pane_least_above, pinned_room};
use super::{Instance, PanelView};
use crate::cutoff;
use crate::enforce::{Bound, apply_write, enforce};
use crate::fields::{humanize, plural};
use crate::host::{FrameOutput, PanelHost, RefreshRequest, Submission};
use crate::pack::{PackCx, PackOutput, RunRequest};
use crate::playback;
use crate::states;
use crate::theme::Theme;
use crate::view::{Props, SHARED, ViewCx, ViewNeeds, ViewResponse, panel_origin};
use crate::views::card;

/// Where the layout keeps its own view state (which tab each tab row
/// shows) among the components' states: a key no instance id can be
/// (instance ids are slot names and spec places, never with a NUL), so a
/// component's state can't collide with it.
pub const LAYOUT_STATE: &str = "\0layout";

/// What a panel that is only looked at says under the controls it draws
/// off ([`PanelView::set_look_only`]).
pub const LOOK_ONLY: &str = "Works once the panel is built";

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

/// Where an instance is drawn: at its natural height, or alone in a pane it
/// fills, with how much of that pane lies past its share of the panel's
/// first screen (`None` when the room has no end): the view is told that
/// share as the room it has less that much ([`crate::view::ViewCx::screen`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Room {
    /// At its natural height.
    Natural,
    /// Alone in a pane, filling it.
    Pane(Option<f32>),
}

/// What a header entry is, for sharing a row: a button (no component), an
/// agent's status, or another component (`None`: on its own row).
fn row_kind(instance: &Instance) -> Option<bool> {
    match instance.component.as_deref() {
        None => Some(false),
        Some(panel_spec::STATUS) => Some(true),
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
        // What it needed last frame, which only a frame drawn filling renews.
        let prior = self.filled.take();
        let Some(room) = self.whole else {
            let room = ui.available_height();
            let shown = egui::ScrollArea::vertical()
                .id_salt(("panel", &self.spec.panel_id))
                .auto_shrink([false, false])
                .show(ui, |ui| self.body(ui, host, (room, prior), theme, out));
            self.drawn = shown.content_size.y;
            return;
        };
        // Laid out in a room `room` tall, as in the window's scroll, and
        // drawn whole past its bottom.
        let top = ui.cursor().min;
        let rect = egui::Rect::from_min_size(top, vec2(ui.available_width(), room));
        let clip = ui.clip_rect();
        let mut page = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(("panel", &self.spec.panel_id))
                .max_rect(rect)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        page.set_clip_rect(clip);
        self.body(&mut page, host, (room, prior), theme, out);
        let drawn = page.min_rect();
        self.drawn = drawn.height();
        ui.advance_cursor_after_rect(drawn);
    }

    /// What the panel shows, in the room `room` tall it is laid out in,
    /// `prior` being what a filling panel needed last frame.
    fn body(
        &mut self,
        ui: &mut Ui,
        host: &dyn PanelHost,
        (room, prior): (f32, Option<(f32, Need)>),
        theme: &Theme,
        out: &mut FrameOutput,
    ) {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = theme.section_gap / 2.0;
        states::forget_notices(ui);
        // A view alone in a row is on a card as wide as the panel: inside
        // its padding and its edge.
        let widest = ui.available_width() - 2.0 * (theme.card_padding + 1.0);
        cutoff::begin(ui, &self.spec.panel_id, widest);
        let header = self.header_now();
        self.header_block(ui, host, &header, "wide", theme, out);
        let body: Vec<Arc<Instance>> = self
            .instances
            .iter()
            .filter(|instance| !instance.header)
            .cloned()
            .collect();
        match self.layout.clone() {
            Ok(layout) => {
                let over = ui.cursor().top() - ui.min_rect().top();
                if !self.fill_root(ui, host, (&layout, room - over, over, prior), theme, out) {
                    self.layout(ui, host, &layout, ("root", Some(room - over)), theme, out);
                }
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
        cutoff::end(ui);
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
        // The block's own id, so a button drawn under two strips keeps a
        // width for each.
        let block = ui.scope_id();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(theme.group_gap, theme.gap);
            let left = ui.max_rect().left();
            for instance in buttons {
                let id = block.with(("header button", &instance.id));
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
                    cutoff::moved(ui);
                }
            }
        });
    }

    /// One layout node; `path` names it for its view state (tabs), and
    /// `share` is the height it has on the panel's first screen (none when
    /// the room has no end), which its panes divide. What it needs of its
    /// height.
    fn layout(
        &mut self,
        ui: &mut Ui,
        host: &dyn PanelHost,
        layout: &Layout,
        (path, share): (&str, Option<f32>),
        theme: &Theme,
        out: &mut FrameOutput,
    ) -> Need {
        // The parts of one item's area are one column, whatever they are
        // laid out as.
        if let Some(parts) = self.column_of(layout) {
            return self.column(ui, host, &parts, theme, out);
        }
        match layout {
            // Templates are expanded before drawing; one left over says so
            // instead of leaving a blank.
            Layout::Template { template, .. } => {
                let top = ui.cursor().top();
                states::error(
                    ui,
                    theme,
                    &panel_spec::PanelError::new(
                        panel_spec::ErrorCode::LayoutSlotMismatch,
                        format!(
                            "the {template} template here was not expanded, so it cannot be drawn"
                        ),
                    )
                    .expected("templates expanded by the presets before drawing"),
                );
                Need::fixed(ui.cursor().top() - top)
            }
            Layout::Single(slot) => self.slot(ui, host, slot, theme, out),
            Layout::Split(split) => self.split(ui, host, split, (path, share), theme, out),
            Layout::Tabs(tabs) => self.tabs(ui, host, tabs, (path, share), theme, out),
            Layout::Grid(grid) => self.grid(ui, host, grid, (path, share), theme, out),
        }
    }

    /// What `instance` is called, for a person: its `title` prop, else
    /// its slot (or place) in words.
    pub(super) fn title_of(&self, instance: &Instance) -> String {
        Props::new(&instance.props)
            .str("title")
            .map_or_else(|| humanize(&instance.id), str::to_owned)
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

    /// The components that fill `slot`, stacked, each at its natural
    /// height (a lone one in a pane is drawn by the pane, filling it).
    /// What they need.
    fn slot(
        &mut self,
        ui: &mut Ui,
        host: &dyn PanelHost,
        slot: &str,
        theme: &Theme,
        out: &mut FrameOutput,
    ) -> Need {
        let gap = ui.spacing().item_spacing.y;
        let mut need: Option<Need> = None;
        for instance in &self.in_slot(slot) {
            let one = self.framed(ui, host, instance, theme, out);
            need = Some(need.map_or(one, |above| above.over(one, gap)));
        }
        need.unwrap_or_default()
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
            self.framed(ui, host, instance, theme, out);
        } else {
            self.instance_body(ui, host, instance, theme, Room::Natural, out);
        }
    }

    /// An instance on a card, at its natural height; the card's height.
    fn framed(
        &mut self,
        ui: &mut Ui,
        host: &dyn PanelHost,
        instance: &Arc<Instance>,
        theme: &Theme,
        out: &mut FrameOutput,
    ) -> Need {
        let drawn = ui.scope(|ui| {
            card(ui, theme, |ui| {
                self.instance_body(ui, host, instance, theme, Room::Natural, out);
            });
        });
        Need::fixed(drawn.response.rect.height())
    }

    /// The inside of an instance, and what it needs of its height: its
    /// view's need (see [`super::need::pane_least`]) with what stands around it.
    fn instance_body(
        &mut self,
        ui: &mut Ui,
        host: &dyn PanelHost,
        instance: &Arc<Instance>,
        theme: &Theme,
        room: Room,
        out: &mut FrameOutput,
    ) -> Need {
        let (fill, off_screen) = match room {
            Room::Natural => (false, None),
            Room::Pane(off_screen) => (true, off_screen),
        };
        let drawn = ui.push_id(&instance.id, |ui| {
            for problem in &instance.problems {
                states::error(ui, theme, problem);
            }
            if let Some(error) = &instance.fatal {
                states::error(ui, theme, error);
                return (None, [0.0; 2]);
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
            // Only looked at, a view is told nothing by the packs that
            // would edit through it: its fields and canvas draw read-only.
            let looking = |attached: &&super::Attached| {
                !(self.look_only && crate::pack::acts(&attached.spec))
            };
            for attached in instance.packs.iter().filter(looking) {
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
            let kind = self.bound_kind(instance, host);
            let id = Id::unique((&self.spec.panel_id, &instance.id, &self.id_salt));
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
            let heard = host.heard(&instance.id);
            let (playback, rests) = playback::followed(ui.ctx(), id.with("clock"), saved, heard);
            if rests {
                self.state.playback.insert(instance.id.clone(), playback);
            }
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
            // What the view said last time it drew: when it had nothing
            // to show, the controls that act on it are not offered. A
            // frame it did not draw (a problem, a wait) clears it.
            let inert_key = format!("{}/{}", self.id_salt, instance.id);
            let inert = self.inert.remove(&inert_key);
            let wanted: Vec<usize> = instance
                .packs
                .iter()
                .enumerate()
                .filter(|(_, attached)| {
                    if inert && attached.spec.acts_on_view {
                        return false;
                    }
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
            let pinned = pinned_room(ui, alone && !wanted.is_empty(), under);
            let fill = (fill && wanted.is_empty()) || pinned.is_some();
            // Its share of the first screen: the room it has, less what of
            // its pane is past that screen.
            let screen = off_screen
                .filter(|_| fill)
                .map(|off| pinned.unwrap_or(ui.available_height()) - off);
            let mut response = ViewResponse::default();
            // How tall the view drew this frame: the height it took, and
            // its natural height (more, when it scrolls over its pinned
            // controls).
            let mut drawn = [0.0; 2];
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
                    screen,
                    kind: kind.as_deref(),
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
                cutoff::enter(ui, &instance.id, &self.title_of(instance));
                (response, drawn) = match (self.vacant(instance, &slice), pinned) {
                    // A part of an item's area whose file isn't made says
                    // so in a line, with nothing to zoom or play: the
                    // button that makes it comes right under.
                    (Some(line), _) => {
                        let start = ui.cursor().top();
                        ui.label(egui::RichText::new(line).color(theme.text_tertiary));
                        let taken = ui.min_rect().bottom() - start;
                        let said = ViewResponse {
                            inert: true,
                            ..ViewResponse::default()
                        };
                        (said, [taken; 2])
                    }
                    // A view taller than the room it is left scrolls in
                    // it, so the controls pinned under it stay in view
                    // (and it is cut off: its pane was sized short).
                    (None, Some(height)) => {
                        let height = height.max(crate::view::whole_height(ui, id));
                        let shown = egui::ScrollArea::vertical()
                            .id_salt(id.with("pinned view"))
                            .max_height(height)
                            .auto_shrink([false, true])
                            .show(ui, |ui| view.render(ui, &cx, &slice, &props, &mut state));
                        let (natural, taken) = (shown.content_size.y, shown.inner_rect.height());
                        let cut = || {
                            let title = self.title_of(instance);
                            cutoff::Cut::new(&self.spec.panel_id, &instance.id, &title)
                        };
                        cutoff::report(ui, &cut, natural, taken);
                        (shown.inner, [taken, natural])
                    }
                    (None, None) => {
                        let start = ui.cursor().top();
                        let response = view.render(ui, &cx, &slice, &props, &mut state);
                        let taken = (ui.min_rect().bottom() - start).max(0.0);
                        (response, [taken; 2])
                    }
                };
                cutoff::leave(ui);
                // Drawn without the controls that act on it: what the pane
                // held for it while they were there is let go, and its
                // need measured afresh.
                if inert {
                    self.held.remove(&instance.id);
                }
                if response.inert {
                    self.inert.insert(inert_key.clone());
                    // Nothing to play: a playhead that was playing stops,
                    // with no Pause left to press.
                    if playback.playing {
                        let stopped = Playback {
                            position_ms: playback.position_ms,
                            playing: false,
                        };
                        self.state.playback.insert(instance.id.clone(), stopped);
                        ui.ctx().request_repaint();
                    }
                }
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
            if let Some((item, slot)) = &response.sound {
                out.sounds.push(crate::host::SoundShown {
                    component: instance.id.clone(),
                    item: item.clone(),
                    slot: slot.clone(),
                });
            }
            out.open_files.extend(response.open_file.clone());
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
            if !wanted.is_empty() {
                // A button in the header's row sits in it as it is.
                if !(instance.header && instance.component.is_none()) {
                    ui.add_space(theme.gap);
                }
                let look_only = self.look_only;
                let controls = ui.vertical(|ui| {
                    let mut off = false;
                    for at in wanted {
                        let attached = &instance.packs[at];
                        // Only looked at, what would act is drawn off.
                        let acts = look_only && crate::pack::acts(&attached.spec);
                        off |= acts;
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
                        let pack = registry.pack_or_none(&attached.spec.id);
                        let state = &mut self.state;
                        let output = ui
                            .add_enabled_ui(!acts, |ui| pack.affordances(ui, &cx, state, &slice))
                            .inner;
                        outputs.push((at, output));
                    }
                    if off {
                        ui.label(
                            egui::RichText::new(LOOK_ONLY)
                                .size(theme.caption_size)
                                .color(theme.text_tertiary),
                        );
                    }
                });
                if alone {
                    let height = controls.response.rect.height() + theme.gap;
                    panes::remember(ui, under, height);
                }
            }
            let bound = Bound {
                slice: &slice,
                binding,
            };
            let moved = self.absorb(instance, bound, outputs, out);
            if moved {
                ui.ctx().request_repaint();
            }
            (said, drawn)
        });
        let ((said, [taken, natural]), whole) = (drawn.inner, drawn.response.rect.height());
        // A panel that is all one view, filling its room, keeps it at what
        // the view says; a pane beside others keeps a comfortable least.
        pane_least_above(self.floor, said, [taken, natural, whole])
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
            // Only looked at, a panel changes nothing and starts nothing.
            let output = match self.look_only {
                true => output.looking(),
                false => output,
            };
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
            out.presses
                .extend(output.press.map(|press| crate::host::TimelinePress {
                    component: instance.id.clone(),
                    press,
                }));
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

mod column;
mod header;
mod panes;

pub use column::{BAR_OPACITY, BAR_ROOM, COLUMN_LEAST, is_vacant, vacant_line};

pub(crate) use header::HeaderPlaces;
pub use panes::{
    COMFORTABLE_PANE, MIN_CELL, MIN_PANE, PANE_INSET, UNKNOWN_PANE, columns_that_fit, pane_heights,
    pane_widths, row_heights, side_height,
};

#[cfg(test)]
mod tests;
