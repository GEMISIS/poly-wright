//! `ctl.pixel_edit`: painting on a picture's working copy, in layers.
//!
//! Its controls are the old editor's: a tool picker (Pencil, Eraser,
//! Fill, Picker, and Select, which hands drags back to selecting and
//! panning), a palette, a brush size, and the layer list (show or hide a
//! layer, remove it). The tool, color and size are the instance's view
//! state, which the canvas reads to know what a drag does.
//!
//! The file is never touched while painting. A finished stroke (or a
//! fill) becomes a [`StrokeOp`] on the user's own strokes layer: the
//! first one adds the layer (`AddEditLayer`), later ones replace its
//! payload with one more op (`UpdateLayer`). Save to file asks the store
//! to flatten the visible layers into a new file version (`CommitAsset`);
//! Discard drops the working copy (`DiscardWorkingCopy`). Everything is
//! off, with its reason, when the item's edit policy refuses it or there
//! is no picture yet; Save is off while the working copy is out of date.

use std::borrow::Cow;

use egui::{Color32, Sense, Ui, vec2};
use panel_spec::PackRef;
use panel_spec::raster::{StrokeOp, StrokesPayload, hex, parse_hex};
use panel_spec::slice::{
    Actor, EditLayer, LayerKind, ModelSlice, Mutation, MutationKind, SliceItem, SlicePart,
    ViewState, WorkingInfo,
};
use serde_json::{Value, json};

use crate::controls::{self, ButtonStyle, NumberSpec};
use crate::fields::humanize;
use crate::media::{chosen_file, is_made};
use crate::pack::{ControllerPack, PackCx, PackOutput, refusal};
use crate::packs::{pack_state, reason};
use crate::view::{PICKED, SHARED_PICKS, ViewNeeds, ViewResponse};

/// The tools, by name and label.
pub const TOOLS: [(&str, &str); 5] = [
    ("pencil", "Pencil"),
    ("eraser", "Eraser"),
    ("fill", "Fill"),
    ("picker", "Picker"),
    ("select", "Select"),
];
/// The palette offered.
pub const PALETTE: [&str; 12] = [
    "#000000", "#ffffff", "#8e8e93", "#ff3b30", "#ff9500", "#ffcc00", "#34c759", "#00c7be",
    "#007aff", "#5856d6", "#af52de", "#ff2d55",
];
/// What Save says.
pub const SAVE: &str = "Save to file";
/// What Discard says.
pub const DISCARD: &str = "Discard edits";
/// Why Save is off with nothing to save.
pub const NOTHING_TO_SAVE: &str = "Nothing to save yet";
/// Why Save is off on an out-of-date working copy.
pub const STALE: &str = "The file changed outside: settle that before saving";
/// What moving a stale copy onto the new file says.
pub const REBASE: &str = "Move my edits onto the new version";
/// What it loses.
pub const REBASE_LOSES: &str =
    "The edits stay where they were drawn, so they may no longer line up with the new picture.";
/// What keeping a stale copy as a variant says.
pub const FORK: &str = "Keep my edits as a variant";
/// What it loses.
pub const FORK_LOSES: &str =
    "The edits go on a new variant item, made from the old version; this one keeps the new file.";
/// Why everything is off without a picture.
pub const NO_PICTURE: &str = "There is no picture to paint on yet";

/// `ctl.pixel_edit`.
pub struct PixelEdit;

/// What the pack edits: the item and the picture its canvas shows (the
/// file of a slot that holds several its view state `view` picks, with
/// its address as its slot), or why it can't.
pub fn target<'a>(
    slice: &'a ModelSlice,
    view: &Value,
) -> Result<(&'a SliceItem, Cow<'a, SlicePart>), String> {
    let Some((item, part)) = chosen_file(slice, "image/", view) else {
        return Err(NO_PICTURE.to_owned());
    };
    if !is_made(&part) {
        return Err(NO_PICTURE.to_owned());
    }
    if let Some(why) = refusal(
        item.policy,
        MutationKind::AddEditLayer,
        &humanize(&item.kind),
    ) {
        return Err(why);
    }
    Ok((item, part))
}

