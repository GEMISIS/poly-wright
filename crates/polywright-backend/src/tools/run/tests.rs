//! The `run` tool's arguments, as the Project Agent writes them.

use serde_json::json;

use super::*;

#[test]
fn a_run_reads_with_only_its_agent_and_items_and_its_own_step_is_the_first() {
    let args: RunArgs = serde_json::from_value(json!({
        "agent": "storyboard-artist",
        "items": ["frame/opening", "frame/dock"],
    }))
    .unwrap();
    assert_eq!(args.piece, None);
    assert_eq!(args.note, None);
    assert_eq!(args.then, Vec::new());
    assert_eq!(
        serde_json::to_value(&args).unwrap(),
        json!({"agent": "storyboard-artist", "items": ["frame/opening", "frame/dock"]})
    );
    let full: RunArgs = serde_json::from_value(json!({
        "agent": "storyboard-artist",
        "items": ["frame/opening"],
        "piece": "picture",
        "note": "Darker, at night.",
        "then": [{"agent": "beat-video-generator", "items": ["beat/arrival"]}],
    }))
    .unwrap();
    assert_eq!(
        full.first(),
        RunStep {
            agent: "storyboard-artist".to_owned(),
            items: vec!["frame/opening".to_owned()],
            piece: Some("picture".to_owned()),
            note: Some("Darker, at night.".to_owned()),
        }
    );
    assert_eq!(full.then[0].agent, "beat-video-generator");
    assert_eq!(RUN, "run");
}
