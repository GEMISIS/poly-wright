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

/// What the note on a pick nothing shows says, in every one of them.
const UNSHOWN: &str = "nothing on this panel shows or works on what they picked";

/// The notes on the spec in `yaml`, as code and message; never an error.
/// The fixture's lists pick into selections only its buttons read, so a
/// pick nothing shows is left to its own test ([`every_note`]).
fn notes(yaml: &str) -> Vec<(ErrorCode, String)> {
    let all = every_note(yaml).into_iter();
    all.filter(|(_, message)| !message.contains(UNSHOWN))
        .collect()
}

/// Every note on the spec in `yaml`, as code and message; never an error.
fn every_note(yaml: &str) -> Vec<(ErrorCode, String)> {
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
    let header = "  - controllers: [{pack: ctl.invoke, agent: scout, label: Scout, prompt: Go}]\n  - \
                  controllers: [{pack: ctl.invoke, agent: coder, label: Code, prompt: Go}]\n  - controllers: \
                  [{pack: ctl.invoke, agent: builtin, label: Built, prompt: Go}]\n  - controllers: [{pack: \
                  ctl.invoke, agent: painter, label: Paint, prompt: Go}]";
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
                  Paint, prompt: Go}]\n  - controllers: [{pack: ctl.invoke, agent: scout, item: level/one, \
                  label: Scout, prompt: Go}]\n  - controllers: [{pack: ctl.invoke, agent: coder, item: \
                  $tile, label: Code, prompt: Go}]\n  - controllers: [{pack: ctl.invoke, agent: scout, item: \
                  $tile, label: Look, prompt: Go}]";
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
                  Change it, prompt: Go}]\n  - controllers: [{pack: ctl.invoke, agent: painter, item: $tile, \
                  label: Change it, prompt: Go}]\n  - controllers: [{pack: ctl.invoke, agent: coder, prompt: Go}]";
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
                           label: Change it, prompt: Go}]\n  - controllers: [{pack: ctl.invoke, agent: \
                           painter, item: $tile, label: Change it, prompt: Go}]";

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
                 Change it, prompt: Go}]\n  - controllers: [{pack: ctl.invoke, agent: coder, label: Change it, prompt: Go}]";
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
fn buttons_on_different_inner_tabs_never_show_together_but_one_inner_tab_does() {
    // Each is under the inner strip, on its own inner tab.
    let nested = "{tabs: [{title: X, content: {tabs: [{title: L, content: a}, {title: T, \
                  content: b}]}}]}";
    assert_eq!(notes(&panel(nested, CHANGE_BOTH)), vec![]);
    // Both views in one inner tab: the buttons are on screen together.
    let together = "{tabs: [{title: X, content: {tabs: [{title: L, content: {split: {direction: \
                    horizontal, a: a, b: b}}}]}}]}";
    assert_eq!(notes(&panel(together, CHANGE_BOTH)).len(), 1);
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
    // A list of what points at the picked item shows the pick too.
    let of_level = bound("{items: [tile, {level: $level, size: 8}]}");
    assert!(of_level.shows_selection("level"));
    assert!(!of_level.shows_selection("tile"));
    assert!(!bound("{item: tile/a}").shows_selection("tile"));
    let buttons: ComponentInstance = serde_norway::from_str(
        "controllers: [{pack: ctl.invoke, item: $tile, prompt: Go}, {pack: ctl.create, select: level}, \
         {pack: ctl.invoke, item: tile/a, prompt: Go}]",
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
        "controllers: [{pack: ctl.invoke, agent: painter, item: $tile, label: Q, prompt: Go on}]",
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
        "  - controllers: [{pack: ctl.invoke, label: X, prompt: Go}]",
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
            .all(|problem| problem.severity == Severity::Error
                || problem.message.contains(UNSHOWN)),
        "{all:#?}"
    );
}

