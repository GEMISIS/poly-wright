//! The builtin transforms: small, pure reshapers every host has, run by the
//! core itself (no JS engine), so a panel needs no script for the common
//! cases.
//!
//! Each implements [`crate::host::Transform`], so the engine invokes them
//! exactly like a prepared JS or wasm transform: [`prepare`] a node once,
//! then `run` it per firing. A builtin node may omit `in` and `out`; the
//! compiler fills in the builtin's own ports ([`Builtin::inputs`],
//! [`Builtin::outputs`]) and its mode.
//!
//! | Name | Mode | Does |
//! |---|---|---|
//! | `pick` | value | the value at `config.pointer` in its input |
//! | `template` | value | a Mustache-subset `config.template` rendered over its inputs |
//! | `lines` | lines | the last `config.max` lines (default 1000), as a JSON array or text |
//! | `latest` | lines | the last line of each batch (the last JSON line, for a JSON output) |
//! | `debounce` | value | its input, unchanged, `config.ms` after the last change |
//! | `merge` | value | whichever input changed last, unchanged |
//! | `csv` | value | CSV text as a `table` and as a JSON array of objects (`json`) |
//! | `to-series` | value | an array of objects as `series+json` for a chart |
//! | `mermaid-to-graph` | value | a Mermaid flowchart as `graph+json`, to edit as data |
//! | `to-open` | value | `{path}`, `{href}` or a path as an `open+json` request |
//! | `selection` | value | the open record of a list, kept by key ([`selection`]) |
//!
//! `debounce` and `merge` pass payloads through untouched, so the compiler
//! infers their output types from what feeds them.

mod csv;
mod graph;
mod open;
pub mod selection;
mod template;

use std::collections::{BTreeMap, VecDeque};

use serde_json::{Map, Value, json};

use crate::doc::{PortDecl, TransformMode};
use crate::host::{
    CancelToken, Named, Transform, TransformCall, TransformError, TransformErrorKind, TransformSpec,
};
use crate::mime::Mime;
use crate::payload::{ContentHash, Payload, PortMode};
use crate::wellknown::{EVENT, FILE_REF, OPEN, SERIES, SUBJECT, TABLE};

pub use template::Template;

/// One builtin's signature and documentation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Builtin {
    /// The name a document uses: `{"kind": "builtin", "name": "pick"}`.
    pub name: &'static str,
    /// What it does, one sentence.
    pub summary: &'static str,
    /// How it is invoked.
    pub mode: TransformMode,
    /// Its default input ports: name, media type, mode, optional.
    pub inputs: &'static [(&'static str, &'static str, PortMode, bool)],
    /// Its default output ports: name and media type.
    pub outputs: &'static [(&'static str, &'static str)],
    /// Whether it passes payloads through unchanged (its output type is
    /// whatever feeds it).
    pub passthrough: bool,
    /// Its `config`, one sentence.
    pub config: &'static str,
}

impl Builtin {
    /// The default `in` ports as declarations.
    pub fn input_decls(&self) -> BTreeMap<String, PortDecl> {
        self.inputs
            .iter()
            .map(|(name, mime, mode, optional)| {
                let decl = PortDecl {
                    mime: known(mime),
                    mode: *mode,
                    optional: *optional,
                };
                ((*name).to_owned(), decl)
            })
            .collect()
    }

    /// The default `out` ports as declarations.
    pub fn output_decls(&self) -> BTreeMap<String, PortDecl> {
        self.outputs
            .iter()
            .map(|(name, mime)| ((*name).to_owned(), PortDecl::value(known(mime))))
            .collect()
    }
}

/// A media type from this module's constants.
fn known(mime: &str) -> Mime {
    Mime::parse(mime).expect("builtin media types parse")
}

const JSON: &str = "application/json";
const PLAIN: &str = "text/plain";

