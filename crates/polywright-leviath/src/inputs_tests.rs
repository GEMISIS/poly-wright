//! Tests for building GraphQL variables, held to Leviath's schema.

use std::collections::BTreeMap;
use std::path::PathBuf;

use apollo_compiler::response::JsonMap;
use apollo_compiler::schema::{ExtendedType, Type};
use apollo_compiler::{ExecutableDocument, Schema};

use super::*;
use crate::ops::SPAWN;

/// Leviath's SDL, copied from `../leviath/docs/schema/leviath.graphql`.
const SDL: &str = include_str!("../tests/fixtures/leviath.graphql");

/// Package D's coder graph, as JSON (generated from
/// `crates/polywright-agents/src/graphs/coder.toml`).
const CODER: &str = include_str!("../tests/fixtures/coder-graph.json");

pub fn coder() -> Value {
    serde_json::from_str(CODER).expect("graph")
}

pub fn request(graph: Value) -> TaskRequest {
    TaskRequest {
        inputs: Vec::new(),
        task: TaskId("task_1".into()),
        specialist: "coder".into(),
        title: "Add a clear-done button".into(),
        instructions: "Add a button that removes finished todos.".into(),
        constraints: vec![
            "No new dependencies".into(),
            "  ".into(),
            "Keep app.js small".into(),
        ],
        acceptance: vec!["The button removes done items".into()],
        workdir: PathBuf::from("/p/.polywright/worktrees/task_1"),
        graph,
        context: vec![
            ("project".into(), "name = \"todo\"\n".into()),
            ("request".into(), "  Please add it  ".into()),
        ],
        metadata: BTreeMap::from([("polywright.project".to_string(), "todo".to_string())]),
        unattended: true,
        run_without_asking: false,
        allow: Vec::new(),
        attachments: Vec::new(),
        blueprint: None,
    }
}

/// The fixture is an older snapshot of the coder (its five inputs and its
/// prompts are its own), but each stage's models and what its model is sent
/// (`hide`, `reset`) are the shipped coder's, stage by stage.
#[test]
fn the_fixture_s_stage_setups_are_the_shipped_coders() {
    let catalog = polywright_agents::catalog();
    let shipped = &catalog.specialist("coder").expect("the coder").graph;
    let setups = |graph: &Value| -> Vec<Value> {
        graph["stages"]
            .as_array()
            .expect("stages")
            .iter()
            .map(|stage| {
                json!({
                    "name": stage["name"],
                    "model": stage["model"],
                    "hide": stage.get("hide"),
                    "reset": stage.get("reset"),
                })
            })
            .collect()
    };
    assert_eq!(setups(&coder()), setups(shipped));
}

#[test]
fn the_coder_graph_declares_polywright_s_five_inputs() {
    let names: Vec<String> = polywright_core::graph_inputs::names(&coder())
        .into_iter()
        .collect();
    assert_eq!(
        names,
        ["acceptance", "constraints", "project", "request", "task"]
    );
    assert!(polywright_core::graph_inputs::names(&json!({})).is_empty());
    assert!(
        polywright_core::graph_inputs::names(&json!({ "inputs": [{ "type": "x" }] })).is_empty()
    );
}

#[test]
fn each_part_goes_to_its_own_input() {
    let inputs = spawn_inputs(&request(coder())).unwrap();
    assert_eq!(
        inputs,
        vec![
            json!({ "name": "task", "value": { "text": "Add a clear-done button\n\nAdd a button that removes finished todos." } }),
            json!({ "name": "constraints", "value": { "text": "No new dependencies\nKeep app.js small" } }),
            json!({ "name": "acceptance", "value": { "text": "The button removes done items" } }),
            json!({ "name": "project", "value": { "text": "name = \"todo\"" } }),
            json!({ "name": "request", "value": { "text": "Please add it" } }),
        ]
    );
}

