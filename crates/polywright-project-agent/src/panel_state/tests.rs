//! A panel's state written back: debounced, fenced, atomic.

use std::sync::atomic::Ordering;

use polywright_core::worker::{Event, Subject};

use crate::tests::support::{Rig, Unit};

const STATE: &str = ".polywright/panels/cut/state.json";

fn unit() -> Unit {
    let unit = Rig::new(Vec::new()).unit();
    unit.service
        .state_writes
        .debounce_ms
        .store(30, Ordering::SeqCst);
    unit
}

fn save(unit: &Unit, view: &str, path: &str, text: &str) {
    unit.service
        .save_panel_state(view.to_owned(), path.to_owned(), text.to_owned());
}

#[test]
fn changes_that_come_quickly_are_written_once_as_the_last_one() {
    let unit = unit();
    let root = unit.rig.project.root.clone();
    save(&unit, "cut", STATE, r#"{"in": 1}"#);
    save(&unit, "cut", STATE, r#"{"in": 2}"#);
    save(&unit, "cut", STATE, r#"{"in": 3}"#);
    // Nothing yet: it waits for the changes to settle.
    assert!(!root.join(STATE).exists());
    let events = unit.events();
    assert!(events.is_empty(), "{events:?}");
    assert_eq!(
        std::fs::read_to_string(root.join(STATE)).unwrap(),
        r#"{"in": 3}"#
    );
    // A later change waits again, and lands.
    save(&unit, "cut", STATE, r#"{"in": 4}"#);
    unit.events();
    assert_eq!(
        std::fs::read_to_string(root.join(STATE)).unwrap(),
        r#"{"in": 4}"#
    );
}

#[test]
fn a_panel_writes_only_json_in_its_own_folder() {
    let unit = unit();
    let root = unit.rig.project.root.clone();
    save(&unit, "cut", ".polywright/panels/other/state.json", "{}");
    save(&unit, "cut", "src/app.js", "{}");
    save(&unit, "cut", STATE, "not json");
    let refused: Vec<String> = unit
        .events()
        .into_iter()
        .filter_map(|event| match event {
            Event::Refused {
                subject: Subject::View(view),
                message,
            } if view == "cut" => Some(message),
            _ => None,
        })
        .collect();
    assert_eq!(refused.len(), 3, "{refused:?}");
    assert!(refused[0].starts_with("A panel writes back only JSON in its own folder"));
    assert!(refused[2].starts_with(&format!("{STATE} wasn't written: it isn't JSON")));
    assert!(!root.join(STATE).exists());
    assert!(!root.join(".polywright/panels/other").exists());
}

#[test]
fn a_write_that_fails_says_so() {
    let unit = unit();
    let root = unit.rig.project.root.clone();
    // The panel's folder is a file, so nothing can go inside it.
    std::fs::create_dir_all(root.join(".polywright/panels")).unwrap();
    std::fs::write(root.join(".polywright/panels/cut"), "x").unwrap();
    save(&unit, "cut", STATE, "{}");
    let refused = unit
        .events()
        .into_iter()
        .any(|event| matches!(event, Event::Refused { subject: Subject::View(view), .. } if view == "cut"));
    assert!(refused);
}
