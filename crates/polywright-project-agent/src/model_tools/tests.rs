//! `models-mcp`: the agent creator's model tools over JSON-RPC.

use std::time::Duration;

use leviath_core::mime::MimeRegistry;
use polywright_core::capability::{ModelInfo, ProviderAuth, ProviderInfo};
use polywright_testkit::{tracing_guard, wait_until};

use super::*;

fn desk(dir: &Path) -> ModelDesk {
    let desk = ModelDesk {
        dir: dir.join("desk"),
    };
    let snapshot = ModelSnapshot {
        models: vec![ModelInfo {
            provider: "google".to_string(),
            model: "lyria-3".to_string(),
            display_name: None,
            input_types: vec!["text/*".to_string()],
            output_types: vec!["audio/*".to_string()],
            supports_tools: false,
            context_window: None,
            configured: true,
            pricing: None,
        }],
        providers: vec![ProviderInfo {
            id: "google".to_string(),
            name: "Google".to_string(),
            auth: ProviderAuth::ApiKey,
            configured: true,
        }],
        order: vec!["google".to_string()],
        unfit: Vec::new(),
        mime_rows: ModelSnapshot::rows_of(&MimeRegistry::builtin()),
    };
    desk.write_snapshot(&snapshot).unwrap();
    desk
}

/// Every answer `serve` gives `lines`, waiting `wait` for a registration.
fn served(desk: &ModelDesk, wait: Duration, lines: &[Value]) -> Vec<Value> {
    let mut input: String = lines.iter().map(|line| format!("{line}\n")).collect();
    input.push_str("\n{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n");
    let mut out = Vec::new();
    serve(desk, wait, input.as_bytes(), &mut out).unwrap();
    String::from_utf8(out)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn call(id: u64, name: &str, arguments: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "method": "tools/call", "params": {"name": name, "arguments": arguments}})
}

fn text(answer: &Value) -> (&str, bool) {
    let result = &answer["result"];
    (
        result["content"][0]["text"].as_str().unwrap(),
        result["isError"].as_bool().unwrap(),
    )
}

#[test]
fn it_initializes_lists_both_tools_and_answers_pings() {
    let dir = tempfile::tempdir().unwrap();
    let desk = desk(dir.path());
    let answers = served(
        &desk,
        Duration::ZERO,
        &[
            json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-03-26"}}),
            json!({"jsonrpc": "2.0", "id": 2, "method": "initialize"}),
            json!({"jsonrpc": "2.0", "id": 3, "method": "tools/list"}),
            json!({"jsonrpc": "2.0", "id": 4, "method": "ping"}),
        ],
    );
    assert_eq!(answers.len(), 4);
    assert_eq!(answers[0]["result"]["protocolVersion"], "2025-03-26");
    assert_eq!(answers[0]["result"]["serverInfo"]["name"], MODEL_SERVER);
    assert_eq!(answers[1]["result"]["protocolVersion"], PROTOCOL);
    let names: Vec<&str> = answers[2]["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        vec![
            FIND_MODELS,
            REGISTER_MIME_TYPE,
            CHECK_DESIGN,
            DESIGN_REFUSAL
        ]
    );
    assert_eq!(answers[3]["result"], json!({}));
}

