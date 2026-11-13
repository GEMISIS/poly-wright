use panel_spec::slice::{ModelSlice, Mutation, ViewState};
use panel_spec::{Binding, EditPolicy, Origin, Source};
use serde_json::Map;

use super::*;

/// A host that only resolves, so every default shows.
struct Bare;

impl ViewHost for Bare {}

impl PanelHost for Bare {
    fn resolve(&self, _binding: &Binding, _state: &ViewState) -> ModelSlice {
        ModelSlice::Pending
    }
}

#[test]
fn a_host_that_gives_nothing_extra_gives_the_quiet_defaults() {
    let host = Bare;
    assert!(host.kind_schema("k").is_none());
    assert!(host.pickable("k", &Map::new()).is_empty());
    assert!(host.pick_misfit("k", &Map::new(), "k/a").is_none());
    assert!(host.image("k/a", "s", 64).is_none());
    assert_eq!(host.kind_policy("k"), EditPolicy::Authored);
    assert!(host.tombstone("k/a").is_none());
    assert!(host.raster("k/a", "s").is_none());
    assert!(host.layer_raster("k/a", "s", "l").is_none());
    assert!(host.image_size("k/a", "s").is_none());
    assert!(host.image_failure("k/a", "s").is_none());
    assert!(host.waveform("k/a", "s", 8).is_none());
    assert!(host.duration_ms("k/a", "s").is_none());
    assert!(!host.frames_failed("k/a", "s"));
    assert!(host.heard("main").is_none());
    assert!(host.playback_note("main").is_none());
    let request = crate::view::FrameRequest {
        kind: crate::view::SurfaceKind::Web,
        source: "page.html",
        slot: None,
        position_ms: 0,
        playing: false,
        max_side: 64,
    };
    assert!(host.frame(&request).is_none());
    assert!(host.actions().is_empty());
    assert!(host.agent_state("a").is_none());
    assert!(host.agent_last_task("a").is_none());
    assert!(host.agent_unavailable("a").is_none());
    assert!(host.command_unavailable("command/a").is_none());
    let binding = Binding::new(Source::Named("x".into()));
    assert_eq!(
        host.resolve(&binding, &ViewState::default()),
        ModelSlice::Pending
    );
}

#[test]
fn a_quiet_frame_asks_for_nothing_and_lists_every_mutation_it_does() {
    assert!(FrameOutput::default().is_quiet());
    assert!(FrameOutput::default().mutations().is_empty());
    let create = Mutation::CreateItem {
        kind: "k".into(),
        id: None,
        fields: Map::new(),
    };
    let delete = Mutation::DeleteItem { item: "k/a".into() };
    let out = FrameOutput {
        submissions: vec![
            Submission {
                origin: Origin::Watcher,
                component: "a".into(),
                pack: "p".into(),
                mutations: vec![create.clone()],
            },
            Submission {
                origin: Origin::Watcher,
                component: "b".into(),
                pack: "q".into(),
                mutations: vec![delete.clone()],
            },
        ],
        ..FrameOutput::default()
    };
    assert!(!out.is_quiet());
    assert_eq!(out.mutations(), [&create, &delete]);
}
