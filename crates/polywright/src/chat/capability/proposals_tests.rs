use polywright_core::capability::{CapabilityStatus, ContentNeed, Direction, ModelRoute};
use polywright_core::{CapabilityRequestId, Command, SpecialistProposalId};

use super::super::{Act, NO_REQUESTS, Requests};
use crate::fakes::{agent, specialist};

fn prop(n: &str) -> SpecialistProposalId {
    SpecialistProposalId(format!("prop_{n}"))
}

fn say(text: &str) -> Act {
    Act::Say(text.to_string())
}

/// Proposals for the Game Coder (`prop_1`) and the Level Designer
/// (`prop_2`), numbered 1 and 2.
fn two() -> Requests {
    let mut requests = Requests::default();
    requests.proposed(
        prop("1"),
        specialist("game-coder", "Game Coder"),
        Vec::new(),
    );
    requests.proposed(
        prop("2"),
        specialist("level-designer", "Level Designer"),
        Vec::new(),
    );
    requests
}

/// The Game Coder's proposal, as the chat prints it.
const GAME_CODER: &str = "\
agent proposal 1: New specialist: Game Coder (changes files), waiting for your OK
  Game Coder works on the game.
  Can: Reads files · edits files
  Consumes: nothing
  Produces: level
  Models: plan: muse-spark-1.3
          build: coder-2
  /accept 1 adds it to this project's agents; /decline 1 doesn't.
";

#[test]
fn a_proposal_reads_as_the_window_s_card_and_says_how_to_answer() {
    let mut requests = Requests::default();
    let text = requests.proposed(
        prop("1"),
        specialist("game-coder", "Game Coder"),
        Vec::new(),
    );
    assert_eq!(text, GAME_CODER);
    assert!(requests.need_user(), "it waits for the user");
    assert!(!requests.busy());
    assert_eq!(requests.list(), GAME_CODER, "/requests shows it again");
    // Shown again while it waits, it is neither printed nor numbered again.
    let again = requests.proposed(
        prop("1"),
        specialist("game-coder", "Game Coder"),
        Vec::new(),
    );
    assert_eq!(again, "");
    assert_eq!(requests.list(), GAME_CODER);
}

#[test]
fn a_read_only_design_shows_its_route_its_reason_and_its_issues() {
    let mut reviewer = specialist("reviewer", "Reviewer");
    reviewer.read_only = true;
    reviewer.graph = serde_json::json!({"entry": "read", "stages": [{"name": "read"}]});
    reviewer.route = Some(ModelRoute {
        provider: "openrouter".to_string(),
        model: "muse-1".to_string(),
    });
    reviewer.model_reason = "It reads long files.".to_string();
    reviewer.needs = vec![ContentNeed {
        mime: "model/obj".to_string(),
        direction: Direction::Read,
        why: String::new(),
        purpose: None,
    }];
    reviewer.description = String::new();
    let issues = vec!["stage read has no model".to_string()];
    let text = Requests::default().proposed(prop("1"), reviewer, issues);
    assert!(
        text.starts_with(
            "agent proposal 1: New specialist: Reviewer (read-only), waiting for your OK\n  Can: "
        ),
        "{text}"
    );
    assert!(text.contains("\n  Works with: "), "{text}");
    assert!(text.contains("\n  Model: muse-1 · OpenRouter\n"), "{text}");
    assert!(text.contains("\n  Why: It reads long files.\n"), "{text}");
    assert!(
        text.ends_with(
            "  Leviath’s check of its graph found:\n    • stage read has no model\n  /accept 1 \
             adds it to this project's agents; /decline 1 doesn't.\n"
        ),
        "{text}"
    );
}

#[test]
fn several_proposals_wait_and_each_is_answered_alone_in_any_order() {
    let mut requests = two();
    assert_eq!(
        requests.ok_hint(),
        "  Waiting for your OK: Game Coder (agent proposal 1), Level Designer (agent proposal \
         2). /accept N adds one and /decline N doesn't; /requests shows them again.\n"
    );
    // The first is accepted by its number, while the second still waits.
    assert_eq!(
        requests.accept(Some(1)),
        Act::Send(
            vec![Command::AcceptSpecialist(prop("1"))],
            "agent proposal 1: adding Game Coder.\n".to_string()
        )
    );
    assert!(requests.busy(), "saving it is under way");
    assert!(requests.need_user(), "the second still waits");
    assert_eq!(
        requests.ok_hint(),
        "  Waiting for your OK: Level Designer (agent proposal 2). /accept N adds one and \
         /decline N doesn't; /requests shows them again.\n"
    );
    assert_eq!(
        requests.accept(Some(1)),
        say("Agent proposal 1 isn't waiting for /accept.\n")
    );
    let listed = requests.list();
    assert!(
        listed.starts_with(
            "agent proposal 1: adding Game Coder; Saving it with the project…\nagent proposal \
             2: New specialist: Level Designer"
        ),
        "{listed}"
    );
    // The second is declined, with no number: the latest waiting.
    assert_eq!(
        requests.decline(None),
        Act::Send(
            vec![Command::DeclineSpecialist(prop("2"))],
            "agent proposal 2: Declined the Level Designer specialist.\n".to_string()
        )
    );
    assert!(!requests.need_user());
    assert_eq!(requests.ok_hint(), "");
    assert_eq!(
        requests.accept(None),
        say("No agent proposal is waiting for /accept.\n")
    );
    assert_eq!(
        requests.decline(Some(2)),
        say("Agent proposal 2 isn't waiting for /decline.\n")
    );
    assert_eq!(
        requests.accept(Some(9)),
        say("There is no agent proposal 9; /requests lists what is open.\n")
    );
    // A built-in agent of the same id, or a list without it, saves nothing.
    assert_eq!(requests.agents_listed(&[agent("game-coder", true)]), "");
    assert!(requests.busy());
    // Listed, the first is saved.
    assert_eq!(
        requests.agents_listed(&[agent("game-coder", false)]),
        "agent proposal 1: Added Game Coder to this project’s agents.\n"
    );
    assert!(!requests.busy());
    assert_eq!(requests.agents_listed(&[agent("game-coder", false)]), "");
    assert_eq!(requests.list(), NO_REQUESTS);
}

