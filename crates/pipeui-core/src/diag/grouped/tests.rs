//! Reports grouped by root cause, from the problems real panel builders'
//! panels had.

use super::*;

/// A diagnostic, with `hint` when there is one.
fn diag(code: Code, pointer: &str, message: &str, hint: Option<&str>) -> Diagnostic {
    let diagnostic = Diagnostic::new(code, pointer, message);
    match hint {
        Some(hint) => diagnostic.with_hint(hint),
        None => diagnostic,
    }
}

/// A report of `errors`, and `warnings`.
fn report(errors: Vec<Diagnostic>, warnings: Vec<Diagnostic>) -> Report {
    Report {
        errors,
        warnings,
        omitted: 0,
    }
}

/// The id rule's message for `name`.
fn not_an_id(name: &str) -> String {
    format!("{name:?} is not an id: {ID_RULE}")
}

/// A port reference's message for `name`, its `what` (node or port).
fn ref_not_an_id(reference: &str, what: &str, name: &str) -> String {
    format!("{reference:?} has the {what} {name:?}, which is not an id: {ID_RULE}")
}

#[test]
fn a_renamed_schema_is_said_once_with_every_place_and_what_schemas_has() {
    // A builder renamed the schema key "checklist" to "steps" in one place.
    let at = [
        "/transforms/add-item/in/items",
        "/transforms/add-item/out/items",
        "/transforms/clear-done/in/items",
        "/sources/checklist-state/schema",
    ];
    let hint =
        "schemas defines only \"steps\": name that here, or rename that key to \"checklist\"";
    let errors = at
        .iter()
        .map(|at| {
            let message = "there is no schema \"checklist\" in schemas";
            diag(Code::UnknownSchema, at, message, Some(hint))
        })
        .collect();
    assert_eq!(
        report(errors, Vec::new()).grouped().to_string(),
        format!(
            "error[unknown-schema] there is no schema \"checklist\" in schemas (4 places) hint: \
             {hint}\n  at /transforms/add-item/in/items, /transforms/add-item/out/items, \
             /transforms/clear-done/in/items, /sources/checklist-state/schema"
        )
    );
}

#[test]
fn camel_case_ids_are_one_group_a_line_per_name_with_a_valid_id() {
    let errors = vec![
        diag(
            Code::BadPortRef,
            "/pipes/21/to",
            &ref_not_an_id("tilesSel.value", "node", "tilesSel"),
            None,
        ),
        diag(
            Code::BadPortRef,
            "/pipes/31/from",
            &ref_not_an_id("refs-labels.castOptions", "port", "castOptions"),
            None,
        ),
        diag(
            Code::BadPortRef,
            "/pipes/34/from",
            &ref_not_an_id("tilesSel.value", "node", "tilesSel"),
            None,
        ),
        diag(
            Code::BadId,
            "/transforms/refs-labels/out/castOptions",
            &not_an_id("castOptions"),
            None,
        ),
        diag(
            Code::BadId,
            "/ui/children/3/id",
            &not_an_id("tilesSel"),
            None,
        ),
        diag(Code::BadId, "/ui/children/4/id", &not_an_id("_"), None),
    ];
    assert_eq!(
        report(errors, Vec::new()).grouped().to_string(),
        format!(
            "error[bad-id] 3 names are not ids ({ID_RULE}): rename each everywhere it is used, \
             in the code and tests of a transform whose port it names too\n  \
             \"tilesSel\" -> \"tiles-sel\" (3 places): /pipes/21/to, /pipes/34/from, \
             /ui/children/3/id\n  \
             \"castOptions\" -> \"cast-options\" (2 places): /pipes/31/from, \
             /transforms/refs-labels/out/castOptions\n  \
             \"_\": /ui/children/4/id"
        )
    );
}

#[test]
fn one_bad_id_reads_as_its_own_line() {
    let one = diag(Code::BadId, "/ui/id", &not_an_id("tilesSel"), None);
    let line = format!("error{one}");
    assert_eq!(report(vec![one], Vec::new()).grouped().to_string(), line);
}