/// What the canvas is shown of the panel's state: its picked tiles, for
/// which file it shows.
fn view_of(state: &ViewState, _cx: &PackCx<'_>) -> Value {
    let picks = state.components.get(SHARED_PICKS).cloned();
    json!({ PICKED: picks.unwrap_or_default() })
}

/// The instance's canvas state (tool, color, size), as an object.
fn canvas<'a>(state: &'a mut ViewState, cx: &PackCx<'_>) -> &'a mut Value {
    let slot = state
        .components
        .entry(cx.instance.to_owned())
        .or_insert_with(|| json!({}));
    if !slot.is_object() {
        *slot = json!({});
    }
    slot
}

/// The tool, color and brush size in hand.
fn brush(state: &mut ViewState, cx: &PackCx<'_>) -> (String, String, u32) {
    let here = canvas(state, cx);
    let tool = here
        .get("tool")
        .and_then(Value::as_str)
        .unwrap_or("pencil")
        .to_owned();
    let color = here
        .get("color")
        .and_then(Value::as_str)
        .unwrap_or(PALETTE[0])
        .to_owned();
    let size = here
        .get("size")
        .and_then(Value::as_u64)
        .unwrap_or(1)
        .clamp(1, 64) as u32;
    (tool, color, size)
}

/// The id a new strokes layer of the user's gets: `user-N`, unused.
fn fresh_id(working: Option<&WorkingInfo>) -> String {
    let taken = |id: &str| working.is_some_and(|working| working.layer(id).is_some());
    (1..)
        .map(|n| format!("user-{n}"))
        .find(|id| !taken(id))
        .unwrap_or_default()
}

/// The mutation that adds `op` to the user's strokes layer: an update of
/// the topmost one, else a new one. `pending` is the layer the pack last
/// wrote and its ops, given while the slice has not caught up with that
/// write (the item's version has not moved since).
pub fn layer_mutation(
    item: &SliceItem,
    part: &SlicePart,
    pending: Option<(String, StrokesPayload)>,
    op: StrokeOp,
) -> (Mutation, String, StrokesPayload) {
    let working = part.working.as_ref();
    let own = working.and_then(|working| {
        working
            .layers
            .iter()
            .rev()
            .find(|layer| layer.actor == Actor::User && layer.kind == LayerKind::Strokes)
    });
    let (id, mut ops, exists) = match (pending, own) {
        (Some((id, ops)), _) => (id, ops, true),
        (None, Some(layer)) => (layer.id.clone(), StrokesPayload::of(&layer.payload), true),
        (None, None) => (fresh_id(working), StrokesPayload::default(), false),
    };
    ops.ops.push(op);
    let mutation = if exists {
        Mutation::UpdateLayer {
            item: item.key.clone(),
            slot: part.slot.clone(),
            layer: id.clone(),
            payload: ops.to_value(),
        }
    } else {
        Mutation::AddEditLayer {
            item: item.key.clone(),
            slot: part.slot.clone(),
            layer: EditLayer {
                id: id.clone(),
                kind: LayerKind::Strokes,
                payload: ops.to_value(),
                visible: true,
            },
        }
    };
    (mutation, id, ops)
}

/// The layer the pack last wrote and its ops, while `item` is still at
/// the version it was then and the picture painted is the file `slot`
/// it wrote to: a stroke on another tile of a set is that tile's own,
/// never added to the last tile's layer (every tile moves the one item's
/// version, so the version alone can't tell them apart).
fn pending(
    state: &mut ViewState,
    cx: &PackCx<'_>,
    item: &SliceItem,
    slot: &str,
) -> Option<(String, StrokesPayload)> {
    let mine = pack_state(state, cx);
    let then = mine.get("version").and_then(Value::as_u64)?;
    let id = mine.get("layer").and_then(Value::as_str)?.to_owned();
    let same = mine.get("slot").and_then(Value::as_str) == Some(slot);
    (then == item.version && same).then(|| (id, StrokesPayload::of(&mine["payload"])))
}

