//! What agents and model requests say, in plain words: content types, what
//! a specialist's tools let it do, services, models and links.
//!
//! ```ignore
//! content_name("model/obj")              // "3D models (.obj)"
//! need_phrase(&need)                     // "Reads 3D models (.obj)"
//! needs_title(&needs)                    // "Needs a model that can read 3D models (.obj)"
//! files_phrase(&needs)                   // "reads .obj files"
//! abilities(&graph)                      // "Reads files · edits files and runs shell commands only with your approval"
//! route_text(&route)                     // "gpt-4o · OpenAI"
//! host("https://www.openrouter.ai/docs") // "openrouter.ai"
//! ```

use polywright_core::capability::clarity::{Clarity, marked};
use polywright_core::capability::{ContentNeed, Direction, ModelInfo, ModelRoute};
use polywright_core::kind::KindRef;
use polywright_core::providers;
use polywright_core::specialist::{Continuation, RegionChoice, picked_per_task, stage_models};
use serde_json::Value;

/// The essence of `mime`: lowercase, without parameters or space.
fn essence(mime: &str) -> String {
    let bare = mime.split(';').next().unwrap_or_default();
    bare.trim().to_ascii_lowercase()
}

/// The file extension a mime subtype stands for, such as `obj`, `glb` for
/// `gltf-binary` or `svg` for `svg+xml`; `None` for a wildcard.
pub(crate) fn extension(subtype: &str) -> Option<String> {
    if subtype.is_empty() || subtype == "*" {
        return None;
    }
    let base = subtype.split('+').next().unwrap_or(subtype);
    let base = base.rsplit('.').next().unwrap_or(base);
    let base = base.strip_prefix("x-").unwrap_or(base);
    let ext = match base {
        "jpeg" => "jpg",
        "plain" => "txt",
        "markdown" => "md",
        "gltf-binary" => "glb",
        other => other,
    };
    Some(ext.to_string())
}

/// A content type's name: `3D models (.obj)` for `model/obj`, `images`
/// for `image/*`, `PDF documents` for `application/pdf`.
pub(crate) fn content_name(mime: &str) -> String {
    let mime = essence(mime);
    let (kind, subtype) = mime.split_once('/').unwrap_or((mime.as_str(), "*"));
    let family = match kind {
        "model" => "3D models",
        "image" => "images",
        "audio" => "audio",
        "video" => "video",
        "text" => "text",
        "font" => "fonts",
        "*" => return "any content".to_string(),
        _ if subtype == "pdf" => return "PDF documents".to_string(),
        _ => "files",
    };
    match extension(subtype) {
        Some(ext) => format!("{family} (.{ext})"),
        None => family.to_string(),
    }
}

/// What a specialist does with `need`: `Reads 3D models (.obj)`.
pub(crate) fn need_phrase(need: &ContentNeed) -> String {
    let verb = match need.direction {
        Direction::Read => "Reads",
        Direction::Write => "Makes",
    };
    format!("{verb} {}", content_name(&need.mime))
}

/// What a model must do for `needs`: `read 3D models (.obj) and make
/// images (.png)`.
pub(crate) fn can_phrase(needs: &[ContentNeed]) -> String {
    let parts: Vec<String> = needs
        .iter()
        .map(|need| {
            let verb = match need.direction {
                Direction::Read => "read",
                Direction::Write => "make",
            };
            let purpose = match (&need.purpose, need.direction) {
                (Some(purpose), Direction::Write) => format!(" for {}", purpose.replace('_', " ")),
                _ => String::new(),
            };
            format!("{verb} {}{purpose}", content_name(&need.mime))
        })
        .collect();
    parts.join(" and ")
}