/// Every builtin, in guide order.
pub const BUILTINS: &[Builtin] = &[
    Builtin {
        name: "pick",
        summary: "The value at a JSON Pointer in its input; a string output gets text.",
        mode: TransformMode::Value,
        inputs: &[("in", JSON, PortMode::Value, false)],
        outputs: &[("out", JSON)],
        passthrough: false,
        config: "{\"pointer\": \"/stack/0/name\", \"default\": ...}: the pointer (required) and the value when nothing is there (else an error).",
    },
    Builtin {
        name: "template",
        summary: "Renders a Mustache-subset template over its inputs to text or Markdown.",
        mode: TransformMode::Value,
        inputs: &[("in", JSON, PortMode::Value, false)],
        outputs: &[("out", "text/markdown")],
        passthrough: false,
        config: "{\"template\": \"# {{title}}\\n{{#items}}- {{name}}\\n{{/items}}\"}: {{a.b}} values, {{#x}}...{{/x}} sections (lists repeat), {{^x}}...{{/x}} when empty, {{.}} the current item, {{! comments}}. One input is the root; several are keyed by port name.",
    },
    Builtin {
        name: "lines",
        summary: "Keeps the last lines of a stream as one value: a JSON array, or text for a text output.",
        mode: TransformMode::Lines,
        inputs: &[("lines", PLAIN, PortMode::Stream, false)],
        outputs: &[("out", JSON)],
        passthrough: false,
        config: "{\"max\": 1000}: how many lines to keep (1 to 100000, default 1000).",
    },
    Builtin {
        name: "latest",
        summary: "The last line of each batch of a stream; for a JSON output, the last line that parses as JSON.",
        mode: TransformMode::Lines,
        inputs: &[("lines", PLAIN, PortMode::Stream, false)],
        outputs: &[("out", PLAIN)],
        passthrough: false,
        config: "none.",
    },
    Builtin {
        name: "debounce",
        summary: "Passes its input on unchanged once it has been quiet for a while.",
        mode: TransformMode::Value,
        inputs: &[("in", JSON, PortMode::Value, false)],
        outputs: &[("out", JSON)],
        passthrough: true,
        config: "{\"ms\": 300}: the quiet time (default 300).",
    },
    Builtin {
        name: "merge",
        summary: "Passes on whichever input changed last, unchanged.",
        mode: TransformMode::Value,
        inputs: &[
            ("a", JSON, PortMode::Value, true),
            ("b", JSON, PortMode::Value, true),
        ],
        outputs: &[("out", JSON)],
        passthrough: true,
        config: "none; declare as many optional inputs as you need.",
    },
    Builtin {
        name: "csv",
        summary: "Parses CSV into a table (table) and an array of objects keyed by header (json).",
        mode: TransformMode::Value,
        inputs: &[("in", "text/csv", PortMode::Value, false)],
        outputs: &[("table", TABLE), ("json", JSON)],
        passthrough: false,
        config: "{\"delimiter\": \",\"}: the separator (one character, default \",\"). The first row is the header.",
    },
    Builtin {
        name: "to-series",
        summary: "Turns an array of objects into chart series: one series per numeric field (numbers, or text that reads as one, such as the csv builtin's cells).",
        mode: TransformMode::Value,
        inputs: &[("in", JSON, PortMode::Value, false)],
        outputs: &[("out", SERIES)],
        passthrough: false,
        config: "{\"label\": \"date\", \"series\": [\"passed\", \"failed\"]}: the field for x labels (else 1, 2, 3...) and the fields to plot (else every numeric one).",
    },
    Builtin {
        name: "mermaid-to-graph",
        summary: "Reads a Mermaid flowchart as graph+json, so pipes and transforms can edit it as data.",
        mode: TransformMode::Value,
        inputs: &[("in", graph::MERMAID, PortMode::Value, false)],
        outputs: &[("out", pipeui_graph::GRAPH)],
        passthrough: false,
        config: "none. Declare \"in\" as text/plain to read plain text as Mermaid.",
    },
    Builtin {
        name: "to-open",
        summary: "Turns JSON naming something to open into an open request for an open sink: {\"path\": ...} (with line and column) or {\"href\": ...} opens a file, a string is a project path, and a request with a target passes as is.",
        mode: TransformMode::Value,
        inputs: &[("in", JSON, PortMode::Value, false)],
        outputs: &[("out", OPEN)],
        passthrough: false,
        config: "none.",
    },
    Builtin {
        name: "selection",
        summary: "Which record of a list is open, kept by key: pipe an items source to items, and a table's select (its value from rows) or a select's value to key. It follows its record when the list refreshes or reorders, drops it when it goes, and gives editors their subject. Never pick records by row index in a script.",
        mode: TransformMode::Value,
        inputs: &[
            ("items", JSON, PortMode::Value, false),
            ("select", EVENT, PortMode::Event, true),
            ("key", JSON, PortMode::Value, true),
        ],
        outputs: &[
            ("subject", SUBJECT),
            ("item", JSON),
            ("key", JSON),
            ("fields", JSON),
            ("rows", TABLE),
            ("options", JSON),
            ("part", FILE_REF),
            ("target", JSON),
        ],
        passthrough: false,
        config: "{\"columns\": [{\"key\": \"name\", \"label\": \"Name\"}, {\"key\": \"sprite\", \"label\": \"Sprite\", \"slot\": \"sprite\"}], \"label\": \"name\", \"slot\": \"sprite\", \"first\": true}: the rows' columns (a field, where name falls back to what names the record; id; or with slot whether that file is made; one Name column by default), the field a record is named by (its first text field by default), the slot part and target name, and whether the first record opens while none is picked (default true). Outputs: subject ({key, item}, for editors' subject), item, key, fields, rows (keyed rows for a table's value), options (for a select), part (the slot's file ref; {\"path\": \"\"} while not made) and target ({key, slot}, for item_part's target).",
    },
];

