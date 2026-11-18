//! Which changes to a panel rework it, and which only tweak it.

use super::*;
use crate::yaml::parse_panel;

/// A board: every sprite in a table, the picked one's fields beside it,
/// with a New button in the header.
const BOARD: &str = r#"
panel_id: sprites
title: Sprites
layout: { split: { direction: horizontal, ratio: 0.3, a: list, b: details } }
selections:
  sprite: { kind: sprite, default: first }
header:
  - controllers: [{ pack: ctl.create, kind: sprite, select: sprite }]
components:
  - slot: list
    component: view.table
    bind: { items: [sprite] }
    props: { columns: [title] }
    controllers: [{ pack: ctl.select, into: sprite }]
  - slot: details
    component: view.field_grid
    bind: { item: $sprite }
    controllers: [ctl.field_edit]
"#;

/// What changing [`BOARD`] by replacing `old` with `new` comes to.
fn changed(old: &str, new: &str) -> Option<String> {
    assert!(BOARD.contains(old), "{old}");
    let before = parse_panel(BOARD).unwrap();
    let after = parse_panel(&BOARD.replace(old, new)).unwrap();
    reworks(&before, &after, &Catalog::builtin())
}

#[test]
fn a_small_change_is_a_tweak() {
    for (old, new) in [
        // Its words.
        (
            "title: Sprites",
            "title: Every sprite\ndescription: Pick one to edit.",
        ),
        // A table's columns, and the layout's shares and arrangement.
        ("columns: [title]", "columns: [title, size]"),
        ("ratio: 0.3", "ratio: 0.4"),
        ("direction: horizontal", "direction: vertical"),
        // A button's settings, a button added to a part, one taken away,
        // and the header's entries.
        (
            "select: sprite }",
            "select: sprite, label: \"New sprite\" }",
        ),
        (
            "controllers: [ctl.field_edit]",
            "controllers: [ctl.field_edit, { pack: ctl.invoke, agent: artist, item: $sprite, \
             prompt: \"Redraw {{item.title}}\" }]",
        ),
        ("    controllers: [ctl.field_edit]\n", ""),
        (
            "header:\n  - controllers: [{ pack: ctl.create, kind: sprite, select: sprite }]\n",
            "",
        ),
        // A selection's default.
        ("default: first", "default: none"),
        // The same item, named another way round a selection of its kind.
        ("bind: { item: $sprite }", "bind: { item: \"sprite/frog\" }"),
    ] {
        assert_eq!(changed(old, new), None, "{old} -> {new}");
    }
    // Nothing changed at all.
    assert_eq!(changed("title: Sprites", "title: Sprites"), None);
}

#[test]
fn one_small_part_added_is_a_tweak_and_more_or_a_main_one_is_a_rework() {
    let with = |layout: &str, more: &str| {
        let after = BOARD
            .replace("b: details } }", &format!("b: {layout} }} }}"))
            .replace("    controllers: [ctl.field_edit]\n", more);
        let before = parse_panel(BOARD).unwrap();
        let after = parse_panel(&after).unwrap();
        reworks(&before, &after, &Catalog::builtin())
    };
    let status = "  - slot: status\n    component: view.agent_status\n    bind: { item: \
        \"agent/artist\" }\n";
    let tabs = "{ tabs: [{ title: Fields, content: details }, { title: More, content: status }] }";
    // An agent's status beside the fields.
    assert_eq!(with(tabs, status), None);
    // The sprite's picture, which wants the main area.
    let canvas = "  - slot: status\n    component: view.image_canvas\n    bind: { item: $sprite, \
        asset: sheet }\n";
    assert_eq!(
        with(tabs, canvas).as_deref(),
        Some("its new status part wants the panel's main area")
    );
    // Two parts at once.
    let three = "{ tabs: [{ title: Fields, content: details }, { title: More, content: status \
        }, { title: Log, content: log }] }";
    let two =
        format!("{status}  - slot: log\n    component: view.log\n    bind: {{ item: $sprite }}\n");
    assert_eq!(with(three, &two).as_deref(), Some("it adds 2 parts"));
}

