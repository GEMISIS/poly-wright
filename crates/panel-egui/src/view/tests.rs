use panel_spec::Origin;
use serde_json::{Map, json};

use super::*;

#[test]
fn a_frame_pick_reads_back_only_when_it_names_a_state() {
    let mut state = json!(null);
    let pick = FramePick {
        state: "walk".into(),
        frame: Some(2),
    };
    pick_frame(&mut state, &frame_key("hero/knight", "sprite#2"), &pick);
    assert_eq!(frame_picked(&state, "hero/knight@sprite"), Some(pick));
    // Another part, or a pick with no state's name, is none.
    assert_eq!(frame_picked(&state, "hero/other@sprite"), None);
    for bad in [json!({"frame": 1}), json!({"state": 3})] {
        let state = json!({ FRAMES: { "a@b": bad } });
        assert_eq!(frame_picked(&state, "a@b"), None);
    }
}

#[test]
fn props_read_text_lists_and_numbers() {
    let mut map = Map::new();
    map.insert("a".into(), json!("text"));
    map.insert("list".into(), json!(["x", 3, "y"]));
    map.insert("n".into(), json!(2.5));
    let props = Props::new(&map);
    assert_eq!(props.str("a"), Some("text"));
    assert_eq!(props.str("n"), None);
    assert_eq!(props.strings("list"), ["x", "y"]);
    assert!(props.strings("a").is_empty());
    assert!(props.strings("missing").is_empty());
    assert_eq!(props.f64("n"), Some(2.5));
    assert_eq!(props.f64("a"), None);
}

#[test]
fn a_response_is_idle_until_the_user_does_something() {
    assert!(ViewResponse::default().is_idle());
    let clicked = ViewResponse {
        clicked: Some("k/a".into()),
        ..ViewResponse::default()
    };
    assert!(!clicked.is_idle());
}

#[test]
fn mutations_come_from_the_panel_by_id() {
    assert_eq!(panel_origin("brand"), Origin::Panel { id: "brand".into() });
}

#[test]
fn a_view_that_draws_nothing_reports_nothing() {
    let props = Map::new();
    let theme = crate::theme::Theme::default();
    let host = crate::tests::FakeHost::brand();
    let needs = ViewNeeds::default();
    let _harness = crate::tests::ui_harness((), egui::vec2(100.0, 100.0), move |ui, _| {
        let cx = ViewCx {
            linked: None,
            theme: &theme,
            host: &host,
            id: egui::Id::unique("v"),
            needs: &needs,
            selected: &[],
            empty_hint: "",
            region: None,
            playback: Default::default(),
            fill: false,
            alone: false,
            screen: None,
            kind: None,
        };
        let mut state = serde_json::Value::Null;
        let response = NoView.render(
            ui,
            &cx,
            &ModelSlice::Pending,
            &Props::new(&props),
            &mut state,
        );
        assert!(response.is_idle());
    });
    assert_eq!(NoView.id(), "");
}

#[test]
fn a_kind_is_itself_and_what_it_extends_never_round_a_loop() {
    struct Bare;
    impl ViewHost for Bare {}
    assert!(kind_is(&Bare, "file", "file"));
    assert!(!kind_is(&Bare, "script", "file"));
    let mut host = crate::tests::FakeHost::default();
    host.extends.insert("script".into(), "code".into());
    host.extends.insert("code".into(), "file".into());
    assert!(kind_is(&host, "script", "file"));
    host.extends.insert("a".into(), "b".into());
    host.extends.insert("b".into(), "a".into());
    assert!(!kind_is(&host, "a", "file"));
}
