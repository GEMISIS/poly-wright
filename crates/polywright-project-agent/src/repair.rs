//! Repairing an agent creator's design in code, before anything is checked
//! or shown: what a model writes loosely is made exact here, so a design
//! never fails on what PolyWright can work out itself.
//!
//! - **Region shapes** ([`region_shapes`]): a history or window region
//!   written flat (`"kind": "compact_history", "source": "files"`) is folded
//!   into the kind table Leviath reads.
//! - **Kind regions** ([`kind_regions`]): each kind the agent consumes
//!   whose slots take media gets a region named after it, taking those
//!   types, which is where a dispatch puts its items' files
//!   ([`crate::items::region_for`]).
//! - **Stage needs** ([`stage_needs`]): what each stage reads (the types
//!   of the regions it sees) and writes (what its output routes and
//!   declares), which the resolver picks its model by.
//! - **Media stages** ([`media_stages`]): a stage that makes media prompts
//!   its model from the `brief` alone, hides every input PolyWright
//!   declares, and is entered only through a gated edge, so a planning stage
//!   that failed never renders from nothing.
//! - **Routes by kind** ([`route_by_kind`]): media stages for different
//!   kinds designed one after another branch from their planning stage by
//!   the task instead, so a task for one kind never makes another's: each
//!   stage's kind is the one its declaration names.
//! - **Purposes** ([`declared_purposes`]): what each stage's output is for,
//!   as the design declares it in its `stages` ([`stage_problems`] holds
//!   each declaration to what the graph makes), which the resolver picks
//!   its model by. An agent saved before stages were declared keeps the
//!   purposes its saved needs give its types ([`stage_needs_for`]); nothing
//!   is read from a stage's words.

use leviath_core::mime::MimeRegistry;
use leviath_runtime::spec::graph::RegionKind;
use polywright_core::capability::resolve::StageNeed;
use polywright_core::capability::{ContentNeed, Direction, overlaps};
use polywright_core::kind::{KindCatalog, KindRef};
use polywright_core::specialist::{
    ProjectSpecialist, Purpose, StageDecl, StageRole, needs_a_model,
};
use serde_json::{Map, Value, json};

use crate::regions::DECLARED_INPUTS;

mod needs;
mod routes;
mod wiring;

pub(crate) use needs::own_needs;
pub(crate) use wiring::{check_made, check_part, data_kinds, wiring};

/// The fields a region table takes, beside its kind; anything else written
/// beside a kind word belongs inside the kind.
const REGION_FIELDS: [&str; 13] = [
    "name",
    "kind",
    "budget",
    "compact_at",
    "description",
    "describe_in_prompt",
    "required",
    "required_message",
    "summarizable",
    "admission",
    "volatility",
    "seed",
    "accepts",
];

/// The window settings a sliding window keeps under `eviction`.
const EVICTION_FIELDS: [&str; 1] = ["bulk"];

/// The kind a region written without one gets: it holds what is put in it.
const DEFAULT_REGION_KIND: &str = "pinned";

/// The fields every region needs that have no safe default.
const REQUIRED_REGION_FIELDS: [(&str, &str); 1] =
    [("name", "\"name\": \"<a short snake_case name>\"")];

/// The smallest complete workflow and the largest graph an agent design
/// may submit. Repeated work belongs in loops or fan-out, not one stage per
/// file or frame.
pub(crate) const MIN_WORKFLOW_STAGES: usize = 2;
pub(crate) const MAX_WORKFLOW_STAGES: usize = 5;

/// The budget a kind region added here gets.
pub(crate) const KIND_REGION_BUDGET: &str = "5%";

/// Fold a region's settings written beside its kind word into the kind
/// table, as Leviath reads them: `{"kind": "sliding_window", "max_items":
/// 40, "bulk": 20}` becomes `{"kind": {"kind": "sliding_window",
/// "max_items": 40, "eviction": {"bulk": 20}}}`.
pub(crate) fn region_shapes(graph: &mut Value) {
    shape_layout(graph.get_mut("layout"));
    let stages = graph.get_mut("stages").and_then(Value::as_array_mut);
    for stage in stages.into_iter().flatten() {
        shape_layout(stage.get_mut("layout"));
    }
}

/// The field that sizes each kind that has one.
const SIZE_FIELDS: [(&str, &str); 3] = [
    ("sliding_window", "max_items"),
    ("keyed", "max_entries"),
    ("compacting", "threshold_tokens"),
];

/// The other names a model gives a kind's size setting.
const SIZE_ALIASES: [&str; 11] = [
    "max",
    "limit",
    "size",
    "count",
    "capacity",
    "window",
    "max_size",
    "threshold",
    "tokens",
    "max_tokens",
    "max_count",
];

/// How many items a sliding window written without `max_items` keeps: the
/// agent creator's own conversation window.
pub(crate) const WINDOW_ITEMS: u64 = 40;

/// The most fixes made to one region kind table.
const MOST_FIELD_FIXES: usize = 8;