#[test]
fn find_models_answers_from_the_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let desk = desk(dir.path());
    let answers = served(
        &desk,
        Duration::ZERO,
        &[
            call(
                1,
                FIND_MODELS,
                json!({"mime": "audio/*", "direction": "write", "purpose": "sound_effect"}),
            ),
            call(
                2,
                FIND_MODELS,
                json!({"mime": "application/toml", "direction": "read"}),
            ),
            call(3, FIND_MODELS, json!({"mime": "audio/*"})),
        ],
    );
    let (sfx, error) = text(&answers[0]);
    assert!(!error);
    assert!(
        sfx.contains("lyria-3 (google): known not to do sound_effect: never declare it"),
        "{sfx}"
    );
    let (toml, error) = text(&answers[1]);
    assert!(!error);
    assert!(toml.contains("is text"), "{toml}");
    let (bad, error) = text(&answers[2]);
    assert!(error);
    assert!(bad.contains("\"direction\""), "{bad}");
    // Without a snapshot it says so.
    let empty = ModelDesk {
        dir: dir.path().join("none"),
    };
    let (missing, error) = find_models(&empty, &json!({"mime": "audio/*", "direction": "read"}));
    assert!(error);
    assert!(missing.contains("no model snapshot"), "{missing}");
    std::fs::create_dir_all(&empty.dir).unwrap();
    std::fs::write(empty.dir.join(SNAPSHOT_FILE), "{").unwrap();
    let (broken, error) = find_models(&empty, &json!({"mime": "audio/*", "direction": "read"}));
    assert!(error);
    assert!(broken.contains("doesn't read"), "{broken}");
}

#[test]
fn register_mime_type_hands_the_request_to_the_app_and_answers_with_its_answer() {
    let dir = tempfile::tempdir().unwrap();
    let desk = desk(dir.path());
    let app = {
        let desk = desk.clone();
        std::thread::spawn(move || {
            let mut asked = Vec::new();
            wait_until("a registration", &mut || {
                asked = requests(&desk);
                !asked.is_empty()
            });
            let (id, registration) = asked.remove(0);
            assert_eq!(registration.mime, "chemical/x-pdb");
            assert_eq!(registration.extensions, vec!["pdb".to_string()]);
            assert!(!registration.user_confirmed);
            let answer = Registered {
                text: "Registered chemical/x-pdb.".to_string(),
                error: false,
            };
            write_answer(&desk, &id, &answer);
            // Answered requests are not asked again.
            assert!(requests(&desk).is_empty());
        })
    };
    let answers = served(
        &desk,
        Duration::from_secs(30),
        &[call(
            1,
            REGISTER_MIME_TYPE,
            json!({"mime": "chemical/x-pdb", "family": "text", "is_text": true, "extensions": ["pdb"], "why": "protein structures"}),
        )],
    );
    app.join().unwrap();
    assert_eq!(text(&answers[0]), ("Registered chemical/x-pdb.", false));
}

#[test]
fn a_registration_nobody_answers_times_out_and_bad_ones_say_what_to_pass() {
    let dir = tempfile::tempdir().unwrap();
    let desk = desk(dir.path());
    let answers = served(
        &desk,
        Duration::ZERO,
        &[
            call(
                1,
                REGISTER_MIME_TYPE,
                json!({"mime": "chemical/x-pdb", "family": "text", "is_text": true}),
            ),
            call(2, REGISTER_MIME_TYPE, json!({"mime": "chemical/x-pdb"})),
        ],
    );
    let (late, error) = text(&answers[0]);
    assert!(error);
    assert!(late.contains("didn't answer in time"), "{late}");
    let (bad, error) = text(&answers[1]);
    assert!(error);
    assert!(bad.contains("\"family\""), "{bad}");
    // A desk that can't be written to can't be asked.
    let file = dir.path().join("file");
    std::fs::write(&file, "").unwrap();
    let blocked = ModelDesk { dir: file };
    let registration: Registration =
        serde_json::from_value(json!({"mime": "a/b", "family": "text", "is_text": true})).unwrap();
    let answer = register(&blocked, &registration, Duration::ZERO, REGISTER_POLL);
    assert!(answer.error);
    assert!(answer.text.contains("couldn't be asked"), "{}", answer.text);
    // Nor answered: that is only logged.
    let _t = tracing_guard();
    write_answer(
        &blocked,
        "x",
        &Registered {
            text: String::new(),
            error: false,
        },
    );
}

