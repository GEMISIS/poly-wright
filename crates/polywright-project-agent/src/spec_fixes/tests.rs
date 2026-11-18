//! The fixes the writers' common mistakes get, from the check's own
//! problems, and the rounds of fixes counted per panel.

use panel_spec::error::Where;

use super::*;

/// The problem the parser finds in the spec `text`.
fn parse_error(text: &str) -> PanelError {
    panel_spec::yaml::parse_panel(text).unwrap_err()
}

/// A spec with the layout `layout` and two components in `side`.
fn with_layout(layout: &str) -> String {
    format!(
        "panel_id: p\ntitle: P\nlayout: {layout}\ncomponents:\n  - slot: side\n    component: \
         view.gallery\n  - slot: side\n    component: view.item_card\n"
    )
}

/// The one suggestion `coach` adds to `error`, in `spec`.
fn suggestion(spec: Option<&PanelSpec>, error: PanelError) -> Option<String> {
    let before = error.suggestions.len();
    let mut coached = coach(spec, vec![error]);
    let error = coached.remove(0);
    error.suggestions.get(before).cloned()
}

#[test]
fn two_components_in_one_slot_are_told_to_take_a_slot_each() {
    let spec =
        panel_spec::yaml::parse_panel(&with_layout("{template: editor, main: map, side: side}"))
            .unwrap();
    let twice = PanelError::new(
        ErrorCode::LayoutSlotMismatch,
        "two components fill slot \"side\"",
    )
    .at(Where::new().panel("p").component("side"));
    // The check says it once per extra component; the writer reads it once.
    let coached = coach(Some(&spec), vec![twice.clone(), twice.clone()]);
    assert_eq!(coached.len(), 1);
    let fix = &coached[0].suggestions[0];
    assert!(
        fix.contains("slot `side` has 2 components (view.gallery, view.item_card)"),
        "{fix}"
    );
    assert!(fix.contains("`slot: gallery`, `slot: item_card`"), "{fix}");
    assert!(fix.contains("`side: [gallery, item_card]`"), "{fix}");
    assert!(
        fix.contains(
            "{tabs: [{title: <label>, content: gallery}, {title: <label>, content: item_card}]}"
        ),
        "{fix}"
    );
    // Names that would clash take a number; a slot of controls only is
    // named for them.
    let clash = panel_spec::yaml::parse_panel(
        "panel_id: p\ntitle: P\nlayout: table\ncomponents:\n  - slot: table\n    component: \
         view.table\n  - slot: table\n    component: view.table\n  - slot: table\n",
    )
    .unwrap();
    let fix = suggestion(
        Some(&clash),
        twice.clone().at(Where::new().component("table")),
    );
    let fix = fix.unwrap();
    assert!(
        fix.contains("`slot: table_2`, `slot: table_3`, `slot: controls`"),
        "{fix}"
    );
    // With no spec, or no slot named, there is nothing to add.
    assert_eq!(suggestion(None, twice.clone()), None);
    let nowhere = PanelError::new(
        ErrorCode::LayoutSlotMismatch,
        "two components fill slot \"x\"",
    );
    assert_eq!(suggestion(Some(&spec), nowhere), None);
    // Another slot problem keeps what the check said.
    let other = PanelError::new(
        ErrorCode::LayoutSlotMismatch,
        "the layout has no slot \"x\"",
    );
    assert_eq!(suggestion(Some(&spec), other), None);
}

#[test]
fn a_layout_written_wrong_is_shown_the_form_it_takes() {
    let flat = parse_error(&with_layout("{split: horizontal, first: a, second: b}"));
    let fix = suggestion(None, flat).unwrap();
    assert!(fix.starts_with("`layout:` holds one form"), "{fix}");
    assert!(
        fix.contains("a: <slot or layout>, b: <slot or layout>"),
        "{fix}"
    );
    for (field, side) in [
        ("first", "a"),
        ("second", "b"),
        ("left", "a"),
        ("bottom", "b"),
    ] {
        let error = parse_error(&with_layout(&format!(
            "{{split: {{direction: horizontal, {field}: x}}}}"
        )));
        let fix = suggestion(None, error).unwrap();
        assert!(
            fix.contains(&format!("write `{side}:` for `{field}:`")),
            "{fix}"
        );
    }
    let children = parse_error(&with_layout(
        "{split: {direction: vertical, children: [x, y]}}",
    ));
    let fix = suggestion(None, children).unwrap();
    assert!(fix.contains("not `children`"), "{fix}");
    assert!(fix.contains("nest a split in `b`"), "{fix}");
    for (variant, direction) in [("column", "vertical"), ("row", "horizontal")] {
        let error = parse_error(&with_layout(&format!(
            "{{split: {{direction: {variant}, a: x, b: y}}}}"
        )));
        let fix = suggestion(None, error).unwrap();
        assert!(
            fix.contains(&format!("not `{variant}`: write `direction: {direction}`")),
            "{fix}"
        );
    }
    // A side that is a map with two forms in it.
    let side = parse_error(&with_layout(
        "{split: {direction: vertical, a: x, b: {tabs: [], grid: {}}}}",
    ));
    let fix = suggestion(None, side).unwrap();
    assert!(fix.starts_with("`layout:` holds one form"), "{fix}");
    // A split missing a side.
    let missing = parse_error(&with_layout("{split: {direction: vertical, a: x}}"));
    let fix = suggestion(None, missing).unwrap();
    assert!(
        fix.starts_with("each side of a split is a slot name"),
        "{fix}"
    );
    let tab = parse_error(&with_layout("{tabs: [{title: T, slot: x}]}"));
    let fix = suggestion(None, tab).unwrap();
    assert!(fix.contains("the slot goes in `content`"), "{fix}");
}

