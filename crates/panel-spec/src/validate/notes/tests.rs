//! Notes on a panel's buttons: never errors, each a better way.

use super::*;
use crate::catalog::Catalog;
use crate::error::Severity;
use crate::fixture_tests::model;
use crate::model::{AgentKinds, MemoryModel};
use crate::validate::{ValidateOptions, validate, validate_all};
use crate::yaml::parse_panel;

/// The fixture model, with a painter that makes tiles and levels, a
/// scout that reads levels, and a coder that declares nothing.
fn agents() -> MemoryModel {
    let kinds = |consumes: &[&str], produces: &[&str]| AgentKinds {
        consumes: consumes.iter().map(|k| (*k).to_owned()).collect(),
        produces: produces.iter().map(|k| (*k).to_owned()).collect(),
    };
    model()
        .with_item("level/one")
        .with_agent_kinds("painter", kinds(&[], &["tile", "level"]))
        .with_agent_kinds("scout", kinds(&["level"], &[]))
        .with_agent_kinds("coder", kinds(&[], &[]))
        .with_agent("builtin")
}

/// The notes on the spec in `yaml`, as code and message; never an error.
fn notes(yaml: &str) -> Vec<(ErrorCode, String)> {
    let spec = parse_panel(yaml).unwrap();
    let model = agents();
    assert_eq!(validate(&spec, &Catalog::builtin(), &model), vec![]);
    validate_all(
        &spec,
        &Catalog::builtin(),
        &model,
        &ValidateOptions::default(),
    )
    .into_iter()
    .inspect(|note| assert_eq!(note.severity, Severity::Note))
    .map(|note| (note.code, note.message))
    .collect()
}

/// A panel of one table of levels and one of tiles, picking `level` and
/// `tile`, with `header` (YAML list entries, indented by two spaces).
fn panel(layout: &str, header: &str) -> String {
    format!(
        "panel_id: p\ntitle: P\nlayout: {layout}\nselections:\n  level: {{kind: level}}\n  tile: \
         {{kind: tile}}\nheader:\n{header}\ncomponents:\n  - slot: a\n    component: view.table\n    \
         bind: {{items: [level]}}\n    controllers: [{{pack: ctl.select, into: level}}]\n  - slot: b\n    \
         component: view.table\n    bind: {{items: [tile]}}\n    controllers: [{{pack: ctl.select, into: tile}}]\n"
    )
}

const SPLIT: &str = "{split: {direction: horizontal, a: a, b: b}}";
const TABS: &str = "{tabs: [{title: Levels, content: a}, {title: Tiles, content: b}]}";

#[test]
fn a_button_with_nothing_to_give_an_agent_that_reads_is_noted() {
    let header = "  - controllers: [{pack: ctl.invoke, agent: scout, label: Scout}]\n  - \
                  controllers: [{pack: ctl.invoke, agent: coder, label: Code}]\n  - controllers: \
                  [{pack: ctl.invoke, agent: builtin, label: Built}]\n  - controllers: [{pack: \
                  ctl.invoke, agent: painter, label: Paint}]";
    let found = notes(&panel(SPLIT, header));
    // Only the scout reads anything; the coder and painter start fine on
    // nothing, and a built-in agent isn't known.
    assert_eq!(found.len(), 1, "{found:#?}");
    assert_eq!(found[0].0, ErrorCode::BindingUnresolvable);
    assert!(found[0].1.contains("scout reads level items"), "{found:?}");
}

#[test]
fn a_button_on_an_item_its_agent_neither_reads_nor_makes_is_noted() {
    let header = "  - controllers: [{pack: ctl.invoke, agent: painter, item: $level, label: \
                  Paint}]\n  - controllers: [{pack: ctl.invoke, agent: scout, item: level/one, \
                  label: Scout}]\n  - controllers: [{pack: ctl.invoke, agent: coder, item: \
                  $tile, label: Code}]\n  - controllers: [{pack: ctl.invoke, agent: scout, item: \
                  $tile, label: Look}]";
    let found = notes(&panel(SPLIT, header));
    assert_eq!(found.len(), 1, "{found:#?}");
    assert_eq!(found[0].0, ErrorCode::PackNotApplicable);
    assert_eq!(
        found[0].1,
        "scout neither reads nor makes a tile, the item this button gives it"
    );
}

