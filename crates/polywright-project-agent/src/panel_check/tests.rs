use std::io::{self, Write};
use std::path::Path;
use std::time::Duration;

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
        look_wait: Duration::ZERO,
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
        jobs: Vec::new(),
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
            {"name": "build_panel", "tools": ["read_file"],
             "system_prompt": "Check it with polywright__check_panel, then submit.",
             "output": {"format": "json"}},
            {"name": "check", "tools": ["read_file"]},
            {"name": "check"},
            {"name": "summary", "tools": ["submit_output"], "list": [1, "polywright__read_recipe"]}
        ]
    });
    let site = CheckSite {
        work: "/work".into(),
        project: "/project".into(),
        storage: PanelStorage::Local,
        look_wait: Duration::ZERO,
    };
    let server = SERVER;
    assert_eq!(server, "polywright");
    with_check_tool(&mut graph, Path::new("/bin/polywright"), &site);
    assert_eq!(
        graph["mcp_servers"],
        json!([{
            "name": server,
            "command": "/bin/polywright",
            "args": ["panel-check-mcp", "--work", "/work", "--project", "/project", "--storage", "local"]
        }])
    );
    let tool = tool_name(server);
    assert_eq!(tool, format!("{server}__check_panel"));
    let validator = validate_tool_name(server);
    let mut tools = vec![
        tool.clone(),
        recipe_tool_name(server),
        guide_tool_name(server),
        validator.clone(),
    ];
    tools.extend(crate::panel_tools::tool_names(server));
    assert_eq!(check_tools(server), tools);
    for name in check_tools(server) {
        assert_eq!(graph["tool_permissions"][name], "allow");
    }
    assert_eq!(graph["stages"][1]["tools"][1], tool);
    // The check stage routes what PolyWright judged: it isn't given the check.
    assert_eq!(graph["stages"][2]["tools"], json!(["read_file"]));
    assert!(graph["stages"][2].get("tool_routing").is_none());
    assert!(graph["stages"][3].get("tools").is_none());
    assert_eq!(graph["stages"][4]["tools"], json!(["submit_output"]));
    assert!(graph["stages"][0].get("tools").is_none());
    // Only a builder is judged by the check when it submits, so it is given
    // the validator too.
    assert_eq!(graph["stages"][1]["tools"][4], validator);
    assert_eq!(graph["stages"][1]["tools"][3], guide_tool_name(server));
    assert_eq!(
        graph["stages"][1]["output"],
        json!({"format": "json", "validator_tool": {"tool": validator, "content_arg": "submission"}})
    );
    assert!(graph["stages"][2].get("output").is_none());
    // Their answers land in regions of their own, not the conversation.
    let recipe = recipe_tool_name(server);
    let guide = guide_tool_name(server);
    assert_eq!(
        graph["stages"][1]["tool_routing"]["tool_regions"],
        json!({tool.clone(): "checks", recipe: "recipes_read", guide: "guides_read", validator.clone(): "checks"})
    );
    // Its prompts name its tools as it serves them.
    assert_eq!(
        graph["stages"][1]["system_prompt"],
        format!("Check it with {server}__check_panel, then submit.")
    );
    assert_eq!(
        graph["stages"][4]["list"],
        json!([1, format!("{server}__read_recipe")])
    );
}

