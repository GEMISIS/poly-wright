//! PolyWright's built-in agents as Leviath blueprints.
//!
//! Each built-in specialist ships as a blueprint manifest: a `[blueprint]`
//! table (a PolyWright-namespaced [`blueprint_name`], PolyWright's version
//! and the agent's description) and the agent's `[graph]`, its stages'
//! roles already expanded into bare model names. [`manifest`] writes it the
//! same way every time, keys sorted, so the text, and so its [`digest`],
//! changes only when the agent does. Leviath keeps an installed manifest
//! byte for byte and names its revision by the SHA-256 of that text, so the
//! digest PolyWright computes here is the one Leviath reports.
//!
//! Where an installed copy stands ([`BlueprintState::classify`]) is worked
//! out from what Leviath has installed (its manifest's digest), what this
//! build ships, and what PolyWright recorded when it last installed it
//! ([`InstalledAgent`], kept in the user's settings): the manifest's digest
//! Leviath reported, and the digest of the graph alone ([`graph_digest`]).
//! Whether a copy is out of date is decided by its graph, never by its
//! `[blueprint] version`: a newer PolyWright whose agent runs the same graph
//! finds the copy PolyWright installed [`BlueprintState::Current`] and
//! leaves it as it is, so a version bump alone never asks the user, and two
//! builds of one graph never take turns replacing each other's copy. The
//! version on the copy is brought up to date the next time a real update is
//! accepted.
//!
//! Nothing is replaced without the user: a copy PolyWright installed whose
//! graph this build changes is [`BlueprintState::Outdated`], and one changed
//! or installed by someone else is [`BlueprintState::Modified`] or
//! [`BlueprintState::Foreign`]; each is replaced only once the user says
//! so, and a "keep" answer is remembered ([`KeptAgent`]) until either side
//! changes.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::task::AnswerChoice;

/// What every built-in blueprint's name starts with, so it never takes a
/// name the user or another tool chose.
pub const NAME_PREFIX: &str = "polywright-";

/// The comment a manifest starts with, for whoever opens it in Leviath.
pub const MANIFEST_HEADER: &str = "# Installed by PolyWright, which keeps this agent up to \
    date. PolyWright asks before it\n# replaces a copy that was changed here.\n";

/// The comment a manifest PolyWright saved from a project agent starts
/// with ([`saved_manifest`]).
pub const SAVED_HEADER: &str = "# Saved from a PolyWright project agent. PolyWright never changes it on its\n# own: it asks before replacing it, and removes it only when you ask.\n";

/// How many characters of a digest are shown.
pub const SHORT_DIGEST: usize = 12;

/// The name the built-in specialist `id` is installed under, such as
/// `polywright-coder` or `polywright-panel-designer`: Leviath takes
/// letters, digits, `.`, `_` and `-`, and PolyWright writes ids with `-`.
pub fn blueprint_name(id: &str) -> String {
    let id: String = id
        .chars()
        .map(|c| match c {
            '_' | ' ' => '-',
            c if c.is_ascii_alphanumeric() || c == '.' || c == '-' => c.to_ascii_lowercase(),
            _ => '-',
        })
        .collect();
    format!("{NAME_PREFIX}{id}")
}

/// The manifest of the blueprint `name`, at `version`, described as
/// `description`, running `graph` (the JSON form of its `[graph]` table):
/// [`MANIFEST_HEADER`], then the `[blueprint]` table and the graph, every
/// table's keys sorted, so the same agent always writes the same text.
///
/// # Errors
///
/// A graph that TOML cannot hold, such as one with a `null` or a number
/// too large for TOML, saying where.
pub fn manifest(
    name: &str,
    version: &str,
    description: &str,
    graph: &Value,
) -> Result<String, String> {
    written(name, version, description, graph).map(|(manifest, _)| manifest)
}

/// [`manifest`], and the digest of its graph alone ([`graph_digest`]),
/// the graph written once for both.
///
/// # Errors
///
/// A graph that TOML cannot hold, as [`manifest`] says.
pub fn written(
    name: &str,
    version: &str,
    description: &str,
    graph: &Value,
) -> Result<(String, String), String> {
    write_with(MANIFEST_HEADER, (name, version, description), graph)
}

