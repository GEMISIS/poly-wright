//! Constant bindings checked whenever the code may have changed: on
//! project open and every poll ([`Store::check_files`]), on panel focus
//! and before a commit ([`Store::check_item_files`]), and when the watcher
//! sees a bound file change ([`Store::files_seen`]); a field set checks
//! its own before it writes (see `store::ops::values`).
//!
//! A constant still defined once where it is bound is fine (a value that
//! differs from the item's is drift, for the gap review). One that left
//! its file for exactly one other, defining it once, is bound there,
//! as one logged, undoable change by the watcher. Any other is broken
//! ([`BrokenBinding`]): kept here until it is fixed, shown on its field
//! (which can't be edited, [`crate::query::slice_item`]), with the files
//! it could be bound to; the user picks one ([`Store::rebind`]), hands it
//! to an agent, or unbinds it. A guessed place is never written.

use std::collections::BTreeMap;

use panel_spec::error::ErrorCode;
use panel_spec::path::ProjectPath;
use panel_spec::slice::{Actor, Origin};
use serde::{Deserialize, Serialize};

use crate::bound::{self, Standing};
use crate::item::{ItemKey, ItemRecord};
use crate::store::{Applied, Refusal, Store};

/// A constant binding that can't be found once.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct BrokenBinding {
    /// The item, `kind/id`.
    pub item: String,
    /// The field bound.
    pub field: String,
    /// The constant.
    pub name: String,
    /// The file it is bound to.
    pub path: String,
    /// Why it is broken, said after `<field>'s constant <name>`.
    pub why: String,
    /// The files that define the constant once, to bind it to instead.
    pub candidates: Vec<String>,
}

impl BrokenBinding {
    /// What is wrong, in a sentence: `speed's constant MOVE_SPEED is no
    /// longer in scripts/player.gd`.
    pub fn reason(&self) -> String {
        format!("{}'s constant {} {}", self.field, self.name, self.why)
    }
}

/// The broken bindings, by item and field.
pub(crate) type Broken = BTreeMap<(String, String), BrokenBinding>;

/// What a check of the bindings found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Checked {
    /// The items whose bindings followed a moved constant.
    pub rebound: Vec<String>,
    /// Whether the broken bindings changed.
    pub changed: bool,
}

impl Store {
    /// Check the constant bindings of `items` (each one's, as it is
    /// now): a moved constant is bound where it went, a broken one kept
    /// until it is fixed.
    pub(crate) fn check_bindings(&self, items: &[ItemRecord]) -> Checked {
        let mut checked = Checked::default();
        let Some(root) = self.root() else {
            return checked;
        };
        let mut found: Broken = BTreeMap::new();
        for record in items.iter().filter(|item| item.tombstone.is_none()) {
            let key = record.key().to_string();
            let mut moved = record.clone();
            for binding in &mut moved.constants {
                match bound::standing(&root, binding) {
                    Standing::Found => {}
                    Standing::Moved(path) => binding.path = path,
                    Standing::Broken { why, candidates } => {
                        let broken = BrokenBinding {
                            item: key.clone(),
                            field: binding.field.clone(),
                            name: binding.name.clone(),
                            path: binding.path.to_string(),
                            why,
                            candidates: candidates.iter().map(ToString::to_string).collect(),
                        };
                        found.insert((key.clone(), binding.field.clone()), broken);
                    }
                }
            }
            if moved.constants != record.constants {
                let base = Some(record.version);
                let applied = self.apply_record(moved, Actor::External, Origin::Watcher, base);
                match applied {
                    Ok(_) => checked.rebound.push(key),
                    Err(refusal) => tracing::debug!(key, %refusal, "a binding could not follow"),
                }
            }
        }
        let keys: Vec<String> = items.iter().map(|item| item.key().to_string()).collect();
        let mut watch = self.watch();
        let before = watch.broken.clone();
        watch.broken.retain(|(item, _), _| !keys.contains(item));
        watch.broken.extend(found);
        checked.changed = watch.broken != before;
        checked
    }

    /// Every constant binding known to be broken.
    pub fn broken_bindings(&self) -> Vec<BrokenBinding> {
        self.watch().broken.values().cloned().collect()
    }

    /// Bind `item`'s `field` to its constant in `path` instead, which must
    /// define it once; with no `path`, unbind it. As `actor` from
    /// `origin`, one logged, undoable change; the item's bindings are
    /// checked again after.
    pub fn rebind(
        &self,
        item: &str,
        field: &str,
        path: Option<&str>,
        actor: Actor,
        origin: Origin,
    ) -> Result<Applied, Refusal> {
        let not_bound = || {
            Refusal::rejected(
                ErrorCode::BindingUnresolvable,
                format!("{item}'s {field} is bound to no constant"),
            )
        };
        let key = ItemKey::parse(item)
            .map_err(|message| Refusal::rejected(ErrorCode::BindingUnresolvable, message))?;
        let found = self.backend().load_item(&key).ok().flatten();
        let record = found.ok_or_else(not_bound)?;
        let at = record
            .constants
            .iter()
            .position(|binding| binding.field == field)
            .ok_or_else(not_bound)?;
        let mut changed = record.clone();
        match path {
            None => {
                changed.constants.remove(at);
            }
            Some(path) => {
                let path = ProjectPath::new(path)
                    .map_err(|message| Refusal::rejected(ErrorCode::AssetUnavailable, message))?;
                let name = changed.constants[at].name.clone();
                let here = self
                    .root()
                    .and_then(|root| bound::defined_here(&root, &path, &name));
                if let Some(why) = bound::broken_here(&path, here) {
                    return Err(Refusal::rejected(
                        ErrorCode::BindingUnresolvable,
                        format!("{field}'s constant {name} {why}, so it can't be bound there"),
                    ));
                }
                changed.constants[at].path = path;
            }
        }
        let applied = self.apply_record(changed, actor, origin, Some(record.version))?;
        let now = self.backend().load_item(&key).ok().flatten();
        self.check_bindings(now.as_slice());
        Ok(applied)
    }
}

#[cfg(test)]
mod tests;
