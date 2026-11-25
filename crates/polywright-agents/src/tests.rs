//! The catalog's tests: every tool schema against its argument type, the
//! specialist graphs' shape, and the instructions' coverage of the rules.

use std::collections::BTreeSet;

use polywright_backend::tools::{
    ASK_USER, AskUserArgs, BUG_FILER_STAGE, BugFiled, CHECK_CAPABILITY, CHECK_ENVIRONMENT,
    CREATE_SPECIALIST, CheckCapabilityArgs, CheckEnvironmentArgs, CreateSpecialistArgs,
    DISPATCH_SPECIALIST, DispatchArgs, DispatchCall, EDIT_PANEL, FIND_ITEMS, FOLLOW_UP_TASK,
    FieldType, FollowUpTaskArgs, KEEP_ATTACHMENT, KeepAttachmentArgs, LIST_DIR, ListDirArgs,
    MERGE_ITEMS, MESSAGE_TASK, MessageTaskArgs, PANEL_VERSIONS, PLACE_OUTPUT, PROPOSE_PANEL,
    PROPOSE_PROJECT, PROPOSE_STRUCTURE, PROPOSE_VERSION_CONTROL, PanelIdArgs, ProposePanelArgs,
    ProposeProjectArgs, ProposeStructureArgs, ProposeVersionControlArgs, ProposedAgent,
    ProposedField, ProposedKind, ProposedRef, ProposedSlot, READ_FILE, READ_PANEL,
    RECORD_ASSUMPTION, REPORT_BUG, RESTORE_PANEL, RUN_JOB, ReadFileArgs, RecordAssumptionArgs,
    ReportBugArgs, RestorePanelArgs, RunJobArgs, SAVE_ITEM, SEARCH_FILES, STOP_TASK, SaveItemArgs,
    ScoutReport, SearchFilesArgs, SpecialistDraft, StepBy, StopTaskArgs, TASK_STATUS,
    TaskStatusArgs, WorkflowStep,
};
use polywright_backend::{AgentCatalog, SpecialistDefinition, ToolSpec};
use polywright_core::capability::roles::{Role, StageRole};
use polywright_core::capability::{ConnectHow, ContentNeed, Direction};
use polywright_core::decision::{AutonomyLevel, DecisionCategory, Door, Impact};
use polywright_core::report::{Outcome, Verified};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};

use super::*;

mod blueprints;
mod caps;
mod explorer;
mod proposer;
mod resolver;
mod setup;
mod stable;
mod validators;

// ── A tiny JSON Schema checker ───────────────────────────────────────────────
// Just the keywords these schemas use: type, enum, properties, required,
// additionalProperties: false, items, minimum, maximum and maxItems.

fn check(schema: &Value, value: &Value, at: &str) -> Result<(), String> {
    if let Some(kind) = schema.get("type").and_then(Value::as_str) {
        let fits = match kind {
            "object" => value.is_object(),
            "array" => value.is_array(),
            "string" => value.is_string(),
            "integer" => value.is_u64() || value.is_i64(),
            "number" => value.is_number(),
            "boolean" => value.is_boolean(),
            other => return Err(format!("{at}: the checker does not know type {other}")),
        };
        if !fits {
            return Err(format!("{at}: expected {kind}, got {value}"));
        }
    }
    if let Some(only) = schema.get("const")
        && only != value
    {
        return Err(format!("{at}: {value} is not {only}"));
    }
    if let Some(when) = schema.get("if")
        && check(when, value, at).is_ok()
        && let Some(then) = schema.get("then")
    {
        check(then, value, at)?;
    }
    if let Some(options) = schema.get("enum").and_then(Value::as_array)
        && !options.contains(value)
    {
        return Err(format!("{at}: {value} is not one of {options:?}"));
    }
    if let Some(n) = value.as_f64() {
        if let Some(min) = schema.get("minimum").and_then(Value::as_f64)
            && n < min
        {
            return Err(format!("{at}: {n} is below {min}"));
        }
        if let Some(max) = schema.get("maximum").and_then(Value::as_f64)
            && n > max
        {
            return Err(format!("{at}: {n} is above {max}"));
        }
    }
    if let Some(items) = value.as_array() {
        if let Some(max) = schema.get("maxItems").and_then(Value::as_u64)
            && items.len() as u64 > max
        {
            return Err(format!("{at}: more than {max} items"));
        }
        if let Some(item) = schema.get("items") {
            for (i, v) in items.iter().enumerate() {
                check(item, v, &format!("{at}[{i}]"))?;
            }
        }
    }
    if let Some(object) = value.as_object() {
        let properties = schema.get("properties").and_then(Value::as_object);
        for name in required(schema) {
            if !object.contains_key(&name) {
                return Err(format!("{at}: missing required {name}"));
            }
        }
        for (name, v) in object {
            match properties.and_then(|p| p.get(name)) {
                Some(sub) => check(sub, v, &format!("{at}.{name}"))?,
                None if schema.get("additionalProperties") == Some(&json!(false)) => {
                    return Err(format!("{at}: unknown property {name}"));
                }
                None => {}
            }
        }
    }
    Ok(())
}

