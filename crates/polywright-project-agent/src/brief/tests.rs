//! Finding the gated media stages, their fallback edges, and the brief
//! PolyWright drafts for them.

use polywright_context::testing::Seed;
use polywright_core::item::{ItemKey, ItemRecord};
use serde_json::{Value, json};

use super::*;
use crate::tests::kinds::{handing, with_story};
use crate::tests::support::Rig;

/// A graph that plans, then draws once `brief` is written.
fn gated_graph() -> Value {
    json!({
        "stages": [
            {"name": "plan"},
            {"name": "draw", "mode": "output",
             "output": {"artifacts": [{"name": "frames", "mime_type": "image/*"}]}},
            {"name": "check"}
        ],
        "edges": [
            {"name": "draw", "from": "plan", "to": "draw",
             "gate": {"require_region_updated": "brief"}}
        ]
    })
}

fn record(text: &str) -> ItemRecord {
    let key = ItemKey::parse(text).unwrap();
    ItemRecord::new(key.kind, key.id)
}

fn plan_to_draw() -> Gated {
    Gated {
        region: "brief".to_string(),
        from: "plan".to_string(),
        to: "draw".to_string(),
    }
}

#[test]
fn an_edge_gated_on_a_region_into_an_output_stage_is_found() {
    assert_eq!(gated(&gated_graph()), [plan_to_draw()]);
}

#[test]
fn an_edge_requiring_regions_is_gated_on_each() {
    let mut graph = gated_graph();
    graph["edges"][0]["gate"] = json!({"require_regions": ["brief", "notes"]});
    let found = gated(&graph);
    let regions: Vec<&str> = found.iter().map(|edge| edge.region.as_str()).collect();
    assert_eq!(regions, ["brief", "notes"]);
}

#[test]
fn edges_without_a_region_gate_or_into_other_stages_are_not() {
    let mut graph = gated_graph();
    graph["edges"] = json!([
        {"from": "plan", "to": "draw"},
        {"from": "plan", "to": "draw", "gate": {"require_regions": [7]}},
        {"from": "draw", "to": "draw", "gate": {"require_region_updated": "brief"}},
        {"from": "plan", "to": "check", "gate": {"require_region_updated": "brief"}},
        {"to": "draw", "gate": {"require_region_updated": "brief"}},
        {"from": "plan", "gate": {"require_region_updated": "brief"}}
    ]);
    assert!(gated(&graph).is_empty());
    assert!(gated(&json!({})).is_empty());
}

#[test]
fn an_edge_into_a_report_is_no_media_stage_s_gate() {
    // Live run 10's Level Designer handed off to a report once its checks
    // were in its notes: PolyWright took the notes for a media stage's
    // brief, seeded them with its draft (so every gate on them was met
    // before any stage wrote), and added a fallback saying the media stage
    // runs on it.
    let mut graph = gated_graph();
    graph["stages"][1] = json!({"name": "draw", "mode": "output",
        "output": {"format": "markdown", "instructions": "Report."}});
    assert!(gated(&graph).is_empty());
    // A stage that routes what it makes is a media stage, artifacts or not.
    graph["stages"][1]["output_routing"] = json!({"image/*": "frames"});
    assert_eq!(gated(&graph), [plan_to_draw()]);
}

#[test]
fn a_gated_stage_falls_back_to_its_media_stage_at_its_limit() {
    let mut graph = gated_graph();
    let found = gated(&graph);
    assert!(fall_back(&mut graph, &found));
    let edges = graph["edges"].as_array().unwrap();
    assert_eq!(edges.len(), 2);
    assert_eq!(
        edges[1],
        json!({
            "name": "draw_on_seed",
            "from": "plan",
            "to": "draw",
            "when": "max_iterations",
            "hint": ON_SEED,
        })
    );
}

#[test]
fn a_stage_with_its_own_limit_edge_gets_no_second_one() {
    let mut graph = gated_graph();
    let edges = graph["edges"].as_array_mut().unwrap();
    edges.push(json!({"from": "plan", "to": "check", "when": "max_iterations"}));
    let before = graph.clone();
    assert!(!fall_back(&mut graph, &[plan_to_draw()]));
    assert_eq!(graph, before);
}

