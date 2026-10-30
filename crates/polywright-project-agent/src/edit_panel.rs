//! edit_panel: the Project Agent changes a panel's spec in place, by a
//! small diff: attach a controller pack to make a preview editable, rebind
//! a component, retitle it. A new panel is still the panel designer's.
//!
//! The diff is a JSON Merge Patch (RFC 7386) of the spec as its file holds
//! it ([`merge_patch`]). The patched spec is checked against the catalog
//! and the model before anything is written; what doesn't check comes back
//! as the structured problems, and the panel is untouched. Saved, it is
//! versioned like any change to a panel (the version before is kept, so
//! restore_panel undoes it), and the open panel picks it up from its file.

use panel_spec::catalog::Catalog;
use polywright_backend::tools::EditPanelArgs;
use polywright_core::panel;
use polywright_core::panel_versions::ChangedBy;
use serde_json::{Value, json};

use crate::calls::NO_STATE;
use crate::service::Service;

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
        merge_patch(&mut doc, args.patch.as_ref().unwrap_or(&Value::Null));
        // The patch changes the panel, never which panel it is.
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
            return Err(format!(
                "The panel \"{id}\" wasn't changed: the patched spec doesn't check. Fix the \
                 patch and call edit_panel again.\n{}",
                json!({"errors": errors})
            ));
        };
        let ids = [id.clone()];
        let _changing = self.panel_change();
        self.before_panel_change(&ids);
        panel::write_panel(&self.project.root, state.storage, &edited)
            .map_err(|error| format!("PolyWright couldn't save the panel \"{id}\": {error}"))?;
        let summary = match args.summary.trim() {
            "" => "changed by the Project Agent",
            summary => summary,
        };
        self.after_panel_change(&ids, ChangedBy::Agent, summary);
        let hash = self.panel_hash(id).unwrap_or_default();
        Ok(format!(
            "Changed the panel \"{id}\": it is at version {hash} now, and the version before it \
             is kept, so restore_panel puts it back."
        ))
    }
}

#[cfg(test)]
mod tests;