fn required(schema: &Value) -> BTreeSet<String> {
    schema
        .get("required")
        .and_then(Value::as_array)
        .map(|r| {
            r.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

fn properties(schema: &Value) -> BTreeSet<String> {
    schema["properties"]
        .as_object()
        .expect("an object schema has properties")
        .keys()
        .cloned()
        .collect()
}

#[test]
fn the_checker_catches_what_it_claims_to() {
    let schema = json!({
        "type": "object",
        "properties": {
            "n": { "type": "integer", "minimum": 1, "maximum": 3 },
            "e": { "type": "string", "enum": ["a", "b"] },
            "l": { "type": "array", "maxItems": 1, "items": { "type": "boolean" } }
        },
        "required": ["n"],
        "additionalProperties": false
    });
    assert_eq!(
        check(&schema, &json!({"n": 2, "e": "a", "l": [true]}), "$"),
        Ok(())
    );
    for bad in [
        json!([]),
        json!({}),
        json!({"n": 0}),
        json!({"n": 4}),
        json!({"n": "2"}),
        json!({"n": 1, "e": "c"}),
        json!({"n": 1, "l": [true, false]}),
        json!({"n": 1, "l": ["x"]}),
        json!({"n": 1, "x": 1}),
    ] {
        assert!(check(&schema, &bad, "$").is_err(), "accepted {bad}");
    }
}

// ── Tool schemas against the serde types ─────────────────────────────────────

fn tool<'a>(tools: &'a [ToolSpec], name: &str) -> &'a ToolSpec {
    tools
        .iter()
        .find(|t| t.name == name)
        .unwrap_or_else(|| panic!("no tool {name}"))
}

/// Holds `full`, a value with every field set, against `name`'s schema and
/// its argument type `T`:
///
/// - the schema's properties are exactly `T`'s fields;
/// - `full` passes the schema and deserializes into `T`;
/// - dropping a field the schema requires fails both the schema and serde,
///   and dropping any other field passes both;
/// - an unknown field fails the schema.
fn holds<T: DeserializeOwned + Serialize>(tools: &[ToolSpec], name: &str, full: Value) {
    let schema = &tool(tools, name).parameters;
    let parsed: T = serde_json::from_value(full.clone()).expect("full arguments deserialize");
    let fields: BTreeSet<String> = serde_json::to_value(&parsed)
        .expect("serializes")
        .as_object()
        .expect("an object")
        .keys()
        .cloned()
        .collect();
    assert_eq!(properties(schema), fields, "{name}: properties");
    assert_eq!(check(schema, &full, name), Ok(()), "{name}: full");

    let wanted = required(schema);
    for field in &fields {
        let mut partial = full.clone();
        partial.as_object_mut().expect("an object").remove(field);
        let by_schema = check(schema, &partial, name).is_ok();
        let by_serde = serde_json::from_value::<T>(partial).is_ok();
        assert_eq!(by_schema, by_serde, "{name}: without {field}");
        assert_eq!(
            by_schema,
            !wanted.contains(field),
            "{name}: without {field}"
        );
    }

    let mut extra = full;
    extra
        .as_object_mut()
        .expect("an object")
        .insert("unexpected".to_string(), json!(1));
    assert!(
        check(schema, &extra, name).is_err(),
        "{name}: unknown field"
    );
}

fn ask_user_args() -> Value {
    json!({
        "question": "Where should todos be stored? I recommend localStorage: no server to run.",
        "options": [
            {"label": "localStorage", "description": "In the browser; no server."},
            {"label": "A JSON file", "description": "Needs a small server."}
        ],
        "recommended": 0,
        "allow_free_text": false,
        "door": "one_way",
        "category": "data",
        "impact": "high"
    })
}

#[test]
fn every_project_agent_tool_matches_its_argument_type() {
    let tools = catalog().project_agent.tools;
    holds::<ReadFileArgs>(
        &tools,
        READ_FILE,
        json!({"path": "src/app.js", "start_line": 10, "max_lines": 40}),
    );
    holds::<ListDirArgs>(&tools, LIST_DIR, json!({"path": "src"}));
    holds::<SearchFilesArgs>(
        &tools,
        SEARCH_FILES,
        json!({"query": "localStorage", "path": "src", "max_results": 20}),
    );
    holds::<CheckEnvironmentArgs>(&tools, CHECK_ENVIRONMENT, json!({}));
    holds::<AskUserArgs>(&tools, ASK_USER, ask_user_args());
    holds::<RecordAssumptionArgs>(
        &tools,
        RECORD_ASSUMPTION,
        json!({
            "summary": "Button copy",
            "assumption": "Label the button Add",
            "rationale": "Matches the rest of the app",
            "category": "design",
            "impact": "low",
            "revert": "Undo the task from History"
        }),
    );
    holds::<DispatchCall>(
        &tools,
        DISPATCH_SPECIALIST,
        json!({
            "specialist": "coder",
            "title": "Add due dates",
            "task": "Add an optional due date to each todo in src/app.js.",
            "constraints": ["No new dependencies"],
            "acceptance": ["npm test passes", "A todo without a date still renders"],
            "live_view": false,
            "items": ["shot/opening", "character/mira"],
            "copy": ["enemy/red-slime"],
            "target": "shot/opening",
            "targets": ["shot/opening", "shot/second"],
            "new_panels": [],
            "focus": "the todo list's UI",
            "ambiguous": true,
            "animation": {"state": "walk", "frame": 2},
            "slot": "frame",
            "count": 6,
            "missing": true,
            "file": "art/cover.png",
            "inputs": {"topic": "tidiness"},
            "then": [{
                "specialist": "coder",
                "title": "Show due dates",
                "task": "Show each todo's due date in the list.",
                "targets": ["shot/second"]
            }]
        }),
    );
    // The panel designer's dispatch names its new panels and no items.
    let panels = json!({
        "specialist": "panel_designer",
        "title": "Level and sprite editors",
        "task": "A level editor and a sprite editor for the game's assets.",
        "constraints": [],
        "acceptance": [],
        "live_view": false,
        "new_panels": ["level-editor", "sprite-editor"]
    });
    let schema = &tool(&tools, DISPATCH_SPECIALIST).parameters;
    assert_eq!(check(schema, &panels, DISPATCH_SPECIALIST), Ok(()));
    let parsed: DispatchArgs = serde_json::from_value(panels).expect("deserializes");
    assert_eq!(parsed.new_panels, ["level-editor", "sprite-editor"]);
    assert!(parsed.items.is_empty() && parsed.target.is_none());
    holds::<FollowUpTaskArgs>(
        &tools,
        FOLLOW_UP_TASK,
        json!({
            "from": "task_0192",
            "specialist": "coder",
            "title": "Fix the preview path",
            "task": "Point the app preview panel at dist/index.html.",
            "constraints": ["Keep the panel's id"],
            "acceptance": ["The preview shows the built app"],
            "live_view": true,
            "new_panels": ["app-preview"],
            "inputs": {"topic": "paths"}
        }),
    );
    // A dispatch names at most six new panels, each by a panel id.
    let dispatch = tools
        .iter()
        .find(|tool| tool.name == DISPATCH_SPECIALIST)
        .unwrap();
    let new_panels = &dispatch.parameters["properties"]["new_panels"];
    assert_eq!(new_panels["maxItems"], 6);
    let says = new_panels["description"].as_str().unwrap();
    assert!(
        says.contains("A new panel goes through propose_panel"),
        "{says}"
    );
    let seven = json!({"specialist": "panel_designer", "title": "t", "task": "t",
        "new_panels": ["a", "b", "c", "d", "e", "f", "g"]});
    assert!(check(&dispatch.parameters, &seven, "seven").is_err());
    holds::<TaskStatusArgs>(&tools, TASK_STATUS, json!({"task": "task_0192"}));
    holds::<StopTaskArgs>(&tools, STOP_TASK, json!({"task": "task_0192"}));
    holds::<RunJobArgs>(&tools, RUN_JOB, json!({"command": "command/test"}));
    holds::<MessageTaskArgs>(
        &tools,
        MESSAGE_TASK,
        json!({"task": "task_0192", "message": "Use port 3000 instead of 5173."}),
    );
    holds::<CreateSpecialistArgs>(
        &tools,
        CREATE_SPECIALIST,
        json!({
            "purpose": "Check the game's meshes for holes and flipped normals",
            "needs": [{"mime": "model/obj", "direction": "read", "why": "it reads the meshes", "purpose": "scan"}],
            "read_only": true,
            "consumes": [{"kind": "level", "slot": "content"}],
            "produces": [{"kind": "report"}],
            "focus": "the game's levels and their meshes"
        }),
    );
    holds::<CheckCapabilityArgs>(
        &tools,
        CHECK_CAPABILITY,
        json!({"needs": [{"mime": "image/png", "direction": "write", "why": "it draws sprites", "purpose": "sprite"}]}),
    );
    holds::<KeepAttachmentArgs>(
        &tools,
        KEEP_ATTACHMENT,
        json!({"attachment": "attachment/drop", "kind": "character", "item": "mira", "slot": "sheet"}),
    );
    holds::<polywright_backend::tools::CopyItemArgs>(
        &tools,
        polywright_backend::tools::COPY_ITEM,
        json!({
            "from": "enemy/red-slime",
            "kind": "boss",
            "id": "red-king",
            "fields": ["hp"],
            "parts": ["*"],
            "links": [],
            "map": {"fields": {"hp": "health"}, "parts": {"sprite": "body"}, "links": {}},
            "set": {"name": "Red King"}
        }),
    );
    holds::<polywright_backend::tools::CopyItemArgs>(
        &tools,
        polywright_backend::tools::COPY_ITEM,
        json!({"from": "enemy/red-slime", "onto": "enemy/blue-slime"}),
    );
    let piece = json!({
        "name": "image",
        "type": "file",
        "label": "Picture",
        "description": "The drawn frame.",
        "hint": "Draw the shot.",
        "options": [],
        "kind": "beat",
        "many": false,
        "accepts": ["image/*"],
        "contract": "image@1",
        "spec": {"width": 1280, "height": 720},
        "component": "image",
        "component_options": {}
    });
    holds::<polywright_backend::tools::SetKindArgs>(
        &tools,
        polywright_backend::tools::SET_KIND,
        json!({
            "kind": "frame",
            "name": "Frame",
            "description": "One storyboard frame.",
            "folder": "art/frames",
            "pieces": [piece.clone()],
            "remove": ["sketch"],
            "order": ["image"],
            "drop_values": false
        }),
    );
    holds::<polywright_backend::tools::SetPanelArgs>(
        &tools,
        polywright_backend::tools::SET_PANEL,
        json!({
            "id": "storyboard",
            "title": "Storyboard",
            "description": "Pick a beat and board its shots.",
            "layout": "columns",
            "areas": [{"list": "beat"}, {"item": "beat", "show": ["summary"]}],
            "request": "Board a beat's shots beside its script.",
            "panel": "storyboard",
            "summary": "made the storyboard"
        }),
    );
    let set_kind = &tool(&tools, polywright_backend::tools::SET_KIND).parameters;
    holds_item::<polywright_backend::tools::PieceArg>(
        &set_kind["properties"]["pieces"]["items"],
        piece,
    );
    let types = names(&[
        polywright_backend::tools::PieceType::ShortText,
        polywright_backend::tools::PieceType::LongText,
        polywright_backend::tools::PieceType::Number,
        polywright_backend::tools::PieceType::WholeNumber,
        polywright_backend::tools::PieceType::Toggle,
        polywright_backend::tools::PieceType::Choice,
        polywright_backend::tools::PieceType::Tags,
        polywright_backend::tools::PieceType::List,
        polywright_backend::tools::PieceType::Rows,
        polywright_backend::tools::PieceType::Data,
        polywright_backend::tools::PieceType::Date,
        polywright_backend::tools::PieceType::DateTime,
        polywright_backend::tools::PieceType::Color,
        polywright_backend::tools::PieceType::Url,
        polywright_backend::tools::PieceType::Link,
        polywright_backend::tools::PieceType::File,
    ]);
    assert_eq!(
        set_kind["properties"]["pieces"]["items"]["properties"]["type"]["enum"],
        Value::Array(types)
    );
    holds::<SaveItemArgs>(
        &tools,
        SAVE_ITEM,
        json!({
            "kind": "episode",
            "item": "pilot",
            "fields": {"title": "Pilot", "draft": null},
            "links": [{"name": "cast", "items": ["character/mira"]}],
            "text": {"slot": "script", "content": "# Pilot"}
        }),
    );
    holds::<PanelIdArgs>(&tools, READ_PANEL, json!({"id": "open-todos"}));
    holds::<ProposeStructureArgs>(
        &tools,
        PROPOSE_STRUCTURE,
        json!({
            "summary": "A platformer.",
            "agents": [proposed_agent()],
            "items": [{"kind": "enemy", "item": "slime", "name": "Slime", "fields": {"hp": 3}}],
            "panels": [{"id": "enemies", "title": "Enemies", "request": "edit each enemy"}],
            "tasks": [{"title": "Draw the slime", "what": "its sprite", "specialist": "artist"}]
        }),
    );
    // A piece nobody makes stays empty: the structure's agents are held to
    // the same schema as the ones a new project starts with.
    let structure = &tool(&tools, PROPOSE_STRUCTURE).parameters["properties"];
    holds_item::<ProposedAgent>(&structure["agents"]["items"], proposed_agent());
    holds::<PanelIdArgs>(&tools, PANEL_VERSIONS, json!({"id": "open-todos"}));
    holds::<RestorePanelArgs>(
        &tools,
        RESTORE_PANEL,
        json!({"id": "open-todos", "version": 2}),
    );
    holds::<ReportBugArgs>(
        &tools,
        REPORT_BUG,
        json!({
            "title": "The drawer closes when a task finishes",
            "description": "The Project Agent drawer closed by itself.",
            "steps": ["Open the drawer", "Dispatch the coder", "Wait for it to finish"],
            "expected": "The drawer stays open",
            "actual": "It closed",
            "include_conversation": false,
            "runs": ["task_0192"]
        }),
    );
}

/// How deeply `schema` nests subschemas, counting its root.
fn nesting(schema: &Value) -> usize {
    let maps = ["properties", "patternProperties", "$defs"]
        .iter()
        .filter_map(|key| schema.get(key).and_then(Value::as_object))
        .flat_map(|map| map.values());
    let ones = ["items", "additionalProperties", "not"]
        .iter()
        .filter_map(|key| schema.get(key));
    let lists = ["anyOf", "oneOf", "allOf", "prefixItems"]
        .iter()
        .filter_map(|key| schema.get(key).and_then(Value::as_array))
        .flatten();
    1 + maps
        .chain(ones)
        .chain(lists)
        .map(nesting)
        .max()
        .unwrap_or(0)
}

#[test]
fn every_tool_schema_is_one_a_model_api_takes() {
    // Model APIs refuse a schema that refers back to itself (Anthropic's,
    // Meta's) or nests past ten levels (Meta's). A panel's arrangement,
    // whose areas hold areas that hold areas, is the deepest.
    let catalog = catalog();
    let tools = catalog
        .project_agent
        .tools
        .into_iter()
        .chain(catalog.project_creator.tools)
        .chain(catalog.existing_project_creator.tools);
    for spec in tools {
        let schema = spec.parameters.to_string();
        assert!(
            !schema.contains("\"$ref\""),
            "{} refers to nothing",
            spec.name
        );
        assert!(
            nesting(&spec.parameters) <= panel_spec::arrange::SCHEMA_DEPTH,
            "{} nests shallowly",
            spec.name
        );
    }
    assert_eq!(nesting(&json!({"type": "object"})), 1);
    let deep = json!({"anyOf": [{"items": {"properties": {"a": {}}}}]});
    assert_eq!(nesting(&deep), 4);
}

#[test]
fn the_project_agent_writes_a_panel_as_an_arrangement_never_as_a_spec() {
    let catalog = catalog();
    // The spec format is the designer's and the proposer's, not the
    // Project Agent's: it writes kinds and pieces, with set_panel.
    let instructions = &catalog.project_agent.instructions;
    assert!(!instructions.contains(&crate::guide::panel_guide()));
    // Its one way to a new panel opens a proposal, which takes what the
    // user wants and what was found: no spec, no layout, no limits.
    let tools = &catalog.project_agent.tools;
    let propose = tools
        .iter()
        .find(|tool| tool.name == PROPOSE_PANEL)
        .unwrap();
    let properties = propose.parameters["properties"].as_object().unwrap();
    let taken: Vec<&str> = properties.keys().map(String::as_str).collect();
    assert_eq!(taken, ["findings", "goal", "panel"]);
    assert_eq!(propose.parameters["required"], json!(["goal"]));
    holds::<ProposePanelArgs>(
        tools,
        PROPOSE_PANEL,
        json!({"goal": "play the game", "panel": "gameplay", "findings": "run.sh starts it"}),
    );
    // The instructions route a new panel and a rework to it, and never
    // to the designer.
    assert!(instructions.contains(
        "write its arrangement yourself with set_panel, then say in a sentence what the panel \
         shows"
    ));
    assert!(
        instructions.contains("goes to propose_panel, with what they asked for and what you found")
    );
    assert!(
        instructions.contains("never dispatch the `panel_designer` for a new panel or a rework")
    );
    // A panel worth having is offered as a card, never opened unasked.
    let suggest = tools
        .iter()
        .find(|tool| tool.name == polywright_backend::tools::SUGGEST_PANEL)
        .unwrap();
    assert_eq!(suggest.parameters["required"], json!(["title", "why"]));
    holds::<polywright_backend::tools::SuggestPanelArgs>(
        tools,
        polywright_backend::tools::SUGGEST_PANEL,
        json!({"title": "Task board", "why": "What is left to do."}),
    );
    assert!(
        instructions.contains("offer up to three panels with suggest_panel, one call each"),
        "{instructions}"
    );
    assert!(
        instructions.contains("A panel the user asks for directly still goes to propose_panel")
    );
    assert!(instructions.contains("\n- suggest_panel: offer a panel worth adding"));
}

#[test]
fn every_project_creator_tool_matches_its_argument_type() {
    let tools = catalog().project_creator.tools;
    holds::<AskUserArgs>(&tools, ASK_USER, ask_user_args());
    holds::<ReadFileArgs>(
        &tools,
        READ_FILE,
        json!({"path": "README.md", "start_line": 1, "max_lines": 5}),
    );
    holds::<ListDirArgs>(&tools, LIST_DIR, json!({"path": ""}));
    holds::<ProposeProjectArgs>(
        &tools,
        PROPOSE_PROJECT,
        json!({
            "name": "Tally",
            "description": "A habit tracker for the browser.",
            "kind": "static web app",
            "tools": ["html", "javascript", "node:test"],
            "rationale": "Plain files, a headless test runner, nothing to install.",
            "autonomy": "balanced",
            "starting_setup": "index.html, app.js, test/app.test.js, README.md; test with node --test.",
            "kinds": [proposed_kind()],
            "workflow": [workflow_step()],
            "agents": [proposed_agent()]
        }),
    );
    holds::<CheckCapabilityArgs>(&tools, CHECK_CAPABILITY, capability_args());
    let propose = &tool(&tools, PROPOSE_PROJECT).parameters["properties"];
    holds_item::<ProposedKind>(&propose["kinds"]["items"], proposed_kind());
    holds_item::<WorkflowStep>(&propose["workflow"]["items"], workflow_step());
    holds_item::<ProposedAgent>(&propose["agents"]["items"], proposed_agent());
    let kind = &propose["kinds"]["items"]["properties"];
    let field = json!({"name": "title", "type": "string", "description": "Its title.", "multiline": true,
               "title": "Title", "options": "a, b", "default": "a", "minimum": 0.5,
               "maximum": 9.0, "unit": "px"});
    holds_item::<ProposedField>(&kind["fields"]["items"], field);
    let slot = json!({"name": "sheet", "accepts": "image/*", "many": false, "description": "d",
                      "contract": "sprite_animation@1", "glob": "{id}.png",
                      "spec": {"frame_size": "64x64", "states": [{"name": "idle", "frames": 4}]}});
    holds_item::<ProposedSlot>(&kind["parts"]["items"], slot);
    let link = json!({"name": "cast", "kind": "character", "many": true, "description": "d",
                      "where": {"role": ["hero", "villain"]}});
    holds_item::<ProposedRef>(&kind["refs"]["items"], link);
    assert_eq!(
        kind["fields"]["items"]["properties"]["type"]["enum"],
        json!(names(&[
            FieldType::String,
            FieldType::Number,
            FieldType::Integer,
            FieldType::Boolean,
            FieldType::List
        ]))
    );
    assert_eq!(
        propose["workflow"]["items"]["properties"]["by"]["enum"],
        json!(names(&[
            StepBy::Agent,
            StepBy::ProjectAgent,
            StepBy::Command,
            StepBy::User
        ]))
    );
    holds::<CheckEnvironmentArgs>(&tools, CHECK_ENVIRONMENT, json!({}));
    holds::<ProposeVersionControlArgs>(
        &tools,
        PROPOSE_VERSION_CONTROL,
        json!({"reason": "Your other projects use git, and this one is code."}),
    );
}

#[test]
fn every_existing_project_creator_tool_matches_its_argument_type() {
    let tools = catalog().existing_project_creator.tools;
    holds::<ReadFileArgs>(
        &tools,
        READ_FILE,
        json!({"path": "README.md", "start_line": 1, "max_lines": 5}),
    );
    holds::<ListDirArgs>(&tools, LIST_DIR, json!({"path": ""}));
    holds::<SearchFilesArgs>(
        &tools,
        SEARCH_FILES,
        json!({"query": "fn main", "path": "src", "max_results": 20}),
    );
    holds::<AskUserArgs>(&tools, ASK_USER, ask_user_args());
    holds::<ProposeProjectArgs>(
        &tools,
        PROPOSE_PROJECT,
        json!({
            "name": "Tally",
            "description": "A habit tracker for the browser.",
            "kind": "static web app",
            "tools": ["html", "javascript", "node:test"],
            "rationale": "Plain files and a headless test runner already.",
            "autonomy": "balanced",
            "starting_setup": "",
            "kinds": [proposed_kind()],
            "workflow": [workflow_step()],
            "agents": [proposed_agent()]
        }),
    );
    holds::<CheckCapabilityArgs>(&tools, CHECK_CAPABILITY, capability_args());
    holds::<CheckEnvironmentArgs>(&tools, CHECK_ENVIRONMENT, json!({}));
    holds::<ProposeVersionControlArgs>(
        &tools,
        PROPOSE_VERSION_CONTROL,
        json!({"reason": "The code is here, and your other projects use git."}),
    );
}

/// A kind a proposal defines, with every field set.
fn proposed_kind() -> Value {
    json!({
        "id": "sprite",
        "name": "Sprite",
        "description": "A character's animation frames.",
        "extends": "file",
        "fields": [{"name": "frames", "type": "integer", "description": "How many."}],
        "parts": [{"name": "sheet", "accepts": "image/png", "many": false, "description": "d",
                   "contract": "sprite_animation@1", "glob": "{id}.png",
                   "spec": {"frame_size": "64x64", "states": [{"name": "idle", "frames": 4}]}}],
        "refs": [{"name": "palette", "kind": "palette", "many": false, "description": "d",
                  "where": {"use": "brand"}}],
        "folder": "art/sprites",
        "discover": "art/sprites/*.png"
    })
}

/// A workflow step, with every field set.
fn workflow_step() -> Value {
    json!({
        "step": "Draw the sprites",
        "from": ["palette"],
        "to": ["sprite"],
        "by": "agent",
        "who": "pixel-artist"
    })
}

/// An agent a proposal sets up, with every field set.
fn proposed_agent() -> Value {
    json!({
        "id": "pixel-artist",
        "name": "Pixel artist",
        "purpose": "Draws sprites in the game's palette.",
        "consumes": [{"kind": "palette"}],
        "produces": [{"kind": "sprite", "slot": "sheet"}],
        "read_only": false,
        "focus": "the game's sprites and their palette",
        "why": "Meta's models can't make pictures."
    })
}

/// check_capability's arguments.
fn capability_args() -> Value {
    json!({"needs": [{"mime": "image/png", "direction": "write", "why": "it draws", "purpose": "sprite"}]})
}

/// [`holds`] for `schema`, an item schema nested in a tool's.
fn holds_item<T: DeserializeOwned + Serialize>(schema: &Value, full: Value) {
    let tools = [ToolSpec {
        name: "item".to_string(),
        description: String::new(),
        parameters: schema.clone(),
    }];
    holds::<T>(&tools, "item", full);
}

/// Every value of an enum, as serde writes them.
fn names<T: Serialize>(values: &[T]) -> Vec<Value> {
    values
        .iter()
        .map(|v| serde_json::to_value(v).expect("serializes"))
        .collect()
}

fn category_index(c: DecisionCategory) -> usize {
    // Exhaustive on purpose: a new category fails to compile here until
    // `all_categories` and the schemas list it.
    match c {
        DecisionCategory::Product => 0,
        DecisionCategory::Design => 1,
        DecisionCategory::Code => 2,
        DecisionCategory::Testing => 3,
        DecisionCategory::Dependencies => 4,
        DecisionCategory::Architecture => 5,
        DecisionCategory::Data => 6,
        DecisionCategory::Destructive => 7,
        DecisionCategory::External => 8,
        DecisionCategory::Spending => 9,
        DecisionCategory::Security => 10,
        DecisionCategory::Licensing => 11,
        DecisionCategory::Environment => 12,
        DecisionCategory::Other => 13,
    }
}

fn all_categories() -> Vec<DecisionCategory> {
    use DecisionCategory::*;
    let all = vec![
        Product,
        Design,
        Code,
        Testing,
        Dependencies,
        Architecture,
        Data,
        Destructive,
        External,
        Spending,
        Security,
        Licensing,
        Environment,
        Other,
    ];
    for (i, c) in all.iter().enumerate() {
        assert_eq!(category_index(*c), i);
    }
    all
}

fn enum_of(tools: &[ToolSpec], name: &str, property: &str) -> Vec<Value> {
    tool(tools, name).parameters["properties"][property]["enum"]
        .as_array()
        .unwrap_or_else(|| panic!("{name}.{property} has an enum"))
        .clone()
}

#[test]
fn enums_list_exactly_the_serde_names() {
    let catalog = catalog();
    let agent = &catalog.project_agent.tools;
    let categories = names(&all_categories());
    let doors = names(&[Door::OneWay, Door::TwoWay]);
    let impacts = names(&[Impact::Low, Impact::High]);
    assert_eq!(enum_of(agent, ASK_USER, "door"), doors);
    assert_eq!(enum_of(agent, ASK_USER, "category"), categories);
    assert_eq!(enum_of(agent, ASK_USER, "impact"), impacts);
    assert_eq!(enum_of(agent, RECORD_ASSUMPTION, "category"), categories);
    assert_eq!(enum_of(agent, RECORD_ASSUMPTION, "impact"), impacts);
    let directions = json!(names(&[Direction::Read, Direction::Write]));
    for name in [CREATE_SPECIALIST, CHECK_CAPABILITY] {
        assert_eq!(
            tool(agent, name).parameters["properties"]["needs"]["items"]["properties"]["direction"]
                ["enum"],
            directions,
            "{name}"
        );
    }
    let creator = &catalog.project_creator.tools;
    assert_eq!(enum_of(creator, ASK_USER, "category"), categories);
    assert_eq!(
        enum_of(creator, PROPOSE_PROJECT, "autonomy"),
        names(&[
            AutonomyLevel::GuideMe,
            AutonomyLevel::Balanced,
            AutonomyLevel::Autonomous
        ])
    );
}

#[test]
fn dispatch_offers_exactly_the_catalogs_specialists() {
    let catalog = catalog();
    let ids: Vec<Value> = catalog.specialists.iter().map(|s| json!(s.id)).collect();
    for name in [DISPATCH_SPECIALIST, FOLLOW_UP_TASK] {
        assert_eq!(
            enum_of(&catalog.project_agent.tools, name, "specialist"),
            ids,
            "{name}"
        );
    }
}

#[test]
fn the_agents_have_the_contracted_tools_in_order() {
    let catalog = catalog();
    let tool_names = |tools: &[ToolSpec]| tools.iter().map(|t| t.name.clone()).collect::<Vec<_>>();
    assert_eq!(
        tool_names(&catalog.project_agent.tools),
        [
            READ_FILE,
            LIST_DIR,
            SEARCH_FILES,
            CHECK_ENVIRONMENT,
            ASK_USER,
            RECORD_ASSUMPTION,
            DISPATCH_SPECIALIST,
            FOLLOW_UP_TASK,
            TASK_STATUS,
            MESSAGE_TASK,
            STOP_TASK,
            RUN_JOB,
            CREATE_SPECIALIST,
            CHECK_CAPABILITY,
            KEEP_ATTACHMENT,
            SAVE_ITEM,
            polywright_backend::tools::COPY_ITEM,
            polywright_backend::tools::SET_KIND,
            polywright_backend::tools::SET_PANEL,
            FIND_ITEMS,
            MERGE_ITEMS,
            PLACE_OUTPUT,
            READ_PANEL,
            EDIT_PANEL,
            PANEL_VERSIONS,
            RESTORE_PANEL,
            REPORT_BUG,
            PROPOSE_STRUCTURE,
            PROPOSE_PANEL,
            polywright_backend::tools::SUGGEST_PANEL
        ]
    );
    assert_eq!(
        tool_names(&catalog.project_creator.tools),
        [
            ASK_USER,
            PROPOSE_PROJECT,
            READ_FILE,
            LIST_DIR,
            CHECK_ENVIRONMENT,
            CHECK_CAPABILITY,
            PROPOSE_VERSION_CONTROL
        ]
    );
    assert_eq!(
        tool_names(&catalog.existing_project_creator.tools),
        [
            READ_FILE,
            LIST_DIR,
            SEARCH_FILES,
            ASK_USER,
            PROPOSE_PROJECT,
            CHECK_ENVIRONMENT,
            CHECK_CAPABILITY,
            PROPOSE_VERSION_CONTROL
        ]
    );
    for t in catalog
        .project_agent
        .tools
        .iter()
        .chain(&catalog.project_creator.tools)
        .chain(&catalog.existing_project_creator.tools)
    {
        assert!(!t.description.is_empty(), "{} has a description", t.name);
        assert_eq!(t.parameters["type"], "object", "{}", t.name);
    }
}

#[test]
fn tool_names_and_ids_are_unique() {
    let catalog = catalog();
    for tools in [
        &catalog.project_agent.tools,
        &catalog.project_creator.tools,
        &catalog.existing_project_creator.tools,
    ] {
        let unique: BTreeSet<&str> = tools.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(unique.len(), tools.len());
    }
    let mut ids = vec![
        catalog.project_agent.id.as_str(),
        catalog.project_creator.id.as_str(),
    ];
    ids.extend(catalog.specialists.iter().map(|s| s.id.as_str()));
    let unique: BTreeSet<&str> = ids.iter().copied().collect();
    assert_eq!(unique.len(), ids.len());
    assert_eq!(catalog.project_agent.id, PROJECT_AGENT_ID);
    assert_eq!(catalog.project_agent.name, "Project Agent");
    assert_eq!(catalog.project_creator.id, PROJECT_CREATOR_ID);
    assert_eq!(catalog.project_creator.name, "Project Creator");
    // The same agent, in its other mode.
    assert_eq!(catalog.existing_project_creator.id, PROJECT_CREATOR_ID);
    assert_eq!(catalog.existing_project_creator.name, "Project Creator");
}

// ── Instructions ─────────────────────────────────────────────────────────────

#[test]
fn the_project_agent_names_every_one_way_category_and_tool() {
    let catalog = catalog();
    let text = &catalog.project_agent.instructions;
    for category in all_categories().into_iter().filter(|c| c.always_one_way()) {
        let name = serde_json::to_value(category).expect("serializes");
        let name = name.as_str().expect("a string");
        assert!(text.contains(&format!("- {name}: ")), "lists {name}");
    }
    for t in &catalog.project_agent.tools {
        assert!(text.contains(&t.name), "names {}", t.name);
    }
    for phrase in [
        "investigator",
        "# When no specialist fits",
        "# Content a model must handle",
        "never made as text or code",
        "dispatch the project agent the `media` context names",
        "never fall back to the coder",
        "Creating an agent is a two-way door",
        "# The project's items",
        "set `target` to the item its output fills",
        "not a generic generator",
        "model/stl",
        "If they declined",
        "if they dismiss it",
        "land in the project on their own",
        "conflict resolver",
        "undo it, in History",
        "Never claim work was done that wasn't",
        "not allowed to assume",
        "2-4 options",
        "acceptance",
        "# Bug reports about PolyWright",
        "not one of these",
        "one focused question",
        "leave it false unless",
        "their conversation would be included",
        "exclude it in the Report dialog",
        "never say a report was filed",
        "goes to propose_panel, with what they asked for and what you found",
        "Make a panel that",
        "name the panel's id in the task",
        "never a message through chat",
        "`agent` sink",
        "A small change to a panel that exists you make yourself with edit_panel",
        "Read the panel first with read_panel, and never rebuild it from memory",
        "PolyWright refuses an edit that reworks the panel",
        "tell the user plainly what went wrong",
        "It changes that panel in place, adds none, and reads the panel as it is",
        "restore the matching one with restore_panel",
    ] {
        assert!(text.contains(phrase), "says {phrase:?}");
    }
    for gone in ["propose_view", "[view", "view action", "A2UI"] {
        assert!(!text.contains(gone), "still says {gone:?}");
    }
    assert!(!text.contains(&guide::panel_guide()));
}

#[test]
fn every_agent_lists_the_context_regions_it_is_given() {
    let catalog = catalog();
    let agent = &catalog.project_agent.instructions;
    for region in [
        "project",
        "kinds",
        "media",
        "specialists",
        "preferences",
        "decisions",
        "attachments",
        "file_refs",
        "files",
        "commands",
        "panels",
        "tasks",
        "focus",
        "file_reads",
        "panel_reads",
        "checks",
        "origin",
    ] {
        assert!(agent.contains(&format!("`{region}`")), "names {region}");
    }
    let given = agent
        .split("# What you are given")
        .nth(1)
        .and_then(|rest| rest.split("\n# ").next())
        .unwrap();
    // The keyed regions and `origin` say what they hold under their own
    // headings, so the instructions only name them.
    assert!(
        given.contains(
            ", `file_reads`, `panel_reads`, `checks` and `origin` each say what they hold."
        )
    );
    assert!(!given.contains("- `origin`: "));
    for gone in [
        "after these instructions",
        "`panel` context",
        "fenced excerpt",
    ] {
        assert!(!agent.contains(gone), "still says {gone:?}");
    }
    for creator in [
        &catalog.project_creator.instructions,
        &catalog.existing_project_creator.instructions,
    ] {
        assert!(creator.contains("# What you are given"));
        assert!(creator.contains("- `preferences`"));
        assert!(creator.contains("`file_reads`, `checks` and `origin` each say what they hold."));
        assert!(
            !creator.contains("- `specialists`"),
            "creators dispatch nothing"
        );
        assert!(!creator.contains("{CONTEXT}"));
    }
}

#[test]
fn the_project_agent_asks_before_dispatching_an_unclear_request() {
    let catalog = catalog();
    let text = &catalog.project_agent.instructions;
    let at = |phrase: &str| {
        text.find(phrase)
            .unwrap_or_else(|| panic!("says {phrase:?}"))
    };
    // Any task: understood first, information before questions, then doors.
    for phrase in [
        "Before you dispatch any task, check that you know what the user wants",
        "what it must show or do, where its data comes from, what its controls do",
        "touches accounts, credentials, money or publishing",
        "find out what you can first (Information before questions)",
        "A one-way door: always ask with ask_user before dispatching, whatever the user's autonomy",
        "Guide me: ask. Balanced: ask when the impact is high, otherwise decide. Autonomous: decide.",
        "call record_assumption with what you assumed, why it fits, and how to revert it",
        "Never dispatch on a guess about a one-way door",
        "never ask about what the project's files or the context already answer",
        "The specialists ask the user too, under the same rules",
        "Call check_environment when the answer depends on the user's own setup",
        "the panels in the `panels` context",
    ] {
        at(phrase);
    }
    assert!(at("# Information before questions") < at("Before you dispatch any task"));
    // A panel is agreed as a proposal, whatever the user's autonomy: the
    // Project Agent opens it and asks nothing the proposer will.
    for phrase in [
        "A panel shows the project's kinds",
        "builds nothing until they press Build it",
        "never ask the questions the proposer will ask",
        "Look first only as far as it helps the proposer",
        "One panel per proposal",
        "the proposer asks which account, which service and what the button may do",
    ] {
        at(phrase);
    }
    // What a panel that touches an account may do is asked by the proposer.
    let proposer = &catalog.panel_proposer.instructions;
    for phrase in [
        "a panel to deploy to AWS",
        "ask which account, which service and what each button may do",
        "never from a guess",
    ] {
        assert!(proposer.contains(phrase), "says {phrase:?}");
    }
}

#[test]
fn the_project_agent_keeps_talking_while_tasks_run() {
    let catalog = catalog();
    let text = &catalog.project_agent.instructions;
    for phrase in [
        // When work becomes a task, and when it is a conversation.
        "# A task, or the conversation",
        "A dedicated task, for work that takes time or changes files",
        "An answer in the conversation",
        // Dispatching returns at once, and the user hears of it.
        "return at once, saying the task started and giving its id",
        "tell the user in a sentence or two that you started it",
        "stay available",
        // Tasks run side by side; dependent work waits.
        "Independent tasks may run at once",
        "Work that needs another task's result goes in `then`",
        "each step starts by itself when the one before has landed",
        "never dispatch a queued step yourself",
        "use follow_up_task",
        // No turn of its own when a task ends.
        "You get no turn of your own when a task ends",
        "never promise to report back once a task lands",
        "The steps you queued in `then` start by themselves",
        // What must exist first is code's to know, and is chained.
        "a dispatch made from a piece that is still empty is refused",
        "put the refused dispatch in their `then`",
        // Questions about tasks are answered from their status.
        "Answer questions about tasks",
        "from their status in the `tasks` context",
        "call task_status",
        // Stopping is the user's call.
        "stop_task only when the user asks you to",
        // Adjusting a running task is a message, not a restart.
        "tell it with message_task rather than stopping and restarting it",
        "it keeps its work so far",
        "doesn't take messages, or that it has finished",
    ] {
        assert!(text.contains(phrase), "says {phrase:?}");
    }
    assert!(!text.contains("one at a time, each informed by the last result"));
    assert!(!text.contains("comes back as the result of dispatch_specialist"));
    let order = |phrase: &str| text.find(phrase).expect(phrase);
    assert!(order("# A task, or the conversation") < order("# While tasks run"));
    assert!(order("# While tasks run") < order("# Dispatching specialists"));
    let dispatch = &tool(&catalog.project_agent.tools, DISPATCH_SPECIALIST).description;
    assert!(dispatch.contains("runs on its own"), "{dispatch}");
    assert!(!dispatch.contains("comes back as this tool's result"));
}

#[test]
fn the_project_agent_saves_a_new_item_before_it_is_drawn_and_never_dispatches_a_kind_s_change() {
    // Live run 7 (2026-11-11): told that a target not yet saved is made
    // with its id, the Project Agent dispatched the tile artist on an
    // unsaved tile set, whose sheet needs the tiles a plan reads from the
    // item's record; refused, it sent an investigator and a coder to
    // change the kind, which neither can.
    let catalog = catalog();
    let text = &catalog.project_agent.instructions;
    for phrase in [
        "To make a new item the user names, save it first with save_item (its name and the \
         fields their words give), then give it as `target` (`recipe/lemon-tart`, \
         `sprite/fire-imp`)",
        "a part whose spec needs values the item itself holds, such as a tile sheet's tiles \
         or a sprite's states, is planned from the saved item, and its dispatch is refused \
         until the item is saved",
        // A kind's file or an item's record is never a specialist's to
        // edit. An item's media is made again by its agent, through
        // `target`; a change that keeps the rest is the media editor's
        // (live run 9: "make the outline two pixels thicker and keep
        // everything else" went to the maker, which drew a new sheet), but
        // for an animated sheet, which its maker changes a frame at a time
        // (live run 10: the editor answered a sheet at its own size).
        "Never dispatch a specialist to edit a kind's file or an item's record (its fields and \
         links) under `.polywright/`: change an item's fields and links yourself with \
         save_item. Its pictures, clips, sounds and models are made again (from its fields, or \
         new ones) by the agent that makes them, with `target` and `slot`; a change to a \
         picture, sound or video as it is, keeping the rest, is the media editor's, with \
         `file`, except the sheet of an animated part: the agent that makes it redraws each \
         frame from the one it has, with `animation` {\"change\": true}, as the `origin` line \
         about the file says. Tell the two apart by what the user asks, and dispatch the agent they name \
         when they name one.",
        // Live run 9: asked to make a theme 30 seconds, the Project Agent
        // sent the user to edit the kind's file by hand; the item's own
        // field sets the length.
        "A value of a part's spec that an item sets, such as a sound's length or a picture's \
         size, is changed on that item: the `kinds` context says which of its fields sets each \
         one (\"each item sets seconds by its field `seconds`\"), so save that field with \
         save_item, then have the part made again with `target` and `slot`.",
        "When the kind has no such field for the value, the value is the kind's, the same for \
         every item: change it on the kind with set_kind, giving the piece again with its new \
         spec.",
        // The movie demo (#407): a storyboard frame had no place for a
        // picture, and the Project Agent could only say that was missing.
        "Change a kind yourself with set_kind: when the project needs to keep something it has \
         no place for (a picture on a storyboard frame, a status on a task, a new kind of \
         thing altogether), add the piece or make the kind, then say what was added.",
        "A kind that holds a file an agent should make needs an agent that makes it: when the \
         project has none, say so and offer to create one.",
        "Taking a piece out loses what items hold in it, so ask the user first. Never send the \
         user to edit anything under `.polywright/` by hand.",
        "When a report or a refusal lists what can be done, offer the user only those answers, \
         each one you carry out from their reply.",
    ] {
        assert!(text.contains(phrase), "says {phrase:?}");
    }
    assert!(!text.contains("correct its file in `.polywright/kinds/`"));
    assert!(!text.contains("A target that does not exist yet is made with that id"));
    assert!(!text.contains("Never dispatch a specialist to change a kind or an item"));
    assert!(!text.contains("can't be changed here"));
    assert!(!text.contains("Nothing in PolyWright changes an existing kind"));
    assert!(!text.contains("through the agent that makes them"));
    let order = |phrase: &str| text.find(phrase).expect(phrase);
    assert!(order("Never dispatch a specialist to edit a kind") < order("# When no specialist"));
    let dispatch = tool(&catalog.project_agent.tools, DISPATCH_SPECIALIST);
    let target = dispatch.parameters["properties"]["target"]["description"]
        .as_str()
        .expect("a description");
    assert!(target.contains("Save a new item first with save_item, then name it here."));
    assert!(!target.contains("An id not taken yet makes that item"));
}

#[test]
fn the_project_agent_hands_anything_slow_to_a_task() {
    let catalog = catalog();
    let text = &catalog.project_agent.instructions;
    for phrase in [
        // The rule, and what counts as slow.
        "anything that will take you more than a few seconds goes to a task",
        "more than a few reads, any change to code or files, and any creating or changing of a panel",
        "the specialist in the list that fits it best",
        // A one-off job may get its own specialist, when none fits.
        "Prefer an existing specialist whenever it fits",
        "whether the job recurs or is a one-off",
        "Never do such work yourself in the conversation because no specialist fits",
        "your tool results tell you to hand the rest to a task",
        // Where each message was asked from.
        "A message starting `[from panel <id>]`",
        "A change request in it that names no panel is about that one",
    ] {
        assert!(text.contains(phrase), "says {phrase:?}");
    }
    assert!(!text.contains("recurring in this project"));
    assert!(!text.contains("For a small panel you can write yourself"));
    let read = &tool(&catalog.project_agent.tools, READ_PANEL).description;
    assert!(read.contains("a rework with propose_panel"), "{read}");
}

#[test]
fn the_project_agent_starts_the_job_asked_for_and_names_its_button() {
    // Issue #308: asked to run the game, it started a panel task for a
    // button and printed a shell line; asked to build it, it proposed a
    // plan of other work. Issue #336: asked to run the game, it said
    // which button to press instead of running it.
    let catalog = catalog();
    let text = &catalog.project_agent.instructions;
    for phrase in [
        "- `commands`: the project's command items, each with what it runs and the panels whose \
         buttons run it. Only when it has some.",
        "When the user's message asks for what a command item in `commands` runs, the project \
         as it is built, started or tested, and exactly one item fits, start it with run_job and \
         its key as `commands` lists it: it runs as its panel's Run button does, behind the same \
         approvals, and its output shows on that panel.",
        "When you only describe a job, name its button and its panel.",
        // Review of #336: how a job ended is read, never guessed.
        "- `runs`: how each command item last ran (succeeded, failed with its error lines, \
         stopped, out of time) and which wait for the user's approval or run now, whether \
         run_job or a button started it. Only when there is something to tell.",
        "How it ended is in `runs` from then on: read it there when the user asks.",
        // Review of #308: "build the game" in a new project means make it.
        "Work beyond the run, such as making or changing the project or fixing what a run \
         showed, is a request like any other; when the words could mean either, or more than \
         one item could be meant, name the buttons and ask which they meant before running \
         anything.",
        "Never start a job to check your own work, because a task finished, or for anything but \
         the user's own ask.",
        "Don't start a task, change a panel, propose a plan or give a shell line for it.",
        "When no item runs it and the project's files name the line, make the command item and \
         attach its button in one step, as below; when nothing names one, say so.",
        "Making a button runs nothing: its press runs it, or run_job when the user asks for the \
         run, behind its approvals.",
    ] {
        assert!(text.contains(phrase), "says {phrase:?}");
    }
    assert!(!text.contains("say which button does it"));
    // The rule comes before how a command item is made, which it points to.
    let points = text
        .find("When the user's message asks for what a command item")
        .unwrap();
    let makes = text
        .find("When the user asks for a button that runs something")
        .unwrap();
    assert!(points < makes);
}

#[test]
fn run_job_starts_only_the_one_job_the_user_asked_for() {
    // Issue #336: the tool's own words hold the rule, wherever it is read.
    let catalog = catalog();
    let says = &tool(&catalog.project_agent.tools, RUN_JOB).description;
    for phrase in [
        "Use it only when the user's message in this turn asks for that job to be run and \
         exactly one command item matches.",
        "When \"build\", \"run\" or \"test\" could mean work rather than the job, or more than \
         one job could be meant, ask first.",
        "Never start a job to check your own work, because a task finished, or from a notice.",
        "the same approvals",
        "its panel",
    ] {
        assert!(says.contains(phrase), "says {phrase:?}: {says}");
    }
    let command = &tool(&catalog.project_agent.tools, RUN_JOB).parameters["properties"]["command"];
    assert!(
        command["description"]
            .as_str()
            .unwrap()
            .contains("`commands`")
    );
    // The Project Creator has no project to run.
    for tools in [
        &catalog.project_creator.tools,
        &catalog.existing_project_creator.tools,
    ] {
        assert!(tools.iter().all(|tool| tool.name != RUN_JOB));
    }
}

#[test]
fn the_project_agent_makes_a_mock_s_change_in_the_real_source() {
    let catalog = catalog();
    let text = &catalog.project_agent.instructions;
    for phrase in [
        // A change request from a mock goes to the real source, then the
        // mock is redrawn from it.
        "`[change request from panel \"<title>\" (<id>) ...] ...`",
        "Dispatch a task that makes the change in the project's real source",
        "not only for code",
        "follow it up with the `panel_designer` (follow_up_task), naming the mock's panel id in the task, to redraw the mock",
        "Never only edit the mock.",
        // What landed is what the task says landed.
        "What landed is what the task's card and its report (task_status) say landed",
    ] {
        assert!(text.contains(phrase), "says {phrase:?}");
    }
}

#[test]
fn the_project_agent_never_assumes_a_project_is_software() {
    let catalog = catalog();
    let text = &catalog.project_agent.instructions;
    for phrase in [
        "Never assume a project is software",
        "editing a video, writing and scheduling posts",
        "create one with create_specialist",
        "for software, the tests that must pass",
        "the investigator answers questions about the project's files",
        "the user's partner for this project",
        "You don't do the work yourself",
        "\"keep the intro under a minute\"",
    ] {
        assert!(text.contains(phrase), "says {phrase:?}");
    }
    // A visual editor is drawn natively where it can be, never as number
    // inputs: the proposer's to say, who drafts the panel.
    let proposer = &catalog.panel_proposer.instructions;
    for phrase in [
        "a raster for pixel art, a tile grid for maps",
        "never make do with a table or number inputs",
    ] {
        assert!(proposer.contains(phrase), "says {phrase:?}");
    }
    for skew in ["building this product", "write code yourself", "App.tsx"] {
        assert!(!text.contains(skew), "{skew}");
    }
    assert!(
        !text.contains("including the tests that must pass"),
        "acceptance never assumes tests"
    );
}

#[test]
fn the_project_creator_covers_the_interview_and_names_its_tools() {
    let catalog = catalog();
    let text = &catalog.project_creator.instructions;
    for t in &catalog.project_creator.tools {
        assert!(text.contains(&t.name), "names {}", t.name);
    }
    for phrase in [
        "Guide me",
        "Balanced",
        "Autonomous",
        "The outcome",
        "The workflow",
        "The tools they already use",
        "Start from the evidence",
        "What to automate",
        "Concerns",
        "# Only for software",
        "platform",
        "integrations",
        "Never ask about a stack, a package manager, a test runner or a platform for a project \
         that isn't software",
        "Never assume a project is software",
        "closed binary formats",
        "GUI-only toolchains",
        "no test runner",
        "heavy native SDKs without a command-line build",
        "When the project is software, push back",
        "starting_setup",
        "at most a hello-world skeleton that proves the build/run loop works",
        "Never any content: no sprites, tilesets, levels, story, spells, copy",
        "never a file inside a kind's folder",
        // What the work makes: kinds, a workflow and agents, made here.
        "What the work makes and works from",
        "make the thing itself here",
        "# Kinds, workflow and agents",
        "Never conclude that nothing can be made here",
        "name one only when check_environment shows it installed",
        "call check_capability with the types its kinds' parts take",
        "its provider scout offers the user a provider to connect",
        "propose that agent anyway",
        "Never drop it or ask whether to",
        "Never a template, a \"bible\" or a list standing in for one of your kinds",
        "never rule it out in the proposal",
        "Never a test command for a project that isn't software with tests",
        "\"a weekly YouTube channel\"",
        "tools: the apps, services and languages",
        "Recommend nothing out of habit",
        "Call check_environment once, before any question about tools",
        "# Version control and other tools",
        "may not",
        "call propose_version_control with your reason, before propose_project",
        "If it isn't needed, don't ask",
        "Treat every other tool the same way",
        "for software the stack, the package manager and the test runner",
        "Never pick one because it is popular or usual",
        "Never rule out an ignore file (`.gitignore`) of your own accord",
        "When the user said themselves that they want none",
        "it never sets up version control",
    ] {
        assert!(text.contains(phrase), "says {phrase:?}");
    }
    for habit in [
        "right for most people",
        "a git repository if there is none",
        "scaffold",
        "stack:",
        "new product",
        // Live run 8: the Project Agent read this as "no .gitignore", and
        // the setup's build needed one for Godot's cache.
        "A .gitignore only if the project uses git",
    ] {
        assert!(!text.contains(habit), "no longer says {habit:?}");
    }
    let order = |phrase: &str| text.find(phrase).expect(phrase);
    assert!(order("# The interview") < order("# Only for software"));
    assert!(order("# Only for software") < order("Ask one question at a time"));
}

#[test]
fn no_agent_recommends_out_of_habit() {
    let catalog = catalog();
    let agent = &catalog.project_agent.instructions;
    for phrase in [
        "Recommend nothing out of habit",
        "Set `recommended` only when the user's own evidence points to an option",
        "never from habit",
    ] {
        assert!(agent.contains(phrase), "says {phrase:?}");
    }
    assert!(!agent.contains("sensible default"));
    assert!(!agent.contains("with options and a recommendation"));
    for tools in [
        &catalog.project_agent.tools,
        &catalog.project_creator.tools,
        &catalog.existing_project_creator.tools,
    ] {
        let ask = tool(tools, ASK_USER);
        assert!(ask.description.contains("never out of habit"));
        let recommended = &ask.parameters["properties"]["recommended"]["description"];
        assert!(
            recommended
                .as_str()
                .unwrap()
                .contains("Leave it out when nothing")
        );
    }
    let creator = &catalog.project_creator.tools;
    let propose = tool(creator, PROPOSE_PROJECT);
    assert!(
        propose
            .description
            .contains("It sets up no version control")
    );
    assert!(
        !propose
            .description
            .contains("a git repository if there is none")
    );
    let version = tool(creator, PROPOSE_VERSION_CONTROL);
    for phrase in ["only after check_environment", "one-way door", "may not"] {
        assert!(version.description.contains(phrase), "says {phrase:?}");
    }
    let assumption = tool(&catalog.project_agent.tools, RECORD_ASSUMPTION);
    assert!(
        !assumption.parameters["properties"]["rationale"]["description"]
            .as_str()
            .unwrap()
            .contains("default")
    );
    let scaffolder = serde_json::to_string(&specialist(&catalog, SCAFFOLDER_ID).graph).unwrap();
    // No ignore file out of habit: the plan makes one only when `rules`
    // calls for one, and the rules name when that is.
    let setup = &specialist(&catalog, SCAFFOLDER_ID).graph;
    let plan = prompt_words(designer_stage(setup, "plan"));
    assert!(plan.contains("- the ignore file, whenever `rules` calls for one"));
    assert!(!plan.contains("- a .gitignore"));
    let rules = rules_region(setup)["seed"]["literal"]
        .as_str()
        .expect("rules");
    assert!(rules.contains(&format!(
        "is made {}:",
        crate::specialists::IGNORE_FILE_WHEN
    )));
    assert!(rules.contains("it lists only that tool's own standard entries"));
    assert!(scaffolder.contains("never a"));
    assert!(!scaffolder.contains("prefer the standard library"));
}

#[test]
fn both_creators_propose_kinds_a_workflow_and_agents_in_any_project_s_words() {
    let catalog = catalog();
    let planner = serde_json::to_string(&specialist(&catalog, PANEL_DESIGNER_ID).graph).unwrap();
    for text in [
        &catalog.project_creator.instructions,
        &catalog.existing_project_creator.instructions,
        &planner,
    ] {
        assert!(!text.contains("{KINDS_AND_AGENTS}"));
        // No one kind of project is the default: no film words anywhere.
        let lower = text.to_lowercase();
        for word in ["storyboard", "movie", "film"] {
            assert!(!lower.contains(word), "{word}");
        }
    }
    for text in [
        &catalog.project_creator.instructions,
        &catalog.existing_project_creator.instructions,
    ] {
        assert!(text.contains("# Kinds, workflow and agents"));
        assert!(text.contains("check_capability"));
        for phrase in [
            "takes `options`",
            "never a text field of ids",
            "Every number has a `default`",
            "names its `contract`",
            "tile_sheet@1",
            // Live run 11's creator gave the user a step they had asked
            // to have made ("a tile map layout for each level"), because
            // a map is edited on a grid.
            "the user only for a step they say they will do themselves",
            "a thing they asked to have made is an agent's step",
        ] {
            assert!(text.contains(phrase), "says {phrase:?}");
        }
    }
    let existing = &catalog.existing_project_creator.instructions;
    for phrase in [
        "the folders and file types that hold them",
        "the kinds come from what is there",
        "Setting up moves and renames nothing",
        "its kinds included, has each agent designed",
    ] {
        assert!(existing.contains(phrase), "says {phrase:?}");
    }
}

#[test]
fn the_existing_project_creator_reads_first_and_proposes_no_starting_setup() {
    let catalog = catalog();
    let text = &catalog.existing_project_creator.instructions;
    assert_ne!(text, &catalog.project_creator.instructions);
    for t in &catalog.existing_project_creator.tools {
        assert!(text.contains(&t.name), "names {}", t.name);
    }
    for phrase in [
        "already exists",
        "Read the project first",
        "any other work kept in a folder",
        "Never assume a project is software",
        "When it is software, read the manifests too",
        "What they want agents to do or help with",
        "Never ask about a stack or a test runner for a project that isn't software",
        "When the project is software, push back",
        "Before you say anything, start from `project_map`",
        "Summarize what you found",
        "plain language",
        "Ask only what you cannot infer",
        "How much they want to be consulted is already set",
        "never ask about it",
        "What the project is for and how its work flows, only when",
        "Don't ask what the files answer",
        "Guide me",
        "Balanced",
        "Autonomous",
        "hard for agents to build, run or debug",
        "closed binary formats",
        "GUI-only toolchains",
        "no test runner",
        "starting_setup: leave it empty",
        "Call check_environment too",
        "only when the folder has none and the evidence says the project needs it",
        "If the folder is already under version control, or the project doesn't need it, don't ask",
        "changes nothing else",
    ] {
        assert!(text.contains(phrase), "says {phrase:?}");
    }
    for habit in ["right for most people", "git repository if it is not one"] {
        assert!(!text.contains(habit), "no longer says {habit:?}");
    }
    let order = |phrase: &str| text.find(phrase).expect(phrase);
    assert!(order("# Read the project first") < order("# Summarize what you found"));
    assert!(order("# Summarize what you found") < order("# Ask only what you cannot infer"));
    assert!(order("# Ask only what you cannot infer") < order("# Proposing the set-up"));
}

// ── Specialists ──────────────────────────────────────────────────────────────

/// How one stage of a built-in graph is set up: the role its models come
/// from, the stage it reviews when it is a review, its effort, and the
/// context settings that shape what its model is sent.
struct StageSetup {
    role: Role,
    reviews: Option<&'static str>,
    effort: &'static str,
    hide: &'static [&'static str],
    reset: &'static [&'static str],
}

