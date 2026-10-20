//! Controls that can be hooked up: the Slider, buttons that write the
//! panel's data themselves (set, from, toggle), and a Video's two-way bind.

use std::collections::BTreeMap;

use polywright_a2ui::{
    A2uiError, Bind, Bound, ComponentKind, LocalAction, Node, Target, files, parse, render,
    render_with_files,
};
use serde_json::{Value, json};

/// A view with `component` (id `c`) under the root, and `data`.
fn view(component: Value, data: Value) -> Value {
    json!({"components": [
        {"id": "root", "component": "Column", "children": ["c"]},
        component,
    ], "data": data})
}

/// `component` drawn over `data` with `files`: the root's only child.
fn drawn(component: Value, data: Value, files: &[(&str, &str)]) -> Node {
    let surface = parse(&view(component, data)).expect("valid");
    let files: BTreeMap<String, String> = files
        .iter()
        .map(|(path, text)| ((*path).to_owned(), (*text).to_owned()))
        .collect();
    match render_with_files(&surface, &files).expect("renders") {
        Node::Column(mut children) => children.remove(0),
        other => panic!("{other:?}"),
    }
}

fn kind(component: Value) -> Result<ComponentKind, A2uiError> {
    parse(&view(component, json!({}))).map(|surface| surface.components["c"].kind.clone())
}

const STATE: &str = ".polywright/panels/cut/state.json";

fn in_state(pointer: &str) -> Target {
    Target::File {
        file: STATE.to_owned(),
        pointer: pointer.to_owned(),
    }
}