/// Fix the kind tables of the graph's regions that Leviath would reject for
/// a field it does not know: a known alias is renamed to the field Leviath
/// expects (`max` to `max_items`), any other key is dropped, and a sliding
/// window without `max_items` keeps [`WINDOW_ITEMS`]. Says what it changed,
/// one note per change, by the region's name.
pub(crate) fn kind_fields(graph: &mut Value) -> Vec<(String, String)> {
    let mut notes = kind_fields_in(graph.get_mut("layout"));
    let stages = graph.get_mut("stages").and_then(Value::as_array_mut);
    for stage in stages.into_iter().flatten() {
        notes.extend(kind_fields_in(stage.get_mut("layout")));
    }
    notes
}

/// [`kind_fields`] for one layout.
fn kind_fields_in(layout: Option<&mut Value>) -> Vec<(String, String)> {
    let regions = layout
        .and_then(|layout| layout.get_mut("regions"))
        .and_then(Value::as_array_mut);
    let mut notes = Vec::new();
    for region in regions.into_iter().flatten() {
        let name = region
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("unnamed")
            .to_string();
        let table = region.get_mut("kind").and_then(Value::as_object_mut);
        for note in table.map(fix_kind_fields).into_iter().flatten() {
            notes.push((name.clone(), note));
        }
    }
    notes
}

/// [`kind_fields`] for one region's kind `table`.
fn fix_kind_fields(table: &mut Map<String, Value>) -> Vec<String> {
    let mut notes = Vec::new();
    for _ in 0..MOST_FIELD_FIXES {
        let value = Value::Object(table.clone());
        let Err(error) = serde_json::from_value::<RegionKind>(value) else {
            break;
        };
        let error = error.to_string();
        if error.contains("needs `max_items`") {
            table.insert("max_items".to_string(), json!(WINDOW_ITEMS));
            notes.push(format!(
                "Gave the window `max_items` = {WINDOW_ITEMS}, which it needs and lacked."
            ));
            continue;
        }
        let unknown = unknown_field(&error)
            .and_then(|field| table.remove(&field).map(|value| (value, field)));
        let Some((value, field)) = unknown else {
            break;
        };
        let size = SIZE_FIELDS
            .iter()
            .find(|(word, _)| table.get("kind").and_then(Value::as_str) == Some(*word))
            .map(|(_, size)| *size);
        let renamed = size
            .filter(|size| SIZE_ALIASES.contains(&field.as_str()) && !table.contains_key(*size));
        notes.push(match renamed {
            Some(target) => {
                table.insert(target.to_string(), value);
                format!("Renamed the kind's `{field}` to `{target}`, the field Leviath reads.")
            }
            None => format!("Dropped the kind's unknown field `{field}`."),
        });
    }
    notes
}

/// The field, from serde's "unknown field `x`, expected one of ...".
fn unknown_field(error: &str) -> Option<String> {
    let rest = error.split_once("unknown field `")?.1;
    rest.split_once('`').map(|(field, _)| field.to_string())
}

/// What is missing from regions that cannot be defaulted, each told by its
/// JSON pointer and the region's name, so the creator's retry can fix it.
pub(crate) fn region_problems(graph: &Value) -> Vec<String> {
    let mut problems = Vec::new();
    let mut check = |at: String, layout: Option<&Value>| {
        let regions = layout
            .and_then(|layout| layout.get("regions"))
            .and_then(Value::as_array);
        for (index, region) in regions.into_iter().flatten().enumerate() {
            let name = region
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("unnamed");
            for (field, fix) in REQUIRED_REGION_FIELDS {
                if region.get(field).is_none() {
                    problems.push(format!(
                        "{at}.regions[{index}] ({name}) has no `{field}`: add {fix}"
                    ));
                }
            }
        }
    };
    check("layout".to_string(), graph.get("layout"));
    let stages = graph.get("stages").and_then(Value::as_array);
    for (index, stage) in stages.into_iter().flatten().enumerate() {
        check(format!("stages[{index}].layout"), stage.get("layout"));
    }
    problems
}

