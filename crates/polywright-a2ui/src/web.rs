//! The web components (contract §16.8): `WebView`, the escape hatch for what
//! the native catalog cannot show yet, and `Model3D`, the common 3D case,
//! drawn by PolyWright's own viewer page so an agent writes no HTML. Both
//! are ordinary components: anywhere in a panel's tree, several per panel.
//!
//! ```json
//! {"id": "map", "component": "WebView",
//!  "src": ".polywright/panels/routes/index.html",
//!  "note": "No native map yet", "aspect": "16:9",
//!  "capabilities": {"network": ["https://tile.openstreetmap.org"],
//!                   "files": ["data/routes.json", "models/**/*.glb"]}}
//! {"id": "robot", "component": "Model3D", "file": "models/robot.glb",
//!  "height": 420, "details": {"arm": {"text": "The arm", "file": "cad/arm.step"}}}
//! ```
//!
//! A WebView's page lives in its panel's folder; what it may reach beyond
//! that is declared here, and the host checks every request against it
//! again. `capabilities.files` entries are project paths or globs (`*`
//! within a part, `**` across parts, `?` for one character).

use std::collections::BTreeMap;

use serde_json::Value;

use crate::document::{Props, describe, invalid};
use crate::{A2uiError, Aspect, ComponentKind, ViewSize, WebCapabilities, files};

/// The folders a web panel's page may live in, each followed by the panel's
/// own folder: `.polywright/panels/<id>/` or `.polywright/local/panels/<id>/`.
pub const PANEL_ROOTS: [&str; 2] = [".polywright/panels/", ".polywright/local/panels/"];

/// The most network origins a WebView may declare.
pub const MAX_ORIGINS: usize = 16;

/// The most file entries (paths or globs) a WebView may declare.
pub const MAX_FILES: usize = 64;

/// A web view's or 3D model's height when it names none, in logical pixels.
pub const DEFAULT_HEIGHT: u32 = 360;

/// The shortest height allowed.
pub const MIN_HEIGHT: u32 = 120;

/// The tallest height allowed.
pub const MAX_HEIGHT: u32 = 2000;

/// The 3D files `Model3D` shows, by extension.
pub const MODEL_EXTENSIONS: [&str; 4] = ["glb", "gltf", "obj", "stl"];

/// A WebView's shape, for messages.
const WEB_VIEW: &str = r#"{"id": "map", "component": "WebView", "src": ".polywright/panels/<panel-id>/index.html", "note": "why no native component fits", "capabilities": {"network": ["https://..."], "files": ["data/x.json", "models/**/*.glb"]}}"#;

/// A Model3D's details, for messages.
const MODEL_DETAILS: &str = r#"an object keyed by mesh or node name, such as {"arm": {"text": "The arm", "file": "cad/arm.step"}}"#;

/// Why `path` can't name a project file, or `None` when it can: the file
/// binding rules (relative, `/`-separated, no `.` or `..` parts, no drive,
/// not inside `.git/` or `.polywright/worktrees/`).
pub fn project_path_error(path: &str) -> Option<String> {
    files::check(path)
        .err()
        .map(|why| format!("{path:?} can't be used: {why}; {}", files::RULE))
}

/// The panel folder `src` lives in (`.polywright/panels/<id>` or
/// `.polywright/local/panels/<id>`) and the panel id, when `src` is a page in
/// one: a project path whose folder is a panel id, with an `.html` file
/// below it.
pub fn panel_folder(src: &str) -> Option<(String, String)> {
    if project_path_error(src).is_some() || !src.ends_with(".html") {
        return None;
    }
    PANEL_ROOTS.iter().find_map(|root| {
        let (id, page) = src.strip_prefix(root)?.split_once('/')?;
        (is_panel_id(id) && !page.is_empty()).then(|| (format!("{root}{id}"), id.to_owned()))
    })
}

/// Whether `id` can name a panel: 1-64 lowercase ASCII letters, digits and
/// dashes.
pub fn is_panel_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// Whether `origin` is an `https://` origin: a lowercase host of letters,
/// digits, dots and dashes, an optional port, and no path, query or user.
pub fn is_https_origin(origin: &str) -> bool {
    let Some(rest) = origin.strip_prefix("https://") else {
        return false;
    };
    let (host, port) = match rest.split_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (rest, None),
    };
    let host_ok = !host.is_empty()
        && !host.starts_with('.')
        && !host.ends_with('.')
        && !host.contains("..")
        && host
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'-');
    let port_ok = port.is_none_or(|port| {
        !port.is_empty() && port.len() <= 5 && port.bytes().all(|b| b.is_ascii_digit())
    });
    host_ok && port_ok
}