/// A stage with no context settings.
const fn setup(role: Role, reviews: Option<&'static str>, effort: &'static str) -> StageSetup {
    StageSetup {
        role,
        reviews,
        effort,
        hide: &[],
        reset: &[],
    }
}

/// Every stage of every built-in graph, in one table: strong models and more
/// effort where a stage's output decides the result or guards it, fast ones
/// where a stage only copies structured regions into its answer.
fn expected_stage(id: &str, name: &str) -> StageSetup {
    use Role::{Defined, Design, Fast, Open, Review};
    match (id, name) {
        (AGENT_CREATOR_ID, "study" | "plan") => setup(Open, None, "medium"),
        (AGENT_CREATOR_ID, "review") => setup(Review, Some("plan"), "medium"),
        // One whole SpecialistDraft, read from regions alone.
        (AGENT_CREATOR_ID, "design") => StageSetup {
            reset: &["conversation"],
            ..setup(Defined, None, "medium")
        },
        // Repairs exactly what PolyWright refused, in a whole definition
        // that must otherwise come back unchanged: the strongest text model.
        (AGENT_CREATOR_ID, "fix_design") => setup(Open, None, "high"),
        (BUG_FILER_ID, "file") => setup(Defined, None, "low"),
        (BUG_FILER_ID, "report") => setup(Fast, None, "low"),
        (CODER_ID, "discover" | "plan") => setup(Open, None, "medium"),
        (CODER_ID, "implement") => setup(Defined, None, "low"),
        // discover's probes are settled into `discovery` and `workflow`;
        // `test_results` stays in view as the evidence implement's claims
        // are checked against.
        (CODER_ID, "review") => StageSetup {
            hide: &["scratch"],
            ..setup(Review, Some("implement"), "high")
        },
        (CODER_ID, "reassess" | "error_recovery") => setup(Open, None, "high"),
        // Its bindings and verified fields are extracted, not summarised.
        (CODER_ID, "summary") => setup(Defined, None, "low"),
        (CONFLICT_RESOLVER_ID, "triage" | "split") => setup(Defined, None, "low"),
        (CONFLICT_RESOLVER_ID, "resolve" | "resolve_file" | "resolve_stale" | "resolve_held") => {
            setup(Open, None, "high")
        }
        // The one stage that reads each worker's merged file before it lands.
        (CONFLICT_RESOLVER_ID, "review") => setup(Review, Some("resolve_file"), "medium"),
        (CONFLICT_RESOLVER_ID, "error_recovery") => setup(Open, None, "medium"),
        (CONFLICT_RESOLVER_ID, "report") => setup(Fast, None, "low"),
        (INVESTIGATOR_ID, "investigate") => setup(Open, None, "medium"),
        (INVESTIGATOR_ID, "report") => setup(Fast, None, "low"),
        // Mapping one kind's fields onto another's is well defined once
        // the two are read.
        (crate::ITEM_WRITER_ID, "write") => setup(Defined, None, "medium"),
        (crate::ITEM_WRITER_ID, "report") => setup(Fast, None, "low"),
        (JOB_DERIVER_ID, "study") => setup(Open, None, "medium"),
        (JOB_DERIVER_ID, "jobs") => setup(Fast, None, "low"),
        (MODEL_DESIGNER_ID, "design") => setup(Open, None, "medium"),
        (MODEL_DESIGNER_ID, "review") => StageSetup {
            reset: &["findings"],
            ..setup(Review, Some("design"), "medium")
        },
        (MODEL_DESIGNER_ID, "done") => setup(Fast, None, "low"),
        // One arrangement, from regions alone, held to a schema.
        (crate::PANEL_BUILDER_ID, "arrange") => setup(Defined, None, "low"),
        (PANEL_DESIGNER_ID, "plan" | "write_panel") => setup(Design, None, "medium"),
        (PANEL_DESIGNER_ID, "write") => StageSetup {
            hide: &["guide", "reading"],
            ..setup(Defined, None, "low")
        },
        (PANEL_DESIGNER_ID, "summary") => StageSetup {
            hide: &["guide", "reading"],
            reset: &["conversation"],
            ..setup(Fast, None, "low")
        },
        (PROJECT_EXPLORER_ID, "explore") => setup(Open, None, "medium"),
        (PROJECT_EXPLORER_ID, "map") => setup(Defined, None, "low"),
        (LIMIT_SCOUT_ID, "research" | "report") => setup(Fast, None, "low"),
        (PROVIDER_SCOUT_ID, "research") => setup(Open, None, "medium"),
        // Its report can carry a whole provider script the user then runs.
        (PROVIDER_SCOUT_ID, "report") => setup(Defined, None, "medium"),
        (SCAFFOLDER_ID, "plan") => setup(Open, None, "medium"),
        (SCAFFOLDER_ID, "build") => setup(Defined, None, "low"),
        (SCAFFOLDER_ID, "verify") => setup(Review, Some("build"), "high"),
        (SCAFFOLDER_ID, "error_recovery") => setup(Open, None, "high"),
        (SCAFFOLDER_ID, "summary") => setup(Fast, None, "low"),
        _ => panic!("{id} {name}: no expected setup"),
    }
}

/// `stage` of `definition` holds the models of its role, bare and with no
/// provider, and nothing of the role words that Leviath would refuse.
fn assert_stage_model(definition: &SpecialistDefinition, stage: &Value) {
    let id = definition.id.as_str();
    let name = stage["name"].as_str().expect("a stage name");
    let StageSetup {
        role,
        reviews,
        effort,
        hide,
        reset,
    } = expected_stage(id, name);
    let at = format!("{id} {name}");
    let table = polywright_core::capability::roles::table();
    let expected: Vec<Value> = match reviews {
        None => table.entries(role),
        Some(reviewed) => {
            let author = stages(&definition.graph)
                .iter()
                .find(|other| other["name"] == reviewed)
                .expect("the reviewed stage");
            let head = author["model"]["models"][0]["model"]
                .as_str()
                .expect("a head");
            table
                .reviewer_list(table.family_of(head))
                .iter()
                .map(|model| json!({"model": model.id}))
                .collect()
        }
    };
    assert_eq!(stage["model"]["models"], json!(expected), "{at}");
    for entry in expected {
        let model = entry["model"].as_str().expect("a bare model");
        assert_eq!(
            entry.as_object().map(Map::len),
            Some(1),
            "{at}: only a model"
        );
        assert!(
            !model.contains('/') && !model.starts_with("meta"),
            "{at}: {model}"
        );
        assert!(!model.contains("-contributor"), "{at}: {model}");
    }
    assert_eq!(stage["model"]["allow_user_default"], false, "{at}");
    assert_eq!(stage["model"]["effort"], effort, "{at}");
    let listed = |key: &str| -> Vec<&str> {
        stage
            .get(key)
            .and_then(Value::as_array)
            .map(|names| names.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default()
    };
    assert_eq!(listed("hide"), hide, "{at}: hide");
    assert_eq!(listed("reset"), reset, "{at}: reset");
    assert!(
        stage.get("role").is_none()
            && stage.get("model_role").is_none()
            && stage.get("reviews").is_none(),
        "{at}"
    );
    let recorded = StageRole {
        stage: name.to_string(),
        role,
        reviews: reviews.map(str::to_string),
    };
    assert!(definition.roles.contains(&recorded), "{at}: not in roles");
    assert!(!stage["model"].to_string().contains("provider"), "{at}");
}

fn specialist<'a>(catalog: &'a AgentCatalog, id: &str) -> &'a SpecialistDefinition {
    catalog
        .specialist(id)
        .unwrap_or_else(|| panic!("no specialist {id}"))
}

fn stages(graph: &Value) -> &Vec<Value> {
    graph["stages"].as_array().expect("a graph has stages")
}

fn stage_names(graph: &Value) -> BTreeSet<String> {
    stages(graph)
        .iter()
        .map(|s| s["name"].as_str().expect("a stage has a name").to_string())
        .collect()
}

