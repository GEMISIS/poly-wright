//! The web components: WebView and Model3D, each parsed with its defaults
//! and every error an agent may need to act on, then rendered; and the path,
//! origin and glob rules the host holds every request to.

use std::collections::BTreeMap;

use polywright_a2ui::web::{
    DEFAULT_HEIGHT, MAX_FILES, MAX_HEIGHT, MAX_ORIGINS, MIN_HEIGHT, declares, glob_matches,
    is_https_origin, is_model_file, is_panel_id, panel_folder, project_path_error,
};
use polywright_a2ui::{
    A2uiError, Aspect, ComponentKind, Node, NodeDetail, ViewSize, WebCapabilities, parse, render,
};
use serde_json::{Value, json};

const SRC: &str = ".polywright/panels/model/index.html";

/// What `component` (id `c`, of `type_name`, with `props`) parses to under a
/// root Column.
fn kind(type_name: &str, props: Value) -> Result<ComponentKind, A2uiError> {
    let mut component = json!({"id": "c", "component": type_name});
    if let (Some(fields), Value::Object(props)) = (component.as_object_mut(), props) {
        fields.extend(props);
    }
    parse(&json!({"components": [
        {"id": "root", "component": "Column", "children": ["c"]},
        component,
    ]}))
    .map(|surface| surface.components["c"].kind.clone())
}

/// The message `type_name` with `props` is refused with.
fn refused(type_name: &str, props: Value) -> String {
    match kind(type_name, props) {
        Err(A2uiError::Invalid(message)) => message,
        other => panic!("{type_name}: expected an invalid view, got {other:?}"),
    }
}

#[test]
fn a_web_view_parses_with_its_capabilities_and_size() {
    let parsed = kind(
        "WebView",
        json!({
            "src": SRC,
            "note": "No native map yet",
            "aspect": "16:9",
            "capabilities": {
                "network": ["https://tile.openstreetmap.org", "https://tile.openstreetmap.org"],
                "files": ["data/routes.json", "models/**/*.glb"]
            }
        }),
    );
    assert_eq!(
        parsed,
        Ok(ComponentKind::WebView {
            src: SRC.to_owned(),
            note: "No native map yet".to_owned(),
            capabilities: WebCapabilities {
                network: vec!["https://tile.openstreetmap.org".to_owned()],
                files: vec!["data/routes.json".to_owned(), "models/**/*.glb".to_owned()],
            },
            size: ViewSize::Aspect(Aspect::Wide),
        })
    );
}

#[test]
fn a_web_view_defaults_to_no_capabilities_and_the_default_height() {
    for capabilities in [None, Some(Value::Null), Some(json!({}))] {
        let mut props = json!({"src": ".polywright/local/panels/map/page.html", "note": "A map"});
        if let Some(capabilities) = capabilities {
            props["capabilities"] = capabilities;
        }
        let Ok(ComponentKind::WebView {
            capabilities, size, ..
        }) = kind("WebView", props)
        else {
            panic!("a web view");
        };
        assert_eq!(capabilities, WebCapabilities::default());
        assert_eq!(size, ViewSize::Height(DEFAULT_HEIGHT));
    }
    let lists = json!({"network": null, "files": null});
    let parsed = kind(
        "WebView",
        json!({"src": SRC, "note": "n", "capabilities": lists}),
    );
    assert!(parsed.is_ok());
}

