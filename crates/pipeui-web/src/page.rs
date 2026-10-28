//! What a web element shows ([`WebPage`]) and the ports it has ([`Ports`]),
//! made from a panel document's element ([`WebPage::for_element`]).
//!
//! - `video`, `audio` and `model3d` show their built-in page ([`builtin`]),
//!   with their scalar props in its query and the catalog's ports. A `src`
//!   prop becomes the `src` port's first value, a file reference.
//! - `webview` with `src` shows the panel's own page (relative to the
//!   panel's folder), with the ports it declares plus `ready`; with
//!   `serve` it shows a project folder as a site, with no bridge at all.
//!
//! [`builtin`]: crate::builtin

use std::path::{Path, PathBuf};

use pipeui_core::catalog::{Catalog, ElementSpec, Surface};
use pipeui_core::doc::{DeclaredPorts, Element};
use pipeui_core::mime::{self, Mime, MimePattern};
use pipeui_core::path::project_path_error;
use pipeui_core::payload::{Payload, PortMode};
use pipeui_core::wellknown::FILE_REF;
use serde_json::{Value, json};

use crate::url::encode_component;

/// Where a web view's page comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// A page in the panel's own folder.
    Panel {
        /// The panel's id.
        panel: String,
        /// The folder, relative to the project root, such as
        /// `.polywright/panels/<panel>` in PolyWright.
        folder: String,
        /// The page, relative to the folder, such as `web/index.html`.
        page: String,
    },
    /// A built-in page, with what it is asked to show.
    Builtin {
        /// The page's name, such as `video`.
        name: String,
        /// Its query, without the `?`, already escaped.
        query: String,
    },
    /// A project folder served as a site: read only, with no bridge.
    Site {
        /// The folder, relative to the project root.
        dir: String,
        /// The page it opens on, relative to the folder.
        page: String,
        /// Whether it reloads when its files change.
        live: bool,
    },
}

/// One port of a web view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Port {
    /// Its name.
    pub name: String,
    /// The media types it takes (accepted) or may send (emitted).
    pub mimes: Vec<MimePattern>,
    /// How it delivers.
    pub mode: PortMode,
}

impl Port {
    /// A port named `name` of `mimes` (patterns that don't parse are left
    /// out), delivering as `mode`.
    pub fn new(name: &str, mimes: &[&str], mode: PortMode) -> Self {
        Self {
            name: name.to_owned(),
            mimes: mimes
                .iter()
                .filter_map(|text| MimePattern::parse(text).ok())
                .collect(),
            mode,
        }
    }

    /// Whether it takes (or may send) `mime`.
    pub fn fits(&self, mime: &Mime) -> bool {
        mime::matches(&self.mimes, mime)
    }

    /// The port as the page's bridge sees it: `{"mimes": [...], "mode": ...}`.
    fn to_json(&self) -> Value {
        let mimes: Vec<String> = self.mimes.iter().map(ToString::to_string).collect();
        json!({"mimes": mimes, "mode": self.mode.as_str()})
    }
}

/// The input port a panel's web view is handed its component's slice on
/// (`pw.slice()`, `pw.onChange`).
pub const SLICE_PORT: &str = "slice";

/// The output port a panel's web view proposes mutations on
/// (`pw.propose`).
pub const PROPOSE_PORT: &str = "propose";

/// What a web view accepts and emits.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Ports {
    /// What the host may deliver to it.
    pub accepts: Vec<Port>,
    /// What its page may emit.
    pub emits: Vec<Port>,
}

impl Ports {
    /// The ports the catalog gives `spec`.
    pub fn of_spec(spec: &ElementSpec) -> Self {
        let convert = |ports: &[pipeui_core::catalog::PortSpec]| {
            ports
                .iter()
                .map(|port| Port::new(port.name, port.mimes, port.mode))
                .collect()
        };
        Self {
            accepts: convert(spec.accepts),
            emits: convert(spec.emits),
        }
    }

