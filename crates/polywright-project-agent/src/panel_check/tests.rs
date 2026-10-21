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

/// The check's arguments for the panel `board`, described as
/// `description`, whose file at `site` its transform reads `src` from.
fn panel(site: &CheckSite, src: &str, description: &str) -> Value {
    let document = json!({
        "pipeui": 1,
        "ui": {"kind": "text", "id": "t"},
        "transforms": {"count": {"kind": "js", "src": src}}
    });
    let file = crate::pipeline::panel_file(site.storage, "board");
    put(&site.work, &file, &document.to_string());
    json!({"id": "board", "title": "Board", "description": description})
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
    let (text, error) = check(
        &validate,
        None,
        &site,
        &panel(&site, "transforms/count.js", ""),
    );
    assert_eq!(
        (text.as_str(), error),
        (format!("board: {CLEAN}").as_str(), false)
    );
    // From the project when the workspace has none of it.
    let (_, error) = check(
        &validate,
        None,
        &site,
        &panel(&site, "transforms/old.js", ""),
    );
    assert!(!error);
    // A file that would not land is not read from the workspace.
    let (text, error) = check(
        &validate,
        None,
        &site,
        &panel(&site, "transforms/tool.exe", ""),
    );
    assert!(error, "{text}");
    assert!(text.starts_with(&format!("board: {NOT_CLEAN}\n")), "{text}");
    assert!(text.contains("/transforms/count/src"), "{text}");
    let (text, error) = check(
        &validate,
        None,
        &site,
        &panel(&site, "transforms/count.js", "warn"),
    );
    assert!(!error);
    let worth = format!("board: {CLEAN} Worth fixing first:\n");
    assert!(
        text.starts_with(&worth) && text.contains("a warning"),
        "{text}"
    );
    let (text, error) = check(&validate, None, &site, &json!("not a panel"));
    assert!(error && text.starts_with(ASK_BY_ID), "{text}");
}

#[test]
fn a_check_is_asked_by_id_or_path_and_says_where_the_json_slips() {
    let temp = tempfile::tempdir().unwrap();
    let site = site(temp.path(), PanelStorage::Committed);
    let validate = validator();
    let document = json!({"pipeui": 1, "title": "Its own", "ui": {"kind": "text", "id": "t"}});
    put(
        &site.work,
        ".polywright/panels/board.json",
        &format!("{document}}}"),
    );
    let (text, error) = check(&validate, None, &site, &json!({"id": "board"}));
    assert!(error, "{text}");
    assert!(text.contains("isn't JSON: line 1, column"), "{text}");
    assert!(text.contains("an extra closing `}` at the end"), "{text}");
    // Fixed, it checks, with its file's own title when none is given.
    put(
        &site.work,
        ".polywright/panels/board.json",
        &document.to_string(),
    );
    assert_eq!(
        check(&validate, None, &site, &json!({"id": "board"})),
        (format!("board: {CLEAN}"), false)
    );
    // Another file, by its path: its id is its name.
    put(&site.work, "drafts/chart.json", &document.to_string());
    let (text, error) = check(
        &validate,
        None,
        &site,
        &json!({"path": "drafts/chart.json"}),
    );
    assert_eq!((text, error), (format!("chart: {CLEAN}"), false));
    for path in ["../out.json", "/etc/x.json", ""] {
        let (text, error) = check(&validate, None, &site, &json!({"path": path}));
        assert!(
            error && text.contains("not a path inside the workspace"),
            "{text}"
        );
    }
    let (text, error) = check(&validate, None, &site, &json!({}));
    assert_eq!((text.as_str(), error), (ASK_BY_ID, true));
}

