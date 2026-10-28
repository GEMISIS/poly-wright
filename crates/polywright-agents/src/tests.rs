//! The catalog's tests: every tool schema against its argument type, the
//! specialist graphs' shape, and the instructions' coverage of the rules.

use std::collections::BTreeSet;

use polywright_backend::tools::{
    ASK_USER, AskUserArgs, BUG_FILER_STAGE, BugFiled, CHECK_CAPABILITY, CHECK_ENVIRONMENT,
    CREATE_SPECIALIST, CheckCapabilityArgs, CheckEnvironmentArgs, CreateSpecialistArgs,
    DISPATCH_SPECIALIST, DispatchArgs, EDIT_PANEL, FIND_ITEMS, FOLLOW_UP_TASK, FieldType,
    FollowUpTaskArgs, KEEP_ATTACHMENT, KeepAttachmentArgs, LIST_DIR, ListDirArgs, MERGE_ITEMS,
    MESSAGE_TASK, MessageTaskArgs, PANEL_BUILDER_STAGE, PANEL_VERSIONS, PLACE_OUTPUT,
    PROPOSE_PROJECT, PROPOSE_VERSION_CONTROL, PanelIdArgs, PanelsDesigned, PanelsPlanned,
    ProposeProjectArgs, ProposeVersionControlArgs, ProposedAgent, ProposedField, ProposedKind,
    ProposedRef, ProposedSlot, READ_FILE, READ_PANEL, RECORD_ASSUMPTION, REPORT_BUG, RESTORE_PANEL,
    ReadFileArgs, RecordAssumptionArgs, ReportBugArgs, RestorePanelArgs, SAVE_ITEM, SEARCH_FILES,
    STOP_TASK, SaveItemArgs, ScoutReport, SearchFilesArgs, SpecialistDraft, StepBy, StopTaskArgs,
    TASK_STATUS, TaskStatusArgs, WorkflowStep,
};
use polywright_backend::{AgentCatalog, SpecialistDefinition, ToolSpec};
use polywright_core::capability::{ConnectHow, ContentNeed, Direction};
use polywright_core::decision::{AutonomyLevel, DecisionCategory, Door, Impact};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::*;

mod caps;
mod explorer;
mod panel_builder;
mod resolver;
mod setup;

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
    holds::<DispatchArgs>(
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
            "target": "shot/opening",
            "new_panels": [],
            "focus": "the todo list's UI",
            "ambiguous": true,
            "animation": {"state": "walk", "frame": 2, "budget": "cheap"},
            "slot": "frame"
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
            "new_panels": ["app-preview"]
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
    assert!(says.contains("one per distinct tool or editor"), "{says}");
    let seven = json!({"specialist": "panel_designer", "title": "t", "task": "t",
        "new_panels": ["a", "b", "c", "d", "e", "f", "g"]});
    assert!(check(&dispatch.parameters, &seven, "seven").is_err());
    holds::<TaskStatusArgs>(&tools, TASK_STATUS, json!({"task": "task_0192"}));
    holds::<StopTaskArgs>(&tools, STOP_TASK, json!({"task": "task_0192"}));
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

/// A small panel document that passes PolyWright's catalog.
fn small_panel() -> Value {
    json!({
        "pipeui": 1,
        "id": "open-todos",
        "title": "Open todos",
        "ui": {"kind": "markdown", "id": "todos"},
        "sources": {"todos-file": {"kind": "file", "path": "TODO.md"}},
        "pipes": [{"from": "todos-file.value", "to": "todos.value"}]
    })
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
    // Meta's) or nests past ten levels (Meta's).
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
            nesting(&spec.parameters) <= 6,
            "{} nests shallowly",
            spec.name
        );
    }
    assert_eq!(nesting(&json!({"type": "object"})), 1);
    let deep = json!({"anyOf": [{"items": {"properties": {"a": {}}}}]});
    assert_eq!(nesting(&deep), 4);
}

#[test]
fn the_project_agent_has_no_way_to_write_a_panel() {
    let catalog = catalog();
    let tools = &catalog.project_agent.tools;
    assert!(tools.iter().all(|tool| tool.name != "propose_panel"));
    // The panel format is the designer's, not the Project Agent's.
    let instructions = &catalog.project_agent.instructions;
    assert!(!instructions.contains(&crate::guide::panel_guide()));
    assert!(!instructions.contains("propose_panel"));
}