fn tools_of(stage: &Value) -> Vec<&str> {
    stage["tools"]
        .as_array()
        .map(|t| t.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default()
}

/// Every object anywhere in `value`, depth first.
fn objects(value: &Value) -> Vec<&Map<String, Value>> {
    let mut found = Vec::new();
    match value {
        Value::Object(map) => {
            found.push(map);
            for v in map.values() {
                found.extend(objects(v));
            }
        }
        Value::Array(items) => {
            for v in items {
                found.extend(objects(v));
            }
        }
        _ => {}
    }
    found
}

/// Every string anywhere in `value`.
fn strings(value: &Value) -> Vec<&str> {
    match value {
        Value::String(s) => vec![s.as_str()],
        Value::Array(items) => items.iter().flat_map(strings).collect(),
        Value::Object(map) => map
            .iter()
            .flat_map(|(k, v)| std::iter::once(k.as_str()).chain(strings(v)))
            .collect(),
        _ => Vec::new(),
    }
}

#[test]
fn the_specialists_are_the_contracted_six() {
    let catalog = catalog();
    let found: Vec<(&str, &str, bool)> = catalog
        .specialists
        .iter()
        .map(|s| (s.id.as_str(), s.name.as_str(), s.read_only))
        .collect();
    assert_eq!(
        found,
        [
            (CODER_ID, "Coder", false),
            (INVESTIGATOR_ID, "Investigator", true),
            (crate::ITEM_WRITER_ID, "Item writer", false),
            (SCAFFOLDER_ID, "Project setup", false),
            (PANEL_DESIGNER_ID, "Panel designer", false),
            (MEDIA_EDITOR_ID, "Media editor", false),
        ]
    );
    assert_eq!(catalog.specialist("nobody"), None);
    for s in &catalog.specialists {
        assert!(s.description.len() > 40, "{} describes itself", s.id);
    }
}

#[test]
fn every_graph_is_a_well_formed_inline_graph() {
    let catalog = catalog();
    // The media editor's model and types are set per task, from the file
    // it changes: its own tests hold it ([`crate::media_editor`]).
    let text = catalog.specialists.iter();
    for s in text.filter(|s| s.id != MEDIA_EDITOR_ID) {
        let graph = &s.graph;
        let id = &s.id;
        assert!(graph.is_object(), "{id}: an object");
        assert!(!stages(graph).is_empty(), "{id}: has stages");
        assert!(graph["layout"]["regions"].is_array(), "{id}: has a layout");
        assert!(
            graph["title"]
                .as_str()
                .is_some_and(|t| t.starts_with("PolyWright ")),
            "{id}: titled"
        );

        let names = stage_names(graph);
        assert_eq!(names.len(), stages(graph).len(), "{id}: unique stage names");
        assert!(
            names.contains(graph["entry"].as_str().expect("an entry")),
            "{id}: entry"
        );
        let edges = graph["edges"].as_array().expect("edges");
        for edge in edges {
            for end in ["from", "to"] {
                let stage = edge[end].as_str().expect("an edge end");
                assert!(names.contains(stage), "{id}: edge {end} {stage}");
            }
        }

        // Exactly one stage ends the run, and it is an output stage that
        // can submit and nothing else. A fan-out worker's stage ends its own
        // run, not this one.
        let terminal: Vec<&Value> = stages(graph)
            .iter()
            .filter(|st| st["allow_as_worker"] != true)
            .filter(|st| !edges.iter().any(|e| e["from"] == st["name"]))
            .collect();
        assert_eq!(terminal.len(), 1, "{id}: one terminal stage");
        assert_eq!(
            terminal[0]["mode"], "output",
            "{id}: ends in an output stage"
        );
        assert_eq!(
            tools_of(terminal[0]),
            ["submit_output"],
            "{id}: output stage tools"
        );
        // Every summary is Markdown, but the panel designer's and the
        // coder's, which PolyWright reads.
        let format = match id.as_str() {
            PANEL_DESIGNER_ID | CODER_ID => "json",
            _ => "markdown",
        };
        assert_eq!(
            terminal[0]["output"]["format"], format,
            "{id}: summary format"
        );

        // The same five inputs, `task` required and bound to its region; the
        // specialists that change code take the files panels show, and the
        // panel designer where its panels are kept, its scope, the kinds
        // and the workflow.
        let inputs = graph["inputs"].as_array().expect("inputs");
        let input_names: Vec<&str> = inputs
            .iter()
            .map(|i| i["name"].as_str().expect("a name"))
            .collect();
        let mut expected = SPECIALIST_INPUTS.to_vec();
        if [CODER_ID, SCAFFOLDER_ID].contains(&id.as_str()) {
            expected.push(MAINTAINED_INPUT);
        }
        if id == CODER_ID {
            expected.push(LIVE_VIEW_PROTOCOL_INPUT);
        }
        if id == PANEL_DESIGNER_ID {
            expected.extend(["storage", "scope", "kinds", "workflow"]);
        }
        // Every specialist that may touch the project's media hears which
        // models and agents make it.
        let hears = [
            CODER_ID,
            INVESTIGATOR_ID,
            crate::ITEM_WRITER_ID,
            SCAFFOLDER_ID,
            PANEL_DESIGNER_ID,
        ];
        if hears.contains(&id.as_str()) {
            expected.push(MEDIA_INPUT);
        }
        expected.push(AUTONOMY_INPUT);
        // Items are dispatched to these four: what a dispatch sends is named.
        // A panel's button sends the three the Project Agent dispatches a
        // selection and a scope too.
        let takes_items = [
            CODER_ID,
            INVESTIGATOR_ID,
            crate::ITEM_WRITER_ID,
            SCAFFOLDER_ID,
            PANEL_DESIGNER_ID,
        ];
        if takes_items.contains(&id.as_str()) {
            expected.push(ITEMS_INPUT);
            // The item writer is handed what a task copies from, too.
            if id == crate::ITEM_WRITER_ID {
                expected.push("copied");
            }
            expected.push(PANEL_INPUT);
            if id != PANEL_DESIGNER_ID {
                expected.extend(["selection", "scope"]);
            }
            if id != CODER_ID {
                expected.push(LIVE_VIEW_PROTOCOL_INPUT);
            }
            if id == PANEL_DESIGNER_ID {
                expected.extend([JOBS_INPUT, PROJECT_MAP_INPUT]);
            }
        }
        // The working agents take a focus in words, and the project map as
        // orientation.
        if [CODER_ID, INVESTIGATOR_ID, crate::ITEM_WRITER_ID].contains(&id.as_str()) {
            expected.extend(["focus", PROJECT_MAP_INPUT]);
        }
        assert_eq!(input_names, expected, "{id}: inputs");
        // Each takes files in an `attachments` region that says what it
        // accepts, so an item's file is never left to a default region.
        let attachments = graph["layout"]["regions"]
            .as_array()
            .expect("regions")
            .iter()
            .find(|region| region["name"] == ATTACHMENTS_REGION);
        assert_eq!(
            attachments.is_some(),
            takes_items.contains(&id.as_str()),
            "{id}: attachments region"
        );
        if let Some(region) = attachments {
            let accepts = region["accepts"].as_array().expect("accepts");
            assert!(accepts.contains(&json!("image/*")), "{id}: takes images");
        }
        assert_eq!(inputs[0]["required"], true, "{id}: task is required");
        let regions: BTreeSet<&str> = graph["layout"]["regions"]
            .as_array()
            .expect("regions")
            .iter()
            .map(|r| r["name"].as_str().expect("a region name"))
            .collect();
        for input in inputs {
            let region = input["binds"][0]["region"]
                .as_str()
                .expect("bound to a region");
            assert!(regions.contains(region), "{id}: {region} exists");
        }
        assert!(
            regions.contains("conversation"),
            "{id}: has a conversation region"
        );

        // Nothing an inline graph cannot carry: no code or script by file,
        // no seed from the blueprint's own directory. An answer's schema may
        // describe a file (a panel binds one); the graph never names one.
        let mut routing = graph.clone();
        for stage in routing["stages"].as_array_mut().expect("stages") {
            stage["output"]["schema"].take();
        }
        for object in objects(&routing) {
            assert!(
                !object.contains_key("file"),
                "{id}: names a file: {object:?}"
            );
        }
        for text in strings(&routing) {
            assert!(!text.starts_with("blueprint:"), "{id}: {text}");
            assert!(text.is_ascii(), "{id}: ASCII only: {text}");
        }

        // The blueprint authors its exact model preference order, with no
        // implicit user default standing in behind it.
        for stage in stages(graph) {
            assert_stage_model(s, stage);
            // A fan-out stage is capped by how often it is asked to fan
            // out; Leviath ignores its max_iterations.
            let cap = match &stage["mode"]["fan_out"] {
                Value::Null => &stage["max_iterations"],
                fan_out => &fan_out["max_attempts"],
            };
            assert!(cap.as_u64().is_some(), "{id}: {} capped", stage["name"]);
        }
        // Leviath runs a compaction model only on the provider it names, so
        // there is none, and nothing anywhere names a provider.
        assert!(graph.get("compaction").is_none(), "{id}: no compaction");
        for object in objects(graph) {
            assert!(
                !object.contains_key("provider"),
                "{id}: names a provider: {object:?}"
            );
        }
    }
}

#[test]
fn every_shell_stage_keeps_approvals_few_and_respects_a_denial() {
    let catalog = catalog();
    for id in [CODER_ID, SCAFFOLDER_ID] {
        let graph = &specialist(&catalog, id).graph;
        // An unattended task allows writes and edits, never the shell.
        assert_eq!(graph["tool_permissions"]["shell"], "ask", "{id}");
        // Each shell stage's prompt, its line breaks read as spaces.
        let prompts: Vec<(&str, String)> = stages(graph)
            .iter()
            .filter(|stage| tools_of(stage).contains(&"shell"))
            .map(|stage| {
                let name = stage["name"].as_str().expect("a stage has a name");
                let prompt = stage["system_prompt"].as_str().expect("a prompt");
                (
                    name,
                    prompt.split_whitespace().collect::<Vec<_>>().join(" "),
                )
            })
            .collect();
        assert!(prompts.len() >= 2, "{id}: has shell stages");
        for (name, prompt) in &prompts {
            let says = |text: &str| prompt.contains(text);
            assert!(
                says("waits for the user to approve it"),
                "{id} {name}: asks"
            );
            assert!(says("denie"), "{id} {name}: covers a denial");
            assert!(says("another way"), "{id} {name}: no workaround");
            assert!(!says("Nobody is watching"), "{id} {name}: someone approves");
            // Live run 8: `G=/path/godot; $G ...` asked again after every
            // "/approve task", since Leviath cannot read a variable's program.
            assert!(
                says("never through a shell variable"),
                "{id} {name}: spells its commands out"
            );
        }
        assert!(
            prompts.iter().any(|(_, p)| p.contains("Batch")),
            "{id}: batches its commands"
        );
        assert!(
            prompts.iter().any(|(_, p)| p.contains("and why")),
            "{id}: says why"
        );
    }
}

#[test]
fn the_investigator_can_only_read() {
    let catalog = catalog();
    let graph = &specialist(&catalog, INVESTIGATOR_ID).graph;
    let denied = ["write_file", "edit_file", "shell", "bash", "context_export"];
    for tool in denied {
        assert_eq!(graph["tool_permissions"][tool], "deny", "{tool} is denied");
    }
    for stage in stages(graph) {
        for tool in tools_of(stage) {
            assert!(!denied.contains(&tool), "{} offers {tool}", stage["name"]);
            assert!(
                !tool.starts_with('@'),
                "{} offers a tool group",
                stage["name"]
            );
        }
        assert!(
            stage.get("tool_permissions").is_none(),
            "no stage loosens the graph's"
        );
    }
}

#[test]
fn the_coder_and_scaffolder_can_change_files_and_report() {
    let catalog = catalog();
    for id in [CODER_ID, SCAFFOLDER_ID] {
        let graph = &specialist(&catalog, id).graph;
        let writes = stages(graph).iter().any(|stage| {
            let tools = tools_of(stage);
            tools.contains(&"write_file") && tools.contains(&"edit_file")
        });
        assert!(writes, "{id} has a stage that writes");
        // They may ask the user while they decide how the work goes, never
        // while they change files or run commands: those stages follow the
        // plan the user could still weigh in on.
        for stage in stages(graph) {
            let tools = tools_of(stage);
            if tools.iter().any(|tool| tool.starts_with("ask_user")) {
                for tool in ["write_file", "edit_file"] {
                    assert!(
                        !tools.contains(&tool),
                        "{id} {}: asks and writes",
                        stage["name"]
                    );
                }
            }
        }
    }
    let coder = &specialist(&catalog, CODER_ID).graph;
    assert_eq!(
        stage_names(coder),
        [
            "discover",
            "plan",
            "implement",
            "review",
            "reassess",
            "error_recovery",
            "summary"
        ]
        .map(str::to_string)
        .into(),
    );
}

#[test]
fn the_coder_and_scaffolder_keep_the_files_panels_show_current() {
    let catalog = catalog();
    for id in [CODER_ID, SCAFFOLDER_ID] {
        let graph = &specialist(&catalog, id).graph;
        let input = graph["inputs"]
            .as_array()
            .expect("inputs")
            .iter()
            .find(|input| input["name"] == MAINTAINED_INPUT)
            .expect("a maintained input");
        assert_eq!(input.get("required"), None, "{id}: maintained is optional");
        assert_eq!(input["binds"][0]["region"], MAINTAINED_INPUT);
        let region = graph["layout"]["regions"]
            .as_array()
            .expect("regions")
            .iter()
            .find(|region| region["name"] == MAINTAINED_INPUT)
            .expect("a maintained region");
        assert_eq!(region["kind"], "pinned", "{id}");
        let writer = stages(graph)
            .iter()
            .find(|stage| tools_of(stage).contains(&"edit_file"))
            .expect("a stage that edits");
        let prompt = writer["system_prompt"].as_str().expect("a prompt");
        for words in ["`maintained`", "update it", "Mermaid diagram in it valid"] {
            assert!(prompt.contains(words), "{id}: {words}");
        }
    }
}

#[test]
fn the_coder_binds_tuned_values_and_never_reads_polywrights_folder() {
    // Live run 7's coder parsed `.polywright/items/*.yaml` at run time.
    let catalog = catalog();
    let graph = &specialist(&catalog, CODER_ID).graph;
    let writer = stages(graph)
        .iter()
        .find(|stage| tools_of(stage).contains(&"edit_file"))
        .expect("a stage that edits");
    let prompt = writer["system_prompt"].as_str().expect("a prompt");
    for words in [
        "The project's code never reads `.polywright/`",
        "values file",
        "`polywright: <item>.<field>`",
        "say which in your",
    ] {
        assert!(prompt.contains(words), "{words}");
    }
    let review = stages(graph)
        .iter()
        .filter_map(|stage| stage["system_prompt"].as_str())
        .any(|prompt| prompt.contains("no code that reads `.polywright/`"));
    assert!(review, "the review checks it");
}

#[test]
fn the_coder_honours_values_units_keeps_docs_true_and_never_adds_a_line_to_record_a_change() {
    // Live run 8's coder used a hop height in px as the jump's speed, left
    // the README calling its scripts placeholders, and added
    // `## tracked: re-registered via edit_file` to scripts/player.gd when
    // Leviath's gate said no file change was recorded.
    let catalog = catalog();
    let graph = &specialist(&catalog, CODER_ID).graph;
    let prompts: Vec<&str> = stages(graph)
        .iter()
        .filter_map(|stage| stage["system_prompt"].as_str())
        .collect();
    let writer = stages(graph)
        .iter()
        .find(|stage| tools_of(stage).contains(&"edit_file"))
        .and_then(|stage| stage["system_prompt"].as_str())
        .expect("a stage that edits");
    for words in [
        "Never add a line or\n  comment only to record a change",
        "project's own docs (its README)",
        "a height in px\n  is how high",
    ] {
        assert!(writer.contains(words), "{words}");
    }
    let review = prompts
        .iter()
        .any(|prompt| prompt.contains("(a height in px is not\n  a speed)"));
    assert!(review, "the review checks units");
    let gated = graph["edges"]
        .as_array()
        .expect("edges")
        .iter()
        .find(|edge| edge["from"] == "implement" && edge["to"] == "review")
        .expect("implement goes to review");
    let message = gated["gate"]["message"]
        .as_str()
        .expect("its own gate message");
    for words in [
        "make those changes again with edit_file",
        "Never add a line or comment only to record a change",
    ] {
        assert!(message.contains(words), "{words}");
    }
}

#[test]
fn the_coder_keeps_its_throwaway_checks_in_the_scratch_folder_that_never_lands() {
    // Live run 7's coder left structural_checks.py in the project's root.
    let catalog = catalog();
    let graph = &specialist(&catalog, CODER_ID).graph;
    let writer = stages(graph)
        .iter()
        .find(|stage| tools_of(stage).contains(&"edit_file"))
        .expect("a stage that edits");
    let prompt = writer["system_prompt"].as_str().expect("a prompt");
    let scratch = format!("`{}/`", polywright_core::landing::SCRATCH);
    for words in [scratch.as_str(), "Never leave a loose script"] {
        assert!(prompt.contains(words), "{words}");
    }
}

#[test]
fn the_coder_writes_a_live_view_client_from_the_protocol_and_checks_it() {
    let catalog = catalog();
    let graph = &specialist(&catalog, CODER_ID).graph;
    let input = graph["inputs"]
        .as_array()
        .expect("inputs")
        .iter()
        .find(|input| input["name"] == LIVE_VIEW_PROTOCOL_INPUT)
        .expect("a protocol input");
    assert_eq!(input.get("required"), None, "the protocol is optional");
    assert_eq!(input["binds"][0]["region"], LIVE_VIEW_PROTOCOL_INPUT);
    let prompts: String = stages(graph)
        .iter()
        .filter_map(|stage| stage["system_prompt"].as_str())
        .collect();
    for words in [
        "`live_view_protocol`",
        "`PIPEUI_VIEW`",
        "run exactly as before",
        "polywright surface-test -- <the app's run command",
        "Start with the `file` profile",
        "only when the user wants more speed",
        "`--profile <that profile>`",
    ] {
        assert!(prompts.contains(words), "{words}");
    }
}

#[test]
fn live_views_are_proposed_with_evidence_and_their_client_is_asked_for() {
    let catalog = catalog();
    let agent = &catalog.project_agent.instructions;
    for words in [
        "# Live views of the user's app",
        "search_files for `PIPEUI_VIEW`",
        "call propose_panel for the panel and say in `findings`",
        "something the project needs first",
        "the user sees that before anything is added",
        "building the panel has the `coder` add the client first",
        "dispatch the `coder` with live_view true and the panel's error",
    ] {
        assert!(agent.contains(words), "instructions: {words}");
    }
    // The client is no longer asked for and built from chat, panel after.
    for gone in ["4. When they agree", "5. When the coder's task finishes"] {
        assert!(!agent.contains(gone), "instructions: {gone}");
    }
}

#[test]
fn the_scaffolder_plans_without_writing_or_running_anything() {
    let catalog = catalog();
    let graph = &specialist(&catalog, SCAFFOLDER_ID).graph;
    let plan = stages(graph)
        .iter()
        .find(|stage| stage["name"] == "plan")
        .expect("the scaffolder plans");
    for tool in ["shell", "bash", "write_file", "edit_file"] {
        assert!(!tools_of(plan).contains(&tool), "plan offers {tool}");
    }
    let prompt = plan["system_prompt"].as_str().expect("a prompt");
    assert!(prompt.contains("This stage only plans"), "plan says so");
    // Only build and verify run commands, so build's recorded writes are the
    // project's first files.
    let shell: BTreeSet<&str> = stages(graph)
        .iter()
        .filter(|stage| tools_of(stage).contains(&"shell"))
        .filter_map(|stage| stage["name"].as_str())
        .collect();
    assert_eq!(shell, BTreeSet::from(["build", "verify"]));
}

#[test]
fn project_setup_sets_up_any_kind_of_project_and_tests_only_software() {
    let catalog = catalog();
    let setup = specialist(&catalog, SCAFFOLDER_ID);
    assert_eq!(setup.id, "scaffolder", "the graph id stays");
    assert_eq!(setup.name, "Project setup");
    assert_eq!(setup.graph["title"], "PolyWright project setup");
    assert!(setup.description.contains("for any kind of project"));
    let prompt = |name: &str| {
        stages(&setup.graph)
            .iter()
            .find(|stage| stage["name"] == name)
            .and_then(|stage| stage["system_prompt"].as_str())
            .unwrap_or_else(|| panic!("a {name} prompt"))
            .to_string()
    };
    let plan = prompt("plan");
    for phrase in [
        "A project can be any kind",
        "a note, a sample or any content",
        "Never a file inside a folder `constraints` names",
        "when a README helps",
        "the check command, only when there is one",
        "never a test command for a project",
        // Software is known to build, without its window ever opening, and
        // gets the libraries it builds against itself.
        "its build command alone",
        "Never one that starts the program",
        "never a global install",
        "toolchain's configuration and the hello-world entry point",
    ] {
        assert!(plan.contains(phrase), "plan says {phrase:?}");
    }
    let verify = prompt("verify");
    for phrase in [
        "Every folder and file in `plan` exists",
        "When the plan has a check command",
        "no check command, run nothing",
        "nothing inside a folder `constraints` names",
    ] {
        assert!(verify.contains(phrase), "verify says {phrase:?}");
    }
    assert!(prompt("build").contains("none when the\nplan needs none"));
    let words = serde_json::to_string(&setup.graph).unwrap();
    for coding in [
        "skeleton",
        "scaffold instructions",
        "and stack",
        "the product",
    ] {
        assert!(!words.contains(coding), "no longer says {coding:?}");
    }
}

#[test]
fn every_choice_between_stages_falls_back_forward() {
    // Asked "which stage next?", a model can answer with no stage's name, and
    // Leviath then takes the first edge listed. That edge must lead forward,
    // never back to a stage already done, or a non-answer loops the run.
    let catalog = catalog();
    let internal = [
        &catalog.agent_creator,
        &catalog.provider_scout,
        &catalog.limit_scout,
        &catalog.bug_filer,
        &catalog.project_explorer,
        &catalog.conflict_resolver,
    ];
    for specialist in catalog.specialists.iter().chain(internal) {
        let graph = &specialist.graph;
        let order: Vec<&str> = stages(graph)
            .iter()
            .filter_map(|stage| stage["name"].as_str())
            .collect();
        let at = |name: &str| {
            order
                .iter()
                .position(|n| *n == name)
                .unwrap_or_else(|| panic!("{}: no stage {name}", specialist.id))
        };
        for from in &order {
            let followable: Vec<&str> = graph["edges"]
                .as_array()
                .expect("a graph has edges")
                .iter()
                .filter(|edge| edge["from"] == *from)
                .filter(|edge| {
                    matches!(edge["when"].as_str(), None | Some("always" | "llm_choice"))
                })
                .filter_map(|edge| edge["to"].as_str())
                .collect();
            if let [first, _, ..] = followable.as_slice() {
                assert!(
                    at(first) > at(from),
                    "{}: a non-answer after {from} goes back to {first}",
                    specialist.id
                );
            }
        }
    }
}

#[test]
fn every_name_shown_to_people_is_ascii() {
    let catalog = catalog();
    let mut texts = vec![
        catalog.project_agent.name.as_str(),
        catalog.project_agent.instructions.as_str(),
        catalog.project_creator.name.as_str(),
        catalog.project_creator.instructions.as_str(),
        catalog.existing_project_creator.instructions.as_str(),
    ];
    for t in catalog
        .project_agent
        .tools
        .iter()
        .chain(&catalog.project_creator.tools)
        .chain(&catalog.existing_project_creator.tools)
    {
        texts.push(t.description.as_str());
        texts.extend(strings(&t.parameters));
    }
    for s in catalog.specialists.iter().chain([
        &catalog.agent_creator,
        &catalog.provider_scout,
        &catalog.limit_scout,
        &catalog.bug_filer,
        &catalog.project_explorer,
        &catalog.conflict_resolver,
    ]) {
        texts.push(s.name.as_str());
        texts.push(s.description.as_str());
    }
    for text in texts {
        assert!(text.is_ascii(), "ASCII only: {text}");
    }
}

// ── The agent creator and the provider scout ─────────────────────────────────

fn output_spec(name: &str, schema: Value) -> Vec<ToolSpec> {
    vec![ToolSpec {
        name: name.to_string(),
        description: String::new(),
        parameters: schema,
    }]
}

/// The one stage of `graph` that ends the run (a fan-out worker's stage ends
/// only its own).
fn terminal(graph: &Value) -> &Value {
    let edges = graph["edges"].as_array().expect("edges");
    let ends: Vec<&Value> = stages(graph)
        .iter()
        .filter(|st| st["allow_as_worker"] != true)
        .filter(|st| !edges.iter().any(|e| e["from"] == st["name"]))
        .collect();
    assert_eq!(ends.len(), 1, "one terminal stage");
    ends[0]
}

#[test]
fn the_answers_schemas_match_their_types() {
    let need = json!({"mime": "model/obj", "direction": "read", "why": "it reads the meshes", "purpose": "scan"});
    holds::<ContentNeed>(
        &output_spec("need", tools::content_need()),
        "need",
        need.clone(),
    );
    holds::<SpecialistDraft>(
        &output_spec("draft", tools::specialist_draft()),
        "draft",
        json!({
            "id": "mesh-checker",
            "name": "Mesh checker",
            "description": "Checks meshes for holes.",
            "read_only": true,
            "focus": "the game's levels and their meshes",
            "needs": [need],
            "model_reason": "",
            "consumes": [{"kind": "level"}],
            "produces": [{"kind": "report", "slot": "content"}],
            "regions": [{"name": "findings", "reason": "what the run learned", "on_continue": "keep"}],
            "stages": [
                {"name": "inspect", "role": "work", "purpose": "prose", "outputs": []},
                {"name": "draw", "role": "make", "purpose": "sprite", "outputs": ["image/*"], "kind": {"kind": "report"}}
            ],
            "graph": {"entry": "inspect", "inputs": [{"name": "task", "type": {"kind": "text"}}], "edges": [{"when": "error"}]}
        }),
    );
    holds::<ScoutReport>(
        &output_spec("report", tools::scout_report()),
        "report",
        json!({
            "summary": "OpenRouter serves a model that reads meshes.",
            "how": {"kind": "api_key", "provider": "openrouter"},
            "sources": ["https://openrouter.ai/models"]
        }),
    );
    holds::<BugFiled>(
        &output_spec("filed", tools::bug_filed()),
        "filed",
        json!({
            "issue_url": "https://github.com/GEMISIS/poly-wright/issues/7",
            "gist_url": "https://gist.github.com/someone/abc"
        }),
    );
}

#[test]
fn every_way_to_connect_fits_the_scouts_schema() {
    let schema = &tools::scout_report()["properties"]["how"];
    let all = [
        ConnectHow::ApiKey {
            provider: "openai".to_string(),
            get_key_url: Some("https://platform.openai.com/api-keys".to_string()),
            steps: vec!["Sign up at platform.openai.com".to_string()],
        },
        ConnectHow::SignIn {
            provider: "codex".to_string(),
        },
        ConnectHow::Endpoint {
            name: "openrouter".to_string(),
            base_url: "https://openrouter.ai/api/v1".to_string(),
            models: vec!["acme/mesh-1".to_string()],
            needs_key: true,
        },
        ConnectHow::Script {
            name: "acme".to_string(),
            source: "fn initialize(config) { #{} }".to_string(),
            base_url: Some("https://api.acme.test".to_string()),
            models: vec!["mesh-1".to_string()],
            needs_key: false,
            steps: vec!["Pick the Creator plan".to_string()],
        },
    ];
    let mut kinds = Vec::new();
    for how in &all {
        let value = serde_json::to_value(how).expect("serializes");
        assert_eq!(check(schema, &value, "how"), Ok(()), "{value}");
        kinds.push(value["kind"].clone());
    }
    assert_eq!(schema["properties"]["kind"]["enum"], json!(kinds));
}

#[test]
fn the_creator_s_agents_gather_without_working_and_never_copy_a_field_or_paint_a_pickup() {
    // Live run 10's Level Designer: its intake looked up the items it was
    // given, wrote its notes, then tried to make the layout until its 10
    // turns ran out; its map held `flies_count: 5`, a copy of the level's
    // own `flies`, which a tuned fly count never reached; the fly pickup
    // was a tile a level could paint, and `water-top` filled the water.
    let catalog = catalog();
    let design = stages(&catalog.agent_creator.graph)
        .iter()
        .find(|stage| stage["name"] == "design")
        .and_then(|stage| stage["system_prompt"].as_str())
        .expect("a design stage");
    for phrase in [
        "already in `items` and `attachments`, so never look them up again",
        "it makes none of the work's files",
        "once its notes are written it ends its turn",
        "at least 12 iterations",
        "the item's own\nor another's",
        "never `flies_count` in its map",
        "never as a tile",
        "never repeated\nthrough the body below it",
    ] {
        assert!(design.contains(phrase), "says {phrase:?}");
    }
}

#[test]
fn the_creator_s_checks_read_the_part_s_contract_in_the_task_and_send_failures_back() {
    // Live run 13's Level Designer fixed its own map format in a prompt
    // (`null` for an empty cell) while its task said a legend gives an
    // empty cell "empty". Its validate stage checked the map against its
    // brief alone and passed; its report stage, which cannot send work
    // back, read the task, said FAIL, and the level never got a map.
    let catalog = catalog();
    let design = stages(&catalog.agent_creator.graph)
        .iter()
        .find(|stage| stage["name"] == "design")
        .and_then(|stage| stage["system_prompt"].as_str())
        .expect("a design stage")
        .replace("\n  ", " ");
    for phrase in [
        "writes it in the shape the part's contract says",
        "items__describe_part",
        "Never fix a format of your own for a part",
        "items__check_part ({\"path\": <the file it wrote>, \"item\", \"slot\"})",
        "checks it against that contract, with items__check_part",
        "has an edge back to the stage that makes it",
        "judges nothing anew",
    ] {
        assert!(design.contains(phrase), "says {phrase:?}");
    }
    // No dispatch states a part's contract in `task`: the creator never
    // points a stage there for it.
    assert!(!design.contains("format `task` states"));
    assert!(!design.contains("statement in `task`"));
}

#[test]
fn the_creator_s_checks_and_reports_judge_the_part_asked_for_and_nothing_beyond_it() {
    // A map that held its contract was failed over a link its level did
    // not have, code that could not read the map yet, and a parser no
    // stage ran.
    let catalog = catalog();
    let design = stages(&catalog.agent_creator.graph)
        .iter()
        .find(|stage| stage["name"] == "design")
        .and_then(|stage| stage["system_prompt"].as_str())
        .expect("a design stage")
        .replace("\n  ", " ");
    for phrase in [
        "the part the task asked for, against the request and the part's contract",
        "a part that breaks either fails",
        "every check and report stage's prompt says so",
        "a link the item does not have (the part is made without it, and the report says so)",
        "something outside the task's focus",
        "never as a finding",
        "a check the stage could not run (said as not run)",
        "pass or fail, judged as above",
        "holds the file it wrote to it with items__check_part",
    ] {
        assert!(design.contains(phrase), "says {phrase:?}");
    }
}

#[test]
fn the_creator_is_told_the_store_s_tools_come_unlisted_and_listing_one_narrows() {
    // A design that listed items__check_part beside its own tools would
    // keep that one store tool alone, and lose describe_part and every
    // proposal it needs to hand its part back.
    let catalog = catalog();
    let design = stages(&catalog.agent_creator.graph)
        .iter()
        .find(|stage| stage["name"] == "design")
        .and_then(|stage| stage["system_prompt"].as_str())
        .expect("a design stage")
        .replace("\n  ", " ");
    for phrase in [
        "come to every stage that calls tools without being listed",
        "Listing any items__ tool keeps only the ones listed",
        "a stage lists them only to narrow itself",
        "The stage has items__check_part",
        "as a store tool",
    ] {
        assert!(design.contains(phrase), "says {phrase:?}");
    }
    assert!(!design.contains("Give that stage items__check_part"));
}

#[test]
fn the_creator_and_the_scout_are_well_formed_and_answer_in_json() {
    let catalog = catalog();
    let creator = &catalog.agent_creator;
    let scout = &catalog.provider_scout;
    let filer = &catalog.bug_filer;
    assert_eq!(filer.id, BUG_FILER_ID);
    assert_eq!(catalog.specialist(BUG_FILER_ID), None, "not dispatchable");
    assert_eq!(
        (creator.id.as_str(), scout.id.as_str()),
        (AGENT_CREATOR_ID, PROVIDER_SCOUT_ID)
    );
    assert_eq!(
        catalog.specialist(AGENT_CREATOR_ID),
        None,
        "not dispatchable"
    );
    assert_eq!(
        catalog.specialist(PROVIDER_SCOUT_ID),
        None,
        "not dispatchable"
    );
    let answers = [
        (creator, tools::specialist_draft()),
        (scout, tools::scout_report()),
        (&catalog.limit_scout, specialists::limit_report()),
        (filer, tools::bug_filed()),
    ];
    for (s, schema) in answers {
        let (id, graph) = (&s.id, &s.graph);
        assert!(s.read_only, "{id}: read-only");
        assert!(s.description.len() > 40, "{id}: describes itself");
        assert!(
            graph["title"]
                .as_str()
                .is_some_and(|t| t.starts_with("PolyWright ")),
            "{id}: titled"
        );
        let names = stage_names(graph);
        assert!(
            names.contains(graph["entry"].as_str().expect("entry")),
            "{id}"
        );
        for edge in graph["edges"].as_array().expect("edges") {
            for end in ["from", "to"] {
                let stage = edge[end].as_str().expect("an edge end");
                assert!(names.contains(stage), "{id}: edge {end} {stage}");
            }
        }
        let end = terminal(graph);
        assert_eq!(end["mode"], "output", "{id}");
        assert_eq!(tools_of(end), ["submit_output"], "{id}");
        // Each answer is held to its type's schema, which Leviath checks
        // on every submission: the creator's design too.
        assert_eq!(end["output"]["format"], "json", "{id}");
        assert_eq!(end["output"]["schema"], schema, "{id}: the type's schema");
        // Every working stage still reports when it fails or runs out of
        // ways forward.
        let edges = graph["edges"].as_array().expect("edges");
        for stage in stages(graph).iter().filter(|st| st["mode"] != "output") {
            for when in ["error", "dead_end"] {
                assert!(
                    edges
                        .iter()
                        .any(|e| e["from"] == stage["name"] && e["when"] == when),
                    "{id}: {} has a {when} edge",
                    stage["name"]
                );
            }
        }
        // Nothing writes or runs anything, and no stage loosens that.
        for tool in [
            "write_file",
            "edit_file",
            "shell",
            "bash",
            "install_global_tool",
        ] {
            assert_eq!(graph["tool_permissions"][tool], "deny", "{id}: {tool}");
        }
        for stage in stages(graph) {
            assert!(stage.get("tool_permissions").is_none(), "{id}");
            assert!(stage["max_iterations"].as_u64().is_some(), "{id}: capped");
            for tool in tools_of(stage) {
                assert!(
                    !["write_file", "edit_file", "shell", "bash"].contains(&tool),
                    "{id}: {} offers {tool}",
                    stage["name"]
                );
            }
        }
        let regions: BTreeSet<&str> = graph["layout"]["regions"]
            .as_array()
            .expect("regions")
            .iter()
            .map(|r| r["name"].as_str().expect("a region name"))
            .collect();
        for input in graph["inputs"].as_array().expect("inputs") {
            let region = input["binds"][0]["region"].as_str().expect("bound");
            assert!(regions.contains(region), "{id}: {region} exists");
        }
        assert!(graph.get("compaction").is_none(), "{id}: no compaction");
        // The answer's schema may describe a provider; the graph never
        // routes to one.
        let mut routing = graph.clone();
        for stage in routing["stages"].as_array_mut().expect("stages") {
            stage["output"]["schema"].take();
        }
        for object in objects(&routing) {
            assert!(!object.contains_key("provider"), "{id}: names a provider");
            assert!(!object.contains_key("file"), "{id}: names a file");
        }
        for text in strings(graph) {
            assert!(text.is_ascii(), "{id}: ASCII only: {text}");
        }
    }
}

#[test]
fn the_creator_takes_the_specialist_inputs_and_learns_from_the_investigator() {
    let catalog = catalog();
    let graph = &catalog.agent_creator.graph;
    let inputs: Vec<&str> = graph["inputs"]
        .as_array()
        .expect("inputs")
        .iter()
        .map(|i| i["name"].as_str().expect("a name"))
        .collect();
    let mut expected = SPECIALIST_INPUTS.to_vec();
    expected.extend([
        KINDS_INPUT,
        PROJECT_MAP_INPUT,
        "setup",
        MODELS_INPUT,
        RESOLVED_MODELS_INPUT,
        AUTONOMY_INPUT,
    ]);
    assert_eq!(inputs, expected);
    let examples = graph["layout"]["regions"]
        .as_array()
        .expect("regions")
        .iter()
        .find(|r| r["name"] == "examples")
        .expect("an examples region");
    let example: Value = serde_json::from_str(
        examples["seed"]["literal"]
            .as_str()
            .expect("a literal seed"),
    )
    .expect("the example is JSON");
    // The example shows the role form, which expands to the shipped graph.
    let investigator = specialist(&catalog, INVESTIGATOR_ID);
    assert!(
        stages(&example)
            .iter()
            .all(|stage| stage.get("model_role").is_some())
    );
    let mut expanded = example;
    let roles = polywright_core::capability::roles::expand(&mut expanded).expect("expands");
    assert_eq!(expanded, investigator.graph);
    assert_eq!(roles, investigator.roles);
    let given = graph["layout"]["regions"]
        .as_array()
        .expect("regions")
        .iter()
        .find(|r| r["name"] == "roles")
        .expect("a roles region");
    assert_eq!(
        given["seed"]["literal"],
        polywright_core::capability::roles::table().words()
    );
    let prompt = stages(graph)
        .iter()
        .find(|s| s["name"] == "design")
        .expect("a design stage")["system_prompt"]
        .as_str()
        .expect("a prompt");
    let prompt = prompt.split_whitespace().collect::<Vec<_>>().join(" ");
    for phrase in [
        "allows write_file and edit_file",
        "Never \"allow\" the shell",
        "Leviath's built-in tools only",
        "task (also \"required\": true), constraints, acceptance, project, request, autonomy",
        "give each text stage a role and let PolyWright fill in its ranked models",
        "model_reason: briefly explain why the ordered models and effort fit the",
        "declare the ordered candidates and effort explicitly in the stage's `model` block",
        "stages that build, change files or report never ask",
        "PolyWright holds its answer to fields: the checks' `verdict`",
        "never run it again or get its effect another way",
        "mesh-checker",
        "read_only: true when it only reads",
        "# Making files: pictures, video, sound, 3D models",
        "# Context regions",
        "The conversation is the only region that may be \"compacting\"",
        "\"on_continue\" for the day a finished run is continued",
        "Every tool of every stage routes its results to a named region",
        "not a generic generator",
        "\"output_routing\": {\"image/*\": \"<region>\"}",
        "\"tools\": [\"submit_output\"] (an output stage is granted",
        // A media model takes no tools, and its prompt is the brief.
        "A stage that makes media names no tools: \"tools\": [], or [\"submit_output\"]",
        "\"prompt_regions\" naming the regions its brief is written into",
        "\"required\": true",
        "with \"accepts\" set to that slot's types",
        "Use `resolved_models` as evidence about which models can make or read the type and purpose",
        "PolyWright adds any you leave out",
        "{\"require_region_updated\": \"brief\"}",
        "consumes: the kinds in `kinds`",
        // Focus is in words, and code works by it, never by forced kinds.
        "focus: what its work centres on, in plain words about the work",
        "Never folders, paths or globs, and never a limit",
        "never for code: an agent that works on code works by its focus",
        "`beyond_focus` (each file changed outside the focus, and why)",
    ] {
        assert!(prompt.contains(phrase), "says {phrase:?}");
    }
}

#[test]
fn the_coder_ships_no_engine_call_it_doubts_and_uses_a_value_only_for_what_it_says() {
    // Live run 11's coder, with no Godot on the machine, set
    // `AudioStreamMP3.LOOP_FORWARD` with `loop_begin`/`loop_end` (an
    // AudioStreamWAV's API: the main scene failed to compile) for the second
    // run in a row. Its discover stage wrote the call into `workflow`, its
    // implement recorded it as "unconfirmed in-engine", and its review listed
    // it as "unconfirmed (not blocking)" beside calls it was sure of and
    // approved. Its first review also asked for every tuned value to drive
    // behaviour, so the track's tempo became the music's `pitch_scale` and its
    // 16 s duration a loop end that cut a 30.8 s track. Its discover stage
    // tried to save a check script to `/tmp` through a shell redirect.
    let catalog = catalog();
    let coder = &specialist(&catalog, CODER_ID).graph;
    let prompt_of = |name: &str| {
        stages(coder)
            .iter()
            .find(|stage| stage["name"] == name)
            .and_then(|stage| stage["system_prompt"].as_str())
            .unwrap_or_else(|| panic!("a {name} stage"))
    };
    for (stage, phrases) in [
        (
            "discover",
            &[
                "API REFERENCE:",
                "not in `/tmp`, not in the project",
                "the implement stage writes it in `.pw-scratch/`",
            ][..],
        ),
        (
            "implement",
            &[
                "write in `decisions` the members of that type",
                "A call you doubt is never shipped",
                "a fact about that file, never a control",
            ][..],
        ),
        (
            "review",
            &[
                "recall the members its class reference lists",
                "is NEEDS CHANGES, never a note",
                "never ask for a value to drive what it does not say",
            ][..],
        ),
    ] {
        let prompt = prompt_of(stage);
        for phrase in phrases {
            assert!(prompt.contains(phrase), "{stage} says {phrase:?}");
        }
    }
}

#[test]
fn the_coder_never_claims_a_run_it_did_not_make_and_confirms_the_apis_it_cannot_run() {
    // Live run 10's coder set `loop_mode = AudioStreamMP3.LOOP_FORWARD` (a
    // WAV stream's property; an MP3 stream has `loop`), checked its work
    // with a script that read the files, and reported the slice "bound
    // and verified in Godot 4" with no Godot on the machine. Its review
    // approved the call.
    let catalog = catalog();
    let coder = &specialist(&catalog, CODER_ID).graph;
    let prompt_of = |name: &str| {
        stages(coder)
            .iter()
            .find(|stage| stage["name"] == name)
            .and_then(|stage| stage["system_prompt"].as_str())
            .unwrap_or_else(|| panic!("a {name} stage"))
    };
    for (stage, phrases) in [
        (
            "discover",
            &[
                "RUNS HERE:",
                "never\nwrite or change a file here, through shell or otherwise",
            ][..],
        ),
        (
            "implement",
            &[
                "so confirm each one",
                "proves the wiring, not that the engine accepts it",
            ][..],
        ),
        (
            "review",
            &[
                "property or constant of another type",
                "a check that reads the files is not a run",
            ][..],
        ),
        (
            "summary",
            &[
                "Never say the change\nis verified, working or playable",
                "what was not run (`workflow`'s RUNS HERE",
            ][..],
        ),
    ] {
        // Line breaks read as spaces, so rewrapping a paragraph moves none.
        let words = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
        let prompt = words(prompt_of(stage));
        for phrase in phrases {
            assert!(prompt.contains(&words(phrase)), "{stage} says {phrase:?}");
        }
    }
}

/// The coder's edge from `from` to `to`.
fn coder_edge<'a>(graph: &'a Value, from: &str, to: &str) -> &'a Value {
    graph["edges"]
        .as_array()
        .expect("edges")
        .iter()
        .find(|edge| edge["from"] == from && edge["to"] == to)
        .unwrap_or_else(|| panic!("an edge from {from} to {to}"))
}