#[test]
fn several_web_views_and_models_sit_anywhere_in_a_panel() {
    let document = json!({"components": [
        {"id": "root", "component": "Column", "children": ["doc", "card", "tabs"]},
        {"id": "doc", "component": "Markdown", "text": "# Parts"},
        {"id": "card", "component": "Card", "child": "map"},
        {"id": "map", "component": "WebView", "src": SRC, "note": "n", "height": 200},
        {"id": "tabs", "component": "Tabs", "tabs": [
            {"label": "Robot", "child": "robot"}, {"label": "Chart", "child": "chart"}
        ]},
        {"id": "robot", "component": "Model3D", "file": {"file": "models/robot.glb"}},
        {"id": "chart", "component": "WebView", "src": SRC, "note": "n", "aspect": "1:1"}
    ]});
    let Ok(Node::Column(children)) = parse(&document).and_then(|surface| render(&surface)) else {
        panic!("a column");
    };
    assert_eq!(
        children[1],
        Node::Card(Box::new(Node::WebView {
            id: "map".to_owned(),
            src: SRC.to_owned(),
            note: "n".to_owned(),
            capabilities: WebCapabilities::default(),
            size: ViewSize::Height(200),
        }))
    );
    let Node::Tabs { tabs, .. } = &children[2] else {
        panic!("tabs");
    };
    assert_eq!(
        tabs[0].1,
        Node::Model3D {
            id: "robot".to_owned(),
            file: "models/robot.glb".to_owned(),
            size: ViewSize::Height(DEFAULT_HEIGHT),
            toolbar: true,
            details: BTreeMap::new(),
        }
    );
    assert!(matches!(
        tabs[1].1,
        Node::WebView {
            size: ViewSize::Aspect(Aspect::Square),
            ..
        }
    ));
}

#[test]
fn a_web_views_page_is_an_html_file_in_its_panel_folder() {
    let missing = refused("WebView", json!({"note": "n"}));
    assert!(missing.contains("needs \"src\""), "{missing}");
    let number = refused("WebView", json!({"src": 3, "note": "n"}));
    assert!(number.contains("got a number 3"), "{number}");
    for (src, why) in [
        ("../panels/x/index.html", "\".\" or \"..\" part"),
        ("/abs/index.html", "starts with \"/\""),
        (".polywright/panels/x/page.js", "must be an .html file"),
        ("docs/index.html", "must be an .html file"),
        (".polywright/panels/Bad/index.html", "must be an .html file"),
        (".polywright/panels/index.html", "must be an .html file"),
    ] {
        let message = refused("WebView", json!({"src": src, "note": "n"}));
        assert!(message.contains(why), "{src}: {message}");
        assert!(message.contains("can't be a web panel's page"), "{message}");
    }
}

#[test]
fn a_web_view_says_why_it_is_one() {
    for note in [json!(null), json!("   "), json!(4)] {
        let message = refused("WebView", json!({"src": SRC, "note": note}));
        assert!(message.contains("\"note\" must be a sentence"), "{message}");
    }
    let absent = refused("WebView", json!({"src": SRC}));
    assert!(absent.contains("needs \"note\""), "{absent}");
}

#[test]
fn capabilities_are_checked_one_by_one() {
    let check = |capabilities: Value, want: &str| {
        let message = refused(
            "WebView",
            json!({"src": SRC, "note": "n", "capabilities": capabilities}),
        );
        assert!(message.contains(want), "{message}");
    };
    check(json!("all"), "\"capabilities\" must be an object");
    check(
        json!({"shell": true}),
        "has \"shell\", which a web view can't be given",
    );
    check(
        json!({"network": "https://a.b"}),
        "must be a list of strings",
    );
    check(
        json!({"files": [1]}),
        "must be a list of strings; got a number 1",
    );
    let many: Vec<String> = (0..=MAX_ORIGINS)
        .map(|i| format!("https://h{i}.org"))
        .collect();
    check(json!({"network": many}), "at most 16 are allowed");
    let files: Vec<String> = (0..=MAX_FILES).map(|i| format!("f{i}.txt")).collect();
    check(json!({"files": files}), "at most 64 are allowed");
    check(
        json!({"network": ["http://plain.org"]}),
        "each entry is an https origin",
    );
    check(json!({"files": [".git/config"]}), "points into .git/");
    check(json!({"files": ["a/../b"]}), "\".\" or \"..\" part");
    check(json!({"files": ["../**/*.glb"]}), "\".\" or \"..\" part");
}

