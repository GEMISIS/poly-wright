//! The needs a design keeps, on the agents a real game project's setup
//! designed: the composer and the illustrator declared reads of every
//! media family, and the level designer a read of pictures, though it
//! only writes JSON.

use leviath_core::mime::MimeRegistry;
use polywright_core::capability::{ContentNeed, Direction};
use serde_json::json;

use super::*;
use polywright_core::specialist::{Purpose, StageDecl, StageRole};

use crate::repair::{declared_purposes, stage_needs, stage_needs_with};

fn want(mime: &str, direction: Direction, purpose: Option<&str>) -> ContentNeed {
    ContentNeed {
        mime: mime.to_string(),
        direction,
        why: "the creator said so".to_string(),
        purpose: purpose.map(str::to_string),
    }
}

fn read(mime: &str) -> ContentNeed {
    want(mime, Direction::Read, None)
}

/// The composer's layout as it was saved: an `attachments` region taking
/// every family, and a region per consumed kind taking its pictures.
fn composer() -> serde_json::Value {
    json!({
        "layout": {"regions": [
            {"name": "task", "kind": "pinned"},
            {"name": "attachments", "kind": "pinned",
             "accepts": ["image/*", "audio/*", "video/*", "text/*", "application/*", "model/*"]},
            {"name": "level", "kind": "pinned", "accepts": ["image/*"]},
            {"name": "story_chapter", "kind": "pinned", "accepts": ["image/*"]},
            {"name": "brief", "kind": "pinned"},
            {"name": "audio_out", "kind": "pinned", "accepts": ["audio/*"]},
        ]},
        "stages": [
            {"name": "brief", "description": "Write the composition brief",
             "tools": ["read_file", "context_write"], "hide": ["audio_out"]},
            {"name": "compose", "description": "Compose the level's theme music", "mode": "output",
             "tools": ["submit_output"], "hide": ["attachments", "level", "story_chapter"],
             "output_routing": {"audio/*": "audio_out"},
             "output": {"artifacts": [{"name": "audio", "mime_type": "audio/*", "required": true}]}},
        ],
    })
}

#[test]
fn a_music_agent_keeps_only_its_audio_write_need() {
    let registry = MimeRegistry::builtin();
    let graph = composer();
    let declared = vec![
        read("image/*"),
        read("audio/*"),
        read("video/*"),
        read("model/*"),
        want("audio/mpeg", Direction::Write, Some("music")),
    ];
    let mut stages = stage_needs_with(&graph, &registry, &declared);
    let compose = StageDecl {
        name: "compose".to_string(),
        role: StageRole::Make,
        purpose: Purpose::Music,
        outputs: vec!["audio/*".to_string()],
        kind: None,
    };
    declared_purposes(&mut stages, &[compose]);
    // The kinds it consumes (levels, story chapters) keep pictures.
    let kept = own_needs(&declared, &stages, &["image/*".to_string()]);
    assert_eq!(
        kept,
        vec![want("audio/mpeg", Direction::Write, Some("music"))]
    );
}

#[test]
fn a_level_designer_that_writes_json_needs_nothing() {
    let registry = MimeRegistry::builtin();
    let graph = json!({
        "layout": {"regions": [
            {"name": "character", "kind": "pinned", "accepts": ["image/*"]},
            {"name": "layout_out", "kind": "pinned", "accepts": ["application/json"]},
        ]},
        "stages": [
            {"name": "survey", "tools": ["read_file"]},
            {"name": "report", "mode": "output", "tools": ["submit_output"]},
        ],
    });
    let declared = vec![read("image/*")];
    let stages = stage_needs_with(&graph, &registry, &declared);
    assert_eq!(stages[0].reads, ["image/*"]);
    // Its consumed characters' pictures are theirs to say, not its own.
    let kept = own_needs(&declared, &stages, &["image/*".to_string()]);
    assert_eq!(kept, Vec::<ContentNeed>::new());
}

#[test]
fn a_declared_read_is_kept_only_where_a_region_is_for_it() {
    let registry = MimeRegistry::builtin();
    let graph = json!({
        "layout": {"regions": [
            {"name": "meshes", "kind": "pinned", "accepts": ["model/*"]},
            {"name": "anything", "kind": "pinned", "accepts": ["*/*"]},
        ]},
        "stages": [{"name": "inspect", "tools": ["read_file"]}],
    });
    let declared = vec![read("model/stl"), read("video/mp4")];
    let stages = stage_needs_with(&graph, &registry, &declared);
    let kept = own_needs(&declared, &stages, &[]);
    // The declared mesh read stands for the region's family, in its own
    // words; the video nothing takes is gone.
    assert_eq!(kept, vec![read("model/stl")]);
    let undeclared = own_needs(&[], &stage_needs(&graph, &registry), &[]);
    assert_eq!(undeclared.len(), 1);
    assert_eq!(undeclared[0].mime, "model/*");
    assert_eq!(undeclared[0].why, "its inspect stage reads it");
}

#[test]
fn a_made_need_takes_the_stage_s_purpose_when_none_was_declared() {
    let registry = MimeRegistry::builtin();
    let graph = composer();
    let declared = vec![want("audio/*", Direction::Write, None)];
    let mut stages = stage_needs(&graph, &registry);
    stages[1].purpose = Some("music".to_string());
    let kept = own_needs(&declared, &stages, &["image/*".to_string()]);
    assert_eq!(kept, vec![want("audio/*", Direction::Write, Some("music"))]);
}

#[test]
fn a_region_taking_every_family_or_anything_is_a_catch_all() {
    let registry = MimeRegistry::builtin();
    let list = |items: &[&str]| items.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert!(catch_all(&list(&["*/*"]), &registry));
    assert!(catch_all(
        &list(&["image/*", "audio/*", "video/*"]),
        &registry
    ));
    assert!(!catch_all(&list(&["image/*", "video/*"]), &registry));
    assert!(!catch_all(
        &list(&["image/png", "image/*", "text/*"]),
        &registry
    ));
    assert!(!catch_all(&[], &registry));
    let region = json!({"accepts": ["image/*", "text/plain"]});
    assert_eq!(region_media(&region, &registry), ["image/*"]);
    let region = json!({"accepts": ["image/*", "audio/*", "model/*"]});
    assert_eq!(region_media(&region, &registry), Vec::<String>::new());
}
