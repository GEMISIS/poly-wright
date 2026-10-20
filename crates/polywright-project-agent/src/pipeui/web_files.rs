//! Which changed project files the window's web host hears about: those
//! a running panel's web surfaces serve (inside a `webview`'s `serve`
//! folder) or declare (its `capabilities.files`), and pictures, whose
//! cached textures go stale. Nothing else is sent, so a build writing
//! `target/` or an install filling `node_modules/` costs the UI nothing.

use pipeui_core::path::glob_matches;
use serde_json::Value;

use crate::pictures::is_project_image;

/// Folders whose changes never reach the UI as pictures: build output and
/// installed packages (`.git` is never watched at all).
const NOISE: [&str; 3] = ["target", "node_modules", ".git"];

/// What the running panels' web surfaces watch.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct WebFiles {
    /// The folders they serve, relative to the project root.
    dirs: Vec<String>,
    /// The files they declare: paths or globs.
    globs: Vec<String>,
}

impl WebFiles {
    /// What the `webview` elements anywhere in `docs`' UI trees watch.
    pub(crate) fn of<'a>(docs: impl Iterator<Item = &'a Value>) -> Self {
        let mut files = Self::default();
        let mut stack: Vec<&Value> = docs.filter_map(|doc| doc.get("ui")).collect();
        while let Some(value) = stack.pop() {
            match value {
                Value::Object(map) => {
                    if map.get("kind").and_then(Value::as_str) == Some("webview") {
                        files.add(value);
                    }
                    stack.extend(map.values());
                }
                Value::Array(items) => stack.extend(items),
                _ => {}
            }
        }
        files
    }

    /// Note what the `webview` element `element` serves and declares.
    fn add(&mut self, element: &Value) {
        let dir = element.pointer("/serve/dir").and_then(Value::as_str);
        if let Some(dir) = dir {
            self.dirs.push(dir.trim_end_matches('/').to_owned());
        }
        let declared = element
            .pointer("/capabilities/files")
            .and_then(Value::as_array);
        let globs = declared.into_iter().flatten().filter_map(Value::as_str);
        self.globs.extend(globs.map(str::to_owned));
    }

    /// Whether a change to `path` matters to the UI.
    pub(crate) fn relevant(&self, path: &str) -> bool {
        let served = self.dirs.iter().any(|dir| {
            path.strip_prefix(dir.as_str())
                .is_some_and(|rest| rest.starts_with('/'))
        });
        let declared = self.globs.iter().any(|glob| glob_matches(glob, path));
        let noise = path.split('/').any(|part| NOISE.contains(&part));
        served || declared || (is_project_image(path) && !noise)
    }

    /// The paths of `paths` that matter to the UI.
    pub(crate) fn filter(&self, paths: Vec<String>) -> Vec<String> {
        paths
            .into_iter()
            .filter(|path| self.relevant(path))
            .collect()
    }
}

#[cfg(test)]
mod tests;
