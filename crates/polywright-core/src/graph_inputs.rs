//! The inputs a run graph declares (`[[graph.inputs]]`), read one way
//! everywhere: what a start may send, what an installed agent takes, and
//! whether its work goes in `task`.
//!
//! A declaration without a name is no input. A type is the word under
//! `type.kind` (`text` when it says none), as PolyWright writes graphs and
//! as it reads an installed blueprint back.
//!
//! [`declared`] reads each input's type as a word, for what is started
//! with text alone. [`typed`] reads the whole declaration: the type with
//! its detail (a choice's options, a list's item type, a record's fields,
//! the mime types a file input accepts, what a path names) and the regions
//! the input binds. [`artifacts`] reads the files a graph's output
//! declares. Together they are what a blueprint asks for and hands back,
//! which is what an agent's hookup is checked against and filled from.

use std::collections::BTreeSet;

use serde_json::Value;

/// The input a start's work goes in.
pub const TASK: &str = "task";

/// The one input type PolyWright can supply: its values are text.
pub const TEXT: &str = "text";

/// One input a graph declares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeclaredInput {
    /// Its name, as a start's `inputs` names it.
    pub name: String,
    /// Whether a start must give it.
    pub required: bool,
    /// Its type in a word, such as `text` or `bool`.
    pub kind: String,
    /// What it is for; empty when it says nothing.
    pub description: String,
}

impl DeclaredInput {
    /// Whether PolyWright can give it: its values are text.
    pub fn is_text(&self) -> bool {
        self.kind == TEXT
    }
}

/// Every input `graph` declares, in order.
pub fn declared(graph: &Value) -> Vec<DeclaredInput> {
    let inputs = graph.get("inputs").and_then(Value::as_array);
    inputs
        .into_iter()
        .flatten()
        .filter_map(|input| {
            let text = |value: &Value| value.as_str().map(str::to_string);
            Some(DeclaredInput {
                name: text(&input["name"])?,
                required: input["required"].as_bool() == Some(true),
                kind: text(&input["type"]["kind"]).unwrap_or_else(|| TEXT.to_string()),
                description: text(&input["description"]).unwrap_or_default(),
            })
        })
        .collect()
}

/// The type of a declared input, with what its values must be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InputType {
    /// Text.
    Text,
    /// `true` or `false`.
    Bool,
    /// A whole number.
    Int,
    /// A number; a whole number counts.
    Float,
    /// One of a fixed set of options.
    Choice {
        /// The options, in the order the graph lists them.
        options: Vec<String>,
    },
    /// A list of values of one type.
    List {
        /// The type of every item.
        item: Box<InputType>,
    },
    /// A fixed set of named fields, each typed.
    Record {
        /// The fields. A record is placed whole, so a field binds nothing.
        fields: Vec<TypedInput>,
    },
    /// A file attached to the start, named by its attachment's name.
    File {
        /// The mime types and patterns it accepts; empty accepts any.
        accepts: Vec<String>,
    },
    /// A path inside the run's working directory.
    Path {
        /// What the path must name: `file`, `dir` or `any`.
        names: String,
        /// Whether it must exist when the run starts.
        must_exist: bool,
    },
    /// A type whose values are written as text and checked by the backend
    /// (`model`, `blueprint`, `duration`, `url`), or one this build has no
    /// name for, by its word.
    Other(String),
}

impl InputType {
    /// The type `written` declares: a bare word (`"text"`), or a table
    /// with the word under `kind` and the type's detail beside it. A
    /// declaration that says no type is text.
    pub fn read(written: &Value) -> Self {
        let word = written.as_str().or_else(|| written["kind"].as_str());
        let strings = |value: &Value| -> Vec<String> {
            let items = value.as_array().into_iter().flatten();
            items
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        };
        match word.unwrap_or(TEXT) {
            TEXT => Self::Text,
            "bool" => Self::Bool,
            "int" => Self::Int,
            "float" => Self::Float,
            "choice" => Self::Choice {
                options: strings(&written["options"]),
            },
            "list" => Self::List {
                item: Box::new(Self::read(&written["item"])),
            },
            "record" => Self::Record {
                fields: typed_list(&written["fields"]),
            },
            "file" => Self::File {
                accepts: strings(&written["accepts"]),
            },
            "path" => Self::Path {
                names: written["names"].as_str().unwrap_or("any").to_string(),
                must_exist: written["must_exist"].as_bool() == Some(true),
            },
            other => Self::Other(other.to_string()),
        }
    }

    /// Its word, as a graph writes it: `text`, `list`, `model`.
    pub fn word(&self) -> &str {
        match self {
            Self::Text => TEXT,
            Self::Bool => "bool",
            Self::Int => "int",
            Self::Float => "float",
            Self::Choice { .. } => "choice",
            Self::List { .. } => "list",
            Self::Record { .. } => "record",
            Self::File { .. } => "file",
            Self::Path { .. } => "path",
            Self::Other(word) => word,
        }
    }

