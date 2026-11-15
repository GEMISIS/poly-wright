//! Feeding a run: its context spec resolved at pinned versions, its scope,
//! and the desk and tools a dispatch is given.

use polywright_context::registry::FindQuery;
use polywright_context::stage::StagedRun;
use polywright_context::testing::Seed;
use polywright_core::TaskId;
use serde_json::{Value, json};

use super::*;
use crate::tests::kinds::*;
use crate::tests::support::*;

fn unit() -> Unit {
    let rig = Rig::new(Vec::new());
    with_story(&rig);
    let mut ana = item("character/ana");
    ana.fields.insert("name".to_owned(), json!("Ana"));
    rig.store.inner.save_item(&ana).unwrap();
    rig.unit()
}

fn keys(fed: &Fed) -> Vec<&str> {
    fed.items.iter().map(|(key, _)| key.as_str()).collect()
}

#[test]
fn a_spec_feeds_the_items_it_names_once_each_at_their_versions() {
    let unit = unit();
    let store = unit.service.model();
    let spec = ContextSpec {
        ids: vec![
            "shot/opening".to_owned(),
            "shot/ghost".to_owned(),
            "not a key".to_owned(),
            "shot/opening".to_owned(),
        ],
        items: vec![ItemsQuery {
            kind: "character".to_owned(),
            filter: json!({"name": "Ana"}).as_object().cloned().unwrap(),
            limit: Some(5),
        }],
        linked: vec![
            LinkedQuery {
                item: "shot/opening".to_owned(),
                link: Some("characters".to_owned()),
            },
            LinkedQuery {
                item: "shot/opening".to_owned(),
                link: None,
            },
            LinkedQuery {
                item: "shot/ghost".to_owned(),
                link: None,
            },
        ],
        search: vec![FindQuery {
            kind: Some("attachment".to_owned()),
            ..FindQuery::default()
        }],
    };
    let fed = feed(store, &spec);
    assert_eq!(
        keys(&fed),
        [
            "shot/opening",
            "character/ana",
            "character/mira",
            "attachment/drop"
        ]
    );
    assert_eq!(fed.versions()["shot/opening"], 1);
    // Without a filter, every item of the kind.
    let all = ContextSpec {
        items: vec![ItemsQuery {
            kind: "character".to_owned(),
            ..ItemsQuery::default()
        }],
        ..ContextSpec::default()
    };
    assert_eq!(
        keys(&feed(store, &all)),
        ["character/ana", "character/mira"]
    );
    // At most so many.
    let mut many = Fed::default();
    for n in 0..MAX_FED + 3 {
        many.push(format!("shot/s{n}"), 1);
    }
    assert_eq!(many.items.len(), MAX_FED);
}

#[test]
fn a_dispatch_is_fed_what_it_names_mentions_and_consumes() {
    let mut args = handing(
        "storyboard-artist",
        &["character/mira"],
        Some("shot/opening"),
    );
    args.task = "Draw @location/dock behind them".to_owned();
    let mut artist = artist();
    artist.consumes.push(artist.consumes[0].clone());
    let spec = default_spec(&artist, &args);
    assert_eq!(
        spec.ids,
        ["character/mira", "shot/opening", "location/dock"]
    );
    assert_eq!(spec.items.len(), 1, "one query a kind");
    assert_eq!(spec.items[0].limit, Some(PER_KIND));
    let fed = Fed {
        items: vec![("character/mira".to_owned(), 1)],
    };
    let scope = run_scope(&artist, &fed);
    assert_eq!(scope.create_kinds, ["shot".to_owned()].into());
    assert_eq!(scope.mutate_items, ["character/mira".to_owned()].into());
    assert_eq!(fed_text(&fed, &["character/mira".to_owned()]), None);
    let text = fed_text(&fed, &[]).unwrap();
    assert!(text.contains("character/mira (version 1)"), "{text}");
}

fn task() -> TaskId {
    TaskId("task_5".to_owned())
}

fn desk_of(unit: &Unit) -> Option<polywright_context::stage::RunDesk> {
    StagedRun::new(&unit.service.project.root, &task().0)
        .desk()
        .unwrap()
}