/// The coder's `name` stage's prompt.
fn coder_prompt<'a>(graph: &'a Value, name: &str) -> &'a str {
    stages(graph)
        .iter()
        .find(|stage| stage["name"] == name)
        .and_then(|stage| stage["system_prompt"].as_str())
        .unwrap_or_else(|| panic!("a {name} stage"))
}

#[test]
fn the_coder_leaves_implement_only_with_its_records_and_approves_only_after_rerunning_verify() {
    // Live run 12's coder had Godot here and ran it headless, yet wrote
    // nothing to `decisions` or `baseline`, used `AnimatedSprite2D.frames`
    // (Godot 3's name; Godot 4's is `sprite_frames`, which a compatibility
    // setter still takes, so no headless run caught it), and deleted the
    // check script VERIFY ran. Its review re-ran VERIFY, got exit code 2
    // and approved. So the records are gates, not prose, and review can't
    // approve without a VERIFY run of its own.
    let catalog = catalog();
    let coder = &specialist(&catalog, CODER_ID).graph;
    let regions: Vec<&str> = coder["layout"]["regions"]
        .as_array()
        .expect("regions")
        .iter()
        .filter_map(|region| region["name"].as_str())
        .collect();
    for region in VERIFY_REGIONS.iter().chain(&["review_run"]) {
        assert!(regions.contains(region), "the layout holds {region}");
    }
    let leave = &coder_edge(coder, "implement", "review")["gate"];
    assert_eq!(leave["require_modifications"], true);
    let required: Vec<&str> = leave["require_regions"]
        .as_array()
        .expect("regions implement must fill")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    let mut records = vec!["baseline", "decisions"];
    records.extend(VERIFY_REGIONS);
    assert_eq!(required, records);
    let message = leave["message"].as_str().expect("a message");
    for words in records {
        assert!(
            message.contains(&format!("`{words}`")),
            "the gate names {words}"
        );
    }
    let review = stages(coder)
        .iter()
        .find(|stage| stage["name"] == "review")
        .expect("a review stage");
    assert_eq!(
        review["tool_routing"]["tool_regions"]["shell"],
        "review_run"
    );
    let approve = &coder_edge(coder, "review", "summary")["gate"];
    assert_eq!(approve["require_region_updated"], "review_run");
    for (stage, phrases) in [
        (
            "discover",
            &[
                "BUILD:",
                "DOC DUMP:",
                "VERIFY runs BUILD, TESTS, RUN and EXERCISE",
            ][..],
        ),
        (
            "plan",
            &["`workflow`'s BUILD, TESTS, RUN and EXERCISE that can run here"][..],
        ),
        (
            "implement",
            &[
                "run DOC DUMP with BASELINE",
                "the class file in the dump that lists it",
                "Never delete or move what VERIFY runs",
                "context_write each step's region",
                "What the\n   engine prints as the run ends is a finding too",
                "in `_exit_tree` (or on `NOTIFICATION_PREDELETE`) in\n   Godot",
            ][..],
        ),
        (
            "review",
            &[
                "A VERIFY step that exits non-zero",
                "an exit notice such as \"resources",
                "a deprecation or compatibility warning",
                "against the dump in `.pw-scratch/`",
            ][..],
        ),
    ] {
        let prompt = coder_prompt(coder, stage);
        for phrase in phrases {
            assert!(prompt.contains(phrase), "{stage} says {phrase:?}");
        }
        // Godot sends no close request to a `--quit-after` run, so a coder
        // told to free players there would loop on the same notice.
        assert!(!prompt.contains("NOTIFICATION_WM_CLOSE_REQUEST"), "{stage}");
    }
}

#[test]
fn the_coder_verifies_like_a_developer_and_approves_only_with_no_failure_open() {
    // Live run 13's coder never ran the game: its engine was off PATH, and
    // its VERIFY was a load check that only imports. Run headless, the game
    // printed `ERROR: Index p_layer_id = 0 is out of bounds` on every solid
    // tile and exited 0, so its ground had no collision; review approved a
    // VERIFY that exited 127. So VERIFY is a developer's loop (build, the
    // tests, a bounded run, the change exercised), each step recorded by
    // key, and every failure is a checklist item that blocks review and
    // approval until a later run clears it.
    let catalog = catalog();
    let coder = &specialist(&catalog, CODER_ID).graph;
    let region = |name: &str| {
        coder["layout"]["regions"]
            .as_array()
            .expect("regions")
            .iter()
            .find(|region| region["name"] == name)
            .unwrap_or_else(|| panic!("the layout holds {name}"))
            .clone()
    };
    // A region per step, so the gate checks each step by name, not a count
    // of entries under any keys.
    for name in VERIFY_REGIONS {
        assert_eq!(region(name)["kind"], "pinned", "{name}");
    }
    assert_eq!(region("failures")["kind"], "checklist");
    let leave = &coder_edge(coder, "implement", "review")["gate"];
    assert_eq!(leave.get("require_region_entries"), None);
    let required = leave["require_regions"].as_array().unwrap();
    for name in VERIFY_REGIONS {
        assert!(required.contains(&json!(name)), "the gate waits for {name}");
    }
    assert_eq!(leave["require_no_open_items"], "failures");
    let approve = &coder_edge(coder, "review", "summary")["gate"];
    assert_eq!(approve["require_no_open_items"], "failures");
    assert_eq!(approve["require_region_updated"], "review_run");
    // A pass back to implement records every step again.
    let again = &coder_edge(coder, "review", "implement")["carry"]["custom"]["clear"];
    for name in VERIFY_REGIONS {
        assert!(again.as_array().unwrap().contains(&json!(name)), "{name}");
    }
    let tools = |name: &str| {
        stages(coder)
            .iter()
            .find(|stage| stage["name"] == name)
            .and_then(|stage| stage["tools"].as_array())
            .unwrap_or_else(|| panic!("a {name} stage"))
            .clone()
    };
    for tool in ["todo_add", "todo_done"] {
        assert!(
            tools("implement").contains(&json!(tool)),
            "implement has {tool}"
        );
    }
    assert!(tools("review").contains(&json!("todo_add")));
    assert!(!tools("review").contains(&json!("todo_done")));
    for (stage, phrases) in [
        (
            "discover",
            &["TESTS:", "RUN:", "EXERCISE:", "`project` says how a shell"][..],
        ),
        (
            "plan",
            &["no test framework", "a cheap one for this stack"][..],
        ),
        (
            "implement",
            &[
                "whatever its exit status",
                "SCRIPT ERROR",
                "todo_add it to `failures`",
                "`not_run`",
                "attach it first",
            ][..],
        ),
        ("review", &["todo_add each one to `failures`"][..]),
        (
            "summary",
            &["what was built, tested, run and exercised"][..],
        ),
    ] {
        let prompt = coder_prompt(coder, stage);
        for phrase in phrases {
            assert!(prompt.contains(phrase), "{stage} says {phrase:?}");
        }
    }
    for name in VERIFY_REGIONS {
        for stage in ["discover", "implement", "review", "summary"] {
            assert!(
                coder_prompt(coder, stage).contains(&format!("`{name}`")),
                "{stage} names the {name} region"
            );
        }
    }
    // The summary hands the steps back in its `verified` fields, each held
    // to the outcomes' enum: a missing step or outcome is refused.
    let schema = &terminal(coder)["output"]["schema"];
    assert_eq!(*schema, polywright_core::report::CodeReport::schema());
    // It is told to hand the report in whole, and shown one.
    let output = &terminal(coder)["output"];
    let said = output["instructions"].as_str().unwrap();
    assert!(said.starts_with(polywright_core::report::WHOLE_IN_CONTENT));
    let example = polywright_core::report::CodeReport::example();
    assert_eq!(output["example"], json!(example));
    let verified = &schema["properties"]["verified"];
    assert_eq!(verified["required"], json!(Verified::STEPS));
    for step in Verified::STEPS {
        assert_eq!(
            verified["properties"][step]["properties"]["outcome"]["enum"],
            json!(Outcome::NAMES)
        );
    }
}