#[test]
fn check_design_hands_the_submission_to_the_app_and_answers_with_its_verdict() {
    let dir = tempfile::tempdir().unwrap();
    let desk = desk(dir.path());
    let app = {
        let desk = desk.clone();
        std::thread::spawn(move || {
            let mut asked = Vec::new();
            wait_until("a design check", &mut || {
                asked = design_requests(&desk);
                !asked.is_empty()
            });
            let request = asked.remove(0);
            assert_eq!(request.submission, "{\"id\": \"x\"}");
            // The stage Leviath's validator call names comes with it.
            assert_eq!(request.stage, "fix_design");
            let verdict = json!({"ok": false, "reason": "Fix the id."});
            write_design_answer(&desk, &request.id, &verdict);
            // Answered checks are not asked again.
            assert!(design_requests(&desk).is_empty());
        })
    };
    let answers = served(
        &desk,
        Duration::from_secs(30),
        &[call(
            1,
            CHECK_DESIGN,
            json!({"submission": "{\"id\": \"x\"}", "stage": "fix_design"}),
        )],
    );
    app.join().unwrap();
    let (text, error) = text(&answers[0]);
    assert!(!error);
    let verdict: Value = serde_json::from_str(text).unwrap();
    assert_eq!(verdict, json!({"ok": false, "reason": "Fix the id."}));
}

#[test]
fn a_design_check_nobody_answers_or_that_cannot_be_asked_passes() {
    let dir = tempfile::tempdir().unwrap();
    let desk = desk(dir.path());
    let poll = Duration::from_millis(1);
    let verdict = check_design(&desk, &json!({}), Duration::ZERO, poll);
    assert_eq!(verdict, json!({"ok": true}));
    // An answer that isn't a verdict is no answer. A check that names no
    // stage is the design stage's.
    let request = design_requests(&desk).remove(0);
    assert_eq!(request.stage, DESIGN_STAGE);
    let id = request.id;
    std::fs::write(desk.design_file(&id, "answer"), "{\"maybe\": 1}").unwrap();
    assert!(design_requests(&desk).is_empty());
    // A desk whose folder can't be made can't be asked.
    let blocked = ModelDesk {
        dir: dir.path().join("file"),
    };
    std::fs::write(&blocked.dir, "").unwrap();
    let verdict = check_design(&blocked, &json!({"submission": "{}"}), Duration::ZERO, poll);
    assert_eq!(verdict, json!({"ok": true}));
    // Nor answered: the failure is only logged.
    let _trace = tracing_guard();
    write_design_answer(&blocked, "1", &json!({"ok": true}));
    // A request that isn't JSON, or has no submission, is not one.
    let folder = desk.dir.join(DESIGNS_DIR);
    std::fs::write(folder.join("a.request.json"), "nope").unwrap();
    std::fs::write(folder.join("b.request.json"), "{}").unwrap();
    std::fs::write(folder.join("c.txt"), "{}").unwrap();
    std::fs::create_dir(folder.join("d.request.json")).unwrap();
    assert!(design_requests(&desk).is_empty());
}

#[test]
fn design_refusal_serves_the_last_refusal_the_app_kept_by_region() {
    let dir = tempfile::tempdir().unwrap();
    let desk = desk(dir.path());
    let part = |name: &str| call(1, DESIGN_REFUSAL, json!({ PART_ARG: name }));
    let [design, problems] = REFUSAL_REGIONS;
    // Nothing refused yet: an empty answer, which leaves Leviath's region
    // as it was.
    let answers = served(&desk, Duration::ZERO, &[part(design)]);
    assert_eq!(text(&answers[0]), ("", false));
    write_refusal(&desk, "{\"id\": \"x\"}", "- Fix the id.");
    let answers = served(&desk, Duration::ZERO, &[part(design), part(problems)]);
    assert_eq!(text(&answers[0]), ("{\"id\": \"x\"}", false));
    assert_eq!(text(&answers[1]), ("- Fix the id.", false));
    // A later refusal replaces it.
    write_refusal(&desk, "{}", "- Name it.");
    let answers = served(&desk, Duration::ZERO, &[part(design)]);
    assert_eq!(text(&answers[0]), ("{}", false));
    // A part that is no region is an error saying what to pass.
    let answers = served(&desk, Duration::ZERO, &[part("nope")]);
    let (said, error) = text(&answers[0]);
    assert!(error);
    assert!(said.contains("refused_design, design_problems"), "{said}");
    // A desk where it can't be kept only logs it.
    let blocked = ModelDesk {
        dir: dir.path().join("file"),
    };
    std::fs::write(&blocked.dir, "").unwrap();
    let _trace = tracing_guard();
    write_refusal(&blocked, "{}", "- x");
    assert_eq!(design_refusal(&blocked, &json!({ PART_ARG: design })).0, "");
}