#[test]
fn an_item_agent_gets_its_desk_and_the_context_tools() {
    let unit = unit();
    let args = handing("storyboard-artist", &["shot/opening"], None);
    let mut graph = artist_graph();
    let mut context = vec![(crate::items::ITEMS.to_owned(), "- shot/opening".to_owned())];
    let copy = std::path::Path::new("/copy");
    unit.service
        .give_context(&task(), (&artist(), &args), copy, &mut context, &mut graph);
    let desk = desk_of(&unit).unwrap();
    assert_eq!(desk.agent, "storyboard-artist");
    assert_eq!(desk.placement, Placement::Direct);
    assert_eq!(desk.workspace.as_deref(), Some(copy));
    assert!(desk.fed.contains_key("character/mira"));
    assert!(desk.scope.mutate_items.contains("shot/opening"));
    assert_eq!(graph["mcp_servers"][0]["name"], crate::context_mcp::SERVER);
    let tools = graph["stages"][0]["tools"].as_array().unwrap();
    assert!(tools.contains(&json!("items__propose_create")));
    assert!(
        context[0].1.contains("Also in your context"),
        "{}",
        context[0].1
    );
    // With no items named, what it makes waits for review, and the fed
    // items are a context of their own.
    let mut context = Vec::new();
    let args = handing("storyboard-artist", &[], None);
    let mut graph = artist_graph();
    unit.service
        .give_context(&task(), (&artist(), &args), copy, &mut context, &mut graph);
    assert_eq!(desk_of(&unit).unwrap().placement, Placement::Review);
    assert_eq!(context[0].0, crate::items::ITEMS);
    // A read-only one only reads.
    let mut reader = artist();
    reader.read_only = true;
    let mut graph = artist_graph();
    unit.service
        .give_context(&task(), (&reader, &args), copy, &mut Vec::new(), &mut graph);
    assert_eq!(desk_of(&unit).unwrap().scope, RunScope::default());
    let tools = graph["stages"][0]["tools"].as_array().unwrap();
    assert!(!tools.contains(&json!("items__propose_create")));
}

#[test]
fn an_agent_that_works_on_no_items_gets_nothing_and_a_bad_run_is_only_logged() {
    let unit = unit();
    let mut coder = artist();
    coder.consumes.clear();
    coder.produces.clear();
    let args = handing("coder", &[], None);
    let mut graph = artist_graph();
    unit.service.give_context(
        &task(),
        (&coder, &args),
        std::path::Path::new("/c"),
        &mut Vec::new(),
        &mut graph,
    );
    assert_eq!(desk_of(&unit), None);
    assert!(graph.get("mcp_servers").is_none());
    let mut context = Vec::new();
    // A desk that can't be written.
    let staged = polywright_context::stage::staged_dir(&unit.service.project.root);
    std::fs::create_dir_all(staged.parent().unwrap()).unwrap();
    std::fs::write(&staged, "in the way").unwrap();
    unit.service.give_context(
        &task(),
        (&artist(), &args),
        std::path::Path::new("/c"),
        &mut context,
        &mut graph,
    );
    assert!(graph.get("mcp_servers").is_none());
}

fn selection(region: Value) -> Vec<(String, String)> {
    let input = json!({"region": region, "halo": 0.25}).to_string();
    vec![(crate::panel_host::SELECTION.to_owned(), input)]
}

#[test]
fn a_selection_on_one_item_makes_a_slice_run() {
    let unit = unit();
    let rect = json!({"shape": "rect", "x": 0, "y": 0, "w": 1, "h": 1});
    let args = handing("storyboard-artist", &["character/mira"], None);
    let mut context = selection(rect.clone());
    let mut graph = artist_graph();
    let copy = std::path::Path::new("/c");
    unit.service
        .give_context(&task(), (&artist(), &args), copy, &mut context, &mut graph);
    let desk = desk_of(&unit).unwrap();
    let slice = desk.slice.unwrap();
    assert_eq!(slice.item, "character/mira");
    assert_eq!(slice.slot.as_deref(), Some("sheet"));
    assert_eq!(slice.halo, Some(0.25));
    assert_eq!(
        desk.scope.mutate_items,
        ["character/mira".to_owned()].into()
    );
    assert!(desk.scope.create_kinds.is_empty());
    let tools = graph["stages"][0]["tools"].as_array().unwrap();
    assert!(tools.contains(&json!("items__propose_replacement")));
    // No slice: two items, no selection, a selection that doesn't read, a
    // region of nothing the item has, an item that isn't there.
    let store = unit.service.model();
    let two = handing(
        "storyboard-artist",
        &["character/mira", "shot/opening"],
        None,
    );
    assert_eq!(
        unit.service.slice_of(store, &two, &selection(rect.clone())),
        None
    );
    assert_eq!(unit.service.slice_of(store, &args, &[]), None);
    let garbled = vec![(crate::panel_host::SELECTION.to_owned(), "{".to_owned())];
    assert_eq!(unit.service.slice_of(store, &args, &garbled), None);
    assert_eq!(
        unit.service.slice_of(store, &args, &selection(json!(5))),
        None
    );
    let time = json!({"shape": "time_range", "start_ms": 0, "end_ms": 1});
    assert_eq!(unit.service.slice_of(store, &args, &selection(time)), None);
    let ghost = handing("storyboard-artist", &["character/ghost"], None);
    assert_eq!(
        unit.service
            .slice_of(store, &ghost, &selection(rect.clone())),
        None
    );
    let bad = handing("storyboard-artist", &["nope"], None);
    assert_eq!(unit.service.slice_of(store, &bad, &selection(rect)), None);
}