/// Structural review of the workflow before Leviath validates or the user
/// accepts it. Workflows may hand off results at multiple points (for example,
/// one result per fan-out worker), but every output handoff must be callable
/// and every stage must be able to reach an output stage.
pub(crate) fn workflow_problems(graph: &Value) -> Vec<String> {
    let stages = graph["stages"].as_array().map_or(&[][..], Vec::as_slice);
    let mut problems = Vec::new();
    if stages.len() < MIN_WORKFLOW_STAGES || stages.len() > MAX_WORKFLOW_STAGES {
        problems.push(format!(
            "graph.stages has {} stages; use {MIN_WORKFLOW_STAGES}–{MAX_WORKFLOW_STAGES} workflow stages, grouping repeated work in loops or fan-out",
            stages.len()
        ));
    }

    let output_stages: Vec<&Value> = stages
        .iter()
        .filter(|stage| stage["mode"] == "output" || stage["require_output"] == true)
        .collect();
    let submit_stages: Vec<&Value> = stages
        .iter()
        .filter(|stage| {
            strings(stage.get("tools"))
                .iter()
                .any(|tool| tool == "submit_output")
        })
        .collect();
    if output_stages.is_empty() {
        problems.push(format!(
            "graph must have at least one output stage; found {}",
            output_stages.len()
        ));
    }
    if submit_stages.is_empty() {
        problems.push(format!(
            "at least one stage must be able to call submit_output; found {}",
            submit_stages.len()
        ));
    }
    if output_stages.is_empty() {
        return problems;
    }
    let edges = graph["edges"].as_array().map_or(&[][..], Vec::as_slice);
    for output in &output_stages {
        let name = output["name"].as_str().unwrap_or("unnamed");
        if output["mode"] != "output" {
            problems.push(format!("output stage '{name}' must set mode = \"output\""));
        }
        if output["require_output"] != true {
            problems.push(format!("output stage '{name}' must require its output"));
        }
        if !strings(output.get("tools"))
            .iter()
            .any(|tool| tool == "submit_output")
        {
            problems.push(format!("output stage '{name}' must include submit_output"));
        }
        if output["allow_complete"] != true {
            problems.push(format!(
                "output stage '{name}' must allow completion after submit_output"
            ));
        }
    }
    for stage in &submit_stages {
        let name = stage["name"].as_str().unwrap_or("unnamed");
        if stage["mode"] != "output"
            || stage["require_output"] != true
            || stage["allow_complete"] != true
        {
            problems.push(format!("stage '{name}' can call submit_output but does not declare a required, completable output"));
        }
    }
    let entry = graph["entry"].as_str().unwrap_or_default();
    if entry.is_empty() {
        problems.push("graph.entry must name the workflow's first stage".to_string());
        return problems;
    }

    let mut forward = std::collections::HashSet::from([entry.to_string()]);
    let mut queue = std::collections::VecDeque::from([entry.to_string()]);
    while let Some(from) = queue.pop_front() {
        for to in edges
            .iter()
            .filter(|edge| edge["from"] == from)
            .filter_map(|edge| edge["to"].as_str())
        {
            if forward.insert(to.to_string()) {
                queue.push_back(to.to_string());
            }
        }
    }

    let output_names: std::collections::HashSet<String> = output_stages
        .iter()
        .filter_map(|stage| stage["name"].as_str().map(str::to_string))
        .collect();
    let mut reaches_output = output_names.clone();
    let mut queue = std::collections::VecDeque::from_iter(output_names);
    while let Some(to) = queue.pop_front() {
        for from in edges
            .iter()
            .filter(|edge| edge["to"] == to)
            .filter_map(|edge| edge["from"].as_str())
        {
            if reaches_output.insert(from.to_string()) {
                queue.push_back(from.to_string());
            }
        }
    }

    for stage in stages {
        let name = stage["name"].as_str().unwrap_or("unnamed");
        if !forward.contains(name) {
            problems.push(format!("stage '{name}' is not reachable from graph.entry"));
        }
        if !reaches_output.contains(name) {
            problems.push(format!("stage '{name}' has no route to an output stage"));
        }
    }
    problems
}

/// [`region_shapes`] for one layout.
fn shape_layout(layout: Option<&mut Value>) {
    let regions = layout
        .and_then(|layout| layout.get_mut("regions"))
        .and_then(Value::as_array_mut);
    for region in regions
        .into_iter()
        .flatten()
        .filter_map(Value::as_object_mut)
    {
        shape(region);
    }
}

/// [`region_shapes`] for one region. A kind table with an eviction setting
/// written straight in it (`{"kind": "sliding_window", "bulk": 5}`) has it
/// moved under `eviction` too.
fn shape(region: &mut Map<String, Value>) {
    region
        .entry("kind")
        .or_insert_with(|| json!(DEFAULT_REGION_KIND));
    if let Some(table) = region.get_mut("kind").and_then(Value::as_object_mut) {
        evictions_in(table);
    }
    let Some(word) = region
        .get("kind")
        .and_then(Value::as_str)
        .map(str::to_string)
    else {
        return;
    };
    let loose: Vec<String> = region
        .keys()
        .filter(|key| !REGION_FIELDS.contains(&key.as_str()))
        .cloned()
        .collect();
    if loose.is_empty() {
        return;
    }
    let mut kind = Map::new();
    kind.insert("kind".to_string(), json!(word));
    let mut eviction = Map::new();
    for key in loose {
        let value = region.remove(&key).unwrap_or_default();
        match EVICTION_FIELDS.contains(&key.as_str()) {
            true => eviction.insert(key, value),
            false => kind.insert(key, value),
        };
    }
    if !eviction.is_empty() {
        kind.insert("eviction".to_string(), Value::Object(eviction));
    }
    region.insert("kind".to_string(), Value::Object(kind));
}

