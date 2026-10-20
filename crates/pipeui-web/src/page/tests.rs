use std::path::Path;

use serde_json::json;

use super::*;

fn element(value: Value) -> Element {
    serde_json::from_value(value).expect("an element")
}

fn place(value: Value) -> Result<WebPage, String> {
    let catalog = Catalog::baseline();
    let allowed = vec!["https://ok.example".to_owned()];
    let cx = ElementContext {
        key: "deck:it",
        panel: "deck",
        folder: ".polywright/panels/deck",
        root: Path::new("/p"),
        allowed: &allowed,
        catalog: &catalog,
    };
    WebPage::for_element(&cx, &element(value))
}

#[test]
fn a_video_shows_its_built_in_page_with_its_props_and_ports() {
    let page = place(json!({
        "kind": "video", "id": "it", "src": "media/a b.mp4", "height": 360,
        "fit": "cover", "loop": true, "muted": false
    }))
    .expect("a video");
    assert_eq!(page.key, "deck:it");
    assert_eq!(
        page.source,
        Source::Builtin {
            name: "video".to_owned(),
            query: "fit=cover&loop=1&muted=0".to_owned(),
        }
    );
    assert_eq!(page.seeds, [("src".to_owned(), file_ref("media/a b.mp4"))]);
    assert!(page.ports.accept("seek").is_some() && page.ports.emit("time").is_some());
    assert!(page.files.is_empty() && page.network.is_empty());
    let details =
        place(json!({"kind": "model3d", "details": {"arm": {"text": "x"}}})).expect("a model");
    assert_eq!(
        details.source,
        Source::Builtin {
            name: "model3d".to_owned(),
            query: "details=%7B%22arm%22%3A%7B%22text%22%3A%22x%22%7D%7D".to_owned(),
        }
    );
    assert!(details.seeds.is_empty());
    assert_eq!(
        place(json!({"kind": "audio", "src": "../x.mp3"})).map(|_| ()),
        Err(project_path_error("../x.mp3").expect("refused"))
    );
}

#[test]
fn a_webview_shows_the_panels_page_with_its_declared_ports() {
    let page = place(json!({
        "kind": "webview", "src": "web/index.html", "note": "custom graph",
        "ports": {"in": {"data": "application/json"}, "out": {"pick": "text/plain"}},
        "capabilities": {"network": ["https://ok.example", "https://no.example", 3],
                         "files": ["data/*.json"]}
    }))
    .expect("a webview");
    assert_eq!(
        page.source,
        Source::Panel {
            panel: "deck".to_owned(),
            folder: ".polywright/panels/deck".to_owned(),
            page: "web/index.html".to_owned(),
        }
    );
    assert_eq!(page.network, ["https://ok.example"]);
    assert_eq!(page.files, ["data/*.json"]);
    let names = |ports: &[Port]| ports.iter().map(|p| p.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(&page.ports.accepts), ["data"]);
    assert_eq!(names(&page.ports.emits), ["pick", "ready"]);
    let undeclared = place(json!({"kind": "webview", "src": "web/i.html"})).expect("a webview");
    assert_eq!(names(&undeclared.ports.emits), ["ready"]);
    assert!(undeclared.files.is_empty() && undeclared.network.is_empty());
}

#[test]
fn a_webview_can_serve_a_project_folder_instead() {
    let page = place(json!({
        "kind": "webview", "serve": {"dir": "site", "live": true},
        "capabilities": {"files": ["x"]}, "fill": true
    }))
    .expect("a site");
    assert_eq!(
        page.source,
        Source::Site {
            dir: "site".to_owned(),
            page: "index.html".to_owned(),
            live: true,
        }
    );
    assert!(page.files.is_empty(), "a site declares no project files");
    let other = place(json!({"kind": "webview", "serve": {"dir": "docs", "page": "a.html"}}))
        .expect("a site");
    assert_eq!(
        other.source,
        Source::Site {
            dir: "docs".to_owned(),
            page: "a.html".to_owned(),
            live: false,
        }
    );
}

#[test]
fn what_cant_be_shown_in_a_webview_says_why() {
    assert_eq!(
        place(json!({"kind": "nope"})),
        Err("nope is not an element kind".to_owned())
    );
    assert_eq!(
        place(json!({"kind": "text"})),
        Err("text is drawn natively, not in a webview".to_owned())
    );
    assert_eq!(
        place(json!({"kind": "webview"})),
        Err(
            "a webview needs src (a page in the panel folder) or serve (a project folder)"
                .to_owned()
        )
    );
    assert_eq!(
        place(json!({"kind": "webview", "serve": {}})),
        Err("serve needs a \"dir\": the project folder to serve".to_owned())
    );
    assert!(place(json!({"kind": "webview", "serve": {"dir": "/etc"}})).is_err());
    for dir in [
        ".git",
        "docs/.git",
        ".polywright",
        ".Polywright/local",
        "..",
        "a/../b",
    ] {
        let served = place(json!({"kind": "webview", "serve": {"dir": dir}}));
        assert!(served.is_err(), "{dir}: {served:?}");
    }
    assert_eq!(
        place(json!({"kind": "webview", "serve": {"dir": ".polywright/panels"}})),
        Err(
            "\".polywright/panels\" can't be served: .polywright/ belongs to PolyWright; \
             serve a project folder such as site"
                .to_owned()
        )
    );
    assert!(place(json!({"kind": "webview", "serve": {"dir": "site", "page": "../x"}})).is_err());
    assert!(place(json!({"kind": "webview", "src": "../x.html"})).is_err());
}

#[test]
fn ports_fit_their_types_and_show_to_the_page() {
    let port = Port::new("src", &["video/*", "not a type"], PortMode::Value);
    assert_eq!(port.mimes.len(), 1);
    assert!(port.fits(&Mime::parse("video/mp4").expect("mime")));
    assert!(!port.fits(&Mime::text_plain()));
    let ports = Ports {
        accepts: vec![port],
        emits: vec![Port::new("time", &["application/json"], PortMode::Value)],
    };
    assert_eq!(
        ports.to_json(),
        json!({
            "accepts": {"src": {"mimes": ["video/*"], "mode": "value"}},
            "emits": {"time": {"mimes": ["application/json"], "mode": "value"}}
        })
    );
    assert_eq!(ports.accept("time"), None);
    assert_eq!(ports.emit("src"), None);
    let page = place(json!({"kind": "video"})).expect("a video");
    assert_eq!(page.segment(), "deck%3Ait");
}