#[test]
fn a_submission_is_judged_by_the_check() {
    let temp = tempfile::tempdir().unwrap();
    let site = site(temp.path(), PanelStorage::Committed);
    let validate = validator();
    put(
        &site.work,
        ".polywright/panels/board/transforms/count.js",
        "export function run() { return {}; }",
    );
    let args = panel(&site, "transforms/count.js", "Counts.");
    let submission = |answer: Value| json!({SUBMISSION: answer.to_string()});
    let clean = super::validate(&validate, None, &site, &submission(args.clone()));
    assert_eq!(clean, json!({"ok": true}));
    // One whose file doesn't check is refused with the check's report.
    let missing = json!({"id": "nothing", "title": "Nothing"});
    let refused = super::validate(&validate, None, &site, &submission(missing));
    assert_eq!(refused["ok"], false);
    let reason = refused["reason"].as_str().unwrap();
    assert!(reason.starts_with("nothing: Not clean yet"), "{reason}");
    // Each refusal is counted, with the last one whole; an acceptance
    // clears the count.
    let missing = json!({"id": "nothing", "title": "Nothing"});
    super::validate(&validate, None, &site, &submission(missing));
    let counted = crate::refusals::read(&site.work, "nothing", None).expect("counted");
    assert_eq!((counted.count, counted.last.as_str()), (2, reason.trim()));
    crate::refusals::record(&site.work, "board", None, "an earlier refusal");
    super::validate(&validate, None, &site, &submission(args.clone()));
    assert_eq!(crate::refusals::read(&site.work, "board", None), None);
    // And one that isn't an object at all.
    for not_one in [
        json!({SUBMISSION: "[1]"}),
        json!({SUBMISSION: "{"}),
        json!({}),
    ] {
        assert_eq!(
            super::validate(&validate, None, &site, &not_one),
            json!({"ok": false, "reason": NOT_AN_ANSWER})
        );
    }
    // Over MCP, a verdict is the call's text, never an error.
    let call = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                      "params": {"name": VALIDATE_TOOL, "arguments": submission(args)}});
    let mut output = Vec::new();
    serve(
        &validate,
        None,
        &site,
        call.to_string().as_bytes(),
        &mut output,
    )
    .unwrap();
    let answer: Value = serde_json::from_slice(&output).unwrap();
    assert_eq!(answer["result"]["isError"], false);
    assert_eq!(answer["result"]["content"][0]["text"], r#"{"ok":true}"#);
}

#[test]
fn a_submission_that_works_is_not_accepted_until_its_look_is() {
    let temp = tempfile::tempdir().unwrap();
    let mut site = site(temp.path(), PanelStorage::Committed);
    site.look_wait = Duration::from_secs(30);
    let validate = validator();
    let runner = &pipeui_wasm::WasmRunner::new(pipeui_wasm::RunnerOptions::default());
    let doc = json!({"pipeui": 1, "ui": {"kind": "text", "id": "t", "text": "Hi"}});
    let file = crate::pipeline::panel_file(site.storage, "board");
    put(&site.work, &file, &doc.to_string());
    let hash = panel_hash(&doc.to_string());
    let asked = json!({"id": "board", "title": "Board", "description": "Hi."});
    // PolyWright judged this file: its look needs work.
    let verdict = |judged| look_desk::LookVerdict {
        hash: hash.clone(),
        judged,
        problems: vec!["The text is clipped.".to_owned()],
        polish: Vec::new(),
        summary: "Cramped.".to_owned(),
    };
    look_desk::write_verdict(&site.work, "board", &verdict(look_desk::Judged::Repair));
    let submit = || json!({SUBMISSION: asked.to_string()});
    let refused = super::validate(&validate, Some(runner), &site, &submit());
    let text = refused["reason"].as_str().unwrap_or_default();
    assert_eq!(refused["ok"], false);
    assert!(text.starts_with("board: Not clean yet: it works"), "{text}");
    assert!(text.contains("- The text is clipped."));
    // A check as the builder works never asks for a look, nor waits on
    // one, but says again what blocks this very file: what it last said
    // keeps the findings, for whoever finishes the panel.
    let (text, error) = check(&validate, Some(runner), &site, &asked);
    assert!(error, "{text}");
    assert!(text.starts_with("board: Not clean yet: it works"), "{text}");
    assert!(text.contains("- The text is clipped."), "{text}");
    let last = std::fs::read_to_string(site.work.join(super::last_file("board"))).unwrap();
    assert_eq!(last, text);
    // Once the file changes, the check doesn't know its look.
    let changed = json!({"pipeui": 1, "ui": {"kind": "text", "id": "t", "text": "Hello"}});
    put(&site.work, &file, &changed.to_string());
    let (text, error) = check(&validate, Some(runner), &site, &asked);
    assert!(!error, "{text}");
    assert!(text.starts_with("board: Clean"), "{text}");
    put(&site.work, &file, &doc.to_string());
    // Without a runner the panel isn't used, so its look isn't asked.
    assert_eq!(
        super::validate(&validate, None, &site, &submit())["ok"],
        true
    );
    // Looked at and found right, it is accepted.
    look_desk::write_verdict(&site.work, "board", &verdict(look_desk::Judged::Good));
    let accepted = super::validate(&validate, Some(runner), &site, &submit());
    assert_eq!(accepted, json!({"ok": true}));
    // Found only in need of polish, it is accepted too.
    let polished = look_desk::LookVerdict {
        problems: Vec::new(),
        polish: vec!["heading: `t` repeats the title.".to_owned()],
        ..verdict(look_desk::Judged::Good)
    };
    look_desk::write_verdict(&site.work, "board", &polished);
    let accepted = super::validate(&validate, Some(runner), &site, &submit());
    assert_eq!(accepted, json!({"ok": true}));
}

