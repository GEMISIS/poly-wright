//! Tests for what starts in a kind.

use super::*;

fn kind(text: &str) -> KindDef {
    toml::from_str(text).unwrap()
}

/// A kind whose `doors` rows need a code nothing starts, and whose
/// `size` default is under its least.
fn stuck() -> KindDef {
    kind(
        r#"
id = "room"
name = "Room"
description = "A room of a level"

[fields]
type = "object"
required = ["code"]

[fields.properties.title]
type = "string"

[fields.properties.code]
type = "string"
minLength = 3

[fields.properties.size]
type = "integer"
minimum = 8
default = 4

[fields.properties.doors]
type = "array"

[fields.properties.doors.items]
type = "object"
required = ["code"]

[fields.properties.doors.items.properties.code]
type = "string"
minLength = 3

[fields.properties.windows]
type = "array"

[fields.properties.windows.items]
type = "object"
required = ["name"]

[fields.properties.windows.items.properties.name]
type = "string"
pattern = "^[a-z][a-z0-9_]*$"
x-pattern-hint = "Use lowercase letters, digits or _, starting with a letter."
"#,
    )
}

#[test]
fn a_list_no_row_starts_for_and_a_default_that_does_not_fit_are_kept_problems() {
    let (catalog, problems) = KindCatalog::with_project(vec![stuck()]);
    assert!(catalog.get("room").is_some());
    assert!(
        problems
            .iter()
            .all(|problem| problem.kept && problem.kind == "room")
    );
    let said: Vec<&str> = problems.iter().map(|p| p.message.as_str()).collect();
    assert_eq!(said.len(), 2, "{said:?}");
    assert!(
        said[0].starts_with(
            "no row can be added to its list \"doors\": a row's \"code\" has no starting value"
        ) && said[0].ends_with("give it a \"default\" that does"),
        "{}",
        said[0]
    );
    assert!(
        said[1].starts_with("its field \"size\" has a \"default\" that does not fit: "),
        "{}",
        said[1]
    );
}

#[test]
fn a_button_s_problem_is_asked_for_by_kind_and_list() {
    let (catalog, _) = KindCatalog::with_project(vec![stuck()]);
    let why = catalog.create_problem("room").unwrap();
    assert!(
        why.starts_with("its field \"code\" has no starting value"),
        "{why}"
    );
    // Only the list no row starts for, and nothing for no such kind.
    let rows = catalog.row_problems("room");
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0].0, "doors");
    assert!(
        rows[0]
            .1
            .starts_with("a row's \"code\" has no starting value"),
        "{}",
        rows[0].1
    );
    assert_eq!(catalog.row_problems("nothing"), Vec::new());
    assert_eq!(catalog.create_problem("nothing"), None);
}

#[test]
fn the_core_kinds_and_a_kind_with_no_fields_start() {
    let bare = kind("id = \"note\"\nname = \"Note\"\ndescription = \"A note\"\n");
    // One named by a title a new item is given.
    let titled = kind(
        "id = \"memo\"\nname = \"Memo\"\ndescription = \"A memo\"\n\
         fields = { type = \"object\", properties = { title = { type = \"string\" } } }\n",
    );
    let (catalog, problems) = KindCatalog::with_project(vec![bare, titled]);
    assert_eq!(problems, Vec::new());
    assert_eq!(catalog.create_problem("note"), None);
    assert_eq!(catalog.create_problem("memo"), None);
}

#[test]
fn a_pattern_with_no_words_for_the_person_typing_is_a_kept_problem() {
    let coded = kind(
        r#"
id = "ticket"
name = "Ticket"
description = "A ticket"

[fields]
type = "object"

[fields.properties.code]
type = "string"
pattern = "^[A-Z]{3}-[0-9]{4}$"

[fields.properties.day]
type = "string"
pattern = "^[0-9]{4}-[0-9]{2}-[0-9]{2}$"
x-pattern-hint = "Use a date like 2026-01-31."
"#,
    );
    let (catalog, problems) = KindCatalog::with_project(vec![coded]);
    assert!(catalog.get("ticket").is_some());
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].kept);
    assert!(
        problems[0]
            .message
            .starts_with("its field at \"/code\" has a \"pattern\" but no \"x-pattern-hint\""),
        "{}",
        problems[0].message
    );
}