/// The manifest of a project agent saved as the blueprint `name`, at
/// `version`, described as `description`, running `graph`: as [`manifest`]
/// writes a built-in's, under [`SAVED_HEADER`].
///
/// # Errors
///
/// A graph that TOML cannot hold, as [`manifest`] says.
pub fn saved_manifest(
    name: &str,
    version: &str,
    description: &str,
    graph: &Value,
) -> Result<String, String> {
    write_with(SAVED_HEADER, (name, version, description), graph).map(|(manifest, _)| manifest)
}

/// The comment the installed copy of a project agent's own blueprint
/// starts with ([`project_written`]): what tells it from a built-in's.
pub const PROJECT_HEADER: &str = "# Installed by PolyWright from a project's agent \
    (.polywright/agents/<id>/agent.toml), which\n# it keeps up to date. PolyWright asks before \
    it replaces a copy that was changed here.\n";

/// The manifest a project agent's own blueprint is installed from: as
/// [`written`] writes a built-in's, under [`PROJECT_HEADER`], with its
/// graph's digest.
///
/// # Errors
///
/// A graph that TOML cannot hold, as [`manifest`] says.
pub fn project_written(
    name: &str,
    version: &str,
    description: &str,
    graph: &Value,
) -> Result<(String, String), String> {
    write_with(PROJECT_HEADER, (name, version, description), graph)
}

/// Whether `manifest` is a project agent's own blueprint as PolyWright
/// installs it ([`project_written`]).
pub fn is_project_manifest(manifest: &str) -> bool {
    manifest.starts_with(PROJECT_HEADER)
}

/// A manifest under `header`, and its graph's digest, as [`written`] says.
fn write_with(
    header: &str,
    (name, version, description): (&str, &str, &str),
    graph: &Value,
) -> Result<(String, String), String> {
    let mut head = toml::Table::new();
    head.insert("description".into(), description.trim().into());
    head.insert("name".into(), name.into());
    head.insert("version".into(), version.into());
    let mut file = toml::Table::new();
    file.insert("blueprint".into(), toml::Value::Table(head));
    let graph = match to_toml(graph, "graph")? {
        toml::Value::Table(table) => table,
        _ => return Err("graph: a graph is a table".to_string()),
    };
    // Built of TOML values alone, so both always write.
    let graph_text = toml::to_string(&graph).expect("a TOML table always serializes");
    file.insert("graph".into(), toml::Value::Table(graph));
    let text = toml::to_string_pretty(&file).expect("a TOML table always serializes");
    Ok((format!("{header}{text}"), digest(&graph_text)))
}

/// What a manifest says of its agent: its `[blueprint] description`, and
/// its `[graph]` as JSON; `None` for text that is no TOML.
pub fn read_manifest(text: &str) -> Option<(String, Value)> {
    let read: toml::Table = toml::from_str(text).ok()?;
    let description = read
        .get("blueprint")
        .and_then(|head| head.get("description"))
        .and_then(toml::Value::as_str)
        .unwrap_or_default()
        .to_string();
    let graph = read
        .get("graph")
        .map_or(Value::Object(Default::default()), |graph| {
            serde_json::to_value(graph).expect("TOML is always JSON")
        });
    Some((description, graph))
}

/// `value` as TOML, every table's keys sorted; `at` says where it is, for
/// an error.
fn to_toml(value: &Value, at: &str) -> Result<toml::Value, String> {
    Ok(match value {
        Value::Null => return Err(format!("{at}: TOML has no null")),
        Value::Bool(flag) => toml::Value::Boolean(*flag),
        Value::Number(number) => match (number.as_i64(), number.as_f64()) {
            (Some(int), _) => toml::Value::Integer(int),
            (None, Some(float)) if number.is_f64() => toml::Value::Float(float),
            _ => return Err(format!("{at}: {number} is too large for TOML")),
        },
        Value::String(text) => toml::Value::String(text.clone()),
        Value::Array(items) => toml::Value::Array(
            items
                .iter()
                .enumerate()
                .map(|(index, item)| to_toml(item, &format!("{at}[{index}]")))
                .collect::<Result<_, _>>()?,
        ),
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let mut table = toml::Table::new();
            for key in keys {
                table.insert(key.clone(), to_toml(&map[key], &format!("{at}.{key}"))?);
            }
            toml::Value::Table(table)
        }
    })
}