#[test]
fn the_coder_tells_a_line_baseline_printed_from_one_the_change_made() {
    // In the live run of 2026-11-10 the live view coder's implement stage
    // defended a warning the project's vendored test addon printed before
    // any edit, and the task took a second implement and review round on
    // Opus: the review's rule made any error line NEEDS CHANGES, and
    // `baseline` held only which tests passed. So `baseline` records the
    // lines BASELINE already printed, and the review names those as
    // pre-existing instead of sending the change back.
    let catalog = catalog();
    let coder = &specialist(&catalog, CODER_ID).graph;
    let words = |name: &str| {
        let stage = stages(coder)
            .iter()
            .find(|stage| stage["name"] == name)
            .unwrap_or_else(|| panic!("a {name} stage"));
        prompt_words(stage)
    };
    for (stage, phrases) in [
        (
            "discover",
            &[
                "no error line, whatever its exit status, but what BASELINE already showed before the change",
            ][..],
        ),
        (
            "implement",
            &[
                "which tests pass and which already fail, each step's exit status as BASELINE ran it, then, under the heading `pre-existing lines:`, every error and warning line BASELINE printed, verbatim, one per line, a line printed more than once listed once with how many times",
                "Anything `baseline` already showed (a line under `pre-existing lines:`, or a step's non-zero exit) that the change did not touch is not a failure of this change, unless the task is to fix it: leave it, and do not run steps again to chase it.",
                "For each other failure you see, todo_add it to `failures`",
                "each one `baseline` lists marked \"(pre-existing)\"",
                "A step whose only lines, and non-zero exit, are ones `baseline` already showed is `passed`.",
            ][..],
        ),
        (
            "review",
            &[
                "Anything `baseline` already showed (a line under `pre-existing lines:`, or a step's non-zero exit) that the change did not touch is not NEEDS CHANGES: name it in your verdict as pre-existing and move on.",
                "A line or exit `baseline` does not show, or one whose cause the change touched (a file it edited, a call it added), keeps the rule above.",
                "Never run a step again, or another command, to chase anything `baseline` already showed",
                // Every safeguard stays.
                "is NEEDS CHANGES: name the line",
                "todo_add each one to `failures`",
                "Anything that passed in `baseline` and fails now is a regression",
                "If the user denies it, do not run it again",
            ][..],
        ),
        (
            "summary",
            &[
                "the change's own error and warning lines come first; the lines `baseline` lists under `pre-existing lines:` follow, each marked \"(pre-existing)\", and so does a non-zero exit `baseline` already had",
            ][..],
        ),
    ] {
        let prompt = words(stage);
        for phrase in phrases {
            assert!(prompt.contains(phrase), "{stage} says {phrase:?}");
        }
    }
    // The review keeps its reach: its tools, cap and hidden regions are
    // what they were.
    let review = stages(coder)
        .iter()
        .find(|stage| stage["name"] == "review")
        .expect("a review stage");
    assert_eq!(
        review["tools"],
        json!([
            "read_file",
            "read_files",
            "list_dir",
            "shell",
            "context_read",
            "todo_add"
        ])
    );
    assert_eq!(review["max_iterations"], 20);
    assert_eq!(review["hide"], json!(["scratch"]));
    // `baseline` holds what all four steps printed: it is sized like the
    // four `verify_*` regions together.
    let baseline = coder["layout"]["regions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|region| region["name"] == "baseline")
        .unwrap();
    assert_eq!(baseline["budget"], json!({"percent": "4%", "max": 24000}));
    // `baseline` reaches the review on the way back from it, too.
    let back = &coder_edge(coder, "review", "implement")["carry"]["custom"]["carry"];
    assert!(back.as_array().unwrap().contains(&json!("baseline")));
    // The summary's schema says how a step's detail marks those lines.
    let detail = &polywright_core::report::CodeReport::schema()["properties"]["verified"]["properties"]
        ["build"]["properties"]["detail"]["description"];
    assert!(detail.as_str().unwrap().contains("marked (pre-existing)"));
}

/// The coder's VERIFY regions: one per step, named after it.
const VERIFY_REGIONS: [&str; 4] = [
    "verify_build",
    "verify_tests",
    "verify_run",
    "verify_exercise",
];

#[test]
fn the_coder_fits_bodies_to_the_tiles_and_spawns_them_in_free_cells() {
    // Live run 12's beetle, a 20 px body, spawned at row 9 right under a
    // platform at row 8, in a 16 px gap, and stuck there; its music was
    // guarded with `FileAccess.file_exists("res://...")`, false in an
    // exported game; and the frog's input step overwrote the knockback its
    // hit had just set.
    let catalog = catalog();
    let coder = &specialist(&catalog, CODER_ID).graph;
    for (stage, phrases) in [
        (
            "implement",
            &[
                "size it from the tile size",
                "every spawn cell is free in the layout",
                "the engine's resource loader",
                "never\n  overwritten by the next frame's input step",
            ][..],
        ),
        (
            "review",
            &[
                "each entity's spawn cell against the layout",
                "a file-system check on a packed resource",
            ][..],
        ),
    ] {
        let prompt = coder_prompt(coder, stage);
        for phrase in phrases {
            assert!(prompt.contains(phrase), "{stage} says {phrase:?}");
        }
    }
}

/// The prompt of `graph`'s stage `name`, its line breaks read as spaces.
fn stage_words(graph: &Value, name: &str) -> String {
    prompt_words(designer_stage(graph, name))
}

/// The coder's and project setup's graphs, by id.
fn rule_graphs(catalog: &AgentCatalog) -> Vec<(&'static str, &Value)> {
    [CODER_ID, SCAFFOLDER_ID]
        .into_iter()
        .map(|id| (id, &specialist(catalog, id).graph))
        .collect()
}

/// `graph`'s `rules` region.
fn rules_region(graph: &Value) -> &Value {
    graph["layout"]["regions"]
        .as_array()
        .expect("regions")
        .iter()
        .find(|region| region["name"] == "rules")
        .expect("a rules region")
}

#[test]
fn the_coder_and_scaffolder_list_a_tools_cache_in_the_ignore_file_landing_reads() {
    // Live run 12's coder ran Godot headless, and 17 of the 49 files it
    // landed were Godot's `.godot/` cache: the project had no ignore file,
    // and the rule asked for one only when the project used git. The rule
    // now lives in `rules`; the stage that edits makes what it calls for
    // and restates none of it, so the two cannot drift (live run 8).
    let rules = crate::specialists::run_rules();
    for words in [
        "PolyWright's landing leaves out what that file lists, git or not",
        "it lists only that tool's own standard entries",
    ] {
        assert!(rules.contains(words), "rules say {words:?}");
    }
    let catalog = catalog();
    for (id, graph) in rule_graphs(&catalog) {
        let writer = stages(graph)
            .iter()
            .find(|stage| tools_of(stage).contains(&"edit_file"))
            .map(prompt_words)
            .expect("a stage that edits");
        assert!(
            writer.contains("Make the ignore file `rules` calls for"),
            "{id}"
        );
        for restated in [
            "whether or not the project uses git",
            "standard entries",
            "creating it when there is none",
            "when the project uses git, make sure",
        ] {
            assert!(!writer.contains(restated), "{id} restates {restated:?}");
        }
    }
}

#[test]
fn when_an_ignore_file_is_made_is_said_once_for_the_rules_and_the_project_agent() {
    // Live run 8: the Project Agent's copy of the rule (git only) and the
    // setup build's copy (any tool's cache) disagreed, and the task said
    // "no .gitignore" while the build made one.
    use crate::specialists::{IGNORE_FILE_WHEN, USER_WORD, run_rules, setup_ignore_file};
    for condition in [
        "when the project's folder is a git repository",
        "when the instructions ask for one",
        "when a tool the work runs leaves its cache or output in the project",
    ] {
        assert!(IGNORE_FILE_WHEN.contains(condition), "{condition:?}");
    }
    let catalog = catalog();
    let propose = tool(&catalog.project_creator.tools, PROPOSE_PROJECT);
    let starting = propose.parameters["properties"]["starting_setup"]["description"]
        .as_str()
        .expect("a description");
    for (place, text) in [
        ("rules", run_rules()),
        ("guidance", setup_ignore_file()),
        ("instructions", catalog.project_creator.instructions.clone()),
        ("tool", starting.to_string()),
    ] {
        assert!(text.contains(IGNORE_FILE_WHEN), "{place} quotes the rule");
    }
    // The Project Agent never rules one out itself, and passes on the
    // user's own wish marked as theirs.
    let guidance = setup_ignore_file();
    assert!(guidance.contains("Never rule out an ignore file (`.gitignore`) of your own accord"));
    assert!(guidance.contains(&format!("on a line of its own starting `{USER_WORD}`")));
    for text in [&catalog.project_creator.instructions, &starting.to_string()] {
        assert!(text.contains(&guidance));
        assert!(!text.contains("A .gitignore only if the project uses git"));
        assert!(!text.contains("{IGNORE_FILE}"));
    }
}

#[test]
fn the_user_s_own_word_comes_first_and_is_marked_where_it_is_recorded() {
    // An answer the plan stage got was recorded only in `plan`, which ranks
    // below the rules, so a "no" to an ignore file was overridden.
    use crate::specialists::{USER_WORD, run_rules};
    let rules = run_rules();
    let order = |words: &str| rules.find(words).unwrap_or_else(|| panic!("{words:?}"));
    assert!(
        order("(1) the user's own word: `request`, and every line starting `User's word:`")
            < order("(2) these rules")
    );
    assert!(order("(2) these rules") < order("(3) `plan`"));
    assert!(order("(3) `plan`") < order("(4) `task`, the Project Agent's wording"));
    assert!(rules.contains("it never marks its own assumption so"));
    // Every stage that asks records the answer with the same mark, and the
    // ones that write or rewrite the plan keep it.
    let catalog = catalog();
    for (id, graph) in rule_graphs(&catalog) {
        for stage in stages(graph) {
            let name = stage["name"].as_str().expect("a name");
            let asks = tools_of(stage).contains(&"ask_user_choice");
            let words = prompt_words(stage);
            if asks {
                assert!(
                    words.contains(&format!("starting `{USER_WORD}`"))
                        || words.contains(&format!("as a `{USER_WORD}` line")),
                    "{id} {name} marks an answer"
                );
            }
        }
    }
    let coder = &specialist(&catalog, CODER_ID).graph;
    assert!(stage_words(coder, "plan").contains("Keep every `User's word:` line from `discovery`"));
    assert!(stage_words(coder, "reassess").contains("keeps every `User's word:` line and decision the old one recorded, and plans what `rules` calls for"));
}

#[test]
fn the_ignore_file_rule_beats_task_and_plan_and_only_the_user_s_word_beats_it() {
    // Without the user's word the rule wins over `task` and `plan` (run 8);
    // with it, the asking stage says once what lands, the later stages
    // leave the file out, and the checks hold the build to exactly that, so
    // a build and its check never bounce over it.
    let rules = crate::specialists::run_rules();
    for words in [
        "It is made whatever `task` or `plan` says, and is never a conflict with them",
        "Only the user's own word against it comes first",
        "tells the user once, before anything is built, what will land with the project without it",
        "The later stages leave the file out, the checks hold the work to that",
        "the report says it was left out on the user's word and what lands because of it",
    ] {
        assert!(rules.contains(words), "rules say {words:?}");
    }
    assert!(!rules.contains("never a conflict with the instructions or the plan"));
    let catalog = catalog();
    for (id, graph) in rule_graphs(&catalog) {
        let checker = match id {
            SCAFFOLDER_ID => "verify",
            _ => "review",
        };
        let check = stage_words(graph, checker);
        for words in [
            "follows `rules` as well as `plan`, in the order `rules` gives",
            "even where `plan` or `task` left it out or said otherwise",
            "only the user's own word against it, as `rules` says, leaves it out",
        ] {
            assert!(check.contains(words), "{id} {checker} says {words:?}");
        }
        assert!(!check.contains("is right even where"), "{id}");
        let report = prompt_words(terminal(graph));
        assert!(report.contains("A file left out on the user's own word is reported as that, with what lands because of it"), "{id}");
        // `task` is the Project Agent's wording: a line of it against a rule
        // is decided by the rule, with no question.
        let plan = stage_words(graph, "plan");
        assert!(
            plan.contains("`task` is the Project Agent's wording"),
            "{id}"
        );
        assert!(plan.contains("is decided by `rules` and recorded"), "{id}");
        assert!(plan.contains("with no question"), "{id}");
    }
}

#[test]
fn a_check_counts_what_the_rules_call_for_as_part_of_the_work() {
    // Live run 8: verify held the setup to "nothing beyond the
    // instructions" and to the plan, so the ignore file was a fault.
    let catalog = catalog();
    let setup = &specialist(&catalog, SCAFFOLDER_ID).graph;
    let verify = designer_stage(setup, "verify");
    let words = prompt_words(verify);
    assert!(words.contains("nothing beyond the instructions and what `rules` calls for was added"));
    let transition = verify["transition_prompt"].as_str().expect("a transition");
    let transition = transition.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(transition.contains("matches the plan and what `rules` calls for"));
    let plan = stage_words(setup, "plan");
    assert!(plan.contains("nothing beyond what the instructions name and `rules` calls for"));
    assert!(plan.contains("the ignore file, whenever `rules` calls for one"));
    assert!(!plan.contains("a .gitignore, only when the instructions ask for one"));
    let coder = &specialist(&catalog, CODER_ID).graph;
    assert!(
        stage_words(coder, "review")
            .contains("Scope: nothing beyond what the task needs and `rules` calls for")
    );
}

#[test]
fn a_one_way_door_the_build_meets_stops_the_run_in_both_graphs() {
    // `rules` promises that the stage that builds stops before a one-way
    // door, writes it to `blockers` and takes its `blocked` edge: both
    // graphs hold that edge, gated on `blockers`, and their summaries lead
    // with it, the only choice they leave the user.
    let rules = crate::specialists::run_rules();
    assert!(rules.contains("writes the decision, why it is needed and the options to `blockers`, and takes its `blocked` edge"));
    assert!(rules.contains("It leaves the user only what `blockers` holds, said first"));
    let catalog = catalog();
    for (id, graph) in rule_graphs(&catalog) {
        let builder = match id {
            SCAFFOLDER_ID => "build",
            _ => "implement",
        };
        let edge = graph["edges"]
            .as_array()
            .expect("edges")
            .iter()
            .find(|edge| edge["name"] == "blocked" && edge["from"] == builder)
            .unwrap_or_else(|| panic!("{id}: {builder} has a blocked edge"));
        assert_eq!(edge["to"], "summary", "{id}");
        assert_eq!(edge["gate"]["require_regions"], json!(["blockers"]), "{id}");
        assert_eq!(rules_region(graph)["kind"], "pinned");
        let build = designer_stage(graph, builder);
        assert!(tools_of(build).contains(&"context_write"), "{id}");
        assert!(prompt_words(build).contains("You cannot ask the user from this stage. The plan must settle any one-way door first."), "{id}");
        assert!(
            prompt_words(build)
                .contains("then take the `blocked` edge so the summary asks the user"),
            "{id}"
        );
        let report = prompt_words(terminal(graph));
        assert!(report.contains("Leave the user only a one-way door the run could not settle (`blockers`), said first"), "{id}");
    }
    let setup = &specialist(&catalog, SCAFFOLDER_ID).graph;
    assert!(prompt_words(terminal(setup)).contains("When `blockers` holds anything, lead with it"));
    let verify = stage_words(setup, "verify");
    assert!(verify.contains("The one exception is a one-way door the build could not settle, which it wrote to `blockers`"));
}

#[test]
fn every_stage_of_the_coder_and_setup_sees_the_whole_rules() {
    // What decides whether a stage's model sees a pinned region here: the
    // stage's `hide` list, a layout of its own (`layout` or `add`), which
    // replaces the graph's, and `prompt_regions` on a media stage. An
    // edge's `carry` is never applied to a pinned region. Leviath trims a
    // seed to its region's budget, so the budget's floor holds the whole
    // text, at Leviath's 4 characters to a token.
    let rules = crate::specialists::run_rules();
    let catalog = catalog();
    for (id, graph) in rule_graphs(&catalog) {
        let region = rules_region(graph);
        assert_eq!(region["seed"]["literal"], rules.as_str(), "{id}");
        assert_eq!(region["kind"], "pinned", "{id}");
        let description = region["description"].as_str().expect("a description");
        let tokens = (rules.len() + description.len()).div_ceil(4);
        let floor = region["budget"]["min"].as_u64().expect("a floor") as usize;
        assert!(tokens + 50 <= floor, "{id}: {tokens} tokens in {floor}");
        for stage in stages(graph) {
            let name = &stage["name"];
            let hidden = stage["hide"].as_array().cloned().unwrap_or_default();
            assert!(!hidden.contains(&json!("rules")), "{id} {name}");
            for key in ["layout", "add", "prompt_regions"] {
                assert!(stage.get(key).is_none(), "{id} {name} has {key}");
            }
        }
    }
}

#[test]
fn the_working_agents_report_what_they_changed_beyond_their_focus() {
    let catalog = catalog();
    let coder = &specialist(&catalog, CODER_ID).graph;
    let summary = terminal(coder);
    let prompt = summary["system_prompt"].as_str().expect("a prompt");
    assert!(prompt.contains("- beyond_focus: each file you changed outside `focus`"));
    // Caveats are about this change only, never the discussion again.
    assert!(prompt.contains("- caveats: only what the user must act on or know about THIS change"));
    assert!(
        prompt.contains("Never restate the request, the\n  task, the discussion or earlier chat")
    );
    let fields = &summary["output"]["schema"]["properties"];
    assert_eq!(
        fields["beyond_focus"]["items"]["required"],
        json!(["path", "why"])
    );
    // Review checks a change outside the focus is needed and done properly.
    let review = stages(coder)
        .iter()
        .find(|stage| stage["name"] == "review")
        .expect("a review stage");
    let review = review["system_prompt"].as_str().expect("a prompt");
    assert!(review.contains("A change outside `focus` is right when the task needs it"));
    // The Project Agent and the creators write a focus in words, and never
    // a kind for code.
    let agent = crate::instructions::project_agent();
    assert!(agent.contains("- focus: what its work centres on, in plain words about the work"));
    for creator in [
        crate::instructions::project_creator(),
        crate::instructions::existing_project_creator(),
    ] {
        for phrase in [
            "Never a kind for code (a crate, a package, a module or a source file)",
            "An agent that works on code works by its focus and consumes no kind.",
        ] {
            assert!(creator.contains(phrase), "says {phrase:?}");
        }
    }
}

#[test]
fn the_limit_scout_reads_the_provider_s_documentation_and_says_unknown() {
    let catalog = catalog();
    let scout = &catalog.limit_scout;
    assert_eq!(scout.id, LIMIT_SCOUT_ID);
    assert!(scout.read_only);
    assert_eq!(catalog.specialist(LIMIT_SCOUT_ID), None, "not dispatchable");
    let graph = &scout.graph;
    let research = &stages(graph)[0];
    assert_eq!(graph["entry"], research["name"]);
    let tools = tools_of(research);
    assert!(tools.contains(&"web_search") && tools.contains(&"web_fetch"));
    assert_eq!(graph["tool_permissions"]["web_search"], "allow");
    assert_eq!(graph["tool_permissions"]["shell"], "deny");
    let inputs: Vec<&str> = graph["inputs"]
        .as_array()
        .expect("inputs")
        .iter()
        .map(|i| i["name"].as_str().expect("a name"))
        .collect();
    assert_eq!(inputs, ["task", AUTONOMY_INPUT]);
    let words = |stage: &Value| {
        let prompt = stage["system_prompt"].as_str().expect("a prompt");
        prompt.split_whitespace().collect::<Vec<_>>().join(" ")
    };
    let research = words(research);
    for phrase in [
        "maximum length of audio or video",
        "per request",
        "provider's own documentation first",
        "\"unknown\" is the right answer",
        "never a guess",
    ] {
        assert!(research.contains(phrase), "research says {phrase:?}");
    }
    let report = words(terminal(graph));
    for field in ["model:", "seconds:", "source_url:", "confidence:", "notes:"] {
        assert!(report.contains(field), "report names {field}");
    }
    assert_eq!(
        terminal(graph)["output"]["schema"]["required"],
        json!(["model", "source_url", "confidence", "notes"])
    );
}

#[test]
fn the_scout_searches_the_web_and_prefers_what_already_exists() {
    let catalog = catalog();
    let graph = &catalog.provider_scout.graph;
    let research = &stages(graph)[0];
    assert_eq!(graph["entry"], research["name"]);
    let tools = tools_of(research);
    assert!(tools.contains(&"web_search") && tools.contains(&"web_fetch"));
    assert_eq!(graph["tool_permissions"]["web_search"], "allow");
    assert_eq!(graph["tool_permissions"]["web_fetch"], "allow");
    let inputs: Vec<&str> = graph["inputs"]
        .as_array()
        .expect("inputs")
        .iter()
        .map(|i| i["name"].as_str().expect("a name"))
        .collect();
    assert_eq!(inputs, ["task", "catalog", AUTONOMY_INPUT]);
    let report = terminal(graph)["system_prompt"].as_str().expect("a prompt");
    let report = report.split_whitespace().collect::<Vec<_>>().join(" ");
    let order = |phrase: &str| report.find(phrase).unwrap_or_else(|| panic!("{phrase}"));
    assert!(order("A provider in `catalog`") < order("An OpenAI-compatible endpoint"));
    assert!(order("An OpenAI-compatible endpoint") < order("A provider script, the last resort"));
    for phrase in [
        "minimal and readable",
        "fn initialize(config)",
        "fn inference(state, request)",
        "no env_var",
        "Never invent a model id",
        // An API that answers with raw audio is scripted, not given up on.
        "http_post_bytes(url, to_json(body), headers)",
        "A reply of raw bytes is never a reason to leave `how` out.",
    ] {
        assert!(report.contains(phrase), "says {phrase:?}");
    }
}

#[test]
fn the_bug_filer_files_word_for_word_on_polywright_s_repository_only() {
    let catalog = catalog();
    let graph = &catalog.bug_filer.graph;
    let file = &stages(graph)[0];
    assert_eq!(graph["entry"], BUG_FILER_STAGE);
    assert_eq!(file["name"], BUG_FILER_STAGE);
    // The GitHub server's tools are added when it starts, by name: the
    // graph itself grants no MCP tool, no group and no whole server.
    for stage in stages(graph) {
        assert!(stage.get("connectors").is_none());
        for tool in tools_of(stage) {
            assert!(!tool.contains("__") && !tool.starts_with('@'), "{tool}");
        }
    }
    let inputs: Vec<(&str, bool)> = graph["inputs"]
        .as_array()
        .expect("inputs")
        .iter()
        .map(|i| (i["name"].as_str().expect("a name"), i["required"] == true))
        .collect();
    assert_eq!(
        inputs,
        [
            ("task", true),
            ("issue_title", true),
            ("issue_body", true),
            ("gist_files", false),
            ("autonomy", false)
        ]
    );
    let prompt = file["system_prompt"].as_str().expect("a prompt");
    let prompt = prompt.split_whitespace().collect::<Vec<_>>().join(" ");
    for phrase in [
        "GEMISIS/poly-wright",
        "secret gist (public: false)",
        "Its title is `issue_title`, exactly",
        "`issue_body`, exactly as written",
        "never change, shorten, fix or add to them",
        "never file twice",
        "Never touch another repository",
        "never ask them anything",
    ] {
        assert!(prompt.contains(phrase), "says {phrase:?}");
    }
    let report = terminal(graph)["system_prompt"].as_str().expect("a prompt");
    assert!(report.contains("Never invent an address"));
    assert_eq!(graph["tool_permissions"]["context_export"], "deny");
}

// ── The panel designer: the planner and the builder ──────────────────────────

/// The stage `name` of `graph`.
fn designer_stage<'a>(graph: &'a Value, name: &str) -> &'a Value {
    stages(graph)
        .iter()
        .find(|stage| stage["name"] == name)
        .unwrap_or_else(|| panic!("no stage {name}"))
}

/// The keys an object has.
fn keys(value: &Value) -> BTreeSet<&str> {
    value
        .as_object()
        .expect("an object")
        .keys()
        .map(String::as_str)
        .collect()
}

/// The names of `graph`'s stages, in order.
fn stage_order(graph: &Value) -> Vec<&str> {
    stages(graph)
        .iter()
        .filter_map(|stage| stage["name"].as_str())
        .collect()
}

/// A stage's prompt, its line breaks read as spaces.
fn prompt_words(stage: &Value) -> String {
    let prompt = stage["system_prompt"].as_str().expect("a prompt");
    prompt.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Every graph PolyWright sends: the specialists, the agent creator, the
/// provider scout and the bug filer.
fn every_graph(catalog: &AgentCatalog) -> Vec<&SpecialistDefinition> {
    let mut all: Vec<&SpecialistDefinition> = catalog.specialists.iter().collect();
    all.extend([
        &catalog.agent_creator,
        &catalog.provider_scout,
        &catalog.limit_scout,
        &catalog.bug_filer,
        &catalog.project_explorer,
        &catalog.job_deriver,
        &catalog.model_designer,
        &catalog.panel_builder,
    ]);
    all
}

#[test]
fn every_stage_of_every_graph_uses_its_authored_model_order() {
    // Verify each stage's explicit preference order and prohibit an implicit
    // user default. Wonder stages name Spark as the deliberate fallback.
    let catalog = catalog();
    let mut all = every_graph(&catalog);
    all.push(&catalog.conflict_resolver);
    // The media editor's models are the file's, set per task.
    all.retain(|s| s.id != MEDIA_EDITOR_ID);
    for s in all {
        for stage in stages(&s.graph) {
            assert!(
                stage.get("clarity").is_none(),
                "{} {} retains obsolete clarity routing",
                s.id,
                stage["name"]
            );
            assert_stage_model(s, stage);
        }
        assert_eq!(
            s.roles.len(),
            stages(&s.graph).len(),
            "{}: every stage has a role",
            s.id
        );
    }
}

/// The stages of each graph that may ask the user, by graph id.
fn askers(id: &str) -> &'static [&'static str] {
    match id {
        CODER_ID => &["discover", "plan"],
        SCAFFOLDER_ID => &["plan"],
        PANEL_DESIGNER_ID => &["plan"],
        INVESTIGATOR_ID => &["investigate"],
        crate::ITEM_WRITER_ID => &["write"],
        AGENT_CREATOR_ID => &["study"],
        _ => &[],
    }
}

#[test]
fn the_deciding_stages_ask_the_user_and_the_rest_follow_their_brief() {
    let catalog = catalog();
    let mut all = every_graph(&catalog);
    all.push(&catalog.conflict_resolver);
    let asks = ["ask_user_choice", "ask_user_text", "ask_user_confirm"];
    for s in all {
        let mut asking: Vec<&str> = Vec::new();
        for stage in stages(&s.graph) {
            let name = stage["name"].as_str().expect("a stage has a name");
            let tools = tools_of(stage);
            let offered: Vec<&str> = asks.iter().copied().filter(|t| tools.contains(t)).collect();
            if offered.is_empty() {
                assert!(
                    !tools.iter().any(|tool| tool.starts_with("ask_user")),
                    "{} {name}",
                    s.id
                );
                continue;
            }
            asking.push(name);
            assert_eq!(offered, asks, "{} {name}: all three ask tools", s.id);
            // Leviath warns about an autonomous stage that waits on a person
            // unless it says it means to.
            assert_eq!(stage["allow_blocking_tools"], true, "{} {name}", s.id);
            // A fan-out worker and an output stage never ask.
            assert_ne!(stage["allow_as_worker"], true, "{} {name}", s.id);
            assert_ne!(stage["mode"], "output", "{} {name}", s.id);
            let words = prompt_words(stage);
            assert!(words.contains("ask_user_choice"), "{} {name}", s.id);
            assert!(
                words.contains("If no answer comes, or you have no ask tool"),
                "{} {name}: what happens unanswered",
                s.id
            );
        }
        assert_eq!(asking, askers(&s.id), "{}: the stages that ask", s.id);
    }
}

#[test]
fn the_ask_policy_weighs_doors_autonomy_and_evidence() {
    let catalog = catalog();
    let policy = [
        "`autonomy` says how much they want to be consulted",
        "Ask only when the answer is not in the inputs, the project's files or `task`",
        "never ask about what the files answer",
        "Ask when the choice is a one-way door",
        "or when `autonomy` says to ask about that kind of choice",
        "Otherwise decide, write the assumption into",
        "keep it revertible",
        "one focused question at a time",
        "Recommend an option only when the project or the user's words point to it",
        "otherwise recommend none",
    ];
    let stage = |id: &str, name: &str| {
        let graph = match id {
            AGENT_CREATOR_ID => &catalog.agent_creator.graph,
            _ => &specialist(&catalog, id).graph,
        };
        prompt_words(designer_stage(graph, name))
    };
    for (id, name) in [
        (CODER_ID, "discover"),
        (CODER_ID, "plan"),
        (SCAFFOLDER_ID, "plan"),
        (PANEL_DESIGNER_ID, "plan"),
        (AGENT_CREATOR_ID, "study"),
    ] {
        let words = stage(id, name);
        for phrase in policy {
            assert!(words.contains(phrase), "{id} {name}: says {phrase:?}");
        }
    }
    // The panel designer asks about what changes the panel.
    let plan = stage(PANEL_DESIGNER_ID, "plan");
    for phrase in [
        "what each panel shows, where its data comes from, and what its controls do",
        "accounts, credentials, money or publishing",
    ] {
        assert!(plan.contains(phrase), "the planner says {phrase:?}");
    }
    // With no kinds or items it plans no item tables or sample rows, but
    // checks, and no task board: PolyWright shows tasks already.
    for phrase in [
        "When the project keeps no kinds and no items, never plan an item table",
        "a project that is not code (writing, notes, a channel) gets neither",
        "Software gets check-runner",
        "and no task-board (PolyWright shows the coder's tasks already)",
    ] {
        assert!(plan.contains(phrase), "the planner says {phrase:?}");
    }
    assert!(!plan.contains("Software gets task-board"), "{plan}");
    // The coder asks about a one-way door before it gives up on it.
    let coder = stage(CODER_ID, "plan");
    assert!(
        coder.find("Ask the user with ask_user_choice") < coder.find("take the `blocked` edge")
    );
    // The investigator asks only about scope.
    let investigate = stage(INVESTIGATOR_ID, "investigate");
    assert!(investigate.contains("Ask the user only about the question's scope"));
    // The conflict resolver never asks in chat: the task's version replaces
    // the user's file, so it is only recommended, on the task's card.
    let resolver = &catalog.conflict_resolver.graph;
    for name in ["resolve", "resolve_file", "review"] {
        let words = prompt_words(designer_stage(resolver, name));
        assert!(!words.contains("ask_user"), "{name}");
        assert!(words.contains("recommendation"), "{name}");
    }
    // No graph says nobody will answer any more.
    let mut all = every_graph(&catalog);
    all.push(&catalog.conflict_resolver);
    for s in all {
        let words = serde_json::to_string(&s.graph).expect("a graph serializes");
        assert!(!words.contains("Nobody will answer"), "{}", s.id);
        assert!(!words.contains("never wait for an answer"), "{}", s.id);
    }
}

/// The region `name` of `graph`.
fn region<'a>(graph: &'a Value, name: &str) -> &'a Value {
    graph["layout"]["regions"]
        .as_array()
        .expect("regions")
        .iter()
        .find(|region| region["name"] == name)
        .unwrap_or_else(|| panic!("no region {name}"))
}

#[test]
fn every_output_stage_submits_once_and_then_ends_without_a_tool_call() {
    // A model that never sends a turn without a tool call keeps an output
    // stage going until its iterations run out, submitting again each time
    // (Leviath #990): every answering stage says to stop.
    let catalog = catalog();
    for s in every_graph(&catalog) {
        let answering: Vec<&Value> = stages(&s.graph)
            .iter()
            .filter(|stage| stage["mode"] == "output" || stage["name"] == PANEL_WRITER_STAGE)
            .collect();
        assert!(!answering.is_empty(), "{}: answers", s.id);
        for stage in answering {
            let words = prompt_words(stage);
            for phrase in [
                "end your turn with a short reply and no tool call",
                "Never submit",
            ] {
                assert!(
                    words.contains(phrase),
                    "{} {}: says {phrase:?}",
                    s.id,
                    stage["name"]
                );
            }
        }
    }
}

#[test]
fn no_stage_sets_a_provider_s_own_parameters() {
    // Every stage lists models from several vendors, and Leviath starts it on
    // the user's own provider: parameters one provider understands, such as
    // a reasoning effort, would fail on the others (Leviath #991).
    let catalog = catalog();
    for s in every_graph(&catalog) {
        for stage in stages(&s.graph) {
            assert!(
                stage["model"].get("params").is_none(),
                "{} {}: sets model params",
                s.id,
                stage["name"]
            );
        }
        assert!(
            s.graph.get("model").is_none(),
            "{}: a graph-wide model",
            s.id
        );
    }
}

