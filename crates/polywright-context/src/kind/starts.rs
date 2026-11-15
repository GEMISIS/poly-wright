//! Whether what a form's buttons add to a kind fits the kind's own rules:
//! a row added to one of its lists, a new item of it, and each default a
//! form shows as the value.
//!
//! Why: 2026-11-14, magic-demo: "Add tile" added a row the tile sheet's
//! own name pattern refuses, and nothing had checked that a row could be
//! added at all. The buttons start what they add by one fixed rule
//! ([`panel_spec::schema::start`]); this asks the same rule of a kind
//! when it is written, so a kind whose rules leave a row no starting
//! value is refused with the fix (a `default` that fits) rather than
//! found by a user's first press.

use panel_spec::schema::plain;
use panel_spec::schema::start::{self, Names};

use super::{KindCatalog, KindDef, KindProblem};

impl KindCatalog {
    /// What is wrong with what starts in each kind, now that every kind
    /// is resolved (a part's spec fields are among its fields): a list no
    /// row can be added to, and a default that breaks its own field's
    /// rules. Each keeps its kind: its items still read and edit.
    pub(super) fn check_starts(&self) -> Vec<KindProblem> {
        self.kinds
            .values()
            .flat_map(|def| {
                starts(def).into_iter().map(|message| KindProblem {
                    kind: def.id.to_string(),
                    message,
                    kept: true,
                })
            })
            .collect()
    }

    /// Why a "New" button can make no item of `kind`, if it can't: what
    /// its view schema leaves with no starting value, as the button
    /// starts it ([`start::start`], always named). `None` when one can be
    /// made, or the catalog has no such kind.
    pub fn create_problem(&self, kind: &str) -> Option<String> {
        let schema = self.view_schema(kind)?;
        let names = Names {
            noun: kind,
            always: true,
            taken: &|_, _| false,
        };
        let error = start::start(&schema, &names).err()?;
        let field = error.pointer.trim_start_matches('/');
        Some(format!("its field {field:?} {}", error.message))
    }

    /// Each list of `kind` no row can be added to, with why, as its
    /// form's Add button would find it. None when rows start for every
    /// one, or the catalog has no such kind.
    pub fn row_problems(&self, kind: &str) -> Vec<(String, String)> {
        self.view_schema(kind)
            .iter()
            .flat_map(start::row_problems)
            .map(|found| (found.list.clone(), row_message(&found)))
            .collect()
    }
}

/// What is wrong with what starts in `def`, each in a line that follows
/// "the kind …:".
fn starts(def: &KindDef) -> Vec<String> {
    let Some(schema) = &def.fields else {
        return Vec::new();
    };
    let rows = start::row_problems(schema).into_iter().map(|found| {
        format!(
            "no row can be added to its list {:?}: {}",
            found.list,
            row_message(&found)
        )
    });
    let defaults = start::default_problems(schema).into_iter().map(|error| {
        let field = error.pointer.trim_start_matches('/');
        format!("its field {field:?} {}", error.message)
    });
    // A pattern nobody is told how to fit: the person typing would be
    // shown nothing they can act on.
    let hints = plain::hint_problems(schema)
        .into_iter()
        .map(|error| format!("its field at {:?} {}", error.pointer, error.message));
    rows.chain(defaults).chain(hints).collect()
}

/// What in a row has no starting value: "a row's "name" has no …".
fn row_message(found: &start::RowProblem) -> String {
    let column = found.error.pointer.trim_start_matches('/');
    format!("a row's {column:?} {}", found.error.message)
}

#[cfg(test)]
mod tests;