    /// Whether a value of it names attached files: a file, or a list of
    /// files.
    pub fn takes_files(&self) -> bool {
        match self {
            Self::File { .. } => true,
            Self::List { item } => item.takes_files(),
            _ => false,
        }
    }
}

/// One input a graph declares, with its whole type and where its value
/// goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypedInput {
    /// Its name, as a start's `inputs` names it.
    pub name: String,
    /// Whether a start must give it.
    pub required: bool,
    /// Its type.
    pub kind: InputType,
    /// What it is for; empty when it says nothing.
    pub description: String,
    /// The context regions its value is placed in, in the order its
    /// `binds` name them. Its other binds (a stage's model, the output
    /// format) place nothing a start has to know about.
    pub regions: Vec<String>,
}

impl TypedInput {
    /// The region its value goes in first, when it binds one: where a file
    /// named in a list input has to be sent by its own attachment, because
    /// the backend places only a file that is an input's whole value.
    pub fn region(&self) -> Option<&str> {
        self.regions.first().map(String::as_str)
    }
}

/// The inputs `written` lists, each with its whole type.
fn typed_list(written: &Value) -> Vec<TypedInput> {
    let inputs = written.as_array().into_iter().flatten();
    inputs
        .filter_map(|input| {
            let binds = input["binds"].as_array().into_iter().flatten();
            Some(TypedInput {
                name: input["name"].as_str()?.to_string(),
                required: input["required"].as_bool() == Some(true),
                kind: InputType::read(&input["type"]),
                description: input["description"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                regions: binds
                    .filter_map(|bind| bind["region"].as_str())
                    .map(str::to_string)
                    .collect(),
            })
        })
        .collect()
}

/// Every input `graph` declares, in order, each with its whole type and
/// the regions it binds: what a start of it may be given, and as what.
pub fn typed(graph: &Value) -> Vec<TypedInput> {
    typed_list(&graph["inputs"])
}

/// One file a graph's output declares it hands back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeclaredArtifact {
    /// The stage whose output declares it; `None` for the graph's own
    /// output, which holds for every stage that does not narrow it.
    pub stage: Option<String>,
    /// The name the run hands it back under.
    pub name: String,
    /// The mime type or pattern it must be, such as `image/*`.
    pub mime_type: String,
    /// Whether the output is refused without it.
    pub required: bool,
    /// What it should contain; empty when it says nothing.
    pub description: String,
}

/// The artifacts `output`, a graph's or a stage's `output`, declares.
fn output_artifacts(output: &Value, stage: Option<&str>) -> Vec<DeclaredArtifact> {
    let declared = output["artifacts"].as_array().into_iter().flatten();
    declared
        .filter_map(|artifact| {
            let text = |value: &Value| value.as_str().map(str::to_string);
            Some(DeclaredArtifact {
                stage: stage.map(str::to_string),
                name: text(&artifact["name"])?,
                mime_type: text(&artifact["mime_type"]).unwrap_or_default(),
                required: artifact["required"].as_bool() == Some(true),
                description: text(&artifact["description"]).unwrap_or_default(),
            })
        })
        .collect()
}

/// Every file `graph` declares its runs hand back: the graph's own output
/// first, then each stage's, in order. A name declared more than once (by
/// two output stages, say) is listed each time.
pub fn artifacts(graph: &Value) -> Vec<DeclaredArtifact> {
    let mut found = output_artifacts(&graph["output"], None);
    for stage in graph["stages"].as_array().into_iter().flatten() {
        found.extend(output_artifacts(&stage["output"], stage["name"].as_str()));
    }
    found
}

/// The names of the inputs `graph` declares.
pub fn names(graph: &Value) -> BTreeSet<String> {
    declared(graph)
        .into_iter()
        .map(|input| input.name)
        .collect()
}