/// Whether `glob` matches `path`, part by part: `*` is any run of
/// characters within a part, `?` one character, and a `**` part any number
/// of parts. Without wildcards it is an exact match.
pub fn glob_matches(glob: &str, path: &str) -> bool {
    let globs: Vec<&str> = glob.split('/').collect();
    let parts: Vec<&str> = path.split('/').collect();
    parts_match(&globs, &parts)
}

/// Whether the glob parts `globs` match the path parts `parts`.
fn parts_match(globs: &[&str], parts: &[&str]) -> bool {
    match globs.split_first() {
        None => parts.is_empty(),
        Some((&"**", rest)) => (0..=parts.len()).any(|skip| parts_match(rest, &parts[skip..])),
        Some((glob, rest)) => parts.split_first().is_some_and(|(part, others)| {
            part_matches(glob.as_bytes(), part.as_bytes()) && parts_match(rest, others)
        }),
    }
}

/// Whether one glob part matches one path part.
fn part_matches(glob: &[u8], part: &[u8]) -> bool {
    match glob.split_first() {
        None => part.is_empty(),
        Some((b'*', rest)) => (0..=part.len()).any(|skip| part_matches(rest, &part[skip..])),
        Some((b'?', rest)) => part
            .split_first()
            .is_some_and(|(_, others)| part_matches(rest, others)),
        Some((byte, rest)) => part
            .split_first()
            .is_some_and(|(first, others)| first == byte && part_matches(rest, others)),
    }
}

/// Whether a WebView that declared `files` may reach `path`: `path` is a
/// project path and one entry names it or matches it.
pub fn declares(files: &[String], path: &str) -> bool {
    project_path_error(path).is_none() && files.iter().any(|entry| glob_matches(entry, path))
}

/// Whether `file` is a 3D file `Model3D` shows.
pub fn is_model_file(file: &str) -> bool {
    file.rsplit_once('.').is_some_and(|(_, extension)| {
        MODEL_EXTENSIONS.contains(&extension.to_ascii_lowercase().as_str())
    })
}