/// `text` with its first letter capitalized.
pub(crate) fn sentence(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// An agent stage's name to show: `Plan sounds stage` for `plan_sounds`.
pub(crate) fn stage_name(stage: &str) -> String {
    let words = stage.replace(['_', '-'], " ");
    format!("{} stage", sentence(words.trim()))
}

/// A model request's title: `Needs a model that can read 3D models (.obj)`.
pub(crate) fn needs_title(needs: &[ContentNeed]) -> String {
    if needs.is_empty() {
        return "Needs a model for this task".to_string();
    }
    format!("Needs a model that can {}", can_phrase(needs))
}

/// What a model must do for `needs`, by file: `reads .obj files`, or
/// `reads images` for a whole family.
pub(crate) fn files_phrase(needs: &[ContentNeed]) -> String {
    let parts: Vec<String> = needs
        .iter()
        .map(|need| {
            let verb = match need.direction {
                Direction::Read => "reads",
                Direction::Write => "makes",
            };
            let mime = essence(&need.mime);
            let subtype = mime.split_once('/').map_or("*", |(_, subtype)| subtype);
            match extension(subtype) {
                Some(ext) => format!("{verb} .{ext} files"),
                None => format!("{verb} {}", content_name(&mime)),
            }
        })
        .collect();
    if parts.is_empty() {
        "fits this task".to_string()
    } else {
        parts.join(" and ")
    }
}

/// What a tool lets a specialist do, or `None` for its own bookkeeping.
fn ability(tool: &str) -> Option<&'static str> {
    match tool {
        "read_file" | "read_files" | "list_dir" | "glob" | "grep" => Some("reads files"),
        "write_file" | "edit_file" | "apply_patch" => Some("edits files"),
        "shell" | "bash" => Some("runs shell commands"),
        "web_search" | "web_fetch" => Some("searches the web"),
        "which_command" | "system_info" => Some("checks your system"),
        "submit_output" => None,
        other if other.starts_with("context_") => None,
        _ => Some("uses other tools"),
    }
}

/// How a stage may use `tool`: the stage's own permission, else the
/// graph's, else allowed.
fn permission<'a>(graph: &'a Value, stage: &'a Value, tool: &str) -> &'a str {
    let lookup = |value: &'a Value| {
        value
            .get("tool_permissions")
            .and_then(|permissions| permissions.get(tool))
            .and_then(Value::as_str)
    };
    lookup(stage).or_else(|| lookup(graph)).unwrap_or("allow")
}

/// The array under `key` in `value`, or nothing.
fn array<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value
        .get(key)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

/// Every tool `graph` offers in any stage, with how it may use it, in the
/// order the stages first name them: `(tool, "allow" | "ask" | "deny")`.
pub(crate) fn tools(graph: &Value) -> Vec<(String, String)> {
    let mut found: Vec<(String, String)> = Vec::new();
    for stage in array(graph, "stages") {
        for name in array(stage, "tools").iter().filter_map(Value::as_str) {
            if !found.iter().any(|(known, _)| known == name) {
                let permission = permission(graph, stage, name).to_string();
                found.push((name.to_string(), permission));
            }
        }
    }
    found
}

/// Add `phrase` to `list` unless it is there.
fn push_once(list: &mut Vec<&'static str>, phrase: &'static str) {
    if !list.contains(&phrase) {
        list.push(phrase);
    }
}

/// What `graph`'s tools let a specialist do, in plain words: what it may do
/// freely, then what it asks first, such as `Reads files · edits files and
/// runs shell commands only with your approval`.
pub(crate) fn abilities(graph: &Value) -> String {
    let mut free: Vec<&'static str> = Vec::new();
    let mut asks: Vec<&'static str> = Vec::new();
    for (tool, permission) in tools(graph) {
        let Some(phrase) = ability(&tool) else {
            continue;
        };
        match permission.as_str() {
            "deny" => {}
            "ask" => push_once(&mut asks, phrase),
            _ => push_once(&mut free, phrase),
        }
    }
    asks.retain(|phrase| !free.contains(phrase));
    let mut parts: Vec<String> = free.iter().map(|phrase| phrase.to_string()).collect();
    if !asks.is_empty() {
        parts.push(format!("{} only with your approval", asks.join(" and ")));
    }
    let text = parts.join(" · ");
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => "Uses no tools".to_string(),
    }
}

/// A service's name to show, from its id: the provider catalog's name for
/// one PolyWright offers, `OpenAI` for `openai`, and the id in title case
/// for one PolyWright does not know; `None` for a provider the UI never
/// names.
pub(crate) fn service_name(id: &str) -> Option<String> {
    if let Some(entry) = providers::entry(id) {
        return providers::display_name(entry.id).map(str::to_string);
    }
    let known = [
        ("anthropic", "Anthropic"),
        ("openai", "OpenAI"),
        ("openrouter", "OpenRouter"),
        ("google", "Google"),
        ("gemini", "Google"),
        ("mistral", "Mistral"),
        ("ollama", "Ollama"),
        ("xai", "xAI"),
        ("deepseek", "DeepSeek"),
    ];
    if let Some((_, name)) = known.iter().find(|(known, _)| *known == id) {
        return Some((*name).to_string());
    }
    let words = id
        .split(['-', '_'])
        .filter(|word| !word.is_empty())
        .map(|word| {
            let mut chars = word.chars();
            chars.next().map_or_else(String::new, |first| {
                first.to_uppercase().chain(chars).collect::<String>()
            })
        })
        .collect::<Vec<_>>()
        .join(" ");
    Some(words)
}

