use std::io::{self, Write};
use std::path::Path;

use polywright_core::panel::PanelStorage;
use serde_json::{Value, json};

use super::*;
use crate::tests::designer::put;
use crate::tests::support::validator;

/// A site with its workspace and project in `root`'s `work` and `project`.
fn site(root: &Path, storage: PanelStorage) -> CheckSite {
    CheckSite {
        work: root.join("work"),
        project: root.join("project"),
        storage,
    }
}

/// A panel whose transform reads `src`, described as `description`.
fn panel(src: &str, description: &str) -> Value {
    json!({
        "id": "board",
        "title": "Board",
        "description": description,
        "pipeui": {
            "pipeui": 1,
            "ui": {"kind": "text", "id": "t"},
            "transforms": {"count": {"kind": "js", "src": src}}
        }
    })
}

#[test]
fn a_panel_is_checked_against_its_assets_as_they_will_land() {
    let temp = tempfile::tempdir().unwrap();
    let site = site(temp.path(), PanelStorage::Committed);
    let validate = validator();
    put(
        &site.work,
        ".polywright/panels/board/transforms/count.js",
        "x",
    );
    put(
        &site.work,
        ".polywright/panels/board/transforms/tool.exe",
        "x",
    );
    put(
        &site.project,
        ".polywright/panels/board/transforms/old.js",
        "x",
    );
    let (text, error) = check(&validate, &site, &panel("transforms/count.js", ""));
    assert_eq!(
        (text.as_str(), error),
        (format!("board: {CLEAN}").as_str(), false)
    );
    // From the project when the workspace has none of it.
    let (_, error) = check(&validate, &site, &panel("transforms/old.js", ""));
    assert!(!error);
    // A file that would not land is not read from the workspace.
    let (text, error) = check(&validate, &site, &panel("transforms/tool.exe", ""));
    assert!(error, "{text}");
    assert!(text.starts_with(&format!("board: {NOT_CLEAN}\n")), "{text}");
    assert!(text.contains("/transforms/count/src"), "{text}");
    let (text, error) = check(&validate, &site, &panel("transforms/count.js", "warn"));
    assert!(!error);
    let worth = format!("board: {CLEAN} Worth fixing first:\n");
    assert!(
        text.starts_with(&worth) && text.contains("a warning"),
        "{text}"
    );
    let (text, error) = check(&validate, &site, &json!("not a panel"));
    assert!(error && text.contains("not a panel"), "{text}");
}

#[test]
fn local_panels_are_checked_in_their_own_folder() {
    let temp = tempfile::tempdir().unwrap();
    let site = site(temp.path(), PanelStorage::Local);
    put(
        &site.work,
        ".polywright/local/panels/board/transforms/deep/count.js",
        "x",
    );
    let found = landing(&site.work, PanelStorage::Local, "board");
    assert_eq!(
        found.into_iter().collect::<Vec<_>>(),
        [".polywright/local/panels/board/transforms/deep/count.js"]
    );
    let (_, error) = check(&validator(), &site, &panel("transforms/deep/count.js", ""));
    assert!(!error);
}

/// What the server answers each of `lines`, one answer per line.
fn served(lines: &[&str]) -> Vec<Value> {
    let temp = tempfile::tempdir().unwrap();
    let site = site(temp.path(), PanelStorage::Committed);
    let input = lines.join("\n");
    let mut output = Vec::new();
    serve(&validator(), &site, input.as_bytes(), &mut output).unwrap();
    String::from_utf8(output)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

#[test]
fn the_server_speaks_mcp_over_lines() {
    let call = json!({
        "jsonrpc": "2.0", "id": 4, "method": "tools/call",
        "params": {"name": TOOL, "arguments": panel("transforms/none.js", "")}
    })
    .to_string();
    let answers = served(&[
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26"}}"#,
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        "",
        r#"{"jsonrpc":"2.0","id":2,"method":"ping"}"#,
        r#"{"jsonrpc":"2.0","id":3,"method":"tools/list"}"#,
        &call,
        r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"other"}}"#,
        r#"{"jsonrpc":"2.0","id":6,"method":"resources/list"}"#,
        "not json",
        r#"{"jsonrpc":"2.0","id":7,"method":"initialize"}"#,
    ]);
    assert_eq!(answers.len(), 8, "a notification has no answer");
    assert_eq!(answers[0]["id"], 1);
    assert_eq!(answers[0]["result"]["protocolVersion"], "2025-03-26");
    assert_eq!(answers[0]["result"]["serverInfo"]["name"], SERVER);
    assert_eq!(answers[1]["result"], json!({}));
    assert_eq!(answers[2]["result"]["tools"][0], tool_spec());
    let result = &answers[3]["result"];
    assert_eq!(result["isError"], true);
    let text = result["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("no transforms/none.js"), "{text}");
    assert_eq!(answers[4]["error"]["code"], -32602);
    assert_eq!(answers[5]["error"]["code"], -32601);
    assert_eq!(answers[6]["error"]["code"], -32700);
    assert_eq!(answers[6]["id"], Value::Null);
    assert_eq!(answers[7]["result"]["protocolVersion"], PROTOCOL);
}

#[test]
fn a_builder_graph_gets_the_check_on_its_building_stages() {
    let mut graph = json!({
        "tool_permissions": {"shell": "deny"},
        "stages": [
            {"name": "build"},
            {"name": "build_panel", "tools": ["read_file"]},
            {"name": "check", "tools": ["read_file"]},
            {"name": "check"},
            {"name": "summary", "tools": ["submit_output"]}
        ]
    });
    let site = CheckSite {
        work: "/work".into(),
        project: "/project".into(),
        storage: PanelStorage::Local,
    };
    with_check_tool(&mut graph, Path::new("/bin/polywright"), &site);
    assert_eq!(
        graph["mcp_servers"],
        json!([{
            "name": "polywright",
            "command": "/bin/polywright",
            "args": ["panel-check-mcp", "--work", "/work", "--project", "/project", "--storage", "local"]
        }])
    );
    assert_eq!(tool_name(), "polywright__check_panel");
    assert_eq!(graph["tool_permissions"][tool_name()], "allow");
    assert_eq!(graph["stages"][1]["tools"][1], tool_name());
    assert_eq!(graph["stages"][2]["tools"][1], tool_name());
    assert!(graph["stages"][3].get("tools").is_none());
    assert_eq!(graph["stages"][4]["tools"], json!(["submit_output"]));
    assert!(graph["stages"][0].get("tools").is_none());
}

#[test]
fn the_server_is_this_program_with_its_storage_in_words() {
    assert!(own_program().exists());
    assert_eq!(storage_of("committed"), Some(PanelStorage::Committed));
    assert_eq!(storage_of("local"), Some(PanelStorage::Local));
    assert_eq!(storage_of("elsewhere"), None);
}

/// A writer that refuses to write, or to flush.
struct Refusing {
    flush_only: bool,
}

impl Write for Refusing {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self.flush_only {
            true => Ok(buf.len()),
            false => Err(io::Error::other("full")),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        Err(io::Error::other("closed"))
    }
}

#[test]
fn the_server_stops_when_its_streams_fail() {
    let temp = tempfile::tempdir().unwrap();
    let site = site(temp.path(), PanelStorage::Committed);
    let ping = r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#;
    let validate = validator();
    let mut sink = Vec::new();
    assert!(serve(&validate, &site, &b"\xff\n"[..], &mut sink).is_err());
    for flush_only in [false, true] {
        let mut out = Refusing { flush_only };
        assert!(serve(&validate, &site, ping.as_bytes(), &mut out).is_err());
    }
}