impl Props<'_> {
    /// A WebView.
    pub(crate) fn web_view(&self) -> Result<ComponentKind, A2uiError> {
        let src = match self.required("src", "the page's path in the project")? {
            Value::String(src) => src.clone(),
            other => return Err(self.wrong("src", "the page's path in the project", other)),
        };
        if panel_folder(&src).is_none() {
            let why = project_path_error(&src).unwrap_or_else(|| {
                "the page must be an .html file in the panel's own folder, \
                 .polywright/panels/<panel-id>/ (or .polywright/local/panels/<panel-id>/)"
                    .to_owned()
            });
            return Err(invalid(format!(
                "component {:?} (WebView): \"src\" {src:?} can't be a web panel's page: {why}. \
                 A WebView looks like {WEB_VIEW}",
                self.id
            )));
        }
        let want = "a sentence saying why no native component fits (it doubles as a request for \
                    one)";
        let note = match self.required("note", want)? {
            Value::String(note) if !note.trim().is_empty() => note.clone(),
            other => return Err(self.wrong("note", want, other)),
        };
        let capabilities = match self.fields.get("capabilities") {
            None | Some(Value::Null) => WebCapabilities::default(),
            Some(Value::Object(capabilities)) => self.capabilities(capabilities)?,
            Some(other) => return Err(self.wrong("capabilities", "an object", other)),
        };
        Ok(ComponentKind::WebView {
            src,
            note,
            capabilities,
            size: self.size()?,
        })
    }

    /// A Model3D.
    pub(crate) fn model_3d(&self) -> Result<ComponentKind, A2uiError> {
        let want = r#"a .glb, .gltf, .obj or .stl file in the project, such as "models/robot.glb" or {"file": "models/robot.glb"}"#;
        let value = self.required("file", want)?;
        let file = match value {
            Value::String(file) => file,
            Value::Object(binding) => match binding.get("file") {
                Some(Value::String(file)) if binding.len() == 1 => file,
                _ => return Err(self.wrong("file", want, value)),
            },
            other => return Err(self.wrong("file", want, other)),
        };
        if let Some(why) = project_path_error(file) {
            return Err(invalid(format!(
                "component {:?} (Model3D): \"file\" {why}",
                self.id
            )));
        }
        if !is_model_file(file) {
            return Err(self.wrong("file", want, value));
        }
        let toolbar = match self.fields.get("toolbar") {
            None => true,
            Some(Value::Bool(toolbar)) => *toolbar,
            Some(other) => return Err(self.wrong("toolbar", "true or false", other)),
        };
        let mut details = BTreeMap::new();
        match self.fields.get("details") {
            None => {}
            Some(Value::Object(parts)) => {
                for (part, detail) in parts {
                    details.insert(part.clone(), self.detail(part, detail)?);
                }
            }
            Some(other) => return Err(self.wrong("details", MODEL_DETAILS, other)),
        }
        Ok(ComponentKind::Model3D {
            file: file.clone(),
            size: self.size()?,
            toolbar,
            details,
        })
    }

    /// A WebView's or Model3D's `height` or `aspect`, the default height
    /// when it has neither.
    fn size(&self) -> Result<ViewSize, A2uiError> {
        let height_want = format!("a number of pixels from {MIN_HEIGHT} to {MAX_HEIGHT}");
        let aspect_want = r#"one of "16:9", "4:3" or "1:1""#;
        match (self.fields.get("height"), self.fields.get("aspect")) {
            (Some(_), Some(_)) => Err(invalid(format!(
                "component {:?} ({}) has both \"height\" and \"aspect\"; give one: its width is \
                 always its container's",
                self.id, self.type_name
            ))),
            (Some(height), None) => match height.as_f64() {
                Some(pixels)
                    if (f64::from(MIN_HEIGHT)..=f64::from(MAX_HEIGHT)).contains(&pixels) =>
                {
                    Ok(ViewSize::Height(pixels.round() as u32))
                }
                _ => Err(self.wrong("height", &height_want, height)),
            },
            (None, Some(aspect)) => match aspect.as_str() {
                Some("16:9") => Ok(ViewSize::Aspect(Aspect::Wide)),
                Some("4:3") => Ok(ViewSize::Aspect(Aspect::Standard)),
                Some("1:1") => Ok(ViewSize::Aspect(Aspect::Square)),
                _ => Err(self.wrong("aspect", aspect_want, aspect)),
            },
            (None, None) => Ok(ViewSize::Height(DEFAULT_HEIGHT)),
        }
    }

    /// A WebView's `capabilities`: only `network` and `files`, each a list.
    fn capabilities(
        &self,
        fields: &serde_json::Map<String, Value>,
    ) -> Result<WebCapabilities, A2uiError> {
        let id = self.id;
        let refused = |why: String| {
            invalid(format!(
                "component {id:?} (WebView): \"capabilities\" {why}"
            ))
        };
        if let Some(unknown) = fields
            .keys()
            .find(|key| *key != "network" && *key != "files")
        {
            return Err(refused(format!(
                "has {unknown:?}, which a web view can't be given; it may declare only \
                 \"network\" (https origins) and \"files\" (project paths or globs)"
            )));
        }
        let list = |key: &str, limit: usize| -> Result<Vec<String>, A2uiError> {
            let items = match fields.get(key) {
                None | Some(Value::Null) => return Ok(Vec::new()),
                Some(Value::Array(items)) => items,
                Some(other) => {
                    return Err(refused(format!(
                        "{key:?} must be a list of strings; got {}",
                        describe(other)
                    )));
                }
            };
            if items.len() > limit {
                return Err(refused(format!(
                    "{key:?} lists {} entries; at most {limit} are allowed",
                    items.len()
                )));
            }
            let mut out: Vec<String> = Vec::with_capacity(items.len());
            for item in items {
                let Value::String(text) = item else {
                    return Err(refused(format!(
                        "{key:?} must be a list of strings; got {}",
                        describe(item)
                    )));
                };
                if !out.contains(text) {
                    out.push(text.clone());
                }
            }
            Ok(out)
        };
        let network = list("network", MAX_ORIGINS)?;
        if let Some(bad) = network.iter().find(|origin| !is_https_origin(origin)) {
            return Err(refused(format!(
                "\"network\" lists {bad:?}; each entry is an https origin with no path, such as \
                 \"https://tile.openstreetmap.org\""
            )));
        }
        let files = list("files", MAX_FILES)?;
        for file in &files {
            if let Some(why) = project_path_error(file) {
                return Err(refused(format!("\"files\" lists {why}")));
            }
        }
        Ok(WebCapabilities { network, files })
    }
}