#[test]
fn empty_parts_are_left_out() {
    let mut req = request(coder());
    req.constraints.clear();
    req.acceptance = vec![" ".into()];
    req.context = vec![("project".into(), "  ".into())];
    req.instructions = String::new();
    assert_eq!(
        spawn_inputs(&req).unwrap(),
        vec![json!({ "name": "task", "value": { "text": "Add a clear-done button" } })]
    );
}

#[test]
fn a_graph_whose_inputs_leave_out_task_is_not_sent_one() {
    let mut req = request(json!({ "inputs": [{ "name": "topic" }] }));
    req.constraints.clear();
    req.acceptance.clear();
    req.context = vec![("topic".into(), "tidiness".into())];
    assert_eq!(
        spawn_inputs(&req).unwrap(),
        vec![json!({ "name": "topic", "value": { "text": "tidiness" } })]
    );
}

#[test]
fn context_a_graph_does_not_declare_is_an_error_naming_graph_and_input() {
    let graph =
        json!({ "title": "Tiny", "inputs": [{ "name": "task" }, { "name": "constraints" }] });
    let error = spawn_inputs(&request(graph)).unwrap_err();
    assert!(
        error.contains("\"Tiny\" graph declares no input named \"acceptance\""),
        "{error}"
    );
    // Declared in full, it is fine; an empty undeclared part is left out.
    let mut req = request(json!({ "inputs": [{ "name": "task" }, { "name": "project" }] }));
    req.constraints.clear();
    req.acceptance.clear();
    req.context = vec![("project".into(), "p".into()), ("items".into(), " ".into())];
    assert_eq!(spawn_inputs(&req).unwrap().len(), 2);
    // `task` is never a context name; a graph with no title is named by its specialist.
    req.context.push(("task".into(), "x".into()));
    let error = spawn_inputs(&req).unwrap_err();
    assert!(
        error.contains("\"coder\" graph declares no input named \"task\""),
        "{error}"
    );
    assert!(spawn_request(&req, "w", "k").is_err());
}

#[test]
fn a_spawn_request_carries_graph_workdir_launch_and_metadata() {
    let mut req = request(json!({ "entry": "a", "inputs": [{ "name": "task" }] }));
    req.constraints.clear();
    req.acceptance.clear();
    req.context.clear();
    let spawn = spawn_request(&req, "w1", "k1").unwrap();
    assert_eq!(spawn["source"], json!({ "graph": req.graph }));
    assert_eq!(spawn["workdir"], "/p/.polywright/worktrees/task_1");
    // Only the file writers go ahead; never `unattended`, which would waive
    // the shell's prompts too.
    assert_eq!(
        spawn["launch"],
        json!({ "allow": ["write_file", "edit_file"] })
    );
    assert!(!spawn.to_string().contains("unattended"), "{spawn}");
    assert_eq!(
        spawn["delivery"],
        json!({ "metadata": [
            { "key": "polywright.project", "value": "todo" },
            { "key": "polywright.task", "value": "task_1" },
            { "key": "polywright.window", "value": "w1" },
        ], "idempotencyKey": "k1" })
    );
    let mut attended = req.clone();
    attended.unattended = false;
    let spawn = spawn_request(&attended, "w1", "k1").unwrap();
    // Left out, never null: `@oneOf` refuses a null.
    assert_eq!(spawn.get("launch"), None);
    assert!(!spawn.to_string().contains("null"));
}

#[test]
fn the_tools_a_request_allows_go_ahead_and_nothing_else_does() {
    let mut req = request(coder());
    req.allow = vec!["github__create_issue".into(), "github__create_gist".into()];
    let spawn = spawn_request(&req, "w1", "k1").unwrap();
    assert_eq!(
        spawn["launch"],
        json!({ "allow": ["write_file", "edit_file", "github__create_issue", "github__create_gist"] })
    );
    req.unattended = false;
    let spawn = spawn_request(&req, "w1", "k1").unwrap();
    assert_eq!(
        spawn["launch"],
        json!({ "allow": ["github__create_issue", "github__create_gist"] })
    );
    let variables = json!({ "request": spawn });
    assert_eq!(check_spawn_variables(&variables), Ok(()), "{variables}");
    req.run_without_asking = true;
    assert_eq!(
        spawn_request(&req, "w1", "k1").unwrap()["launch"],
        json!({ "unattended": { "all": true } })
    );
}