/// The digest Leviath names a manifest's revision by: the lowercase hex
/// SHA-256 of its text.
pub fn digest(text: &str) -> String {
    leviath_core::mime::sha256_hex(text.as_bytes())
}

/// The digest of `graph` alone, written as [`manifest`] writes it: what
/// tells two versions of one agent apart, whatever their `[blueprint]`
/// tables say.
///
/// # Errors
///
/// A graph that TOML cannot hold, as [`manifest`] says.
pub fn graph_digest(graph: &Value) -> Result<String, String> {
    written("", "", "", graph).map(|(_, graph)| graph)
}

/// The first [`SHORT_DIGEST`] characters of `digest`, for showing.
pub fn short(digest: &str) -> &str {
    digest.get(..SHORT_DIGEST).unwrap_or(digest)
}

/// What a task records of a run that started an installed blueprint by
/// name: `installed blueprint polywright-coder@1a2b3c4d5e6f`.
pub fn by_name_words(name: &str, digest: &str) -> String {
    format!("installed blueprint {name}@{}", short(digest))
}

/// What a task records of a run sent inline, and why: `inline: review
/// order adjusted for connected providers`.
pub fn inline_words(why: &str) -> String {
    format!("inline: {why}")
}

/// What one stage of an installed agent was, kept so a newer version can
/// say what changed: its models, its effort, and a digest of its prompts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StageSummary {
    /// The stage's name.
    pub name: String,
    /// Its bare model names, in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub models: Vec<String>,
    /// The effort it asks for, when it says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    /// The SHA-256 of its system and transition prompts.
    pub prompts: String,
}

/// Each stage of `graph`, summarized, in order.
pub fn stage_summaries(graph: &Value) -> Vec<StageSummary> {
    let stages = graph.get("stages").and_then(Value::as_array);
    stages
        .into_iter()
        .flatten()
        .map(|stage| {
            let text = |key: &str| stage.get(key).and_then(Value::as_str).unwrap_or_default();
            let models = stage["model"]["models"].as_array().into_iter().flatten();
            StageSummary {
                name: text("name").to_string(),
                models: models
                    .filter_map(|entry| entry.as_str().or_else(|| entry["model"].as_str()))
                    .map(str::to_string)
                    .collect(),
                effort: stage["model"]["effort"].as_str().map(str::to_string),
                prompts: digest(&format!(
                    "{}\u{0}{}",
                    text("system_prompt"),
                    text("transition_prompt")
                )),
            }
        })
        .collect()
}

/// What changed from the stages `old` to `new`, a line each: a stage added
/// or removed, and for each stage both have, its models, its effort, and
/// whether its prompts changed.
pub fn stage_changes(old: &[StageSummary], new: &[StageSummary]) -> Vec<String> {
    let mut lines = Vec::new();
    for stage in new {
        let Some(was) = old.iter().find(|was| was.name == stage.name) else {
            lines.push(format!("New stage: {}.", stage.name));
            continue;
        };
        if was.models != stage.models {
            lines.push(format!(
                "{}: models {} → {}.",
                stage.name,
                names(&was.models),
                names(&stage.models)
            ));
        }
        if was.effort != stage.effort {
            let effort = |effort: &Option<String>| effort.clone().unwrap_or("default".into());
            lines.push(format!(
                "{}: effort {} → {}.",
                stage.name,
                effort(&was.effort),
                effort(&stage.effort)
            ));
        }
        if was.prompts != stage.prompts {
            lines.push(format!("{}: prompts changed.", stage.name));
        }
    }
    for was in old
        .iter()
        .filter(|was| !new.iter().any(|s| s.name == was.name))
    {
        lines.push(format!("Stage removed: {}.", was.name));
    }
    lines
}

/// Model names in a list, or `none`.
fn names(models: &[String]) -> String {
    match models.is_empty() {
        true => "none".to_string(),
        false => models.join(", "),
    }
}

