//! What a web panel's page asks of the project (contract §16.8), answered by
//! the project's service, off the UI thread.
//!
//! The host checks each request against what the panel declared before it
//! becomes a [`crate::Command::WebPanel`]; [`answer`] checks again here,
//! against the disk: a read stays inside the project (symbolic links
//! included), a read is text of at most [`READ_CAP`] bytes, and a panel's
//! data lives only in its own folder, `<folder>/data.json`.

use std::io::{self, Read};
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::files::write_atomic;
use crate::project_file::{in_git, in_git_refusal};

/// The most a `readFile` returns, and the most `setData` writes, in bytes.
pub const READ_CAP: u64 = 1024 * 1024;

/// The file in a panel's folder its `data()` and `setData()` use.
pub const DATA_FILE: &str = "data.json";

/// A web panel's request that needs the project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WebCall {
    /// Read a declared project file as text.
    ReadFile(String),
    /// Read the panel's own `data.json` (`null` when there is none).
    Data,
    /// Replace the panel's own `data.json`.
    SetData(Value),
}

/// Whether `folder` is the panel `view`'s own folder,
/// `.polywright/panels/<view>` or `.polywright/local/panels/<view>`.
pub fn is_panel_folder(folder: &str, view: &str) -> bool {
    folder == format!(".polywright/panels/{view}")
        || folder == format!(".polywright/local/panels/{view}")
}

/// Answer `call` for a web view in the panel `view`, whose page's folder
/// is `folder` (`None` for one of PolyWright's own pages), in the project
/// at `root`.
///
/// # Errors
///
/// Why the request can't be answered, in words the page can show: data asked
/// for outside the panel's own folder, a path outside the project, a file
/// that is missing, too large or not text, or data that is not JSON or too
/// large.
pub fn answer(
    root: &Path,
    view: &str,
    folder: Option<&str>,
    call: &WebCall,
) -> Result<Value, String> {
    let data = || match folder {
        Some(folder) if is_panel_folder(folder, view) => data_file(root, folder),
        Some(folder) => Err(format!("{folder} is not the {view} panel's folder")),
        None => Err("only a panel's own pages keep data".to_owned()),
    };
    match call {
        WebCall::ReadFile(path) => read_text(root, path).map(Value::String),
        WebCall::Data => read_data(&data()?),
        WebCall::SetData(value) => write_data(&data()?, value),
    }
}

/// `path` inside the project at `root`, following links, or why not: one
/// that leads outside the project, or into `.git` in any letter case, is
/// refused.
pub fn contained(root: &Path, path: &str) -> Result<PathBuf, String> {
    let root = dunce::canonicalize(root).map_err(|e| format!("the project can't be read: {e}"))?;
    let full = dunce::canonicalize(root.join(path)).map_err(|e| match e.kind() {
        io::ErrorKind::NotFound => format!("{path} doesn't exist"),
        _ => format!("{path} can't be read: {e}"),
    })?;
    match full.strip_prefix(&root).ok().map(in_git) {
        Some(false) => Ok(full),
        Some(true) => Err(in_git_refusal(path)),
        None => Err(format!("{path} leads outside the project")),
    }
}

/// The panel's data file in its folder `folder`, as long as the folder,
/// and the file once it is there, stay inside the project and the folder
/// once links are followed. Before the folder is there, the deepest part of
/// it that is there must stay inside, since writing the file makes the
/// rest.
fn data_file(root: &Path, folder: &str) -> Result<PathBuf, String> {
    let file = format!("{folder}/{DATA_FILE}");
    let there = |path: &&str| root.join(path).symlink_metadata().is_ok();
    if there(&file.as_str()) {
        let inside = contained(root, folder)?;
        let full = contained(root, &file)?;
        return match full.parent() == Some(inside.as_path()) {
            true => Ok(full),
            false => Err(format!("{DATA_FILE} leads outside the panel's folder")),
        };
    }
    let mut parts = std::iter::successors(Some(folder), |prefix| {
        prefix.rsplit_once('/').map(|(up, _)| up)
    });
    if let Some(deepest) = parts.find(there) {
        contained(root, deepest)?;
    }
    Ok(root.join(file))
}

/// The text of `path`, at most [`READ_CAP`] bytes.
fn read_text(root: &Path, path: &str) -> Result<String, String> {
    let full = contained(root, path)?;
    let bytes = capped(&full, path)?;
    String::from_utf8(bytes).map_err(|_| format!("{path} isn't text"))
}

/// The bytes of `full` (shown as `name`), refused past [`READ_CAP`]. At
/// most one byte past the cap is ever read.
fn capped(full: &Path, name: &str) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    std::fs::File::open(full)
        .and_then(|file| file.take(READ_CAP + 1).read_to_end(&mut bytes))
        .map_err(|e| format!("{name} can't be read: {e}"))?;
    match bytes.len() as u64 > READ_CAP {
        true => Err(too_large(name)),
        false => Ok(bytes),
    }
}

/// The panel's data: `null` before any is written.
fn read_data(file: &Path) -> Result<Value, String> {
    if !file.exists() {
        return Ok(Value::Null);
    }
    let bytes = capped(file, DATA_FILE)?;
    serde_json::from_slice(&bytes).map_err(|e| format!("{DATA_FILE} isn't valid JSON: {e}"))
}

/// Replace the panel's data with `value`, pretty-printed.
fn write_data(file: &Path, value: &Value) -> Result<Value, String> {
    let mut text = serde_json::to_string_pretty(value).unwrap_or_default();
    text.push('\n');
    if text.len() as u64 > READ_CAP {
        return Err(too_large(DATA_FILE));
    }
    match write_atomic(file, text.as_bytes()) {
        Ok(()) => Ok(Value::Null),
        Err(e) => Err(format!("{DATA_FILE} couldn't be saved: {e}")),
    }
}

/// Why `name` is not read or written.
fn too_large(name: &str) -> String {
    format!("{name} is larger than the 1 MB limit")
}

#[cfg(test)]
mod tests;