#[test]
fn a_button_that_remakes_a_part_but_asks_for_file_changes_is_noted() {
    // Live run 6: a button fixed to a level asked for script changes.
    let header = "  - controllers: [{pack: ctl.invoke, agent: painter, item: $tile, slot: image, \
                  label: A, prompt: \"Adjust scripts/player.gd and scenes/main.tscn.\"}]\n  - \
                  controllers: [{pack: ctl.invoke, agent: coder, item: $level, label: B, prompt: \
                  \"Fix scripts/player.gd\"}]\n  - controllers: [{pack: ctl.invoke, agent: \
                  painter, item: $tile, slot: image, label: C, prompt: \"Redraw it\"}]";
    let found: Vec<_> = notes(&panel(SPLIT, header))
        .into_iter()
        .filter(|(code, _)| *code == ErrorCode::OutOfScope)
        .collect();
    assert_eq!(found.len(), 1, "{found:#?}");
    assert!(
        found[0]
            .1
            .contains("changes to scripts/player.gd, scenes/main.tscn"),
        "{found:?}"
    );
}

#[test]
fn files_a_prompt_names_have_a_folder_and_an_extension() {
    assert_eq!(
        named_files("Fix (scripts/player.gd), art/a.png. Not v1.2, http://x.org/a.png or a/b."),
        ["scripts/player.gd", "art/a.png"]
    );
}

#[test]
fn a_frames_view_on_a_bare_file_an_item_owns_is_noted_with_the_item() {
    let yaml = "panel_id: p\ntitle: P\nlayout: {grid: {rows: 1, cols: 3, cells: [a, b, c]}}\n\
                components:\n  - slot: a\n    component: view.animation\n    bind: {item: \
                file/art/hero.png, asset: content}\n  - slot: b\n    component: view.animation\n    \
                bind: {item: file/art/other.png, asset: content}\n  - slot: c\n    component: \
                view.animation\n    bind: {item: game.sprite/hero, asset: frames}\n";
    let spec = parse_panel(yaml).unwrap();
    let model = model()
        .with_kind(
            "file",
            crate::model::KindInfo::new(crate::shape::Shape::any_record())
                .part("content", "image/png"),
        )
        .with_item("file/art/hero.png")
        .with_item("file/art/other.png")
        .with_item("game.sprite/hero")
        .with_file_part("art/hero.png", "game.sprite/hero", "frames");
    let found = validate_all(
        &spec,
        &Catalog::builtin(),
        &model,
        &ValidateOptions::default(),
    );
    let frames: Vec<_> = found
        .iter()
        .filter(|note| note.message.contains("bare file"))
        .collect();
    assert_eq!(frames.len(), 1, "{found:#?}");
    assert_eq!(frames[0].severity, Severity::Note);
    assert_eq!(
        frames[0].suggestions,
        ["bind: {item: game.sprite/hero, asset: frames}"]
    );
    assert!(frames[0].message.contains("game.sprite/hero's frames part"));
}

#[test]
fn two_views_that_show_the_same_thing_are_noted() {
    // Live run 7's Tileset panel: its tile sets, and a strip of the same.
    let gallery = |slot: &str, props: &str| {
        format!(
            "  - slot: {slot}\n    component: view.gallery\n    bind: {{items: [tile]}}\n    \
             props: {{caption: {props}}}\n"
        )
    };
    let yaml = |second: &str| {
        format!(
            "panel_id: p\ntitle: P\nlayout: {{split: {{direction: horizontal, a: sets, b: strip}}}}\n\
             components:\n{}{}",
            gallery("sets", "title"),
            second
        )
    };
    let found = notes(&yaml(&gallery("strip", "title")));
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].0, ErrorCode::PossibleDuplicate);
    assert!(
        found[0]
            .1
            .starts_with("strip shows exactly what sets shows (view.gallery"),
        "{}",
        found[0].1
    );
    // Set apart, they show two things.
    assert!(notes(&yaml(&gallery("strip", "name"))).is_empty());
}

