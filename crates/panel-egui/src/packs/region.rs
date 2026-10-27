//! `ctl.select_region`: dragging out a region (a rectangle on a picture,
//! a range of cells, a stretch of time) writes it to the region selection
//! named by `into:`. It never mutates: the region is view state, and the
//! slice an agent is asked to work on (`ctl.invoke` with `slice:
//! $region`).
//!
//! Its controls say what is selected, in the user's terms, with a Clear
//! selection button; with nothing selected they say the whole of it
//! applies ("No area selected — applies to the whole image").

use egui::Ui;
use panel_spec::PackRef;
use panel_spec::slice::{ModelSlice, Region, SelectionValue, ViewState};
use panel_spec::spec::RegionShape;

use crate::controls::{self, ButtonStyle};
use crate::pack::{ControllerPack, PackCx, PackOutput, SelectionWrite};
use crate::packs::reason;
use crate::playback::clock;
use crate::view::{ViewNeeds, ViewResponse};

/// What the clear button says.
pub const CLEAR: &str = "Clear selection";

/// `ctl.select_region`.
pub struct SelectRegion;

/// What `region` is, in words.
pub fn describe(region: &Region) -> String {
    match region {
        Region::Rect { x, y, w, h } => format!("Selected area: {w} x {h} px at {x}, {y}"),
        Region::Mask { .. } => "Selected area: a painted mask".to_owned(),
        Region::CellRange {
            row0,
            col0,
            row1,
            col1,
        } => format!(
            "Selected cells: rows {}-{}, columns {}-{}",
            row0 + 1,
            row1 + 1,
            col0 + 1,
            col1 + 1
        ),
        Region::TextRange { start, end } => format!("Selected text: characters {start}-{end}"),
        Region::TimeRange { start_ms, end_ms } => {
            format!("Selected time: {} to {}", clock(*start_ms), clock(*end_ms))
        }
        Region::Subset { items } => format!("Selected: {} items", items.len()),
        Region::NodeSet { nodes } => format!("Selected: {} nodes", nodes.len()),
    }
}

/// What applies with nothing selected, for a selection of `shape`.
pub fn whole(shape: Option<RegionShape>) -> &'static str {
    match shape {
        Some(RegionShape::CellRange) => "No cells selected — applies to the whole grid",
        Some(RegionShape::TimeRange) => "No time selected — applies to the whole clip",
        Some(RegionShape::TextRange) => "No text selected — applies to the whole document",
        Some(RegionShape::Subset | RegionShape::NodeSet) => {
            "Nothing selected — applies to everything shown"
        }
        Some(RegionShape::Rect | RegionShape::Mask) | None => {
            "No area selected — applies to the whole image"
        }
    }
}

impl ControllerPack for SelectRegion {
    fn id(&self) -> &'static str {
        "ctl.select_region"
    }

    fn configure(&self, _attached: &PackRef, needs: &mut ViewNeeds) {
        needs.region = true;
    }

    fn has_affordances(&self, _cx: &PackCx<'_>, _slice: &ModelSlice) -> bool {
        true
    }

    fn affordances(
        &self,
        ui: &mut Ui,
        cx: &PackCx<'_>,
        state: &mut ViewState,
        _slice: &ModelSlice,
    ) -> PackOutput {
        let mut out = PackOutput::default();
        let Some(into) = cx.attached.param_str("into") else {
            return out;
        };
        match state.region(into) {
            Some(region) => {
                ui.horizontal_wrapped(|ui| {
                    reason(ui, cx, &describe(region));
                    if controls::button(ui, CLEAR, ButtonStyle::Plain, true).clicked() {
                        out.selection_writes.push(SelectionWrite {
                            name: into.to_owned(),
                            value: SelectionValue::Items { items: Vec::new() },
                        });
                    }
                });
            }
            None => {
                let shape = cx.decls.get(into).and_then(|decl| decl.shape);
                reason(ui, cx, whole(shape));
            }
        }
        out
    }

    fn handle_input(
        &self,
        cx: &PackCx<'_>,
        _state: &mut ViewState,
        _slice: &ModelSlice,
        response: &ViewResponse,
    ) -> PackOutput {
        let mut out = PackOutput::default();
        if let (Some(region), Some(into)) = (&response.region, cx.attached.param_str("into")) {
            out.selection_writes.push(SelectionWrite {
                name: into.to_owned(),
                value: SelectionValue::Region(region.clone()),
            });
        }
        out
    }
}

#[cfg(test)]
mod tests;
