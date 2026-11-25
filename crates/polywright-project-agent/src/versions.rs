//! Panel versions, as the service keeps them: every replace of a panel, by
//! the Project Agent, a task landing or the user, keeps the panel's state
//! before it (when no version holds it yet) and after it
//! ([`polywright_core::panel_versions`]). The version a panel is at names
//! what the Project Agent read, so a replace built on an older one is
//! refused; and any version can be put back, which itself keeps one.
//!
//! A writer holds [`Service::panel_change`] from the state before to the
//! state after, so two writers never take each other's change for their
//! own. Everything here runs on the service's threads, never the UI's.

use std::collections::BTreeSet;
use std::sync::{MutexGuard, PoisonError};

use panel_spec::Catalog;
use polywright_core::clock::{self, Timestamp};
use polywright_core::panel::{self, PanelStorage};
use polywright_core::panel_versions::{self, ChangedBy, PanelState, PanelVersion};
use polywright_core::worker::{Event, NoticeLevel, Subject};
use polywright_core::workspace::ViewSpec;
use polywright_landing::merge;

use crate::service::Service;

/// What a restore of version `seq`, kept `at`, says it did.
pub(crate) fn restored(version: &PanelVersion) -> String {
    format!(
        "Restored version {}, from {}",
        version.seq,
        when(version.at)
    )
}

/// When a version was kept, as its list and its restore say it: `18 Aug
/// 19:32 UTC`.
pub(crate) fn when(at: Timestamp) -> String {
    let at = at.utc();
    format!(
        "{} {} {} UTC",
        at.day(),
        clock::month_abbrev(at),
        clock::hour_minute(at)
    )
}

/// A panel put back: its new version's hash, and the controller packs the
/// catalog no longer has that were left out of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Restored {
    /// The version the panel is at now.
    pub hash: String,
    /// The retired packs its saved version named, each once.
    pub dropped: Vec<String>,
}

impl Restored {
    /// What was left out, in a line; `None` when nothing was.
    pub(crate) fn note(&self) -> Option<String> {
        let packs = self.dropped.join(", ");
        (!packs.is_empty())
            .then(|| format!("left out the controller packs the catalog no longer has: {packs}"))
    }
}

/// Take the packs `catalog` does not have out of every component of the
/// panel `doc`, answering them (each once, in order). A pack is attached
/// as its id or as an object naming it under `pack`; anything else is left
/// for the panel's own check to report.
fn drop_retired_packs(doc: &mut serde_json::Value, catalog: &Catalog) -> Vec<String> {
    let mut dropped = BTreeSet::new();
    let components = doc
        .get_mut("components")
        .and_then(|list| list.as_array_mut());
    for component in components.into_iter().flatten() {
        let attached = component
            .get_mut("controllers")
            .and_then(|list| list.as_array_mut());
        if let Some(attached) = attached {
            attached.retain(|attached| {
                let id = attached
                    .as_str()
                    .or_else(|| attached.get("pack").and_then(|id| id.as_str()));
                let retired = id.filter(|id| catalog.pack(id).is_none());
                if let Some(id) = retired {
                    dropped.insert(id.to_owned());
                }
                retired.is_none()
            });
        }
    }
    dropped.into_iter().collect()
}

impl Service {
    /// Held from a panel's state before a change to its state after.
    pub(crate) fn panel_change(&self) -> MutexGuard<'_, ()> {
        self.versioning
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// The panel `id`'s state now: its file as it is on disk, else as the
    /// workspace holds it, and its versioned assets. `None` when there is
    /// no such panel, or its file is broken.
    pub(crate) fn panel_state(&self, id: &str) -> Option<PanelState> {
        let root = &self.project.root;
        let on_disk = [PanelStorage::Committed, PanelStorage::Local]
            .into_iter()
            .find_map(|storage| panel_versions::read_state(root, storage, id))
            .filter(|state| panel::from_text(&state.panel).is_ok());
        on_disk.or_else(|| {
            let workspace = self.store.load_workspace().ok()?;
            let view = workspace
                .views
                .into_iter()
                .find(|view| view.id == id && view.error.is_none())?;
            Some(PanelState {
                storage: view.storage,
                panel: panel::to_text(&view.panel_file()),
                assets: panel_versions::read_assets(root, view.storage, id),
            })
        })
    }

