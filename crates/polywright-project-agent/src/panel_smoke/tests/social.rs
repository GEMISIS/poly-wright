//! The Social Posts panel a live run built, copied as it was saved: beside
//! its Generate buttons, the selection's open `item` was piped straight to
//! both dispatch sinks, so every load of the panel and every refresh of
//! its posts started the image and video agents, paid runs no one asked
//! for. The check refuses those pipes; the saved panel still loads, with
//! them as its problems, and nothing it does starts an agent until a
//! button is pressed.

use pipeui_core::{Code, compile};
use polywright_core::kind::KindDef;
use polywright_core::pipe_catalog::catalog;
use polywright_core::pipe_status::AgentState;

use super::super::world::samples;
use super::super::*;
use super::{broken, runner};
use crate::panel_assets::FolderAssets;

/// The fixture's directory.
fn social() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/panel_smoke/fixtures/social")
}

/// Samples of the campaign's kinds, with both of its agents ready.
fn world() -> World {
    let items = ["social_post", "flight_deal", "brand_asset"]
        .iter()
        .map(|id| {
            let text = std::fs::read_to_string(social().join(format!("kinds/{id}.yaml"))).unwrap();
            let kind: KindDef = panel_spec::yaml::from_yaml(&text).unwrap();
            (id.to_string(), samples(&kind))
        })
        .collect();
    let agents = ["campaign-image-maker", "campaign-video-maker"]
        .iter()
        .map(|agent| ((*agent).to_owned(), AgentState::Ready))
        .collect();
    World::new(items, Some(agents), Arc::new(|_| None))
}

/// The panel's document and assets.
fn saved() -> (Value, FolderAssets) {
    let text = std::fs::read_to_string(social().join("panels/social-posts.json")).unwrap();
    let assets = FolderAssets {
        dir: social().join("panels/social-posts"),
    };
    (serde_json::from_str(&text).unwrap(), assets)
}

/// Whether `fired` started either agent.
fn dispatched(fired: &Fired) -> Vec<String> {
    let started = fired.acts.iter().map(|(node, _)| node.clone());
    started
        .filter(|node| node.starts_with("posts-gen-"))
        .collect()
}

#[test]
fn the_check_refuses_the_pipes_that_start_the_agents_on_their_own() {
    let (doc, assets) = saved();
    let report = pipeui_core::check(&doc, &catalog(), &assets, Some(runner()));
    let refused: Vec<(&str, &str)> = report
        .errors
        .iter()
        .filter(|error| error.code == Code::NotByUser)
        .map(|error| (error.pointer.as_str(), error.message.as_str()))
        .collect();
    assert_eq!(
        refused,
        [
            (
                "/pipes/23",
                "posts-open.item would set off \"Generate post image\" (posts-gen-image.dispatch) \
                 on its own, whenever posts-items (items) loads or changes: only what the user \
                 does may reach posts-gen-image.dispatch"
            ),
            (
                "/pipes/24",
                "posts-open.item would set off \"Generate post video\" (posts-gen-video.dispatch) \
                 on its own, whenever posts-items (items) loads or changes: only what the user \
                 does may reach posts-gen-video.dispatch"
            ),
        ]
    );
    // The saved panel still compiles, so it loads with them as its
    // problems, for the user or a repair to fix; its file is left as it is.
    let compiled = compile(&doc, &catalog(), &assets).unwrap();
    let problems = compiled.warnings.warnings.iter();
    let problems: Vec<&str> = problems
        .filter(|warning| warning.code == Code::NotByUser)
        .map(|warning| warning.pointer.as_str())
        .collect();
    assert_eq!(problems, ["/pipes/23", "/pipes/24"]);
}

#[test]
fn loading_and_refreshing_the_panel_never_starts_an_agent() {
    let (doc, assets) = saved();
    let compiled = compile(&doc, &catalog(), &assets).unwrap();
    let world = world();
    let mut run = Run::new(&compiled, &assets, runner(), &world);
    run.refresh();
    let opened = std::mem::take(&mut run.fired);
    assert_eq!(dispatched(&opened), Vec::<String>::new());
    // The engine stopped each sink once, and said so.
    let stopped: Vec<&str> = run.alone.iter().map(|(at, _)| at.as_str()).collect();
    assert_eq!(
        stopped,
        ["/sinks/posts-gen-image", "/sinks/posts-gen-video"]
    );
    assert!(
        run.alone[1]
            .1
            .starts_with("This panel tried to set off \"Generate post video\""),
        "{:?}",
        run.alone
    );
    // Picking a post starts nothing either; Generate video does.
    let list = Control {
        id: "posts-list".to_owned(),
        kind: "table".to_owned(),
        label: "Social Post".to_owned(),
        at: String::new(),
        starts_disabled: false,
    };
    let picked = run.event_of(&list, Pick::Last).unwrap();
    assert_eq!(dispatched(&run.use_control(picked)), Vec::<String>::new());
    let button = Control {
        id: "posts-gen-video-button".to_owned(),
        kind: "button".to_owned(),
        ..list
    };
    let pressed = run.act_event(&button);
    assert_eq!(dispatched(&run.use_control(pressed)), ["posts-gen-video"]);
}

#[test]
fn the_smoke_test_says_the_panel_acts_on_its_own() {
    let (doc, assets) = saved();
    let compiled = compile(&doc, &catalog(), &assets).unwrap();
    let smoke = smoke(&compiled, &assets, runner(), &world());
    let alone = broken(&smoke, Rule::OnItsOwn);
    assert_eq!(alone.len(), 2, "{alone:#?}");
    assert!(
        alone[0].starts_with("/sinks/posts-gen-image smoke test: acts on its own: This panel"),
        "{alone:#?}"
    );
    let hint = smoke.report.errors.iter().find_map(|error| {
        let ours = error.message.starts_with(Rule::OnItsOwn.word());
        ours.then(|| error.hint.clone()).flatten()
    });
    assert!(hint.unwrap().contains("generate block"));
    // The engine's stops are said once, under this rule alone.
    assert!(
        broken(&smoke, Rule::Engine)
            .iter()
            .all(|error| !error.contains("on its own")),
        "{:?}",
        smoke.report
    );
}