/// The builtin called `name`.
pub fn get(name: &str) -> Option<&'static Builtin> {
    BUILTINS.iter().find(|builtin| builtin.name == name)
}

/// Every builtin's name, for did-you-mean.
pub fn names() -> Vec<&'static str> {
    BUILTINS.iter().map(|builtin| builtin.name).collect()
}

/// An error preparing or running a builtin.
fn fail(kind: TransformErrorKind, message: impl Into<String>) -> TransformError {
    TransformError::new(kind, message)
}

/// A config error.
fn interface(message: impl Into<String>) -> TransformError {
    fail(TransformErrorKind::Interface, message)
}

/// Prepare the builtin `name` for the node `spec` (whose `in`/`out` are
/// already filled in): check its ports and config. A config or port
/// problem is an [`TransformErrorKind::Interface`] error; a template that
/// doesn't parse is [`TransformErrorKind::Syntax`].
pub fn prepare(name: &str, spec: &TransformSpec) -> Result<Box<dyn Transform>, TransformError> {
    let builtin =
        get(name).ok_or_else(|| interface(format!("there is no builtin transform {name:?}")))?;
    let def = &spec.def;
    let config = def.config.clone().unwrap_or(Value::Null);
    let config = match config {
        Value::Null => Map::new(),
        Value::Object(map) => map,
        other => {
            return Err(interface(format!(
                "{name}'s config is an object, not {}",
                crate::pointer::describe(&other)
            )));
        }
    };
    let ins: Vec<&String> = def.inputs.keys().collect();
    let outs: Vec<(&String, &PortDecl)> = def.outputs.iter().collect();
    let one_in = || match ins.as_slice() {
        [port] => Ok((*port).clone()),
        _ => Err(interface(format!("{name} takes exactly one input port"))),
    };
    let one_out = || match outs.as_slice() {
        [(port, decl)] => Ok(((*port).clone(), decl.mime.clone())),
        _ => Err(interface(format!("{name} has exactly one output port"))),
    };
    let transform: Box<dyn Transform> = match builtin.name {
        "pick" => {
            one_in()?;
            let pointer = match config.get("pointer") {
                Some(Value::String(p)) if p.is_empty() || p.starts_with('/') => p.clone(),
                _ => {
                    return Err(interface(
                        "pick needs config.pointer, a JSON Pointer such as \"/stack/name\"",
                    ));
                }
            };
            Box::new(Pick {
                pointer,
                default: config.get("default").cloned(),
                out: one_out()?,
            })
        }
        "template" => {
            if ins.is_empty() {
                return Err(interface("template needs at least one input port"));
            }
            let text = config
                .get("template")
                .and_then(Value::as_str)
                .ok_or_else(|| interface("template needs config.template, the template text"))?;
            let template =
                Template::parse(text).map_err(|why| fail(TransformErrorKind::Syntax, why))?;
            Box::new(Render {
                template,
                out: one_out()?,
            })
        }
        "lines" => {
            one_in()?;
            let max = match config.get("max") {
                None => 1000,
                Some(value) => value
                    .as_u64()
                    .filter(|max| (1..=100_000).contains(max))
                    .ok_or_else(|| {
                        interface("lines' config.max is a whole number from 1 to 100000")
                    })?,
            };
            Box::new(Lines {
                max: usize::try_from(max).unwrap_or(1000),
                kept: VecDeque::new(),
                out: one_out()?,
            })
        }
        "latest" => {
            one_in()?;
            Box::new(Latest { out: one_out()? })
        }
        "debounce" => {
            one_in()?;
            debounce_ms(spec)?;
            Box::new(Pass {
                out: one_out()?.0,
                seen: BTreeMap::new(),
            })
        }
        "merge" => {
            if ins.is_empty() {
                return Err(interface("merge needs at least one input port"));
            }
            Box::new(Pass {
                out: one_out()?.0,
                seen: BTreeMap::new(),
            })
        }
        "csv" => {
            one_in()?;
            if outs.is_empty()
                || outs
                    .iter()
                    .any(|(port, _)| !["table", "json"].contains(&port.as_str()))
            {
                return Err(interface(
                    "csv's outputs are table and json (either or both)",
                ));
            }
            let delimiter = match config.get("delimiter") {
                None => b',',
                Some(value) => value
                    .as_str()
                    .filter(|d| d.len() == 1)
                    .map(|d| d.as_bytes()[0])
                    .ok_or_else(|| interface("csv's config.delimiter is one character"))?,
            };
            Box::new(Csv {
                delimiter,
                outs: outs
                    .iter()
                    .map(|(port, decl)| ((*port).clone(), decl.mime.clone()))
                    .collect(),
            })
        }
        "mermaid-to-graph" => {
            one_in()?;
            Box::new(graph::MermaidToGraph { out: one_out()? })
        }
        "to-open" => {
            one_in()?;
            Box::new(open::ToOpen { out: one_out()? })
        }
        "selection" => {
            if !ins.iter().any(|port| port.as_str() == "items") {
                return Err(interface("selection needs its items input"));
            }
            let outs = outs
                .iter()
                .map(|(port, decl)| ((*port).clone(), decl.mime.clone()))
                .collect();
            let made = selection::Selection::new(&config, selection::ordered(outs));
            Box::new(made.map_err(interface)?)
        }
        _ => {
            one_in()?;
            let label = match config.get("label") {
                None => None,
                Some(Value::String(label)) => Some(label.clone()),
                Some(_) => return Err(interface("to-series' config.label is a field name")),
            };
            let series = match config.get("series") {
                None => None,
                Some(value) => Some(
                    value
                        .as_array()
                        .and_then(|items| {
                            items
                                .iter()
                                .map(|i| i.as_str().map(str::to_owned))
                                .collect::<Option<Vec<_>>>()
                        })
                        .ok_or_else(|| {
                            interface("to-series' config.series is a list of field names")
                        })?,
                ),
            };
            Box::new(ToSeries {
                label,
                series,
                out: one_out()?,
            })
        }
    };
    Ok(transform)
}