    /// The version the panel `id` is at: its state's hash.
    pub(crate) fn panel_hash(&self, id: &str) -> Option<String> {
        self.panel_state(id).map(|state| state.hash())
    }

    /// Before the panels `ids` change: keep each one's state as a version
    /// when none holds it yet (an edit by hand, a `git pull`).
    pub(crate) fn before_panel_change(&self, ids: &[String]) {
        self.keep_versions(ids, &ChangedBy::Earlier, "");
    }

    /// After the panels `ids` changed, by `by`: keep each one's new state,
    /// saying `summary` (or, when it is empty, how many files changed).
    pub(crate) fn after_panel_change(&self, ids: &[String], by: ChangedBy, summary: &str) {
        self.keep_versions(ids, &by, summary);
    }

    /// Keep each of the panels `ids`' state as a version, unless it is the
    /// newest already. A version that cannot be written is logged, never
    /// in the way of the change.
    fn keep_versions(&self, ids: &[String], by: &ChangedBy, summary: &str) {
        if !self.store.exists() {
            return;
        }
        let root = &self.project.root;
        for id in ids {
            let Some(state) = self.panel_state(id) else {
                continue;
            };
            if let Err(error) = panel_versions::record_state(root, id, &state, by.clone(), summary)
            {
                tracing::warn!(%error, panel = %id, "a panel's version could not be kept");
            }
        }
    }

    /// LoadPanelVersions: the panel `id`'s versions, on their own task.
    pub(crate) fn load_panel_versions(self: &std::sync::Arc<Self>, id: String) {
        self.spawn(Box::new(move |service| service.emit_versions(&id)));
    }

    /// Show the panel `id`'s versions.
    pub(crate) fn emit_versions(&self, id: &str) {
        self.emit(Event::PanelVersions {
            panel: id.to_string(),
            versions: panel_versions::list(&self.project.root, id),
        });
    }

    /// LoadPanelVersion: what restoring the panel `id`'s version `seq`
    /// would change, on its own task.
    pub(crate) fn load_panel_version(self: &std::sync::Arc<Self>, id: String, seq: u64) {
        self.spawn(Box::new(move |service| {
            let diff = service.version_diff(&id, seq);
            service.emit(Event::PanelVersionPreview {
                panel: id,
                seq,
                diff,
            });
        }));
    }

    /// What putting the panel `id`'s version `seq` back would change, as a
    /// unified diff from the panel now; `None` when there is no such
    /// version.
    pub(crate) fn version_diff(&self, id: &str, seq: u64) -> Option<String> {
        let kept = panel_versions::load(&self.project.root, id, seq)?;
        let now = self.panel_state(id);
        let file = crate::stage_times::panel_file(kept.storage, id);
        let folder = file.trim_end_matches(".yaml").to_string();
        let mut diff = String::new();
        let before = now.as_ref().map(|now| now.panel.as_bytes());
        if before != Some(kept.panel.as_bytes()) {
            diff.push_str(&merge::unified(&file, before, Some(kept.panel.as_bytes())));
        }
        let none = std::collections::BTreeMap::new();
        let assets = now.as_ref().map_or(&none, |now| &now.assets);
        let paths: BTreeSet<&String> = assets.keys().chain(kept.assets.keys()).collect();
        for path in paths {
            let (before, after) = (assets.get(path), kept.assets.get(path));
            if before != after {
                let path = format!("{folder}/{path}");
                diff.push_str(&merge::unified(
                    &path,
                    before.map(Vec::as_slice),
                    after.map(Vec::as_slice),
                ));
            }
        }
        Some(diff)
    }

    /// RestorePanelVersion: put the panel `id`'s version `seq` back, by
    /// the user, refusing with [`Subject::View`] when it cannot be.
    pub(crate) fn restore_command(&self, id: &str, seq: u64) {
        if let Err(message) = self.restore_panel(id, seq, ChangedBy::You) {
            let subject = Subject::View(id.to_string());
            self.refuse_with(NoticeLevel::Warning, subject, message);
        }
    }