/// The model a route names, and its service: `gpt-4o · OpenAI`, or the
/// model alone on a provider the UI never names.
pub(crate) fn route_text(route: &ModelRoute) -> String {
    match service_name(&route.provider) {
        Some(service) => format!("{} · {service}", route.model),
        None => route.model.clone(),
    }
}

/// The kinds a specialist consumes or produces, such as `shot (its frame),
/// character`; "nothing" when there are none.
pub(crate) fn kinds_phrase(kinds: &[KindRef]) -> String {
    if kinds.is_empty() {
        return "nothing".to_string();
    }
    let words: Vec<String> = kinds
        .iter()
        .map(|named| match &named.slot {
            Some(slot) => format!("{} (its {slot})", named.kind),
            None => named.kind.to_string(),
        })
        .collect();
    words.join(", ")
}

/// What is said of the model of a stage whose models are named for each
/// task ([`picked_per_task`]).
pub(crate) const PICKED: &str = "Picked for each task";

/// Each stage of `graph` with the models it names, such as
/// `render: muse-image-1.0`; a stage that names none says so, or that they
/// are picked for each task ([`picked_per_task`]). A stage whose work is
/// open says it runs on the open role's models ([`deeper_note`]).
pub(crate) fn stage_lines(graph: &Value) -> Vec<String> {
    let stages = graph["stages"].as_array().cloned().unwrap_or_default();
    stage_models(graph)
        .into_iter()
        .zip(stages)
        .map(|(stage, def)| {
            let line = match (stage.models.is_empty(), picked_per_task(&def)) {
                (true, true) => format!("{}: {}", stage.stage, PICKED.to_lowercase()),
                (true, false) => format!("{}: no model named", stage.stage),
                (false, _) => format!("{}: {}", stage.stage, shown(&stage.models).join(", ")),
            };
            format!("{line}{}", deeper_note(marked(&def)))
        })
        .collect()
}

/// What a stage of `clarity` says about the open role: an open stage runs
/// on its models, and one open by its task does when the task is ambiguous.
pub(crate) fn deeper_note(clarity: Option<Clarity>) -> &'static str {
    match clarity {
        Some(Clarity::Open) => " (open work: the open role's models)",
        Some(Clarity::ByTask) => " (the open role's models for an ambiguous task)",
        Some(Clarity::Defined) | None => "",
    }
}

/// Each context region of an agent with its kind, share and the reason it
/// was chosen, such as `brief: pinned, 5% (the plan every stage follows;
/// keeps when continued)`.
pub(crate) fn region_lines(regions: &[RegionChoice]) -> Vec<String> {
    regions
        .iter()
        .map(|region| {
            let mut notes: Vec<&str> = Vec::new();
            if !region.reason.is_empty() {
                notes.push(&region.reason);
            }
            match region.on_continue {
                Some(Continuation::Keep) => notes.push("keeps when continued"),
                Some(Continuation::Clear) => notes.push("clears when continued"),
                Some(Continuation::Compact) => notes.push("compacts when continued"),
                None => {}
            }
            let shape = [region.kind.as_str(), region.budget.as_str()]
                .iter()
                .filter(|part| !part.is_empty())
                .copied()
                .collect::<Vec<_>>()
                .join(", ");
            let shape = format!("{}: {shape}", region.name);
            match notes.is_empty() {
                true => shape,
                false => format!("{shape} ({})", notes.join("; ")),
            }
        })
        .collect()
}

/// `models` as shown, each once, by its bare name: a saved design that
/// listed one model twice, pinned to a provider and bare (as earlier
/// versions wrote Muse), runs it once, on the user's provider order.
fn shown(models: &[String]) -> Vec<String> {
    let mut shown: Vec<String> = Vec::new();
    for model in models {
        if !shown.contains(model) {
            shown.push(model.clone());
        }
    }
    shown
}

/// A model's name to show: its display name, else its id.
pub(crate) fn model_label(model: &ModelInfo) -> &str {
    model.display_name.as_deref().unwrap_or(&model.model)
}

/// The site a link goes to, such as `openrouter.ai`.
pub(crate) fn host(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let site = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    site.strip_prefix("www.").unwrap_or(site).to_string()
}

/// A source link's words: its site and the first part of its path, such
/// as `openrouter.ai/models`, so two pages on one site read apart.
pub(crate) fn source_label(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let path = rest.split(['?', '#']).next().unwrap_or(rest);
    let section = path.split('/').nth(1).filter(|part| !part.is_empty());
    match section {
        Some(section) => format!("{}/{section}", host(url)),
        None => host(url),
    }
}

#[cfg(test)]
mod tests;