    /// The ports a webview declared.
    pub fn declared(declared: &DeclaredPorts) -> Self {
        let convert = |ports: &std::collections::BTreeMap<String, pipeui_core::doc::PortDecl>| {
            ports
                .iter()
                .map(|(name, decl)| Port {
                    name: name.clone(),
                    mimes: vec![MimePattern::Exact(decl.mime.clone())],
                    mode: decl.mode,
                })
                .collect()
        };
        Self {
            accepts: convert(&declared.inputs),
            emits: convert(&declared.outputs),
        }
    }

    /// The panel bridge's ports (`window.pw`): the component's slice in,
    /// as a JSON value, and proposed mutations out, as JSON events.
    pub fn panel_bridge() -> Self {
        let json = ["application/json"];
        Self {
            accepts: vec![Port::new(SLICE_PORT, &json, PortMode::Value)],
            emits: vec![Port::new(PROPOSE_PORT, &json, PortMode::Event)],
        }
    }

    /// The accepted port `name`.
    pub fn accept(&self, name: &str) -> Option<&Port> {
        self.accepts.iter().find(|port| port.name == name)
    }

    /// The emitted port `name`.
    pub fn emit(&self, name: &str) -> Option<&Port> {
        self.emits.iter().find(|port| port.name == name)
    }

    /// The ports as the page's bridge sees them:
    /// `{"accepts": {name: port}, "emits": {name: port}}`.
    pub fn to_json(&self) -> Value {
        let side = |ports: &[Port]| {
            ports
                .iter()
                .map(|port| (port.name.clone(), port.to_json()))
                .collect::<serde_json::Map<_, _>>()
        };
        json!({"accepts": side(&self.accepts), "emits": side(&self.emits)})
    }
}

/// One web view: its page, what it may reach, and its ports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebPage {
    /// The instance: unique per element instance in the window, such as
    /// `parts:robot`.
    pub key: String,
    /// The project's root folder.
    pub root: PathBuf,
    /// Where its page comes from.
    pub source: Source,
    /// The project files it may reach at `project/`: paths, or globs such
    /// as `models/**/*.glb`.
    pub files: Vec<String>,
    /// The network origins it declared that the user allowed.
    pub network: Vec<String>,
    /// What it accepts and emits.
    pub ports: Ports,
    /// The first value of each port that has one before anything is
    /// delivered (a `src` prop).
    pub seeds: Vec<(String, Payload)>,
}

/// Where an element sits, for [`WebPage::for_element`].
#[derive(Debug, Clone, Copy)]
pub struct ElementContext<'a> {
    /// The instance key the host gives this element.
    pub key: &'a str,
    /// The panel's id.
    pub panel: &'a str,
    /// The panel's folder, relative to the project root.
    pub folder: &'a str,
    /// The project's root folder.
    pub root: &'a Path,
    /// The network origins the user allowed this panel.
    pub allowed: &'a [String],
    /// The elements the host offers.
    pub catalog: &'a Catalog,
}

/// Props that never go into a built-in page's query.
const NOT_QUERIED: [&str; 3] = ["src", "height", "fill"];

impl WebPage {
    /// The page `element` shows, placed as `cx` says.
    ///
    /// # Errors
    ///
    /// Why it can't be shown in a webview: an unknown or native kind, a
    /// webview with neither `src` nor `serve`, or a path that isn't plain.
    pub fn for_element(cx: &ElementContext<'_>, element: &Element) -> Result<Self, String> {
        let spec = cx
            .catalog
            .get(&element.kind)
            .ok_or_else(|| format!("{} is not an element kind", element.kind))?;
        let Surface::Web(name) = spec.surface else {
            return Err(format!("{} is drawn natively, not in a webview", spec.kind));
        };
        let page = Self {
            key: cx.key.to_owned(),
            root: cx.root.to_path_buf(),
            source: Source::Builtin {
                name: name.to_owned(),
                query: String::new(),
            },
            files: Vec::new(),
            network: Vec::new(),
            ports: Ports::of_spec(spec),
            seeds: Vec::new(),
        };
        match name {
            "webview" => page.webview(cx, element),
            _ => page.builtin(name, spec, element),
        }
    }