#[test]
fn a_graph_without_edges_gets_the_fallback_as_its_first() {
    let mut graph = json!({});
    fall_back(&mut graph, &[plan_to_draw()]);
    assert_eq!(graph["edges"][0]["name"], "draw_on_seed");
}

#[test]
fn an_item_line_names_it_and_lists_its_other_fields() {
    let mut shot = record("shot/opening");
    shot.fields
        .insert("title".to_string(), json!("The opening"));
    shot.fields.insert("beats".to_string(), json!(3));
    shot.fields.insert("mood".to_string(), json!("quiet"));
    assert_eq!(
        item_line(&shot),
        "shot \"The opening\"; beats: 3; mood: quiet"
    );
    // A name wins over a title, which is then just another field.
    shot.fields.insert("name".to_string(), json!("Opening"));
    assert_eq!(
        item_line(&shot),
        "shot \"Opening\"; beats: 3; mood: quiet; title: The opening"
    );
}

#[test]
fn an_item_line_without_a_name_uses_its_id() {
    let mut mira = record("character/mira");
    assert_eq!(item_line(&mira), "character mira");
    mira.fields
        .insert("name".to_string(), json!(["not", "text"]));
    assert_eq!(item_line(&mira), "character mira; name: [\"not\",\"text\"]");
}

#[test]
fn a_seed_is_the_task_what_it_is_for_and_what_to_keep_to() {
    let lines = vec![
        "- shot \"The opening\"".to_string(),
        "  - its characters: character mira".to_string(),
    ];
    let constraints = vec![
        "no text".to_string(),
        " ".to_string(),
        " square ".to_string(),
    ];
    assert_eq!(
        seed("  Draw the opening  ", &lines, &constraints),
        "Draw the opening\n\nWhat it is for:\n- shot \"The opening\"\n  - its characters: \
         character mira\n\nKeep to: no text; square"
    );
    assert_eq!(seed("Draw it", &[], &[" ".to_string()]), "Draw it");
}

#[test]
fn a_brief_the_task_already_sends_is_kept_and_items_without_records_are_skipped() {
    let unit = Rig::new(Vec::new()).unit();
    with_story(&unit.rig);
    let mut args = handing(
        "storyboard-artist",
        &["shot/opening", "shot/opening", "not an item"],
        Some("shot/closing"),
    );
    args.constraints = vec!["no text".to_string()];
    let mut graph = gated_graph();
    let mut context = vec![("brief".to_string(), "mine".to_string())];
    unit.service.seed_briefs(&args, &mut graph, &mut context);
    assert_eq!(context, [("brief".to_string(), "mine".to_string())]);
    assert_eq!(graph["edges"][1]["name"], "draw_on_seed");
    // The opening once, with Mira and its link to the dock, which has no
    // record; the closing has none either, and the text that names no item
    // is skipped.
    assert_eq!(
        unit.service.brief_lines(&args),
        [
            "- shot \"The opening\"",
            "  - its characters: character mira",
            "  - its location: location/dock, which has no record"
        ]
    );
    let mut fresh = Vec::new();
    unit.service
        .seed_briefs(&args, &mut gated_graph(), &mut fresh);
    assert!(fresh[0].1.ends_with("Keep to: no text"), "{}", fresh[0].1);
}

#[test]
fn an_item_s_links_are_said_as_they_are_the_empty_ones_included() {
    // Live, "Draft the map" was told to use the level's linked monsters
    // while none was linked: an empty link the dispatch never said read
    // as a missing input, and the agent failed its own map over it.
    let unit = Rig::new(Vec::new()).unit();
    with_story(&unit.rig);
    let store = &unit.rig.store.inner;
    store.save_item(&record("shot/closing")).unwrap();
    let args = handing("storyboard-artist", &[], Some("shot/closing"));
    assert_eq!(
        unit.service.brief_lines(&args),
        [
            "- shot closing",
            "  - its characters: none linked",
            "  - its location: none linked"
        ]
    );
}