/// What a button `action` writes, over `data` and the state file.
fn local(action: Value, data: Value) -> Option<Bind> {
    let button = json!({"id": "c", "component": "Button", "label": "Go", "action": action});
    match drawn(button, data, &[(STATE, r#"{"time": 4.5, "in": 1}"#)]) {
        Node::Button { local, action, .. } => {
            assert_eq!(action, None, "no model call");
            local
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_button_sets_copies_and_toggles_without_the_agent() {
    assert_eq!(
        local(json!({"set": {"path": "/rate", "value": 2}}), json!({})),
        Some(Bind {
            target: Target::Data("/rate".to_owned()),
            value: json!(2),
        })
    );
    // The current time into the trim-in point.
    assert_eq!(
        local(
            json!({"set": {"path": {"file": STATE, "path": "/in"}, "from": {"file": STATE, "path": "/time"}}}),
            json!({})
        ),
        Some(Bind {
            target: in_state("/in"),
            value: json!(4.5),
        })
    );
    // Copying nothing copies null.
    assert_eq!(
        local(
            json!({"set": {"path": "/a", "from": "/missing"}}),
            json!({})
        ),
        Some(Bind {
            target: Target::Data("/a".to_owned()),
            value: Value::Null,
        })
    );
    for (data, then) in [
        (json!({"playing": true}), false),
        (json!({"playing": false}), true),
        (json!({}), true),
    ] {
        assert_eq!(
            local(json!({"toggle": "/playing"}), data),
            Some(Bind {
                target: Target::Data("/playing".to_owned()),
                value: json!(then),
            })
        );
    }
    // A place with no pointer is refused; one built by hand is not written.
    assert!(
        kind(json!({"id": "c", "component": "Button", "label": "Go",
        "action": {"toggle": {"file": STATE}}}))
        .is_err()
    );
    let by_hand = |local: LocalAction| {
        let mut surface =
            parse(&view(json!({"id": "c", "component": "Divider"}), json!({}))).expect("valid");
        surface.components.get_mut("c").expect("c").kind = ComponentKind::Button {
            label: Bound::Literal(json!("Go")),
            primary: false,
            action: None,
            local: Some(local),
        };
        match render(&surface).expect("renders") {
            Node::Column(children) => children[0].clone(),
            other => panic!("{other:?}"),
        }
    };
    assert!(matches!(
        by_hand(LocalAction::Toggle(Bound::Literal(json!(true)))),
        Node::Button { local: None, .. }
    ));
    assert_eq!(
        kind(json!({"id": "c", "component": "Button", "label": "Go", "action": {"toggle": "/p"}})),
        Ok(ComponentKind::Button {
            label: Bound::Literal(json!("Go")),
            primary: false,
            action: None,
            local: Some(LocalAction::Toggle(Bound::Path("/p".to_owned()))),
        })
    );
}

#[test]
fn a_button_s_writes_must_say_where_and_what() {
    let target = r#"a data path such as "/time", or a file binding with a pointer such as {"file": ".polywright/panels/<panel-id>/state.json", "path": "/time"}"#;
    let want = r#"{"path": "/x", "value": 1} or {"path": "/in", "from": "/time"}"#;
    let cases = [
        (
            json!({"toggle": 1}),
            format!(r#"component "c" (Button): "action.toggle" must be {target}; got a number 1"#),
        ),
        (
            json!({"toggle": {"file": "a.json"}}),
            format!(
                r#"component "c" (Button): "action.toggle" must be {target}; got an object {{"file":"a.json"}}"#
            ),
        ),
        (
            json!({"set": {"path": 1, "value": 1}}),
            format!(r#"component "c" (Button): "action.set.path" must be {target}; got a number 1"#),
        ),
        (
            json!({"set": {"path": "/a", "from": true}}),
            format!(r#"component "c" (Button): "action.set.from" must be {target}; got a boolean true"#),
        ),
        (
            json!({"set": 1}),
            format!(r#"component "c" (Button): "action.set" must be {want}; got a number 1"#),
        ),
        (
            json!({"set": {"value": 1}}),
            format!(r#"component "c" (Button): "action.set" must be {want}; got an object {{"value":1}}"#),
        ),
        (
            json!({"set": {"path": "/a"}}),
            r#"component "c" (Button): "action.set" needs one of "value" (what to write) or "from" (where to copy it from); got an object {"path":"/a"}"#.to_owned(),
        ),
        (
            json!({"set": {"path": "/a", "value": 1, "from": "/b"}}),
            r#"component "c" (Button): "action.set" needs one of "value" (what to write) or "from" (where to copy it from); got an object {"from":"/b","path":"/a","value":1}"#.to_owned(),
        ),
    ];
    for (action, message) in cases {
        let button = json!({"id": "c", "component": "Button", "label": "Go", "action": action});
        assert_eq!(
            kind(button),
            Err(A2uiError::Invalid(message.clone())),
            "{message}"
        );
    }
    assert!(matches!(
        kind(json!({"id": "c", "component": "Button", "label": "Go", "action": {"toggle": "/~x"}})),
        Err(A2uiError::Path(_))
    ));
}

#[test]
fn a_slider_reads_its_range_and_writes_where_it_is_bound() {
    let slider = |value: Value, min: Value, max: Value| {
        json!({"id": "c", "component": "Slider", "label": "Time", "value": value,
               "min": min, "max": max, "step": 0.5})
    };
    let node = drawn(
        slider(
            json!({"file": STATE, "path": "/time"}),
            json!(0),
            json!({"path": "/d"}),
        ),
        json!({"d": 10}),
        &[(STATE, r#"{"time": 4.5}"#)],
    );
    assert_eq!(
        node,
        Node::Slider {
            id: "c".to_owned(),
            label: Some("Time".to_owned()),
            value: 4.5,
            min: 0.0,
            max: 10.0,
            step: Some(0.5),
            target: Some(in_state("/time")),
        }
    );
    // Out of range, the value is clamped; a missing end is the other; a
    // literal value can't be changed.
    let node = drawn(
        slider(json!(40), json!(5), json!({"path": "/none"})),
        json!({}),
        &[],
    );
    assert!(matches!(
        node,
        Node::Slider { value, min, max, target: None, .. } if value == 5.0 && min == 5.0 && max == 5.0
    ));
    let node = drawn(
        json!({"id": "c", "component": "Slider", "value": {"file": STATE}, "min": 0, "max": 2}),
        json!({}),
        &[],
    );
    assert!(matches!(node, Node::Slider { target: None, .. }));
    let node = drawn(
        json!({"id": "c", "component": "Slider", "value": {"path": "/v"}, "min": {"path": "/x"}, "max": 2}),
        json!({}),
        &[],
    );
    assert!(matches!(
        node,
        Node::Slider { value, min, label: None, step: None, target: Some(Target::Data(_)), .. }
            if value == 0.0 && min == 0.0
    ));
    for (component, message) in [
        (
            json!({"id": "c", "component": "Slider", "min": 0, "max": 1}),
            r#"component "c" (Slider) needs "value": a number, a data path binding {"path": "/time"}, or a file binding {"file": ".polywright/panels/<panel-id>/state.json", "path": "/time"}"#,
        ),
        (
            json!({"id": "c", "component": "Slider", "value": 1, "min": 0, "max": 1, "step": 0}),
            r#"component "c" (Slider): "step" must be a number above 0; got a number 0"#,
        ),
        (
            json!({"id": "c", "component": "Slider", "value": 1, "min": "a", "max": 1}),
            r#"component "c" (Slider): "min" must be a number, or a binding {"path": "/pointer"}; got a string "a""#,
        ),
        (
            json!({"id": "c", "component": "Slider", "value": 1, "min": 0, "max": 1, "label": [1]}),
            r#"component "c" (Slider): "label" must be a string, number or boolean, or a binding {"path": "/pointer"}; got an array [1]"#,
        ),
    ] {
        assert_eq!(kind(component), Err(A2uiError::Invalid(message.to_owned())));
    }
    assert!(matches!(
        kind(
            json!({"id": "c", "component": "Slider", "value": 1, "min": 0, "max": 1, "step": null, "label": null})
        ),
        Ok(ComponentKind::Slider {
            step: None,
            label: None,
            ..
        })
    ));
}

#[test]
fn a_video_binds_its_playback_two_ways() {
    let video = json!({"id": "c", "component": "Video", "file": "a.mp4", "trim": true,
        "bind": {"time": {"file": STATE, "path": "/time"}, "playing": "/playing",
                 "muted": "/m"}});
    let surface = parse(&view(video.clone(), json!({"playing": true}))).expect("valid");
    assert!(files(&surface).contains(STATE));
    let Node::Column(children) = render_with_files(
        &surface,
        &BTreeMap::from([(STATE.to_owned(), r#"{"time": 2}"#.to_owned())]),
    )
    .expect("renders") else {
        panic!("a column");
    };
    let Node::Video { trim, bind, .. } = &children[0] else {
        panic!("a video");
    };
    assert!(*trim);
    assert_eq!(
        bind.keys().map(String::as_str).collect::<Vec<_>>(),
        ["muted", "playing", "time"]
    );
    assert_eq!(bind["time"].value, json!(2));
    assert_eq!(bind["playing"].value, json!(true));
    assert_eq!(bind["muted"].value, Value::Null);
    for (bind, message) in [
        (
            json!([1]),
            r#"component "c" (Video): "bind" must be an object such as {"time": "/time", "playing": "/playing"}; got an array [1]"#,
        ),
        (
            json!({"speed": "/s"}),
            r#"component "c" (Video): "bind" has "speed"; it takes time, playing, in, out, rate, muted"#,
        ),
    ] {
        let video = json!({"id": "c", "component": "Video", "file": "a.mp4", "bind": bind});
        assert_eq!(kind(video), Err(A2uiError::Invalid(message.to_owned())));
    }
    assert!(matches!(
        kind(json!({"id": "c", "component": "Video", "file": "a.mp4", "bind": null})),
        Ok(ComponentKind::Video { trim: false, .. })
    ));
    // A place that can't be written, as only a hand-built view has, is
    // left out.
    let mut surface = parse(&view(video, json!({}))).expect("valid");
    if let ComponentKind::Video { bind, .. } = &mut surface.components.get_mut("c").expect("c").kind
    {
        bind.insert("rate".to_owned(), Bound::Literal(json!(1)));
    }
    let Node::Column(children) = render(&surface).expect("renders") else {
        panic!("a column");
    };
    assert!(matches!(&children[0], Node::Video { bind, .. } if !bind.contains_key("rate")));
}

#[test]
fn a_control_in_a_file_s_template_writes_into_that_file() {
    let document = json!({"components": [
        {"id": "root", "component": "List",
         "children": {"file": STATE, "path": "/clips", "componentId": "clip"}},
        {"id": "clip", "component": "Slider", "value": {"path": "speed"}, "min": 0, "max": 2}
    ]});
    let surface = parse(&document).expect("valid");
    let tree = render_with_files(
        &surface,
        &BTreeMap::from([(
            STATE.to_owned(),
            r#"{"clips": [{"speed": 1.5}]}"#.to_owned(),
        )]),
    )
    .expect("renders");
    let Node::List(clips) = tree else {
        panic!("a list");
    };
    assert!(matches!(
        &clips[0],
        Node::Slider { value, target: Some(target), .. }
            if *value == 1.5 && *target == in_state("/clips/0/speed")
    ));
    assert!(render(&surface).is_ok());
}

#[test]
fn a_panel_writes_back_only_json_in_its_own_folder() {
    use polywright_a2ui::web::is_panel_state;
    assert!(is_panel_state(".polywright/panels/cut/state.json", "cut"));
    assert!(is_panel_state(
        ".polywright/local/panels/cut/a/b.JSON",
        "cut"
    ));
    for (file, panel) in [
        (".polywright/panels/cutter/state.json", "cut"),
        (".polywright/panels/cut/state.txt", "cut"),
        (".polywright/panels/cut.json", "cut"),
        (".polywright/panels/cut/../x/state.json", "cut"),
        ("docs/state.json", "cut"),
    ] {
        assert!(!is_panel_state(file, panel), "{file}");
    }
}
