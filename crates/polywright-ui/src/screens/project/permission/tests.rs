//! The permission dialog's state and words; the dialog itself is driven
//! through the app in `app/tests/permissions.rs`.

use polywright_core::specialist::AgentSummary;

use super::*;

fn ids(ids: &[&str]) -> Vec<String> {
    ids.iter().map(|id| id.to_string()).collect()
}

#[test]
fn a_new_request_opens_the_dialog_on_it_and_only_once() {
    let mut state = PermissionUi::default();
    state.sync(&ids(&["i1"]));
    assert!(state.open);
    assert_eq!(state.shown.as_deref(), Some("i1"));

    state.open = false;
    state.sync(&ids(&["i1"]));
    assert!(!state.open, "dismissed, and nothing new");
    assert_eq!(state.shown.as_deref(), Some("i1"));

    state.sync(&ids(&["i1", "i2"]));
    assert!(state.open, "a new request opens it again");
    assert_eq!(state.shown.as_deref(), Some("i2"), "on the new request");

    state.sync(&ids(&["i1", "i2", "i3"]));
    assert_eq!(
        state.shown.as_deref(),
        Some("i2"),
        "an open dialog stays where the user is"
    );
}

#[test]
fn an_answered_request_gives_way_to_the_next_and_the_last_closes_it() {
    let mut state = PermissionUi::default();
    state.sync(&ids(&["i1", "i2"]));
    state.telling.insert("i1".to_string());
    state.notes.insert("i1".to_string(), "no".to_string());
    state.answered.insert("i1".to_string(), false);
    state.sync(&ids(&["i2"]));
    assert_eq!(state.shown.as_deref(), Some("i2"));
    assert!(state.telling.is_empty());
    assert!(state.notes.is_empty());
    assert!(state.answered.is_empty());
    state.sync(&[]);
    assert!(!state.open);
    assert_eq!(state.shown, None);
}

#[test]
fn review_opens_the_dialog_where_asked_or_where_it_was() {
    let mut state = PermissionUi::default();
    state.sync(&ids(&["i1", "i2"]));
    state.open = false;
    state.review(None);
    assert!(state.open);
    assert_eq!(state.shown.as_deref(), Some("i1"));
    state.review(Some("i2"));
    assert_eq!(state.shown.as_deref(), Some("i2"));
}

fn summary(id: &str, name: &str) -> AgentSummary {
    AgentSummary {
        id: id.to_string(),
        name: name.to_string(),
        description: String::new(),
        built_in: false,
        read_only: false,
        needs: Vec::new(),
        route: None,
        status: None,
        stages: Vec::new(),
        installed: None,
    }
}

#[test]
fn agents_are_named_as_people_say_them() {
    let agents = [summary("mesh-checker", "Mesh checker")];
    assert_eq!(agent_name("mesh-checker", Some(&agents)), "Mesh checker");
    assert_eq!(agent_name("scaffolder", Some(&agents)), "Scaffolder");
    assert_eq!(agent_name("release_notes", None), "Release notes");
    assert_eq!(agent_name(" - ", None), "An agent");
}

#[test]
fn who_asks_names_the_task_when_it_is_known() {
    assert_eq!(
        who("Coder", Some("Add a footer"), "Northstar"),
        "Coder is working on “Add a footer” in Northstar."
    );
    assert_eq!(
        who("An agent", None, "Northstar"),
        "An agent is working in Northstar."
    );
}

#[test]
fn a_short_window_takes_from_the_command_before_the_body_scrolls() {
    let fit = Fit {
        chrome: 250.0,
        rest: 200.0,
    };
    // A tall window: the body may be as tall as it likes, the command too.
    assert_eq!(fit.room(800.0), 800.0 - 250.0 - 2.0 * EDGE);
    assert_eq!(fit.code(fit.room(800.0)), CODE_HEIGHT);
    // A shorter one: the command gives up what the rest needs.
    assert_eq!(fit.code(300.0), 100.0);
    // Shorter still: the command keeps a few lines, and the body scrolls.
    assert_eq!(fit.code(220.0), CODE_MIN);
    // However short the window, the body keeps some room.
    assert_eq!(fit.room(200.0), MIN_BODY);
}

#[test]
fn a_measure_within_half_a_point_is_settled() {
    let fit = Fit {
        chrome: 250.0,
        rest: 200.0,
    };
    assert!(fit.settled(Fit {
        chrome: 250.3,
        rest: 199.8,
    }));
    assert!(!fit.settled(Fit { rest: 210.0, ..fit }));
    assert!(!fit.settled(Fit {
        chrome: 240.0,
        ..fit
    }));
}