#[test]
fn a_user_who_lets_agents_run_without_asking_waives_every_prompt() {
    for unattended in [true, false] {
        let mut req = request(coder());
        req.unattended = unattended;
        req.run_without_asking = true;
        let spawn = spawn_request(&req, "w1", "k1").unwrap();
        assert_eq!(spawn["launch"], json!({ "unattended": { "all": true } }));
        assert!(spawn["launch"].get("allow").is_none(), "{spawn}");
    }
}

#[test]
fn the_task_filter_names_the_task_and_widens_on_status() {
    let task = TaskId("task_9".into());
    let named = json!({
        "metadata": { "some": { "key": { "eq": "polywright.task" }, "value": { "eq": "task_9" } } },
        "status": { "isNull": false },
    });
    let types = json!([
        "RUN_SPAWNED",
        "RUN_STATUS_CHANGED",
        "STAGE_TRANSITIONED",
        "TOOL_CALL_STARTED",
        "TOOL_CALL_FINISHED",
        "INTERACTION_OPENED",
        "INTERACTION_SETTLED",
        "RUN_COMPLETED"
    ]);
    assert_eq!(
        events_variables(&task, None, None),
        json!({ "filter": named, "types": types })
    );
    // Once the run is known, the runs already below it are named too.
    assert_eq!(
        events_variables(&task, Some("r1"), None),
        json!({
            "filter": { "or": [named, { "ancestorIds": { "has": "r1" } }] },
            "types": types,
        })
    );
    // A reconnect resumes where the last stream got to.
    let resume = Resume {
        seq: 41,
        server_instance: "s1".into(),
    };
    assert_eq!(
        events_variables(&task, Some("r1"), Some(&resume)),
        json!({
            "filter": { "or": [named, { "ancestorIds": { "has": "r1" } }] },
            "types": types,
            "since": 41,
            "serverInstance": "s1",
        })
    );
}

#[test]
fn the_runs_below_a_run_still_going_are_named_by_ancestry_and_status() {
    assert_eq!(
        running_below("r1"),
        json!({
            "ancestorIds": { "has": "r1" },
            "status": { "notIn": ["COMPLETE", "COMPLETE_INTERACTIVE", "ERROR", "CANCELLED"] },
        })
    );
}

#[test]
fn answers_are_one_of_member() {
    let options = vec!["Yes".to_string(), "No".to_string()];
    assert_eq!(
        answer_write(&InteractionAnswer::Approve, &[]),
        Ok(json!({ "approve": { "scope": "ONCE" } }))
    );
    assert_eq!(
        answer_write(&InteractionAnswer::Deny { feedback: None }, &[]),
        Ok(json!({ "deny": {} }))
    );
    assert_eq!(
        answer_write(
            &InteractionAnswer::Deny {
                feedback: Some("use yarn".into())
            },
            &[]
        ),
        Ok(json!({ "deny": { "feedback": "use yarn" } }))
    );
    assert_eq!(
        answer_write(&InteractionAnswer::Choice("No".into()), &options),
        Ok(json!({ "choice": 1 }))
    );
    assert_eq!(
        answer_write(&InteractionAnswer::Choice("Maybe".into()), &options),
        Err("\"Maybe\" is not one of the options (Yes, No)".into())
    );
    assert_eq!(
        answer_write(&InteractionAnswer::Text("blue".into()), &[]),
        Ok(json!({ "text": "blue" }))
    );
}

/// An option answer, as Leviath takes it.
fn option(id: &str, feedback: Option<&str>) -> InteractionAnswer {
    InteractionAnswer::Option {
        id: id.to_string(),
        feedback: feedback.map(str::to_string),
    }
}