#[test]
fn a_sink_sharing_a_buttons_id_is_named_as_the_cause_of_its_pipes() {
    // A builder gave the dispatch sinks its buttons' ids: every pipe meant
    // for a sink then named a port the button lacks.
    let hint = "every element id, source, transform, command and sink needs its own id";
    let accepts = "it accepts busy, label, disabled, enabled";
    let errors = vec![
        diag(
            Code::DuplicateId,
            "/sinks/build",
            "the id \"build\" is already used at /ui/children/0/children/2",
            Some(hint),
        ),
        diag(
            Code::DuplicateId,
            "/sinks/remake",
            "the id \"remake\" is already used at /ui/children/0/children/3",
            Some(hint),
        ),
        diag(
            Code::UnknownPort,
            "/pipes/62/to",
            &format!("build has no port \"dispatch\" it accepts; {accepts}"),
            None,
        ),
        diag(
            Code::UnknownPort,
            "/pipes/70/from",
            "build has no port \"started\" it emits; it emits click",
            None,
        ),
        diag(
            Code::UnknownPort,
            "/pipes/72/from",
            "build has no port \"error\" it emits; it emits click",
            None,
        ),
        diag(
            Code::UnknownPort,
            "/pipes/64/to",
            &format!("remake has no port \"dispatch\" it accepts; {accepts}"),
            None,
        ),
    ];
    let warnings = vec![diag(
        Code::Unused,
        "/transforms/again",
        "nothing reads again's output",
        None,
    )];
    let cause = |id: &str| format!("hint: {id:?} {DUPLICATE_CAUSE}");
    assert_eq!(
        report(errors, warnings).grouped().to_string(),
        format!(
            "error[duplicate-id] 2 ids are used twice, and every node needs its own: rename \
             one of each, and point the pipes meant for it at the new id\n  \
             \"build\": /ui/children/0/children/2 and /sinks/build\n  \
             \"remake\": /ui/children/0/children/3 and /sinks/remake\n\
             error[unknown-port] build has none of the ports 3 pipes name {}\n  \
             {accepts}, not \"dispatch\" (/pipes/62/to)\n  \
             it emits click, not \"started\" (/pipes/70/from), \"error\" (/pipes/72/from)\n\
             error[unknown-port] remake has none of the ports 1 pipe names {}\n  \
             {accepts}, not \"dispatch\" (/pipes/64/to)\n\
             warning[unused] /transforms/again: nothing reads again's output",
            cause("build"),
            cause("remake"),
        )
    );
}

#[test]
fn one_id_used_twice_says_both_places() {
    let errors = vec![diag(
        Code::DuplicateId,
        "/sinks/build",
        "the id \"build\" is already used at /ui/children/2",
        None,
    )];
    assert_eq!(
        report(errors, Vec::new()).grouped().to_string(),
        "error[duplicate-id] 1 id is used twice, and every node needs its own: rename one of \
         each, and point the pipes meant for it at the new id\n  \"build\": /ui/children/2 and \
         /sinks/build"
    );
}

#[test]
fn unknown_ports_of_a_node_say_what_it_has_once_with_any_typo_hint() {
    let errors = vec![
        diag(
            Code::UnknownPort,
            "/pipes/0/from",
            "run has no port \"clik\" it emits; it emits click",
            Some("did you mean \"click\"?"),
        ),
        diag(
            Code::UnknownPort,
            "/pipes/1/from",
            "run has no port \"pressed\" it emits; it emits click",
            None,
        ),
    ];
    assert_eq!(
        report(errors, Vec::new()).grouped().to_string(),
        "error[unknown-port] run has none of the ports 2 pipes name\n  it emits click, not \
         \"clik\" (/pipes/0/from; did you mean \"click\"?), \"pressed\" (/pipes/1/from)"
    );
    let one = diag(
        Code::UnknownPort,
        "/pipes/0/from",
        "run has no port \"pressed\" it emits; it emits click",
        None,
    );
    let line = format!("error{one}");
    assert_eq!(report(vec![one], Vec::new()).grouped().to_string(), line);
}

#[test]
fn a_hint_said_just_before_is_not_said_again() {
    // The smoke test's findings, one per button, share their hint.
    let hint = "Follow the pipes from the control";
    let errors = vec![
        diag(
            Code::BadValue,
            "/ui/0",
            "Stop never reached play",
            Some(hint),
        ),
        diag(
            Code::BadValue,
            "/ui/1",
            "Add never reached keep",
            Some(hint),
        ),
        diag(Code::BadValue, "", "the panel is empty", None),
    ];
    let mut grouped = report(errors, Vec::new());
    grouped.omitted = 2;
    assert_eq!(
        grouped.grouped().to_string(),
        format!(
            "error[bad-value] /ui/0: Stop never reached play hint: {hint}\n\
             error[bad-value] /ui/1: Add never reached keep hint: as above\n\
             error[bad-value] (document): the panel is empty\n\
             ... and 2 more errors"
        )
    );
}

