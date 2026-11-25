//! Reading and checking the workspace's panels ([`list`]), and what views
//! need of the model besides slices ([`snapshot`]).
//!
//! A panel's spec is parsed from its YAML file's text (so a parse error
//! says where it is), then validated against the built-in catalog and
//! presets and the project's model. A panel that does not parse, or whose
//! file could not be read, is listed with its error and no spec; one with
//! validation problems is listed with its spec and its problems, so the UI
//! shows what it can and says what is wrong.
//!
//! A panel compiled from an arrangement the project keeps, by an older
//! compiler than this build's, is listed as one that can be updated
//! ([`can_update`]). That is all listing does about it: reading a project
//! never compiles a panel again or writes into it.

use std::path::Path;
use std::sync::{Arc, OnceLock};

use panel_spec::{Catalog, ErrorCode, ModelInfo, PanelError, ValidateOptions, Where, parse_panel};
use polywright_context::Store;
use polywright_core::panel::panel_path;
use polywright_core::worker::{HostedPanel, KindView, ModelSnapshot, Picks};
use polywright_core::workspace::{ViewSpec, WorkspaceManifest};

use super::session::Sessions;

/// The catalog panels are checked against.
pub(crate) fn catalog() -> &'static Catalog {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    CATALOG.get_or_init(Catalog::builtin)
}

/// Every panel of `workspace`, in the project at `root`, checked against
/// `store`'s model and the kinds `items` holds, with its view state from
/// `sessions`.
pub(crate) fn list(
    root: &Path,
    workspace: &WorkspaceManifest,
    store: &dyn ModelInfo,
    items: &Store,
    sessions: &Sessions,
) -> Vec<HostedPanel> {
    workspace
        .views
        .iter()
        .map(|view| {
            let (spec, errors) = check(root, view, store, items);
            HostedPanel {
                id: view.id.clone(),
                title: view.title.clone(),
                can_update: can_update(root, &view.id, spec.as_deref()),
                spec,
                errors,
                saved: sessions.load(&view.id),
            }
        })
        .collect()
}

/// Whether the panel `id` of the project at `root`, whose spec is `spec`,
/// can be updated: the project keeps the arrangement it was compiled from,
/// and an older compiler than this build's made it
/// ([`panel_spec::arrange::outdated`]). A panel written by hand keeps no
/// arrangement, and is never one.
pub(crate) fn can_update(root: &Path, id: &str, spec: Option<&panel_spec::PanelSpec>) -> bool {
    let kept = crate::arrangements::arrangement_path(root, id).is_file();
    kept && spec.is_some_and(panel_spec::arrange::outdated)
}

/// `view`'s spec and what is wrong with it.
fn check(
    root: &Path,
    view: &ViewSpec,
    store: &dyn ModelInfo,
    items: &Store,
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
    let mut errors = panel_spec::validate_with(&spec, catalog(), store, &options);
    // A button that can add nothing its kind takes (a kind changed since,
    // or a panel from before the check) is said with the panel's
    // problems, where it can be asked to be fixed, before it is pressed.
    errors.extend(crate::start_buttons::errors(&spec, items));
    (Some(Arc::new(spec)), errors)
}

/// What views need of `store`'s model besides slices: each kind's schema
/// and edit policy, and each kind's items a link's picker may offer
/// ([`Picks`]). Public as [`crate::model_snapshot`], so a panel drawn
/// outside the service (an audit's render) is given what the service
/// gives one.
pub fn snapshot(store: &Store) -> ModelSnapshot {
    let mut snapshot = ModelSnapshot::default();
    // A catalog that can't be read describes the core kinds only.
    let catalog = store.catalog().unwrap_or_default();
    for def in catalog.kinds() {
        let view = KindView {
            schema: catalog.view_schema(def.id.as_str()),
            policy: def.policy,
            extends: def.extends.as_ref().map(ToString::to_string),
        };
        snapshot.kinds.insert(def.id.to_string(), view);
    }
    let records = store.backend().load_all_items().unwrap_or_default();
    snapshot.pickable = Picks::new(catalog, &records);
    snapshot
}

#[cfg(test)]
mod tests;