#[test]
fn a_form_with_no_pack_that_edits_its_fields_is_noted() {
    // Live run 12's Sound Effects panel showed each effect's fields in a
    // field_grid with no ctl.field_edit, and no panel edited them.
    let form = |packs: &str| {
        format!(
            "panel_id: p\ntitle: P\nlayout: {{split: {{direction: horizontal, a: a, b: info}}}}\n\
             selections:\n  level: {{kind: level, default: first}}\ncomponents:\n  - slot: a\n    \
             component: view.table\n    bind: {{items: [level]}}\n    controllers: [{{pack: \
             ctl.select, into: level}}]\n  - slot: info\n    component: view.field_grid\n    \
             bind: {{item: $level}}\n{packs}"
        )
    };
    let found = notes(&form(""));
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].0, ErrorCode::SchemaViolation);
    assert_eq!(
        found[0].1,
        "view.field_grid shows its level's fields read-only: it carries no ctl.field_edit, so \
         the user can't change them here"
    );
    let spec = parse_panel(&form("")).unwrap();
    let all = validate_all(
        &spec,
        &Catalog::builtin(),
        &agents(),
        &ValidateOptions::default(),
    );
    assert_eq!(
        all[0].suggestions,
        ["add ctl.field_edit to its controllers"]
    );
    // With its pack, nothing is said; nor of a kind whose fields are locked.
    assert!(notes(&form("    controllers: [ctl.field_edit]\n")).is_empty());
    let locked = agents().with_kind(
        "level",
        crate::model::KindInfo::new(crate::shape::Shape::record([(
            "name",
            crate::shape::Shape::Text,
        )]))
        .policy(crate::model::EditPolicy::Locked),
    );
    let found = validate_all(
        &spec,
        &Catalog::builtin(),
        &locked,
        &ValidateOptions::default(),
    );
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn a_pick_nothing_shows_is_noted_and_one_anything_reads_is_not() {
    let unshown = |yaml: &str| -> Vec<String> {
        let all = every_note(yaml).into_iter();
        all.filter(|(_, message)| message.contains(UNSHOWN))
            .map(|(code, message)| {
                assert_eq!(code, ErrorCode::UnknownSelection);
                message
            })
            .collect()
    };
    // Two lists pick, and nothing shows either pick.
    let bare = panel(
        SPLIT,
        "  - controllers: [{pack: ctl.invoke, agent: coder, label: C, prompt: Go}]",
    );
    let found = unshown(&bare);
    assert_eq!(found.len(), 2, "{found:#?}");
    assert!(
        found[0].starts_with("a person can pick the level selection"),
        "{found:?}"
    );
    assert!(found[0].ends_with("no part is bound to $level and no button names it"));
    // A button on the pick reads it; so does a part bound to it or to
    // what it links to.
    assert_eq!(unshown(&panel(SPLIT, CHANGE_BOTH)), Vec::<String>::new());
    let reading = |part: &str| {
        let third = format!("  - slot: c\n    component: view.field_grid\n{part}");
        let yaml = bare.replace(
            "{split: {direction: horizontal, a: a, b: b}}",
            "{grid: {rows: 1, cols: 3, cells: [a, b, c]}}",
        );
        unshown(&format!("{yaml}{third}"))
    };
    let tile_only = |found: Vec<String>| {
        assert_eq!(found.len(), 1, "{found:#?}");
        assert!(found[0].contains("the tile selection"), "{found:?}");
    };
    tile_only(reading("    bind: {item: $level}\n"));
    tile_only(reading("    bind: {item: $level.tiles}\n"));
    tile_only(reading("    bind: {selection: level}\n"));
    // Neither bound nor named: both are still unshown.
    assert_eq!(reading("    bind: {item: level/one}\n").len(), 2);
    // While the panel is written, its writer can still act on it: an
    // error there, with the same words.
    let writing = ValidateOptions {
        writing: true,
        ..ValidateOptions::default()
    };
    let spec = parse_panel(&bare).unwrap();
    let held = crate::validate::validate_with(&spec, &Catalog::builtin(), &agents(), &writing);
    assert_eq!(held.len(), 2, "{held:#?}");
    assert!(held.iter().all(|problem| problem.message.contains(UNSHOWN)));
    // A named binding that reads it counts for the panel.
    let named = bare.replace("header:", "bindings:\n  picked: {item: $level}\nheader:");
    tile_only(unshown(&named));
}

