//! Two buttons of one panel that do the same thing.

use crate::catalog::Catalog;
use crate::error::ErrorCode;
use crate::fixture_tests::model;
use crate::validate::validate;
use crate::yaml::parse_panel;

/// A panel of one table of levels, picking `level`, with `header` (YAML
/// list entries, indented by two spaces) and `extra` controllers on the
/// table.
fn panel(header: &str, extra: &str) -> String {
    format!(
        "panel_id: p\ntitle: P\nlayout: a\nselections:\n  level: {{kind: level}}\nheader:\n{header}\n\
         components:\n  - slot: a\n    component: view.table\n    bind: {{items: [level]}}\n    \
         controllers: [{{pack: ctl.select, into: level}}{extra}]\n"
    )
}

/// The errors of the spec in `yaml`, as code, message and slot.
fn errors(yaml: &str) -> Vec<(ErrorCode, String, String)> {
    let spec = parse_panel(yaml).unwrap();
    validate(&spec, &Catalog::builtin(), &model().with_agent("painter"))
        .into_iter()
        .map(|error| {
            let slot = error.at.component.clone().unwrap_or_default();
            (error.code, error.message, slot)
        })
        .collect()
}

#[test]
fn two_buttons_with_the_same_pack_and_settings_are_an_error_whatever_they_say() {
    let header = "  - controllers: [{pack: ctl.create, kind: level, label: New level}]\n  - \
                  controllers: [{pack: ctl.create, kind: level, label: Add a level}]";
    let found = errors(&panel(header, ""));
    assert_eq!(found.len(), 1, "{found:#?}");
    assert_eq!(found[0].0, ErrorCode::PossibleDuplicate);
    assert_eq!(
        found[0].1,
        "this panel has two buttons that do the same thing: \"New level\" and \"Add a level\" \
         are the same ctl.create with the same settings"
    );
    assert_eq!(found[0].2, "header");
}

#[test]
fn a_twin_in_a_view_is_found_where_it_is_and_named_by_its_pack_when_unlabelled() {
    let header = "  - controllers: [{pack: ctl.create, kind: level}]";
    let found = errors(&panel(header, ", {pack: ctl.create, kind: level}"));
    assert_eq!(found.len(), 1, "{found:#?}");
    assert!(
        found[0]
            .1
            .contains("\"ctl.create\" and \"ctl.create\" are the same ctl.create"),
        "{}",
        found[0].1
    );
    assert_eq!(found[0].2, "a");
}

#[test]
fn buttons_that_differ_in_what_they_do_are_each_kept() {
    // Another kind, another agent's item, and a pack that is no button
    // twice (two selects into one selection are not this check's).
    let header = "  - controllers: [{pack: ctl.create, kind: level, label: New}]\n  - controllers: \
                  [{pack: ctl.create, kind: tile, label: New}]\n  - controllers: [{pack: ctl.invoke, \
                  agent: painter, item: $level, label: Paint, prompt: Go}]\n  - controllers: [{pack: \
                  ctl.invoke, agent: painter, item: $level, label: Paint, prompt: Again}]";
    assert_eq!(errors(&panel(header, "")), vec![]);
}

#[test]
fn a_button_that_names_nothing_of_its_own_works_on_what_its_view_shows() {
    // A Run button on each command's card runs that card's command.
    let cards = "panel_id: p\ntitle: P\nlayout: {split: {direction: horizontal, a: a, b: b}}\n\
                 components:\n  - slot: a\n    component: view.command\n    bind: {item: \
                 command/test}\n    controllers: [ctl.run]\n  - slot: b\n    component: \
                 view.command\n    bind: {item: command/build}\n    controllers: [ctl.run]\n";
    let model = model().with_item("command/test").with_item("command/build");
    let spec = parse_panel(cards).unwrap();
    assert_eq!(validate(&spec, &Catalog::builtin(), &model), vec![]);
    // Two on cards of the same command are the same button.
    let same = cards.replace("command/build", "command/test");
    let spec = parse_panel(&same).unwrap();
    let found = validate(&spec, &Catalog::builtin(), &model);
    assert_eq!(found.len(), 1, "{found:#?}");
    assert_eq!(found[0].at.component.as_deref(), Some("b"));
}
