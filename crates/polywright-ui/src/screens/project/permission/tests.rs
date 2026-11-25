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
        models_note: None,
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
        update: None,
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

/// A dialog 250 points tall but its body, whose body is 200 but a command
/// 120 points long.
fn fit() -> Fit {
    Fit {
        chrome: 250.0,
        rest: 200.0,
        code: 120.0,
        open: 0.0,
    }
}

#[test]
fn a_short_window_takes_from_the_command_then_the_edges_then_scrolls() {
    use fit::{CODE_MIN, EDGE, EDGE_MIN, MIN_BODY};
    let fit = fit();
    // A tall window: the body may be as tall as it likes, the command too.
    let room = fit.room(800.0);
    assert_eq!(room, 800.0 - 250.0 - 2.0 * EDGE);
    assert_eq!(fit.code_room(room), CODE_HEIGHT);
    // Shorter: the command gives up what the rest needs, the edges keep
    // their gap.
    let room = fit.room(250.0 + 2.0 * EDGE + 300.0);
    assert_eq!(room, 300.0);
    assert_eq!(fit.code_room(room), 100.0);
    // Shorter still: the command is down to a few lines, so the gap to the
    // edges gives what the body still needs.
    let room = fit.room(250.0 + 2.0 * EDGE + 240.0);
    assert_eq!(room, 200.0 + CODE_MIN);
    assert_eq!(fit.code_room(room), CODE_MIN);
    // Once the gap is down to its least, the body scrolls.
    assert_eq!(fit.room(250.0 + 2.0 * EDGE_MIN + 230.0), 230.0);
    // However short the window, the body keeps some room.
    assert_eq!(fit.room(200.0), MIN_BODY);
    // A short command needs no more than its own length.
    let short = Fit { code: 20.0, ..fit };
    assert_eq!(short.room(250.0 + 2.0 * EDGE_MIN + 220.0), 220.0);
}

#[test]
fn a_measure_within_half_a_point_is_settled() {
    let fit = fit();
    assert!(fit.settled(Fit {
        chrome: 250.3,
        rest: 199.8,
        code: 120.2,
        open: 0.3,
    }));
    assert!(!fit.settled(Fit { rest: 210.0, ..fit }));
    assert!(!fit.settled(Fit {
        chrome: 240.0,
        ..fit
    }));
    assert!(!fit.settled(Fit { code: 40.0, ..fit }));
    assert!(!fit.settled(Fit { open: 60.0, ..fit }));
}

#[test]
fn the_dialog_is_placed_by_its_measure() {
    use fit::{CODE_MIN, EDGE_MIN};
    let fit = fit();
    // Room to spare: centred, the body as tall as it is.
    assert_eq!(fit.top(1000.0), (1000.0 - 250.0 - 320.0) / 2.0);
    // Details open makes it taller, up to the room it has.
    let open = Fit { open: 100.0, ..fit };
    assert_eq!(open.top(1000.0), (1000.0 - 250.0 - 420.0) / 2.0);
    // A short window: the body fills its room, the gap at its least.
    assert_eq!(
        fit.top(250.0 + 2.0 * EDGE_MIN + 200.0 + CODE_MIN - 10.0),
        EDGE_MIN
    );
    // Never above the window.
    assert_eq!(fit.top(100.0), 0.0);
}

/// What a measure holds for, for request `interaction`.
fn key(interaction: &str) -> fit::Key {
    fit::Key {
        interaction: interaction.to_string(),
        writing: false,
        confirming: false,
        answering: false,
        refused: false,
        window: vec2(900.0, 580.0),
        scale: 1.0,
    }
}

#[test]
fn a_new_request_or_window_starts_unmeasured() {
    let mut fitting = Fitting::default();
    assert_eq!(fitting.fit(&key("a")), None);
    assert!(fitting.measured(fit()));
    assert_eq!(fitting.fit(&key("a")), Some(fit()));
    assert_eq!(fitting.fit(&key("b")), None, "another request's measure");
    assert!(fitting.measured(fit()));
    let wider = fit::Key {
        window: vec2(960.0, 620.0),
        ..key("b")
    };
    assert_eq!(fitting.fit(&wider), None, "another window's measure");
}

#[test]
fn a_measure_that_keeps_changing_is_held_after_a_few_frames() {
    // At a fractional scale, rounding to pixels can make two layouts
    // measure each other: laid out by one, the dialog measures the other,
    // so each frame would be drawn twice for ever.
    let mut fitting = Fitting::default();
    let one = fit();
    let other = Fit {
        chrome: 251.0,
        ..one
    };
    let changes = (0..10)
        .filter(|_| {
            let measured = match fitting.fit(&key("a")) {
                Some(last) if last.settled(one) => other,
                _ => one,
            };
            fitting.measured(measured)
        })
        .count();
    assert_eq!(changes, 3);
    // A measure that agrees with the layout ends the streak, so a later
    // change is taken again.
    let held = fitting.fit(&key("a")).expect("measured");
    assert!(!fitting.measured(held));
    assert!(fitting.measured(Fit {
        rest: 150.0,
        ..held
    }));
}

#[test]
fn the_command_shrinks_to_its_least_and_no_further() {
    // egui keeps a scroll area 64 points tall unless told otherwise: a
    // command given less overran the body by the difference, and hid the
    // body's last row (seen at 900x580 in the gallery).
    let text = "npm run build && ".repeat(40);
    let mut harness = crate::tests::themed(
        move |ui: &mut Ui, shown: &mut (f32, f32)| {
            ui.set_width(400.0);
            *shown = code(ui, "Command", &text, "i1", fit::CODE_MIN);
        },
        (0.0, 0.0),
    );
    harness.run();
    let (shown, whole) = *harness.state();
    assert!(
        whole > fit::CODE_MIN,
        "the test's command is longer than that"
    );
    assert!(
        (shown - fit::CODE_MIN).abs() < 0.5,
        "{shown} is not its least"
    );
}