/// Move the eviction settings written straight in the kind table `table`
/// under its `eviction`, beside any already there.
fn evictions_in(table: &mut Map<String, Value>) {
    for key in EVICTION_FIELDS {
        let Some(value) = table.remove(key) else {
            continue;
        };
        let eviction = table
            .entry("eviction")
            .or_insert_with(|| Value::Object(Map::new()));
        match eviction.as_object_mut() {
            Some(eviction) => {
                eviction.entry(key).or_insert(value);
            }
            None => *eviction = json!({ key: value }),
        }
    }
}

/// The media types of `kind`'s slots in `catalog`: those a model has to
/// read or write, each once.
pub(crate) fn media_types(
    kind: &KindRef,
    catalog: &KindCatalog,
    registry: &MimeRegistry,
) -> Vec<String> {
    let mut types: Vec<String> = Vec::new();
    for slot in kind.slots(catalog) {
        for pattern in &slot.accepts {
            if needs_a_model(pattern, registry) && !types.contains(pattern) {
                types.push(pattern.clone());
            }
        }
    }
    types
}

/// Give each kind in `consumes` whose slots take media a region named after
/// it that takes those types, where a dispatch puts its items' files: a
/// region of that name without `accepts` gets them. Returns why, for each
/// region added or changed: the reason the design's record keeps.
pub(crate) fn kind_regions(
    graph: &mut Value,
    consumes: &[KindRef],
    catalog: &KindCatalog,
    registry: &MimeRegistry,
) -> Vec<(String, String)> {
    let mut done = Vec::new();
    for kind in consumes {
        let types = media_types(kind, catalog, registry);
        if types.is_empty() {
            continue;
        }
        let name = kind.kind.as_str();
        let Some(regions) = graph
            .get_mut("layout")
            .and_then(|layout| layout.get_mut("regions"))
            .and_then(Value::as_array_mut)
        else {
            continue;
        };
        match regions.iter_mut().find(|region| region["name"] == name) {
            Some(region) if region.get("accepts").is_some() => {}
            Some(region) => {
                region["accepts"] = json!(types);
                let why = format!(
                    "PolyWright made it take {}: the files of the {name} items a task works on \
                     land here.",
                    types.join(", ")
                );
                done.push((name.to_string(), why));
            }
            None => {
                regions.push(json!({
                    "name": name,
                    "kind": "pinned",
                    "budget": KIND_REGION_BUDGET,
                    "volatility": "stable",
                    "accepts": types,
                }));
                let why = format!(
                    "PolyWright added it for the {name} items a task works on: their {} files \
                     land here, pinned so the agent sees them whole.",
                    types.join(", ")
                );
                done.push((name.to_string(), why));
            }
        }
    }
    done
}

/// Give `graph` a text input `name` bound to a pinned region of its own
/// (`description` says what it holds, `budget` is the region's share), when
/// it has neither: a project agent hears what every built-in one does.
/// Whether it was added.
pub(crate) fn text_input(graph: &mut Value, name: &str, description: &str, budget: &str) -> bool {
    let named = |list: &Value| {
        list.as_array()
            .is_some_and(|items| items.iter().any(|item| item["name"] == name))
    };
    if named(&graph["inputs"]) || named(&graph["layout"]["regions"]) {
        return false;
    }
    let regions = graph
        .get_mut("layout")
        .and_then(|layout| layout.get_mut("regions"))
        .and_then(Value::as_array_mut);
    let Some(regions) = regions else {
        return false;
    };
    regions.push(json!({"name": name, "kind": "pinned", "budget": budget, "volatility": "stable"}));
    let input = json!({
        "name": name,
        "type": {"kind": "text", "multiline": true},
        "description": description,
        "binds": [{"region": name}],
    });
    match graph.get_mut("inputs").and_then(Value::as_array_mut) {
        Some(inputs) => inputs.push(input),
        None => graph["inputs"] = json!([input]),
    }
    true
}

/// The strings of `value`'s array, or none.
fn strings(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect()
}

/// Push `item` onto `list` unless it is there.
pub(crate) fn push_new(list: &mut Vec<String>, item: String) {
    if !list.contains(&item) {
        list.push(item);
    }
}

/// Whether `stage`'s model is given the region `name`: one it does not
/// hide, and, when its prompt is made of named regions (`prompt_regions`,
/// as a media stage's is of its brief), one of those. A media model's
/// prompt is only those regions, so the rest are nothing it reads.
fn shown(stage: &Value, name: &str) -> bool {
    let prompted = strings(stage.get("prompt_regions"));
    !strings(stage.get("hide")).iter().any(|hide| hide == name)
        && (prompted.is_empty() || prompted.iter().any(|region| region == name))
}