#[test]
fn the_panel_format_names_the_graph_and_the_items_recipes() {
    let guide = crate::guide::panel_guide();
    assert!(guide.contains("## graph"), "names the graph");
    // A panel edits the project's items through PolyWright's own nodes,
    // and starts from the item recipes.
    for phrase in [
        "## Panels that edit the project's items",
        "\"edits\": [\"shot\"]",
        "## items\n",
        "## item_update\n",
        "## item_delete\n",
        "## dispatch\n",
        "application/vnd.polywright.items+json",
        "- item-board (items): ",
        "- timeline (items, media): ",
        "Recipes are starting points to adapt",
        "an `item_part` sink",
        "a `selection` builtin",
        "pipe the selection's `subject` to the editor's `subject`",
    ] {
        assert!(guide.contains(phrase), "says {phrase:?}");
    }
    for target in polywright_core::pipe_catalog::OPEN_TARGETS {
        assert!(guide.contains(target.summary), "opens {}", target.name);
    }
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
                      "image_size": "64x64", "image_alpha": true, "image_pixel_art": true,
                      "glob": "{id}.png",
                      "animation_size": "64x64", "animation_fps": 8, "animation_storage": "sheet",
                      "animation_states": "idle:4, attack:3:once"});
    holds_item::<ProposedSlot>(&kind["parts"]["items"], slot);
    let link = json!({"name": "cast", "kind": "character", "many": true, "description": "d"});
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
                   "image_size": "64x64", "image_alpha": true, "image_pixel_art": true,
                   "glob": "{id}.png",
                   "animation_size": "64x64", "animation_fps": 8, "animation_storage": "sheet",
                   "animation_states": "idle:4, attack:3:once"}],
        "refs": [{"name": "palette", "kind": "palette", "many": false, "description": "d"}],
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
            CREATE_SPECIALIST,
            CHECK_CAPABILITY,
            KEEP_ATTACHMENT,
            SAVE_ITEM,
            FIND_ITEMS,
            MERGE_ITEMS,
            PLACE_OUTPUT,
            READ_PANEL,
            EDIT_PANEL,
            PANEL_VERSIONS,
            RESTORE_PANEL,
            REPORT_BUG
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
        "dispatch the `panel_designer`",
        "Make a panel that",
        "name the panel's id in the task",
        "never a message through chat",
        "`agent` sink",
        "read it with read_panel; to change it, dispatch the `panel_designer`",
        "You never write a panel yourself, however small",
        "tell the user plainly what went wrong",
        "Never ask it to rebuild a panel from memory",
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
        "or each new panel you name in `new_panels` (one per distinct tool or editor",
    ] {
        at(phrase);
    }
    assert!(at("# Information before questions") < at("Before you dispatch any task"));
    // A panel: what it shows, its data and its controls, asked about first.
    for phrase in [
        "first make sure you know what it should show, where its data comes from, and what its controls do",
        "Look first: the project's files, check_environment, and the panels that exist",
        "make a panel to deploy to AWS",
        "one-way doors always",
        "Autonomous decides, records the assumption with record_assumption, and keeps it revertible",
        "and the answers and assumptions it rests on",
    ] {
        at(phrase);
    }
    assert!(
        at("ask before dispatching: one-way doors always")
            < at("Then dispatch the `panel_designer`")
    );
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
        "Work that depends on another task waits for it",
        "once that task's card shows it finished, or when the user asks",
        "use follow_up_task",
        // No turn of its own when a task ends.
        "You get no turn of your own when a task ends",
        "never promise to report back, or to start the next step, once a task lands",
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
    assert!(read.contains("dispatch the panel_designer"), "{read}");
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
        "follow it up with the `panel_designer` (follow_up_task) to redraw the mock",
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
        // A visual editor is drawn natively where it can be, never as
        // number inputs.
        "a raster for pixel art, a tile grid for maps",
        "never tell it to make do with a table or number inputs",
    ] {
        assert!(text.contains(phrase), "says {phrase:?}");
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
        "the smallest useful starting setup for this kind of project",
        "checklists, scripts or configuration",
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
        "A .gitignore only if the project uses git",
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
    assert!(scaffolder.contains("only when the instructions ask for one"));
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
            "declares `animation`",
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

/// Model order is authored in each bundled blueprint: hard reasoning stages
/// prefer Wonder, with Spark as the explicit fallback; straightforward stages
/// use Spark alone. No stage allows an implicit user default.
fn expected_stage_model(id: &str, name: &str) -> Value {
    let wonder = match id {
        AGENT_CREATOR_ID => ["study", "plan", "review"].contains(&name),
        CODER_ID => ["discover", "review", "error_recovery"].contains(&name),
        CONFLICT_RESOLVER_ID => [
            "resolve",
            "resolve_file",
            "review",
            "resolve_stale",
            "resolve_held",
            "error_recovery",
        ]
        .contains(&name),
        INVESTIGATOR_ID => name == "investigate",
        PANEL_BUILDER_ID => name == "plan_panel",
        PANEL_DESIGNER_ID => ["survey", "plan"].contains(&name),
        PROJECT_EXPLORER_ID => name == "explore",
        PROVIDER_SCOUT_ID => name == "research",
        SCAFFOLDER_ID => ["plan", "verify", "error_recovery"].contains(&name),
        SLICE_PLANNER_ID => name == "survey",
        _ => false,
    };
    let effort = match id {
        CODER_ID if ["review", "error_recovery"].contains(&name) => "high",
        CONFLICT_RESOLVER_ID
            if [
                "resolve",
                "resolve_file",
                "review",
                "resolve_stale",
                "resolve_held",
                "error_recovery",
            ]
            .contains(&name) =>
        {
            "high"
        }
        SCAFFOLDER_ID if ["plan", "verify", "error_recovery"].contains(&name) => "high",
        _ if wonder => "medium",
        _ => "low",
    };
    let models = if wonder {
        json!([{"model": "muse-wonder-1.0"}, {"model": MUSE_MODEL}])
    } else {
        json!([{"model": MUSE_MODEL}])
    };
    json!({"models": models, "allow_user_default": false, "effort": effort})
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
fn the_specialists_are_the_contracted_four() {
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
            (SCAFFOLDER_ID, "Project setup", false),
            (PANEL_DESIGNER_ID, "Panel designer", false),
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
    for s in &catalog.specialists {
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
        // Every summary is Markdown, but the panel designer's, which
        // PolyWright reads.
        let format = match id.as_str() {
            PANEL_DESIGNER_ID => "json",
            _ => "markdown",
        };
        assert_eq!(
            terminal[0]["output"]["format"], format,
            "{id}: summary format"
        );

        // The same five inputs, `task` required and bound to its region; the
        // specialists that change code take the files panels show, and the
        // panel designer where its panels are kept, its scope and the
        // recipes.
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
            expected.extend(["storage", "scope", "recipes", "kinds", "workflow"]);
        }
        // Every specialist that may touch the project's media hears which
        // models and agents make it.
        if [CODER_ID, INVESTIGATOR_ID, SCAFFOLDER_ID, PANEL_DESIGNER_ID].contains(&id.as_str()) {
            expected.push(MEDIA_INPUT);
        }
        expected.push(AUTONOMY_INPUT);
        // Items are dispatched to these four: what a dispatch sends is named.
        let takes_items = [CODER_ID, INVESTIGATOR_ID, SCAFFOLDER_ID, PANEL_DESIGNER_ID];
        if takes_items.contains(&id.as_str()) {
            expected.extend([ITEMS_INPUT, PANEL_INPUT]);
            if id != CODER_ID {
                expected.push(LIVE_VIEW_PROTOCOL_INPUT);
            }
            if id == PANEL_DESIGNER_ID {
                expected.extend([SCAFFOLD_PLAN_INPUT, PROJECT_MAP_INPUT, JOBS_INPUT]);
            }
        }
        // The working agents take a focus in words, and the project map as
        // orientation.
        if [CODER_ID, INVESTIGATOR_ID].contains(&id.as_str()) {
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
            assert_eq!(
                stage["model"],
                expected_stage_model(&s.id, stage["name"].as_str().expect("a stage name")),
                "{id}: {} names {}",
                stage["name"],
                stage["model"]
            );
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
    let guide = guide::panel_guide();
    for words in [
        "## Live views",
        "draws its own picture",
        "a webview with serve for a web page",
        "ships no library, plugin or adapter",
        "ask the user before the client is added, every time",
        "A panel author never writes it",
    ] {
        assert!(guide.contains(words), "guide: {words}");
    }
    let agent = &catalog.project_agent.instructions;
    for words in [
        "# Live views of the user's app",
        "search_files for `PIPEUI_VIEW`",
        "whatever their autonomy",
        "dispatch the `coder` with live_view true",
        "`polywright surface-test -- <the run command>` passes",
        "follow it up with the `panel_designer`",
    ] {
        assert!(agent.contains(words), "instructions: {words}");
    }
    let prompts = |graph: &Value| -> String {
        stages(graph)
            .iter()
            .filter_map(|stage| stage["system_prompt"].as_str())
            .collect()
    };
    let planner = prompts(&specialist(&catalog, PANEL_DESIGNER_ID).graph);
    for words in [
        "ask the user with\nask_user_confirm before planning the view",
        "whatever `autonomy` says",
        "plan no live view",
        "whether its client exists yet",
    ] {
        assert!(planner.contains(words), "planner: {words}");
    }
    let builder = prompts(&catalog.panel_builder.graph);
    let builder = builder.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(builder.contains("Never write the app's client"), "builder");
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
        "templates, checklists, scripts or configuration",
        "when a README helps",
        "the check command, only when there is one",
        "never a test command for a project",
        // Software is known to build, without its window ever opening, and
        // gets the libraries it builds against itself.
        "its build command alone",
        "Never one that starts the program",
        "never a global install",
        "smallest useful starting setup for this kind of project",
    ] {
        assert!(plan.contains(phrase), "plan says {phrase:?}");
    }
    let verify = prompt("verify");
    for phrase in [
        "Every folder and file in `plan` exists",
        "When the plan has a check command",
        "no check command, run nothing",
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
            "graph": {"entry": "inspect"}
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
        // The creator's is a label Leviath carries through unparsed, so
        // PolyWright's own check reads its first whole JSON value.
        // Its schema is said in its instructions, not held by Leviath.
        if id == AGENT_CREATOR_ID {
            assert_eq!(end["output"]["format"], "JSON object", "{id}");
            assert_eq!(end["output"].get("schema"), None, "{id}");
            let said = end["output"]["instructions"].as_str().unwrap();
            let schema = format!("It must be JSON valid against this schema:\n{schema}");
            assert!(said.ends_with(&schema), "{id}: the type's schema");
        } else {
            assert_eq!(end["output"]["format"], "json", "{id}");
            assert_eq!(end["output"]["schema"], schema, "{id}: the type's schema");
        }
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
    assert_eq!(example, specialist(&catalog, INVESTIGATOR_ID).graph);
    let prompt = terminal(graph)["system_prompt"].as_str().expect("a prompt");
    let prompt = prompt.split_whitespace().collect::<Vec<_>>().join(" ");
    for phrase in [
        "allows write_file and edit_file",
        "Never \"allow\" the shell",
        "Leviath's built-in tools only",
        "task (also \"required\": true), constraints, acceptance, project, request, autonomy",
        "explicitly order the models each stage may use",
        "model_reason: briefly explain why the ordered models and effort fit the",
        "declare the ordered candidates and effort explicitly in the stage's `model` block",
        "stages that build, change files or report never ask",
        "\"format\": \"markdown\"",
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
        "its sections include \"Beyond the focus\"",
    ] {
        assert!(prompt.contains(phrase), "says {phrase:?}");
    }
}

#[test]
fn the_working_agents_report_what_they_changed_beyond_their_focus() {
    let catalog = catalog();
    let coder = &specialist(&catalog, CODER_ID).graph;
    let summary = terminal(coder);
    let prompt = summary["system_prompt"].as_str().expect("a prompt");
    assert!(prompt.contains("Beyond the focus: what you changed outside `focus`"));
    let sections = summary["output"]["instructions"]
        .as_str()
        .expect("sections");
    assert!(sections.contains("Beyond the focus (what you changed outside `focus`"));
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

/// Every graph PolyWright sends: the specialists, the panel builder, the
/// agent creator, the provider scout and the bug filer.
fn every_graph(catalog: &AgentCatalog) -> Vec<&SpecialistDefinition> {
    let mut all: Vec<&SpecialistDefinition> = catalog.specialists.iter().collect();
    all.extend([
        &catalog.panel_builder,
        &catalog.agent_creator,
        &catalog.provider_scout,
        &catalog.bug_filer,
        &catalog.project_explorer,
        &catalog.slice_planner,
        &catalog.job_deriver,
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
    for s in all {
        for stage in stages(&s.graph) {
            assert!(
                stage.get("clarity").is_none(),
                "{} {} retains obsolete clarity routing",
                s.id,
                stage["name"]
            );
            assert_eq!(
                stage["model"],
                expected_stage_model(&s.id, stage["name"].as_str().expect("a stage name")),
                "{} {}: names {}",
                s.id,
                stage["name"],
                stage["model"]
            );
        }
        let words = serde_json::to_string(&s.graph).expect("a graph serializes");
        for vendor in ["claude", "gpt-", "gemini"] {
            assert!(!words.contains(vendor), "{}: mentions {vendor}", s.id);
        }
    }
}

/// The stages of each graph that may ask the user, by graph id.
fn askers(id: &str) -> &'static [&'static str] {
    match id {
        CODER_ID => &["discover", "plan"],
        SCAFFOLDER_ID => &["plan"],
        PANEL_DESIGNER_ID => &["plan"],
        INVESTIGATOR_ID => &["investigate"],
        AGENT_CREATOR_ID => &["study"],
        CONFLICT_RESOLVER_ID => &["resolve", "review", "resolve_stale", "resolve_held"],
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
    // The panel planner asks about what changes the panel.
    let plan = stage(PANEL_DESIGNER_ID, "plan");
    for phrase in [
        "what each panel shows, where its data comes from, and what its controls do",
        "accounts, credentials, money or publishing",
    ] {
        assert!(plan.contains(phrase), "the planner says {phrase:?}");
    }
    // With no kinds or items it plans no item tables or sample rows, but a
    // task board, test results and checks.
    for phrase in [
        "When the project keeps no kinds and no items, never plan an item table",
        "A project that is not code (writing, notes, a channel) gets none of these three",
        "task-board",
        "test-results",
        "check-runner",
    ] {
        assert!(plan.contains(phrase), "the planner says {phrase:?}");
    }
    // The coder asks about a one-way door before it gives up on it.
    let coder = stage(CODER_ID, "plan");
    assert!(
        coder.find("Ask the user with ask_user_choice") < coder.find("take the `blocked` edge")
    );
    // The investigator asks only about scope.
    let investigate = stage(INVESTIGATOR_ID, "investigate");
    assert!(investigate.contains("Ask the user only about the question's scope"));
    // The conflict resolver asks a choice rather than giving up on a file.
    let resolver = &catalog.conflict_resolver.graph;
    for name in ["resolve", "review"] {
        let words = prompt_words(designer_stage(resolver, name));
        for phrase in [
            "don't give up on",
            "\"Keep the project's version\" (ours)",
            "\"Use the task's version\" (theirs)",
            "\"Leave it for me to compare\"",
        ] {
            assert!(words.contains(phrase), "{name}: says {phrase:?}");
        }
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
fn the_panel_designer_plans_by_reading_and_hands_back_a_brief_per_panel() {
    let catalog = catalog();
    let graph = &specialist(&catalog, PANEL_DESIGNER_ID).graph;
    assert_eq!(graph["title"], "PolyWright panel planner");
    assert_eq!(stage_order(graph), ["survey", "plan", "summary"]);
    assert_eq!(graph["entry"], "survey");
    // It only reads: nothing writes, and nothing runs a command.
    for tool in ["write_file", "edit_file", "shell", "bash"] {
        assert_eq!(graph["tool_permissions"][tool], "deny", "{tool}");
    }
    for stage in stages(graph) {
        for tool in tools_of(stage) {
            assert!(
                !["write_file", "edit_file", "shell", "bash", "fan_out"].contains(&tool),
                "{}: {tool}",
                stage["name"]
            );
            assert!(!tool.starts_with('@'), "{tool}");
        }
        assert!(stage.get("tool_permissions").is_none());
    }
    let storage = &graph["inputs"].as_array().expect("inputs")[5];
    assert_eq!(storage["default"], json!({"text": "committed"}));
    // Its guide is the panel format, word for word.
    let guide = &region(graph, "guide")["seed"]["literal"];
    assert_eq!(guide, &guide::panel_guide());
    let plan = prompt_words(designer_stage(graph, "plan"));
    for phrase in [
        "one per workflow stage the user works in",
        "2-4 when the project keeps no kinds of its own",
        "No two panels show the same thing",
        "none merely mirrors the file tree",
        "its panels are editors of those kinds",
        "an `items` source",
        "a `dispatch` sink naming that agent's id, as `media`",
        "Name only an agent `kinds` lists (one still being set up included)",
        // Every brief has a user flow, and status is live.
        "its user flow, which every brief spells out",
        "its first action, which works with zero items",
        "never a fixed first item",
        "never static text",
        "never plan a control that writes media as text",
        "compose it from the catalog's primitives",
        "through an `item_part` sink",
        "recipes are starting points to adapt",
        "one click never both creates an item and dispatches an agent",
        "`recipes` indexes starting points",
        "never write \"Commands: none\"",
        "Plan one panel per distinct tool or editor the task asks for",
        "never one tabbed panel",
        "When `constraints` names the new panels the task asks for, plan each of them",
        "docs/architecture.md",
        "Each file belongs to one panel",
        // What a brief must settle: files and schemas, commands, transforms.
        "its JSON Schema or shape",
        "its exact argv",
        "its category",
        "its input and output media types",
        "Never plan an action that goes through chat",
        // The guardrails: scope, recipes first, and a note per webview.
        "Stay inside `scope`",
        "Every other panel is read-only context",
        "Start each panel from a recipe in `recipes` when one fits",
        "say in its plan entry why none did",
        "Prefer the native elements",
        "goes in a model3d",
        "plan a webview",
        "a note saying why nothing native fit",
        ".polywright/panels/<id>/",
    ] {
        assert!(plan.contains(phrase), "plan says {phrase:?}");
    }
    let survey = prompt_words(designer_stage(graph, "survey"));
    assert!(survey.contains("the scaffolder's plan"), "{survey}");
    assert!(survey.contains("You only read"), "{survey}");
    // Any kind of work, not only code: software recipes for software only.
    assert!(survey.contains("Never assume it is code"), "{survey}");
    for phrase in [
        "Choose by what the project is, never assuming code",
        "where each item stands, what is scheduled and the files it keeps",
        "is only for a project that is software",
    ] {
        assert!(plan.contains(phrase), "plan says {phrase:?}");
    }
    for software in ["test-health", "api-surface", "software only"] {
        assert!(!plan.contains(software), "plan names {software}");
    }
    // Each brief stands alone, and the answer is a PanelsPlanned.
    let summary = terminal(graph);
    let words = prompt_words(summary);
    for phrase in [
        "never this run, and it has no turns to spare exploring the project: each brief must stand alone",
        "and its recipes, whole (PolyWright adds them)",
        "where it is kept (`storage`)",
        "with its exact argv and its category",
        "any webview and why nothing native fits",
        "its user flow (primary job; empty state and its first action",
        "recipe: the id of the recipe it starts from, or a few ids separated by commas (at most 3)",
    ] {
        assert!(words.contains(phrase), "summary says {phrase:?}");
    }
    assert_eq!(summary["output"]["format"], "json");
    assert_eq!(summary["output"]["schema"], panels::panels_planned());
    // Every working stage hands back what it has when it fails.
    let edges = graph["edges"].as_array().expect("edges");
    for name in ["survey", "plan"] {
        for when in ["error", "dead_end"] {
            assert!(
                edges
                    .iter()
                    .any(|e| e["from"] == name && e["when"] == when && e["to"] == "summary"),
                "{name} has a {when} edge"
            );
        }
    }
}

#[test]
fn the_panel_builder_fans_out_to_its_own_builders_as_leviath_documents() {
    let catalog = catalog();
    let builder = &catalog.panel_builder;
    assert_eq!(
        (
            builder.id.as_str(),
            builder.name.as_str(),
            builder.read_only
        ),
        (PANEL_BUILDER_ID, "Panel builder", false)
    );
    assert_eq!(
        catalog.specialist(PANEL_BUILDER_ID),
        None,
        "not dispatchable"
    );
    let graph = &builder.graph;
    assert_eq!(graph["title"], "PolyWright panel builder");
    assert_eq!(
        stage_order(graph),
        [
            "build",
            "plan_panel",
            "build_sections",
            "build_section",
            PANEL_BUILDER_STAGE,
            "check",
            "repair",
            "summary"
        ]
    );
    assert_eq!(graph["entry"], "build");
    // Panels are files: writes ask (an unattended task allows them), and
    // nothing can run a command.
    for (tool, policy) in [
        ("write_file", "ask"),
        ("edit_file", "ask"),
        ("shell", "deny"),
        ("bash", "deny"),
    ] {
        assert_eq!(graph["tool_permissions"][tool], policy, "{tool}");
    }
    let names: Vec<&str> = graph["inputs"]
        .as_array()
        .expect("inputs")
        .iter()
        .map(|input| input["name"].as_str().expect("a name"))
        .collect();
    assert_eq!(
        names,
        [
            "task", "project", "storage", "scope", "recipes", "briefs", "media", "autonomy"
        ]
    );
    // A builder carries the core of the format; the rest it reads on demand.
    let guide = &region(graph, "guide")["seed"]["literal"];
    assert_eq!(guide, &guide::panel_guide_core());

    let fan_out = &designer_stage(graph, "build")["mode"]["fan_out"];
    // Every key is one of FanOutDef's, in Leviath's spawn-request schema.
    let known = BTreeSet::from([
        "stage",
        "workers_available",
        "merge_stage",
        "results_region",
        "max_items",
        "max_workers",
        "on_worker_failure",
        "split_prompt",
        "max_attempts",
    ]);
    assert!(keys(fan_out).is_subset(&known), "{fan_out}");
    assert_eq!(fan_out["stage"], "build");
    assert_eq!(fan_out["merge_stage"], "check");
    assert_eq!(fan_out["max_items"], 6);
    assert_eq!(fan_out["on_worker_failure"], "continue");
    assert!(fan_out.get("max_workers").is_none(), "every panel at once");
    region(graph, fan_out["results_region"].as_str().expect("a region"));
    // One worker, a stage of this graph, with WorkerOption's keys.
    let workers = fan_out["workers_available"].as_array().expect("workers");
    assert_eq!(workers.len(), 1);
    assert_eq!(
        keys(&workers[0]),
        BTreeSet::from(["name", "stage", "use_for"])
    );
    assert_eq!(workers[0]["stage"], "plan_panel");
    let split = fan_out["split_prompt"].as_str().expect("a split prompt");
    let split = split.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        split.contains("exactly as `briefs` lists them")
            && split.contains("Copy them as they are")
            && split.contains("as a JSON array of objects (never a string)")
            && split.contains("each task names the file that holds its panel's whole brief"),
        "{split}"
    );

    // Each panel's worker plans it (the open part, on the skeleton's tools),
    // then either finishes it whole or fans its sections out to builders of
    // their own, which build_panel joins and finishes.
    let plan = designer_stage(graph, "plan_panel");
    assert_eq!(plan["allow_as_worker"], true);
    assert!(
        plan.get("require_output").is_none(),
        "it hands on, never answers"
    );
    for tool in ["write_file", "edit_file", "submit_output"] {
        assert!(!tools_of(plan).contains(&tool), "plan_panel offers {tool}");
    }
    let edges = graph["edges"].as_array().expect("edges");
    let from = |stage: &str| -> Vec<(String, String)> {
        edges
            .iter()
            .filter(|e| e["from"] == stage)
            .map(|e| {
                (
                    e["to"].as_str().unwrap_or("").to_string(),
                    e["when"].as_str().unwrap_or("").to_string(),
                )
            })
            .collect()
    };
    let pairs = |list: &[(&str, &str)]| -> Vec<(String, String)> {
        list.iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect()
    };
    assert_eq!(
        from("plan_panel"),
        pairs(&[
            ("build_sections", "llm_choice"),
            (PANEL_BUILDER_STAGE, "llm_choice"),
            (PANEL_BUILDER_STAGE, "error"),
            (PANEL_BUILDER_STAGE, "max_iterations")
        ])
    );
    let into_sections = edges
        .iter()
        .find(|e| e["to"] == "build_sections")
        .expect("an edge");
    assert_eq!(
        into_sections["gate"]["require_regions"],
        json!(["sections_plan"])
    );
    let sections = &designer_stage(graph, "build_sections")["mode"]["fan_out"];
    assert!(keys(sections).is_subset(&known), "{sections}");
    assert_eq!(sections["merge_stage"], PANEL_BUILDER_STAGE);
    assert_eq!(sections["workers_available"][0]["stage"], "build_section");
    region(
        graph,
        sections["results_region"].as_str().expect("a region"),
    );
    assert_eq!(
        from("build_sections"),
        pairs(&[(PANEL_BUILDER_STAGE, "error")])
    );
    let section = designer_stage(graph, "build_section");
    assert_eq!(section["allow_as_worker"], true);
    assert_eq!(section["require_output"], true);
    assert!(
        from("build_section").is_empty(),
        "a section's worker ends when it submits"
    );
    // Neither builder writes a panel's JSON: write_file reaches only the
    // panels' asset folders (and docs/, for the finisher).
    assert_eq!(
        section["write_paths"],
        json!([".polywright/panels/*/**", ".polywright/local/panels/*/**"])
    );
    let section_words = prompt_words(section);
    for phrase in [
        "passing \"panel\" and \"section\" every time",
        "never the panel's file",
        "PolyWright checks your section before it accepts it",
        "end your turn with a short reply and no tool call",
    ] {
        assert!(
            section_words.contains(phrase),
            "the section builder says {phrase:?}"
        );
    }
    let plan_words = prompt_words(plan);
    for phrase in [
        "You never write the panel's file",
        "polywright__panel_from_recipe",
        "polywright__panel_item_editor",
        "never wire those by hand",
        "call polywright__panel_sections once, last",
        "Then take the `sections` edge",
    ] {
        assert!(plan_words.contains(phrase), "the planner says {phrase:?}");
    }

    // The finisher may be run as a worker, must answer, and ends its own
    // run: no edge leaves it.
    let worker = designer_stage(graph, PANEL_BUILDER_STAGE);
    assert_eq!(worker["allow_as_worker"], true);
    assert_eq!(worker["require_output"], true);
    assert_eq!(worker["max_iterations"].as_u64(), Some(24));
    assert_eq!(
        worker["write_paths"],
        json!([
            "docs/**",
            ".polywright/panels/*/**",
            ".polywright/local/panels/*/**"
        ])
    );
    // Its reads land in `reading`, which is rewritten and so sorts after what
    // is stable: a read never changes what a cached request starts with.
    assert!(worker.get("hide").is_none());
    assert_eq!(
        worker["tool_routing"]["tool_regions"],
        json!({"read_file": "reading", "read_files": "reading"})
    );
    let tools = worker["tools"].as_array().expect("tools");
    assert!(
        tools.contains(&json!("context_read")),
        "it can read a region"
    );
    let regions = graph["layout"]["regions"].as_array().expect("regions");
    for name in [
        "reading",
        "checks",
        "recipes_read",
        "guides_read",
        "sections_plan",
        "section_reports",
    ] {
        let region = regions.iter().find(|region| region["name"] == name);
        assert_eq!(region.expect(name)["kind"], "clearable", "{name}");
    }
    // Only the builders carry the panel format; the summary starts afresh.
    for name in ["build", "check", "repair"] {
        assert_eq!(
            designer_stage(graph, name)["hide"],
            json!(["guide"]),
            "{name}"
        );
    }
    assert_eq!(terminal(graph)["hide"], json!(["guide", "reading"]));
    assert_eq!(terminal(graph)["reset"], json!(["conversation"]));
    let planner = &specialist(&catalog, PANEL_DESIGNER_ID).graph;
    assert_eq!(terminal(planner)["hide"], json!(["guide"]));
    let tools = tools_of(worker);
    for tool in ["write_file", "submit_output"] {
        assert!(tools.contains(&tool), "{tool}");
    }
    assert!(!tools.contains(&"edit_file"), "no hand edits of a panel");
    assert!(from(PANEL_BUILDER_STAGE).is_empty());
    let words = prompt_words(worker);
    for phrase in [
        "Call polywright__panel_assemble with your panel's id",
        "never by writing the panel's file",
        "Each change is checked before it is written",
        ".polywright/local/panel-check/last/<id>.md",
        "a submission PolyWright refused is in .polywright/local/panel-check/<id>.json",
        "never call context_read to see them again",
        "a reply counts once however many tools it calls",
        "polywright__read_guide",
        "Check it with polywright__check_panel, passing its id",
        "then using the panel as a user would. Its look is judged only when you submit",
        "Every error names its nodes and ports by id and says the patch",
        "fix it everywhere at once",
        "PolyWright repairs slips with one fix itself",
        "and check again until it says clean",
        "a refusal is its report",
        "The project may be any kind of work, not only code",
        "only when the project is software",
        "which item is open is the selection builtin's, never a script's",
        "Never write a selected-*.js or other script that picks an item",
        "with the open item as its target",
        "Never route an action through chat",
        "Write nothing outside docs/ and your panel's folder",
        "never under .polywright/pipeui/ or .polywright/local/pipeui/",
        "Once it is accepted you are done: end your turn with a short reply and no tool call",
    ] {
        assert!(words.contains(phrase), "the builder says {phrase:?}");
    }
    // A builder stopped a minute after its panel was in may have succeeded.
    let check = prompt_words(designer_stage(graph, "check"));
    assert!(check.contains("A builder reported as cancelled may still have succeeded"));
    assert!(check.contains("if refused.md doesn't list its panel, it succeeded"));
    // It reads what PolyWright refused, and sends back what to build again.
    for phrase in [
        ".polywright/local/panel-check/refused.md",
        "A refused panel was never added",
        "in `repairs`, to have it built again in the repair round",
        "in `failed`, to give it up",
        "Never call a refused panel missing",
    ] {
        assert!(check.contains(phrase), "the check says {phrase:?}");
    }
    // The answer is checked before PolyWright sees it, and refused back to
    // the builder with the reason.
    let output = &worker["output"];
    assert_eq!(output["on_validator_error"], "reject");
    let validator = output["validator"]["inline"]
        .as_str()
        .expect("an inline validator");
    assert!(validator.contains("fn validate(content)"), "{validator}");
    assert!(validator.contains("parse_json(content)"), "{validator}");
    assert!(validator.contains("panel.pipeui != ()"), "{validator}");
    // The repair round starts from the panel's file.
    let split = designer_stage(graph, "repair")["mode"]["fan_out"]["split_prompt"]
        .as_str()
        .expect("a split prompt");
    let split = split.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        split.contains("fix what is wrong in the panel's file") && split.contains("submit its id"),
        "{split}"
    );
    // The repair round: one more fan-out of builders, entered only with
    // something in `repairs`, ending at the summary.
    let repair = &designer_stage(graph, "repair")["mode"]["fan_out"];
    assert!(keys(repair).is_subset(&known), "{repair}");
    assert_eq!(repair["stage"], "repair");
    assert_eq!(repair["merge_stage"], "summary");
    assert_eq!(repair["workers_available"][0]["stage"], PANEL_BUILDER_STAGE);
    region(graph, repair["results_region"].as_str().expect("a region"));
    region(graph, "repairs");
    let into_repair: Vec<&Value> = edges.iter().filter(|e| e["to"] == "repair").collect();
    assert_eq!(into_repair.len(), 1);
    assert_eq!(into_repair[0]["from"], "check");
    assert_eq!(into_repair[0]["when"], "llm_choice");
    assert_eq!(
        into_repair[0]["gate"]["require_regions"],
        json!(["repairs"])
    );
    assert!(
        !edges
            .iter()
            .any(|e| e["from"] == "repair" && e["to"] != "summary")
    );
    let summary = prompt_words(terminal(graph));
    assert!(summary.contains("`repair_reports`"), "{summary}");
    // Its answer is the panel's id, title and description, its document
    // being in its file; the summary's is PanelsDesigned.
    assert_eq!(worker["output"]["format"], "json");
    assert_eq!(worker["output"]["schema"], panels::panel_built());
    assert_eq!(
        terminal(graph)["output"]["schema"],
        panels::panels_designed()
    );
    // Every working stage reports when it fails.
    for name in ["build", "check", "repair"] {
        assert!(
            edges
                .iter()
                .any(|e| e["from"] == name && e["when"] == "error" && e["to"] == "summary"),
            "{name} has an error edge"
        );
    }
    // Like every graph: inline, ASCII, models from every vendor, capped.
    let mut routing = graph.clone();
    for stage in routing["stages"].as_array_mut().expect("stages") {
        stage["output"]["schema"].take();
    }
    for object in objects(&routing) {
        assert!(!object.contains_key("file"), "names a file: {object:?}");
        assert!(!object.contains_key("provider"), "names a provider");
    }
    for text in strings(&routing) {
        assert!(text.is_ascii(), "ASCII only: {text}");
    }
    for input in graph["inputs"].as_array().expect("inputs") {
        region(graph, input["binds"][0]["region"].as_str().expect("bound"));
    }
    assert!(graph.get("compaction").is_none());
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
            .filter(|stage| stage["mode"] == "output" || stage["name"] == PANEL_BUILDER_STAGE)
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

#[test]
fn the_panel_builder_s_choices_fall_back_forward() {
    let catalog = catalog();
    let graph = &catalog.panel_builder.graph;
    let order = stage_order(graph);
    let at = |name: &str| order.iter().position(|n| *n == name).expect("a stage");
    for edge in graph["edges"].as_array().expect("edges") {
        let (from, to) = (
            edge["from"].as_str().expect("from"),
            edge["to"].as_str().expect("to"),
        );
        assert!(at(to) > at(from), "{from} -> {to} goes back");
    }
}

/// A builder's answer, as PolyWright reads it.
#[derive(Serialize, Deserialize)]
struct BuiltPanel {
    id: String,
    title: String,
    #[serde(default)]
    description: String,
}

#[test]
fn the_panel_designer_s_answers_match_their_types() {
    let built = output_spec("panel", panels::panel_built());
    holds::<BuiltPanel>(
        &built,
        "panel",
        json!({
            "id": "open-todos",
            "title": "Open todos",
            "description": "What is left to do"
        }),
    );
    // The document goes in the panel's file, never in the answer.
    let inline = json!({"id": "open-todos", "title": "Open todos", "pipeui": small_panel()});
    assert!(check(&panels::panel_built(), &inline, "inline").is_err());
    holds::<PanelsDesigned>(
        &output_spec("designed", panels::panels_designed()),
        "designed",
        json!({
            "panels": [{"id": "architecture", "title": "Architecture"}],
            "failed": [{"id": "tests", "why": "There are no tests yet."}],
            "notes": "The roadmap waits for docs/roadmap.json."
        }),
    );
    holds::<PanelsPlanned>(
        &output_spec("planned", panels::panels_planned()),
        "planned",
        json!({
            "panels": [{
                "id": "architecture",
                "title": "Architecture",
                "brief": "Write docs/architecture.md: the parts, and a flowchart.",
                "facts": "A todo app: index.html and app.js.",
                "recipe": "architecture"
            }],
            "notes": "No test panel: there are no tests yet."
        }),
    );
    let schema = panels::panels_designed();
    for (list, second) in [("panels", "title"), ("failed", "why")] {
        let item = &schema["properties"][list]["items"];
        assert_eq!(check(item, &json!({"id": "a", second: "b"}), list), Ok(()));
        assert!(check(item, &json!({"id": "a"}), list).is_err());
        assert!(check(item, &json!({"id": "a", second: "b", "x": 1}), list).is_err());
    }
    let brief = &panels::panels_planned()["properties"]["panels"]["items"];
    let planned = json!({"id": "a", "title": "A", "brief": "Do it"});
    assert_eq!(check(brief, &planned, "brief"), Ok(()));
    assert!(check(brief, &json!({"id": "a", "title": "A"}), "brief").is_err());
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
        &catalog.bug_filer,
        &catalog.project_explorer,
        &catalog.conflict_resolver,
        &catalog.panel_builder,
        &catalog.slice_planner,
        &catalog.job_deriver,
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
fn a_builder_carries_a_small_core_and_reads_the_rest_on_demand() {
    let whole = guide::panel_guide();
    let core = guide::panel_guide_core();
    // The core is a fifth of the whole or less: the builder's per-turn cost.
    assert!(
        core.len() * 5 < whole.len(),
        "{} of {}",
        core.len(),
        whole.len()
    );
    for phrase in [
        "# Panel format",
        "# Pipes and types",
        "## A panel's user flow",
        "## Layout",
        "- button: ",
        "polywright__read_guide",
        "- sinks: ",
    ] {
        assert!(core.contains(phrase), "the core says {phrase:?}");
    }
    assert!(!core.contains("An example (the json-table recipe)"));
    // Every heading of the whole guide is in the core or in a topic, so
    // nothing is lost by the split.
    let mut have = core.clone();
    for topic in [
        "example",
        "elements",
        "editors",
        "sources",
        "transforms",
        "commands",
        "sinks",
        "open-targets",
        "well-known-types",
        "items",
        "approvals",
        "opening",
        "live-views",
        "webviews",
        "recipes",
    ] {
        have.push_str(&guide::read_guide(topic).expect("a topic"));
    }
    for line in whole
        .lines()
        .filter(|l| l.starts_with("# ") || l.starts_with("## "))
    {
        assert!(have.contains(line), "lost {line:?}");
    }
    assert!(
        guide::read_guide("example")
            .expect("the example")
            .contains("\"pipeui\": 1")
    );
    // An element is read by its name, however it is spelled.
    let button = guide::read_guide("Button").expect("an element");
    assert!(button.contains("\n\n## button"), "{button}");
    // Builders read an element just before they add it, and wired by hand
    // every badge and button whose topic they read: one a part covers
    // starts with the part to call instead.
    assert!(
        button.starts_with("Built for you: A button that runs a command (the command block)"),
        "{button}"
    );
    for (element, part) in [
        (
            "badge",
            "{\"block\": \"agent_status\", \"replace\": \"<its id>\"",
        ),
        ("image", "\"media_preview\""),
        ("form", "polywright__panel_item_editor"),
        (
            "animation",
            "polywright__panel_item_editor with this editor",
        ),
        ("log", "\"log\": true"),
    ] {
        let topic = guide::read_guide(element).expect("an element");
        assert!(topic.starts_with("Built for you: "), "{topic}");
        assert!(topic.contains(part), "{element}: {topic}");
    }
    let text = guide::read_guide("text").expect("an element");
    assert!(text.starts_with("## text"), "no part makes a text: {text}");
    let items = guide::read_guide("items").expect("a topic");
    assert!(
        items.contains("polywright__panel_item_editor for each kind a panel lists or edits"),
        "{items}"
    );
    assert!(
        guide::read_guide("live_view")
            .expect("an element")
            .starts_with("## live_view")
    );
    let error = guide::read_guide("nonsense").expect_err("no such topic");
    assert!(error.contains("The topics are: example, elements"));
    assert!(error.contains("button"));
}

#[test]
fn the_model_tools_go_on_the_creator_s_study_plan_and_review_stages() {
    use crate::model_tools::{
        CHECK_DESIGN, DESIGN_STAGE, FIND_MODELS, MODEL_SERVER, MODEL_STAGES, REGISTER_MIME_TYPE,
        SUBMISSION, model_tool_name, tool_specs, with_model_tools,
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
    // Every design the creator submits is checked by PolyWright first.
    let validator = model_tool_name(CHECK_DESIGN);
    assert_eq!(graph["tool_permissions"][&validator], "allow");
    let stages = graph["stages"].as_array().unwrap();
    let design = stages
        .iter()
        .find(|stage| stage["name"] == DESIGN_STAGE)
        .unwrap();
    assert_eq!(
        design["output"]["validator_tool"],
        json!({"tool": "polywright__check_design", "content_arg": SUBMISSION})
    );
    assert_eq!(design["tools"], json!(["submit_output", validator]));
    // Its format is a label Leviath doesn't parse: a definition followed by
    // a stray brace or a fence reaches the check, which reads its first
    // whole JSON value, instead of being refused as "not valid json".
    let format = design["output"]["format"].as_str().unwrap();
    assert_eq!(format, "JSON object");
    assert_ne!(format.trim().to_ascii_lowercase(), "json");
    for stage in stages.iter().filter(|stage| stage["name"] != DESIGN_STAGE) {
        assert_eq!(stage["output"].get("validator_tool"), None);
    }
    assert_eq!(
        graph["mcp_servers"],
        json!([{"name": MODEL_SERVER, "command": "/bin/polywright", "args": args}])
    );
    // A server already declared stays beside it.
    with_model_tools(&mut graph, std::path::Path::new("/bin/other"), &[]);
    assert_eq!(graph["mcp_servers"].as_array().unwrap().len(), 2);
    let specs: Vec<Value> = tool_specs();
    assert_eq!(specs[0]["name"], FIND_MODELS);
    assert_eq!(specs[1]["name"], REGISTER_MIME_TYPE);
    assert_eq!(specs[2]["name"], CHECK_DESIGN);
    assert_eq!(specs[2]["inputSchema"]["required"], json!([SUBMISSION]));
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
    assert!(study.contains("\"user_confirmed\": true"));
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
