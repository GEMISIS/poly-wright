//! Holding a design's context regions to sane rules, in code, after the
//! agent creator chose them: it decides each region's kind and budget per
//! what the agent needs, and what it chose is repaired here where it would
//! break a run. Each repair is recorded as a reason beside the creator's own
//! (see [`choices`]), the way model choices are.
//!
//! - **Declared inputs** ([`declare_inputs`]): everything PolyWright sends a
//!   project agent (`items`, `media`, `panel`, `focus`, `project_map`,
//!   `drawing` for an agent that makes pictures to a size,
//!   `live_view_protocol` for one that changes files) is a declared text
//!   input bound to a region, because Leviath refuses context a graph
//!   doesn't declare.
//! - **Media regions are pinned**: a picture a stage must see whole (a
//!   character sheet, a style reference) is never summarized or evicted.
//! - **The task and the brief are never compacted**: they are what the run
//!   is for.
//! - **Tool results leave the conversation**: every tool of every stage routes
//!   to a named region, unless the design maps it to the conversation on
//!   purpose.
//! - **Budgets add up**: shares total at most 100%, each at least 1%.
//! - **The conversation is a dialogue** ([`keep_dialogue`]): the region
//!   named `conversation` is a sliding window, the only kind Leviath sends
//!   the model as turns.

use polywright_core::kind::{KindCatalog, KindRef};
use polywright_core::specialist::RegionChoice;
use serde_json::{Value, json};

use crate::declared::known;
use crate::explore::PROJECT_MAP;
use crate::focus::FOCUS;
use crate::items::{DRAWING, ITEMS};
use crate::live_view::LIVE_VIEW_PROTOCOL;
use crate::media::MEDIA;
use crate::repair::text_input;

/// The input a task's origin panel is described in.
pub(crate) const PANEL: &str = "panel";

/// The region the reads of project files land in when a design routes them
/// nowhere.
const FILES: &str = "files";

/// The region run and write results land in when a design routes them
/// nowhere.
const RUN_OUTPUT: &str = "run_output";

/// The conversation region's name.
const CONVERSATION: &str = "conversation";

/// The least share a region may have.
const MIN_SHARE: f64 = 1.0;

/// The tools whose results are file contents.
const READS: [&str; 3] = ["read_file", "read_files", "list_dir"];

/// Kinds that lose or summarize their contents under pressure.
const LOSSY: [&str; 5] = [
    "compacting",
    "compact_history",
    "sliding_window",
    "temporary",
    "clearable",
];

/// The names whose regions hold what the run is for.
const NEVER_COMPACTED: [&str; 2] = ["task", "brief"];

/// The inputs PolyWright declares on every project agent: what a stage that
/// makes media must not see, beside the brief.
pub(crate) const DECLARED_INPUTS: [&str; 9] = [
    ITEMS,
    crate::copied::COPIED,
    MEDIA,
    PANEL,
    "maintained",
    DRAWING,
    LIVE_VIEW_PROTOCOL,
    FOCUS,
    PROJECT_MAP,
];

/// What a repair says, by the region it concerns.
pub(crate) type Reasons = Vec<(String, String)>;

/// What the rules depend on about the agent.
pub(crate) struct Facts {
    /// Whether it only reads.
    pub(crate) read_only: bool,
    /// Whether it makes pictures of a size its kinds set.
    pub(crate) drawing: bool,
}

/// Whether any kind in `produces` has a slot with image rules, which is when
/// PolyWright sends the agent how to draw.
pub(crate) fn drawing(produces: &[KindRef], catalog: &KindCatalog) -> bool {
    produces
        .iter()
        .flat_map(|kind| kind.slots(catalog))
        .any(|slot| slot.image().is_some())
}

/// Every rule, in order. What changed, by region.
pub(crate) fn enforce(graph: &mut Value, facts: &Facts) -> Reasons {
    let mut reasons = Reasons::new();
    each_layout(graph, |layout| dialogue(layout, &mut reasons));
    each_layout(graph, |layout| pin(layout, &mut reasons));
    route_tools(graph, &mut reasons);
    reasons.extend(declare_inputs(graph, facts));
    each_layout(graph, |layout| budgets(layout, &mut reasons));
    each_layout(graph, |layout| caps(layout, &mut reasons));
    reasons
}

/// Hold the budgets of `graph`'s layouts to the window, at launch, after
/// PolyWright added a region to a saved agent's design.
pub(crate) fn fit_budgets(graph: &mut Value) {
    let mut reasons = Reasons::new();
    each_layout(graph, |layout| budgets(layout, &mut reasons));
}