#[test]
fn proposals_and_model_requests_share_one_count_and_the_latest_answers() {
    let mut requests = Requests::default();
    let request = CapabilityRequestId("cap_1".to_string());
    let mesh = vec![ContentNeed {
        mime: "model/obj".to_string(),
        direction: Direction::Read,
        why: String::new(),
        purpose: None,
    }];
    requests.needed(
        request.clone(),
        "Mesh checker".to_string(),
        mesh,
        CapabilityStatus::Unknown,
    );
    let text = requests.proposed(
        prop("1"),
        specialist("game-coder", "Game Coder"),
        Vec::new(),
    );
    assert!(text.starts_with("agent proposal 2: "), "{text}");
    let text = requests.proposed(
        prop("2"),
        specialist("sprites", "Sprite Artist"),
        Vec::new(),
    );
    assert!(text.starts_with("agent proposal 3: "), "{text}");
    let listed = requests.list();
    let first = listed.find("model request 1").unwrap();
    assert!(first < listed.find("agent proposal 2").unwrap(), "{listed}");

    // /dismiss takes the latest of either: proposal 3, declined.
    assert_eq!(
        requests.dismiss(None),
        Act::Send(
            vec![Command::DeclineSpecialist(prop("2"))],
            "agent proposal 3: Declined the Sprite Artist specialist.\n".to_string()
        )
    );
    // A number names either kind.
    assert_eq!(
        requests.dismiss(Some(1)),
        Act::Send(
            vec![Command::DismissCapability(request)],
            "model request 1 dismissed.\n".to_string()
        )
    );
    assert_eq!(
        requests.decline(Some(2)),
        Act::Send(
            vec![Command::DeclineSpecialist(prop("1"))],
            "agent proposal 2: Declined the Game Coder specialist.\n".to_string()
        )
    );
    assert_eq!(
        requests.dismiss(Some(3)),
        say("Agent proposal 3 isn't waiting for /dismiss.\n")
    );
    assert_eq!(
        requests.decline(None),
        say("No model request is waiting for /decline.\n")
    );
}

#[test]
fn a_refused_accept_waits_again_and_a_refused_decline_stays_declined() {
    // The service keeps a proposal whose save failed, and setting up still
    // waits on it: the chat must not call it closed.
    let mut requests = two();
    assert_eq!(requests.proposal_refused(&prop("9")), "", "not one of ours");
    assert_eq!(
        requests.proposal_refused(&prop("1")),
        "",
        "not answered yet"
    );
    let _ = requests.accept(Some(1));
    let back = "agent proposal 1 (Game Coder) wasn't added, and waits for your OK again: \
                /accept 1 tries again; /decline 1 drops it.\n";
    assert_eq!(requests.proposal_refused(&prop("1")), back);
    assert!(!requests.busy(), "nothing is being saved any more");
    assert!(requests.need_user());
    assert_eq!(
        requests.accept(Some(1)),
        Act::Send(
            vec![Command::AcceptSpecialist(prop("1"))],
            "agent proposal 1: adding Game Coder.\n".to_string()
        )
    );
    // Listed early (a redesign keeps its id), then refused: waiting again.
    let _ = requests.agents_listed(&[agent("game-coder", false)]);
    assert_eq!(requests.proposal_refused(&prop("1")), back);
    // A refused decline: the service had nothing to decline.
    let _ = requests.decline(Some(2));
    assert_eq!(
        requests.proposal_refused(&prop("2")),
        "agent proposal 2 (Level Designer) had nothing left to decline; it stays declined.\n"
    );
    assert_eq!(
        requests.accept(Some(2)),
        say("Agent proposal 2 isn't waiting for /accept.\n")
    );
}

#[test]
fn a_known_proposal_is_never_shown_or_reset_again() {
    // The service shows a waiting proposal again each time the conversation
    // opens: one being added must stay being added.
    let mut requests = two();
    let _ = requests.accept(Some(1));
    let again = requests.proposed(
        prop("1"),
        specialist("game-coder", "Game Coder"),
        Vec::new(),
    );
    assert_eq!(again, "");
    assert!(requests.busy(), "still being added");
    assert_eq!(
        requests.agents_listed(&[agent("game-coder", false)]),
        "agent proposal 1: Added Game Coder to this project’s agents.\n"
    );
    let _ = requests.decline(Some(2));
    for n in ["1", "2"] {
        let again = requests.proposed(prop(n), specialist("x", "X"), Vec::new());
        assert_eq!(again, "", "proposal {n}");
    }
    assert_eq!(requests.list(), NO_REQUESTS);
}
