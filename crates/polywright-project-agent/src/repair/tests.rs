//! The repairs, on the designs that failed in a real game project: the
//! sprite artist's draft (regions written flat) and the gameplay builder,
//! which consumes sprites and spells but had no region for their pictures.

use polywright_core::kind::KindDef;

use super::*;

const KINDS: [&str; 3] = [
    include_str!("../../tests/fixtures/magic-game/level.toml"),
    include_str!("../../tests/fixtures/magic-game/spell.toml"),
    include_str!("../../tests/fixtures/magic-game/sprite.toml"),
];

/// The game's kinds as their files define them: levels (JSON maps),
/// spells (effect pictures) and sprites (frames).
pub(crate) fn game_kind_defs() -> Vec<KindDef> {
    KINDS
        .iter()
        .map(|text| toml::from_str(text).expect("a kind"))
        .collect()
}

/// The game's kinds, as a catalog.
pub(crate) fn game_kinds() -> KindCatalog {
    KindCatalog::with_project(game_kind_defs()).0
}

#[test]
fn a_stage_needs_what_it_is_shown_and_what_it_makes() {
    let graph = serde_json::json!({
        "layout": {"regions": [{"name": "refs", "accepts": ["image/*"]}]},
        "stages": [
            {"name": "plan", "prompt_regions": ["brief"], "output_routing": {"text/plain": "brief"}, "layout": {"regions": [
                {"name": "brief", "accepts": ["text/plain"]},
                {"name": "sheet", "accepts": ["image/*"]}]}},
            {"name": "draw", "hide": ["refs"], "output_routing": {"image/*": "made"},
             "layout": {"regions": [
                {"name": "made", "accepts": ["image/*"]},
                {"name": "notes", "accepts": ["audio/*"]}]},
             "output": {"artifacts": [{"mime_type": "image/png"}, {"mime_type": "text/plain"}]}},
            {"name": "look", "tools": ["view"]},
        ]
    });
    let needs = stage_needs(&graph, &MimeRegistry::builtin());
    let of = |name: &str| needs.iter().find(|need| need.stage == name).unwrap();
    assert!(of("plan").reads.is_empty(), "{:?}", of("plan"));
    assert_eq!(of("draw").reads, ["audio/*"]);
    assert_eq!(of("draw").writes, ["image/*", "image/png"]);
    assert_eq!(of("look").reads, ["image/*"]);
}