/// Make the conversation of a saved agent's `graph` a sliding window, at
/// launch: an agent saved before the rule still runs as a dialogue.
pub(crate) fn keep_dialogue(graph: &mut Value) {
    let mut reasons = Reasons::new();
    each_layout(graph, |layout| dialogue(layout, &mut reasons));
}

/// Make the region named `conversation` a sliding window when it is any
/// other kind. The run's turns land there, and Leviath sends only a sliding
/// window to the model as turns: any other kind goes in as text, where the
/// model's own tool calls are lost, so it sees its results and repeats the
/// calls.
fn dialogue(layout: &mut Value, reasons: &mut Reasons) {
    for region in regions_of(layout) {
        let declared = kind_word(region).to_string();
        if region["name"] != CONVERSATION || declared == "sliding_window" {
            continue;
        }
        region["kind"] =
            json!({"kind": "sliding_window", "max_items": 40, "eviction": {"bulk": 20}});
        reasons.push((
            CONVERSATION.to_string(),
            format!(
                "PolyWright made it a sliding_window: the run's turns land here, and only a \
                 sliding window is sent to the model as the dialogue; declared {declared}, the \
                 model saw its results but not its own calls and repeated them."
            ),
        ));
    }
}

/// The most tokens a region that evicts at its bound holds, whatever its
/// share of the window: Leviath measured a 24000-token cap ending a run
/// whose uncapped share of a 1M window never evicted.
pub(crate) const REGION_CAP: u64 = 24_000;

/// The kinds that evict, drop or summarize once they reach their bound.
const EVICTING: [&str; 4] = ["temporary", "clearable", "sliding_window", "compacting"];

/// Cap each evicting region whose budget is a bare share of the window at
/// [`REGION_CAP`]: on a large window the share is a bound never reached,
/// so the region would hoard instead of evicting.
fn caps(layout: &mut Value, reasons: &mut Reasons) {
    for region in regions_of(layout) {
        let capped = region["budget"].get("max").is_some();
        let Some(percent) = share(&region["budget"]).filter(|_| !capped) else {
            continue;
        };
        if !EVICTING.contains(&kind_word(region)) {
            continue;
        }
        region["budget"] = json!({"percent": format!("{percent}%"), "max": REGION_CAP});
        let name = region["name"].as_str().unwrap_or_default().to_string();
        reasons.push((
            name,
            format!(
                "PolyWright capped it at {REGION_CAP} tokens, so it keeps evicting on a large \
                 window instead of hoarding."
            ),
        ));
    }
}

/// Run `apply` on the graph's layout and on each stage's own.
fn each_layout(graph: &mut Value, mut apply: impl FnMut(&mut Value)) {
    if let Some(layout) = graph.get_mut("layout") {
        apply(layout);
    }
    let stages = graph.get_mut("stages").and_then(Value::as_array_mut);
    for layout in stages
        .into_iter()
        .flatten()
        .filter_map(|stage| stage.get_mut("layout"))
    {
        apply(layout);
    }
}

/// The regions of `layout`, to change.
fn regions_of(layout: &mut Value) -> impl Iterator<Item = &mut Value> {
    layout
        .get_mut("regions")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
}

/// A region's kind word, whether written as a word or a table.
fn kind_word(region: &Value) -> &str {
    let kind = &region["kind"];
    kind.as_str()
        .or_else(|| kind["kind"].as_str())
        .unwrap_or_default()
}

/// Whether `region` takes pictures, sound, video or 3D models.
fn takes_media(region: &Value) -> bool {
    region["accepts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .any(|pattern| {
            ["image/", "audio/", "video/", "model/"]
                .iter()
                .any(|family| pattern.starts_with(family))
        })
}

/// Pin the media regions, and the task's and the brief's.
fn pin(layout: &mut Value, reasons: &mut Reasons) {
    for region in regions_of(layout) {
        let name = region["name"].as_str().unwrap_or_default().to_string();
        let lossy = LOSSY.contains(&kind_word(region));
        let why = match (
            lossy,
            takes_media(region),
            NEVER_COMPACTED.contains(&name.as_str()),
        ) {
            (false, _, _) => continue,
            (true, true, _) => {
                "its media is reference the stage must see whole, so it is pinned, \
                 never summarized or dropped"
            }
            (true, false, true) => "it is what the run is for, so it is pinned and never compacted",
            (true, false, false) => continue,
        };
        region["kind"] = json!("pinned");
        reasons.push((name, format!("PolyWright pinned it: {why}.")));
    }
}

/// Whether `tool` is exempt from routing: it asks, answers or writes to a
/// region it names itself.
fn exempt(tool: &str) -> bool {
    tool == "submit_output"
        || tool.starts_with("ask_user_")
        || tool.starts_with("context_")
        || tool.starts_with("todo_")
}

