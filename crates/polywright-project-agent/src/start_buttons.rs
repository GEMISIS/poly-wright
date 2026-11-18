//! A button that adds something its kind's own rules refuse.
//!
//! A "New" button (`ctl.create`) and a form's "Add" row button
//! (`view.field_grid` with `ctl.field_edit`, drawn for each list of rows
//! it shows) start what they add by one fixed rule
//! ([`panel_spec::schema::start`]). When a kind's rules leave that with
//! no starting value, the button can add nothing. 2026-11-14, magic-demo:
//! "Add tile" added a row the tile sheet's name pattern refuses, and the
//! first press showed an error. The panel check asks the same rule
//! ([`errors`]), without pressing anything: such a button is an error of
//! the panel, with the fix, so it is never written to be found by a user.

use panel_spec::spec::{ComponentInstance, PanelSpec};
use panel_spec::{ErrorCode, PanelError, Where};
use polywright_context::Store;
use polywright_context::kind::KindCatalog;

/// The form whose lists of rows each get an Add button.
const FORM: &str = "view.field_grid";
/// The pack that makes a form editable.
const EDITS: &str = "ctl.field_edit";
/// The pack that is a "New" button.
const CREATE: &str = "ctl.create";

/// An error for each button of `spec` that can add nothing its kind
/// takes, by the kinds `store` holds. None when they can't be read: the
/// spec's own check says what is wrong then.
pub(crate) fn errors(spec: &PanelSpec, store: &Store) -> Vec<PanelError> {
    store
        .catalog()
        .iter()
        .flat_map(|catalog| stuck(spec, catalog))
        .collect()
}

/// [`errors`] by the kinds of `catalog`.
fn stuck(spec: &PanelSpec, catalog: &KindCatalog) -> Vec<PanelError> {
    let mut found = Vec::new();
    for instance in spec.header.iter().chain(&spec.components) {
        let at = |pack: &str| {
            Where::new()
                .panel(&spec.panel_id)
                .component(instance.slot.as_deref().unwrap_or("header"))
                .pack(pack)
        };
        let created = instance
            .controllers
            .iter()
            .filter(|pack| pack.id == CREATE)
            .filter_map(|pack| pack.param_str("kind"));
        for kind in created {
            if let Some(why) = catalog.create_problem(kind) {
                found.push(
                    PanelError::new(
                        ErrorCode::PackNotApplicable,
                        format!("this button can make no {kind}: {why}"),
                    )
                    .expected(format!(
                        "a kind a new item starts for: the {kind} kind's field needs a \
                         \"default\" that fits its rules, or the panel no New button for it"
                    ))
                    .at(at(CREATE)),
                );
            }
        }
        for (kind, list, why) in stuck_lists(spec, instance, catalog) {
            found.push(
                PanelError::new(
                    ErrorCode::PackNotApplicable,
                    format!("this form's Add button can add no row to {kind}'s {list:?}: {why}"),
                )
                .expected(format!(
                    "a list a row starts for: the {kind} kind needs a \"default\" there \
                     that fits its rules, or the form's `fields` leave {list:?} out"
                ))
                .at(at(EDITS)),
            );
        }
    }
    found
}

/// The lists `instance` shows with an Add button no row starts for: of
/// an editable form, for each kind a selection it is bound to holds, the
/// lists among its `fields` (every one when it names none); as the kind,
/// the list and why.
fn stuck_lists(
    spec: &PanelSpec,
    instance: &ComponentInstance,
    catalog: &KindCatalog,
) -> Vec<(String, String, String)> {
    let editable = instance.component.as_deref() == Some(FORM)
        && instance.controllers.iter().any(|pack| pack.id == EDITS);
    if !editable {
        return Vec::new();
    }
    let shown: Option<Vec<&str>> = instance
        .props
        .get("fields")
        .and_then(|fields| fields.as_array())
        .map(|fields| fields.iter().filter_map(|field| field.as_str()).collect());
    let kinds = instance
        .bind
        .iter()
        .flat_map(|bind| bind.selections())
        .filter_map(|selection| spec.selections.get(selection)?.kind.clone());
    kinds
        .flat_map(|kind| {
            catalog
                .row_problems(&kind)
                .into_iter()
                .filter(|(list, _)| {
                    shown
                        .as_ref()
                        .is_none_or(|shown| shown.contains(&list.as_str()))
                })
                .map(move |(list, why)| (kind.clone(), list, why))
                .collect::<Vec<_>>()
        })
        .collect()
}

#[cfg(test)]
mod tests;
