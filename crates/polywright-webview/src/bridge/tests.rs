use std::path::{Path, PathBuf};

use serde_json::json;

use super::*;
use crate::tests::panel_page;

fn page() -> WebPage {
    panel_page(Path::new("/p"), &["docs/parts.md", "models/**/*.glb"], &[])
}

fn forward(method: &str, params: Value) -> PanelCall {
    match check(&page(), method, &params) {
        Ok(Checked::Forward(call)) => call,
        other => panic!("{method}: {other:?}"),
    }
}

fn refusal(method: &str, params: Value) -> String {
    check(&page(), method, &params).expect_err(method)
}

#[test]
fn calls_and_events_are_read_from_json() {
    assert_eq!(
        parse(r#"{"id": 7, "method": "readFile", "params": {"path": "a"}}"#),
        Ok(Message::Call {
            id: 7,
            method: "readFile".to_owned(),
            params: json!({"path": "a"}),
        })
    );
    assert_eq!(
        parse(r#"{"id": 8, "method": "data"}"#),
        Ok(Message::Call {
            id: 8,
            method: "data".to_owned(),
            params: Value::Null,
        })
    );
    assert_eq!(
        parse(r#"{"event": "ready", "detail": {"frames": 3}}"#),
        Ok(Message::Event {
            name: "ready".to_owned(),
            detail: json!({"frames": 3}),
        })
    );
    assert_eq!(
        parse(r#"{"event": "hello"}"#),
        Ok(Message::Event {
            name: "hello".to_owned(),
            detail: Value::Null,
        })
    );
}

#[test]
fn messages_that_are_not_calls_are_unreadable() {
    let unreadable = |body: &str| parse(body).expect_err(body);
    assert!(
        unreadable("{nope")
            .why
            .starts_with("a message isn't JSON: ")
    );
    assert_eq!(unreadable("{nope").id, None);
    assert_eq!(
        unreadable(r#"{"method": "data"}"#),
        Unreadable {
            id: None,
            why: "a call has no numeric \"id\"".to_owned(),
        }
    );
    assert_eq!(
        unreadable(r#"{"id": 3}"#),
        Unreadable {
            id: Some(3),
            why: "a call has no \"method\"".to_owned(),
        }
    );
    let huge = format!(
        r#"{{"id": 1, "method": "ask", "params": {{"text": "{}"}}}}"#,
        "a".repeat(MAX_MESSAGE)
    );
    assert_eq!(
        unreadable(&huge).why,
        format!("a message is larger than {MAX_MESSAGE} bytes")
    );
}

#[test]
fn declared_files_are_read_and_others_refused() {
    assert_eq!(
        forward("readFile", json!({"path": "docs/parts.md"})),
        PanelCall::ReadFile("docs/parts.md".to_owned())
    );
    assert_eq!(
        forward("readFile", json!({"path": "models/a/b.glb"})),
        PanelCall::ReadFile("models/a/b.glb".to_owned())
    );
    for path in [
        "docs/other.md",
        "../secret",
        ".git/config",
        "models/../.git/x.glb",
    ] {
        let why = refusal("readFile", json!({"path": path}));
        assert!(
            why.contains("declares in capabilities.files"),
            "{path}: {why}"
        );
    }
    assert_eq!(
        refusal("readFile", json!({"file": "docs/parts.md"})),
        "readFile needs a \"path\" string"
    );
}

#[test]
fn data_is_the_panels_own_and_bounded() {
    assert_eq!(forward("data", Value::Null), PanelCall::Data);
    assert_eq!(
        forward("setData", json!({"value": {"a": 1}})),
        PanelCall::SetData(json!({"a": 1}))
    );
    assert_eq!(
        forward("setData", json!({})),
        PanelCall::SetData(Value::Null)
    );
    let big = json!({"value": "a".repeat(MAX_DATA)});
    assert_eq!(
        refusal("setData", big),
        "setData takes at most 1 MB of JSON"
    );
    let model = WebPage::model_3d("p", "m", PathBuf::new(), "a.glb", true);
    for method in ["data", "setData"] {
        let why = check(&model, method, &Value::Null).expect_err(method);
        assert_eq!(why, format!("{method} is for a panel's own pages"));
    }
}

#[test]
fn questions_are_short_and_not_blank() {
    assert_eq!(
        forward("ask", json!({"text": "  What is the arm made of? "})),
        PanelCall::Ask("What is the arm made of?".to_owned())
    );
    assert_eq!(
        refusal("ask", json!({"text": " \n "})),
        "ask needs a question"
    );
    assert_eq!(
        refusal("ask", json!({"text": "a".repeat(MAX_ASK + 1)})),
        "ask takes at most 4000 characters"
    );
    assert_eq!(
        refusal("ask", json!({"text": 3})),
        "ask needs a \"text\" string"
    );
}

#[test]
fn opening_needs_a_project_path_or_a_panel_id() {
    assert_eq!(
        forward("openFile", json!({"path": "cad/arm.step"})),
        PanelCall::OpenFile("cad/arm.step".to_owned())
    );
    let why = refusal("openFile", json!({"path": "/Applications/Calculator.app"}));
    assert!(why.starts_with("openFile can't open it: "), "{why}");
    assert_eq!(
        forward("openPanel", json!({"id": "roadmap"})),
        PanelCall::OpenPanel("roadmap".to_owned())
    );
    assert_eq!(
        refusal("openFile", Value::Null),
        "openFile needs a \"path\" string"
    );
    assert_eq!(
        refusal("openPanel", json!({})),
        "openPanel needs a \"id\" string"
    );
    assert_eq!(
        refusal("openPanel", json!({"id": "../x"})),
        "openPanel needs a panel id; \"../x\" isn't one"
    );
}

#[test]
fn a_selection_is_a_short_name_or_none() {
    assert_eq!(
        forward("select", json!({"part": "arm"})),
        PanelCall::Select(Some("arm".to_owned()))
    );
    assert_eq!(
        forward("select", json!({"part": null})),
        PanelCall::Select(None)
    );
    assert_eq!(forward("select", Value::Null), PanelCall::Select(None));
    for part in [json!(3), json!("a".repeat(MAX_PART + 1))] {
        assert_eq!(
            refusal("select", json!({"part": part})),
            "select needs a part name of at most 200 characters, or null"
        );
    }
}

#[test]
fn the_theme_is_the_hosts_and_unknown_methods_are_refused() {
    assert_eq!(check(&page(), "theme", &Value::Null), Ok(Checked::Theme));
    assert_eq!(
        refusal("runCommand", json!({"command": "rm -rf /"})),
        "the bridge has no method \"runCommand\"; it offers theme, readFile, data, setData, ask, \
         openFile, openPanel, select"
    );
}

#[test]
fn replies_become_scripts_for_the_page() {
    let request = PanelRequest {
        key: "p:m".to_owned(),
        panel: "p".to_owned(),
        folder: None,
        id: 4,
        call: PanelCall::Data,
    };
    let ok = request.reply(Ok(json!({"a": 1})));
    assert_eq!(ok.key, "p:m");
    assert_eq!(
        ok.script(),
        r#"window.__polywright_host&&window.__polywright_host.resolve({"id":4,"ok":true,"value":{"a":1}});"#
    );
    assert_eq!(
        request.reply(Err("no".to_owned())).script(),
        r#"window.__polywright_host&&window.__polywright_host.resolve({"error":"no","id":4,"ok":false});"#
    );
}