    /// Say on the panel `id` what a restore left out of it, if it did.
    fn note_dropped(&self, id: &str, restored: &Restored) {
        if let Some(note) = restored.note() {
            self.emit(Event::Notice {
                level: NoticeLevel::Warning,
                text: format!("The panel \"{id}\" was restored, {note}."),
            });
        }
    }

    /// Put the panel `id`'s version `seq` back, by `by`: its file, as the
    /// workspace holds it, and its assets. The panel as it was is kept as
    /// a version first, and the restored one after, so this can be undone.
    /// A pack its version names that the catalog no longer has (a retired
    /// one) is left out, never a reason to refuse: [`Restored`] says which,
    /// and so does a notice and the version kept. Answers the new version,
    /// or why it could not be done.
    pub(crate) fn restore_panel(
        &self,
        id: &str,
        seq: u64,
        by: ChangedBy,
    ) -> Result<Restored, String> {
        let root = &self.project.root;
        let known = panel_versions::list(root, id);
        let version = known
            .iter()
            .find(|version| version.seq == seq)
            .ok_or_else(|| no_version(id, seq))?;
        let state = panel_versions::load(root, id, seq).ok_or_else(|| no_version(id, seq))?;
        let mut file = panel::from_text(&state.panel)
            .ok()
            .filter(|file| file.id == id)
            .ok_or_else(|| format!("Version {seq} of the panel \"{id}\" is not a panel file."))?;
        let mut workspace = self
            .store
            .load_workspace()
            .map_err(|error| format!("Could not read the workspace: {error}"))?;
        let dropped = drop_retired_packs(&mut file.doc, &Catalog::builtin());
        let ids = [id.to_string()];
        let changed = self.panel_change();
        self.before_panel_change(&ids);
        let accepted = workspace
            .views
            .iter()
            .find(|view| view.id == id)
            .is_none_or(|view| view.accepted);
        let view = ViewSpec::from_panel(file, state.storage, accepted);
        match workspace.views.iter().position(|view| view.id == id) {
            Some(at) => workspace.views[at] = view,
            None => workspace.views.push(view),
        }
        panel_versions::write_assets(root, state.storage, id, &state.assets)
            .map_err(|error| format!("Could not put the panel's assets back: {error}"))?;
        self.store
            .save_workspace(&workspace)
            .map_err(|error| format!("Could not save the panel: {error}"))?;
        let mut result = Restored {
            hash: String::new(),
            dropped,
        };
        let summary = match result.note() {
            Some(note) => format!("{}, {note}", restored(version)),
            None => restored(version),
        };
        self.after_panel_change(&ids, by, &summary);
        drop(changed);
        self.emit(Event::Workspace(workspace));
        self.emit_versions(id);
        result.hash = self.panel_hash(id).unwrap_or_default();
        self.note_dropped(id, &result);
        Ok(result)
    }
}

/// Where panel files live, committed and local.
const PANEL_DIRS: [&str; 2] = [".polywright/panels/", ".polywright/local/panels/"];

/// The panels a task's changes touch, by id: the panel files and the files
/// in the panels' folders among `paths`.
pub(crate) fn touched_panels<'a>(paths: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let ids: BTreeSet<String> = paths
        .into_iter()
        .filter_map(|path| PANEL_DIRS.iter().find_map(|dir| path.strip_prefix(dir)))
        .map(|rest| match rest.split_once('/') {
            Some((id, _)) => id.to_string(),
            None => rest.trim_end_matches(".yaml").to_string(),
        })
        .filter(|id| panel::valid_panel_id(id))
        .collect();
    ids.into_iter().collect()
}

/// Why a version that is not kept cannot be put back.
fn no_version(id: &str, seq: u64) -> String {
    format!("The panel \"{id}\" has no version {seq}: panel_versions lists the ones kept.")
}

#[cfg(test)]
mod tests;