/// What each stage of `graph` needs its model to handle beyond text: the
/// media types of the regions it is given ([`shown`]: its own layout's or
/// the graph's, less what it hides, only its prompt's when it names them,
/// and none of one that takes whatever comes, [`needs::catch_all`]), and of
/// what it routes and declares as output.
pub(crate) fn stage_needs(graph: &Value, registry: &MimeRegistry) -> Vec<StageNeed> {
    let media = |pattern: &str| needs_a_model(pattern, registry);
    let stages = graph["stages"].as_array().into_iter().flatten();
    stages
        .map(|stage| {
            let layout = match stage["layout"]["regions"].is_array() {
                true => &stage["layout"],
                false => &graph["layout"],
            };
            let output_targets: Vec<(&str, &str)> = stage["output_routing"]
                .as_object()
                .into_iter()
                .flatten()
                .filter_map(|(mime, region)| region.as_str().map(|region| (mime.as_str(), region)))
                .collect();
            let mut reads = Vec::new();
            let seen = layout["regions"].as_array().into_iter().flatten();
            for region in seen.filter(|region| {
                region["name"].as_str().is_none_or(|name| {
                    shown(stage, name)
                        && !output_targets.iter().any(|(mime, target)| {
                            *target == name
                                && strings(region.get("accepts"))
                                    .iter()
                                    .any(|accepts| overlaps(mime, accepts))
                        })
                })
            }) {
                for pattern in needs::region_media(region, registry) {
                    push_new(&mut reads, pattern);
                }
            }
            let mut writes = Vec::new();
            let routed = stage["output_routing"].as_object().into_iter().flatten();
            for (pattern, _) in routed {
                if media(pattern) {
                    push_new(&mut writes, pattern.clone());
                }
            }
            let declared = stage["output"]["artifacts"]
                .as_array()
                .into_iter()
                .flatten();
            for artifact in declared {
                let pattern = artifact["mime_type"].as_str().unwrap_or_default();
                if media(pattern) {
                    push_new(&mut writes, pattern.to_string());
                }
            }
            // `submit_output` is a model tool call too. Excluding it made a
            // text-only final stage look tool-free, so routing could pin a
            // model that cannot make the call needed to finish the run.
            let tools = !strings(stage.get("tools")).is_empty();
            StageNeed {
                purpose: None,
                stage: stage["name"].as_str().unwrap_or_default().to_string(),
                reads,
                writes,
                tools,
                clarity: Default::default(),
            }
        })
        .collect()
}

/// Stage requirements from the blueprint's graph. A declared input need is
/// attached only to stages whose visible regions accept that type by name
/// or family; it never becomes an implicit requirement of every tool-using
/// stage, a region that takes whatever comes ([`needs::catch_all`]) attaches
/// nothing, and one that `registry` says is text ([`needs_a_model`]) is
/// never attached.
pub(crate) fn stage_needs_with(
    graph: &Value,
    registry: &MimeRegistry,
    declared: &[ContentNeed],
) -> Vec<StageNeed> {
    let mut needs = stage_needs(graph, registry);
    let stages = graph["stages"].as_array().into_iter().flatten();
    for (need, stage) in needs.iter_mut().zip(stages) {
        let layout = match stage["layout"]["regions"].is_array() {
            true => &stage["layout"],
            false => &graph["layout"],
        };
        let targets = stage["output_routing"]
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(mime, region)| region.as_str().map(|region| (mime.as_str(), region)))
            .collect::<Vec<_>>();
        for want in declared
            .iter()
            .filter(|want| want.direction == Direction::Read && needs_a_model(&want.mime, registry))
        {
            let visible = layout["regions"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|region| {
                    let Some(name) = region["name"].as_str() else {
                        return false;
                    };
                    shown(stage, name)
                        && !targets
                            .iter()
                            .any(|(mime, target)| *target == name && overlaps(mime, &want.mime))
                        && needs::region_media(region, registry)
                            .iter()
                            .any(|accepts| overlaps(accepts, &want.mime))
                });
            if visible {
                push_new(&mut need.reads, want.mime.clone());
            }
        }
    }
    needs
}

/// The region a media stage's prompt comes from.
const BRIEF: &str = "brief";

/// The regions `stage` sees: its own layout's, else the graph's.
fn visible_regions(graph: &Value, stage: &Value) -> Vec<String> {
    let layout = match stage["layout"]["regions"].is_array() {
        true => &stage["layout"],
        false => &graph["layout"],
    };
    let named = layout["regions"].as_array().into_iter().flatten();
    named
        .filter_map(|region| region["name"].as_str())
        .map(str::to_string)
        .collect()
}

