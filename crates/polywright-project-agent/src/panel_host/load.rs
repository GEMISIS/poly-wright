//! Reading and checking the workspace's panels ([`list`]), and what views
//! need of the model besides slices ([`snapshot`]).
//!
//! A panel's spec is parsed from its YAML file's text (so a parse error
//! says where it is), then validated against the built-in catalog and
//! presets and the project's model. A panel that does not parse, or whose
//! file could not be read, is listed with its error and no spec; one with
//! validation problems is listed with its spec and its problems, so the UI
//! shows what it can and says what is wrong.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, OnceLock};

use panel_spec::{Catalog, ErrorCode, ModelInfo, PanelError, ValidateOptions, Where, parse_panel};
use polywright_context::Store;
use polywright_core::panel::panel_path;
use polywright_core::worker::{HostedPanel, KindView, ModelSnapshot};
use polywright_core::workspace::{ViewSpec, WorkspaceManifest};

use super::session::Sessions;

/// The most items of one kind a ref field offers.
pub(crate) const MAX_PICKABLE: usize = 500;

/// The catalog panels are checked against.
pub(crate) fn catalog() -> &'static Catalog {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    CATALOG.get_or_init(Catalog::builtin)
}

/// Every panel of `workspace`, in the project at `root`, checked against
/// `store`'s model, with its view state from `sessions`.
pub(crate) fn list(
    root: &Path,
    workspace: &WorkspaceManifest,
    store: &dyn ModelInfo,
    sessions: &Sessions,
) -> Vec<HostedPanel> {
    workspace
        .views
        .iter()
        .map(|view| {
            let (spec, errors) = check(root, view, store);
            HostedPanel {
                id: view.id.clone(),
                title: view.title.clone(),
                spec,
                errors,
                saved: sessions.load(&view.id),
            }
        })
        .collect()
}

/// `view`'s spec and what is wrong with it.
fn check(
    root: &Path,
    view: &ViewSpec,
    store: &dyn ModelInfo,
) -> (Option<Arc<panel_spec::PanelSpec>>, Vec<PanelError>) {
    let at = || Where::new().panel(&view.id);
    if let Some(error) = &view.error {
        return (
            None,
            vec![PanelError::new(ErrorCode::ParseError, error).at(at())],
        );
    }
    // The file's own text, so a parse error says where it is; a workspace
    // kept elsewhere (in memory) has only the document, which reads as JSON.
    let path = panel_path(root, view.storage, &view.id);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|_| view.doc.to_string());
    let spec = match parse_panel(&text) {
        Ok(spec) => spec,
        Err(error) => {
            let mut located = (*error.at).clone();
            located.panel = Some(view.id.clone());
            return (None, vec![error.at(located)]);
        }
    };
    let options = ValidateOptions::default();
    let errors = panel_spec::validate_with(&spec, catalog(), store, &options);
    (Some(Arc::new(spec)), errors)
}

/// What views need of `store`'s model besides slices: each kind's schema
/// and edit policy, and each kind's items as `(key, label)`. Public as
/// [`crate::model_snapshot`], so a panel drawn outside the service (an
/// audit's render) is given what the service gives one.
pub fn snapshot(store: &Store) -> ModelSnapshot {
    let mut snapshot = ModelSnapshot::default();
    // A catalog that can't be read describes the core kinds only.
    for def in store.catalog().unwrap_or_default().kinds() {
        let view = KindView {
            schema: def.view_schema(),
            policy: def.policy,
            extends: def.extends.as_ref().map(ToString::to_string),
        };
        snapshot.kinds.insert(def.id.to_string(), view);
    }
    let mut pickable: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    for record in store.backend().load_all_items().unwrap_or_default() {
        let label = ["title", "name", "label"]
            .iter()
            .find_map(|field| record.fields.get(*field).and_then(|v| v.as_str()))
            .map_or_else(|| record.id.0.clone(), str::to_owned);
        let items = pickable.entry(record.kind.to_string()).or_default();
        items.push((record.key().to_string(), label));
    }
    for items in pickable.values_mut() {
        items.truncate(MAX_PICKABLE);
    }
    snapshot.pickable = pickable;
    snapshot
}

#[cfg(test)]
mod tests;