#[test]
fn options_go_by_their_word_with_feedback_only_on_a_refusal() {
    for id in ["allow", "allow-stage", "allow-run", "deny"] {
        assert_eq!(
            answer_write(&option(id, None), &[]),
            Ok(json!({ "option": { "id": id } }))
        );
    }
    assert_eq!(
        answer_write(
            &option("deny-feedback", Some("run the unit tests only")),
            &[]
        ),
        Ok(json!({ "option": { "id": "deny-feedback", "feedback": "run the unit tests only" } }))
    );
}

#[test]
fn every_answer_matches_leviath_s_schema() {
    let answers = [
        InteractionAnswer::Approve,
        InteractionAnswer::Deny { feedback: None },
        InteractionAnswer::Text("blue".into()),
        option("allow", None),
        option("allow-stage", None),
        option("allow-run", None),
        option("deny", None),
        option("deny-feedback", Some("not the network")),
    ];
    for answer in answers {
        let write = answer_write(&answer, &[]).unwrap();
        let variables = json!({ "request": { "interactionId": "i1", "answer": write } });
        assert_eq!(
            check_variables(crate::ops::ANSWER, &variables),
            Ok(()),
            "{variables}"
        );
    }
    // The schema names the option's word and its feedback as PolyWright
    // writes them.
    let schema = Schema::parse_and_validate(SDL, "leviath.graphql").expect("the SDL is valid");
    let option = schema
        .get_input_object("AnswerOptionWrite")
        .expect("AnswerOptionWrite");
    assert_eq!(option.fields["id"].ty.to_string(), "ID!");
    assert_eq!(option.fields["feedback"].ty.to_string(), "String");
    // The check bites: two answers at once are refused.
    let both = json!({
        "request": {
            "interactionId": "i1",
            "answer": { "option": { "id": "allow" }, "approve": {} },
        },
    });
    let error = check_variables(crate::ops::ANSWER, &both).expect_err("refused");
    assert!(error.contains("@oneOf InteractionAnswerWrite"), "{error}");
}

/// Every `@oneOf` input object in `value`, read as `ty`, sets exactly one
/// member. apollo-compiler's coercion does not check `@oneOf`; Leviath does.
fn one_of_holds(schema: &Schema, ty: &Type, value: &Value, at: &str) -> Result<(), String> {
    if let (true, Value::Array(items)) = (ty.is_list(), value) {
        for (i, item) in items.iter().enumerate() {
            one_of_holds(schema, ty.item_type(), item, &format!("{at}[{i}]"))?;
        }
        return Ok(());
    }
    let (Some(ExtendedType::InputObject(def)), Value::Object(fields)) =
        (schema.types.get(ty.inner_named_type()), value)
    else {
        return Ok(());
    };
    let set = fields.values().filter(|v| !v.is_null()).count();
    if def.directives.get("oneOf").is_some() && (set != 1 || fields.len() != 1) {
        return Err(format!(
            "{at}: @oneOf {} must set exactly one member, not {}",
            def.name,
            fields.len()
        ));
    }
    for (name, field) in fields {
        if let Some(member) = def.fields.get(name.as_str()) {
            one_of_holds(schema, &member.ty, field, &format!("{at}.{name}"))?;
        }
    }
    Ok(())
}

/// Hold the variables of [`SPAWN`] to Leviath's schema: every key and type
/// (the input coercion a GraphQL server runs on variables), and every
/// `@oneOf`.
fn check_spawn_variables(variables: &Value) -> Result<(), String> {
    check_variables(SPAWN, variables)
}

