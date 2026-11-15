//! A tool call's arguments, held to the tool's input schema before any
//! tool reads them, then read into typed structs that refuse any key they
//! don't name (`deny_unknown_fields`): a typo (`placment`, `on_dupe`) is a
//! `SchemaViolation` naming the nearest key the tool takes, and a value
//! outside an enum (`placement: "reveiw"`) is one too, never the run's
//! default.

use panel_spec::error::{ErrorCode, PanelError};
use panel_spec::schema;
use panel_spec::slice::{EditLayer, Region};
use panel_spec::suggest;
use polywright_context::stage::Placement;
use polywright_context::store::{OnDuplicate, Relation};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

/// What a problem says when it is a key the schema doesn't take.
const NOT_TAKEN: &str = "the property ";

/// What is wrong with `args` for the tool `tool`, whose input schema is
/// `schema`: every problem in one structured error, each with what the
/// schema says of the value there, and the first unknown key with the
/// nearest keys the tool takes beside it.
pub(super) fn check(tool: &str, schema: &Value, args: &Value) -> Result<(), PanelError> {
    let problems = schema::validate(schema, args);
    if problems.is_empty() {
        return Ok(());
    }
    let said: Vec<String> = problems
        .iter()
        .map(|problem| {
            let about = match at(schema, &problem.pointer)["description"].as_str() {
                Some(description) => format!(" ({description})"),
                None => String::new(),
            };
            match problem.pointer.is_empty() {
                true => format!("{}{about}", problem.message),
                false => format!("{}: {}{about}", problem.pointer, problem.message),
            }
        })
        .collect();
    let mut error = PanelError::new(
        ErrorCode::SchemaViolation,
        format!("{tool}: {}", said.join("; ")),
    );
    let unknown = problems
        .iter()
        .find(|problem| problem.message.starts_with(NOT_TAKEN));
    if let Some(problem) = unknown {
        let (parent, key) = problem.pointer.rsplit_once('/').unwrap_or_default();
        let key = key.replace("~1", "/").replace("~0", "~");
        let known: Vec<&str> = at(schema, parent)["properties"]
            .as_object()
            .into_iter()
            .flat_map(|properties| properties.keys().map(String::as_str))
            .collect();
        error = error
            .expected(format!("one of {}", known.join(", ")))
            .suggest(suggest::near(&key, &known))
            .actual(key);
    }
    Err(error)
}

/// The schema of the value at `pointer` in a value `schema` checks, by
/// its objects' properties and its lists' items; null where it says none.
fn at<'a>(schema: &'a Value, pointer: &str) -> &'a Value {
    pointer
        .split('/')
        .skip(1)
        .fold(schema, |here, token| match token.parse::<usize>() {
            Ok(_) => &here["items"],
            Err(_) => &here["properties"][token.replace("~1", "/").replace("~0", "~")],
        })
}

/// `args` as a `T`, or what is wrong with them.
pub(super) fn parse<T: DeserializeOwned>(args: &Value) -> Result<T, PanelError> {
    serde_json::from_value(args.clone())
        .map_err(|error| PanelError::new(ErrorCode::SchemaViolation, error.to_string()))
}

/// What to do about a possible duplicate, as `on_duplicate` names it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Duplicate {
    /// Ask the user (the default).
    #[default]
    Ask,
    /// Use the existing item.
    Reuse,
    /// Create it as a variant of the existing one.
    VariantOf,
    /// Create it as derived from the existing one.
    DerivedFrom,
    /// Create it as related to the existing one.
    RelatedTo,
    /// Create it anyway.
    CreateAnyway,
}

impl From<Duplicate> for OnDuplicate {
    fn from(choice: Duplicate) -> Self {
        let link = |rel| OnDuplicate::Link { rel };
        match choice {
            Duplicate::Ask => OnDuplicate::Ask,
            Duplicate::Reuse => OnDuplicate::Reuse,
            Duplicate::VariantOf => link(Relation::VariantOf),
            Duplicate::DerivedFrom => link(Relation::DerivedFrom),
            Duplicate::RelatedTo => link(Relation::RelatedTo),
            Duplicate::CreateAnyway => OnDuplicate::CreateAnyway,
        }
    }
}

/// `propose_create`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Create {
    /// The kind.
    pub kind: String,
    /// Its id, when the run names one.
    #[serde(default)]
    pub id: Option<String>,
    /// Its fields.
    #[serde(default)]
    pub fields: Map<String, Value>,
    /// What to do about a possible duplicate.
    #[serde(default)]
    pub on_duplicate: Duplicate,
    /// Where it goes; the run's default when left out.
    #[serde(default)]
    pub placement: Option<Placement>,
    /// What it is.
    #[serde(default)]
    pub note: String,
}

/// `propose_set_field`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SetField {
    /// The item.
    pub item: String,
    /// A JSON Pointer into its fields.
    pub path: String,
    /// The new value.
    pub value: Value,
    /// Where it goes.
    #[serde(default)]
    pub placement: Option<Placement>,
    /// What it is.
    #[serde(default)]
    pub note: String,
}

/// `propose_set_asset`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SetAsset {
    /// The item.
    pub item: String,
    /// Its slot.
    pub slot: String,
    /// The project path of the file the run wrote.
    pub path: String,
    /// Where it goes.
    #[serde(default)]
    pub placement: Option<Placement>,
    /// What it is.
    #[serde(default)]
    pub note: String,
}