/// Hold every stage that makes media to its brief. Whether anything
/// changed.
///
/// - Its model's prompt is made of the regions that carry its brief
///   ([`brief_regions`]: `brief` when it sees one, else what the stages
///   that lead into it write) when it names none it sees: without it
///   Leviath joins every visible region into the prompt, and what
///   PolyWright declares on every agent (`items`, `media`, `drawing`) turns
///   each picture into the same generic one. Prompt regions none of which
///   it sees are replaced the same way.
/// - Each input PolyWright declares that it sees is added to its `hide`.
/// - Every edge into it that follows a planning stage's failure (`error`
///   or `dead_end`) is dropped, and the plain edge into it, when it has no
///   gate, is gated on the brief.
/// - An edge into it at the planning stage's limit (`max_iterations` or
///   `stuck`) is kept, ungated: PolyWright seeds the brief at launch, so a
///   planner cut off before writing it still hands the media stage a brief.
///   A planner gated into it with no such edge gets one
///   ([`crate::brief::fall_back`]).
pub(crate) fn media_stages(graph: &mut Value, registry: &MimeRegistry) -> bool {
    let makers: Vec<usize> = stage_needs(graph, registry)
        .iter()
        .enumerate()
        .filter(|(_, need)| !need.writes.is_empty())
        .map(|(at, _)| at)
        .collect();
    let carriers: Vec<Vec<String>> = makers.iter().map(|&at| brief_regions(graph, at)).collect();
    let mut changed = false;
    let mut briefed: Vec<String> = Vec::new();
    let mut names: Vec<String> = Vec::new();
    for (&at, carried) in makers.iter().zip(carriers) {
        let present = visible_regions(graph, &graph["stages"][at]);
        let stage = &mut graph["stages"][at];
        let name = stage["name"].as_str().unwrap_or_default().to_string();
        let hidden = strings(stage.get("hide"));
        let hide: Vec<&str> = DECLARED_INPUTS
            .iter()
            .copied()
            .filter(|input| present.iter().any(|seen| seen == input))
            .filter(|input| !hidden.iter().any(|known| known == input))
            .collect();
        if !hide.is_empty() {
            let mut all = hidden;
            all.extend(hide.iter().map(|input| input.to_string()));
            stage["hide"] = json!(all);
            changed = true;
        }
        let named = strings(stage.get("prompt_regions"));
        let prompt = match named.iter().any(|region| present.contains(region)) {
            true => named.clone(),
            false => carried,
        };
        if prompt != named {
            match (prompt.is_empty(), stage.as_object_mut()) {
                (true, Some(table)) => drop(table.remove("prompt_regions")),
                _ => stage["prompt_regions"] = json!(prompt),
            }
            changed = true;
        }
        if present.iter().any(|seen| seen == BRIEF) {
            briefed.push(name.clone());
        }
        names.push(name);
    }
    changed |= gate_edges(graph, &names, &briefed);
    let gated = crate::brief::gated(graph);
    changed | crate::brief::fall_back(graph, &gated)
}

/// Branch `graph` by the task where one of its media stages leads straight
/// on to another making a different one of `produces`'s kinds of
/// `catalog`, each stage's kind the one its declaration in `stages` names
/// ([`routes`]); a line for each branch made.
pub(crate) fn route_by_kind(
    graph: &mut Value,
    stages: &[StageDecl],
    (produces, catalog): (&[KindRef], &KindCatalog),
) -> Vec<String> {
    routes::route_by_kind(graph, stages, (produces, catalog))
}

/// The regions that carry the brief of the stage at `at` in `graph`, of
/// those it sees, in its layout's order: `brief` when it sees one; else the
/// regions the stages with an edge into it write (`context_write` and
/// `context_append` route there) and the regions those edges' gates wait
/// for, never one PolyWright declares on every agent nor the one made media
/// lands in.
fn brief_regions(graph: &Value, at: usize) -> Vec<String> {
    let stage = &graph["stages"][at];
    let present = visible_regions(graph, stage);
    if present.iter().any(|seen| seen == BRIEF) {
        return vec![BRIEF.to_string()];
    }
    let name = &stage["name"];
    let edges = graph["edges"].as_array().into_iter().flatten();
    let into: Vec<&Value> = edges
        .filter(|edge| edge["to"] == *name && edge["from"] != *name)
        .collect();
    let mut written: Vec<String> = Vec::new();
    for edge in &into {
        let gate = &edge["gate"];
        let updated = gate["require_region_updated"].as_str().map(str::to_string);
        written.extend(updated);
        written.extend(strings(gate.get("require_regions")));
        let stages = graph["stages"].as_array().into_iter().flatten();
        let from = stages.filter(|other| other["name"] == edge["from"]);
        for other in from {
            let routes = &other["tool_routing"]["tool_regions"];
            for tool in ["context_write", "context_append"] {
                written.extend(routes[tool].as_str().map(str::to_string));
            }
        }
    }
    present
        .into_iter()
        .filter(|region| written.contains(region))
        .filter(|region| !DECLARED_INPUTS.contains(&region.as_str()))
        .filter(|region| region != polywright_core::task::MADE_REGION)
        .collect()
}

/// The outcomes an edge into a media stage may not follow: a planning stage
/// that errored or reached a dead end has nothing to hand on.
const FAILURES: [&str; 2] = ["error", "dead_end"];

/// The outcomes of a planning stage that stopped at its limit: the media
/// stage still renders, from the brief PolyWright seeded, so their edges
/// are kept and never gated.
const LIMITS: [&str; 2] = ["max_iterations", "stuck"];