/// Hold `variables` of `document` to Leviath's schema, as
/// [`check_spawn_variables`] does.
fn check_variables(document: &str, variables: &Value) -> Result<(), String> {
    let schema = Schema::parse_and_validate(SDL, "leviath.graphql").expect("the SDL is valid");
    let document = ExecutableDocument::parse_and_validate(&schema, document, "document")
        .expect("the document is valid");
    let operation = document.operations.get(None).expect("one operation");
    let map: JsonMap = serde_json::from_value(variables.clone()).expect("an object");
    apollo_compiler::request::coerce_variable_values(&schema, operation, &map)
        .map_err(|error| error.message().to_string())?;
    for variable in &operation.variables {
        let name = variable.name.as_str();
        one_of_holds(&schema, &variable.ty, &variables[name], name)?;
    }
    Ok(())
}

#[test]
fn the_filters_for_runs_below_match_leviath_s_schema() {
    let task = TaskId("task_9".into());
    let resume = Resume {
        seq: 41,
        server_instance: "s1".into(),
    };
    for (run, resume) in [
        (None, None),
        (Some("r1"), None),
        (Some("r1"), Some(&resume)),
    ] {
        let variables = events_variables(&task, run, resume);
        assert_eq!(
            check_variables(crate::ops::EVENTS, &variables),
            Ok(()),
            "{variables}"
        );
    }
    let ids = json!({ "filter": ids_filter(&["r1".into(), "r2".into()]) });
    for document in [
        crate::agent_reads::PLACEMENTS,
        crate::agent_reads::LAST_TOOLS,
    ] {
        assert_eq!(check_variables(document, &ids), Ok(()), "{ids}");
    }
    let read = json!({ "id": "r1", "below": running_below("r1") });
    assert_eq!(check_variables(crate::ops::RUN, &read), Ok(()), "{read}");
    // The check bites here too.
    let bad = json!({ "id": "r1", "below": { "ancestorIds": { "contains": "r1" } } });
    assert!(check_variables(crate::ops::RUN, &bad).is_err());
}

fn attachments() -> Vec<TaskAttachment> {
    vec![
        TaskAttachment {
            name: "mira.png".into(),
            content: AttachmentContent::Path("art/mira.png".into()),
            mime: "image/png".into(),
            sha256: Some("ab".repeat(32)),
            region: Some("references".into()),
            caption: Some("character/mira: sheet".into()),
        },
        TaskAttachment {
            name: "dropped.webp".into(),
            content: AttachmentContent::Bytes(b"RIFF".to_vec()),
            mime: "image/webp".into(),
            sha256: None,
            region: None,
            caption: None,
        },
        TaskAttachment {
            name: "pilot-script.md".into(),
            content: AttachmentContent::Path("scenes/pilot-script.md".into()),
            mime: "text/markdown".into(),
            sha256: None,
            region: None,
            caption: None,
        },
    ]
}

#[test]
fn a_spawn_carries_its_attachments_by_path_or_as_bytes() {
    let mut req = request(coder());
    assert_eq!(
        spawn_request(&req, "w1", "k1").unwrap().get("attachments"),
        None
    );
    req.attachments = attachments();
    let spawn = spawn_request(&req, "w1", "k1").unwrap();
    assert_eq!(
        spawn["attachments"],
        json!([
            {
                "name": "mira.png", "content": { "path": "art/mira.png" },
                "mimeType": "image/png", "region": { "name": "references" },
                "caption": "character/mira: sheet",
            },
            { "name": "dropped.webp", "content": { "base64": "UklGRg==" }, "mimeType": "image/webp" },
            // A text file names no delivery: Leviath sends any text type as
            // its text.
            {
                "name": "pilot-script.md", "content": { "path": "scenes/pilot-script.md" },
                "mimeType": "text/markdown",
            },
        ])
    );
    let variables = json!({ "request": spawn });
    assert_eq!(check_spawn_variables(&variables), Ok(()), "{variables}");
}

