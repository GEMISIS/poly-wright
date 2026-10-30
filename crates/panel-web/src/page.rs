//! What a web view shows ([`WebPage`]) and the ports it has ([`Ports`]).
//!
//! - `video`, `audio` and `model3d` show their built-in page ([`builtin`]),
//!   with their ports ([`Ports::builtin`]). The file they show is the `src`
//!   port's first value, a file reference ([`file_ref`]).
//! - A panel's own page (relative to the panel's folder) or a project folder
//!   served as a site, with the panel bridge's ports when it is bridged
//!   ([`Ports::panel_bridge`]).
//!
//! [`builtin`]: crate::builtin

use std::path::PathBuf;

use panel_spec::mime::{self, Mime, MimePattern};
use serde_json::{Value, json};

use crate::payload::{Payload, PortMode};
use crate::url::encode_component;
use crate::wellknown::{EVENT, FILE_REF};

/// What a media page's `src` takes besides a file reference: the media
/// itself.
const VIDEO: &[&str] = &["video/*", FILE_REF];
/// Every audio type the audio page plays: mp3, wav, flac, ogg, aac, m4a,
/// webm.
const AUDIO: &[&str] = &[
    "audio/mpeg",
    "audio/wav",
    "audio/x-wav",
    "audio/flac",
    "audio/ogg",
    "audio/aac",
    "audio/mp4",
    "audio/webm",
    FILE_REF,
];
/// The models the 3D page shows.
const MODELS: &[&str] = &[
    "model/gltf-binary",
    "model/gltf+json",
    "model/obj",
    "model/stl",
    FILE_REF,
];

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
    /// The ports of the built-in page `name` (`video`, `audio` or
    /// `model3d`); none for any other.
    pub fn builtin(name: &str) -> Self {
        let json = ["application/json"];
        let any = ["*/*"];
        let event = [EVENT];
        let value = |port: &str, mimes: &[&str]| Port::new(port, mimes, PortMode::Value);
        let fire = |port: &str, mimes: &[&str]| Port::new(port, mimes, PortMode::Event);
        let player = |src: &[&str], extra: &[&str]| {
            let mut accepts = vec![
                value("src", src),
                fire("play", &any),
                fire("pause", &any),
                fire("seek", &json),
                value("muted", &json),
            ];
            accepts.extend(extra.iter().map(|port| value(port, &json)));
            let emits = ["time", "state", "duration"].map(|port| value(port, &json));
            let mut emits = emits.to_vec();
            emits.push(fire("click", &event));
            (accepts, emits)
        };
        let (accepts, emits) = match name {
            "video" => player(VIDEO, &["rate"]),
            "audio" => {
                let (accepts, mut emits) = player(AUDIO, &["volume", "loop"]);
                emits.insert(3, value("level", &json));
                (accepts, emits)
            }
            "model3d" => (
                vec![value("src", MODELS), value("select", &json)],
                vec![fire("select", &event), fire("click", &event)],
            ),
            _ => (Vec::new(), Vec::new()),
        };
        Self { accepts, emits }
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

impl WebPage {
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

/// A file reference to the project file `path`.
pub fn file_ref(path: &str) -> Payload {
    let mime = Mime::parse(FILE_REF).unwrap_or(Mime::json());
    Payload::json_as(mime, &json!({"path": path}))
}

#[cfg(test)]
mod tests;
