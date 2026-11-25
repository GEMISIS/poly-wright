//! A panel's spec changed in place, checked first, versioned.
//!
//! - **edit_panel:** the Project Agent changes a panel by a small diff:
//!   attach a controller pack to make a preview editable, rebind a
//!   component, retitle it. A new panel is still the panel designer's. The
//!   diff is a JSON Merge Patch (RFC 7386) of the spec as its file holds it
//!   ([`merge_patch`]).
//! - **Edit prompt:** the user changes an agent button's prompt template in
//!   the Spec drawer ([`Service::edit_prompt`]); the panel asks with the
//!   button's place and the new template.
//!
//! Either way the changed spec is checked against the catalog and the model
//! before anything is written; what doesn't check comes back as the
//! structured problems (to the agent as its tool's answer, to the panel as
//! a refusal), and the panel is untouched. Saved, it is versioned like any
//! change to a panel (the version before is kept, so restore_panel undoes
//! it), and the open panel picks it up from its file.

use std::sync::Arc;

use panel_spec::catalog::Catalog;
use panel_spec::{ErrorCode, PanelError, Where};
use polywright_backend::tools::EditPanelArgs;
use polywright_core::panel::{self, PanelStorage};
use polywright_core::panel_versions::ChangedBy;
use serde_json::{Value, json};

use crate::calls::NO_STATE;
use crate::service::Service;

/// The version summary of a prompt edited in the app.
pub(crate) const PROMPT_EDITED: &str = "prompt template edited in the app";

/// The controller `pack` of the instance `instance` (a component's slot, or
/// `header[i]` / `components[i]`) in the spec `doc`, to change.
fn controller_mut<'a>(doc: &'a mut Value, instance: &str, pack: usize) -> Option<&'a mut Value> {
    let indexed = |list: &str| {
        instance
            .strip_prefix(list)?
            .strip_prefix('[')?
            .strip_suffix(']')?
            .parse::<usize>()
            .ok()
    };
    let entry = if let Some(index) = indexed("header") {
        doc.get_mut("header")?.get_mut(index)?
    } else if let Some(index) = indexed("components") {
        doc.get_mut("components")?.get_mut(index)?
    } else {
        doc.get_mut("components")?
            .as_array_mut()?
            .iter_mut()
            .find(|component| component.get("slot").and_then(Value::as_str) == Some(instance))?
    };
    entry.get_mut("controllers")?.get_mut(pack)
}

/// `target` with `patch` merged in: each of the patch's keys replaces the
/// target's, a null removes one, and an object merges into the object
/// there. A patch that is not an object replaces the target whole.
pub(crate) fn merge_patch(target: &mut Value, patch: &Value) {
    let Value::Object(changes) = patch else {
        *target = patch.clone();
        return;
    };
    if !target.is_object() {
        *target = json!({});
    }
    let fields = target.as_object_mut().expect("made an object");
    for (key, change) in changes {
        match change {
            Value::Null => {
                fields.remove(key);
            }
            change => merge_patch(fields.entry(key.clone()).or_insert(Value::Null), change),
        }
    }
}

impl Service {
    /// edit_panel: patch the panel `args.id`'s spec, check it, and save it
    /// as a new version; what changed, or the problems that kept it.
    pub(crate) fn edit_panel(&self, args: &EditPanelArgs) -> Result<String, String> {
        if !self.store.exists() {
            return Err(NO_STATE.to_string());
        }
        let id = &args.id;
        let state = self
            .panel_state(id)
            .ok_or_else(|| format!("There is no panel \"{id}\" (or its file is broken)."))?;
        // A panel's state is only ever one whose file reads.
        let mut doc = panel::from_text(&state.panel)
            .map(|file| file.doc)
            .unwrap_or_default();
        let before = doc.clone();
        merge_patch(&mut doc, args.patch.as_ref().unwrap_or(&Value::Null));
        if let Some(why) = crate::designer_route::reworked(&before, &doc) {
            return Err(crate::designer_route::rework_refused(id, &why));
        }
        let summary = match args.summary.trim() {
            "" => "changed by the Project Agent",
            summary => summary,
        };
        let hash = self
            .save_doc(id, state.storage, doc, ChangedBy::Agent, summary)
            .map_err(|errors| match errors {
                Saving::Check(errors) => format!(
                    "The panel \"{id}\" wasn't changed: the patched spec doesn't check. Fix the \
                     patch and call edit_panel again.\n{}",
                    json!({"errors": errors})
                ),
                Saving::Write(error) => {
                    format!("PolyWright couldn't save the panel \"{id}\": {error}")
                }
            })?;
        Ok(format!(
            "Changed the panel \"{id}\": it is at version {hash} now, and the version before it \
             is kept, so restore_panel puts it back."
        ))
    }