/// Gate the edges into the media stages `names` on the brief, where the
/// stage in `briefed` has one; the edges that follow a failure of the stage
/// before it are dropped, and those taken at its limit kept as they are.
/// Whether anything changed.
///
/// An edge is dropped only while its source keeps another way out and its
/// target another way in; otherwise it stays, gated like the rest.
fn gate_edges(graph: &mut Value, names: &[String], briefed: &[String]) -> bool {
    let Some(edges) = graph.get_mut("edges").and_then(Value::as_array_mut) else {
        return false;
    };
    let into = |edge: &Value, among: &[String]| {
        let target = edge["to"].as_str().unwrap_or_default();
        edge["from"] != edge["to"] && among.iter().any(|name| name == target)
    };
    let failure = |edge: &Value| {
        edge["when"]
            .as_str()
            .is_some_and(|when| FAILURES.contains(&when))
    };
    let limit = |edge: &Value| {
        edge["when"]
            .as_str()
            .is_some_and(|when| LIMITS.contains(&when))
    };
    let mut changed = false;
    for at in (0..edges.len()).rev() {
        let edge = &edges[at];
        if !(into(edge, names) && failure(edge) && edge.get("gate").is_none()) {
            continue;
        }
        let out = edges.iter().enumerate().any(|(other, edge)| {
            other != at && edge["from"] == edges[at]["from"] && edge["from"] != edge["to"]
        });
        let inn = edges.iter().enumerate().any(|(other, edge)| {
            other != at && edge["to"] == edges[at]["to"] && edge["from"] != edge["to"]
        });
        if out && inn {
            edges.remove(at);
            changed = true;
        }
    }
    for edge in edges
        .iter_mut()
        .filter(|edge| into(edge, briefed) && !limit(edge) && edge.get("gate").is_none())
    {
        edge["gate"] = json!({
            "require_regions": [BRIEF],
            "message": "Write the brief (context_write to brief) before making the media.",
        });
        changed = true;
    }
    changed
}

/// The needs `kinds`' slots say: one write need per media type of a slot
/// that says what its media is for.
pub(crate) fn slot_purposes(
    kinds: &[KindRef],
    catalog: &KindCatalog,
    registry: &MimeRegistry,
) -> Vec<ContentNeed> {
    let mut found = Vec::new();
    for kind in kinds {
        for slot in kind.slots(catalog) {
            let Some(purpose) = &slot.purpose else {
                continue;
            };
            for pattern in slot.accepts.iter().filter(|p| needs_a_model(p, registry)) {
                found.push(ContentNeed {
                    mime: pattern.clone(),
                    direction: Direction::Write,
                    why: format!("it makes a {}'s {}", kind.kind, slot.name),
                    purpose: Some(purpose.clone()),
                });
            }
        }
    }
    found
}

/// The names of `graph`'s stages, in order.
pub(crate) fn stage_names(graph: &Value) -> Vec<String> {
    let stages = graph["stages"].as_array().into_iter().flatten();
    stages
        .filter_map(|stage| stage["name"].as_str().map(str::to_string))
        .collect()
}

/// Keep the declarations `stages` true to `graph` after its wiring
/// repairs, whose stages were `before`: a stage the repairs dropped loses
/// its declaration, and the report stage they added gets one. A design
/// that declares nothing is left so, for its check to refuse.
pub(crate) fn follow_wiring(before: &[String], graph: &Value, stages: &mut Vec<StageDecl>) {
    if stages.is_empty() {
        return;
    }
    let after = stage_names(graph);
    stages.retain(|decl| !before.contains(&decl.name) || after.contains(&decl.name));
    for added in after.iter().filter(|name| !before.contains(name)) {
        stages.push(StageDecl {
            name: added.clone(),
            role: StageRole::Report,
            purpose: Purpose::Prose,
            outputs: Vec::new(),
            kind: None,
        });
    }
}

/// Give each stage of `stages` the purpose its declaration in `declared`
/// says.
pub(crate) fn declared_purposes(stages: &mut [StageNeed], declared: &[StageDecl]) {
    for stage in stages {
        let decl = declared.iter().find(|decl| decl.name == stage.stage);
        stage.purpose = decl.map(|decl| decl.purpose.as_str().to_string());
    }
}

/// Give each stage of `stages` that makes media the purpose `known` gives
/// one of its types, as needs carry them: an agent saved before stages
/// were declared.
pub(crate) fn known_purposes(stages: &mut [StageNeed], known: &[ContentNeed]) {
    for stage in stages.iter_mut().filter(|stage| !stage.writes.is_empty()) {
        stage.purpose = known
            .iter()
            .filter(|want| want.direction == Direction::Write)
            .filter(|want| stage.writes.iter().any(|mime| overlaps(&want.mime, mime)))
            .find_map(|want| want.purpose.clone());
    }
}