#[test]
fn a_message_s_attachments_match_leviath_s_schema() {
    let mut sent = attachments();
    sent.remove(1);
    let files = message_attachments(&sent).unwrap();
    assert_eq!(files[1].get("deliver"), None);
    let variables = json!({ "request": { "runId": "r1", "text": "see", "attachments": files } });
    assert_eq!(
        check_variables(crate::messages::SEND, &variables),
        Ok(()),
        "{variables}"
    );
    assert!(message_attachments(&attachments()).is_err());
}

#[test]
fn spawn_requests_match_leviath_s_schema() {
    let schema = Schema::parse_and_validate(SDL, "leviath.graphql").expect("the SDL is valid");
    // `LaunchWrite.allow` is a list of tool names.
    let launch = schema.get_input_object("LaunchWrite").expect("LaunchWrite");
    assert_eq!(launch.fields["allow"].ty.to_string(), "[String!]");
    // `LaunchWrite.unattended` is the `@oneOf` `UnattendedWrite`, whose
    // `all` waives every prompt.
    assert_eq!(
        launch.fields["unattended"].ty.to_string(),
        "UnattendedWrite"
    );
    let unattended = schema
        .get_input_object("UnattendedWrite")
        .expect("UnattendedWrite");
    assert_eq!(unattended.fields["all"].ty.to_string(), "Boolean");
    for (unattended, run_without_asking) in
        [(true, false), (false, false), (true, true), (false, true)]
    {
        let mut req = request(coder());
        req.unattended = unattended;
        req.run_without_asking = run_without_asking;
        let variables = json!({ "request": spawn_request(&req, "w1", "k1").unwrap() });
        assert_eq!(check_spawn_variables(&variables), Ok(()), "{variables}");
    }
    // A request that names an installed blueprint starts it by name, pinned
    // to its revision, and sends no graph; its inputs are still checked
    // against the graph it runs.
    let mut by_name = request(coder());
    by_name.blueprint = Some(polywright_backend::BlueprintRef {
        name: "polywright-coder".into(),
        digest: "d1".into(),
    });
    let variables = json!({ "request": spawn_request(&by_name, "w1", "k1").unwrap() });
    assert_eq!(check_spawn_variables(&variables), Ok(()), "{variables}");
    assert_eq!(
        variables["request"]["source"],
        json!({ "blueprint": { "name": "polywright-coder", "digest": "d1" } })
    );
    by_name.context.push(("unknown".into(), "x".into()));
    assert!(spawn_request(&by_name, "w1", "k1").is_err());
    // The check bites: an unknown key, a wrong type, and a `@oneOf` with two
    // members are each refused.
    let good = json!({ "request": spawn_request(&request(coder()), "w1", "k1").unwrap() });
    for (launch, expected) in [
        (
            json!({ "allowed": ["write_file"] }),
            "not in type LaunchWrite",
        ),
        (json!({ "allow": [1] }), "could not coerce"),
        (
            json!({ "unattended": { "all": true, "profile": "x" } }),
            "@oneOf UnattendedWrite",
        ),
    ] {
        let mut bad = good.clone();
        bad["request"]["launch"] = launch;
        let error = check_spawn_variables(&bad).expect_err("refused");
        assert!(error.contains(expected), "{error}");
    }
}

/// A graph that declares one input of each type a hooked agent is given,
/// as an installed blueprint reads back.
pub fn typed_graph() -> Value {
    json!({
        "title": "frame-artist",
        "inputs": [
            { "name": "task", "type": { "kind": "text" } },
            { "name": "style", "type": { "kind": "choice", "options": ["flat", "ink"] } },
            { "name": "spec", "type": { "kind": "record", "fields": [
                { "name": "width", "type": { "kind": "int" } },
                { "name": "scale", "type": { "kind": "float" } },
                { "name": "tile", "type": { "kind": "bool" } },
            ] } },
            { "name": "tags", "type": { "kind": "list", "item": { "kind": "text" } } },
            { "name": "key_pose", "type": { "kind": "file", "accepts": ["image/*"] } },
            { "name": "references",
              "type": { "kind": "list", "item": { "kind": "file" } } },
            { "name": "sheet", "type": { "kind": "path", "names": "file" } },
            { "name": "project", "type": { "kind": "text" } },
        ],
    })
}

