use super::super::NO_REQUESTS;
use super::*;
use crate::fakes::{specialist, workspace_with};

fn say(text: &str) -> Act {
    Act::Say(text.to_string())
}

/// The "Releases" panel, proposed, as the chat prints it.
const FIRST: &str = "\
proposed panel 1: Releases (The Project Agent proposed this panel.)
  Tracks what ships when.
  /accept 1: Keep it; /decline 1: Remove.
";

fn proposed() -> WorkspaceManifest {
    workspace_with(&[
        ("board", "Board", "", true),
        ("releases", "Releases", "Tracks what ships when.", false),
    ])
}

#[test]
fn a_proposed_panel_prints_once_by_name_and_what_it_is_for() {
    let mut requests = Requests::default();
    assert_eq!(requests.workspace(&proposed()), FIRST);
    assert_eq!(requests.workspace(&proposed()), "", "a repeat");
    assert_eq!(requests.also_waiting(), ["proposed panel 1 (Releases)"]);
    assert!(
        !requests.holds_setup(),
        "a proposed panel holds setting up back for nothing"
    );
    assert_eq!(requests.list(), FIRST);
    // One without a description says only its name.
    let more = workspace_with(&[
        ("releases", "Releases", "Tracks what ships when.", false),
        ("notes", "Notes", " ", false),
    ]);
    assert_eq!(
        requests.workspace(&more),
        "proposed panel 2: Notes (The Project Agent proposed this panel.)\n  /accept 2: Keep it; \
         /decline 2: Remove.\n"
    );
}

#[test]
fn accept_keeps_it_and_decline_removes_it_as_the_banner_does() {
    let mut requests = Requests::default();
    requests.workspace(&workspace_with(&[
        ("releases", "Releases", "", false),
        ("notes", "Notes", "", false),
    ]));
    // Without a number, the latest.
    assert_eq!(
        requests.accept(None),
        Act::Send(
            vec![Command::AcceptView("notes".to_string())],
            "proposed panel 2: Keep it.\n".to_string()
        )
    );
    assert!(requests.busy());
    assert_eq!(
        requests.accept(Some(2)),
        say("Proposed panel 2 isn't waiting for /accept.\n")
    );
    // Removing takes the panel's number: a bare /decline never removes
    // one, and says which number does.
    assert_eq!(
        requests.decline(None),
        say("No model request is waiting for /decline.\nProposed panel 1 takes /decline 1.\n")
    );
    assert_eq!(
        requests.dismiss(None),
        say("No model request is waiting for /dismiss.\nProposed panel 1 takes /dismiss 1.\n")
    );
    assert_eq!(
        requests.decline(Some(1)),
        Act::Send(
            vec![Command::RemoveView("releases".to_string())],
            "proposed panel 1: Remove.\n".to_string()
        )
    );
    // A workspace sent for another reason, still showing both proposed,
    // changes nothing.
    let unrelated = workspace_with(&[
        ("releases", "Releases", "", false),
        ("notes", "Notes", "", false),
    ]);
    assert_eq!(requests.workspace(&unrelated), "");
    assert!(requests.busy());
    // The answers: one kept, one removed.
    assert_eq!(
        requests.workspace(&workspace_with(&[("notes", "Notes", "", true)])),
        ""
    );
    assert!(!requests.busy());
    assert_eq!(requests.list(), NO_REQUESTS);
}

#[test]
fn only_its_own_refusal_puts_a_panel_back() {
    let mut requests = Requests::default();
    requests.workspace(&proposed());
    assert_eq!(
        requests.view_refused("releases"),
        "",
        "nothing was under way"
    );
    assert_eq!(requests.view_refused("board"), "", "never proposed");
    let _ = requests.dismiss(Some(1));
    assert_eq!(
        requests.view_refused("releases"),
        "proposed panel 1 waits for you again: /accept 1: Keep it; /decline 1: Remove.\n"
    );
    assert!(!requests.busy());
}

#[test]
fn a_panel_no_longer_proposed_stops_being_offered_and_keeps_its_number() {
    let mut requests = Requests::default();
    requests.workspace(&proposed());
    let kept = workspace_with(&[("releases", "Releases", "", true)]);
    assert_eq!(
        requests.workspace(&kept),
        "proposed panel 1 no longer waits for you.\n"
    );
    assert!(requests.also_waiting().is_empty());
    let back = requests.workspace(&proposed());
    assert!(
        back.starts_with("proposed panel 1 waits for you again: Releases"),
        "{back}"
    );
}

#[test]
fn a_bare_dismiss_never_removes_a_newer_panel() {
    let mut requests = Requests::default();
    let request = polywright_core::CapabilityRequestId("cap_1".to_string());
    requests.needed(
        request.clone(),
        String::new(),
        Vec::new(),
        polywright_core::capability::CapabilityStatus::Unknown,
    );
    requests.workspace(&proposed());
    // The panel is newer, but a bare /dismiss is the model request's.
    assert_eq!(
        requests.dismiss(None),
        Act::Send(
            vec![Command::DismissCapability(request)],
            "model request 1 dismissed.\n".to_string()
        )
    );
    assert_eq!(requests.also_waiting(), ["proposed panel 2 (Releases)"]);
    requests.proposed(
        polywright_core::SpecialistProposalId("prop_1".to_string()),
        specialist("writer", "Writer"),
        Vec::new(),
    );
    assert_eq!(
        requests.decline(None),
        Act::Send(
            vec![Command::DeclineSpecialist(
                polywright_core::SpecialistProposalId("prop_1".to_string())
            )],
            "agent proposal 3: Declined the Writer specialist.\n".to_string()
        )
    );
    assert_eq!(
        requests.dismiss(Some(2)),
        Act::Send(
            vec![Command::RemoveView("releases".to_string())],
            "proposed panel 2: Remove.\n".to_string()
        )
    );
}

#[test]
fn a_panel_gone_before_its_answer_is_dropped_and_its_refusal_says_only_that() {
    let mut requests = Requests::default();
    requests.workspace(&proposed());
    let _ = requests.decline(Some(1));
    // The service sends the workspace as it stands first: the panel gone,
    // so the refusal that follows puts nothing back.
    assert_eq!(
        requests.workspace(&workspace_with(&[("board", "Board", "", true)])),
        ""
    );
    assert_eq!(requests.view_refused("releases"), "");
    assert!(requests.also_waiting().is_empty());
}