#[test]
fn header_buttons_that_say_the_same_thing_are_noted() {
    let header = "  - controllers: [{pack: ctl.invoke, agent: painter, item: $level, label: \
                  Change it}]\n  - controllers: [{pack: ctl.invoke, agent: painter, item: $tile, \
                  label: Change it}]\n  - controllers: [{pack: ctl.invoke, agent: coder}]";
    let found = notes(&panel(SPLIT, header));
    assert_eq!(
        found,
        vec![(
            ErrorCode::PossibleDuplicate,
            "2 header buttons say \"Change it\": the user can't tell them apart".to_owned()
        )]
    );
}

/// Two header buttons that say "Change it", one on each selection.
const CHANGE_BOTH: &str = "  - controllers: [{pack: ctl.invoke, agent: painter, item: $level, \
                           label: Change it}]\n  - controllers: [{pack: ctl.invoke, agent: \
                           painter, item: $tile, label: Change it}]";

#[test]
fn buttons_on_different_tabs_selections_never_show_together() {
    // Each shows only with its own tab: nothing to tell apart.
    assert_eq!(notes(&panel(TABS, CHANGE_BOTH)), vec![]);
    // One tab shows both: they show together.
    let both = "{tabs: [{title: Levels, content: {split: {direction: horizontal, a: a, b: b}}}]}";
    assert_eq!(notes(&panel(both, CHANGE_BOTH)).len(), 1);
    // A selection a view outside the tabs shows is there whatever tab is
    // open; so is a button on no selection.
    let outside = "{split: {direction: horizontal, a: a, b: {tabs: [{title: T, content: b}]}}}";
    assert_eq!(notes(&panel(outside, CHANGE_BOTH)).len(), 1);
    let plain = "  - controllers: [{pack: ctl.invoke, agent: painter, item: $tile, label: \
                 Change it}]\n  - controllers: [{pack: ctl.invoke, agent: coder, label: Change it}]";
    assert_eq!(notes(&panel(TABS, plain)).len(), 1);
    // A layout that doesn't expand has no tabs to go by.
    let broken = panel("{template: nowhere}", CHANGE_BOTH);
    let spec = parse_panel(&broken).unwrap();
    let all = validate_all(
        &spec,
        &Catalog::builtin(),
        &agents(),
        &ValidateOptions::default(),
    );
    assert!(
        all.iter()
            .any(|note| note.code == ErrorCode::PossibleDuplicate),
        "{all:#?}"
    );
}

#[test]
fn what_a_view_shows_of_a_selection_and_what_a_button_works_on() {
    let bound = |yaml: &str| ComponentInstance {
        bind: Some(serde_norway::from_str::<crate::binding::Binding>(yaml).unwrap()),
        ..ComponentInstance::default()
    };
    assert!(bound("{item: $tile}").shows_selection("tile"));
    assert!(bound("{field: {item: $tile, path: /name}}").shows_selection("tile"));
    assert!(bound("{linked: {from: $tile, link: x}}").shows_selection("tile"));
    assert!(bound("{selection: tile}").shows_selection("tile"));
    assert!(!bound("{items: [tile]}").shows_selection("tile"));
    assert!(!bound("{item: tile/a}").shows_selection("tile"));
    let buttons: ComponentInstance = serde_norway::from_str(
        "controllers: [{pack: ctl.invoke, item: $tile}, {pack: ctl.create, select: level}, \
         {pack: ctl.invoke, item: tile/a}]",
    )
    .unwrap();
    assert_eq!(buttons.button_targets(), ["tile", "level"]);
    assert!(buttons.shows_selection("tile"));
}

#[test]
fn a_view_whose_button_works_on_a_selection_shows_it() {
    // The tiles tab's view works on $tile through its own button.
    let yaml = panel(TABS, CHANGE_BOTH).replace(
        "controllers: [{pack: ctl.select, into: tile}]",
        "controllers: [{pack: ctl.invoke, agent: painter, item: $tile, label: Q}]",
    );
    let found = notes(&yaml);
    assert!(
        found
            .iter()
            .all(|(code, _)| *code != ErrorCode::PossibleDuplicate),
        "{found:#?}"
    );
    // A button naming no agent is an error, and nothing to note.
    let spec = parse_panel(&panel(
        SPLIT,
        "  - controllers: [{pack: ctl.invoke, label: X}]",
    ))
    .unwrap();
    let all = validate_all(
        &spec,
        &Catalog::builtin(),
        &agents(),
        &ValidateOptions::default(),
    );
    assert!(
        all.iter()
            .all(|problem| problem.severity == Severity::Error),
        "{all:#?}"
    );
}
