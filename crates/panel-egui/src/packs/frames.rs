//! `ctl.sprite_frames`: reorder, duplicate, remove and retime a sprite's
//! frames.
//!
//! It works on a strip bound to a sprite's linked frame items (`linked:
//! [sprite, frames]`, the sprite possibly a selection): a click picks a
//! frame (pack state), a drag reorders (`SetField` of each moved frame's
//! order field, `order` by default), and its controls move the picked
//! frame earlier or later, duplicate it (`CreateItem` of a copy, `SetAsset`
//! so it shares the picture, `AddLink` from the sprite, and the orders
//! after it), remove it from the sprite (`RemoveLink`; the frame item
//! stays), and set how long it shows (`SetField` of `duration_ms`). Off,
//! with the reason, when the frames' edit policy refuses; not drawn at
//! all when the strip is not a sprite's frames (a sheet's one picture),
//! where it could change nothing.

use egui::Ui;
use panel_spec::slice::{ModelSlice, Mutation, MutationKind, SliceItem, ViewState};
use panel_spec::{ItemRef, PackRef, Source};
use serde_json::{Value, json};

use crate::controls::{self, ButtonStyle, NumberSpec, settled};
use crate::pack::{ControllerPack, PackCx, PackOutput};
use crate::packs::arrange::moves;
use crate::packs::{pack_state, reason};
use crate::view::{Reorder, ViewNeeds, ViewResponse};

/// Why they wait for a pick.
pub const PICK: &str = "Pick a frame to change it";

/// `ctl.sprite_frames`.
pub struct SpriteFrames;

/// The sprite and link the strip's frames come through.
pub fn sprite(
    binding: Option<&panel_spec::Binding>,
    state: &ViewState,
) -> Option<(String, String)> {
    let Source::Linked { from, link } = &binding?.source else {
        return None;
    };
    let key = match from {
        ItemRef::Key(key) => key.clone(),
        ItemRef::Selection(name) => state.selected(name).first()?.clone(),
    };
    Some((key, link.clone()))
}

/// The frames in play order, by `field`.
fn ordered<'a>(items: &'a [SliceItem], field: &str) -> Vec<&'a SliceItem> {
    let mut items: Vec<&SliceItem> = items.iter().collect();
    items.sort_by_key(|item| {
        item.fields
            .get(field)
            .and_then(Value::as_i64)
            .unwrap_or(i64::MAX)
    });
    items
}

/// Each frame's key and its order now, in play order.
fn places(frames: &[&SliceItem], field: &str) -> Vec<(String, Option<i64>)> {
    frames
        .iter()
        .map(|item| {
            (
                item.key.clone(),
                item.fields.get(field).and_then(Value::as_i64),
            )
        })
        .collect()
}

/// A key for a copy of `key` that no frame has.
fn copy_key(key: &str, frames: &[&SliceItem]) -> String {
    (1..)
        .map(|n| match n {
            1 => format!("{key}-copy"),
            n => format!("{key}-copy{n}"),
        })
        .find(|candidate| frames.iter().all(|item| item.key != *candidate))
        .unwrap_or_default()
}

/// The mutations that duplicate frame `at` into place `at + 1`.
pub fn duplicate(
    frames: &[&SliceItem],
    at: usize,
    sprite: (&str, &str),
    field: &str,
) -> Vec<Mutation> {
    let original = frames[at];
    let key = copy_key(&original.key, frames);
    let id = key
        .split_once('/')
        .map_or(key.as_str(), |(_, id)| id)
        .to_owned();
    let mut fields = original.fields.clone();
    fields.insert(field.to_owned(), json!(at + 1));
    let mut out = vec![Mutation::CreateItem {
        kind: original.kind.clone(),
        id: Some(id),
        fields,
    }];
    out.extend(original.parts.iter().filter_map(|part| {
        Some(Mutation::SetAsset {
            item: key.clone(),
            slot: part.slot.clone(),
            path: part.path.clone()?,
        })
    }));
    out.push(Mutation::AddLink {
        from: sprite.0.to_owned(),
        link: sprite.1.to_owned(),
        to: key,
    });
    for (place, item) in frames.iter().enumerate() {
        let want = if place > at { place + 1 } else { place } as i64;
        if item.fields.get(field).and_then(Value::as_i64) != Some(want) {
            out.push(Mutation::SetField {
                item: item.key.clone(),
                path: format!("/{field}"),
                value: json!(want),
            });
        }
    }
    out
}

