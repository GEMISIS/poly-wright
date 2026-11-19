//! `ctl.field_edit`, `ctl.text_edit` and `ctl.annotate`: the packs that
//! turn what a person typed into mutations.
//!
//! The view draws the inputs once a pack that takes edits is attached
//! ([`crate::ViewNeeds::edits`]) and the item's edit policy permits; the
//! pack turns each reported edit into a `SetField`, or, for one of the
//! item's links (a property its kind's view schema marks
//! [`panel_spec::schema::LINK_MARK`]), into the `AddLink` and
//! `RemoveLink` that make it point at what was picked. Where the policy
//! refuses, the pack shows why instead, so a read-only item is never a
//! mystery.

use egui::Ui;
use panel_spec::PackRef;
use panel_spec::schema::LINK_MARK;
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

/// `SetField` for each edit the view reported; for an edit of one of
/// the item's links, the links added and removed.
fn set_fields(cx: &PackCx<'_>, slice: &ModelSlice, response: &ViewResponse) -> PackOutput {
    let mut mutations = Vec::new();
    for edit in &response.edits {
        match linked(cx, slice, edit) {
            Some((link, now)) => mutations.extend(relink(edit, link, &now)),
            None => mutations.push(Mutation::SetField {
                item: edit.item.clone(),
                path: edit.path.clone(),
                value: edit.value.clone(),
            }),
        }
    }
    PackOutput {
        mutations,
        ..PackOutput::default()
    }
}

/// When `edit` is of one of its item's links: the link's name and the
/// keys it points at now.
fn linked<'a>(
    cx: &PackCx<'_>,
    slice: &ModelSlice,
    edit: &'a crate::view::FieldEdit,
) -> Option<(&'a str, Vec<String>)> {
    let (item, _) = single_item(slice)?;
    let name = edit.path.trim_start_matches('/');
    let schema = cx.host.kind_schema(&item.kind)?;
    let mark = format!("/properties/{name}/{LINK_MARK}");
    (schema.pointer(&mark) == Some(&Value::Bool(true)))
        .then(|| (name, item.refs.get(name).cloned().unwrap_or_default()))
}

/// The links that make `link` of the edited item point at what the edit
/// picked (a key, keys, or nothing) rather than `now`: each key dropped
/// unlinked, each new one linked. A link to one is moved by linking the
/// new key alone (the store lets go of the old), so one pick is one
/// change.
fn relink(edit: &crate::view::FieldEdit, link: &str, now: &[String]) -> Vec<Mutation> {
    if let Value::String(key) = &edit.value
        && !key.is_empty()
    {
        let moved = Mutation::AddLink {
            from: edit.item.clone(),
            link: link.to_owned(),
            to: key.clone(),
        };
        return match now.contains(key) {
            true => Vec::new(),
            false => vec![moved],
        };
    }
    let picked: Vec<String> = match &edit.value {
        Value::Array(keys) => keys
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect(),
        _ => Vec::new(),
    };
    let dropped = now.iter().filter(|key| !picked.contains(key));
    let added = picked.iter().filter(|key| !now.contains(key));
    let unlink = dropped.map(|to| Mutation::RemoveLink {
        from: edit.item.clone(),
        link: link.to_owned(),
        to: to.clone(),
    });
    let link_to = added.map(|to| Mutation::AddLink {
        from: edit.item.clone(),
        link: link.to_owned(),
        to: to.clone(),
    });
    unlink.chain(link_to).collect()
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
        cx: &PackCx<'_>,
        _state: &mut ViewState,
        slice: &ModelSlice,
        response: &ViewResponse,
    ) -> PackOutput {
        set_fields(cx, slice, response)
    }
}

impl ControllerPack for TextEdit {
    fn id(&self) -> &'static str {
        "ctl.text_edit"
    }

    fn configure(&self, attached: &PackRef, needs: &mut ViewNeeds) {
        needs.edits = true;
        // The field it names is the one its document shows and edits.
        let field = attached.params.get("field").and_then(Value::as_str);
        if let Some(field) = field {
            needs.text_field = Some(field.to_owned());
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
        cx: &PackCx<'_>,
        _state: &mut ViewState,
        slice: &ModelSlice,
        response: &ViewResponse,
    ) -> PackOutput {
        let mut out = set_fields(cx, slice, response);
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