/// What a layer is called in the list.
fn layer_name(actor: &Actor, kind: LayerKind) -> String {
    let what = match kind {
        LayerKind::Strokes => "strokes",
        LayerKind::Image => "picture",
        LayerKind::Mask => "mask",
        LayerKind::TransformOp => "transform",
    };
    match actor {
        Actor::User => format!("Your {what}"),
        Actor::Agent { id, .. } => format!("{} {what}", humanize(id)),
        Actor::External | Actor::System => format!("Outside {what}"),
    }
}

impl ControllerPack for PixelEdit {
    fn id(&self) -> &'static str {
        "ctl.pixel_edit"
    }

    fn configure(&self, _attached: &PackRef, needs: &mut ViewNeeds) {
        needs.paint = true;
    }

    fn has_affordances(&self, _cx: &PackCx<'_>, _slice: &ModelSlice) -> bool {
        true
    }

    fn affordances(
        &self,
        ui: &mut Ui,
        cx: &PackCx<'_>,
        state: &mut ViewState,
        slice: &ModelSlice,
    ) -> PackOutput {
        let mut out = PackOutput::default();
        let view = view_of(state, cx);
        let target = target(slice, &view);
        let enabled = target.is_ok();
        let (tool, color, size) = brush(state, cx);
        ui.add_enabled_ui(enabled, |ui| {
            ui.horizontal_wrapped(|ui| {
                for (name, label) in TOOLS {
                    if ui.selectable_label(tool == name, label).clicked() {
                        canvas(state, cx)["tool"] = json!(name);
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                for swatch in PALETTE {
                    let [r, g, b, a] = parse_hex(swatch).unwrap_or_default();
                    let fill = Color32::from_rgba_unmultiplied(r, g, b, a);
                    let (rect, press) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::click());
                    ui.painter().rect_filled(rect, 4.0, fill);
                    // A hairline edge, so a swatch the color of the card (white
                    // on light, black on dark) still shows.
                    ui.painter().rect_stroke(
                        rect,
                        4.0,
                        egui::Stroke::new(1.0, cx.theme.border),
                        egui::StrokeKind::Inside,
                    );
                    if color == swatch {
                        ui.painter().rect_stroke(
                            rect,
                            4.0,
                            egui::Stroke::new(2.0, cx.theme.accent),
                            egui::StrokeKind::Outside,
                        );
                    }
                    let name = format!("Color {swatch}");
                    let picked = color == swatch;
                    press.widget_info(move || {
                        egui::WidgetInfo::selected(egui::Role::Button, true, picked, name.clone())
                    });
                    if press.clicked() {
                        canvas(state, cx)["color"] = json!(swatch);
                    }
                }
            });
            let mut width = f64::from(size);
            let spec = NumberSpec {
                label: "Brush",
                min: Some(1.0),
                max: Some(32.0),
                step: Some(1.0),
                slider: true,
                integer: true,
                unit: Some("px"),
            };
            if controls::number(ui, &spec, &mut width).changed() {
                canvas(state, cx)["size"] = json!(width as u64);
            }
        });
        let (item, part) = match target {
            Ok(target) => target,
            Err(why) => {
                reason(ui, cx, &why);
                return out;
            }
        };
        let working = part.working.as_ref();
        let edit = |mutation: Mutation, out: &mut PackOutput| out.mutations.push(mutation);
        for layer in working
            .map(|w| w.layers.as_slice())
            .unwrap_or_default()
            .iter()
            .rev()
        {
            ui.horizontal_wrapped(|ui| {
                let mut shown = layer.visible;
                if controls::toggle(ui, &layer_name(&layer.actor, layer.kind), &mut shown).changed()
                {
                    edit(
                        Mutation::SetLayerVisibility {
                            item: item.key.clone(),
                            slot: part.slot.clone(),
                            layer: layer.id.clone(),
                            visible: shown,
                        },
                        &mut out,
                    );
                }
                if controls::button(ui, "Remove", ButtonStyle::Plain, true).clicked() {
                    edit(
                        Mutation::RemoveLayer {
                            item: item.key.clone(),
                            slot: part.slot.clone(),
                            layer: layer.id.clone(),
                        },
                        &mut out,
                    );
                }
            });
        }
        let layers = working.is_some_and(|w| !w.layers.is_empty());
        // A file out of date only for what its item asks now saves as any
        // file does: nothing changed under the edits.
        let changed = item.changed_outside(&part);
        let why = match () {
            _ if changed => Some(STALE),
            _ if !layers => Some(NOTHING_TO_SAVE),
            _ => None,
        };
        ui.horizontal_wrapped(|ui| {
            if controls::button(ui, SAVE, ButtonStyle::Primary, why.is_none()).clicked() {
                edit(
                    Mutation::CommitAsset {
                        item: item.key.clone(),
                        slot: part.slot.clone(),
                    },
                    &mut out,
                );
            }
            if controls::button(ui, DISCARD, ButtonStyle::Secondary, working.is_some()).clicked() {
                edit(
                    Mutation::DiscardWorkingCopy {
                        item: item.key.clone(),
                        slot: part.slot.clone(),
                    },
                    &mut out,
                );
            }
            if let Some(why) = why {
                reason(ui, cx, why);
            }
        });
        if changed && working.is_some() {
            // The decision card: each way to settle it, with what it loses.
            ui.horizontal_wrapped(|ui| {
                let rebase = controls::button(ui, REBASE, ButtonStyle::Secondary, true);
                if rebase.on_hover_text(REBASE_LOSES).clicked() {
                    edit(
                        Mutation::RebaseWorkingCopy {
                            item: item.key.clone(),
                            slot: part.slot.clone(),
                        },
                        &mut out,
                    );
                }
                let fork = controls::button(ui, FORK, ButtonStyle::Secondary, true);
                if fork.on_hover_text(FORK_LOSES).clicked() {
                    edit(
                        Mutation::ForkWorkingCopy {
                            item: item.key.clone(),
                            slot: part.slot.clone(),
                            id: None,
                        },
                        &mut out,
                    );
                }
            });
        }
        out
    }

    fn handle_input(
        &self,
        cx: &PackCx<'_>,
        state: &mut ViewState,
        slice: &ModelSlice,
        response: &ViewResponse,
    ) -> PackOutput {
        let mut out = PackOutput::default();
        let view = view_of(state, cx);
        let Ok((item, part)) = target(slice, &view) else {
            return out;
        };
        let (tool, color, size) = brush(state, cx);
        let op = match (tool.as_str(), &response.stroke, response.tap) {
            ("pencil", Some(points), _) => Some(StrokeOp::Set {
                points: points.clone(),
                color,
                size,
            }),
            ("eraser", Some(points), _) => Some(StrokeOp::Erase {
                points: points.clone(),
                size,
            }),
            ("pencil", None, Some(at)) => Some(StrokeOp::Set {
                points: vec![at],
                color,
                size,
            }),
            ("eraser", None, Some(at)) => Some(StrokeOp::Erase {
                points: vec![at],
                size,
            }),
            ("fill", _, Some(at)) => Some(StrokeOp::Fill {
                at,
                color,
                tolerance: 0,
            }),
            ("picker", _, Some(at)) => {
                // The color under the pointer in the file, into the hand.
                let under = cx
                    .host
                    .raster(&item.key, &part.slot)
                    .and_then(|r| r.get(at));
                if let Some(under) = under {
                    canvas(state, cx)["color"] = json!(hex(under));
                }
                None
            }
            _ => None,
        };
        let Some(op) = op else {
            return out;
        };
        let last = pending(state, cx, item, &part.slot);
        let (mutation, id, ops) = layer_mutation(item, &part, last, op);
        let mine = pack_state(state, cx);
        mine["layer"] = json!(id);
        mine["payload"] = ops.to_value();
        mine["version"] = json!(item.version);
        mine["slot"] = json!(part.slot);
        out.mutations.push(mutation);
        out
    }
}

#[cfg(test)]
mod tests;