/// A file in the task's workspace, attached under `name`.
pub fn attached(name: &str, region: Option<&str>) -> TaskAttachment {
    TaskAttachment {
        name: name.to_string(),
        content: AttachmentContent::Path(format!("art/{name}")),
        mime: "image/png".to_string(),
        sha256: None,
        region: region.map(str::to_string),
        caption: None,
    }
}

/// A start of [`typed_graph`], installed, with a value of every type.
pub fn typed_request() -> TaskRequest {
    let mut req = request(typed_graph());
    req.constraints.clear();
    req.acceptance.clear();
    req.context = vec![("project".into(), "A storyboard.".into())];
    req.blueprint = Some(polywright_backend::BlueprintRef {
        name: "frame-artist".into(),
        digest: "d1".into(),
    });
    req.attachments = vec![
        attached("key.png", None),
        attached("mira.png", Some("references")),
        attached("tor.png", Some("references")),
    ];
    req.inputs = vec![
        TaskInput::new("style", InputValue::Choice("ink".into())),
        TaskInput::new(
            "spec",
            InputValue::record(&[
                ("width", InputValue::Int(1920)),
                ("scale", InputValue::float(0.5)),
                ("tile", InputValue::Bool(false)),
            ]),
        ),
        TaskInput::new(
            "tags",
            InputValue::List(vec![InputValue::text("night"), InputValue::text("rain")]),
        ),
        TaskInput::new("key_pose", InputValue::File("key.png".into())),
        TaskInput::new("references", InputValue::files(&["mira.png", "tor.png"])),
        TaskInput::new("sheet", InputValue::Path("art/sheet.png".into())),
    ];
    req
}

#[test]
fn a_typed_value_is_written_as_its_one_member() {
    let text = json!({ "text": "ink" });
    for same in [
        InputValue::text("ink"),
        InputValue::Choice("ink".into()),
        InputValue::File("ink".into()),
        InputValue::Path("ink".into()),
    ] {
        assert_eq!(input_value(&same), Ok(text.clone()), "{same:?}");
    }
    assert_eq!(
        input_value(&InputValue::Bool(true)),
        Ok(json!({ "bool": true }))
    );
    assert_eq!(input_value(&InputValue::Int(-3)), Ok(json!({ "int": -3 })));
    assert_eq!(
        input_value(&InputValue::float(0.25)),
        Ok(json!({ "float": 0.25 }))
    );
    let nested = InputValue::List(vec![InputValue::record(&[
        ("id", InputValue::text("walk_1")),
        ("index", InputValue::Int(1)),
    ])]);
    assert_eq!(
        input_value(&nested),
        Ok(json!({ "list": [{ "record": [
            { "name": "id", "value": { "text": "walk_1" } },
            { "name": "index", "value": { "int": 1 } },
        ] }] }))
    );
    // JSON has no way to say it, at any depth.
    let not_one = InputValue::float(f64::NAN);
    assert_eq!(
        input_value(&not_one),
        Err("NaN is not a number".to_string())
    );
    for holding in [
        InputValue::List(vec![not_one.clone()]),
        InputValue::record(&[("scale", not_one)]),
    ] {
        assert!(input_value(&holding).is_err(), "{holding:?}");
    }
}