/// Whether a start of `graph` sends its work in `task`: a graph that
/// declares no inputs at all takes it, as every graph PolyWright wrote
/// before inputs were declared did; one that declares inputs takes it only
/// when `task` is among them.
pub fn takes_task(graph: &Value) -> bool {
    let names = names(graph);
    names.is_empty() || names.contains(TASK)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn inputs_are_read_with_their_type_and_whether_each_is_required() {
        let graph = json!({ "inputs": [
            { "name": "task", "required": true },
            { "name": "strict", "type": { "kind": "bool" }, "description": "How hard." },
            { "required": true },
        ] });
        let read = declared(&graph);
        assert_eq!(read.len(), 2);
        assert_eq!(
            read[0],
            DeclaredInput {
                name: "task".to_string(),
                required: true,
                kind: TEXT.to_string(),
                description: String::new(),
            }
        );
        assert!(read[0].is_text() && !read[1].is_text());
        assert_eq!(read[1].description, "How hard.");
        assert_eq!(
            names(&graph).into_iter().collect::<Vec<_>>(),
            ["strict", "task"]
        );
    }

    #[test]
    fn inputs_are_read_with_their_whole_type_and_the_regions_they_bind() {
        let graph = json!({ "inputs": [
            { "name": "task", "required": true, "type": "text",
              "binds": [{ "region": "task" }, "output_format", { "region": "brief" }] },
            { "name": "style", "type": { "kind": "choice", "options": ["flat", "ink"] } },
            { "name": "references", "description": "What to draw from.",
              "type": { "kind": "list", "item": { "kind": "file", "accepts": ["image/*"] } },
              "binds": [{ "region": "references" }] },
            { "name": "frames", "type": { "kind": "list", "item": { "kind": "record", "fields": [
                { "name": "id", "required": true, "type": "text" },
                { "name": "index", "type": { "kind": "int" } },
                { "type": "text" },
            ] } } },
            { "name": "key_pose", "type": { "kind": "path", "names": "file", "must_exist": true },
              "binds": [{ "stage_model": "draw" }] },
            { "name": "anywhere", "type": { "kind": "path" } },
            { "name": "strict", "type": "bool" },
            { "name": "scale", "type": { "kind": "float" } },
            { "name": "model", "type": "model" },
            { "name": "plain" },
            { "type": "text" },
        ] });
        let read = typed(&graph);
        let field = |name: &str, required: bool, kind: InputType| TypedInput {
            name: name.to_string(),
            required,
            kind,
            description: String::new(),
            regions: Vec::new(),
        };
        let words: Vec<(&str, &str)> = read
            .iter()
            .map(|input| (input.name.as_str(), input.kind.word()))
            .collect();
        assert_eq!(
            words,
            [
                ("task", "text"),
                ("style", "choice"),
                ("references", "list"),
                ("frames", "list"),
                ("key_pose", "path"),
                ("anywhere", "path"),
                ("strict", "bool"),
                ("scale", "float"),
                ("model", "model"),
                ("plain", "text"),
            ]
        );
        assert_eq!(read[0].regions, ["task", "brief"]);
        assert_eq!(read[0].region(), Some("task"));
        assert!(read[0].required && !read[1].required);
        assert_eq!(
            read[1].kind,
            InputType::Choice {
                options: vec!["flat".to_string(), "ink".to_string()],
            }
        );
        assert_eq!(read[1].region(), None);
        let files = InputType::File {
            accepts: vec!["image/*".to_string()],
        };
        assert_eq!(read[2].kind.word(), "list");
        assert_eq!(InputType::Int.word(), "int");
        assert!(read[2].kind.takes_files() && files.takes_files());
        assert_eq!(
            read[2].kind,
            InputType::List {
                item: Box::new(files),
            }
        );
        assert_eq!(read[2].description, "What to draw from.");
        let fields = vec![
            field("id", true, InputType::Text),
            field("index", false, InputType::Int),
        ];
        let record = InputType::Record { fields };
        assert_eq!(record.word(), "record");
        assert!(!read[3].kind.takes_files() && !record.takes_files());
        assert_eq!(
            read[3].kind,
            InputType::List {
                item: Box::new(record),
            }
        );
        assert_eq!(
            read[4].kind,
            InputType::Path {
                names: "file".to_string(),
                must_exist: true,
            }
        );
        assert_eq!(read[4].regions, Vec::<String>::new());
        assert_eq!(
            read[5].kind,
            InputType::Path {
                names: "any".to_string(),
                must_exist: false,
            }
        );
        assert_eq!(read[6].kind, InputType::Bool);
        assert_eq!(read[7].kind, InputType::Float);
        assert_eq!(read[8].kind, InputType::Other("model".to_string()));
        assert_eq!(
            InputType::File {
                accepts: Vec::new()
            }
            .word(),
            "file"
        );
        assert!(typed(&json!({})).is_empty());
    }

    #[test]
    fn the_files_a_graph_hands_back_are_read_from_its_outputs() {
        let graph = json!({
            "output": { "artifacts": [{ "name": "summary", "mime_type": "text/markdown" }] },
            "stages": [
                { "name": "draw" },
                { "name": "hand_back", "output": { "artifacts": [
                    { "name": "image", "mime_type": "image/*", "required": true,
                      "description": "The picture." },
                    { "mime_type": "image/png" },
                ] } },
            ],
        });
        assert_eq!(
            artifacts(&graph),
            [
                DeclaredArtifact {
                    stage: None,
                    name: "summary".to_string(),
                    mime_type: "text/markdown".to_string(),
                    required: false,
                    description: String::new(),
                },
                DeclaredArtifact {
                    stage: Some("hand_back".to_string()),
                    name: "image".to_string(),
                    mime_type: "image/*".to_string(),
                    required: true,
                    description: "The picture.".to_string(),
                },
            ]
        );
        assert!(artifacts(&json!({})).is_empty());
    }

    #[test]
    fn task_goes_to_a_graph_that_declares_it_or_declares_nothing() {
        assert!(takes_task(&json!({})));
        assert!(takes_task(&json!({ "inputs": [] })));
        assert!(takes_task(&json!({ "inputs": [{ "name": "task" }] })));
        assert!(!takes_task(&json!({ "inputs": [{ "name": "topic" }] })));
    }
}
