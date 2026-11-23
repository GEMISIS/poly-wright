//! A file region nothing fills is a problem of the design.

use polywright_core::kind::KindCatalog;
use serde_json::json;

use super::*;
use crate::tests::kinds::story_kinds;

#[test]
fn a_file_region_no_kind_routing_or_input_fills_is_named() {
    let kinds = KindCatalog::with_project(story_kinds()).0;
    let graph = json!({
        "inputs": [{"name": "plate"}, {"type": "text"}],
        "layout": {"regions": [
            {"name": "task"},
            {"name": "character", "accepts": ["image/*"]},
            {"name": "attachments", "accepts": ["image/*"]},
            {"name": "made", "accepts": ["video/*"]},
            {"name": "drawn", "accepts": ["image/*"]},
            {"name": "plate", "accepts": ["image/*"]},
            {"name": "notes", "accepts": ["text/*", "image/*"]},
            {"name": "any", "accepts": ["*/*"]},
            {"accepts": ["image/*"]},
            {"name": "meshes", "accepts": ["model/*"]},
            {"name": "picked", "accepts": ["image/*"]},
            {"name": "video_inputs", "accepts": ["image/*"]}
        ]},
        "stages": [
            {"name": "plan"},
            {"name": "draw", "output_routing": {"image/*": "drawn", "text/*": 3},
             "prompt_regions": ["task", "character", "drawn", "plate", "notes", "any",
                                "video_inputs", 4]}
        ],
        "edges": [
            {"from": "plan", "to": "draw"},
            {"from": "plan", "to": "draw", "gate": {
                "require_regions": ["attachments", "made", "picked"],
                "require_region_updated": "task"}}
        ]
    });
    let found = unfilled(&graph, &kinds);
    // `meshes` is counted on by nothing: it only says what a model reads.
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(
        found[0].starts_with("The region \"picked\" takes"),
        "{}",
        found[0]
    );
    assert!(
        found[1].starts_with(
            "The region \"video_inputs\" takes [\"image/*\"] and nothing puts a file in it"
        ),
        "{}",
        found[1]
    );
    assert!(found[1].ends_with("and remove \"video_inputs\"."));
    // A graph with no layout, stages or inputs has none.
    assert!(unfilled(&json!({}), &kinds).is_empty());
}
