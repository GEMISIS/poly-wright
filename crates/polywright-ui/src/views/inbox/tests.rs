use egui_kittest::kittest::Queryable;
use panel_spec::slice::{Actor, Mutation, Origin};
use polywright_core::clock::Timestamp;
use polywright_core::inbox::Envelope;

use super::*;

fn entry(id: &str, target: Option<&str>, diff: &str) -> InboxEntry {
    let change = Mutation::DeleteItem {
        item: "note/a".to_owned(),
    };
    InboxEntry {
        id: id.to_owned(),
        run: "run_1".to_owned(),
        proposal: Envelope::new(change, Actor::User, Origin::System),
        target: target.map(str::to_owned),
        diff: diff.to_owned(),
        created: Timestamp::now(),
    }
}

/// Draw the Inbox of `entries` with `targets` typed, and what it sent.
fn drawn(
    entries: Option<Vec<InboxEntry>>,
    targets: &[(&str, &str)],
    press: Option<&str>,
) -> (Vec<Command>, bool) {
    let mut state = UiState::default();
    for (id, typed) in targets {
        state
            .inbox_targets
            .insert((*id).to_owned(), (*typed).to_owned());
    }
    let mut harness = crate::tests::themed(
        move |ui, (state, outbox): &mut (UiState, Vec<Command>)| {
            let mut out = Out { outbox };
            show(ui, entries.as_deref(), state, &mut out);
        },
        (state, Vec::new()),
    );
    harness.step();
    harness.step();
    let empty = harness.query_by_label("Nothing is waiting").is_some();
    if let Some(label) = press {
        harness.get_by_label(label).click();
        harness.step();
        harness.step();
    }
    (std::mem::take(&mut harness.state_mut().1), empty)
}

#[test]
fn the_inbox_waits_says_when_nothing_is_there_and_lists_entries() {
    assert!(!drawn(None, &[], None).1, "still loading");
    assert!(drawn(Some(Vec::new()), &[], None).1);
    let entries = vec![entry("a", Some("note/b"), "-a"), entry("b", None, "")];
    let (sent, empty) = drawn(Some(entries.clone()), &[], Some(&format!("{ACCEPT} a")));
    assert!(!empty);
    assert_eq!(sent, [Command::InboxAccept("a".to_owned())]);
    let (sent, _) = drawn(Some(entries.clone()), &[], Some(&format!("{REJECT} b")));
    assert_eq!(sent, [Command::InboxReject("b".to_owned())]);
    let (sent, _) = drawn(
        Some(entries),
        &[("a", " note/c ")],
        Some(&format!("{RETARGET} a")),
    );
    assert_eq!(
        sent,
        [Command::InboxRetarget {
            id: "a".to_owned(),
            target: "note/c".to_owned(),
        }]
    );
}
