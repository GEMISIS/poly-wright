//! The element catalog: the one source of truth for what elements exist,
//! the ports each accepts and emits, and the props each takes. The JSON
//! Schema, the agent guide and the docs are generated from it, and a
//! renderer is complete when it draws every kind in it.
//!
//! # Conventions every renderer and the engine rely on
//!
//! - **Ports are per direction.** `accepts` and `emits` are separate
//!   namespaces: `text_input` accepts `value` (to set it) and emits `value`
//!   (when the user commits).
//! - **The single data input is `value`.** An element fed one thing names
//!   that port `value` (`text.value`, `table.value`, `badge.value`); media
//!   elements name theirs `src`; `log` names its stream `append`.
//! - **Click everywhere.** Every non-input element emits `click`
//!   (`vnd.pipeui.event+json`, event mode, with modifiers and, where
//!   meaningful, a `hit`); inputs ([`INPUT_KINDS`]) keep their own value
//!   events.
//! - **Static props seed ports.** A prop named like an accepted port is
//!   that port's value until a pipe delivers one (`button`'s `label`,
//!   `video`'s `src`). `text`, `markdown` and `code` take their literal
//!   content as the `text` prop, which seeds `value`.
//! - **Web surfaces** ([`Surface::Web`]) can't sit inside `scroll` and take
//!   `height` or `fill`.

mod baseline;
pub mod nodes;

use serde_json::{Value, json};

use crate::payload::PortMode;

/// Element kinds that take user input and therefore emit value events
/// instead of `click`. `webview` emits only its declared ports and `ready`.
pub const INPUT_KINDS: [&str; 7] = [
    "button",
    "text_input",
    "number",
    "toggle",
    "select",
    "form",
    "webview",
];

/// One port an element accepts or emits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PortSpec {
    /// Its name, unique per direction on the element.
    pub name: &'static str,
    /// The media type patterns ([`crate::mime::MimePattern`]) it accepts,
    /// or the types it may emit.
    pub mimes: &'static [&'static str],
    /// How it delivers.
    pub mode: PortMode,
    /// What it is for, one sentence, for the guide.
    pub doc: &'static str,
}

/// What a prop takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PropType {
    /// A string.
    String,
    /// `true` or `false`.
    Bool,
    /// An integer within a range.
    Integer {
        /// The least allowed.
        min: i64,
        /// The most allowed.
        max: i64,
    },
    /// Any number.
    Number,
    /// One of these strings.
    Enum(&'static [&'static str]),
    /// A path relative to the panel folder (`web/index.html`) or a project
    /// path, as the prop's doc says.
    Path,
    /// A list of project paths or globs.
    Globs,
    /// The name of a schema in the document's `schemas`.
    Schema,
    /// A list of strings.
    Strings,
    /// Any JSON, shaped as the doc says.
    Json,
}

/// One prop an element takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PropSpec {
    /// Its key.
    pub name: &'static str,
    /// What it takes.
    pub ty: PropType,
    /// Whether the element needs it.
    pub required: bool,
    /// What it does, one sentence, for the guide.
    pub doc: &'static str,
}

/// How an element is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Surface {
    /// By the native renderer (pipeui-egui).
    Native,
    /// In a webview, by the builtin page with this name (`video`, `audio`,
    /// `model3d`) or, for `webview`, by the panel's own page.
    Web(&'static str),
}

/// What children an element takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Children {
    /// None: a leaf.
    None,
    /// Any number.
    Any,
    /// Exactly this many.
    Exactly(usize),
}

/// One element kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ElementSpec {
    /// The `kind` a document names it by.
    pub kind: &'static str,
    /// What it is for, one sentence.
    pub summary: &'static str,
    /// The ports it accepts.
    pub accepts: &'static [PortSpec],
    /// The ports it emits.
    pub emits: &'static [PortSpec],
    /// The props it takes (besides `kind`, `id` and `children`).
    pub props: &'static [PropSpec],
    /// How it is drawn.
    pub surface: Surface,
    /// What children it takes.
    pub children: Children,
    /// A minimal JSON example, as it appears in a document's `ui`.
    pub example: &'static str,
}