/// Send each tool a stage uses that has no region of its own, and would land
/// in the conversation, to the region for its kind of result.
fn route_tools(graph: &mut Value, reasons: &mut Reasons) {
    let shared = graph["layout"]["regions"].is_array();
    let mut stages = graph["stages"].take();
    for stage in stages.as_array_mut().into_iter().flatten() {
        let own = stage["layout"]["regions"].is_array();
        if !own && !shared {
            continue;
        }
        // The layout and the stage are separate values, so the layout is
        // lent out while the stage's routing is changed.
        let mut layout = match own {
            true => stage["layout"].take(),
            false => graph["layout"].take(),
        };
        route_stage(&mut layout, stage, reasons);
        match own {
            true => stage["layout"] = layout,
            false => graph["layout"] = layout,
        }
    }
    graph["stages"] = stages;
}

/// [`route_tools`] for one stage, whose regions are in `layout`.
fn route_stage(layout: &mut Value, stage: &mut Value, reasons: &mut Reasons) {
    let routing = &stage["tool_routing"];
    if routing["default_region"]
        .as_str()
        .is_some_and(|name| name != CONVERSATION)
    {
        return;
    }
    let loose: Vec<String> = stage["tools"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|tool| !exempt(tool) && routing["tool_regions"].get(*tool).is_none())
        .map(str::to_string)
        .collect();
    if loose.is_empty() {
        return;
    }
    let stage_name = stage["name"].as_str().unwrap_or_default().to_string();
    if stage["tool_routing"]["default_region"].is_null() {
        stage["tool_routing"] = json!({"default_region": CONVERSATION, "keep_results": true});
    }
    for tool in loose {
        let region = if READS.contains(&tool.as_str()) {
            FILES
        } else {
            RUN_OUTPUT
        };
        ensure(layout, region, reasons);
        stage["tool_routing"]["tool_regions"][&tool] = json!(region);
        reasons.push((
            region.to_string(),
            format!("PolyWright routed {tool}'s results of the {stage_name} stage here, out of the conversation."),
        ));
    }
}

/// Give `layout` the standard region `name` when it has none.
fn ensure(layout: &mut Value, name: &str, reasons: &mut Reasons) {
    if regions_of(layout).any(|region| region["name"] == name) {
        return;
    }
    let region = match name {
        FILES => json!({
            "name": FILES,
            "kind": {"kind": "sliding_window", "max_items": 20, "eviction": {"bulk": 10}},
            "budget": "15%",
            "volatility": "grows",
        }),
        _ => json!({"name": name, "kind": "temporary", "budget": "8%", "volatility": "grows"}),
    };
    let regions = layout["regions"].as_array_mut().into_iter();
    regions.for_each(|regions| regions.push(region.clone()));
    reasons.push((
        name.to_string(),
        "PolyWright added it to hold tool results.".to_string(),
    ));
}

/// Declare an input and region for each thing PolyWright sends a project
/// agent that `graph` doesn't take yet.
pub(crate) fn declare_inputs(graph: &mut Value, facts: &Facts) -> Reasons {
    let mut wanted = vec![
        ITEMS,
        MEDIA,
        PANEL,
        "autonomy",
        "maintained",
        FOCUS,
        PROJECT_MAP,
    ];
    if facts.drawing {
        wanted.push(DRAWING);
    }
    if !facts.read_only {
        wanted.push(LIVE_VIEW_PROTOCOL);
    }
    wanted
        .into_iter()
        .filter(|name| {
            let (budget, description) = known(name);
            text_input(graph, name, description, budget)
        })
        .map(|name| {
            let why = format!("{DECLARED}{name} input: it sends that to every agent, and Leviath refuses context a graph doesn't declare.");
            (name.to_string(), why)
        })
        .collect()
}

/// What the reason of a region [`declare_inputs`] added starts with.
const DECLARED: &str = "PolyWright declared the ";

/// The percentage a budget is, when it is one.
fn share(budget: &Value) -> Option<f64> {
    let text = budget.as_str().or_else(|| budget["percent"].as_str())?;
    text.trim().strip_suffix('%')?.trim().parse().ok()
}

/// `budget` with its share set to `percent`.
fn with_share(budget: &mut Value, percent: f64) {
    let text = json!(format!("{percent}%"));
    match budget.is_object() {
        true => budget["percent"] = text,
        false => *budget = text,
    }
}

