//! Whether a stage's work is already defined or still open, which decides
//! whether it may run on Meta's deeper Muse model.
//!
//! The rule is the work's ambiguity, never its length:
//!
//! - **Defined** ([`Clarity::Defined`]): the work is specified, so it runs on
//!   Muse Spark ([`super::resolve::MUSE_SPARK`]). That includes long
//!   execution loops whose work was already planned: implementing, building,
//!   rendering, reporting, verifying against a spec.
//! - **Open** ([`Clarity::Open`]): the work needs investigating and
//!   clarifying before it can be done: unknowns to find out, requirements to
//!   pin down, a design or plan for an open ask. With the user's "Deeper
//!   model for ambiguous work" setting on, it runs on Muse Wonder
//!   ([`super::resolve::MUSE_WONDER`]) with Muse Spark behind it.
//! - **By task** ([`Clarity::ByTask`]): planning or investigating that is
//!   open only when the task is: it runs as open when its dispatch flags the
//!   task as ambiguous, and as defined otherwise.
//!
//! A graph marks each stage with `clarity` beside its name. Leviath does
//! not know the field, so it is taken out ([`take`]) before a graph reaches
//! it. Nothing an agent writes names a model for this: routing fills the
//! model in code.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The field a graph's stage marks its clarity in.
pub const CLARITY: &str = "clarity";

/// Whether a stage's work is defined or open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Clarity {
    /// Specified work: Muse Spark.
    #[default]
    Defined,
    /// Work that needs investigating and clarifying: Muse Wonder when the
    /// user allows it.
    Open,
    /// Open only when its task is flagged as ambiguous.
    ByTask,
}

impl Clarity {
    /// Whether the stage runs as open, for a task that is `ambiguous` or
    /// not.
    pub fn open(self, ambiguous: bool) -> bool {
        match self {
            Self::Open => true,
            Self::ByTask => ambiguous,
            Self::Defined => false,
        }
    }

    /// The marking a graph's `clarity` field says, when it says one this
    /// knows.
    pub fn parse(word: &str) -> Option<Self> {
        match word
            .trim()
            .to_ascii_lowercase()
            .replace(['-', ' '], "_")
            .as_str()
        {
            "defined" => Some(Self::Defined),
            "open" => Some(Self::Open),
            "by_task" => Some(Self::ByTask),
            _ => None,
        }
    }

    /// Its word, as a graph writes it.
    pub fn word(self) -> &'static str {
        match self {
            Self::Defined => "defined",
            Self::Open => "open",
            Self::ByTask => "by_task",
        }
    }
}

/// Word stems that say a stage carries out specified work: defined.
const DEFINED_STEMS: [&str; 21] = [
    "implement",
    "build",
    "fix",
    "writ",
    "report",
    "verif",
    "review",
    "check",
    "test",
    "edit",
    "updat",
    "creat",
    "run",
    "commit",
    "render",
    "draw",
    "generat",
    "submit",
    "summar",
    "apply",
    "repair",
];

/// Word stems that say a stage investigates or clarifies: open.
const OPEN_STEMS: [&str; 11] = [
    "investigat",
    "research",
    "clarif",
    "explor",
    "discover",
    "interview",
    "brainstorm",
    "unknown",
    "ambigu",
    "requirement",
    "diagnos",
];

/// Word stems that say a stage plans or designs: open only when its task
/// is.
const PLANNING_STEMS: [&str; 10] = [
    "plan", "design", "scop", "approach", "triag", "outlin", "strateg", "survey", "stud", "decid",
];

/// The lowercase words of `text`.
fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_ascii_lowercase)
        .collect()
}

/// The clarity the words of `text` say, by the first kind of stem any of
/// them starts with, in this order: carrying work out (defined), then
/// investigating or clarifying (open), then planning (by task). `None`
/// when no word starts with a stem this knows.
fn verb_clarity(text: &str) -> Option<Clarity> {
    let found = words(text);
    let has = |stems: &[&str]| {
        found
            .iter()
            .any(|word| stems.iter().any(|stem| word.starts_with(stem)))
    };
    [
        (&DEFINED_STEMS[..], Clarity::Defined),
        (&OPEN_STEMS[..], Clarity::Open),
        (&PLANNING_STEMS[..], Clarity::ByTask),
    ]
    .into_iter()
    .find(|(stems, _)| has(stems))
    .map(|(_, clarity)| clarity)
}

/// The clarity a stage's `name` and `description` suggest, for a stage
/// that was saved without one. The name decides: a name that carries work
/// out is defined, one that investigates or clarifies is open, one that
/// plans is open only when the task is. The description decides only for
/// a name with no verb this knows, the same way; with neither, defined.
pub fn from_words(name: &str, description: &str) -> Clarity {
    verb_clarity(name)
        .or_else(|| verb_clarity(description))
        .unwrap_or_default()
}

/// The marking `stage` carries, when it carries one this knows.
pub fn marked(stage: &Value) -> Option<Clarity> {
    stage
        .get(CLARITY)
        .and_then(Value::as_str)
        .and_then(Clarity::parse)
}

/// Mark every stage of `graph` that carries no known marking, from its
/// name and description ([`from_words`]). How many were marked.
pub fn mark_missing(graph: &mut Value) -> usize {
    let stages = graph
        .get_mut("stages")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten();
    let mut marked_now = 0;
    for stage in stages.filter(|stage| stage.is_object() && marked(stage).is_none()) {
        let said = |field: &str| stage[field].as_str().unwrap_or_default().to_string();
        let clarity = from_words(&said("name"), &said("description"));
        stage[CLARITY] = Value::from(clarity.word());
        marked_now += 1;
    }
    marked_now
}

/// Each stage's marking in `graph`, by name, taken out of the graph so
/// Leviath never sees the field. A stage with no marking, or one this
/// doesn't know, is defined.
pub fn take(graph: &mut Value) -> Vec<(String, Clarity)> {
    let stages = graph
        .get_mut("stages")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten();
    stages
        .map(|stage| {
            let clarity = marked(stage).unwrap_or_default();
            if let Some(fields) = stage.as_object_mut() {
                fields.remove(CLARITY);
            }
            let name = stage["name"].as_str().unwrap_or_default().to_string();
            (name, clarity)
        })
        .collect()
}

#[cfg(test)]
mod tests;