impl ElementSpec {
    /// An accepted port by name.
    pub fn accept(&self, name: &str) -> Option<&'static PortSpec> {
        self.accepts.iter().find(|port| port.name == name)
    }

    /// An emitted port by name.
    pub fn emit(&self, name: &str) -> Option<&'static PortSpec> {
        self.emits.iter().find(|port| port.name == name)
    }

    /// A prop by name.
    pub fn prop(&self, name: &str) -> Option<&'static PropSpec> {
        self.props.iter().find(|prop| prop.name == name)
    }

    /// Whether it takes children.
    pub fn is_container(&self) -> bool {
        self.children != Children::None
    }
}

/// The elements a host offers: the baseline plus its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Catalog {
    /// In order: the baseline's, then each extension's.
    specs: Vec<ElementSpec>,
}

impl Catalog {
    /// Every baseline element.
    pub fn baseline() -> Self {
        Self {
            specs: baseline::SPECS.to_vec(),
        }
    }

    /// Add a host's elements (PolyWright's `diagram`). A spec whose kind is
    /// already present replaces it in place.
    pub fn extend(&mut self, specs: &[ElementSpec]) {
        for spec in specs {
            match self.specs.iter_mut().find(|have| have.kind == spec.kind) {
                Some(have) => *have = *spec,
                None => self.specs.push(*spec),
            }
        }
    }

    /// The spec for `kind`.
    pub fn get(&self, kind: &str) -> Option<&ElementSpec> {
        self.specs.iter().find(|spec| spec.kind == kind)
    }

    /// Every spec, in order.
    pub fn specs(&self) -> &[ElementSpec] {
        &self.specs
    }

    /// Every kind, in order (for did-you-mean).
    pub fn kinds(&self) -> Vec<&'static str> {
        self.specs.iter().map(|spec| spec.kind).collect()
    }

    /// The JSON Schema (2020-12) of a panel document using this catalog.
    pub fn json_schema(&self) -> Value {
        json!({
            "$schema": "https://json-schema.org/draft/2020-12/schema",
            "title": "pipeui panel",
            "type": "object",
            "required": ["pipeui", "id", "title", "ui"],
            "properties": {
                "pipeui": {"const": crate::doc::VERSION},
                "id": {"type": "string", "pattern": "^[a-z0-9-]{1,64}$"},
                "title": {"type": "string"},
                "description": {"type": "string"},
                "schemas": {"type": "object"},
                "ui": {"$ref": "#/$defs/element"},
                "sources": {"type": "object"},
                "transforms": {"type": "object"},
                "commands": {"type": "object"},
                "sinks": {"type": "object"},
                "pipes": {"type": "array"}
            },
            "$defs": {
                "element": {
                    "type": "object",
                    "required": ["kind"],
                    "properties": {
                        "kind": {"enum": self.kinds()},
                        "id": {"type": "string"},
                        "children": {"type": "array", "items": {"$ref": "#/$defs/element"}}
                    }
                }
            }
        })
    }

    /// The agent guide: every element with its ports and props.
    pub fn guide(&self) -> String {
        let mut out = String::from("# Elements\n");
        for spec in &self.specs {
            out.push_str(&format!("\n## {}\n{}\n", spec.kind, spec.summary));
            out.push_str(&format!("accepts: {}\n", ports(spec.accepts)));
            out.push_str(&format!("emits: {}\n", ports(spec.emits)));
            let props: Vec<String> = spec
                .props
                .iter()
                .map(|p| format!("{}{}", p.name, if p.required { "*" } else { "" }))
                .collect();
            out.push_str(&format!("props: {}\n", list(&props)));
            out.push_str(&format!("example: {}\n", spec.example));
        }
        out
    }

    /// The catalog as a Markdown table, for the docs.
    pub fn markdown(&self) -> String {
        let mut out = String::from("| Kind | Accepts | Emits |\n|---|---|---|\n");
        for spec in &self.specs {
            out.push_str(&format!(
                "| {} | {} | {} |\n",
                spec.kind,
                ports(spec.accepts),
                ports(spec.emits)
            ));
        }
        out
    }
}

/// `name (mode: mimes)` for each port, or `none`.
fn ports(ports: &[PortSpec]) -> String {
    let items: Vec<String> = ports
        .iter()
        .map(|p| format!("{} ({}: {})", p.name, p.mode.as_str(), p.mimes.join(", ")))
        .collect();
    list(&items)
}

/// `items` joined with `, `, or `none`.
fn list(items: &[String]) -> String {
    if items.is_empty() {
        "none".to_owned()
    } else {
        items.join(", ")
    }
}

#[cfg(test)]
mod tests;