#[test]
fn unknown_methods_tools_and_garbage_are_errors() {
    let dir = tempfile::tempdir().unwrap();
    let desk = desk(dir.path());
    let mut out = Vec::new();
    let input = "not json\n{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"nope\"}\n";
    serve(&desk, Duration::ZERO, input.as_bytes(), &mut out).unwrap();
    let answers = served(&desk, Duration::ZERO, &[call(2, "nope", json!({}))]);
    let text = String::from_utf8(out).unwrap();
    assert!(text.contains("-32700"), "{text}");
    assert!(text.contains("there is no method"), "{text}");
    assert_eq!(answers[0]["error"]["code"], -32602);
}

#[test]
fn a_desk_names_its_server_arguments_and_new_desks_differ() {
    let dir = tempfile::tempdir().unwrap();
    let one = new_desk(dir.path());
    assert!(one.dir.starts_with(dir.path().join(DESKS_DIR)));
    assert_eq!(
        one.args(),
        vec![
            COMMAND.to_string(),
            "--desk".to_string(),
            one.dir.display().to_string()
        ]
    );
    std::thread::sleep(Duration::from_millis(2));
    assert_ne!(new_desk(dir.path()), one);
}

#[test]
fn registrations_waiting_on_a_desk_are_read_in_order_and_the_rest_passed_over() {
    let dir = tempfile::tempdir().unwrap();
    let desk = desk(dir.path());
    let requests = desk.dir.join(REQUESTS_DIR);
    std::fs::create_dir_all(&requests).unwrap();
    let asked = |mime: &str| json!({"mime": mime, "family": "Text", "is_text": true}).to_string();
    std::fs::write(requests.join("2.request.json"), asked("chemical/x-b")).unwrap();
    std::fs::write(requests.join("1.request.json"), asked("chemical/x-a")).unwrap();
    // Answered, not a registration, not a request, and not a file.
    std::fs::write(requests.join("3.request.json"), asked("chemical/x-c")).unwrap();
    std::fs::write(requests.join("3.answer.json"), "{}").unwrap();
    std::fs::write(requests.join("4.request.json"), "{\"mime\": 4}").unwrap();
    std::fs::write(requests.join("notes.txt"), "x").unwrap();
    std::fs::create_dir_all(requests.join("5.request.json")).unwrap();
    let waiting: Vec<(String, String)> = super::requests(&desk)
        .into_iter()
        .map(|(id, registration)| (id, registration.mime))
        .collect();
    assert_eq!(
        waiting,
        [
            ("1".to_string(), "chemical/x-a".to_string()),
            ("2".to_string(), "chemical/x-b".to_string()),
        ]
    );
}

#[test]
fn a_connection_that_breaks_ends_the_server_with_the_error() {
    use crate::context_mcp::tests::Breaks;
    let dir = tempfile::tempdir().unwrap();
    let desk = desk(dir.path());
    let hello = "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{}}\n";
    for flush_only in [false, true] {
        let mut out = Breaks { flush_only };
        assert!(serve(&desk, Duration::ZERO, hello.as_bytes(), &mut out).is_err());
    }
    let mut out = Vec::new();
    assert!(serve(&desk, Duration::ZERO, &[0xff, b'\n'][..], &mut out).is_err());
}