/// A `debounce` node's quiet time: `config.ms`, default 300.
pub fn debounce_ms(spec: &TransformSpec) -> Result<u64, TransformError> {
    match spec.def.config.as_ref().and_then(|config| config.get("ms")) {
        None => Ok(300),
        Some(value) => value
            .as_u64()
            .filter(|ms| *ms <= crate::catalog::shape::MAX_MS)
            .ok_or_else(|| interface("debounce's config.ms is a whole number of milliseconds")),
    }
}

/// `value` as a payload of `mime`: a string as text for a text type, else
/// JSON.
fn emit(port: &str, mime: &Mime, value: &Value) -> Named {
    let payload = match (mime.ty(), value) {
        ("text", Value::String(text)) => Payload::new(mime.clone(), text.as_bytes().into()),
        ("text", other) => Payload::new(mime.clone(), other.to_string().into_bytes().into()),
        _ => Payload::json_as(mime.clone(), value),
    };
    Named {
        port: port.to_owned(),
        payload,
    }
}

/// An input's value as JSON: parsed when it is JSON, a string when text.
fn input_json(input: &Named) -> Result<Value, TransformError> {
    if input.payload.mime.is_json() {
        input
            .payload
            .as_json()
            .map_err(|e| fail(TransformErrorKind::Runtime, format!("{}: {e}", input.port)))
    } else {
        input
            .payload
            .as_text()
            .map(|text| Value::String(text.to_owned()))
            .map_err(|e| fail(TransformErrorKind::Runtime, format!("{}: {e}", input.port)))
    }
}