#[test]
fn a_panel_far_smaller_than_its_brief_is_warned_about_as_a_placeholder() {
    let temp = tempfile::tempdir().unwrap();
    let site = site(temp.path(), PanelStorage::Committed);
    let stub = json!({"pipeui": 1, "ui": {"kind": "text", "text": "hi"}});
    put(
        &site.work,
        ".polywright/panels/editor.json",
        &stub.to_string(),
    );
    let brief = PanelBrief {
        id: "editor".to_string(),
        title: "Editor".to_string(),
        brief: "A level editor: a table of tiles, Buttons to save and load, a graph of the \
                rooms and some text."
            .to_string(),
        facts: String::new(),
        recipe: String::new(),
    };
    let bad = PanelBrief {
        id: "Bad Id".to_string(),
        ..brief.clone()
    };
    write_briefs(&site.work, &[brief.clone(), bad]);
    assert!(!site.work.join(BRIEFS_DIR).join("Bad Id.md").exists());
    let (text, error) = check(&validator(), None, &site, &json!({"id": "editor"}));
    assert!(!error, "a warning, never an error");
    assert!(
        text.starts_with(
            "editor: This looks like a placeholder; the brief asked for `table`, `button` and \
             `graph`, but the panel has 1 element (`text`)."
        ),
        "{text}"
    );
    assert!(text.ends_with(CLEAN), "{text}");
    // A panel that shows what was asked is not.
    let full = json!({"ui": {"kind": "tabs", "children": [
        {"kind": "table"}, {"kind": "button"}, {"kind": "graph"}, [{"kind": "nothing"}]
    ]}});
    assert_eq!(placeholder(&full, "a table, a button and a graph"), None);
    // Nor is a brief that names fewer than two elements.
    assert_eq!(placeholder(&stub, "Some text and a table."), None);
    let two = placeholder(&json!({"ui": 3}), "a chart, a form, and charts").unwrap();
    assert!(two.contains("asked for `chart` and `form`,"), "{two}");
    assert!(two.contains("the panel has no elements."), "{two}");
    let some = json!({"ui": {"kind": "row", "children": [{"kind": "badge"}]}});
    let some = placeholder(&some, "a chart, a form, a table and a graph").unwrap();
    assert!(
        some.contains("the panel has 2 elements (`row`, `badge`)"),
        "{some}"
    );
    // A brief that can't be written leaves the check without it.
    let blocked = tempfile::tempdir().unwrap();
    put(blocked.path(), ".polywright/local/panel-check", "");
    write_briefs(blocked.path(), &[brief]);
    assert!(
        blocked
            .path()
            .join(".polywright/local/panel-check")
            .is_file()
    );
    assert!(BRIEFS_DIR.starts_with(crate::verdict::CHECK_DIR));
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
    let (_, error) = check(
        &validator(),
        None,
        &site,
        &panel(&site, "transforms/deep/count.js", ""),
    );
    assert!(!error);
}

/// What the server answers each of `lines`, one answer per line.
fn served(lines: &[&str]) -> Vec<Value> {
    let temp = tempfile::tempdir().unwrap();
    let site = site(temp.path(), PanelStorage::Committed);
    let input = lines.join("\n");
    let mut output = Vec::new();
    serve(&validator(), None, &site, input.as_bytes(), &mut output).unwrap();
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
        "params": {"name": TOOL, "arguments": {"id": "board"}}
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
    assert!(text.contains("board.json, isn't there"), "{text}");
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
fn a_builder_reads_a_recipe_whole_when_it_needs_it() {
    let temp = tempfile::tempdir().unwrap();
    let site = site(temp.path(), PanelStorage::Committed);
    let input = [
        r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#,
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"read_recipe","arguments":{"id":"item-board"}}}"#,
        r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"read_recipe","arguments":{"id":"nope"}}}"#,
    ]
    .join("\n");
    let mut output = Vec::new();
    serve(&validator(), None, &site, input.as_bytes(), &mut output).unwrap();
    let answers: Vec<Value> = String::from_utf8(output)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let tools = &answers[0]["result"]["tools"];
    assert_eq!(tools[1]["name"], RECIPE_TOOL);
    let whole = answers[1]["result"]["content"][0]["text"].as_str().unwrap();
    assert!(whole.starts_with("item-board: "), "{whole}");
    assert!(whole.contains("A complete panel in this recipe:"));
    assert_eq!(answers[1]["result"]["isError"], false);
    let missing = answers[2]["result"]["content"][0]["text"].as_str().unwrap();
    assert!(
        missing.starts_with("There is no recipe \"nope\""),
        "{missing}"
    );
    assert!(missing.contains("item-board"));
    assert_eq!(answers[2]["result"]["isError"], true);
    assert_eq!(recipe_tool_name(), "polywright__read_recipe");
}

#[test]
fn the_server_stops_when_its_streams_fail() {
    let temp = tempfile::tempdir().unwrap();
    let site = site(temp.path(), PanelStorage::Committed);
    let ping = r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#;
    let validate = validator();
    let mut sink = Vec::new();
    assert!(serve(&validate, None, &site, &b"\xff\n"[..], &mut sink).is_err());
    for flush_only in [false, true] {
        let mut out = Refusing { flush_only };
        assert!(serve(&validate, None, &site, ping.as_bytes(), &mut out).is_err());
    }
}
