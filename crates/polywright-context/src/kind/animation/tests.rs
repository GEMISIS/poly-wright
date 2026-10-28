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

fn images() -> Vec<String> {
    vec!["image/*".to_owned()]
}

fn problem(spec: &AnimationSpec, accepts: &[String]) -> String {
    spec.check("sprite", accepts).unwrap_err()
}

#[test]
fn a_declaration_reads_with_its_defaults() {
    let spec = spec();
    assert_eq!(spec.fps, DEFAULT_FPS);
    assert_eq!(spec.storage, AnimationStorage::Sheet);
    assert!(spec.states[0].looping);
    assert!(!spec.states[1].looping);
    assert_eq!(spec.check("sprite", &images()), Ok(()));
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

#[test]
fn the_states_a_request_names_are_read_from_its_words() {
    let mut spec = spec();
    spec.states.push(AnimationState {
        name: "walk-left".to_owned(),
        frames: 2,
        looping: true,
        fps: None,
    });
    // Live run 6's requests, word for word.
    let frog = "Make the frog hero sprite sheet with 4 IDLE and 4 attack frames at 32x32.";
    assert_eq!(spec.named_in(frog), ["idle", "attack"]);
    assert_eq!(spec.named_in("a slow walk left, 2 frames"), ["walk-left"]);
    // Part of a word, or of a name, names nothing.
    assert!(
        spec.named_in("idles while attacking, walking left")
            .is_empty()
    );
    assert!(spec.named_in("walk").is_empty());
}

#[test]
fn a_bad_frame_size_is_refused() {
    for bad in ["64", "0x8", "axb", ""] {
        let mut spec = spec();
        spec.frame_size = bad.to_owned();
        assert!(problem(&spec, &images()).contains("frame size"), "{bad}");
        assert_eq!(spec.frame_dimensions(), None);
    }
}

#[test]
fn the_speed_and_the_states_are_bounded() {
    for fps in [0, MAX_FPS + 1] {
        let mut spec = spec();
        spec.fps = fps;
        assert!(problem(&spec, &images()).contains("fps"));
    }
    let mut none = spec();
    none.states.clear();
    assert!(problem(&none, &images()).contains("no states"));
    let mut many = spec();
    many.states = (0..=MAX_STATES)
        .map(|n| AnimationState {
            name: format!("s{n}"),
            frames: 1,
            looping: true,
            fps: None,
        })
        .collect();
    assert!(problem(&many, &images()).contains("more than"));
}

#[test]
fn a_state_needs_a_name_frames_and_a_sane_speed() {
    let mut named = spec();
    named.states[0].name = "Idle Pose".to_owned();
    assert!(problem(&named, &images()).contains("needs a name"));
    let mut twice = spec();
    twice.states[1].name = "idle".to_owned();
    assert!(problem(&twice, &images()).contains("two states"));
    for frames in [0, MAX_FRAMES + 1] {
        let mut spec = spec();
        spec.states[0].frames = frames;
        assert!(problem(&spec, &images()).contains("frames, not"));
    }
    let mut fast = spec();
    fast.states[1].fps = Some(0);
    assert!(problem(&fast, &images()).contains("outside"));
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

[parts.animation]
{animation}
"#
    ))
    .unwrap()
}

#[test]
fn a_kind_keeps_an_animated_part_and_the_catalog_checks_it() {
    let good = character("frame_size = \"32x32\"\nstates = [{ name = \"idle\", frames = 2 }]");
    let sprite = &good.parts[0];
    assert_eq!(sprite.animation.as_ref().unwrap().fps, DEFAULT_FPS);
    let text = toml::to_string_pretty(&good).unwrap();
    assert_eq!(toml::from_str::<crate::kind::KindDef>(&text).unwrap(), good);
    let (catalog, problems) = crate::kind::KindCatalog::with_project(vec![good]);
    assert_eq!(problems, vec![]);
    assert!(
        catalog
            .slot("character", "sprite")
            .unwrap()
            .animation
            .is_some()
    );
    let bad = character("frame_size = \"big\"\nstates = [{ name = \"idle\", frames = 2 }]");
    let (_, problems) = crate::kind::KindCatalog::with_project(vec![bad]);
    assert_eq!(problems.len(), 1);
    assert!(problems[0].message.contains("frame size"), "{problems:?}");
}

#[test]
fn a_stored_kind_with_a_reserved_field_name_still_loads() {
    // Field values live under a record's `fields`, so nothing collides:
    // only a proposal is advised against the name.
    let mut taken = character("frame_size = \"32x32\"\nstates = [{ name = \"idle\", frames = 2 }]");
    taken.fields =
        Some(serde_json::json!({"type": "object", "properties": {"id": {"type": "string"}}}));
    let (catalog, problems) = crate::kind::KindCatalog::with_project(vec![taken]);
    assert_eq!(problems, vec![]);
    assert!(catalog.get("character").is_some());
}

#[test]
fn only_a_picture_part_may_be_animated() {
    let spec = spec();
    for accepts in [
        vec!["audio/*".to_owned()],
        vec!["image/*".into(), "*/*".into()],
    ] {
        assert!(problem(&spec, &accepts).contains("accept image/*"));
    }
    assert_eq!(spec.check("sprite", &["Image/PNG".to_owned()]), Ok(()));
}