fn scoped() -> Vec<(String, String)> {
    vec![(SCOPE.to_owned(), "Change only shot/opening.".to_owned())]
}

#[test]
fn a_fixed_context_feeds_and_scopes_its_one_item() {
    let unit = unit();
    let args = handing("storyboard-artist", &["shot/opening"], Some("shot/opening"));
    let mut context = scoped();
    let mut graph = artist_graph();
    let copy = std::path::Path::new("/c");
    unit.service
        .give_context(&task(), (&artist(), &args), copy, &mut context, &mut graph);
    let desk = desk_of(&unit).unwrap();
    assert_eq!(desk.fed.keys().collect::<Vec<_>>(), ["shot/opening"]);
    assert_eq!(desk.scope.mutate_items, ["shot/opening".to_owned()].into());
    assert!(desk.scope.create_kinds.is_empty());
    assert_eq!(context.len(), 1, "nothing else fed: {context:?}");
    // Two items, or no scope input, are not fixed.
    let two = handing(
        "storyboard-artist",
        &["shot/opening", "character/mira"],
        None,
    );
    assert_eq!(fixed_item(&two, &scoped()), None);
    assert_eq!(fixed_item(&args, &[]), None);
    assert_eq!(fixed_item(&args, &scoped()), Some("shot/opening"));
    // A read-only agent fixed to an item still only reads.
    let mut reader = artist();
    reader.read_only = true;
    unit.service
        .give_context(&task(), (&reader, &args), copy, &mut scoped(), &mut graph);
    assert_eq!(desk_of(&unit).unwrap().scope, RunScope::default());
}

#[test]
fn what_a_task_copies_from_is_fed_to_read_and_left_out_of_its_scope() {
    let unit = unit();
    let copy = std::path::Path::new("/copy");
    // The artist reads characters, so Mira and Ana are fed either way;
    // copied, Mira is no longer one the run may change.
    let args = polywright_backend::tools::DispatchArgs {
        copy: vec!["character/mira".to_owned()],
        ..handing("storyboard-artist", &["shot/opening"], None)
    };
    let mut graph = artist_graph();
    unit.service.give_context(
        &task(),
        (&artist(), &args),
        copy,
        &mut Vec::new(),
        &mut graph,
    );
    let desk = desk_of(&unit).unwrap();
    assert!(desk.fed.contains_key("character/mira"), "still read");
    assert!(!desk.scope.mutate_items.contains("character/mira"));
    assert!(desk.scope.mutate_items.contains("character/ana"));
    assert!(desk.scope.mutate_items.contains("shot/opening"));
    // Named as what the task works on too, it stays the task's to change.
    let both = polywright_backend::tools::DispatchArgs {
        copy: vec!["shot/opening".to_owned()],
        ..handing("storyboard-artist", &["shot/opening"], None)
    };
    let mut graph = artist_graph();
    unit.service.give_context(
        &task(),
        (&artist(), &both),
        copy,
        &mut Vec::new(),
        &mut graph,
    );
    assert!(
        desk_of(&unit)
            .unwrap()
            .scope
            .mutate_items
            .contains("shot/opening")
    );
    // So is the item its output fills.
    let filled = polywright_backend::tools::DispatchArgs {
        copy: vec!["shot/opening".to_owned()],
        ..handing("storyboard-artist", &[], Some("shot/opening"))
    };
    let mut graph = artist_graph();
    unit.service.give_context(
        &task(),
        (&artist(), &filled),
        copy,
        &mut Vec::new(),
        &mut graph,
    );
    assert!(
        desk_of(&unit)
            .unwrap()
            .scope
            .mutate_items
            .contains("shot/opening")
    );
}
