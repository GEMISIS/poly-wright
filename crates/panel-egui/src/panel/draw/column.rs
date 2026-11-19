//! An item's area as one column.
//!
//! An arrangement's `item` area compiles to several components stacked (a
//! form, a picture, a document, another form), each marked as a part of
//! the area ([`SECTION`]). Drawn each on its own card they said the same
//! thing several times over: with nothing picked, a box each saying so;
//! with an item, its name over each form. So the parts of one area are one
//! column on one card:
//!
//! - **Nothing picked** is said once, in the middle of the card; so is
//!   an item still being read, or one that is gone.
//! - **The item's name** stands once over the column, when its first part
//!   is `headed` (a form that shows the name as a field needs none).
//! - **Each part** follows, under what it is called when it is told
//!   ([`SECTION_LABEL`]): a picture or a sound has a caption as a text
//!   document has.
//! - **A file not made yet** is a quiet line (`No picture yet`) with the
//!   button of the agent that makes it right under, never an empty well
//!   with its controls.
//! - **It scrolls together**: in a pane, the column takes the pane's
//!   height and scrolls inside it, its scroll bar always showing when
//!   there is more, so the list beside it stays put.
//!
//! ```mermaid
//! flowchart TD
//!   node[a layout node] --> q{every slot a part of one area?}
//!   q -- no --> usual[panes, each component on its card]
//!   q -- yes --> picked{every part empty, or every part pending?}
//!   picked -- yes --> calm[one line: Select a frame]
//!   picked -- no --> col[name once, then each part under its label]
//! ```

use std::sync::Arc;

use egui::{Ui, Vec2, vec2};
use panel_spec::catalog::{SECTION, SECTION_HEADED, SECTION_LABEL, SECTION_NEXT, SECTION_TITLE};
use panel_spec::slice::ModelSlice;
use panel_spec::spec::Layout;
use serde_json::Value;

use super::super::need::{CARD_CHROME, Need};
use super::super::{Instance, PanelView};
use super::Room;
use crate::host::{FrameOutput, PanelHost};
use crate::media::is_made;
use crate::states;
use crate::theme::Theme;
use crate::view::Props;
use crate::views::{card, item_title};

/// The least height a column keeps in a pane before the panel scrolls
/// instead: its name, a field or two, the top of what follows.
pub const COLUMN_LEAST: f32 = 280.0;

/// How strongly a column's scroll bar shows while nobody is over it: an
/// area that runs past its pane says so without being asked.
pub const BAR_OPACITY: f32 = 0.5;

/// The room a column's scroll bar has beside the parts, when it shows.
pub const BAR_ROOM: f32 = 10.0;

/// What a part whose file isn't made yet is called in its line, by its
/// view: `No picture yet`.
const MADE: [(&str, &str); 7] = [
    ("view.image_canvas", "picture"),
    ("view.animation", "picture"),
    ("view.gallery", "picture"),
    ("view.audio", "sound"),
    ("view.video", "video"),
    ("view.model3d", "3D model"),
    ("view.tile_grid", "map"),
];

/// What any other part whose file isn't made yet is called.
const FILE: &str = "file";

/// What a part of an item's area says in place of its view while the file
/// it shows isn't made: `No picture yet`, by the view `component`.
pub fn vacant_line(component: Option<&str>) -> String {
    let what = MADE
        .iter()
        .find(|(view, _)| Some(*view) == component)
        .map_or(FILE, |(_, what)| *what);
    format!("No {what} yet")
}

/// Whether `slice` is one item's file that isn't made yet: its slot holds
/// nothing to show.
pub fn is_vacant(slice: &ModelSlice) -> bool {
    match slice {
        ModelSlice::Asset { item, slot } => !item
            .parts
            .iter()
            .any(|part| part.slot == *slot && is_made(part)),
        _ => false,
    }
}

/// What a column says once, in place of its parts.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Quiet {
    /// Nothing to show, with what would fill it (`Select a frame`).
    Empty(String),
    /// Still working on it.
    Pending,
}

/// A caption over a part of a column: what it is called.
fn caption(ui: &mut Ui, theme: &Theme, text: &str) {
    ui.label(
        egui::RichText::new(text)
            .size(theme.caption_size)
            .color(theme.text_secondary),
    );
}

impl PanelView {
    /// The parts of the item's area `layout` is, in order, when it is one:
    /// every slot of it holds one component marked as a part
    /// ([`SECTION`]), the first starting the area and no other.
    pub(super) fn column_of(&self, layout: &Layout) -> Option<Vec<Arc<Instance>>> {
        let mut parts = Vec::new();
        for slot in layout.slots() {
            let instance = self.lone_instance(slot)?;
            let section = Props::new(&instance.props).str(SECTION)?.to_owned();
            let carries_on = section == SECTION_NEXT;
            if carries_on == parts.is_empty() {
                return None;
            }
            parts.push(instance);
        }
        (!parts.is_empty()).then_some(parts)
    }

    /// What a column of `parts` says once in place of them all, when
    /// every one of them would say the same: nothing to show (no item is
    /// picked, or the picked one is gone), or still working on it.
    fn quiet(&self, parts: &[Arc<Instance>]) -> Option<Quiet> {
        let slice = |part: &Arc<Instance>| self.slices.get(&part.id).map(Arc::as_ref);
        let empty = |part: &Arc<Instance>| matches!(slice(part), Some(ModelSlice::Empty { .. }));
        let pending = |part: &Arc<Instance>| matches!(slice(part), Some(ModelSlice::Pending));
        if parts.iter().all(pending) {
            return Some(Quiet::Pending);
        }
        let first = parts.first().filter(|_| parts.iter().all(empty))?;
        let hint = match slice(first) {
            Some(ModelSlice::Empty { hint }) if !hint.is_empty() => hint.clone(),
            _ => self.empty_hint(first),
        };
        Some(Quiet::Empty(hint))
    }

