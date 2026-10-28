use std::collections::BTreeMap;

use panel_egui::ViewHost;
use panel_spec::PackRef;
use panel_spec::slice::SliceItem;
use serde_json::json;

use super::*;

/// A host with nothing to offer.
struct Bare;

impl ViewHost for Bare {}

/// What the pack hands the panel for `slice` on the component `instance`.
fn run(bridge: &WebBridge, instance: &str, slice: &ModelSlice) -> PackOutput {
    let theme = panel_egui::Theme::default();
    let attached = PackRef::new(WEB_BRIDGE);
    let decls = BTreeMap::new();
    let cx = PackCx {
        theme: &theme,
        host: &Bare,
        instance,
        id: eframe::egui::Id::unique("bridge"),
        attached: &attached,
        decls: &decls,
        binding: None,
        playback: Default::default(),
    };
    let mut state = ViewState::default();
    bridge.handle_input(&cx, &mut state, slice, &ViewResponse::default())
}

#[test]
fn the_slice_is_kept_for_the_page_and_proposals_become_mutations() {
    let state = Arc::new(BridgeState::new("notes"));
    let bridge = WebBridge {
        state: Arc::clone(&state),
    };
    assert_eq!(bridge.id(), WEB_BRIDGE);
    assert_eq!(state.slice("page"), None, "not drawn yet");
    let slice = ModelSlice::Item {
        item: SliceItem::new("note", "a"),
    };
    assert!(run(&bridge, "page", &slice).is_empty());
    let kept = state.slice("page").unwrap();
    assert_eq!(kept["type"], "item");
    assert_eq!(kept["item"]["key"], "note/a");
    assert!(!state.has_proposals());
    // One mutation, then a list with one that isn't a mutation.
    let set = json!({"op": "SetField", "item": "note/a", "path": "/title", "value": "Hi"});
    state.propose("page", set.clone());
    state.propose("page", json!([set, {"op": "Explode"}]));
    state.propose("other", json!({"op": "Annotate"}));
    assert!(state.has_proposals());
    let out = run(&bridge, "page", &slice);
    assert_eq!(out.mutations.len(), 2);
    assert!(matches!(&out.mutations[0], Mutation::SetField { path, .. } if path == "/title"));
    let problems = state.take_problems();
    assert_eq!(problems.len(), 1);
    assert_eq!(problems[0].code, ErrorCode::SchemaViolation);
    assert!(
        problems[0].message.contains("isn't a mutation"),
        "{problems:?}"
    );
    assert_eq!(
        *problems[0].at,
        Where::new()
            .panel("notes")
            .component("page")
            .pack(WEB_BRIDGE)
    );
    assert!(state.take_problems().is_empty());
    assert!(state.has_proposals(), "the other component's waits for it");
    assert!(
        run(&bridge, "page", &slice).is_empty(),
        "each is taken once"
    );
}

/// A lock of `value` poisoned by a panic, then read again, and taken
/// twice: the bug said loudly. For each kind of lock the bridge holds.
fn poisoned_then_taken_twice<T: Clone + PartialEq + std::fmt::Debug + Send + 'static>(value: T) {
    let mutex = Arc::new(Mutex::new(value.clone()));
    let held = Arc::clone(&mutex);
    let _ = std::thread::spawn(move || {
        let _guard = held.try_lock().unwrap();
        panic!("poison it");
    })
    .join();
    assert_eq!(*guard(&mutex), value);
    let twice = std::thread::spawn(move || {
        let _first = guard(&mutex);
        let _second = guard(&mutex);
    })
    .join()
    .expect_err("a second lock panics");
    let said = twice.downcast_ref::<&str>().copied().unwrap_or_default();
    assert!(said.contains("only used from the window"), "{said}");
}

#[test]
fn a_bridge_lock_poisoned_by_a_panic_still_yields_its_value_and_twice_is_a_bug() {
    poisoned_then_taken_twice(BTreeMap::from([("a".to_owned(), json!(1))]));
    poisoned_then_taken_twice(BTreeMap::from([("a".to_owned(), vec![json!(1)])]));
    let error = PanelError::new(panel_spec::ErrorCode::MutationNotPermitted, "no");
    poisoned_then_taken_twice(vec![error]);
}
