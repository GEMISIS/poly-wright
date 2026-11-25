//! The project's code, read for whether it reads PolyWright's own folder.
//!
//! The project's code never reads `.polywright/`: an item's values reach
//! it through a values file or marked constants
//! ([`polywright_context::bound`]). Live run 7's code named every field
//! while parsing PolyWright's own records. A change that makes code read
//! the folder is refused before it lands ([`crate::code_rules`]).

use std::path::Path;

use crate::roots::Roots;

/// The code files under `root` with their texts
/// ([`crate::references::code_files`], documents left out).
pub(crate) fn code_texts(root: &Path) -> Vec<(String, String)> {
    let files = crate::references::code_files(root);
    files
        .into_iter()
        .filter(|file| !crate::references::document(file))
        .filter_map(|file| {
            let text = crate::references::small_text(&root.join(&file))?;
            Some((file, text))
        })
        .collect()
}

/// The entries of PolyWright's own folder a path built from its name
/// (`join(".polywright", "items")`) reaches into.
const OWN_ENTRIES: [&str; 9] = [
    "items",
    "kinds",
    "panels",
    "local",
    "tasks",
    "agents",
    "conversations",
    "project.toml",
    "decisions",
];

/// The comments a line of code starts with.
const COMMENTS: [&str; 6] = ["#", "//", "--", ";", "/*", "*"];

/// `line` without its trailing comment: cut at the first `#` or `//` that
/// is outside a string and starts a comment (not the `//` of a scheme's
/// `asset://`).
fn code_of(line: &str) -> &str {
    let mut quote: Option<char> = None;
    let mut last = ' ';
    for (at, c) in line.char_indices() {
        match quote {
            Some(open) if c == open && last != '\\' => quote = None,
            Some(_) => {}
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c == '#' => return line.get(..at).unwrap_or(line),
            None if c == '/'
                && line.get(at + 1..).is_some_and(|rest| rest.starts_with('/'))
                && last != ':' =>
            {
                return line.get(..at).unwrap_or(line);
            }
            None => {}
        }
        last = c;
    }
    line
}

/// Whether `code` (a line of code, its comment cut) names a path into
/// PolyWright's own folder: the folder from the project's root in its
/// prefix (`roots`: `asset://.polywright`), the folder's name with a
/// path under it (`.polywright/items/x.yaml`, `.polywright/{kind}`), or
/// its name as a string joined to one of its entries
/// (`join(".polywright", "items")`, `Path(".polywright") / "kinds"`). A
/// mention is none: the name alone, or ending a text
/// (`"never reads .polywright/"`), as a check on the code says it.
fn reads_own_folder(code: &str, roots: &Roots) -> bool {
    let name = polywright_context::MARKER_DIR;
    if let Some(prefix) = &roots.prefix
        && code.contains(&format!("{prefix}{name}"))
    {
        return true;
    }
    let under = code.match_indices(&format!("{name}/")).any(|(at, found)| {
        let next = code
            .get(at + found.len()..)
            .and_then(|rest| rest.chars().next());
        next.is_some_and(|c| c.is_ascii_alphanumeric() || "_{*$".contains(c))
    });
    if under {
        return true;
    }
    ['"', '\''].into_iter().any(|quote| {
        let literal = format!("{quote}{name}{quote}");
        code.match_indices(&literal).any(|(at, found)| {
            let rest = code.get(at + found.len()..).unwrap_or_default();
            let rest = rest.trim_start_matches([')', ' ']);
            let Some(rest) = rest.strip_prefix([',', '/', '+']) else {
                return false;
            };
            let rest = rest.trim_start().trim_start_matches(['"', '\'']);
            OWN_ENTRIES.iter().any(|entry| rest.starts_with(entry))
        })
    })
}

/// Whether `text`, a code file, reads PolyWright's own folder: a line of
/// it, not a comment, names a path into it ([`reads_own_folder`]).
pub(crate) fn reads_own(text: &str, roots: &Roots) -> bool {
    text.lines().any(|line| {
        let line = line.trim_start();
        let comment = COMMENTS.iter().any(|mark| line.starts_with(mark));
        !comment && reads_own_folder(code_of(line), roots)
    })
}

/// The code files among `texts` that read PolyWright's own folder
/// ([`reads_own`]), a gap line each.
pub(crate) fn own_folder_reads(texts: &[(String, String)], roots: &Roots) -> Vec<String> {
    let marker = format!("{}/", polywright_context::MARKER_DIR);
    texts
        .iter()
        .filter(|(_, text)| reads_own(text, roots))
        .map(|(file, _)| {
            format!(
                "{file} reads PolyWright's own {marker} folder, which the project's code never \
                 may: bind the values it needs through a values file or marked constants instead."
            )
        })
        .collect()
}

#[cfg(test)]
mod tests;