/// Raise each share to the minimum and cut them all, in proportion, when they
/// add up to more than the window.
fn budgets(layout: &mut Value, reasons: &mut Reasons) {
    let mut shares: Vec<(usize, f64, f64)> = Vec::new();
    for (index, region) in regions_of(layout).enumerate() {
        if let Some(percent) = share(&region["budget"]) {
            shares.push((index, percent, percent));
        }
    }
    for entry in &mut shares {
        entry.2 = entry.2.max(MIN_SHARE);
    }
    let total: f64 = shares.iter().map(|entry| entry.2).sum();
    if total > 100.0 {
        for entry in &mut shares {
            entry.2 = (entry.2 * 100.0 / total).floor().max(MIN_SHARE);
        }
        while shares.iter().map(|entry| entry.2).sum::<f64>() > 100.0 {
            // The largest gives up a point, until only minimums are left.
            let largest = shares.iter_mut().max_by(|a, b| a.2.total_cmp(&b.2));
            let Some(largest) = largest.filter(|entry| entry.2 > MIN_SHARE) else {
                break;
            };
            largest.2 -= 1.0;
        }
    }
    let mut changed: Vec<(String, f64, f64)> = Vec::new();
    for (index, region) in regions_of(layout).enumerate() {
        let moved = shares
            .iter()
            .find(|(at, before, after)| *at == index && before != after);
        if let Some(&(_, before, after)) = moved {
            with_share(&mut region["budget"], after);
            let name = region["name"].as_str().unwrap_or_default().to_string();
            changed.push((name, before, after));
        }
    }
    for (name, before, after) in changed {
        let why = match after > before {
            true => {
                format!("PolyWright raised its budget from {before}% to the {MIN_SHARE}% minimum.")
            }
            false => format!(
                "PolyWright cut its budget from {before}% to {after}% so the layout adds up to at most 100%."
            ),
        };
        reasons.push((name, why));
    }
}

/// The text of `budget` as a record shows it.
fn budget_text(budget: &Value) -> String {
    match (budget.as_str(), budget.as_u64(), share(budget)) {
        (Some(text), _, _) => text.to_string(),
        (_, Some(tokens), _) => format!("{tokens} tokens"),
        (_, _, Some(percent)) => format!("{percent}%"),
        _ => String::new(),
    }
}

/// The record of `graph`'s layout: each region's kind and budget as the
/// graph has them, with the creator's reason and continuation from `chosen`
/// and what each repair in `repairs` did. A region the creator gave no
/// reason for, and no repair declared, that an input binds is said to hold
/// that input, in the input's own words: no region goes unexplained.
pub(crate) fn choices(
    graph: &Value,
    chosen: &[RegionChoice],
    repairs: &Reasons,
) -> Vec<RegionChoice> {
    let regions = graph["layout"]["regions"].as_array().into_iter().flatten();
    regions
        .map(|region| {
            let name = region["name"].as_str().unwrap_or_default();
            let mine = chosen.iter().find(|choice| choice.name == name);
            let mut reasons: Vec<String> = mine
                .map(|choice| choice.reason.trim().to_string())
                .into_iter()
                .collect();
            let repaired: Vec<&str> = repairs
                .iter()
                .filter(|(region, _)| region == name)
                .map(|(_, why)| why.as_str())
                .collect();
            reasons.retain(|why| !why.is_empty());
            let declared = repaired.iter().any(|why| why.starts_with(DECLARED));
            if reasons.is_empty() && !declared {
                reasons.extend(input_reason(graph, name));
            }
            reasons.extend(repaired.into_iter().map(str::to_string));
            reasons.retain(|why| !why.is_empty());
            RegionChoice {
                name: name.to_string(),
                kind: kind_word(region).to_string(),
                budget: budget_text(&region["budget"]),
                reason: reasons.join(" "),
                on_continue: mine.and_then(|choice| choice.on_continue),
            }
        })
        .collect()
}

/// Why the region `name` is there, when an input of `graph` binds it: it
/// holds that input, said in the input's own description when it has one.
fn input_reason(graph: &Value, name: &str) -> Option<String> {
    let mut inputs = graph["inputs"].as_array().into_iter().flatten();
    let input = inputs.find(|input| {
        let mut binds = input["binds"].as_array().into_iter().flatten();
        binds.any(|bind| bind["region"] == name)
    })?;
    let input_name = input["name"].as_str().unwrap_or(name);
    let held = format!("It holds the {input_name} input, which PolyWright fills on each task");
    let about = input["description"].as_str().map(str::trim);
    Some(match about.filter(|about| !about.is_empty()) {
        Some(about) => format!("{held}: {}", sentence(about)),
        None => format!("{held}."),
    })
}

/// `text` ending as a sentence does.
fn sentence(text: &str) -> String {
    match text.ends_with(['.', '!', '?']) {
        true => text.to_string(),
        false => format!("{text}."),
    }
}

#[cfg(test)]
mod tests;