/// Every built-in graph that has stages: the specialists and the helpers.
fn every_task_graph(catalog: &AgentCatalog) -> Vec<(&str, &Value)> {
    let mut graphs: Vec<(&str, &Value)> = catalog
        .specialists
        .iter()
        .map(|s| (s.id.as_str(), &s.graph))
        .collect();
    for helper in [
        &catalog.agent_creator,
        &catalog.provider_scout,
        &catalog.limit_scout,
        &catalog.bug_filer,
        &catalog.project_explorer,
        &catalog.conflict_resolver,
        &catalog.job_deriver,
        &catalog.model_designer,
        &catalog.panel_builder,
    ] {
        graphs.push((helper.id.as_str(), &helper.graph));
    }
    graphs
}

#[test]
fn tool_results_land_in_named_regions_the_stage_can_read_back() {
    let catalog = catalog();
    for (id, graph) in every_task_graph(&catalog) {
        let regions: BTreeSet<&str> = graph["layout"]["regions"]
            .as_array()
            .expect("regions")
            .iter()
            .filter_map(|region| region["name"].as_str())
            .collect();
        for stage in stages(graph) {
            let name = stage["name"].as_str().expect("a stage name");
            let tools = tools_of(stage);
            let routed: Vec<(&str, &str)> = stage["tool_routing"]["tool_regions"]
                .as_object()
                .into_iter()
                .flatten()
                .map(|(tool, region)| (tool.as_str(), region.as_str().expect("a region")))
                .collect();
            for (tool, region) in &routed {
                assert!(
                    tools.contains(tool),
                    "{id}/{name}: routes {tool}, which it lacks"
                );
                assert!(regions.contains(region), "{id}/{name}: {tool} to {region}");
                let hidden = stage["hide"].as_array().into_iter().flatten();
                assert!(
                    !hidden.into_iter().any(|hidden| hidden == region),
                    "{id}/{name}: {tool} to hidden {region}"
                );
            }
            // A read, a listing or a command never answers into the
            // conversation, which only a stage's own turns fill.
            for tool in ["read_file", "read_files", "list_dir", "shell"] {
                if tools.contains(&tool) {
                    assert!(
                        routed.iter().any(|(routed, _)| *routed == tool),
                        "{id}/{name}: {tool} is not routed"
                    );
                }
            }
            if !routed.is_empty() {
                assert!(
                    tools.contains(&"context_read"),
                    "{id}/{name}: routes results but cannot read a region"
                );
            }
        }
    }
}

#[test]
fn the_scaffolder_reads_into_a_region_and_the_coder_s_recovery_routes_its_shell() {
    let catalog = catalog();
    let scaffolder = &specialist(&catalog, SCAFFOLDER_ID).graph;
    let plan = designer_stage(scaffolder, "plan");
    for tool in ["read_file", "read_files", "list_dir", "which_command"] {
        assert_eq!(
            plan["tool_routing"]["tool_regions"][tool], "reading",
            "{tool}"
        );
    }
    let coder = &specialist(&catalog, CODER_ID).graph;
    let recovery = designer_stage(coder, "error_recovery");
    assert_eq!(
        recovery["tool_routing"]["tool_regions"]["shell"],
        "test_results"
    );
}

#[test]
fn the_creators_use_the_users_autonomy_choose_structured_formats_and_offer_a_live_view() {
    let catalog = catalog();
    for creator in [&catalog.project_creator, &catalog.existing_project_creator] {
        let text = &creator.instructions;
        assert!(
            text.contains("the `preferences` region says their level"),
            "reads the level from preferences"
        );
        assert!(
            !text.contains("Always ask this"),
            "never asks how much to be consulted"
        );
        assert!(text.contains("autonomy: the level the `preferences` region shows"));
        assert!(text.contains("whatever is laid out in space"));
        assert!(text.contains("is application/json, edited as lanes"));
        assert!(text.contains("PolyWright sends such a proposal back once"));
    }
    let new = &catalog.project_creator.instructions;
    assert!(
        new.contains("- live_view: only when the project is an app that draws its own picture")
    );
    let schema = catalog
        .project_creator
        .tools
        .iter()
        .find(|tool| tool.name == PROPOSE_PROJECT)
        .expect("propose_project");
    let live = &schema.parameters["properties"]["live_view"];
    assert_eq!(live["type"], "string");
    assert!(
        live["description"]
            .as_str()
            .is_some_and(|text| text.contains("a coder adds the app's small client"))
    );
}

#[test]
fn the_creators_keep_the_interview_short() {
    let catalog = catalog();
    for phrase in [
        "aim for three to six questions, never more than six",
        "check whether the earlier answers already settle it",
        "Ask one concern per question, never two in one",
        "low-impact topics (the testing approach, concerns and priorities) are never asked",
        "set long_answer for an open-ended question",
    ] {
        assert!(
            catalog.project_creator.instructions.contains(phrase),
            "the new-project interview says {phrase:?}"
        );
    }
    assert!(
        catalog
            .existing_project_creator
            .instructions
            .contains("never what an earlier answer settles"),
    );
}