/// Why the frames cannot be changed, if they cannot.
fn refused(items: &[SliceItem]) -> Option<String> {
    items
        .iter()
        .find(|item| !item.policy.permits(MutationKind::SetField))
        .map(|item| {
            format!(
                "These frames are {}, so they cannot be changed here",
                item.policy.name()
            )
        })
}

impl ControllerPack for SpriteFrames {
    fn id(&self) -> &'static str {
        "ctl.sprite_frames"
    }

    fn configure(&self, _attached: &PackRef, needs: &mut ViewNeeds) {
        needs.reorder = true;
        needs.pick = true;
    }

    /// Only on a sprite's linked frames: on anything else (a sheet's one
    /// picture) the controls could do nothing, so none are drawn.
    fn has_affordances(&self, cx: &PackCx<'_>, _slice: &ModelSlice) -> bool {
        cx.binding
            .is_some_and(|binding| matches!(binding.source, Source::Linked { .. }))
    }

    fn affordances(
        &self,
        ui: &mut Ui,
        cx: &PackCx<'_>,
        state: &mut ViewState,
        slice: &ModelSlice,
    ) -> PackOutput {
        let mut out = PackOutput::default();
        let linked = sprite(cx.binding, state);
        // Not a sprite's frames (yet: its selection is empty, or they are
        // loading): nothing to change, so nothing is drawn.
        let (ModelSlice::Collection { items }, Some((from, link))) = (slice, linked) else {
            return out;
        };
        if let Some(why) = refused(items) {
            reason(ui, cx, &why);
            return out;
        }
        let field = cx.attached.param_str("order_field").unwrap_or("order");
        let duration_field = cx
            .attached
            .param_str("duration_field")
            .unwrap_or("duration_ms");
        let frames = ordered(items, field);
        let mine = pack_state(state, cx);
        let picked = mine.get("frame").and_then(Value::as_str).map(str::to_owned);
        let Some(at) = picked.and_then(|key| frames.iter().position(|item| item.key == key)) else {
            reason(ui, cx, PICK);
            return out;
        };
        let frame = frames[at];
        let keys = places(&frames, field);
        ui.horizontal_wrapped(|ui| {
            reason(ui, cx, &format!("Frame {} of {}", at + 1, frames.len()));
            let earlier = controls::button(ui, "Move earlier", ButtonStyle::Secondary, at > 0);
            if earlier.clicked() {
                let to = at - 1;
                out.mutations = moves(
                    &keys,
                    &Reorder {
                        key: frame.key.clone(),
                        to,
                    },
                    field,
                );
            }
            let later = controls::button(
                ui,
                "Move later",
                ButtonStyle::Secondary,
                at + 1 < frames.len(),
            );
            if later.clicked() {
                let to = at + 1;
                out.mutations = moves(
                    &keys,
                    &Reorder {
                        key: frame.key.clone(),
                        to,
                    },
                    field,
                );
            }
            if controls::button(ui, "Duplicate", ButtonStyle::Secondary, true).clicked() {
                out.mutations = duplicate(&frames, at, (&from, &link), field);
            }
            if controls::button(ui, "Remove", ButtonStyle::Secondary, true).clicked() {
                out.mutations = vec![Mutation::RemoveLink {
                    from: from.clone(),
                    link: link.clone(),
                    to: frame.key.clone(),
                }];
            }
        });
        let pointer = format!("/{duration_field}");
        let current = frame
            .fields
            .get(duration_field)
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        let mine = pack_state(state, cx);
        let mut value = mine.get("draft").and_then(Value::as_f64).unwrap_or(current);
        let spec = NumberSpec {
            label: "Shows for",
            min: Some(1.0),
            max: None,
            step: Some(10.0),
            slider: false,
            integer: true,
            unit: Some("ms"),
        };
        let response = controls::number(ui, &spec, &mut value);
        if response.changed() {
            mine["draft"] = json!(value);
        }
        if settled(&response) {
            mine["draft"] = Value::Null;
            if value != current {
                out.mutations = vec![Mutation::SetField {
                    item: frame.key.clone(),
                    path: pointer,
                    value: json!(value as u64),
                }];
            }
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
        if let Some(key) = &response.clicked {
            pack_state(state, cx)["frame"] = json!(key);
        }
        let (ModelSlice::Collection { items }, Some(reorder)) = (slice, &response.reorder) else {
            return out;
        };
        if refused(items).is_some() {
            return out;
        }
        let field = cx.attached.param_str("order_field").unwrap_or("order");
        let frames = ordered(items, field);
        out.mutations = moves(&places(&frames, field), reorder, field);
        out
    }
}

#[cfg(test)]
mod tests;