    /// `self` as the built-in page `name` showing `element`.
    fn builtin(
        mut self,
        name: &str,
        spec: &ElementSpec,
        element: &Element,
    ) -> Result<Self, String> {
        let query: Vec<String> = spec
            .props
            .iter()
            .filter(|prop| !NOT_QUERIED.contains(&prop.name))
            .filter_map(|prop| {
                let text = match element.prop(prop.name)? {
                    Value::Bool(on) => u8::from(*on).to_string(),
                    Value::String(text) => text.clone(),
                    other => other.to_string(),
                };
                Some(format!("{}={}", prop.name, encode_component(&text)))
            })
            .collect();
        self.source = Source::Builtin {
            name: name.to_owned(),
            query: query.join("&"),
        };
        if let Some(src) = element.prop("src").and_then(Value::as_str) {
            plain(src)?;
            self.seeds.push(("src".to_owned(), file_ref(src)));
        }
        Ok(self)
    }

    /// `self` as the webview `element`: the panel's page, or a site.
    fn webview(mut self, cx: &ElementContext<'_>, element: &Element) -> Result<Self, String> {
        let capabilities = element.prop("capabilities");
        let strings = |name: &str| -> Vec<String> {
            capabilities
                .and_then(|value| value.get(name))
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default()
        };
        self.network = strings("network")
            .into_iter()
            .filter(|origin| cx.allowed.contains(origin))
            .collect();
        self.files = strings("files");
        if let Some(declared) = &element.ports {
            let mut ports = Ports::declared(declared);
            ports.emits.append(&mut self.ports.emits);
            self.ports = ports;
        }
        if let Some(serve) = element.prop("serve") {
            let dir = serve
                .get("dir")
                .and_then(Value::as_str)
                .ok_or("serve needs a \"dir\": the project folder to serve")?;
            let page = serve
                .get("page")
                .and_then(Value::as_str)
                .unwrap_or("index.html");
            self.source = Source::Site {
                dir: site_dir(dir)?,
                page: plain(page)?,
                live: serve.get("live").and_then(Value::as_bool).unwrap_or(false),
            };
            self.files.clear();
            return Ok(self);
        }
        let src = element.prop("src").and_then(Value::as_str).ok_or(
            "a webview needs src (a page in the panel folder) or serve (a project folder)",
        )?;
        self.source = Source::Panel {
            panel: cx.panel.to_owned(),
            folder: cx.folder.to_owned(),
            page: plain(src)?,
        };
        Ok(self)
    }

    /// Whether its page gets the bridge: every page but a served site, and
    /// a served site with the panel bridge's ports ([`Ports::panel_bridge`]).
    pub fn has_bridge(&self) -> bool {
        !matches!(self.source, Source::Site { .. }) || self.ports.accept(SLICE_PORT).is_some()
    }

    /// The instance as a URL path part.
    pub fn segment(&self) -> String {
        encode_component(&self.key)
    }
}

/// `path` when it is a plain relative path.
fn plain(path: &str) -> Result<String, String> {
    match project_path_error(path) {
        None => Ok(path.to_owned()),
        Some(why) => Err(why),
    }
}

/// The folder a site may serve: a plain path outside `.polywright/`,
/// which holds the host's own state, not the project's pages.
fn site_dir(dir: &str) -> Result<String, String> {
    let dir = plain(dir)?;
    let first = dir.split('/').next().unwrap_or_default();
    match first.eq_ignore_ascii_case(".polywright") {
        true => Err(format!(
            "{dir:?} can't be served: .polywright/ belongs to PolyWright; serve a project folder \
             such as site"
        )),
        false => Ok(dir),
    }
}

/// A file reference to the project file `path`.
pub fn file_ref(path: &str) -> Payload {
    let mime = Mime::parse(FILE_REF).unwrap_or(Mime::json());
    Payload::json_as(mime, &json!({"path": path}))
}

#[cfg(test)]
mod tests;
