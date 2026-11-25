//! Agents as transforms of the project's kinds, end to end: a dispatch that
//! hands items and fills one, its run's files landing as an item that
//! History can undo, the routing rule that keeps formats Muse can't handle
//! away from it, and the agent creator's designs over kinds.

use polywright_backend::tools::{CheckCapabilityArgs, DISPATCH_SPECIALIST};
use polywright_core::ConversationId;
use polywright_core::capability::{ContentNeed, Direction};
use polywright_core::conversation::MessageContent;
use polywright_core::store::StateStore;
use serde_json::json;

use super::kinds::*;
use super::support::*;
use crate::capabilities::{NO_SPECIALIST_CAN, named_models, uncovered};
use crate::specialists::describe_kinds;

fn draws() -> ContentNeed {
    ContentNeed {
        purpose: None,
        mime: "image/png".to_string(),
        direction: Direction::Write,
        why: "it draws".to_string(),
    }
}

fn started(rig: Rig) -> Harness {
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Draw the opening shot");
    h
}

/// The result of the call `id` once the Project Agent has said `text`.
fn result(h: &mut Harness, text: &str, id: &str) -> (String, bool) {
    h.message("the reply", &|c| {
        *c == MessageContent::Text {
            text: text.to_string(),
        }
    });
    result_of(&h.requests(2)[1], id)
}

#[test]
fn a_dispatch_naming_an_item_that_isn_t_there_is_refused() {
    let args = json!({
        "specialist": "coder", "title": "t", "task": "do it", "items": ["shot/nope"]
    });
    let rig = Rig::new(vec![
        calls(vec![call("d", DISPATCH_SPECIALIST, args)]),
        reply("Started."),
    ]);
    let mut h = started(rig);
    assert_eq!(
        result(&mut h, "Started.", "d"),
        (
            "There is no item shot/nope in this project.".to_string(),
            true
        )
    );
    h.stop();
}

#[test]
fn the_models_a_graph_names_are_read_from_its_stages() {
    let graph = json!({"stages": [
        {"model": {"models": [{"model": "a"}, {"provider": "p", "model": "b"}, {"model": "a"}]}},
        {"model": {"models": [{"provider": "p"}]}},
        {"name": "no model"}
    ]});
    // By bare name: the provider a saved design names is not where it runs.
    assert_eq!(named_models(&graph), ["a", "b"]);
    let mut b = brush();
    b.provider = "p".to_string();
    b.model = "b".to_string();
    assert_eq!(uncovered(&graph, &[draws()], &[b.clone()]), vec![]);
    // Any provider's model of that name covers it; another model doesn't.
    b.provider = "q".to_string();
    assert_eq!(uncovered(&graph, &[draws()], &[b.clone()]), vec![]);
    b.model = "c".to_string();
    assert_eq!(uncovered(&graph, &[draws()], &[b]), vec![draws()]);
    assert_eq!(describe_kinds(&[]), "none named");
    assert_eq!(describe_kinds(&artist().produces), "shot (its frame)");
    assert_eq!(describe_kinds(&artist().consumes), "character");
}

#[test]
fn check_capability_says_whether_its_own_model_handles_it_and_who_else_can() {
    let rig = Rig::new(Vec::new());
    with_story(&rig);
    rig.backend.inner.on_models(Ok(vec![muse(), brush()]));
    let unit = rig.unit();
    let conversation = ConversationId("conv_1".to_string());
    let check = |needs: Vec<ContentNeed>| {
        unit.service
            .check_capability(&conversation, CheckCapabilityArgs { needs })
            .unwrap()
    };
    let sees = ContentNeed {
        purpose: None,
        mime: "image/png".to_string(),
        direction: Direction::Read,
        why: String::new(),
    };
    // Only Muse Spark is set up among the role lists' models: the Project
    // Agent runs on it.
    let seen = check(vec![sees]);
    assert!(
        seen.starts_with("muse-spark-1.3, which the Project Agent runs on, can read image/png. "),
        "{seen}"
    );
    let none = check(vec![draws()]);
    assert!(
        none.starts_with(
            "muse-spark-1.3, which the Project Agent runs on, can't write image/png (it draws), \
             so never do that step yourself or hand it to a specialist that runs on it alone. "
        ),
        "{none}"
    );
    assert!(none.contains(NO_SPECIALIST_CAN), "{none}");
    unit.rig.store.inner.save_specialist(&artist()).unwrap();
    let able = check(vec![draws()]);
    assert!(
        able.contains(
            "Dispatch a project specialist that can: Storyboard artist (\"storyboard-artist\")."
        ),
        "{able}"
    );
}

#[test]
fn check_capability_holds_each_need_alone_and_answers_a_line_for_each() {
    // Live, the Project Agent asked for a storyboard's pictures and its
    // clips in one call and was told no model could make both: they are two
    // agents' work, and no one model has to.
    let rig = Rig::new(Vec::new());
    with_story(&rig);
    rig.backend.inner.on_models(Ok(vec![muse(), brush()]));
    let unit = rig.unit();
    let conversation = ConversationId("conv_1".to_string());
    let check = |needs: Vec<ContentNeed>| {
        unit.service
            .check_capability(&conversation, CheckCapabilityArgs { needs })
            .unwrap()
    };
    let sees = ContentNeed {
        purpose: None,
        mime: "image/png".to_string(),
        direction: Direction::Read,
        why: String::new(),
    };
    let (seen, drawn) = (check(vec![sees.clone()]), check(vec![draws()]));
    let both = check(vec![sees, draws()]);
    assert_eq!(both, format!("{seen}\n{drawn}"));
    // Neither line speaks for the other: Muse reads the picture and the
    // brush draws one, though no model does both.
    assert!(seen.contains("can read image/png"), "{seen}");
    assert!(drawn.contains("can't write image/png"), "{drawn}");
    assert!(!drawn.contains("can read image/png"), "{drawn}");
}

#[test]
fn a_launch_whose_items_cannot_be_handed_does_not_start() {
    let unit = Rig::new(Vec::new()).unit();
    let launch = crate::tasks::Launch {
        args: handing("coder", &["nope"], None),
        definition: unit.rig.catalog.specialists[0].clone(),
        conversation: ConversationId("conv_1".to_string()),
        caller: None,
        scout: None,
        context: Vec::new(),
        allow: Vec::new(),
        filing: false,
        resolving: None,
    };
    let refused = unit.service.launch(launch).unwrap_err();
    assert!(refused.contains("kind/id"), "{refused}");
    assert!(unit.rig.backend.started().is_empty());
}