#[test]
fn the_model_tools_go_on_the_creator_s_study_plan_and_review_stages() {
    use crate::model_tools::{
        CHECK_DESIGN, DESIGN_REFUSAL, DESIGN_STAGE, DESIGN_STAGES, FIND_MODELS, FIX_STAGE,
        MODEL_SERVER, MODEL_STAGES, MODEL_TOOLS, PART_ARG, REFUSAL_REGIONS, REGISTER_MIME_TYPE,
        STAGE_ARG, SUBMISSION, model_tool_name, tool_specs, with_model_tools,
    };
    let mut graph = catalog().agent_creator.graph;
    let args = vec![
        "models-mcp".to_string(),
        "--desk".to_string(),
        "/d".to_string(),
    ];
    with_model_tools(&mut graph, std::path::Path::new("/bin/polywright"), &args);
    let names = [
        model_tool_name(FIND_MODELS),
        model_tool_name(REGISTER_MIME_TYPE),
    ];
    assert_eq!(
        names,
        ["polywright__find_models", "polywright__register_mime_type"]
    );
    for stage in graph["stages"].as_array().unwrap() {
        let tools: Vec<&str> = stage["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|tool| tool.as_str().unwrap())
            .collect();
        let given = MODEL_STAGES.iter().any(|name| stage["name"] == *name);
        for name in &names {
            assert_eq!(tools.contains(&name.as_str()), given, "{}", stage["name"]);
        }
    }
    for name in &names {
        assert_eq!(graph["tool_permissions"][name], "allow");
    }
    // Every design the creator submits is checked by PolyWright first,
    // at the design stage and at its fix stage, each named to the check.
    let validator = model_tool_name(CHECK_DESIGN);
    assert_eq!(graph["tool_permissions"][&validator], "allow");
    let stages = graph["stages"].as_array().unwrap();
    assert_eq!(DESIGN_STAGES, [DESIGN_STAGE, FIX_STAGE]);
    for name in DESIGN_STAGES {
        let design = stages.iter().find(|stage| stage["name"] == name).unwrap();
        assert_eq!(
            design["output"]["validator_tool"],
            json!({"tool": "polywright__check_design", "content_arg": SUBMISSION, "args": {STAGE_ARG: name}}),
            "{name}"
        );
        assert_eq!(design["tools"], json!(["submit_output", validator]));
        // Leviath holds it to the draft's schema first: a definition
        // followed by a stray brace or a fence is refused back to the
        // creator before the check sees it.
        assert_eq!(design["output"]["format"], "json");
        assert_eq!(design["output"]["schema"], crate::tools::specialist_draft());
    }
    for stage in stages
        .iter()
        .filter(|stage| !DESIGN_STAGES.iter().any(|name| stage["name"] == *name))
    {
        assert_eq!(stage["output"].get("validator_tool"), None);
    }
    // The last refusal is read into its regions as each stage starts, by a
    // tool no stage offers its model.
    let refusal = model_tool_name(DESIGN_REFUSAL);
    assert_eq!(graph["tool_permissions"][&refusal], "allow");
    let regions = graph["layout"]["regions"].as_array().unwrap();
    for name in REFUSAL_REGIONS {
        let region = regions
            .iter()
            .find(|region| region["name"] == name)
            .unwrap();
        assert_eq!(
            region["seed"],
            json!({"tools": {
                "calls": [{"tool": "polywright__design_refusal", "args": {PART_ARG: name}}],
                "refresh": "each_stage"
            }}),
            "{name}"
        );
    }
    let seeded = regions.iter().filter(|region| region.get("seed").is_some());
    assert_eq!(
        seeded.count(),
        6,
        "architecture, tree, examples, roles and the two"
    );
    for stage in stages {
        assert!(
            !stage["tools"].to_string().contains(DESIGN_REFUSAL),
            "{}",
            stage["name"]
        );
    }
    assert_eq!(
        graph["mcp_servers"],
        json!([{"name": MODEL_SERVER, "command": "/bin/polywright", "args": args}])
    );
    // A server of another name stays beside it; one of its name, started
    // as another program, is replaced.
    graph["mcp_servers"]
        .as_array_mut()
        .unwrap()
        .push(json!({"name": "github", "command": "gh"}));
    with_model_tools(&mut graph, std::path::Path::new("/bin/other"), &[]);
    assert_eq!(
        graph["mcp_servers"],
        json!([
            {"name": "github", "command": "gh"},
            {"name": MODEL_SERVER, "command": "/bin/other", "args": []},
        ])
    );
    // A stage that plans no models is left alone, and one with no tools
    // is given none; a graph with no regions to seed seeds none.
    let mut other = json!({"stages": [{"name": "summary", "tools": []}, {"name": "plan"}]});
    with_model_tools(&mut other, std::path::Path::new("/bin/polywright"), &[]);
    assert_eq!(other["stages"][0]["tools"], json!([]));
    assert_eq!(other["stages"][1].get("tools"), None);
    assert_eq!(other.get("layout"), None);
    let specs: Vec<Value> = tool_specs();
    // The server serves exactly the one list of its tools, in its order.
    let served: Vec<&str> = specs.iter().filter_map(|s| s["name"].as_str()).collect();
    assert_eq!(served, MODEL_TOOLS);
    assert_eq!(specs[0]["name"], FIND_MODELS);
    assert_eq!(specs[1]["name"], REGISTER_MIME_TYPE);
    assert_eq!(specs[2]["name"], CHECK_DESIGN);
    assert_eq!(specs[2]["inputSchema"]["required"], json!([SUBMISSION]));
    assert_eq!(specs[3]["name"], DESIGN_REFUSAL);
    assert_eq!(specs[3]["inputSchema"]["required"], json!([PART_ARG]));
    assert_eq!(
        specs[3]["inputSchema"]["properties"][PART_ARG]["enum"],
        json!(REFUSAL_REGIONS)
    );
    assert_eq!(
        specs[1]["inputSchema"]["required"],
        json!(["mime", "family", "is_text", "extensions", "why"])
    );
}

#[test]
fn the_creator_s_prompts_pick_models_with_find_models_and_keep_one_purpose_a_stage() {
    let graph = catalog().agent_creator.graph;
    let prompt = |name: &str| {
        let stage = graph["stages"]
            .as_array()
            .unwrap()
            .iter()
            .find(|stage| stage["name"] == name)
            .unwrap();
        let text = stage["system_prompt"].as_str().unwrap();
        text.split_whitespace().collect::<Vec<_>>().join(" ")
    };
    for name in ["study", "plan", "review"] {
        assert!(prompt(name).contains("polywright__find_models"), "{name}");
    }
    let study = prompt("study");
    assert!(study.contains("Text formats (toml, yaml, json, xml, csv, source code"));
    assert!(study.contains("register it with polywright__register_mime_type"));
    assert!(study.contains(
        "ask it with ask_user_confirm word for word, then call again with the same values"
    ));
    let plan = prompt("plan");
    assert!(plan.contains("never plan a model it marks unfit"));
    assert!(plan.contains("sound effects and music are separate stages"));
    assert!(plan.contains("plan the best maker find_models lists and say so"));
    assert!(prompt("review").contains("split sound effects and music into separate stages"));
    let design = prompt("design");
    for phrase in [
        "never list them as needs",
        "Never declare a model find_models marked unfit",
        "declare the best maker find_models listed and say so in model_reason",
        "Exactly one purpose per stage that makes media",
    ] {
        assert!(design.contains(phrase), "{phrase}");
    }
}

/// The tools `stage` of the agent creator offers.
fn creator_tools(graph: &Value, stage: &str) -> Vec<String> {
    let stages = graph["stages"].as_array().expect("stages");
    let stage = stages
        .iter()
        .find(|s| s["name"] == stage)
        .expect("the stage");
    let tools = stage["tools"].as_array().expect("tools");
    tools
        .iter()
        .map(|tool| tool.as_str().unwrap().to_owned())
        .collect()
}

/// A run's design shared no cache with any other run's, and its plan and
/// review little: Leviath writes a note into a request's instructions,
/// ahead of the stable head, naming each tool the history called that the
/// stage lacks, and each run's study called its own set. So no stage after
/// the study lacks a tool the study offers (asking the user aside, which
/// only the study may), and the design starts with no history at all.
#[test]
fn no_agent_creator_stage_lacks_a_tool_its_history_called() {
    let graph = catalog().agent_creator.graph;
    let study = creator_tools(&graph, "study");
    for stage in ["plan", "review"] {
        let offered = creator_tools(&graph, stage);
        for tool in study.iter().filter(|tool| !tool.starts_with("ask_user")) {
            assert!(offered.contains(tool), "{stage} lacks {tool}");
        }
    }
    let stages = graph["stages"].as_array().expect("stages");
    let design = stages.iter().find(|s| s["name"] == "design").unwrap();
    assert_eq!(design["reset"], json!(["conversation"]));
    assert_eq!(creator_tools(&graph, "design"), ["submit_output"]);
    // The fix stage keeps the design stage's conversation, which holds
    // only its submissions.
    let fix = stages.iter().find(|s| s["name"] == "fix_design").unwrap();
    assert_eq!(fix.get("reset"), None);
    assert_eq!(creator_tools(&graph, "fix_design"), ["submit_output"]);
}

/// A live setup run (magic-demo, 2026-11-10): agent creator runs submitted
/// one refused design again and again until the run was stopped or ended
/// cancelled. The design stage now gets two submissions, and the run goes
/// on to a fix stage that repairs exactly what PolyWright listed.
#[test]
fn a_refused_design_goes_on_to_a_fix_stage_that_repairs_only_what_was_listed() {
    use crate::model_tools::{DESIGN_REFUSALS, DESIGN_STAGE, FIX_STAGE, REFUSAL_REGIONS};
    let graph = catalog().agent_creator.graph;
    let stage = |name: &str| {
        stages(&graph)
            .iter()
            .find(|stage| stage["name"] == name)
            .expect("the stage")
            .clone()
    };
    let design = stage(DESIGN_STAGE);
    // One reply, and the one more, only to submit, Leviath gives an
    // output stage that owes its answer at its cap.
    assert_eq!(design["max_iterations"], json!(DESIGN_REFUSALS - 1));
    let fix = stage(FIX_STAGE);
    assert_eq!(fix["mode"], "output");
    assert_eq!(fix["max_iterations"], 4);
    assert_eq!(fix["require_output"], true);
    assert_eq!(fix["output"]["format"], "json");
    assert_eq!(fix["output"]["schema"], crate::tools::specialist_draft());
    // Out of replies or failed, the design goes to the fix stage; it has
    // no normal edge, so an accepted design ends the run, and it never
    // dead-ends.
    let edges = graph["edges"].as_array().expect("edges");
    let leaving = |from: &str| -> Vec<(String, String)> {
        edges
            .iter()
            .filter(|edge| edge["from"] == from)
            .map(|edge| {
                let when = edge["when"].as_str().unwrap_or("always");
                (when.to_string(), edge["to"].as_str().unwrap().to_string())
            })
            .collect()
    };
    let to_fix = |when: &str| (when.to_string(), FIX_STAGE.to_string());
    assert_eq!(
        leaving(DESIGN_STAGE),
        [to_fix("max_iterations"), to_fix("error")]
    );
    assert!(leaving(FIX_STAGE).is_empty());
    let regions = graph["layout"]["regions"].as_array().expect("regions");
    for name in REFUSAL_REGIONS {
        let region = regions.iter().find(|region| region["name"] == name);
        assert!(region.is_some(), "{name}");
    }
    let words = |stage: &Value| {
        let prompt = stage["system_prompt"].as_str().unwrap();
        prompt.split_whitespace().collect::<Vec<_>>().join(" ")
    };
    for phrase in [
        "`refused_design` holds the design stage's last refused submission",
        "`design_problems` every problem PolyWright found in it",
        // Leviath heads a tool seed's block with the tool's name.
        "heading line (`--- polywright__design_refusal ---`) that is not part of it",
        "the submission is the JSON object below that line",
        // The regions never change for the stage's own refusals: a second
        // try starts from its own latest submission, keeping its fixes.
        "start from your latest submission instead",
        "keeping every fix you made before",
        // The design stage failed, or Leviath's schema check refused it:
        // nothing was kept.
        "When `refused_design` is empty, start from the latest submission in this conversation",
        "When nothing was submitted at all, design the definition from `workflow_plan`",
        "Fix exactly the problems listed, and nothing else",
        "Keep every other field, stage, edge, region, prompt, model and word identical to the \
         submission you start from",
        "Do not redesign",
        "submit the whole corrected definition",
        "fix those in your latest submission",
    ] {
        assert!(words(&fix).contains(phrase), "{phrase:?}");
    }
    // The design stage's refused reply gets exactly one more, which Leviath
    // offers only submit_output.
    assert!(
        words(&design).contains(
            "you get exactly one more reply: it must be the whole corrected definition, every \
             problem fixed, submitted with submit_output, and nothing else"
        ),
        "{}",
        words(&design)
    );
}

/// A refused design larger than its region is dropped by Leviath, so the
/// region fits the largest definition PolyWright ships, as JSON, with room
/// for a design's own fields; at least what `examples` gets.
#[test]
fn the_refused_design_region_fits_the_largest_shipped_definition() {
    let catalog = catalog();
    let regions = catalog.agent_creator.graph["layout"]["regions"].clone();
    let named = |name: &str| region(&catalog.agent_creator.graph, name).clone();
    let refused = named("refused_design");
    let largest = every_graph(&catalog)
        .into_iter()
        .map(|definition| {
            serde_json::to_string_pretty(&definition.graph)
                .unwrap()
                .len()
        })
        .max()
        .unwrap();
    // Leviath counts a token per four bytes.
    let tokens = largest.div_ceil(4);
    let cap = refused["budget"]["max"].as_u64().unwrap() as usize;
    assert!(tokens + tokens / 2 < cap, "{tokens} tokens, cap {cap}");
    let percent = |value: &Value| -> u32 {
        value
            .as_str()
            .unwrap()
            .trim_end_matches('%')
            .parse()
            .unwrap()
    };
    let examples = named("examples");
    assert!(percent(&refused["budget"]["percent"]) >= percent(&examples["budget"]));
    assert_eq!(named("design_problems")["budget"], "3%");
    // The whole layout still fits its window.
    let total: u32 = regions
        .as_array()
        .unwrap()
        .iter()
        .map(|region| match &region["budget"] {
            Value::String(_) => percent(&region["budget"]),
            budget => percent(&budget["percent"]),
        })
        .sum();
    assert!(total <= 100, "{total}%");
}

/// Leviath sends a graph's stable regions first, as the head a provider
/// caches and keys its cache by. The agent creator's design stage runs on
/// another model than the stages before it, so it reads from cache only
/// what another run sent that model, and a setup's runs shared none of it:
/// each began with its own task.
#[test]
fn every_agent_creator_run_of_a_project_shares_its_stable_head() {
    let catalog = catalog();
    let regions = catalog.agent_creator.graph["layout"]["regions"]
        .as_array()
        .expect("regions");
    let stable: Vec<&str> = regions
        .iter()
        .filter(|region| region["volatility"] == "stable")
        .map(|region| region["name"].as_str().expect("a name"))
        .collect();
    assert_eq!(
        stable,
        [
            "project",
            "request",
            "kinds",
            "project_map",
            "setup",
            "models",
            "resolved_models",
            "autonomy",
            "architecture",
            "tree",
            "examples",
            "roles",
        ]
    );
    // What one run is for follows the head, ahead of what the run writes.
    let after: Vec<&str> = regions
        .iter()
        .skip(stable.len())
        .take(4)
        .map(|region| region["name"].as_str().expect("a name"))
        .collect();
    assert_eq!(after, ["task", "constraints", "acceptance", "findings"]);
    for region in &regions[stable.len()..stable.len() + 3] {
        assert_eq!(region["volatility"], "grows", "{region}");
    }
}

#[test]
fn a_panel_that_cannot_be_built_is_said_never_forced_through() {
    // The plan stage ends with what is missing, and nothing takes the
    // panel's place; its report promises nothing about the kinds.
    let catalog = catalog();
    let graph = specialist(&catalog, PANEL_DESIGNER_ID).graph.to_string();
    let graph = graph.replace("\\n", " ");
    for told in [
        "The task then ends saying which kinds are missing and why, and nothing is added",
        "Never plan a lesser panel in its place to have something to show.",
        "never say anything will be done about the kinds",
    ] {
        assert!(graph.contains(told), "{told}");
    }
    assert!(
        !graph.contains("carries the request on"),
        "the hand-off is gone"
    );
    // And the Project Agent, told of it, makes up for nothing.
    let said = &catalog.project_agent.instructions;
    assert!(said.contains(
        "could not build it: say exactly that and why, and never make up for it with \
         edit_panel, another dispatch or a lesser panel"
    ));
}

#[test]
fn the_panel_designer_plans_then_fans_out_to_one_writer_per_panel() {
    let catalog = catalog();
    let graph = &specialist(&catalog, PANEL_DESIGNER_ID).graph;
    assert_eq!(graph["entry"], "plan");
    assert_eq!(
        stage_order(graph),
        ["plan", "write", "write_panel", "summary"]
    );
    let write = designer_stage(graph, "write");
    let fan_out = &write["mode"]["fan_out"];
    assert_eq!(fan_out["workers_available"][0]["stage"], PANEL_WRITER_STAGE);
    assert_eq!(fan_out["merge_stage"], "summary");
    assert_eq!(fan_out["max_items"], 6);
    let writer = designer_stage(graph, PANEL_WRITER_STAGE);
    assert_eq!(writer["allow_as_worker"], true);
    // A writer starts from a preset, writes and checks through the context
    // tools, fixes a few rounds at most, applies its notes, and is looked
    // at once, and again after each repair, up to three looks.
    let words = prompt_words(writer);
    for phrase in [
        "Start from the preset the brief names",
        "items__write_panel_spec",
        "the exact edit that fixes it",
        "`rounds_left` says how many rounds of fixes you have left",
        "items__look_panel",
        "`required` findings come before submitting: each names the `component`",
        "then call items__look_panel once more",
        "counts as repaired only when it finds them gone",
        "up to three looks in all",
        "Polish never holds it back",
        "apply each that fits the brief, with the edit its `suggestions` hold",
    ] {
        assert!(words.contains(phrase), "{phrase:?} in {words}");
    }
    // Its answer is the panel's id and title, never its spec, with what
    // its brief asked for that the panel leaves out.
    let schema = &writer["output"]["schema"];
    assert_eq!(
        properties(schema),
        BTreeSet::from([
            "id".to_string(),
            "title".to_string(),
            "written".to_string(),
            "why".to_string(),
            "left_out".to_string()
        ])
    );
    let words = writer["system_prompt"].as_str().unwrap();
    assert!(
        words.contains("never drop it\n   silently: add \"left_out\""),
        "{words}"
    );
    // Each thing left out is an object naming it, never a sentence.
    let entry = json!({"what": "owner", "why": "no owner field"});
    check(
        schema,
        &json!({"id": "enemies", "title": "Enemies", "left_out": [entry]}),
        "written",
    )
    .unwrap();
    assert!(
        check(
            schema,
            &json!({"id": "enemies", "title": "Enemies", "left_out": [{"what": "owner"}]}),
            "written",
        )
        .is_err()
    );
    check(
        schema,
        &json!({"id": "enemies", "title": "Enemies"}),
        "written",
    )
    .unwrap();
    assert_eq!(schema["properties"]["id"]["pattern"], "^[a-z0-9-]{1,64}$");
    // It writes no file of its own, and only the plan stage asks the user.
    assert_eq!(graph["tool_permissions"]["write_file"], "deny");
    // Its look only draws and judges a preview, so it never asks.
    assert_eq!(graph["tool_permissions"]["items__look_panel"], "allow");
    assert!(tools_of(designer_stage(graph, "plan")).contains(&"ask_user_choice"));
    assert!(
        !tools_of(writer)
            .iter()
            .any(|tool| tool.starts_with("ask_user"))
    );
    // The summary lists only what this task asked for as left out: never a
    // panel the project already has, nor what an earlier message asked for.
    let summary = prompt_words(designer_stage(graph, "summary"));
    for phrase in [
        "A panel that already exists in the project",
        "is never left out",
        "only the earlier messages in `request` asked for",
    ] {
        assert!(summary.contains(phrase), "{phrase:?} in {summary}");
    }
    // Nor anything of a panel whose writer listed what it leaves out:
    // PolyWright prints that list, and the summary's reworded copy said
    // every thing twice (issue #212). One rule, in the prompt, the
    // instructions and the schema.
    for phrase in [
        "For a panel whose report carries a `left_out`, say nothing in left_out",
        "PolyWright prints that writer's list itself",
        "something `task` asked for that no planned panel covers, with no panel",
        "including a job the plan left out of a panel that was written",
        "a planned panel whose writer reported nothing left out for it, with that panel's id",
    ] {
        assert!(summary.contains(phrase), "{phrase:?} in {summary}");
    }
    assert!(
        !summary.contains("goes in left_out, as it said"),
        "{summary}"
    );
    let summary = designer_stage(graph, "summary");
    let instructions = summary["output"]["instructions"].as_str().unwrap();
    for phrase in [
        "nothing of a panel whose report carries a left_out",
        "a job the plan left out of a written panel included",
        "a planned panel whose writer reported nothing left out, with that panel's id",
    ] {
        assert!(
            instructions.contains(phrase),
            "{phrase:?} in {instructions}"
        );
    }
    let entries = &summary["output"]["schema"]["properties"]["left_out"];
    let said = entries["description"].as_str().unwrap();
    assert!(
        said.contains("Nothing of a panel whose report carries a left_out"),
        "{said}"
    );
    let panel = entries["items"]["properties"]["panel"]["description"]
        .as_str()
        .unwrap();
    assert!(
        panel.contains("whose writer reported nothing left out")
            && panel.contains("none when no planned panel covers the thing"),
        "{panel}"
    );
    let entries = &writer["output"]["schema"]["properties"]["left_out"]["description"];
    assert_eq!(
        entries,
        "Each thing the request asked for that is not included, once."
    );
}

#[test]
fn the_panel_guide_shows_the_exact_layout_and_selection_syntax() {
    let guide = guide::panel_guide();
    for syntax in [
        "{split: {direction: horizontal, ratio: 0.6, a: <layout>, b: <layout>}}",
        "`horizontal` (a left, b right) or `vertical` (a above, b below)",
        "There is no `first`, `second` or `children`, and no `row` or `column`",
        "{tabs: [{title: Frames, content: frames}",
        "{grid: {rows: 2, cols: 2, cells: [a, b, c, d]}}",
        "exactly one key: `split`, `tabs`, `grid` or `single`",
        "A slot holds one component.",
        "`side: [tiles, card]`",
        "{pack: ctl.select, into: asset}",
        "item: $asset}",
        "A `$name` with no `selections` entry is an error.",
        "never an item key",
        "`suggestions`: the exact edit that fixes it",
        "Quote every string that holds `: `",
        "its `columns` start with the kind's title",
        // Live run 8's `Apply frog tuning` started a paid run for values
        // the game read from the frog's values file.
        "Never add an agent button that applies, syncs or pushes such values",
        // Live run 9's Level Editor gave its level list 45% of the width
        // and its 48-column map a third, a strip of 6 px cells.
        "a list to pick from is narrow (`ratio` 0.25-0.3)",
        "a map wider than tall spans the width",
    ] {
        assert!(guide.contains(syntax), "{syntax}");
    }
    // Each template with its slots, which are required, and how a list
    // in one stacks.
    assert!(guide.contains(
        "- editor (bottom: a list stacked horizontal; main: required, a list stacked vertical; \
         side: a list stacked vertical): "
    ));
    assert!(guide.contains("- dashboard (cards: required, a list stacked grid): "));
}

#[test]
fn the_panel_guides_graph_of_items_passes_the_check() {
    use panel_spec::model::{KindInfo, MemoryModel};
    use panel_spec::shape::Shape;
    let (_, part) = guide::DIAGRAMS
        .split_once("never a written diagram that repeats them: `")
        .unwrap();
    let (part, _) = part.split_once('`').unwrap();
    let text = format!(
        "panel_id: p\ntitle: P\nlayout: {{split: {{direction: horizontal, a: map, b: one}}}}\n\
         selections:\n  system: {{kind: system, default: first}}\ncomponents:\n  - {}\n  - \
         {{slot: one, component: view.field_grid, bind: {{item: $system}}, controllers: [ctl.field_edit]}}\n",
        part.replacen('{', "{slot: map, ", 1)
    );
    let spec = panel_spec::yaml::parse_panel(&text).unwrap();
    let system =
        KindInfo::new(Shape::record([("name", Shape::Text)])).link("needs", Some("system"));
    let model = MemoryModel::new().with_kind("system", system);
    let catalog = panel_spec::catalog::Catalog::builtin();
    let found = panel_spec::validate::validate_all(&spec, &catalog, &model, &Default::default());
    assert_eq!(found, Vec::new());
}

#[test]
fn the_panel_guides_example_passes_the_check() {
    use panel_spec::model::{KindInfo, MemoryModel};
    use panel_spec::shape::Shape;
    let (_, example) = guide::LAYOUT.split_once("```yaml\n").unwrap();
    let (example, _) = example.split_once("```").unwrap();
    let spec = panel_spec::yaml::parse_panel(example).unwrap();
    let model = MemoryModel::new()
        .with_kind(
            "brand_asset",
            KindInfo::new(Shape::record([
                ("title", Shape::Text),
                ("type", Shape::Text),
            ]))
            .part("content", "image/png"),
        )
        .with_kind(
            "agent",
            KindInfo::new(Shape::record([("name", Shape::Text)])),
        )
        .with_item("brand_asset/shoreline")
        .with_item("agent/brand-asset-maker");
    let catalog = panel_spec::catalog::Catalog::builtin();
    let errors = panel_spec::validate::validate(&spec, &catalog, &model);
    assert_eq!(errors, Vec::new());
}

#[test]
fn the_panel_guides_buttons_pass_the_check() {
    use panel_spec::model::{KindInfo, MemoryModel};
    use panel_spec::shape::Shape;
    let guide = guide::panel_guide();
    for said in [
        "{pack: ctl.run, command: command/test, label: Run tests}",
        "{pack: ctl.invoke, agent: sprite-artist, item: sprite/frog, slot: sheet, prompt: \"Redraw {{item.title}}'s sheet\", label: Regenerate}",
        "`prompt` is required: a Mustache template rendered at the press",
        "`{{#name}}...{{/name}}` renders when it is set",
        "`{{^name}}...{{/name}}` renders when it is empty",
        "Inside `{ }` flow YAML a template must be quoted",
        "{{#item.description}} They look like: {{item.description}}.{{/item.description}}{{^item.description}} Keep the current look.{{/item.description}}",
        "add no status line",
        "never ctl.create",
        "A job that runs a command gets its Run button, one per command",
        "one for each thing the panel's user starts, and no more",
        "a button with `input` has a fifth, `input`, the text the user typed",
        "no `view.log` of a command unless asked",
    ] {
        assert!(guide.contains(said), "{said}");
    }
    let (_, example) = guide::BUTTONS.split_once("```yaml\n").unwrap();
    let (example, _) = example.split_once("```").unwrap();
    let spec = panel_spec::yaml::parse_panel(example).unwrap();
    let model = MemoryModel::new()
        .with_kind(
            "sprite",
            KindInfo::new(Shape::record([
                ("title", Shape::Text),
                ("description", Shape::Text),
            ]))
            .part("sheet", "image/png"),
        )
        .with_kind("command", KindInfo::new(Shape::any_record()))
        .with_item("sprite/frog")
        .with_item("command/test")
        .with_agent("sprite-artist");
    let catalog = panel_spec::catalog::Catalog::builtin();
    let errors = panel_spec::validate::validate(&spec, &catalog, &model);
    assert_eq!(errors, Vec::new());
}

#[test]
fn the_panel_guide_says_how_a_diagram_is_made_and_its_binding_passes_the_check() {
    use panel_spec::model::{KindInfo, MemoryModel};
    use panel_spec::shape::Shape;
    // #263: a request for a diagram got a table, since nothing said how a
    // diagram's source is written or what view.diagram binds.
    let guide = guide::panel_guide();
    for said in [
        "# Diagrams",
        "items__write_doc {\"path\": \"docs/<name>.md\", \"panel\": \"<this panel's id>\"",
        "another panel's document is not yours to write",
        "one fenced `mermaid` block, the file's text as below, nothing around it",
        "the answer counts the nodes and edges drawn",
        "a refusal gives the line, column and what would be right",
        "`bind: {item: file/docs/<name>.md, asset: content}`",
        "Its look must find nodes and edges drawn, never a blank",
        "\n## diagram\n",
    ] {
        assert!(guide.contains(said), "{said}");
    }
    // Its example is a document's whole text, as it is written, with no
    // wrapper a writer could copy around it (a wrapped document's diagram
    // is read as code): what the view draws from it parses.
    let (_, example) = guide::DIAGRAMS
        .split_once("A document's whole text:\n\n")
        .unwrap();
    assert!(!example.contains("````"), "{example}");
    let source = pipeui_graph::source_of(example);
    assert_eq!(source.before, 2);
    let chart = pipeui_graph::parse(&source.text).unwrap();
    assert_eq!((chart.nodes.len(), chart.edges.len()), (3, 2));
    // Its examples are not all of one kind of project.
    let examples = [
        "a program's modules",
        "a book's plot threads",
        "a team's hand-offs",
    ];
    assert!(
        examples
            .iter()
            .all(|example| guide::DIAGRAMS.contains(example))
    );
    // The binding it shows checks against a document of the project.
    let spec = "panel_id: overview\ntitle: Overview\nlayout: diagram\ncomponents:\n  - slot: diagram\n    component: view.diagram\n    bind: {item: file/docs/overview.md, asset: content}\n";
    let spec = panel_spec::yaml::parse_panel(spec).unwrap();
    let model = MemoryModel::new()
        .with_kind(
            "file",
            KindInfo::new(Shape::any_record()).part("content", "*/*"),
        )
        .with_item("file/docs/overview.md")
        .with_item_part("file/docs/overview.md", "content", "text/markdown");
    let catalog = panel_spec::catalog::Catalog::builtin();
    assert_eq!(
        panel_spec::validate::validate(&spec, &catalog, &model),
        Vec::new()
    );
}

#[test]
fn the_panel_guide_gives_a_diagram_the_width_its_chart_needs() {
    // #315: a diagram given 62% of a panel beside a file tree opened with
    // its right side hidden, and landed so.
    let guide = guide::panel_guide();
    for said in [
        "The diagram takes the width its chart needs; what sits beside it gets what is left.",
        "A wide chart goes in its own full-width row, the rest under it",
        "A chart that opens partly hidden behind \"Show all\" is cut off: its look sends the \
         panel back.",
        "Which way it flows is the canvas's.",
    ] {
        assert!(guide.contains(said), "{said}");
    }
    // #359: its height is the canvas's too, and a tall one is never a
    // thing to fix.
    for said in [
        "So is its height: a tall chart takes what it needs, the rest of the panel following \
         below as the page scrolls. That is right, never a fix;",
        "what a person must reach first (the panel's main buttons, its picker) goes above or \
         beside a diagram, never under it.",
    ] {
        assert!(guide.contains(said), "{said}");
    }
    // The row it shows is a split the check reads.
    let (_, row) = guide::DIAGRAMS.split_once("the rest under it: `").unwrap();
    let (row, _) = row.split_once('`').unwrap();
    let spec = format!(
        "panel_id: overview\ntitle: Overview\nlayout: {}\ncomponents:\n  - slot: diagram\n    \
         component: view.diagram\n    bind: {{item: file/docs/overview.md, asset: content}}\n  \
         - slot: rest\n    component: view.table\n    bind: {{items: [file]}}\n",
        row.replace("<the rest>", "rest")
    );
    let spec = panel_spec::yaml::parse_panel(&spec).unwrap();
    assert_eq!(spec.layout.slots(), ["diagram", "rest"]);
}

#[test]
fn the_panel_guide_says_where_a_table_s_heading_goes() {
    // #335: a writer gave a table a `title` twice before finding it takes
    // none.
    let guide = guide::panel_guide();
    let said = "No component has a title of its own: the panel's `title` heads it, or a tab's \
                `title` where it shares the panel.";
    assert!(guide.contains(said), "{guide}");
}

#[test]
fn the_panel_designer_records_what_a_panel_is_for_and_its_writers_read_and_write_docs() {
    let catalog = catalog();
    let graph = &specialist(&catalog, PANEL_DESIGNER_ID).graph;
    let tools = |stage: &str| designer_stage(graph, stage)["tools"].clone();
    let has = |stage: &str, tool: &str| {
        tools(stage)
            .as_array()
            .unwrap()
            .iter()
            .any(|named| named == tool)
    };
    assert!(has("plan", "items__plan_main"));
    assert!(!has("plan", "items__write_doc"));
    assert!(has(PANEL_WRITER_STAGE, "items__write_doc"));
    assert!(has(PANEL_WRITER_STAGE, "items__read_panel_spec"));
    // The document write goes unasked like the spec's: it lands with the
    // task, and History can undo it.
    let permissions = &graph["tool_permissions"];
    assert_eq!(permissions["items__write_doc"], "allow");
    assert_eq!(permissions["items__plan_main"], "allow");
    assert_eq!(permissions["write_file"], "deny");
    assert_eq!(permissions["shell"], "deny");
    let plan = prompt_words(designer_stage(graph, "plan"));
    for said in [
        "that is the panel's main component, named in its brief",
        "Once the plan's ids are settled, call items__plan_main once with every such panel",
        "also needs \"entry\", a page the project already has: a page is never something a panel run makes",
        "record no main and say in the answer that a coding task must build the page first",
        "A later call replaces the set.",
        "A panel added without its main component is not delivered, whatever else it holds.",
    ] {
        assert!(plan.contains(said), "{said:?} in {plan}");
    }
    let writer = prompt_words(designer_stage(graph, PANEL_WRITER_STAGE));
    for said in [
        "read its spec first with items__read_panel_spec",
        "keeping what the brief does not ask to change",
        "never swap it for a table or text",
        "write it with items__write_doc first, naming this panel as its \"panel\", then bind view.diagram to it",
        "the task then reads as not delivered",
    ] {
        assert!(writer.contains(said), "{said:?} in {writer}");
    }
}

/// The object the shape `{"id", "title", "written": false, "why"}` names:
/// a key with a value is that value, a bare key is a sample string.
fn object_of_shape(shape: &str) -> Value {
    let inner = shape.trim().trim_start_matches('{').trim_end_matches('}');
    let mut object = Map::new();
    for part in inner.split(',') {
        let (key, value) = part.split_once(':').unwrap_or((part, ""));
        let key = key.trim().trim_matches('"');
        let value = match value.trim() {
            "" => json!(format!("a sample {key}")),
            other => serde_json::from_str(other).expect("a JSON value"),
        };
        object.insert(key.to_string(), value);
    }
    Value::Object(object)
}

#[test]
fn every_way_a_panel_writer_is_told_to_answer_fits_the_schema_it_is_given() {
    let catalog = catalog();
    let graph = &specialist(&catalog, PANEL_DESIGNER_ID).graph;
    let writer = designer_stage(graph, PANEL_WRITER_STAGE);
    let schema = &writer["output"]["schema"];
    // Each text that tells the writer how to say a panel was not written
    // quotes the one shape, and the schema takes it.
    let instructions = writer["output"]["instructions"].as_str().unwrap();
    let prompt = prompt_words(writer);
    for text in [instructions, prompt.as_str()] {
        assert!(text.contains(NOT_WRITTEN_ANSWER), "{text}");
    }
    let said = object_of_shape(NOT_WRITTEN_ANSWER);
    assert_eq!(said["written"], false);
    check(schema, &said, "answer").unwrap();
    // Without why it is refused; a written panel needs no `written`; what
    // was accepted before still is.
    let mut bare = said.clone();
    bare.as_object_mut().unwrap().remove("why");
    assert!(check(schema, &bare, "answer").unwrap_err().contains("why"));
    let written = json!({"id": "levels", "title": "Levels"});
    check(schema, &written, "answer").unwrap();
    let mut flagged = written.clone();
    flagged["written"] = json!(true);
    check(schema, &flagged, "answer").unwrap();
    let mut left_out = written;
    left_out["left_out"] = json!([{"what": "type", "why": "the item kind has no type field"}]);
    check(schema, &left_out, "answer").unwrap();
    // The schema stays closed.
    let mut extra = said;
    extra["note"] = json!("x");
    assert!(check(schema, &extra, "answer").is_err());
}

#[test]
fn the_designers_summary_takes_a_panel_not_written_with_its_reason() {
    let catalog = catalog();
    let graph = &specialist(&catalog, PANEL_DESIGNER_ID).graph;
    let summary = designer_stage(graph, "summary");
    let prompt = prompt_words(summary);
    assert!(prompt.contains("written false, goes in failed, with why"));
    let schema = &summary["output"]["schema"];
    let said = json!({
        "panels": [{"id": "maps", "title": "Maps"}],
        "failed": [{"id": "levels", "why": "the item kind has no type field"}]
    });
    check(schema, &said, "summary").unwrap();
}

#[test]
fn the_panel_guide_shows_a_joined_part_as_its_one_file_and_says_its_segments_are_not_shown() {
    let guide = guide::panel_guide();
    let line = guide
        .lines()
        .find(|line| line.contains("items__media_join"))
        .expect("the guide says how a joined part is shown");
    for said in [
        "is one file, the part",
        "view.audio or view.video with `asset: <slot>`",
        "`part_status:<slot>`",
        "No component shows its segments",
        "left_out",
    ] {
        assert!(line.contains(said), "{said}: {line}");
    }
    // The components it names are the catalog's own: it adds none.
    let catalog = panel_spec::catalog::Catalog::builtin();
    for named in ["view.audio", "view.video", "ctl.invoke"] {
        assert!(
            catalog.components.contains_key(named) || catalog.packs.contains_key(named),
            "{named}"
        );
    }
}

#[test]
fn the_agent_creator_designs_a_long_part_as_segments_and_a_join() {
    let graph = crate::catalog().agent_creator.graph;
    let prompt = |stage: &str| {
        let stages = graph["stages"].as_array().unwrap();
        let found = stages.iter().find(|s| s["name"] == stage).unwrap();
        found["system_prompt"].as_str().unwrap().to_owned()
    };
    let design = prompt("design");
    for said in [
        "longer than one request of its model makes",
        "\"output_routing\" sending what it makes to a region named \"segments\"",
        "\"tools\": [\"context_list\", \"items__media_join\"]",
        "each segment's sha256, in order",
        "with no join stage naming it is refused",
    ] {
        assert!(design.contains(said), "{said}");
    }
    let review = prompt("review");
    assert!(review.contains("joins them in a join stage that calls items__media_join"));
}

#[test]
fn the_panel_guide_is_made_from_the_catalog_and_its_presets() {
    let guide = guide::panel_guide();
    let catalog = panel_spec::catalog::Catalog::builtin();
    for id in catalog
        .components
        .keys()
        .chain(catalog.packs.keys())
        .chain(catalog.transforms.keys())
    {
        assert!(guide.contains(&format!("- {id}: ")), "{id}");
    }
    for preset in [
        "item-editor",
        "item-board",
        "item-sprite-editor",
        "sprite-viewer",
        "item-map-editor",
        "tileset-editor",
        "item-clip-timeline",
        "task-board",
        "check-runner",
        "workspace",
        "diagram",
    ] {
        assert!(guide.contains(&format!("\n## {preset}\n")), "{preset}");
    }
    for template in ["editor", "browser", "dashboard"] {
        assert!(guide.contains(&format!("- {template} (")), "{template}");
    }
    assert!(guide.contains("(heavy: runs when the user presses Refresh)"));
    // Every pack and component the format names is in the catalog.
    for named in [
        "ctl.field_edit",
        "ctl.text_edit",
        "ctl.pixel_edit",
        "ctl.tile_paint",
    ] {
        assert!(catalog.packs.contains_key(named), "{named}");
    }
    assert!(catalog.components.contains_key("view.agent_status"));
    // Small: the catalog in brief, never the old 53 KB guide. A kilobyte
    // more for the tileset-editor preset (live run 11: a tile set's tiles
    // had nothing to paint them in), and a line for the New button a kind
    // of several items gets (live run 12). A paragraph more for the agent
    // button's required prompt template: its tags, roots and fallback idiom.
    // A line for how a table sizes its columns and its caption.
    // A line for a part made in segments and joined: shown as its one file.
    // A line for a list's filter by a value or one of several (#269).
    // A short section and a preset for a diagram drawn from a document
    // (#263: nothing told a writer how to make one), and which panel its
    // document is for. A line for the width a diagram takes (#315: one
    // opened cut beside a file tree, and landed so). A line that its height
    // is the canvas's too (#359: a tall one was sent back three times), and
    // that what a person reaches first goes above or beside it.
    // A clause for view.web: its page is one the project has (#360).
    // A pack and a paragraph for the copy button: a panel run refused a
    // Duplicate button because nothing in the catalog copied an item.
    // A sentence that a panel has one button for each thing it does: the
    // check refuses a second with the same pack and settings.
    // And a sentence for an agent button's `copy`: what its agent places.
    // And one for the built-in agent a copy button names when the
    // project has none.
    // Two kilobytes for a place to work in: the workspace preset (a live
    // view, values to edit, a request box), the request box's syntax and
    // when to use one. A panel asked for "to work on the game" came out
    // as source files in tabs, then as four fixed-prompt buttons, because
    // the guide said "the fewest that do the job" and showed neither.
    // And a few sentences for `$name.link`, the item a picked one links
    // to: a panel's tuning tab was bound to one fixed item, beside a list
    // it never followed, because nothing else could be written.
    // And a sentence for a graph of items in place of a written diagram
    // of them: a panel's diagram named each system's status, which no
    // item held, so it was wrong from the day it was drawn.
    // And one for the button that makes what a picked item links to
    // when it has none: the part said "No tuning yet" with no way on.
    // And two for a long text: what view.text_doc says of itself (its
    // field's name, its hint while empty) and the screenplay format, with
    // the catalog's words for its `format` and `hint` props. An empty
    // screenplay was a blank panel, and its designer had no way to ask
    // for a script page (issue #407).
    // And half a kilobyte for what a compiled panel could not say: a
    // list of the items that link to the picked one (a beat's frames, by
    // each frame's `beat`) with the button that makes one; a gallery of
    // one item's tiles; and a view for a file no other view shows, which
    // was left off the panel.
    // And two hundred bytes for a diagram whose source is written in
    // place: view.diagram's `field` and what it says of ctl.text_edit,
    // which now sits on it as it does on a document.
    // And two hundred bytes for the two views a sprite and a tile set
    // have of their own (an animation's `show`, and view.tile_set), and
    // for a copy offered in each row's own menu.
    // And five hundred for the views an arrangement now compiles to that
    // a written panel may name as well: a board, a file of rows as a
    // table, a PDF read a page at a time; and for what a chart plots and
    // a file's Open button, now that their entries say.
    assert!(guide.len() < 29_600, "{} bytes", guide.len());
    assert!(guide.contains("A screenplay takes `format: screenplay`"));
    assert!(guide.contains("`{items: [frame, {beat: $beat}]}` keeps the frames whose `beat`"));
    assert!(guide.contains("`{pack: ctl.create, kind: frame, links: {beat: $beat}}`"));
    assert!(guide.contains("`{pack: ctl.create, kind: tileset, link: $asset.tileset}`"));
    assert!(guide.contains("use view.graph over them, never a written diagram that repeats them"));
    assert!(guide.contains("`bind: {item: $asset.tileset}` is the one item `$asset` links to"));
    assert!(guide.contains("`input` gives it a request box above it"));
    assert!(guide.contains("never a row of buttons with prompts you guessed"));
    assert!(guide.contains("A preset is where a panel starts, never all it may hold"));
    assert!(!guide.contains("the fewest that do the job"));
    assert!(guide.contains("name the built-in `item-writer`"));
    assert!(guide.contains("Never two buttons on one panel with the same pack and settings"));
    assert!(guide.contains("`copy` (a key or a `$selection`) hands the agent an item to place"));
    assert!(guide.contains("- ctl.copy: A Duplicate button, with no agent run"));
    assert!(guide.contains(
        "`{pack: ctl.copy, item: $sprite, select: sprite, label: Duplicate}` makes a new item like the selected one"
    ));
    assert!(guide.contains("never by an agent button or a New button"));
    assert!(guide.contains(
        "a web page the project already has, with the bridge; a panel run never makes the page"
    ));
    // Live run 12 asked for three levels and its level editor had no New.
    assert!(guide.contains("gets a New button (ctl.create) where its items are listed"));
    let designer = specialist(&super::catalog(), PANEL_DESIGNER_ID)
        .graph
        .clone();
    assert_eq!(
        region(&designer, "guide")["seed"]["literal"],
        guide.as_str()
    );
}

#[test]
fn the_draft_declares_each_stage_s_purpose_and_closes_its_graph_s_words() {
    // A stage's purpose, an edge's condition and an input's name were
    // guessed from words; now the schema holds each, and Leviath refuses a
    // draft that leaves one out or says it in words of its own.
    let schema = tools::specialist_draft();
    let draft = |stages: Value, graph: Value| {
        json!({
            "id": "composer",
            "name": "Composer",
            "description": "Composes the game's music.",
            "read_only": true,
            "stages": stages,
            "graph": graph
        })
    };
    let compose =
        json!({"name": "compose", "role": "make", "purpose": "music", "outputs": ["audio/*"]});
    let graph = json!({"inputs": [{"name": "task", "type": {"kind": "text"}}], "edges": [{"when": "error"}]});
    assert_eq!(
        check(&schema, &draft(json!([compose]), graph.clone()), "$"),
        Ok(())
    );
    for (stages, graph) in [
        // A stage without a purpose, or one of its own words.
        (
            json!([{"name": "compose", "role": "make", "outputs": []}]),
            graph.clone(),
        ),
        (
            json!([{"name": "compose", "role": "make", "purpose": "bgm", "outputs": []}]),
            graph.clone(),
        ),
        (
            json!([{"name": "compose", "role": "composer", "purpose": "music", "outputs": []}]),
            graph.clone(),
        ),
        // An edge's condition in words, or an input with no name.
        (json!([compose]), json!({"edges": [{"when": "failure"}]})),
        (
            json!([compose]),
            json!({"inputs": [{"type": {"kind": "text"}}]}),
        ),
    ] {
        let bad = draft(stages, graph);
        assert!(check(&schema, &bad, "$").is_err(), "accepted {bad}");
    }
    let mut none = draft(json!([]), graph);
    none.as_object_mut().unwrap().remove("stages");
    assert!(check(&schema, &none, "$").is_err(), "stages are required");
}