/// The inputs of a value call; a lines call is refused.
fn values(call: TransformCall) -> Result<Vec<Named>, TransformError> {
    match call {
        TransformCall::Value(inputs) => Ok(inputs),
        TransformCall::Lines { .. } => Err(fail(
            TransformErrorKind::Interface,
            "this builtin runs in value mode, not on lines",
        )),
    }
}

/// The lines of a lines call; a value call is refused.
fn lines(call: TransformCall) -> Result<Vec<String>, TransformError> {
    match call {
        TransformCall::Lines { lines, .. } => Ok(lines),
        TransformCall::Value(_) => Err(fail(
            TransformErrorKind::Interface,
            "this builtin runs on lines, not in value mode",
        )),
    }
}

/// The one input of a value call.
fn single(call: TransformCall) -> Result<Value, TransformError> {
    let inputs = values(call)?;
    let input = inputs
        .first()
        .ok_or_else(|| fail(TransformErrorKind::Runtime, "it was run with no input"))?;
    input_json(input)
}

/// `pick`.
struct Pick {
    /// Where to read.
    pointer: String,
    /// What to emit when nothing is there.
    default: Option<Value>,
    /// The output port and type.
    out: (String, Mime),
}

impl Transform for Pick {
    fn run(&mut self, call: TransformCall, _: &CancelToken) -> Result<Vec<Named>, TransformError> {
        let input = single(call)?;
        let value = input
            .pointer(&self.pointer)
            .cloned()
            .or_else(|| self.default.clone())
            .ok_or_else(|| {
                fail(
                    TransformErrorKind::Runtime,
                    format!("there is nothing at {:?} in the input", self.pointer),
                )
            })?;
        Ok(vec![emit(&self.out.0, &self.out.1, &value)])
    }
}

/// `template`.
struct Render {
    /// The parsed template.
    template: Template,
    /// The output port and type.
    out: (String, Mime),
}

impl Transform for Render {
    fn run(&mut self, call: TransformCall, _: &CancelToken) -> Result<Vec<Named>, TransformError> {
        let inputs = values(call)?;
        let mut root = Map::new();
        for input in &inputs {
            root.insert(input.port.clone(), input_json(input)?);
        }
        let root = match inputs.as_slice() {
            [only] => root.remove(&only.port).unwrap_or(Value::Null),
            _ => Value::Object(root),
        };
        let text = self.template.render(&root);
        Ok(vec![emit(&self.out.0, &self.out.1, &Value::String(text))])
    }
}

/// `lines`.
struct Lines {
    /// How many to keep.
    max: usize,
    /// The kept lines, oldest first.
    kept: VecDeque<String>,
    /// The output port and type.
    out: (String, Mime),
}

impl Transform for Lines {
    fn run(&mut self, call: TransformCall, _: &CancelToken) -> Result<Vec<Named>, TransformError> {
        for line in lines(call)? {
            if self.kept.len() == self.max {
                self.kept.pop_front();
            }
            self.kept.push_back(line);
        }
        let value = if self.out.1.ty() == "text" {
            Value::String(self.kept.iter().cloned().collect::<Vec<_>>().join("\n"))
        } else {
            Value::Array(self.kept.iter().cloned().map(Value::String).collect())
        };
        Ok(vec![emit(&self.out.0, &self.out.1, &value)])
    }
}

/// `latest`.
struct Latest {
    /// The output port and type.
    out: (String, Mime),
}

impl Transform for Latest {
    fn run(&mut self, call: TransformCall, _: &CancelToken) -> Result<Vec<Named>, TransformError> {
        let lines = lines(call)?;
        let json = self.out.1.is_json();
        let last = lines.iter().rev().find_map(|line| {
            let line = line.trim();
            if line.is_empty() {
                None
            } else if json {
                serde_json::from_str::<Value>(line).ok()
            } else {
                Some(Value::String(line.to_owned()))
            }
        });
        Ok(last
            .map(|value| emit(&self.out.0, &self.out.1, &value))
            .into_iter()
            .collect())
    }
}