#[test]
fn a_selection_and_a_binding_written_wrong_are_shown_how_they_go() {
    let default = parse_error(
        "panel_id: p\ntitle: P\nlayout: x\nselections:\n  s: {kind: level, default: level/one}\n",
    );
    let fix = suggestion(None, default).unwrap();
    assert!(fix.contains("write `default: first`"), "{fix}");
    let binding = parse_error(
        "panel_id: p\ntitle: P\nlayout: x\ncomponents:\n  - slot: x\n    component: \
         view.table\n    bind: {part: layout}\n",
    );
    let fix = suggestion(None, binding).unwrap();
    assert!(fix.contains("`bind: {items: [kind]}`"), "{fix}");
    // A parse problem writers don't make has no fix to add.
    let other = parse_error("panel_id: p\ntitle: P\nlayout: x\nwhat: 1\n");
    assert_eq!(suggestion(None, other), None);
    // A selection read without its `$`.
    let bare = PanelError::new(
        ErrorCode::UnknownSelection,
        "slice: names a selection as $level_sel, with its $",
    )
    .actual("level_sel");
    assert_eq!(
        suggestion(None, bare.clone()).unwrap(),
        "write `slice: $level_sel`: a selection is read with its `$`"
    );
    let mut unnamed = bare;
    unnamed.actual = None;
    assert_eq!(suggestion(None, unnamed), None);
    // One never declared, with nothing near it.
    let undeclared = PanelError::new(
        ErrorCode::UnknownSelection,
        "item: names no declared selection \"picked\"",
    )
    .actual("picked");
    let fix = suggestion(None, undeclared.clone()).unwrap();
    assert!(
        fix.contains("`selections: {picked: {kind: <its kind>, default: first}}`"),
        "{fix}"
    );
    let mut unnamed = undeclared.clone();
    unnamed.actual = None;
    assert_eq!(suggestion(None, unnamed), None);
    // One near a declared one keeps the check's own suggestion.
    let near = undeclared.suggest(["pick"]);
    assert_eq!(suggestion(None, near), None);
    // Any other problem keeps what the check said.
    let unknown = PanelError::new(ErrorCode::UnknownComponent, "there is no view.tabel");
    assert_eq!(suggestion(None, unknown), None);
}

#[test]
fn a_string_with_a_colon_left_unquoted_is_told_to_quote_it() {
    let unquoted = "panel_id: p\ntitle: P\ndescription: Levels: pick one\nlayout: main\n";
    let error = parse_error(unquoted);
    let fix = suggestion(None, error.clone()).unwrap_or_else(|| panic!("{error}"));
    assert!(fix.contains("line 3"), "{fix}");
    assert!(fix.contains("double quotes"), "{fix}");
    // The panel file's own reading says it in its own words: the same fix.
    let file = polywright_core::panel::from_text(unquoted).unwrap_err();
    let error = PanelError::new(ErrorCode::ParseError, file.to_string());
    let fix = suggestion(None, error.clone()).unwrap_or_else(|| panic!("{error}"));
    assert!(fix.contains("line 3"), "{fix}");
    // Said with no line, it still says to quote it.
    let bare = PanelError::new(ErrorCode::ParseError, "mapping values are not allowed");
    let fix = suggestion(None, bare).unwrap();
    assert!(fix.starts_with("a value"), "{fix}");
}

#[test]
fn rounds_are_counted_per_panel_and_say_what_is_left() {
    let staged = tempfile::tempdir().unwrap();
    let rounds = Rounds::new(staged.path());
    let clean = json_answer();
    assert_eq!(rounds.answer("a", clean.clone(), true), clean);
    let first = rounds.answer("a", json_answer(), false);
    assert_eq!(first["rounds_left"], 2);
    assert_eq!(
        first["next"],
        "Make exactly the suggested edits, then write the panel again."
    );
    assert_eq!(rounds.answer("b", json_answer(), false)["rounds_left"], 2);
    rounds.answer("a", json_answer(), false);
    let last = rounds.answer("a", json_answer(), false);
    assert_eq!(last["rounds_left"], 0);
    assert!(last["next"].as_str().unwrap().starts_with("No rounds"));
    // What it says to submit is the answer the writer's schema takes.
    let next = last["next"].as_str().unwrap();
    assert!(
        next.contains(polywright_agents::NOT_WRITTEN_ANSWER),
        "{next}"
    );
    // Past the last, it stays at none.
    assert_eq!(rounds.answer("a", json_answer(), false)["rounds_left"], 0);
    // A count that can't be kept still answers.
    let blocked = tempfile::tempdir().unwrap();
    std::fs::write(blocked.path().join(ROUNDS_DIR), "x").unwrap();
    let rounds = Rounds::new(blocked.path());
    assert_eq!(rounds.answer("a", json_answer(), false)["rounds_left"], 2);
    assert_eq!(rounds.answer("a", json_answer(), false)["rounds_left"], 2);
}

/// A check's answer with one problem.
fn json_answer() -> Value {
    serde_json::json!({"errors": [{"code": "ParseError", "message": "m"}]})
}