    /// The name over a column whose first part is `instance`, when that
    /// part is `headed` and shows an item: the item's [`SECTION_TITLE`]
    /// field when it holds text, else its title.
    fn column_name(&self, instance: &Instance) -> Option<String> {
        let props = Props::new(&instance.props);
        if props.str(SECTION) != Some(SECTION_HEADED) {
            return None;
        }
        let slice = self.slices.get(&instance.id);
        let item = match slice.map_or(self.placeholder.as_ref(), Arc::as_ref) {
            ModelSlice::Item { item } | ModelSlice::Asset { item, .. } => item,
            // One field's value comes with its item's key alone.
            ModelSlice::Field { item, .. } => {
                let id = item.split_once('/').map_or(item.as_str(), |(_, id)| id);
                return Some(id.to_owned());
            }
            _ => return None,
        };
        let named = props
            .str(SECTION_TITLE)
            .and_then(|field| item.fields.get(field))
            .and_then(Value::as_str)
            .filter(|text| !text.trim().is_empty());
        Some(named.map_or_else(|| item_title(item), str::to_owned))
    }

    /// What `instance` says in place of its view: [`vacant_line`], when it
    /// is a part of an item's area and the file it shows isn't made yet.
    pub(super) fn vacant(&self, instance: &Instance, slice: &ModelSlice) -> Option<String> {
        let part = instance.props.contains_key(SECTION) && is_vacant(slice);
        part.then(|| vacant_line(instance.component.as_deref()))
    }

    /// The parts of a column, top to bottom: one line when nothing is
    /// picked (in the middle of `room`, when the column has a height to
    /// fill), else the item's name and each part under its label. What it
    /// left blank over that one line to put it in the middle, which is
    /// none of what the column needs.
    fn column_body(
        &mut self,
        ui: &mut Ui,
        host: &dyn PanelHost,
        (parts, room): (&[Arc<Instance>], Option<f32>),
        theme: &Theme,
        out: &mut FrameOutput,
    ) -> f32 {
        if let Some(quiet) = self.quiet(parts) {
            let line = ui.text_style_height(&egui::TextStyle::Body) + 2.0 * theme.gap;
            let above = room.map_or(0.0, |room| ((room - line) / 2.0).max(0.0));
            ui.add_space(above);
            match quiet {
                Quiet::Empty(hint) => states::empty(ui, theme, &hint),
                Quiet::Pending => states::pending(ui, theme),
            }
            return above;
        }
        if let Some(name) = self.column_name(&parts[0]) {
            let text = egui::RichText::new(name)
                .size(theme.heading_size)
                .color(theme.text);
            ui.add(egui::Label::new(text).wrap());
            ui.add_space(theme.gap / 2.0);
        }
        for (at, instance) in parts.iter().enumerate() {
            if at > 0 {
                ui.add_space(theme.section_gap / 2.0);
            }
            if let Some(label) = Props::new(&instance.props).str(SECTION_LABEL) {
                caption(ui, theme, label);
            }
            self.instance_body(ui, host, instance, theme, Room::Natural, out);
        }
        0.0
    }

    /// A column at its natural height, on its card: an item's area that
    /// shares no pane (alone on the panel, or under a tab). The panel
    /// scrolls it. What it needs.
    pub(super) fn column(
        &mut self,
        ui: &mut Ui,
        host: &dyn PanelHost,
        parts: &[Arc<Instance>],
        theme: &Theme,
        out: &mut FrameOutput,
    ) -> Need {
        let drawn = ui.scope(|ui| {
            card(ui, theme, |ui| {
                self.column_body(ui, host, (parts, None), theme, out);
            });
        });
        Need::fixed(drawn.response.rect.height())
    }

    /// A column in a pane: its card as high as the pane, the parts
    /// scrolling together inside it with the bar showing whenever there is
    /// more. What it needs (it takes the room there is, and keeps
    /// [`COLUMN_LEAST`] or less when it is short), and what it holds and
    /// shows: across, for what is cut at the pane's edge; never down,
    /// where it scrolls by design. A line put in the middle of the card
    /// needs only itself, so the pane's size never feeds what it needs.
    pub(super) fn column_in(
        &mut self,
        child: &mut Ui,
        host: &dyn PanelHost,
        (parts, path): (&[Arc<Instance>], &str),
        theme: &Theme,
        out: &mut FrameOutput,
    ) -> (Need, (Vec2, Vec2)) {
        let mut shown = (Vec2::ZERO, Vec2::ZERO);
        let mut blank = 0.0;
        card(child, theme, |ui| {
            let inner = ui.available_height().max(0.0);
            ui.set_min_height(inner);
            // The bar shows whenever there is more, in room of its own:
            // over the parts it would cover the ends of their fields.
            let scroll = &mut ui.spacing_mut().scroll;
            scroll.dormant_handle_opacity = BAR_OPACITY;
            scroll.floating_allocated_width = BAR_ROOM;
            let scrolled = egui::ScrollArea::vertical()
                .id_salt(("column", path))
                .max_height(inner)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    self.column_body(ui, host, (parts, Some(inner)), theme, out)
                });
            blank = scrolled.inner;
            shown = (scrolled.content_size, scrolled.inner_rect.size());
        });
        let (holds, showing) = shown;
        let need = Need {
            least: (holds.y - blank + CARD_CHROME).min(COLUMN_LEAST),
            grows: true,
        };
        (need, (holds, vec2(showing.x, holds.y)))
    }
}

#[cfg(test)]
mod tests;
