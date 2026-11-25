//! The Project Agent's panel version tools: read_panel, which shows a
//! panel whole with the version it is at; panel_versions; and
//! restore_panel.

use polywright_backend::tools::{PanelIdArgs, RestorePanelArgs};
use polywright_core::panel_versions::{self, ChangedBy, PanelState};

use crate::calls::NO_STATE;
use crate::service::Service;
use crate::tools::LIMITS;

impl Service {
    /// read_panel: the panel's version, its file and its assets, within
    /// [`LIMITS`]'s output.
    pub(crate) fn read_panel(&self, args: &PanelIdArgs) -> Result<String, String> {
        if !self.store.exists() {
            return Err(NO_STATE.to_string());
        }
        let id = &args.id;
        let state = self
            .panel_state(id)
            .ok_or_else(|| format!("There is no panel \"{id}\" (or its file is broken)."))?;
        Ok(panel_text(id, &state, LIMITS.read_output_bytes))
    }

    /// panel_versions: the panel's kept versions, newest first.
    pub(crate) fn panel_versions_call(&self, args: &PanelIdArgs) -> String {
        let id = &args.id;
        let versions = panel_versions::list(&self.project.root, id);
        if versions.is_empty() {
            return format!("PolyWright has kept no versions of the panel \"{id}\" yet.");
        }
        let now = self.panel_hash(id);
        let lines: Vec<String> = versions
            .iter()
            .map(|version| {
                let current = match now.as_deref() == Some(version.hash.as_str()) {
                    true => " (the panel now)",
                    false => "",
                };
                format!(
                    "- {} · {} · {} · {} · {}{current}",
                    version.seq,
                    crate::versions::when(version.at),
                    version.by.words(),
                    version.summary,
                    version.hash
                )
            })
            .collect();
        format!(
            "The versions of the panel \"{id}\", newest first (number · when · who · what · \
             version):\n{}",
            lines.join("\n")
        )
    }

    /// restore_panel: put a version back, by the Project Agent.
    pub(crate) fn restore_panel_call(&self, args: &RestorePanelArgs) -> Result<String, String> {
        if !self.store.exists() {
            return Err(NO_STATE.to_string());
        }
        let restored = self.restore_panel(&args.id, args.version, ChangedBy::Agent)?;
        let note = restored
            .note()
            .map(|note| format!(" It {note}."))
            .unwrap_or_default();
        Ok(format!(
            "Restored version {} of the panel \"{}\": it is at version {} now, and the \
             version before it is kept too.{note}",
            args.version, args.id, restored.hash
        ))
    }
}

/// The panel `id` in `state` as read_panel shows it, its assets' text
/// within `budget` bytes all told.
pub(crate) fn panel_text(id: &str, state: &PanelState, budget: usize) -> String {
    let mut text = panel_body(id, state, budget);
    text.push_str(&format!(
        "\nTo change what it shows, call set_panel with `panel` \"{id}\": write its arrangement, \
         or give a `request` for the panel builder."
    ));
    text
}

/// The panel `id` in `state`: its version, its file, and its assets' text
/// within `budget` bytes all told.
pub(crate) fn panel_body(id: &str, state: &PanelState, budget: usize) -> String {
    let hash = state.hash();
    let file = crate::stage_times::panel_file(state.storage, id);
    let folder = file.trim_end_matches(".yaml").to_string();
    let mut text = format!(
        "The panel \"{id}\", at version {hash}.\n\nIts file, {file}:\n```json\n{}```\n",
        state.panel
    );
    if !state.assets.is_empty() {
        text.push_str("\nIts assets:\n");
    }
    for (path, bytes) in &state.assets {
        let size = bytes.len();
        let shown = match std::str::from_utf8(bytes) {
            Err(_) => format!("- {path} ({size} bytes, not text)\n"),
            Ok(_) if text.len() + size > budget => format!(
                "- {path} ({size} bytes, left out: read it with read_file at {folder}/{path})\n"
            ),
            Ok(asset) => format!("- {path} ({size} bytes):\n```\n{asset}\n```\n"),
        };
        text.push_str(&shown);
    }
    text
}

#[cfg(test)]
mod tests;