/// What PolyWright installed under a blueprint name, kept in the user's
/// settings so it can tell its own copy from one changed since.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledAgent {
    /// The digest of the manifest it installed, which Leviath reported.
    pub digest: String,
    /// The digest of the graph it installed ([`graph_digest`]); empty in a
    /// record from before PolyWright kept it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub graph: String,
    /// The PolyWright version that installed it.
    pub version: String,
    /// Its stages as installed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stages: Vec<StageSummary>,
}

/// The user's answer to keep an installed blueprint rather than replace it
/// with this build's: it holds while Leviath has the same revision and
/// PolyWright ships the same manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptAgent {
    /// The installed revision's digest.
    pub installed: String,
    /// The digest of the graph PolyWright shipped then ([`graph_digest`]).
    pub shipped: String,
}

/// A manifest's digest and its graph's ([`graph_digest`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Digests<'a> {
    /// The manifest's: what Leviath names the revision by.
    pub manifest: &'a str,
    /// The graph's alone.
    pub graph: &'a str,
}

/// Where a built-in's installed copy stands against this build's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlueprintState {
    /// Nothing is installed under its name: installing replaces nothing.
    Missing,
    /// Leviath has exactly the manifest this build ships.
    Current,
    /// Leviath has the copy PolyWright installed, and this build ships a
    /// different one: updating replaces it, so the user is asked.
    Outdated,
    /// Leviath's copy was changed since PolyWright installed it.
    Modified,
    /// A blueprint PolyWright has no record of installing has its name.
    Foreign,
}

impl BlueprintState {
    /// Where an installed copy stands, from the manifest digest Leviath
    /// has (`None` when nothing is installed), this build's digests, and
    /// what PolyWright recorded installing. A copy PolyWright installed
    /// whose graph this build ships unchanged is current, whatever version
    /// its `[blueprint]` table carries.
    pub fn classify(
        installed: Option<&str>,
        shipped: Digests<'_>,
        recorded: Option<Digests<'_>>,
    ) -> Self {
        match (installed, recorded) {
            (None, _) => Self::Missing,
            (Some(installed), _) if installed == shipped.manifest => Self::Current,
            (Some(installed), Some(recorded))
                if installed == recorded.manifest && recorded.graph == shipped.graph =>
            {
                Self::Current
            }
            (Some(installed), Some(recorded)) if installed == recorded.manifest => Self::Outdated,
            (Some(_), Some(_)) => Self::Modified,
            (Some(_), None) => Self::Foreign,
        }
    }

    /// Whether bringing it up to date replaces what is installed, which
    /// the user is asked about first.
    pub fn overwrites(self) -> bool {
        matches!(self, Self::Outdated | Self::Modified | Self::Foreign)
    }

    /// Where it stands, in a few words.
    pub fn words(self) -> &'static str {
        match self {
            Self::Missing => "Not installed",
            Self::Current => "Up to date",
            Self::Outdated => "Update available",
            Self::Modified => "Changed outside PolyWright",
            Self::Foreign => "Not installed by PolyWright",
        }
    }

    /// The button that brings it up to date, if anything needs doing.
    pub fn action(self) -> Option<&'static str> {
        match self {
            Self::Missing => Some("Install"),
            Self::Current => None,
            Self::Outdated => Some("Update"),
            Self::Modified | Self::Foreign => Some("Replace"),
        }
    }
}

/// What PolyWright does about the installed copy of a blueprint it renders
/// for this machine ([`BlueprintState::rendered_upkeep`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Upkeep {
    /// Install it: nothing has its name.
    Install,
    /// Leave it: it is the one this machine renders.
    Leave,
    /// Replace it without asking: it is the copy PolyWright last wrote.
    Update,
    /// Ask the user first: it is theirs, or someone else's.
    Ask,
}

impl BlueprintState {
    /// What to do about the installed copy of a blueprint rendered for
    /// this machine, such as a block whose model lists follow the
    /// connected providers. Its digest changes with the machine, with no
    /// new version of PolyWright behind it, so a copy PolyWright itself
    /// last wrote ([`BlueprintState::Outdated`]) is brought up to date
    /// without a question: there is nothing of the user's in it to lose,
    /// and a run keeps the copy it started with. A copy changed since, or
    /// one PolyWright has no record of, is the user's, and asks as any
    /// built-in's does.
    pub fn rendered_upkeep(self) -> Upkeep {
        match self {
            Self::Missing => Upkeep::Install,
            Self::Current => Upkeep::Leave,
            Self::Outdated => Upkeep::Update,
            Self::Modified | Self::Foreign => Upkeep::Ask,
        }
    }
}

