use serde_json::json;

use super::*;

fn paths(list: &[&str]) -> Vec<String> {
    list.iter().map(|path| (*path).to_owned()).collect()
}

#[test]
fn only_served_declared_and_picture_files_reach_the_ui() {
    let site = json!({
        "pipeui": 1,
        "ui": {"kind": "column", "children": [
            {"kind": "text", "text": "Preview"},
            {"kind": "webview", "serve": {"dir": "site/", "page": "index.html", "live": true}},
        ]},
    });
    let own = json!({
        "pipeui": 1,
        "ui": {"kind": "webview", "src": "web/index.html",
               "capabilities": {"files": ["data/*.json", 3]}},
    });
    let none = json!({"pipeui": 1});
    let web = WebFiles::of([&site, &own, &none].into_iter());
    assert_eq!(
        web.filter(paths(&[
            "site/index.html",
            "site",
            "sites/x.html",
            "data/routes.json",
            "data/deep/routes.json",
            "art/cover.png",
            "target/debug/icon.png",
            "app/node_modules/x/logo.jpg",
            "target/debug/app",
            "src/main.rs",
        ])),
        paths(&["site/index.html", "data/routes.json", "art/cover.png"])
    );
    assert_eq!(WebFiles::of(std::iter::empty()), WebFiles::default());
}