#[test]
fn a_create_button_s_link_is_a_link_of_the_picked_kind_to_the_kind_it_makes() {
    // A level links to its tiles: a button on the picked level's tiles
    // makes a tile.
    let model = agents().with_kind(
        "level",
        crate::KindInfo::new(crate::Shape::record([("title", crate::Shape::Text)]))
            .link("tiles", Some("tile")),
    );
    let found = |link: &str| -> Vec<String> {
        let yaml = panel(SPLIT, CHANGE_BOTH).replace(
            "controllers: [{pack: ctl.select, into: tile}]",
            &format!("controllers: [{{pack: ctl.select, into: tile}}, {{pack: ctl.create, kind: tile, link: {link}}}]"),
        );
        let spec = parse_panel(&yaml).unwrap();
        let all = crate::validate::validate(&spec, &Catalog::builtin(), &model);
        all.into_iter().map(|problem| problem.message).collect()
    };
    assert_eq!(found("$level.tiles"), Vec::<String>::new());
    assert_eq!(
        found("tiles"),
        ["link: \"tiles\" names no link of a picked item"]
    );
    assert_eq!(
        found("$level.tile"),
        [
            "link: level has no link \"tile\" to a tile, so the tile this button makes would be \
          linked from nothing"
        ]
    );
    // A link to another kind, and a selection that is not there.
    assert_eq!(found("$tile.tiles").len(), 1);
    let gone = found("$nowhere.tiles");
    assert!(
        gone.iter()
            .any(|said| said.starts_with("link: $nowhere has no link")),
        "{gone:?}"
    );
}

#[test]
fn a_create_button_s_own_links_point_at_one_picked_item_of_the_link_s_kind() {
    // Each tile points at its level, and at whatever it was drawn from: a
    // button on the picked level's tiles makes a tile that points at it.
    let model = agents().with_kind(
        "tile",
        crate::KindInfo::new(crate::Shape::any_record())
            .link("level", Some("level"))
            .link("source", None),
    );
    let button = |params: &str| -> Vec<crate::PanelError> {
        let yaml = panel(SPLIT, CHANGE_BOTH)
            .replace(
                "bind: {items: [tile]}",
                "bind: {items: [tile, {level: $level}]}",
            )
            .replace(
                "controllers: [{pack: ctl.select, into: tile}]",
                &format!(
                    "controllers: [{{pack: ctl.select, into: tile}}, {{pack: ctl.create, \
                     {params}}}]"
                ),
            )
            .replace(
                "tile: {kind: tile}",
                "tile: {kind: tile}\n  all: {kind: level, cardinality: many}",
            );
        let spec = parse_panel(&yaml).unwrap();
        crate::validate::validate(&spec, &Catalog::builtin(), &model)
    };
    let checked = |links: &str| button(&format!("kind: tile, links: {links}"));
    let found = |links: &str| -> Vec<String> {
        let all = checked(links).into_iter();
        all.map(|problem| problem.message).collect()
    };
    assert_eq!(found("{level: $level}"), Vec::<String>::new());
    assert_eq!(
        found("{level: $level, source: $tile}"),
        Vec::<String>::new()
    );
    let unknown = checked("{levels: $level}");
    assert_eq!(
        unknown[0].message,
        "links: tile has no link \"levels\", so the tile this button makes would point at nothing"
    );
    assert_eq!(
        unknown[0].expected.as_deref(),
        Some("one of its links: level, source")
    );
    assert_eq!(unknown[0].suggestions, ["level"]);
    // One picked item, by its selection: no key, no link of it, no
    // selection of many or that is not there.
    for text in ["level/one", "$level.tiles", "$all", "$nowhere"] {
        assert_eq!(
            found(&format!("{{level: {text}}}")),
            [format!(
                "links: level: {text:?} names no selection of one item of a kind"
            )]
        );
    }
    assert_eq!(
        found("{level: $tile}"),
        ["links: tile's link \"level\" points at a level, and $tile is a tile"]
    );
    // A button that names no kind is told that, and nothing of links no
    // kind can be asked about.
    let kindless = button("links: {nope: $level}");
    assert_eq!(kindless.len(), 1, "{kindless:#?}");
    assert!(kindless[0].message.contains("\"kind\""), "{kindless:#?}");
}

#[test]
fn a_button_whose_new_item_points_at_a_pick_reads_it() {
    let model = agents().with_kind(
        "tile",
        crate::KindInfo::new(crate::Shape::any_record()).link("level", Some("level")),
    );
    let header = "  - controllers: [{pack: ctl.create, kind: tile, select: tile, links: {level: \
                  $level}}, {pack: ctl.invoke, agent: painter, item: $tile, prompt: Go}]";
    let spec = parse_panel(&panel(SPLIT, header)).unwrap();
    let options = ValidateOptions::default();
    let all = validate_all(&spec, &Catalog::builtin(), &model, &options);
    let unshown = all.iter().filter(|note| note.message.contains(UNSHOWN));
    assert_eq!(unshown.count(), 0, "{all:#?}");
}