/// `debounce` and `merge`: pass on what changed, unchanged.
struct Pass {
    /// The output port.
    out: String,
    /// Each input's last hash.
    seen: BTreeMap<String, ContentHash>,
}

impl Transform for Pass {
    fn run(&mut self, call: TransformCall, _: &CancelToken) -> Result<Vec<Named>, TransformError> {
        let inputs = values(call)?;
        let mut changed = None;
        for input in inputs {
            let hash = input.payload.hash();
            if self.seen.insert(input.port.clone(), hash) != Some(hash) && changed.is_none() {
                changed = Some(input.payload);
            }
        }
        Ok(changed
            .map(|payload| Named {
                port: self.out.clone(),
                payload,
            })
            .into_iter()
            .collect())
    }
}

/// `csv`.
struct Csv {
    /// The separator.
    delimiter: u8,
    /// The declared outputs.
    outs: Vec<(String, Mime)>,
}

impl Transform for Csv {
    fn run(&mut self, call: TransformCall, _: &CancelToken) -> Result<Vec<Named>, TransformError> {
        let text = match single(call)? {
            Value::String(text) => text,
            other => other.to_string(),
        };
        let rows = csv::parse(&text, self.delimiter)
            .map_err(|why| fail(TransformErrorKind::Runtime, why))?;
        let (header, body) = rows
            .split_first()
            .map_or((&[][..], &[][..]), |(h, b)| (h.as_slice(), b));
        let objects: Vec<Value> = body
            .iter()
            .map(|row| {
                let members = header
                    .iter()
                    .enumerate()
                    .map(|(at, key)| {
                        (
                            key.clone(),
                            Value::String(row.get(at).cloned().unwrap_or_default()),
                        )
                    })
                    .collect::<Map<_, _>>();
                Value::Object(members)
            })
            .collect();
        let columns: Vec<Value> = header.iter().map(|key| json!({"key": key})).collect();
        Ok(self
            .outs
            .iter()
            .map(|(port, mime)| match port.as_str() {
                "table" => emit(port, mime, &json!({"columns": columns, "rows": objects})),
                _ => emit(port, mime, &Value::Array(objects.clone())),
            })
            .collect())
    }
}

/// `to-series`.
struct ToSeries {
    /// The field x labels come from.
    label: Option<String>,
    /// The fields to plot.
    series: Option<Vec<String>>,
    /// The output port and type.
    out: (String, Mime),
}

impl Transform for ToSeries {
    fn run(&mut self, call: TransformCall, _: &CancelToken) -> Result<Vec<Named>, TransformError> {
        let input = single(call)?;
        let rows = input.as_array().ok_or_else(|| {
            fail(
                TransformErrorKind::Runtime,
                format!(
                    "to-series needs an array of objects, not {}",
                    crate::pointer::describe(&input)
                ),
            )
        })?;
        let fields = self.series.clone().unwrap_or_else(|| {
            let mut fields: Vec<String> = Vec::new();
            for row in rows.iter().filter_map(Value::as_object) {
                for (key, value) in row {
                    if number(value).is_some()
                        && Some(key) != self.label.as_ref()
                        && !fields.contains(key)
                    {
                        fields.push(key.clone());
                    }
                }
            }
            fields
        });
        let labels: Vec<Value> = rows
            .iter()
            .enumerate()
            .map(|(at, row)| {
                self.label
                    .as_ref()
                    .and_then(|label| row.get(label).cloned())
                    .unwrap_or_else(|| json!(at + 1))
            })
            .collect();
        let series: Vec<Value> = fields
            .iter()
            .map(|field| {
                let values: Vec<Value> = rows
                    .iter()
                    .map(|row| row.get(field).and_then(number).unwrap_or(Value::Null))
                    .collect();
                json!({"name": field, "values": values})
            })
            .collect();
        let value = json!({"labels": labels, "series": series});
        Ok(vec![emit(&self.out.0, &self.out.1, &value)])
    }
}

/// `value` as a chart number: a number, or text that reads as a finite
/// one (as the `csv` builtin's cells are).
fn number(value: &Value) -> Option<Value> {
    match value {
        Value::Number(_) => Some(value.clone()),
        Value::String(text) => text
            .trim()
            .parse::<f64>()
            .ok()
            .and_then(serde_json::Number::from_f64)
            .map(Value::Number),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
