use super::*;

fn spec() -> AnimationSpec {
    toml::from_str(
        r#"
frame_size = "64x64"
states = [{ name = "idle", frames = 4 }, { name = "attack", frames = 3, loop = false, fps = 12 }]
"#,
    )
    .unwrap()
}

#[test]
fn a_declaration_reads_with_its_defaults() {
    let spec = spec();
    assert_eq!(spec.fps, sprite::DEFAULT_FPS);
    assert_eq!(spec.storage, AnimationStorage::Sheet);
    assert!(spec.states[0].looping);
    assert!(!spec.states[1].looping);
}

#[test]
fn a_declaration_round_trips_through_toml_and_json() {
    let mut spec = spec();
    spec.storage = AnimationStorage::Frames;
    let text = toml::to_string(&spec).unwrap();
    assert_eq!(toml::from_str::<AnimationSpec>(&text).unwrap(), spec);
    let json = serde_json::to_value(&spec).unwrap();
    assert_eq!(json["storage"], "frames");
    assert_eq!(json["states"][1]["loop"], false);
    assert_eq!(serde_json::from_value::<AnimationSpec>(json).unwrap(), spec);
}

#[test]
fn its_parts_are_read_from_the_declaration() {
    let spec = spec();
    assert_eq!(spec.frame_dimensions(), Some((64, 64)));
    assert_eq!(spec.state("idle").map(|s| s.frames), Some(4));
    assert_eq!(spec.state("run"), None);
    assert_eq!(spec.fps_of(&spec.states[0]), 8);
    assert_eq!(spec.fps_of(&spec.states[1]), 12);
    assert_eq!(spec.total_frames(), 7);
    assert_eq!(
        spec.describe(),
        "idle 4, attack 3 frames, 64x64, 8 fps, one sprite sheet with a JSON index"
    );
    let mut folder = spec;
    folder.storage = AnimationStorage::Frames;
    assert!(folder.describe().ends_with("a folder of frames"));
}

fn character(animation: &str) -> crate::kind::KindDef {
    toml::from_str(&format!(
        r#"
id = "character"
name = "Character"
fields = {{ type = "object", properties = {{ health = {{ type = "integer" }} }} }}

[[parts]]
name = "sprite"
accepts = ["image/*"]
contract = "sprite_animation@1"
spec = {{ {animation} }}
"#
    ))
    .unwrap()
}

#[test]
fn a_kind_keeps_an_animated_part_and_the_catalog_checks_it() {
    let good = character("frame_size = \"32x32\", states = [{ name = \"idle\", frames = 2 }]");
    let sprite = &good.parts[0];
    assert_eq!(sprite.animation().unwrap().fps, sprite::DEFAULT_FPS);
    // The declaration reads straight from a resolved sprite spec too.
    let resolved = serde_json::json!({"frame_size": "32x32", "fps": 8, "facing": "right",
        "alpha": true, "pixel_art": false, "storage": "sheet",
        "states": [{"name": "idle", "frames": 2, "loop": true}]});
    assert_eq!(
        AnimationSpec::of(&resolved),
        sprite.animation(),
        "the same animation either way"
    );
    assert_eq!(
        AnimationSpec::of(&serde_json::json!({"frame_size": "big"})),
        None
    );
    let text = toml::to_string_pretty(&good).unwrap();
    assert_eq!(toml::from_str::<crate::kind::KindDef>(&text).unwrap(), good);
    let (catalog, problems) = crate::kind::KindCatalog::with_project(vec![good]);
    assert_eq!(problems, vec![]);
    assert!(
        catalog
            .slot("character", "sprite")
            .unwrap()
            .animation()
            .is_some()
    );
    let bad = character("frame_size = \"big\", states = [{ name = \"idle\", frames = 2 }]");
    let (_, problems) = crate::kind::KindCatalog::with_project(vec![bad]);
    assert_eq!(problems.len(), 1);
    assert!(
        problems[0].message.contains("/spec/frame_size"),
        "{problems:?}"
    );
}

#[test]
fn a_stored_kind_with_a_reserved_field_name_still_loads() {
    // Field values live under a record's `fields`, so nothing collides:
    // only a proposal is advised against the name.
    let mut taken = character("frame_size = \"32x32\", states = [{ name = \"idle\", frames = 2 }]");
    taken.fields =
        Some(serde_json::json!({"type": "object", "properties": {"id": {"type": "string"}}}));
    let (catalog, problems) = crate::kind::KindCatalog::with_project(vec![taken]);
    assert_eq!(problems, vec![]);
    assert!(catalog.get("character").is_some());
}

#[test]
fn only_a_picture_part_may_be_animated() {
    let mut audio = character("frame_size = \"32x32\", states = [{ name = \"idle\", frames = 2 }]");
    audio.parts[0].accepts = vec!["audio/*".to_owned()];
    let (_, problems) = crate::kind::KindCatalog::with_project(vec![audio]);
    assert!(problems[0].message.contains("/accepts/0"), "{problems:?}");
}