/// What is wrong with the declarations `declared` of `graph`'s stages,
/// whose needs are `needs`, for a specialist producing `produces`, each in
/// a sentence: each stage is declared once, and only stages the graph has;
/// each declaration agrees with what its stage makes
/// ([`StageDecl::problems`]); a kind it names is one the specialist
/// produces; a stage that checks the work has a report stage to hand
/// its verdict back through; and a stage that checks what a media stage
/// made is given the tool that measures it ([`wiring::check_made`]).
pub(crate) fn stage_problems(
    needs: &[StageNeed],
    declared: &[StageDecl],
    graph: &Value,
    produces: &[KindRef],
) -> Vec<String> {
    let mut problems = Vec::new();
    let stages = graph["stages"].as_array().cloned().unwrap_or_default();
    let named = |stage: &Value| stage["name"].as_str().unwrap_or_default().to_string();
    for stage in &stages {
        let name = named(stage);
        match declared.iter().filter(|decl| decl.name == name).count() {
            0 => problems.push(format!(
                "Stage '{name}' has no entry in `stages`: declare its role, purpose and outputs."
            )),
            1 => {}
            _ => problems.push(format!(
                "Stage '{name}' is declared more than once in `stages`."
            )),
        }
    }
    for decl in declared {
        if !stages.iter().any(|stage| named(stage) == decl.name) {
            problems.push(format!(
                "`stages` declares '{}', which the graph has no stage called.",
                decl.name
            ));
            continue;
        }
        let writes = needs
            .iter()
            .find(|need| need.stage == decl.name)
            .map(|need| need.writes.clone())
            .unwrap_or_default();
        problems.extend(decl.problems(&writes));
        let kind = decl.kind.as_ref();
        if let Some(kind) = kind.filter(|kind| !produces.iter().any(|made| made.kind == kind.kind))
        {
            problems.push(format!(
                "Stage '{}' makes the kind {}, which the specialist doesn't produce: name one \
                 of `produces`.",
                decl.name, kind.kind
            ));
        }
    }
    let tool = wiring::check_made_tool();
    for (check, maker) in wiring::checks_after_makers(graph, declared) {
        let given = stages
            .iter()
            .find(|stage| named(stage) == check)
            .is_some_and(|stage| wiring::has_at_launch(stage, &tool));
        if !given {
            problems.push(format!(
                "Stage '{check}' checks what '{maker}' makes, but isn't given {tool}: a check \
                 stage sees stand-ins for the run's media, and only that tool measures a made \
                 file and holds it to its part's contract. A stage that calls tools has every \
                 items__ tool unless it lists some, then only those it lists."
            ));
        }
    }
    let reports = stages.iter().any(|stage| {
        let makes = stage["output"]["artifacts"]
            .as_array()
            .is_some_and(|declared| !declared.is_empty());
        stage["mode"] == "output" && !makes
    });
    let checks = declared.iter().find(|decl| decl.role == StageRole::Check);
    if let (Some(check), false) = (checks, reports) {
        problems.push(format!(
            "Stage '{}' checks the work, but no report stage ends the run to hand its verdict \
             back: end the run in an output stage that reports.",
            check.name
        ));
    }
    problems
}

/// [`stage_needs_with`] for a saved agent, with the purposes of what its
/// stages make: as its stages are declared ([`declared_purposes`]), or for
/// an agent saved before they were, those its saved needs and its kinds'
/// slots give its types ([`known_purposes`]).
pub(crate) fn stage_needs_for(
    specialist: &ProjectSpecialist,
    graph: &Value,
    catalog: &KindCatalog,
    registry: &MimeRegistry,
) -> Vec<StageNeed> {
    let mut stages = stage_needs_with(graph, registry, &specialist.needs);
    if !specialist.stages.is_empty() {
        declared_purposes(&mut stages, &specialist.stages);
        return stages;
    }
    let mut known = specialist.needs.clone();
    known.extend(slot_purposes(&specialist.produces, catalog, registry));
    known_purposes(&mut stages, &known);
    stages
}

/// A focus in words for `specialist` when it has none and consumes kinds:
/// an agent saved before focus existed works on its kinds' items, so its
/// focus is those kinds, by name and description from `catalog`, then what
/// it was originally made for (the first sentence of its description).
/// Plain text, never paths, on one line and capped
/// ([`crate::focus::one_line`]), and the same every time. `None` when it
/// has a focus of its own, or consumes no kind.
pub(crate) fn derived_focus(
    specialist: &ProjectSpecialist,
    catalog: &KindCatalog,
) -> Option<String> {
    if specialist.focus.is_some() || specialist.consumes.is_empty() {
        return None;
    }
    let kinds: Vec<String> = specialist
        .consumes
        .iter()
        .map(|named| {
            let def = catalog.get(named.kind.as_str());
            let name = def.map_or(named.kind.as_str(), |def| def.name.as_str());
            let name = match &named.slot {
                Some(slot) => format!("{name}'s {slot}"),
                None => name.to_string(),
            };
            let about = def.map(|def| def.description.trim().trim_end_matches('.'));
            match about.filter(|about| !about.is_empty()) {
                Some(about) => format!("{name} ({about})"),
                None => name,
            }
        })
        .collect();
    let centre = format!("Its work centres on the project's {}.", kinds.join(", "));
    let made_for = crate::focus::first_sentence(&specialist.description);
    let text = match made_for.is_empty() {
        true => centre,
        false => format!("{centre} Originally made for: {made_for}."),
    };
    crate::focus::one_line(&text)
}

#[cfg(test)]
pub(crate) mod tests;