    /// The user edited the prompt template of the agent button `pack` of
    /// the instance `instance` on the panel `panel`: checked and saved as a
    /// new version, or refused to the panel with why.
    pub(crate) fn edit_prompt(
        self: &Arc<Self>,
        panel: &str,
        instance: &str,
        pack: usize,
        template: &str,
    ) {
        let at = || {
            Where::new()
                .panel(panel)
                .component(instance)
                .pack("ctl.invoke")
        };
        let Some(state) = self.panel_state(panel) else {
            let error = PanelError::new(
                ErrorCode::BindingUnresolvable,
                format!("There is no panel \"{panel}\" (or its file is broken)."),
            );
            self.refused(panel, vec![error.at(at())]);
            return;
        };
        let mut doc = panel::from_text(&state.panel)
            .map(|file| file.doc)
            .unwrap_or_default();
        let found = controller_mut(&mut doc, instance, pack).filter(|controller| {
            controller.get("pack").and_then(Value::as_str) == Some("ctl.invoke")
        });
        let Some(controller) = found else {
            let error = PanelError::new(
                ErrorCode::BindingUnresolvable,
                format!(
                    "{instance} has no agent button to edit the prompt of (controller {pack})."
                ),
            );
            self.refused(panel, vec![error.at(at())]);
            return;
        };
        controller["prompt"] = json!(template);
        let saved = self.save_doc(panel, state.storage, doc, ChangedBy::You, PROMPT_EDITED);
        match saved {
            Ok(_) => tracing::info!(%panel, %instance, pack, "a prompt template was edited"),
            Err(Saving::Check(errors)) => self.refused(panel, errors),
            Err(Saving::Write(error)) => {
                let error = PanelError::new(
                    ErrorCode::OutOfScope,
                    format!("PolyWright couldn't save the panel \"{panel}\": {error}"),
                );
                self.refused(panel, vec![error.at(at())]);
            }
        }
    }

    /// Check the spec `doc` of the panel `id` and save it as a new version
    /// by `by`, summarized `summary`: its new hash, or what kept it.
    pub(crate) fn save_doc(
        &self,
        id: &str,
        storage: PanelStorage,
        mut doc: Value,
        by: ChangedBy,
        summary: &str,
    ) -> Result<String, Saving> {
        // A change edits the panel, never which panel it is.
        doc["panel_id"] = json!(id);
        let text = panel_spec::yaml::to_yaml(&doc);
        let errors = match panel_spec::yaml::parse_panel(&text) {
            Ok(spec) => {
                let model =
                    crate::known_agents::KnownAgents::new(self.model(), self.button_agents());
                panel_spec::validate::validate(&spec, &Catalog::builtin(), &model)
            }
            Err(error) => vec![error],
        };
        // A spec that checks is a panel file: its id is the panel's own.
        let edited = panel::from_text(&text).ok().filter(|_| errors.is_empty());
        let Some(edited) = edited else {
            return Err(Saving::Check(errors));
        };
        let ids = [id.to_owned()];
        let _changing = self.panel_change();
        self.before_panel_change(&ids);
        panel::write_panel(&self.project.root, storage, &edited)
            .map_err(|error| Saving::Write(error.to_string()))?;
        self.after_panel_change(&ids, by, summary);
        Ok(self.panel_hash(id).unwrap_or_default())
    }
}

/// Why a changed spec wasn't saved.
#[derive(Debug)]
pub(crate) enum Saving {
    /// It doesn't check.
    Check(Vec<PanelError>),
    /// Its file couldn't be written.
    Write(String),
}

impl Saving {
    /// Why the panel `id` wasn't saved, in a sentence.
    pub(crate) fn said(&self, id: &str) -> String {
        match self {
            Self::Check(errors) => {
                let problems: Vec<&str> =
                    errors.iter().map(|error| error.message.as_str()).collect();
                format!("the panel \"{id}\" doesn't check: {}", problems.join("; "))
            }
            Self::Write(error) => format!("PolyWright couldn't save the panel \"{id}\": {error}"),
        }
    }
}

#[cfg(test)]
mod tests;