/// One built-in agent's blueprint as it stands, for the settings that
/// list them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentBlueprint {
    /// The name it is installed under, such as `polywright-coder`.
    pub name: String,
    /// The agent's display name, such as `Coder`.
    pub agent: String,
    /// Where its installed copy stands.
    pub state: BlueprintState,
    /// Whether the user chose to keep the installed copy as it is.
    pub kept: bool,
    /// The installed copy's `[blueprint] version`, when one is installed.
    pub installed_version: Option<String>,
    /// The installed copy's digest, which an update is pinned to.
    pub installed_digest: Option<String>,
    /// What this build changes, a line each, for an outdated copy.
    pub changes: Vec<String>,
}

impl AgentBlueprint {
    /// Its state in words, with the user's choice to keep it.
    pub fn status(&self) -> String {
        match (self.kept, self.state.overwrites()) {
            (true, true) => format!("{} (kept yours)", self.state.words()),
            _ => self.state.words().to_string(),
        }
    }
}

/// The id of the question a task asks before it replaces the installed
/// blueprint `name`.
pub fn question_id(name: &str) -> String {
    format!("polywright.blueprint.{name}")
}

/// Whether `interaction` is a question [`question_id`] made.
pub fn is_question(interaction: &str) -> bool {
    interaction.starts_with("polywright.blueprint.")
}

/// The answer that replaces the installed copy with this build's.
pub const REPLACE_ID: &str = "replace";
/// The answer that keeps the installed copy.
pub const KEEP_ID: &str = "keep";
/// The answer that updates every out-of-date agent, this one with them.
pub const ALL_ID: &str = "replace-all";

/// What a task waiting behind another's question about `agent` says.
pub fn waiting_words(agent: &str) -> String {
    format!("Waiting for your answer about the {agent} agent")
}

/// What a task asks before it replaces the installed copy of `agent`, in
/// `state`, with what changed below it.
pub fn question(agent: &str, state: BlueprintState, changes: &[String]) -> String {
    let ask = match state {
        BlueprintState::Outdated => format!(
            "PolyWright has a newer version of the {agent} agent. Update the copy installed in \
             Leviath?"
        ),
        _ => format!(
            "The {agent} agent in Leviath was changed outside PolyWright. Replace it with \
             PolyWright's version, or keep yours?"
        ),
    };
    let mut lines = vec![ask];
    lines.extend(changes.iter().map(|change| format!("• {change}")));
    lines.push("Deny cancels the task.".to_string());
    lines.join("\n")
}

/// The answers that question offers, replacing first: for an outdated
/// copy, when `outdated` agents are out of date in all (this one among
/// them) and that is more than one, updating them all as well.
pub fn choices(state: BlueprintState, outdated: usize) -> Vec<AnswerChoice> {
    match state {
        BlueprintState::Outdated if outdated > 1 => vec![
            AnswerChoice::new(REPLACE_ID, "Update"),
            AnswerChoice::new(ALL_ID, &format!("Update all {outdated} agents")),
            AnswerChoice::new(KEEP_ID, "Keep the installed one"),
        ],
        BlueprintState::Outdated => vec![
            AnswerChoice::new(REPLACE_ID, "Update"),
            AnswerChoice::new(KEEP_ID, "Keep the installed one"),
        ],
        _ => vec![
            AnswerChoice::new(REPLACE_ID, "Replace"),
            AnswerChoice::new(KEEP_ID, "Keep mine"),
        ],
    }
}

/// What the confirmation of a settings button that replaces an installed
/// copy of `agent` says.
pub fn replace_confirm(agent: &str, state: BlueprintState) -> String {
    match state {
        BlueprintState::Outdated => format!(
            "This replaces the {agent} agent installed in Leviath with PolyWright's newer \
             version. Runs already started keep the one they started with."
        ),
        _ => format!(
            "This replaces the {agent} agent in Leviath, which was changed outside PolyWright, \
             with PolyWright's version. The changes made there are lost."
        ),
    }
}

#[cfg(test)]
mod tests;
