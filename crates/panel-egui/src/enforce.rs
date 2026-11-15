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
//! - a pending create is kept only with its `CreateItem`;
//! - a pack whose `emits` come from its params (a web page's bridge) may
//!   only change what its component is bound to: each item it writes is
//!   one the slice shows, and it creates only items of the bound kind;
//! - an agent request needs a pack that may invoke, and a run request a
//!   pack that may run, naming a `command` item; a stop needs a pack that
//!   may do either.
//!
//! The store re-checks every mutation against the edit policy; this is the
//! panel's half.

use std::collections::BTreeMap;

use panel_spec::slice::{ModelSlice, Mutation, SelectionValue, ViewState};
use panel_spec::spec::{Cardinality, SelectionDecl};
use panel_spec::{Binding, ErrorCode, PackRef, PackSpec, PanelError, Source, Where};

use crate::pack::{PackOutput, SelectionWrite, bound_items};

/// What a pack's component is bound to this frame: its slice, and its
/// binding (named bindings expanded) when it has one.
#[derive(Debug, Clone, Copy)]
pub struct Bound<'a> {
    /// The slice it resolved to.
    pub slice: &'a ModelSlice,
    /// Its binding.
    pub binding: Option<&'a Binding>,
}

impl Bound<'_> {
    /// Whether `mutation` only changes what this is bound to: the items
    /// it writes are ones the slice shows, and a creation is of the bound
    /// kind (a registration of a kind never is).
    pub fn covers(&self, mutation: &Mutation) -> bool {
        let items = bound_items(self.slice);
        let shown = |key: &str| items.iter().any(|item| item == key);
        match mutation {
            Mutation::CreateItem { kind, .. } => self.kinds().contains(&kind.as_str()),
            // A copy into a new item creates one too, of the kind it
            // names or else the copied item's.
            Mutation::CopyItem {
                from,
                onto: None,
                kind,
                ..
            } => {
                let own = from.split_once('/').map_or(from.as_str(), |(kind, _)| kind);
                self.kinds().contains(&kind.as_deref().unwrap_or(own))
            }
            Mutation::RegisterType { .. } => false,
            Mutation::MergeItems {
                survivor,
                duplicate,
            } => shown(survivor) && shown(duplicate),
            other => shown(other.subject()),
        }
    }

    /// The kinds it is bound to: its binding's, and its items'.
    fn kinds(&self) -> Vec<&str> {
        let mut kinds: Vec<&str> = match self.binding.map(|binding| &binding.source) {
            Some(Source::Items { kind, .. }) => vec![kind.as_str()],
            _ => Vec::new(),
        };
        let items: Vec<&panel_spec::slice::SliceItem> = match self.slice {
            ModelSlice::Item { item } | ModelSlice::Asset { item, .. } => vec![item],
            ModelSlice::Collection { items } => items.iter().collect(),
            _ => Vec::new(),
        };
        kinds.extend(items.into_iter().map(|item| item.kind.as_str()));
        kinds
    }
}

/// Whether `key` names a `command` item (`command/<id>`).
fn is_command(key: &str) -> bool {
    key.split_once('/')
        .is_some_and(|(kind, id)| kind == "command" && !id.is_empty())
}

/// Where an error of `pack` on `instance` happened.
fn at(panel: &str, instance: &str, pack: &str) -> Where {
    Where::new().panel(panel).component(instance).pack(pack)
}

/// `output` with everything `spec` does not allow removed, and an error
/// for each thing removed. `bound` is what the pack's component shows.
pub fn enforce(
    panel: &str,
    instance: &str,
    attached: &PackRef,
    spec: &PackSpec,
    decls: &BTreeMap<String, SelectionDecl>,
    bound: Bound<'_>,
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
            return false;
        }
        // What a page proposes stays on what its component shows.
        if spec.emits_from_params && !bound.covers(mutation) {
            errors.push(
                PanelError::new(
                    ErrorCode::MutationNotPermitted,
                    format!(
                        "{} may only change what it is bound to, so the {kind:?} of {} was dropped",
                        spec.id,
                        mutation.subject()
                    ),
                )
                .at(at(panel, instance, &spec.id))
                .actual(mutation.subject().to_owned()),
            );
            return false;
        }
        true
    });
    if output.invoke.is_some() && !spec.may_invoke {
        output.invoke = None;
        errors.push(
            PanelError::new(
                ErrorCode::MutationNotPermitted,
                format!(
                    "{} may not ask an agent to work, so it was dropped",
                    spec.id
                ),
            )
            .at(at(panel, instance, &spec.id)),
        );
    }
    let run_ok = |command: &str| spec.may_run && is_command(command);
    if let Some(run) = output.run.take_if(|run| !run_ok(&run.command)) {
        errors.push(
            PanelError::new(
                ErrorCode::MutationNotPermitted,
                format!(
                    "{} may not run {:?}: only a pack that runs commands may, and only a command item",
                    spec.id, run.command
                ),
            )
            .at(at(panel, instance, &spec.id)),
        );
    }
    if let Some(stop) = output.stop.take_if(|_| !spec.may_run && !spec.may_invoke) {
        errors.push(
            PanelError::new(
                ErrorCode::MutationNotPermitted,
                format!(
                    "{} may not stop {:?}: only a pack that runs commands or asks agents may",
                    spec.id, stop.target
                ),
            )
            .at(at(panel, instance, &spec.id)),
        );
    }
    let writes = std::mem::take(&mut output.selection_writes);
    for write in writes {
        match check_write(panel, instance, spec, decls, write) {
            Ok(write) => output.selection_writes.push(write),
            Err(error) => errors.push(*error),
        }
    }
    // A copy with nothing to copy onto makes an item too.
    let creates = output.mutations.iter().any(|mutation| {
        matches!(
            mutation,
            panel_spec::slice::Mutation::CreateItem { .. }
                | panel_spec::slice::Mutation::CopyItem { onto: None, .. }
        )
    });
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