#[test]
fn a_check_as_the_builder_works_asks_for_no_look() {
    let temp = tempfile::tempdir().unwrap();
    let mut site = site(temp.path(), PanelStorage::Committed);
    site.look_wait = Duration::from_secs(30);
    let runner = &pipeui_wasm::WasmRunner::new(pipeui_wasm::RunnerOptions::default());
    let doc = json!({"pipeui": 1, "ui": {"kind": "text", "id": "t", "text": "Hi"}});
    let file = crate::pipeline::panel_file(site.storage, "board");
    put(&site.work, &file, &doc.to_string());
    let asked = json!({"id": "board", "title": "Board", "description": "Hi."});
    let (text, error) = check(&validator(), Some(runner), &site, &asked);
    assert!(!error, "{text}");
    let request = site
        .work
        .join(look_desk::LOOK_DIR)
        .join("board.request.json");
    assert!(!request.exists(), "no look was asked for");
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
    assert_eq!(recipe_tool_name("polywright"), "polywright__read_recipe");
}

#[test]
fn a_builder_reads_a_topic_of_the_panel_format_when_it_needs_it() {
    let temp = tempfile::tempdir().unwrap();
    let site = site(temp.path(), PanelStorage::Committed);
    let input = [
        r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#,
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"read_guide","arguments":{"topic":"button"}}}"#,
        r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"read_guide","arguments":{"topic":"nope"}}}"#,
        r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"read_guide","arguments":{}}}"#,
    ]
    .join("\n");
    let mut output = Vec::new();
    serve(&validator(), None, &site, input.as_bytes(), &mut output).unwrap();
    let answers: Vec<Value> = String::from_utf8(output)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let names: Vec<&str> = answers[0]["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect();
    assert_eq!(names[..4], [TOOL, RECIPE_TOOL, GUIDE_TOOL, VALIDATE_TOOL]);
    // Then the structured panel tools.
    assert_eq!(names[4..], crate::panel_tools::TOOLS);
    assert_eq!(
        guide_tool_spec()["inputSchema"]["required"],
        json!(["topic"])
    );
    let whole = answers[1]["result"]["content"][0]["text"].as_str().unwrap();
    // A button a block builds says so first.
    assert!(whole.starts_with("Built for you: "), "{whole}");
    assert!(whole.contains("\n\n## button"), "{whole}");
    assert_eq!(answers[1]["result"]["isError"], false);
    for missing in [&answers[2], &answers[3]] {
        let text = missing["result"]["content"][0]["text"].as_str().unwrap();
        assert!(text.starts_with("There is no guide topic"), "{text}");
        assert!(text.contains("The topics are: example, elements"), "{text}");
        assert_eq!(missing["result"]["isError"], true);
    }
    assert_eq!(guide_tool_name("polywright"), "polywright__read_guide");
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

#[test]
fn an_editor_that_could_save_the_wrong_item_does_not_check() {
    let temp = tempfile::tempdir().unwrap();
    let site = site(temp.path(), PanelStorage::Committed);
    let validate = validator();
    let hero = json!({
        "pipeui": 1, "edits": ["hero"],
        "ui": {"kind": "form", "id": "fields", "schema": "hero"},
        "sinks": {"update": {"kind": "item_update", "of": "hero"}},
        "pipes": [{"from": "fields.submit", "to": "update.update"}]
    });
    put(
        &site.work,
        ".polywright/panels/hero.json",
        &hero.to_string(),
    );
    let (text, error) = check(
        &validate,
        None,
        &site,
        &json!({"id": "hero", "title": "Hero"}),
    );
    assert!(error, "{text}");
    assert!(text.starts_with(&format!("hero: {NOT_CLEAN}\n")), "{text}");
    assert!(
        text.contains("nothing says which item it has open"),
        "{text}"
    );
}