#[test]
fn many_places_list_the_first_few_and_count_the_rest() {
    let errors: Vec<Diagnostic> = (0..MAX_POINTERS + 3)
        .map(|index| {
            let at = format!("/pipes/{index}/to");
            diag(Code::Cycle, &at, "these nodes feed each other", None)
        })
        .collect();
    let text = report(errors, Vec::new()).grouped().to_string();
    let shown: Vec<String> = (0..MAX_POINTERS)
        .map(|i| format!("/pipes/{i}/to"))
        .collect();
    assert_eq!(
        text,
        format!(
            "error[cycle] these nodes feed each other ({} places)\n  at {}, and 3 more",
            MAX_POINTERS + 3,
            shown.join(", ")
        )
    );
}

#[test]
fn problems_that_only_look_alike_are_grouped_by_what_they_say() {
    let rule_only = format!("not quoted is not an id: {ID_RULE}");
    let odd = [
        // The id rule, but not as an id's or a reference's message.
        diag(Code::BadId, "/a", &format!("\"x\" is odd: {ID_RULE}"), None),
        diag(Code::BadId, "/b", &rule_only, None),
        diag(Code::BadValue, "/c", &not_an_id("x"), None),
        diag(Code::BadPortRef, "/d", &rule_only, None),
        diag(
            Code::BadPortRef,
            "/e",
            &format!("\"a.b\" is odd: {ID_RULE}"),
            None,
        ),
        diag(
            Code::BadPortRef,
            "/f",
            &format!("\"a.b\" has the node x, which is not an id: {ID_RULE}"),
            None,
        ),
        diag(
            Code::BadPortRef,
            "/g",
            &format!("\"a.b\" has the node \"x\", but: {ID_RULE}"),
            None,
        ),
        // Used twice, said otherwise.
        diag(Code::DuplicateId, "/h", "two of \"x\"", None),
        diag(Code::DuplicateId, "/i", "the id x is already used", None),
        diag(Code::DuplicateId, "/j", "the id \"x\" again", None),
        // A missing port, said otherwise.
        diag(
            Code::UnknownPort,
            "/k",
            "t has no input \"x\" to fire on",
            None,
        ),
        diag(
            Code::UnknownPort,
            "/l",
            "t has no port x it emits; it emits y",
            None,
        ),
        diag(
            Code::UnknownPort,
            "/m",
            "t has no port \"x\" it emits",
            None,
        ),
    ];
    let expected: Vec<String> = odd.iter().map(|one| format!("error{one}")).collect();
    let text = report(odd.to_vec(), Vec::new()).grouped().to_string();
    assert_eq!(text, expected.join("\n"));
}

#[test]
fn a_quoted_string_is_read_with_its_escapes() {
    assert_eq!(
        quoted("\"a\\\"b\" rest"),
        Some(("a\"b".to_owned(), " rest"))
    );
    assert_eq!(quoted(""), None);
    assert_eq!(quoted("\"open"), None);
    assert_eq!(quoted("12 x"), None);
}

#[test]
fn a_valid_id_is_made_from_a_name_that_isnt_one() {
    let cases = [
        ("castOptions", Some("cast-options")),
        ("tilesSel", Some("tiles-sel")),
        ("level2Map", Some("level2-map")),
        ("HTTPServer", Some("httpserver")),
        ("my id!", Some("my-id")),
        ("9lives", Some("lives")),
        ("a--b", Some("a-b")),
        ("_", None),
        ("", None),
    ];
    for (name, id) in cases {
        assert_eq!(valid_id(name).as_deref(), id, "{name}");
    }
    let long = format!("a{}B", "b".repeat(70));
    assert_eq!(valid_id(&long), Some(format!("a{}", "b".repeat(63))));
    let dashed = format!("{}-x", "a".repeat(63));
    assert_eq!(valid_id(&dashed), Some("a".repeat(63)));
}