#[test]
fn what_changes_what_the_panel_shows_is_a_rework() {
    let cases = [
        // A part taken away.
        (
            "layout: { split: { direction: horizontal, ratio: 0.3, a: list, b: details } }",
            "layout: list",
            Some(
                "  - slot: details\n    component: view.field_grid\n    bind: { item: $sprite \
                  }\n    controllers: [ctl.field_edit]\n",
            ),
            "it takes the details part away",
        ),
        // A part showing something else.
        (
            "component: view.table",
            "component: view.gallery",
            None,
            "its list part shows view.gallery in place of view.table",
        ),
        // A part bound to another kind, by its list, its item or the
        // selection it follows.
        (
            "bind: { items: [sprite] }",
            "bind: { items: [level] }",
            None,
            "its list part is bound to another kind",
        ),
        (
            "bind: { item: $sprite }",
            "bind: { item: \"level/one\" }",
            None,
            "its details part is bound to another kind",
        ),
    ];
    for (old, new, also_drop, why) in cases {
        let mut after = BOARD.replace(old, new);
        if let Some(dropped) = also_drop {
            assert!(after.contains(dropped), "{dropped}");
            after = after.replace(dropped, "");
        }
        let before = parse_panel(BOARD).unwrap();
        let after = parse_panel(&after).unwrap();
        let said = reworks(&before, &after, &Catalog::builtin());
        assert_eq!(said.as_deref(), Some(why), "{old} -> {new}");
    }
    // A selection pointed at another kind rebinds the part that follows it.
    let before = parse_panel(BOARD).unwrap();
    let mut after = before.clone();
    after.selections.get_mut("sprite").unwrap().kind = Some("level".to_owned());
    assert_eq!(
        reworks(&before, &after, &Catalog::builtin()).as_deref(),
        Some("its details part is bound to another kind")
    );
    // A part with no component at all, where there was one.
    let mut blank = before.clone();
    blank.components[0].component = None;
    assert_eq!(
        reworks(&before, &blank, &Catalog::builtin()).as_deref(),
        Some("its list part shows nothing in place of view.table")
    );
}

#[test]
fn a_binding_that_names_no_kind_is_compared_as_it_is() {
    // A field of an item, an item's links, a named binding and a component
    // with no slot: none names another kind by changing, so none reworks.
    let panel = |details: &str| {
        let text = BOARD.replace("bind: { item: $sprite }", details);
        parse_panel(&text).unwrap()
    };
    let before = panel("bind: { item: $sprite }");
    let catalog = Catalog::builtin();
    let linked = panel("bind: { linked: [$sprite, frames] }");
    assert_eq!(reworks(&before, &linked, &catalog), None);
    let field = panel("bind: { field: [$sprite, /notes] }");
    assert_eq!(reworks(&before, &field, &catalog), None);
    // What the picked item links to is another thing than the item, and
    // the same thing as itself.
    let through = panel("bind: { item: $sprite.frames }");
    assert_eq!(
        reworks(&before, &through, &catalog).as_deref(),
        Some("its details part is bound to another kind")
    );
    assert_eq!(reworks(&through, &through, &catalog), None);
    // A selection that is not declared names no kind.
    let mut undeclared = before.clone();
    undeclared.selections.clear();
    assert_eq!(
        reworks(&before, &undeclared, &catalog).as_deref(),
        Some("its details part is bound to another kind")
    );
    // A named binding names no kind either, where a selection's did.
    let mut named = before.clone();
    named.components[1].bind.as_mut().unwrap().source = Source::Named("tasks".to_owned());
    assert_eq!(
        reworks(&before, &named, &catalog).as_deref(),
        Some("its details part is bound to another kind")
    );
    assert_eq!(reworks(&named, &named, &catalog), None);
    // A component the catalog lacks, added, beside one with no slot; and
    // a part added with no component at all.
    let extra = |component: Option<&str>| {
        let mut odd = before.clone();
        odd.components.push(ComponentInstance {
            slot: Some("extra".to_owned()),
            component: component.map(str::to_owned),
            ..ComponentInstance::default()
        });
        odd.components.push(ComponentInstance::default());
        odd
    };
    assert_eq!(
        reworks(&before, &extra(Some("view.unknown")), &catalog),
        None
    );
    assert_eq!(reworks(&before, &extra(None), &catalog), None);
}
