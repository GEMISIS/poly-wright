use eframe::egui::{Key, KeyboardShortcut, Modifiers};

use super::*;
use crate::menu::StandardItem;

fn action(label: &str, enabled: bool, checked: Option<bool>) -> MenuItem {
    MenuItem::Action {
        label: label.to_owned(),
        action: MenuAction::About,
        shortcut: None,
        enabled,
        checked,
    }
}

fn bar(items: Vec<MenuItem>) -> Vec<Menu> {
    vec![
        Menu {
            label: "File".to_owned(),
            items: vec![MenuItem::Separator],
        },
        Menu {
            label: "View".to_owned(),
            items,
        },
    ]
}

/// `old` changed to `new` in place, and the bar it leaves.
fn in_place(old: &[Menu], new: &[Menu]) -> Vec<ItemChange> {
    let changes = diff(old, new).expect("in place");
    let mut applied = old.to_vec();
    apply(&mut applied, &changes);
    assert_eq!(applied, new, "the changes make the new bar");
    changes
}

#[test]
fn the_same_bar_needs_nothing() {
    let menus = bar(vec![action("Debug", true, Some(false))]);
    assert_eq!(diff(&menus, &menus), Some(Vec::new()));
}

#[test]
fn labels_enabled_and_check_states_change_in_place() {
    let old = bar(vec![
        action("Hide Project Agent", true, None),
        action("Debug", true, Some(false)),
        MenuItem::Standard(StandardItem::Hide),
    ]);
    let new = bar(vec![
        action("Show Project Agent", false, None),
        action("Debug", true, Some(true)),
        MenuItem::Standard(StandardItem::Hide),
    ]);
    assert_eq!(
        in_place(&old, &new),
        [
            ItemChange {
                path: vec![1, 0],
                change: MenuChange::Label("Show Project Agent".to_owned()),
            },
            ItemChange {
                path: vec![1, 0],
                change: MenuChange::Enabled(false),
            },
            ItemChange {
                path: vec![1, 1],
                change: MenuChange::Checked(true),
            },
        ]
    );
}

#[test]
fn a_command_and_nested_and_menu_titles_change_in_place() {
    let sub = |label: &str, title: &str| {
        MenuItem::Submenu(Menu {
            label: title.to_owned(),
            items: vec![action(label, true, None)],
        })
    };
    let mut old = bar(vec![sub("Northstar", "Open Recent")]);
    let mut new = bar(vec![sub("Atlas", "Recent")]);
    new[0].label = "Project".to_owned();
    let MenuItem::Submenu(inner) = &mut new[1].items[0] else {
        unreachable!()
    };
    let MenuItem::Action { action, .. } = &mut inner.items[0] else {
        unreachable!()
    };
    *action = MenuAction::Quit;
    let changes = in_place(&old, &new);
    assert_eq!(
        changes,
        [
            ItemChange {
                path: vec![0],
                change: MenuChange::Label("Project".to_owned()),
            },
            ItemChange {
                path: vec![1, 0],
                change: MenuChange::Label("Recent".to_owned()),
            },
            ItemChange {
                path: vec![1, 0, 0],
                change: MenuChange::Label("Atlas".to_owned()),
            },
            ItemChange {
                path: vec![1, 0, 0],
                change: MenuChange::Action(MenuAction::Quit),
            },
        ]
    );
    // Changes naming nothing, or the wrong kind of item, are skipped.
    let before = old.clone();
    apply(
        &mut old,
        &[
            ItemChange {
                path: Vec::new(),
                change: MenuChange::Enabled(false),
            },
            ItemChange {
                path: vec![9],
                change: MenuChange::Enabled(false),
            },
            ItemChange {
                path: vec![0, 0],
                change: MenuChange::Enabled(false),
            },
            ItemChange {
                path: vec![0],
                change: MenuChange::Enabled(false),
            },
        ],
    );
    assert_eq!(old, before);
}

#[test]
fn a_structural_change_needs_a_rebuild() {
    let base = bar(vec![
        action("Debug", true, Some(false)),
        MenuItem::Separator,
    ]);
    let fewer_menus = vec![base[0].clone()];
    assert_eq!(diff(&base, &fewer_menus), None, "a menu went");
    let fewer_items = bar(vec![action("Debug", true, Some(false))]);
    assert_eq!(diff(&base, &fewer_items), None, "an item went");
    let unchecked = bar(vec![action("Debug", true, None), MenuItem::Separator]);
    assert_eq!(diff(&base, &unchecked), None, "it lost its check mark");
    let kind = bar(vec![MenuItem::Separator, MenuItem::Separator]);
    assert_eq!(diff(&base, &kind), None, "another kind of item");
    let standard = bar(vec![
        action("Debug", true, Some(false)),
        MenuItem::Standard(StandardItem::ShowAll),
    ]);
    assert_eq!(diff(&base, &standard), None, "another kind of item");
    let keys = bar(vec![
        MenuItem::Action {
            label: "Debug".to_owned(),
            action: MenuAction::About,
            shortcut: Some(KeyboardShortcut::new(Modifiers::COMMAND, Key::I)),
            enabled: true,
            checked: Some(false),
        },
        MenuItem::Separator,
    ]);
    assert_eq!(diff(&base, &keys), None, "a new shortcut");
    let nested = |items| {
        bar(vec![MenuItem::Submenu(Menu {
            label: "Recent".to_owned(),
            items,
        })])
    };
    assert_eq!(
        diff(&nested(vec![]), &nested(vec![MenuItem::Separator])),
        None,
        "a nested item came"
    );
}
