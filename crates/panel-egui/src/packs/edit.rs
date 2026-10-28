//! `ctl.field_edit`, `ctl.text_edit` and `ctl.annotate`: the packs that
//! turn what a person typed into mutations.
//!
//! The view draws the inputs once a pack that takes edits is attached
//! ([`crate::ViewNeeds::edits`]) and the item's edit policy permits; the
//! pack turns each reported edit into a `SetField`. Where the policy
//! refuses, the pack shows why instead, so a read-only item is never a
//! mystery.

use egui::Ui;
use panel_spec::PackRef;
use panel_spec::slice::{ModelSlice, Mutation, MutationKind, Region, ViewState};
use serde_json::{Value, json};

use crate::controls::{self, ButtonStyle};
use crate::pack::{ControllerPack, PackCx, PackOutput, bound_items, refusal, single_item};
use crate::packs::{pack_state, reason};
use crate::view::{ViewNeeds, ViewResponse};

/// What the add-note box says while empty.
pub const NOTE_HINT: &str = "Add a note";
/// The add-note button.
pub const ADD_NOTE: &str = "Add note";

/// `ctl.field_edit`: edit fields in place.
pub struct FieldEdit;

/// `ctl.text_edit`: edit a document or text field.
pub struct TextEdit;

/// `ctl.annotate`: leave notes on an item, or a region of it.
pub struct Annotate;

/// Why the item `slice` is about cannot be edited, if it cannot.
fn why_not(slice: &ModelSlice, kind: MutationKind) -> Option<String> {
    let (item, policy) = single_item(slice)?;
    // A project file is locked for what it is: too large, or not text.
    let file = item.kind == "file" && !policy.permits(kind);
    if file {
        let truncated = item.fields.get("truncated") == Some(&Value::Bool(true));
        return Some(match truncated {
            true => "This file is too large to edit here".to_owned(),
            false => "This file is not text".to_owned(),
        });
    }
    refusal(
        policy,
        kind,
        &format!("This {}", item.kind.replace('_', " ")),
    )
}

/// `SetFileText` for each project file's text the view reported edited.
fn set_texts(response: &ViewResponse) -> Vec<Mutation> {
    response
        .file_edits
        .iter()
        .map(|edit| Mutation::SetFileText {
            item: edit.item.clone(),
            text: edit.text.clone(),
            base_sha256: edit.base_sha256.clone(),
        })
        .collect()
}

/// `SetField` for each edit the view reported.
fn set_fields(response: &ViewResponse) -> PackOutput {
    PackOutput {
        mutations: response
            .edits
            .iter()
            .map(|edit| Mutation::SetField {
                item: edit.item.clone(),
                path: edit.path.clone(),
                value: edit.value.clone(),
            })
            .collect(),
        ..PackOutput::default()
    }
}

/// The caption that tells why editing is off.
fn show_reason(ui: &mut Ui, cx: &PackCx<'_>, slice: &ModelSlice) -> PackOutput {
    // Only drawn when there is a reason to give.
    for why in why_not(slice, MutationKind::SetField).into_iter() {
        reason(ui, cx, &format!("Read-only. {why}."));
    }
    PackOutput::default()
}

impl ControllerPack for FieldEdit {
    fn id(&self) -> &'static str {
        "ctl.field_edit"
    }

    fn configure(&self, attached: &PackRef, needs: &mut ViewNeeds) {
        needs.edits = true;
        let fields: Vec<String> = attached
            .params
            .get("fields")
            .and_then(Value::as_array)
            .map(|names| {
                names
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        if !fields.is_empty() {
            needs.edit_fields = Some(fields);
        }
    }

    fn has_affordances(&self, _cx: &PackCx<'_>, slice: &ModelSlice) -> bool {
        why_not(slice, MutationKind::SetField).is_some()
    }

    fn affordances(
        &self,
        ui: &mut Ui,
        cx: &PackCx<'_>,
        _state: &mut ViewState,
        slice: &ModelSlice,
    ) -> PackOutput {
        show_reason(ui, cx, slice)
    }

    fn handle_input(
        &self,
        _cx: &PackCx<'_>,
        _state: &mut ViewState,
        _slice: &ModelSlice,
        response: &ViewResponse,
    ) -> PackOutput {
        set_fields(response)
    }
}

impl ControllerPack for TextEdit {
    fn id(&self) -> &'static str {
        "ctl.text_edit"
    }

    fn configure(&self, _attached: &PackRef, needs: &mut ViewNeeds) {
        needs.edits = true;
    }

    fn has_affordances(&self, _cx: &PackCx<'_>, slice: &ModelSlice) -> bool {
        why_not(slice, MutationKind::SetField).is_some()
    }

    fn affordances(
        &self,
        ui: &mut Ui,
        cx: &PackCx<'_>,
        _state: &mut ViewState,
        slice: &ModelSlice,
    ) -> PackOutput {
        show_reason(ui, cx, slice)
    }

    fn handle_input(
        &self,
        _cx: &PackCx<'_>,
        _state: &mut ViewState,
        _slice: &ModelSlice,
        response: &ViewResponse,
    ) -> PackOutput {
        let mut out = set_fields(response);
        out.mutations.extend(set_texts(response));
        out
    }
}

/// The region the component's own region selection holds, if it has one:
/// the declared selection whose `of` is this instance.
fn region_of(cx: &PackCx<'_>, state: &ViewState) -> Option<Region> {
    cx.decls
        .iter()
        .find(|(_, decl)| decl.of.as_deref() == Some(cx.instance))
        .and_then(|(name, _)| state.region(name).cloned())
}

impl ControllerPack for Annotate {
    fn id(&self) -> &'static str {
        "ctl.annotate"
    }

    fn has_affordances(&self, _cx: &PackCx<'_>, slice: &ModelSlice) -> bool {
        matches!(
            slice,
            ModelSlice::Item { .. } | ModelSlice::Asset { .. } | ModelSlice::Field { .. }
        )
    }

    fn affordances(
        &self,
        ui: &mut Ui,
        cx: &PackCx<'_>,
        state: &mut ViewState,
        slice: &ModelSlice,
    ) -> PackOutput {
        let mut out = PackOutput::default();
        // Only offered for a slice that is about an item; every edit
        // policy permits a note.
        let item = bound_items(slice).into_iter().next().unwrap_or_default();
        let region = region_of(cx, state);
        let draft = pack_state(state, cx);
        let mut note = draft
            .get("note")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        controls::text_field(ui, cx.id.with("note"), "", NOTE_HINT, false, &mut note);
        let ready = !note.trim().is_empty();
        if controls::button(ui, ADD_NOTE, ButtonStyle::Secondary, ready).clicked() {
            out.mutations.push(Mutation::Annotate {
                item,
                note: note.trim().to_owned(),
                region,
            });
            note.clear();
        }
        draft["note"] = json!(note);
        out
    }
}

#[cfg(test)]
mod tests;