#[test]
fn height_or_aspect_sizes_a_web_view_or_model() {
    let size = |props: Value| match kind("Model3D", props) {
        Ok(ComponentKind::Model3D { size, .. }) => size,
        other => panic!("{other:?}"),
    };
    let file = "models/a.stl";
    assert_eq!(
        size(json!({"file": file, "height": 420.4})),
        ViewSize::Height(420)
    );
    assert_eq!(
        size(json!({"file": file, "height": MIN_HEIGHT})),
        ViewSize::Height(120)
    );
    assert_eq!(
        size(json!({"file": file, "height": MAX_HEIGHT})),
        ViewSize::Height(2000)
    );
    assert_eq!(
        size(json!({"file": file, "aspect": "4:3"})),
        ViewSize::Aspect(Aspect::Standard)
    );
    for height in [json!(119), json!(2001), json!("tall")] {
        let message = refused("Model3D", json!({"file": file, "height": height}));
        assert!(message.contains("from 120 to 2000"), "{message}");
    }
    let message = refused("Model3D", json!({"file": file, "aspect": "21:9"}));
    assert!(
        message.contains(r#"one of "16:9", "4:3" or "1:1""#),
        "{message}"
    );
    let both = refused(
        "WebView",
        json!({"src": SRC, "note": "n", "height": 300, "aspect": "1:1"}),
    );
    assert!(
        both.contains("has both \"height\" and \"aspect\""),
        "{both}"
    );
}

#[test]
fn a_size_turns_a_width_into_a_height() {
    assert_eq!(ViewSize::Height(300).height(999.0), 300.0);
    assert_eq!(ViewSize::Aspect(Aspect::Wide).height(1600.0), 900.0);
    assert_eq!(ViewSize::Aspect(Aspect::Standard).height(400.0), 300.0);
    assert_eq!(ViewSize::Aspect(Aspect::Square).height(250.0), 250.0);
}

#[test]
fn a_model_names_its_file_and_parts() {
    let parsed = kind(
        "Model3D",
        json!({
            "file": "models/Robot.GLB",
            "toolbar": false,
            "details": {"arm": {"text": "The arm", "file": "cad/arm.step", "panel": "parts"}}
        }),
    );
    let arm = NodeDetail {
        text: Some("The arm".to_owned()),
        file: Some("cad/arm.step".to_owned()),
        panel: Some("parts".to_owned()),
    };
    assert_eq!(
        parsed,
        Ok(ComponentKind::Model3D {
            file: "models/Robot.GLB".to_owned(),
            size: ViewSize::Height(DEFAULT_HEIGHT),
            toolbar: false,
            details: BTreeMap::from([("arm".to_owned(), arm)]),
        })
    );
}

#[test]
fn a_models_file_is_a_3d_file_in_the_project() {
    let want = "a .glb, .gltf, .obj or .stl file";
    for file in [
        json!(null),
        json!(3),
        json!("models/robot.fbx"),
        json!({"file": "models/a.glb", "path": "/x"}),
        json!({"file": 2}),
    ] {
        let message = refused("Model3D", json!({"file": file}));
        assert!(message.contains(want), "{file}: {message}");
    }
    let missing = refused("Model3D", json!({}));
    assert!(missing.contains("needs \"file\""), "{missing}");
    let outside = refused("Model3D", json!({"file": "../robot.glb"}));
    assert!(
        outside.contains("\"file\" \"../robot.glb\" can't be used"),
        "{outside}"
    );
    let toolbar = refused("Model3D", json!({"file": "a.obj", "toolbar": "yes"}));
    assert!(
        toolbar.contains("\"toolbar\" must be true or false"),
        "{toolbar}"
    );
    let details = refused("Model3D", json!({"file": "a.obj", "details": [1]}));
    assert!(details.contains("keyed by mesh or node name"), "{details}");
    let detail = refused(
        "Model3D",
        json!({"file": "a.obj", "details": {"arm": {"file": "/x"}}}),
    );
    assert!(detail.contains("\"details.arm.file\""), "{detail}");
}

#[test]
fn project_paths_follow_the_file_binding_rules() {
    assert_eq!(project_path_error("docs/architecture.md"), None);
    for (path, why) in [
        ("", "it is empty"),
        ("/etc/passwd", "starts with \"/\""),
        (".git/config", "points into .git/"),
        (
            ".polywright/worktrees/t/a.rs",
            "points into .polywright/worktrees/",
        ),
    ] {
        let message = project_path_error(path).expect("refused");
        assert!(message.contains(why), "{path:?}: {message}");
        assert!(
            message.contains("relative to the project root"),
            "{message}"
        );
    }
}

#[test]
fn a_page_names_its_panel_folder() {
    assert_eq!(
        panel_folder(".polywright/panels/model-viewer/index.html"),
        Some((
            ".polywright/panels/model-viewer".to_owned(),
            "model-viewer".to_owned()
        ))
    );
    assert_eq!(
        panel_folder(".polywright/local/panels/map/sub/page.html"),
        Some((".polywright/local/panels/map".to_owned(), "map".to_owned()))
    );
    let long_id = format!(".polywright/panels/{}/index.html", "a".repeat(65));
    for src in [
        long_id.as_str(),
        ".polywright/panels//index.html",
        ".polywright/panels/a_b/index.html",
        "../.polywright/panels/a/index.html",
    ] {
        assert_eq!(panel_folder(src), None, "{src}");
    }
    assert!(is_panel_id("model-viewer") && !is_panel_id("") && !is_panel_id("A"));
}

#[test]
fn origins_are_bare_https_hosts() {
    for good in [
        "https://tile.openstreetmap.org",
        "https://localhost:8443",
        "https://a-b.example",
    ] {
        assert!(is_https_origin(good), "{good}");
    }
    for bad in [
        "http://a.org",
        "https://",
        "https://a.org/",
        "https://A.org",
        "https://.a.org",
        "https://a.org.",
        "https://a..org",
        "https://a.org:",
        "https://a.org:123456",
        "https://a.org:8x",
        "https://user@a.org",
    ] {
        assert!(!is_https_origin(bad), "{bad}");
    }
}

#[test]
fn globs_match_part_by_part() {
    for (glob, path) in [
        ("models/robot.glb", "models/robot.glb"),
        ("models/*.glb", "models/robot.glb"),
        ("models/**/*.glb", "models/robot.glb"),
        ("models/**/*.glb", "models/arm/v2/arm.glb"),
        ("**", "a/b/c"),
        ("models/r?bot.*", "models/robot.gltf"),
        ("data/*", "data/x"),
    ] {
        assert!(glob_matches(glob, path), "{glob} {path}");
    }
    for (glob, path) in [
        ("models/*.glb", "models/arm/robot.glb"),
        ("models/*.glb", "models/robot.gltf"),
        ("models/r?bot.glb", "models/rbot.glb"),
        ("models/robot.glb", "models/robot.glb/x"),
        ("models/**", "docs/a.md"),
        ("a/b", "a"),
    ] {
        assert!(!glob_matches(glob, path), "{glob} {path}");
    }
}

#[test]
fn a_declared_entry_names_the_files_a_view_may_reach() {
    let files = [
        "models/**/*.glb".to_owned(),
        "docs/parts.md".to_owned(),
        "**".to_owned(),
    ];
    assert!(declares(&files[..2], "models/robot.glb"));
    assert!(declares(&files[..2], "docs/parts.md"));
    assert!(!declares(&files[..2], "docs/other.md"));
    assert!(declares(&files, "src/main.rs"));
    assert!(
        !declares(&files, ".git/config"),
        "never .git, whatever matches"
    );
    assert!(!declares(&files, "models/../.git/x.glb"));
}

#[test]
fn model_files_are_known_by_extension() {
    for file in ["a.glb", "a/b.GLTF", "x.obj", "y.Stl"] {
        assert!(is_model_file(file), "{file}");
    }
    for file in ["a.fbx", "glb", "a.glb.txt"] {
        assert!(!is_model_file(file), "{file}");
    }
}

#[test]
fn an_unknown_type_names_the_web_components_among_the_supported_ones() {
    let document = json!({"components": [{"id": "root", "component": "Map"}]});
    let message = parse(&document).expect_err("unsupported").to_string();
    assert!(
        message.ends_with("Image, WebView, Model3D, Video"),
        "{message}"
    );
}
