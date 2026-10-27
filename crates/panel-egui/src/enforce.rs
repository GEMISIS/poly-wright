//! The shell's enforcement of a pack's catalog entry: whatever a pack
//! returns is checked against what its entry allows before it leaves the
//! panel, and the rest is dropped and reported.
//!
//! - a mutation whose kind is not in the pack's `emits` (or, for a pack
//!   whose `emits` come from its params, in those) is dropped
//!   (`MutationNotPermitted`);
//! - a selection write needs a pack that writes selections, a declared
//!   selection (`UnknownSelection`), and a value of the selection's shape
//!   (a region only for a region selection, by a pack that selects
//!   regions, which may also clear one with an empty write); a `one`
//!   selection takes one item;
//! - a pending create is kept only with its `CreateItem`.
//!
//! The store re-checks every mutation against the edit policy; this is the
//! panel's half.

use std::collections::BTreeMap;

use panel_spec::slice::{SelectionValue, ViewState};
use panel_spec::spec::{Cardinality, SelectionDecl};
use panel_spec::{ErrorCode, PackRef, PackSpec, PanelError, Where};

use crate::pack::{PackOutput, SelectionWrite};

/// Where an error of `pack` on `instance` happened.
fn at(panel: &str, instance: &str, pack: &str) -> Where {
    Where::new().panel(panel).component(instance).pack(pack)
}

/// `output` with everything `spec` does not allow removed, and an error
/// for each thing removed.
pub fn enforce(
    panel: &str,
    instance: &str,
    attached: &PackRef,
    spec: &PackSpec,
    decls: &BTreeMap<String, SelectionDecl>,
    mut output: PackOutput,
) -> (PackOutput, Vec<PanelError>) {
    let mut errors = Vec::new();
    let allowed = spec.effective_emits(attached);
    let named: Vec<String> = allowed.iter().map(|kind| format!("{kind:?}")).collect();
    output.mutations.retain(|mutation| {
        let kind = mutation.kind();
        let ok = allowed.contains(&kind);
        if !ok {
            errors.push(
                PanelError::new(
                    ErrorCode::MutationNotPermitted,
                    format!("{} may not emit {kind:?}, so it was dropped", spec.id),
                )
                .at(at(panel, instance, &spec.id))
                .expected(if named.is_empty() {
                    "no mutations".to_owned()
                } else {
                    named.join(", ")
                })
                .actual(format!("{kind:?}")),
            );
        }
        ok
    });
    let writes = std::mem::take(&mut output.selection_writes);
    for write in writes {
        match check_write(panel, instance, spec, decls, write) {
            Ok(write) => output.selection_writes.push(write),
            Err(error) => errors.push(*error),
        }
    }
    let creates = output
        .mutations
        .iter()
        .any(|mutation| matches!(mutation, panel_spec::slice::Mutation::CreateItem { .. }));
    if !creates {
        output.pending_create = None;
    }
    (output, errors)
}

/// One selection write, if `spec` and the declaration allow it.
fn check_write(
    panel: &str,
    instance: &str,
    spec: &PackSpec,
    decls: &BTreeMap<String, SelectionDecl>,
    mut write: SelectionWrite,
) -> Result<SelectionWrite, Box<PanelError>> {
    let here = at(panel, instance, &spec.id);
    let refuse = |code: ErrorCode, message: String| {
        Err(Box::new(PanelError::new(code, message).at(here.clone())))
    };
    if !spec.writes_selection {
        return refuse(
            ErrorCode::MutationNotPermitted,
            format!(
                "{} does not write selections, so the write to {} was dropped",
                spec.id, write.name
            ),
        );
    }
    let Some(decl) = decls.get(&write.name) else {
        let names: Vec<&str> = decls.keys().map(String::as_str).collect();
        return Err(Box::new(
            PanelError::new(
                ErrorCode::UnknownSelection,
                format!(
                    "there is no selection {:?}, so the write was dropped",
                    write.name
                ),
            )
            .at(here)
            .suggest(panel_spec::suggest::near(&write.name, &names)),
        ));
    };
    match (&mut write.value, decl.is_region()) {
        // Clearing a region selection: no items at all.
        (SelectionValue::Items { items }, true) if items.is_empty() && spec.selects_region => {
            Ok(write)
        }
        (SelectionValue::Region(_), false) | (SelectionValue::Items { .. }, true) => refuse(
            ErrorCode::ShapeMismatch,
            format!(
                "the selection {} does not take that kind of value",
                write.name
            ),
        ),
        (SelectionValue::Region(_), true) if !spec.selects_region => refuse(
            ErrorCode::MutationNotPermitted,
            format!("{} may not select regions", spec.id),
        ),
        (SelectionValue::Items { items }, false) => {
            if decl.cardinality == Cardinality::One {
                items.truncate(1);
            }
            Ok(write)
        }
        _ => Ok(write),
    }
}

/// Apply an accepted selection write to `state`; whether it changed it.
pub fn apply_write(state: &mut ViewState, write: SelectionWrite) -> bool {
    let empty = matches!(&write.value, SelectionValue::Items { items } if items.is_empty());
    let before = state.selections.get(&write.name).cloned();
    if empty {
        state.selections.remove(&write.name);
    } else {
        state.selections.insert(write.name.clone(), write.value);
    }
    state.selections.get(&write.name) != before.as_ref()
}

#[cfg(test)]
mod tests;
