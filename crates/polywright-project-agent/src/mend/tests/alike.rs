//! A picture that came back as one already made is sent back once
//! ([`crate::outputs::alike`]).

use super::*;
use crate::outputs::alike;

/// The knight's sprite found to be `sibling`'s again.
fn again(sibling: &str) -> Checked {
    Checked {
        findings: vec![Finding {
            file: None,
            item: knight(),
            slot: "sprite".to_owned(),
            errors: vec![alike::copied(&knight(), "sprite", &key(sibling))],
            sha256: Some("abc".to_owned()),
        }],
        sound: Vec::new(),
    }
}

#[test]
fn a_picture_that_is_a_sibling_again_is_sent_back_once_and_then_reported_in_full() {
    let unit = repairing_unit();
    let conversation = unit.service.open_conversation();
    let mut task = landed("task_0", &conversation, None);
    unit.service.mend(&mut task, again("fighter/rogue"));
    // Its agent is sent back, told which picture it drew again.
    assert_eq!(titles(&unit), ["Repair fighter/knight's sprite (1 of 3)"]);
    let request = unit.rig.store.inner.load_tasks().unwrap()[0].clone();
    assert!(
        request
            .instructions
            .contains("nearly the same picture as fighter/rogue's sprite"),
        "{request:?}"
    );
    assert!(
        request.instructions.contains(
            "draw fighter/knight's sprite again from its own fields, as another picture than \
             fighter/rogue's"
        ),
        "{request:?}"
    );
    // The repair comes back as another sibling's: a different finding, so
    // nothing stalled, and still no second repair is paid for.
    let id = sent(&unit, 0).0;
    let mut back = landed(&id, &conversation, Some(ASKED));
    unit.service.mend(&mut back, again("fighter/mage"));
    let held = unit.service.repairs().get(&knight(), "sprite").unwrap();
    assert!(held.exhausted);
    assert_eq!(held.repairs.len(), 1, "no second repair");
    let note = first_note(&back);
    assert!(
        note.ends_with(&format!(
            ": one repair was sent, and repairing stopped: {}.",
            alike::SPENT
        )),
        "{note}"
    );
    // Whoever asked is told in full: what was asked, what each attempt
    // came back as, and what can be done.
    let said = format!("{:?}", unit.events());
    for part in [
        "fighter/knight's sprite could not be made to its contract by fighter-animator",
        "What was asked:",
        "The first task (task_0) came back lacking:",
        "found nearly the same picture as fighter/rogue's sprite",
        "Repair 1 (",
        "found nearly the same picture as fighter/mage's sprite",
        "Ask for it differently: have fighter-animator make fighter/knight's sprite again",
        "Leave it: nothing more is done",
    ] {
        assert!(said.contains(part), "{part}: {said}");
    }
}
