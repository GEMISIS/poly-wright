//! A part longer than one request makes is designed as segments and a
//! join: told to the agent creator, checked in its design.

use polywright_context::testing::Seed;
use polywright_core::capability::limits::{Limits, note_take};
use polywright_core::clock::Timestamp;
use polywright_core::kind::KindDef;
use polywright_core::settings::UserSettings;
use polywright_core::store::StateStore;
use serde_json::json;

use super::*;
use crate::designing::By;
use crate::tests::kinds::muse;
use crate::tests::media_lands::{composer, lyria};
use crate::tests::routing::{creating, declared};
use crate::tests::support::{Rig, Unit};

/// A level kind whose music asks for 60 s, and a cover with no length.
const LEVEL: &str = r#"
id = "level"
name = "Level"
description = "A playable level."
[[parts]]
name = "music"
accepts = ["audio/*"]
description = "The level's looping theme music."
contract = "audio@1"
spec = { seconds = 60, loop = true }
[[parts]]
name = "cover"
accepts = ["image/*"]
contract = "image@1"
spec = { width = 8, height = 8 }
[[parts]]
name = "notes"
accepts = ["text/markdown"]
"#;

/// The level's music, as an agent produces it.
fn music() -> KindRef {
    KindRef {
        kind: KindId::new("level").unwrap(),
        slot: Some("music".to_owned()),
    }
}

/// A join stage that names `slot`.
fn join_stage(slot: &str) -> Value {
    json!({"name": "join", "tools": ["items__media_join"],
           "system_prompt": format!("Join the segments into the level's {slot} with items__media_join.")})
}

/// A project with the level kind, Lyria seen to make 30.8 s of music a
/// request (`short`, else nothing seen), and the composer making the
/// level's music with `graph`.
fn project(short: bool, graph: Value) -> Unit {
    let mut limits = Limits::new();
    if short {
        note_take(
            &mut limits,
            "lyria-3-clip-preview",
            (60.0, 30.8),
            Timestamp::now(),
        );
    }
    let rig = Rig::new(Vec::new()).settings(UserSettings {
        limits,
        ..UserSettings::default()
    });
    let level: KindDef = toml::from_str(LEVEL).unwrap();
    rig.store.inner.save_kind(&level).unwrap();
    let mut composer = composer();
    composer.produces = vec![music()];
    composer.graph = graph;
    rig.store.inner.save_specialist(&composer).unwrap();
    rig.backend.inner.on_models(Ok(vec![muse(), lyria()]));
    rig.unit()
}

/// The composer's graph: its compose stage, `more`, then its report, each
/// going on to the next.
fn graph(more: &[Value]) -> Value {
    let mut stages = vec![json!({"name": "compose", "tools": [],
        "model": {"models": [{"model": "lyria-3-clip-preview"}]}})];
    stages.extend(more.iter().cloned());
    stages.push(json!({"name": "report", "mode": "output", "tools": ["submit_output"]}));
    let edges: Vec<Value> = stages
        .windows(2)
        .map(|pair| {
            let (from, to) = (&pair[0]["name"], &pair[1]["name"]);
            json!({"name": format!("{}_{}", from.as_str().unwrap(), to.as_str().unwrap()),
                   "from": from, "to": to})
        })
        .collect();
    json!({"entry": "compose", "stages": stages, "edges": edges})
}

#[test]
fn a_join_stage_calls_the_join_and_names_its_part() {
    assert!(joins(&graph(&[join_stage("music")]), "music"));
    assert!(joins(&graph(&[join_stage("MUSIC")]), "music"));
    // Another part's join, a word that only holds the name, or a stage
    // that names it but doesn't join, is none.
    assert!(!joins(&graph(&[join_stage("cover")]), "music"));
    assert!(!joins(&graph(&[join_stage("musical")]), "music"));
    let talks = json!({"name": "talk", "tools": ["read_file"], "description": "the music"});
    assert!(!joins(&graph(&[talks]), "music"));
    assert!(!joins(&json!({}), "music"));
    // A slot's name with a dash or an underscore is one word: the whole
    // name, never a part of it.
    assert!(joins(&graph(&[join_stage("bg-music")]), "bg-music"));
    assert!(joins(&graph(&[join_stage("boss_theme")]), "boss_theme"));
    assert!(!joins(&graph(&[join_stage("bg-music")]), "bg"));
    assert!(!joins(&graph(&[join_stage("bg-music")]), "music"));
    let described =
        json!({"name": "join", "tools": ["items__media_join"], "description": "Joins the music."});
    assert!(joins(&graph(&[described]), "music"));
}