/// `propose_link` and `propose_unlink`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Link {
    /// The item linking.
    pub from: String,
    /// The link.
    pub link: String,
    /// The item linked to.
    pub to: String,
    /// Where it goes.
    #[serde(default)]
    pub placement: Option<Placement>,
    /// What it is.
    #[serde(default)]
    pub note: String,
}

/// `propose_annotate`: its note is the annotation.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Annotate {
    /// The item.
    pub item: String,
    /// The note.
    pub note: String,
    /// The region it is about.
    #[serde(default)]
    pub region: Option<Region>,
    /// Where it goes.
    #[serde(default)]
    pub placement: Option<Placement>,
}

/// `propose_layer`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Layer {
    /// The item.
    pub item: String,
    /// The picture's slot.
    pub slot: String,
    /// The layer.
    pub layer: EditLayer,
    /// Where it goes.
    #[serde(default)]
    pub placement: Option<Placement>,
    /// What it is.
    #[serde(default)]
    pub note: String,
}

/// `propose_copy`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Copy {
    /// The item copied.
    pub from: String,
    /// The item copied onto, when it is not a new one.
    #[serde(default)]
    pub onto: Option<String>,
    /// The new item's kind, when it is not the copied item's.
    #[serde(default)]
    pub kind: Option<String>,
    /// The new item's id, when the run names one.
    #[serde(default)]
    pub id: Option<String>,
    /// The fields carried.
    #[serde(default)]
    pub fields: Option<Vec<String>>,
    /// The parts carried.
    #[serde(default)]
    pub parts: Option<Vec<String>>,
    /// The links carried.
    #[serde(default)]
    pub links: Option<Vec<String>>,
    /// What each is called on the target.
    #[serde(default)]
    pub map: panel_spec::slice::CopyMap,
    /// Field values written on top.
    #[serde(default)]
    pub set: Map<String, Value>,
    /// Where it goes; the run's default when left out.
    #[serde(default)]
    pub placement: Option<Placement>,
    /// What it is.
    #[serde(default)]
    pub note: String,
}

/// `register_type`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RegisterType {
    /// The kind.
    pub kind: String,
    /// Its definition.
    pub definition: Value,
    /// Where it goes.
    #[serde(default)]
    pub placement: Option<Placement>,
    /// What it is.
    #[serde(default)]
    pub note: String,
}

/// `find_items`: one item or a kind may be named in any of the forms
/// [`super::named`] reads, so those stay values here.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Find {
    /// One item.
    #[serde(default)]
    pub item: Option<Value>,
    /// A kind, or with `id` one item.
    #[serde(default)]
    pub kind: Option<Value>,
    /// An item's id, with `kind`; or its key.
    #[serde(default)]
    pub id: Option<String>,
    /// Field values the items have.
    #[serde(default)]
    pub identity: Option<Map<String, Value>>,
    /// A name like theirs.
    #[serde(default)]
    pub name_like: Option<String>,
    /// A file's SHA-256.
    #[serde(default)]
    pub sha256: Option<String>,
    /// At most this many.
    #[serde(default)]
    pub limit: Option<usize>,
}

/// `read_asset`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ReadAsset {
    /// The item.
    pub item: String,
    /// Its slot.
    pub slot: String,
    /// Whether the layer stack is wanted rather than the picture.
    #[serde(default)]
    pub layers: bool,
}

/// `check_made`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CheckMade {
    /// The made entry: its name, or its sha256.
    pub made: String,
    /// The item whose part it is for.
    pub item: String,
    /// The part.
    pub slot: String,
}

/// `check_part`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CheckPart {
    /// The file the run wrote, by its path in the run's copy of the
    /// project.
    pub path: String,
    /// The item whose part it is for.
    pub item: String,
    /// The part.
    pub slot: String,
}

/// `media_join`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct MediaJoin {
    /// The item whose part the segments are of.
    pub item: String,
    /// The part.
    pub slot: String,
    /// The segments, in order: made entries, by name or sha256.
    pub segments: Vec<String>,
}

/// `check_panel_spec` and `write_panel_spec`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PanelSpecText {
    /// The spec, as YAML.
    pub spec: String,
}

/// `look_panel`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Look {
    /// The panel's id.
    pub panel: String,
    /// What the panel is for.
    pub brief: String,
}

/// `write_doc`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Doc {
    /// Where, under `docs/`.
    pub path: String,
    /// The document's text.
    pub text: String,
    /// The panel it is for, by id.
    pub panel: String,
}

/// `read_panel_spec`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PanelId {
    /// The panel's id.
    pub panel: String,
}

/// `plan_main`: every main of the plan.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Mains {
    /// Each panel's, once.
    pub mains: Vec<Main>,
}

/// One panel's main component, in `plan_main`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Main {
    /// The panel's id.
    pub panel: String,
    /// The catalog component that shows what the request is for.
    pub component: String,
    /// What it is, as the request names it.
    pub what: String,
    /// The page of the project it shows, for a component that shows one.
    #[serde(default)]
    pub entry: Option<String>,
}

/// `check_model`: a model, or the model designer's whole answer.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CheckModel {
    /// A model, `{"kinds": [...]}`.
    #[serde(default)]
    pub model: Option<Value>,
    /// The model designer's answer, as JSON text.
    #[serde(default)]
    pub submission: Option<String>,
}

#[cfg(test)]
mod tests;
