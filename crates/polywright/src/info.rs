//! `polywright info`: a project's summary, printed without opening a window.
//!
//! The human form is for reading. `--json` prints one object:
//!
//! ```json
//! {
//!   "name": "todo-web",
//!   "root": "/home/me/samples/todo-web",
//!   "polywright_dir": false,
//!   "truncated": false,
//!   "entries": [{ "name": "index.html", "kind": "file" }],
//!   "polywright_version": "0.1.0"
//! }
//! ```
//!
//! `kind` is `dir`, `file` or `other`; directories come first. **The JSON
//! format is unstable before 1.0**: fields may be added, renamed or removed in
//! any release until then.

use std::io::Write;
use std::path::Path;

use anyhow::Context;
use polywright_core::{Entry, EntryKind, Project, ProjectSummary};
use serde::Serialize;

/// How many entries the human form lists before summarizing the rest.
pub const SHOWN_ENTRIES: usize = 10;

/// Open the project at `dir`, read its summary, and write it to `out` as text
/// or, with `json`, as [`InfoJson`].
///
/// Fails if the folder cannot be opened or read, or `out` cannot be written.
pub fn run(dir: &Path, json: bool, out: &mut dyn Write) -> anyhow::Result<()> {
    let summary = Project::open(dir).and_then(|project| project.summary())?;
    let text = if json {
        render_json(&summary)
    } else {
        render_human(&summary)
    };
    out.write_all(text.as_bytes())
        .and_then(|()| out.flush())
        .context("could not write the summary")
}

/// The `--json` document. Unstable before 1.0.
#[derive(Debug, Serialize)]
pub struct InfoJson<'a> {
    /// The project's display name.
    pub name: &'a str,
    /// The project's canonical path, with anything that is not valid Unicode
    /// replaced by U+FFFD.
    pub root: String,
    /// Whether the folder has a `.polywright/` directory.
    pub polywright_dir: bool,
    /// Whether `entries` was cut off at [`polywright_core::MAX_ENTRIES`].
    pub truncated: bool,
    /// The folder's top-level entries, directories first.
    pub entries: &'a [Entry],
    /// The version of PolyWright that wrote this document.
    pub polywright_version: &'static str,
}

impl<'a> InfoJson<'a> {
    /// The document for `summary`.
    pub fn new(summary: &'a ProjectSummary) -> Self {
        Self {
            name: &summary.name,
            root: summary.root.to_string_lossy().into_owned(),
            polywright_dir: summary.polywright_dir,
            truncated: summary.truncated,
            entries: &summary.entries,
            polywright_version: env!("CARGO_PKG_VERSION"),
        }
    }
}

/// `summary` as pretty-printed JSON, ending with a newline.
pub fn render_json(summary: &ProjectSummary) -> String {
    let mut text = serde_json::to_string_pretty(&InfoJson::new(summary))
        .expect("a summary holds only strings and booleans");
    text.push('\n');
    text
}

/// `summary` as text for a person: the name, path, whether `.polywright/`
/// exists, the entry count, and the first [`SHOWN_ENTRIES`] entries.
pub fn render_human(summary: &ProjectSummary) -> String {
    let marker = if summary.polywright_dir {
        "present"
    } else {
        "not present (nothing has been stored for this project yet)"
    };
    let count = summary.entries.len();
    let plus = if summary.truncated { "+" } else { "" };
    let mut text = format!(
        "{name}\n  path:         {root}\n  .polywright/: {marker}\n  entries:      {count}{plus}\n",
        name = summary.name,
        root = summary.root.display(),
    );
    for entry in summary.entries.iter().take(SHOWN_ENTRIES) {
        text.push_str(&format!("    {}\n", entry_label(entry)));
    }
    if count > SHOWN_ENTRIES {
        text.push_str(&format!("    ... and {} more\n", count - SHOWN_ENTRIES));
    }
    text
}

fn entry_label(entry: &Entry) -> String {
    let suffix = match entry.kind {
        EntryKind::Dir => "/",
        EntryKind::File => "",
        EntryKind::Other => " (other)",
    };
    format!("{}{suffix}", entry.name)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn entry(name: &str, kind: EntryKind) -> Entry {
        Entry {
            name: name.to_string(),
            kind,
        }
    }

    fn summary(entries: Vec<Entry>, polywright_dir: bool, truncated: bool) -> ProjectSummary {
        ProjectSummary {
            name: "todo-web".to_string(),
            root: PathBuf::from("/work/todo-web"),
            polywright_dir,
            entries,
            truncated,
        }
    }

    #[test]
    fn human_output_lists_the_basics_and_every_kind() {
        let s = summary(
            vec![
                entry("src", EntryKind::Dir),
                entry("index.html", EntryKind::File),
                entry("link", EntryKind::Other),
            ],
            false,
            false,
        );
        let path = PathBuf::from("/work/todo-web");
        assert_eq!(
            render_human(&s),
            format!(
                "todo-web\n  path:         {}\n  .polywright/: not present (nothing has been \
                 stored for this project yet)\n  entries:      3\n    src/\n    index.html\n    \
                 link (other)\n",
                path.display()
            )
        );
    }

    #[test]
    fn human_output_summarizes_long_and_truncated_folders() {
        let entries: Vec<Entry> = (0..SHOWN_ENTRIES + 2)
            .map(|i| entry(&format!("f{i:02}"), EntryKind::File))
            .collect();
        let text = render_human(&summary(entries, true, true));
        assert!(text.contains("  .polywright/: present\n"), "{text}");
        assert!(text.contains("  entries:      12+\n"), "{text}");
        assert!(text.contains("    f09\n"), "{text}");
        assert!(!text.contains("f10"), "{text}");
        assert!(text.ends_with("    ... and 2 more\n"), "{text}");
    }

    #[test]
    fn json_output_has_the_documented_fields() {
        let s = summary(vec![entry("src", EntryKind::Dir)], true, false);
        let text = render_json(&s);
        assert!(text.ends_with("}\n"), "{text}");
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(
            value,
            serde_json::json!({
                "name": "todo-web",
                "root": PathBuf::from("/work/todo-web").to_string_lossy(),
                "polywright_dir": true,
                "truncated": false,
                "entries": [{ "name": "src", "kind": "dir" }],
                "polywright_version": env!("CARGO_PKG_VERSION"),
            })
        );
    }
}