#[test]
fn a_part_over_one_request_is_refused_without_a_join_and_passes_with_one() {
    let unit = project(true, graph(&[]));
    let (catalog, _) = unit.service.kinds().unwrap();
    let composer = unit.service.project_specialist("composer").unwrap();
    let issues = unit.service.segment_issues(&composer, &catalog);
    assert_eq!(issues.len(), 1, "{issues:?}");
    assert!(
        issues[0].starts_with(
            "The kind \"level\"'s music at /seconds: expected a sound of at most 30.8 s"
        ),
        "{}",
        issues[0]
    );
    assert!(
        issues[0].contains("make it in 2 segments of at most 30.8 s and join them"),
        "{}",
        issues[0]
    );
    assert!(issues[0].contains("items__media_join"), "{}", issues[0]);
    let mut joined = composer.clone();
    joined.graph = graph(&[join_stage("music")]);
    assert_eq!(
        unit.service.segment_issues(&joined, &catalog),
        Vec::<String>::new()
    );
    // Every part of the kind is held when the agent names none; a part
    // with no length, no contract, or of a kind the catalog lacks, has
    // nothing to hold.
    let mut every = composer.clone();
    every.produces = vec![KindRef {
        kind: KindId::new("level").unwrap(),
        slot: None,
    }];
    assert_eq!(unit.service.segment_issues(&every, &catalog).len(), 1);
    every.produces.push(KindRef {
        kind: KindId::new("gone").unwrap(),
        slot: None,
    });
    assert_eq!(unit.service.segment_issues(&every, &catalog).len(), 1);
    // With nothing seen short, nothing is over.
    let open = project(false, graph(&[]));
    let (catalog, _) = open.service.kinds().unwrap();
    assert!(open.service.segment_issues(&composer, &catalog).is_empty());
}

#[test]
fn the_design_check_holds_a_drafted_design_to_its_join() {
    let unit = project(true, graph(&[]));
    let args = serde_json::from_value(json!({
        "purpose": "Compose the levels' music",
        "needs": [],
        "read_only": false,
        "produces": [{"kind": "level", "slot": "music"}],
    }))
    .unwrap_or_else(|_| serde_json::from_value(creating(false, Vec::new())).unwrap());
    let design = |more: &[Value]| {
        let mut graph = graph(more);
        graph["inputs"] = json!([{"name": "task", "type": "text", "required": true, "binds": [{"region": "task"}]}]);
        declared(json!({
            "id": "composer-two",
            "name": "Composer",
            "description": "Composes the levels' music.",
            "read_only": false,
            "produces": [{"kind": "level", "slot": "music"}],
            "graph": graph,
        }))
        .to_string()
    };
    let finding = "make it in 2 segments of at most 30.8 s and join them";
    let unjoined = unit
        .service
        .drafted(&args, None, &design(&[]), By::Creator("Make level music"))
        .ok()
        .unwrap();
    assert!(
        unjoined.issues.iter().any(|issue| issue.contains(finding)),
        "{:?}",
        unjoined.issues
    );
    let with_join = unit
        .service
        .drafted(
            &args,
            None,
            &design(&[join_stage("music")]),
            By::Creator("Make level music"),
        )
        .ok()
        .unwrap();
    assert!(
        !with_join.issues.iter().any(|issue| issue.contains(finding)),
        "{:?}",
        with_join.issues
    );
}

#[test]
fn the_agent_creator_is_told_how_many_segments_each_long_part_takes() {
    let unit = project(true, graph(&[]));
    let told = unit.service.segments_text();
    assert!(
        told.contains("- level's music: 60 s asked; one request makes at most 30.8 s, so 2 segments of at most 30.8 s, joined"),
        "{told}"
    );
    assert!(told.contains("items__media_join"), "{told}");
    assert!(
        told.contains(&format!("at most {MOST_SEGMENTS} segments")),
        "{told}"
    );
    // In its models and media section.
    assert!(unit.service.resolved_models().ends_with(&told));
    // Nothing over, or kinds that can't be read, tell nothing.
    assert_eq!(project(false, graph(&[])).service.segments_text(), "");
    unit.rig.store.fail.set("load_kinds");
    assert_eq!(unit.service.segments_text(), "");
}

#[test]
fn an_agent_that_joins_a_part_is_never_refused_its_length() {
    let unit = project(true, graph(&[join_stage("music")]));
    let level = KindId::new("level").unwrap();
    assert!(unit.service.joins_for("composer", "music"));
    assert!(!unit.service.joins_for("composer", "cover"));
    assert!(!unit.service.joins_for("nobody", "music"));
    assert!(unit.service.joined_by_any(&level, "music"));
    assert!(
        !unit
            .service
            .joined_by_any(&KindId::new("other").unwrap(), "music")
    );
    let pond = polywright_core::item::ItemRecord::new(
        level.clone(),
        polywright_core::ItemId("pond-hop".to_owned()),
    );
    unit.rig.store.inner.save_item(&pond).unwrap();
    assert_eq!(
        unit.service
            .length_refusal("level/pond-hop", (Some("music"), "composer")),
        None
    );
    assert!(unit.service.subjects().stubs.is_empty());
    // Another agent with no join is still refused.
    let refused = unit
        .service
        .length_refusal("level/pond-hop", (Some("music"), "nobody"));
    assert!(refused.is_some_and(|why| why.said.contains("2 segments")));
}
