//! What changed between two menu bars, so a native menu bar can change
//! its items in place instead of being rebuilt (rebuilding an NSMenu while
//! it is open stalls the window, and a rebuild a frame is visible jank).
//!
//! [`diff`] returns the in-place changes when only labels, enabled and
//! check states, or commands changed, and `None` when the structure did
//! (an item added, removed or moved, a different kind of item, a shortcut,
//! or an item gaining or losing its check mark), which needs a rebuild.
//! Each change names its item by its [`MenuPath`]: stable while the
//! structure is.

use super::{Menu, MenuAction, MenuItem};

/// Where an item is: the menu's index in the bar, then the item's index in
/// each nested menu. A path of one index is a menu in the bar itself.
pub type MenuPath = Vec<usize>;

/// One change to one item, made in place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuChange {
    /// What it says.
    Label(String),
    /// Whether it can be chosen.
    Enabled(bool),
    /// Whether it shows its check mark.
    Checked(bool),
    /// What choosing it does.
    Action(MenuAction),
}

/// A change to the item at a path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemChange {
    /// The item.
    pub path: MenuPath,
    /// What changes.
    pub change: MenuChange,
}

/// The changes that turn `old` into `new` in place, or `None` when the
/// structure changed and the bar must be rebuilt.
pub fn diff(old: &[Menu], new: &[Menu]) -> Option<Vec<ItemChange>> {
    if old.len() != new.len() {
        return None;
    }
    let mut changes = Vec::new();
    for (index, (old, new)) in old.iter().zip(new).enumerate() {
        menu(&mut changes, vec![index], old, new)?;
    }
    Some(changes)
}

/// Add the changes from `old` to `new`, the menu at `path`, to `changes`;
/// `None` when its structure changed.
fn menu(changes: &mut Vec<ItemChange>, path: MenuPath, old: &Menu, new: &Menu) -> Option<()> {
    if old.items.len() != new.items.len() {
        return None;
    }
    if old.label != new.label {
        let change = MenuChange::Label(new.label.clone());
        changes.push(ItemChange {
            path: path.clone(),
            change,
        });
    }
    for (index, (old, new)) in old.items.iter().zip(&new.items).enumerate() {
        let mut at = path.clone();
        at.push(index);
        item(changes, at, old, new)?;
    }
    Some(())
}

/// Add the changes from `old` to `new`, the item at `path`, to `changes`;
/// `None` when its structure changed.
fn item(
    changes: &mut Vec<ItemChange>,
    path: MenuPath,
    old: &MenuItem,
    new: &MenuItem,
) -> Option<()> {
    match (old, new) {
        (
            MenuItem::Action {
                label,
                action,
                shortcut,
                enabled,
                checked,
            },
            MenuItem::Action {
                label: new_label,
                action: new_action,
                shortcut: new_shortcut,
                enabled: new_enabled,
                checked: new_checked,
            },
        ) => {
            if shortcut != new_shortcut || checked.is_some() != new_checked.is_some() {
                return None;
            }
            let mut push = |change| {
                changes.push(ItemChange {
                    path: path.clone(),
                    change,
                });
            };
            if label != new_label {
                push(MenuChange::Label(new_label.clone()));
            }
            if enabled != new_enabled {
                push(MenuChange::Enabled(*new_enabled));
            }
            if let (Some(on), Some(new_on)) = (checked, new_checked)
                && on != new_on
            {
                push(MenuChange::Checked(*new_on));
            }
            if action != new_action {
                push(MenuChange::Action(new_action.clone()));
            }
            Some(())
        }
        (MenuItem::Submenu(old), MenuItem::Submenu(new)) => menu(changes, path, old, new),
        (old, new) if old == new => Some(()),
        _ => None,
    }
}

/// Make `changes` to `menus` in place, as a native bar does: what a bar
/// shows after [`diff`]'s changes. A path that names nothing is skipped.
pub fn apply(menus: &mut [Menu], changes: &[ItemChange]) {
    for change in changes {
        let Some((first, rest)) = change.path.split_first() else {
            continue;
        };
        let Some(menu) = menus.get_mut(*first) else {
            continue;
        };
        apply_in(menu, rest, &change.change);
    }
}

/// Make `change` to the item at `path` in `menu` (the menu itself when
/// `path` is empty).
fn apply_in(menu: &mut Menu, path: &[usize], change: &MenuChange) {
    let Some((first, rest)) = path.split_first() else {
        if let MenuChange::Label(text) = change {
            menu.label.clone_from(text);
        }
        return;
    };
    match (menu.items.get_mut(*first), change) {
        (Some(MenuItem::Submenu(inner)), _) => apply_in(inner, rest, change),
        (Some(MenuItem::Action { label, .. }), MenuChange::Label(text)) => label.clone_from(text),
        (Some(MenuItem::Action { enabled, .. }), MenuChange::Enabled(on)) => *enabled = *on,
        (Some(MenuItem::Action { checked, .. }), MenuChange::Checked(on)) => *checked = Some(*on),
        (Some(MenuItem::Action { action, .. }), MenuChange::Action(new)) => action.clone_from(new),
        _ => {}
    }
}

#[cfg(test)]
mod tests;