#[test]
fn typed_inputs_follow_the_text_ones_and_fit_leviath_s_schema() {
    let req = typed_request();
    let inputs = spawn_inputs(&req).unwrap();
    assert_eq!(
        inputs,
        vec![
            json!({ "name": "task", "value": { "text": "Add a clear-done button\n\nAdd a button that removes finished todos." } }),
            json!({ "name": "project", "value": { "text": "A storyboard." } }),
            json!({ "name": "style", "value": { "text": "ink" } }),
            json!({ "name": "spec", "value": { "record": [
                { "name": "scale", "value": { "float": 0.5 } },
                { "name": "tile", "value": { "bool": false } },
                { "name": "width", "value": { "int": 1920 } },
            ] } }),
            json!({ "name": "tags", "value": { "list": [{ "text": "night" }, { "text": "rain" }] } }),
            json!({ "name": "key_pose", "value": { "text": "key.png" } }),
            json!({ "name": "references", "value": { "list": [{ "text": "mira.png" }, { "text": "tor.png" }] } }),
            json!({ "name": "sheet", "value": { "text": "art/sheet.png" } }),
        ]
    );
    let variables = json!({ "request": spawn_request(&req, "w1", "k1").unwrap() });
    assert_eq!(check_spawn_variables(&variables), Ok(()), "{variables}");
    let sent = &variables["request"];
    assert_eq!(
        sent["source"],
        json!({ "blueprint": { "name": "frame-artist", "digest": "d1" } })
    );
    assert_eq!(sent["inputs"], json!(inputs));
    // Each file a value names rides as an attachment; one named in a list
    // says its own region, which Leviath does not take from the input.
    assert_eq!(
        sent["attachments"],
        json!([
            { "name": "key.png", "mimeType": "image/png", "content": { "path": "art/key.png" } },
            { "name": "mira.png", "mimeType": "image/png", "region": { "name": "references" },
              "content": { "path": "art/mira.png" } },
            { "name": "tor.png", "mimeType": "image/png", "region": { "name": "references" },
              "content": { "path": "art/tor.png" } },
        ])
    );
}

#[test]
fn a_typed_task_takes_the_place_of_the_title_and_instructions() {
    let mut req = typed_request();
    req.context.clear();
    req.attachments.clear();
    req.inputs = vec![TaskInput::new(
        "task",
        InputValue::text("Frame 12: the pier."),
    )];
    assert_eq!(
        spawn_inputs(&req).unwrap(),
        vec![json!({ "name": "task", "value": { "text": "Frame 12: the pier." } })]
    );
    // A graph that declares no inputs at all takes a task as text, and no
    // typed one.
    req.graph = json!({ "title": "Bare" });
    let error = spawn_inputs(&req).unwrap_err();
    assert_eq!(
        error,
        "The \"Bare\" graph declares no input named \"task\", so it cannot be given a value \
         for it."
    );
}

#[test]
fn a_typed_input_the_request_cannot_carry_is_refused_before_it_is_sent() {
    let undeclared = {
        let mut req = typed_request();
        req.inputs
            .push(TaskInput::new("mood", InputValue::text("calm")));
        req
    };
    let twice = {
        let mut req = typed_request();
        req.inputs
            .push(TaskInput::new("style", InputValue::Choice("flat".into())));
        req
    };
    let as_context_too = {
        let mut req = typed_request();
        req.inputs
            .push(TaskInput::new("project", InputValue::text("Another.")));
        req
    };
    let unattached = {
        let mut req = typed_request();
        req.attachments.remove(2);
        req
    };
    let not_a_number = {
        let mut req = typed_request();
        req.inputs[1].value = InputValue::record(&[("scale", InputValue::float(f64::INFINITY))]);
        req
    };
    for (req, refusal) in [
        (
            undeclared,
            "The \"frame-artist\" graph declares no input named \"mood\", so it cannot be given \
             a value for it.",
        ),
        (twice, "The input \"style\" is given twice."),
        (
            as_context_too,
            "The input \"project\" is given twice: as context, and as a typed value.",
        ),
        (
            unattached,
            "The input \"references\" names the file \"tor.png\", which is not attached to the \
             request.",
        ),
        (
            not_a_number,
            "The input \"spec\" cannot be sent: inf is not a number.",
        ),
    ] {
        assert_eq!(spawn_inputs(&req), Err(refusal.to_string()));
        assert_eq!(spawn_request(&req, "w", "k"), Err(refusal.to_string()));
    }
}
