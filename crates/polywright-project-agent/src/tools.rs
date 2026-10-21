//! The Project Agent's local tools: read-only views of the project folder,
//! confined to its root, plus parsing a tool call's arguments.
//!
//! Every path an agent names is relative to the project root. Absolute paths
//! and `..` are refused outright, and what remains is canonicalized and must
//! still be inside the root, so a symlink cannot lead out of it. Nothing
//! inside git's own directory or PolyWright's state (transcripts, task
//! records, worktrees) is read, whatever the letter case. Walks (search, the
//! context tree, directory listings) skip those, build output and
//! dependencies, and never follow symlinks. The callers run these on
//! blocking threads, never on the async reactor.

use std::fs::DirEntry;
use std::path::{Component, Path, PathBuf};

use polywright_backend::tools::{ListDirArgs, ReadFileArgs, SearchFilesArgs};
use serde::de::DeserializeOwned;
use serde_json::Value;

/// Names, in lower case, that the tools never read or walk into, at any
/// depth: git's internals and PolyWright's own state.
pub(crate) const PRIVATE: [&str; 2] = [".git", ".polywright"];

/// Directory names no walk descends into, at any depth: build output and
/// dependencies.
pub(crate) const SKIPPED_DIRS: [&str; 5] = ["node_modules", "target", ".venv", "dist", "build"];

/// The tools' size limits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Limits {
    /// Lines `read_file` returns when the call does not say.
    pub(crate) read_lines: usize,
    /// The most lines one `read_file` call returns.
    pub(crate) read_max_lines: usize,
    /// The most bytes of output one `read_file` call returns.
    pub(crate) read_output_bytes: usize,
    /// The largest file `read_file` opens.
    pub(crate) read_file_bytes: u64,
    /// Longer lines are cut to this many characters.
    pub(crate) line_chars: usize,
    /// The most entries `list_dir` returns.
    pub(crate) list_entries: usize,
    /// Matches `search_files` returns when the call does not say.
    pub(crate) search_results: usize,
    /// The most matches one `search_files` call returns.
    pub(crate) search_max_results: usize,
    /// The most files one search reads.
    pub(crate) search_files: usize,
    /// Larger files are not searched.
    pub(crate) search_file_bytes: u64,
    /// A match's text is cut to this many characters.
    pub(crate) match_chars: usize,
    /// The most entries in the context's project tree.
    pub(crate) tree_entries: usize,
}

/// The limits the service runs with.
pub(crate) const LIMITS: Limits = Limits {
    read_lines: 400,
    read_max_lines: 2000,
    read_output_bytes: 64 * 1024,
    read_file_bytes: 16 * 1024 * 1024,
    line_chars: 2000,
    list_entries: 500,
    search_results: 50,
    search_max_results: 200,
    search_files: 5000,
    search_file_bytes: 1024 * 1024,
    match_chars: 200,
    tree_entries: 300,
};

/// Parse a tool call's `arguments` into its argument type, or say what is
/// wrong in words the model can act on, quoting the tool's schema.
pub(crate) fn parse<T: DeserializeOwned>(
    tool: &str,
    arguments: &Value,
    schema: &Value,
) -> Result<T, String> {
    match serde_json::from_value(arguments.clone()) {
        Ok(args) => Ok(args),
        Err(error) => Err(format!(
            "Invalid arguments for {tool}: {error}. Call {tool} again with arguments that match \
             its schema: {schema}"
        )),
    }
}

/// Resolve `relative` inside `root`, which must already be canonical.
/// Returns the canonical path and the relative path as shown to the agent,
/// with `/` separators (`.` for the root itself).
pub(crate) fn confine(root: &Path, relative: &str) -> Result<(PathBuf, String), String> {
    let wanted = Path::new(relative.trim());
    for component in wanted.components() {
        match component {
            Component::Prefix(_) | Component::RootDir => {
                return Err(format!(
                    "{relative} is an absolute path; use a path relative to the project root"
                ));
            }
            Component::ParentDir => {
                return Err(format!(
                    "{relative} contains \"..\"; use a path inside the project"
                ));
            }
            Component::CurDir | Component::Normal(_) => {}
        }
    }
    let shown = display(wanted);
    let canonical = dunce::canonicalize(root.join(wanted))
        .map_err(|error| format!("{shown} does not exist in the project ({error})"))?;
    if !canonical.starts_with(root) {
        return Err(format!(
            "{shown} leads outside the project, which is not allowed"
        ));
    }
    let inside = canonical.strip_prefix(root).unwrap_or(canonical.as_path());
    let parts: Vec<Component<'_>> = inside.components().collect();
    if let Some((at, name)) = parts
        .iter()
        .enumerate()
        .find_map(|(at, part)| Some((at, private(*part)?)))
    {
        if name != ".polywright" {
            return Err(format!(
                "{shown} is inside {name}/, which the Project Agent does not read"
            ));
        }
        let rest: Vec<String> = parts[at + 1..]
            .iter()
            .map(|part| part.as_os_str().to_string_lossy().to_lowercase())
            .collect();
        let panels = match rest.as_slice() {
            [first, ..] if first == "panels" => true,
            [first, second, ..] => first == "local" && second == "panels",
            _ => false,
        };
        return Err(match panels {
            true => format!("{shown} holds the project's panels. {PANEL_TOOLS}"),
            false => format!(
                "{shown} is inside .polywright/, which the Project Agent does not read. For its \
                 panels: {PANEL_TOOLS}"
            ),
        });
    }
    Ok((canonical, shown))
}

/// Where the Project Agent finds its panels, as it is told when it looks
/// for them as files.
pub(crate) const PANEL_TOOLS: &str = "The `panels` context lists each panel's id, title and \
    version; read_panel shows one whole, its file and its assets; panel_versions lists the \
    versions kept. Use those: the panels are not read as files.";

/// The private name `component` is, in lower case, if it is one.
fn private(component: Component<'_>) -> Option<String> {
    let name = component.as_os_str().to_string_lossy().to_lowercase();
    PRIVATE.contains(&name.as_str()).then_some(name)
}

/// A relative path with `/` separators, `.` for the root.
fn display(relative: &Path) -> String {
    let parts: Vec<String> = relative
        .components()
        .filter_map(|component| match component {
            Component::Normal(part) => Some(part.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect();
    if parts.is_empty() {
        ".".to_string()
    } else {
        parts.join("/")
    }
}

/// `name` inside the relative directory `parent`.
fn child_path(parent: &str, name: &str) -> String {
    if parent == "." {
        name.to_string()
    } else {
        format!("{parent}/{name}")
    }
}

/// One directory entry, as the walks see it.
struct Item {
    name: String,
    rel: String,
    path: PathBuf,
    dir: bool,
    file: bool,
}

/// The entries of `dir` (shown as `rel`): directories first, then the rest,
/// each group by name ignoring case, without the skipped directories.
/// Symlinks are neither directories nor files here, so nothing follows them.
fn children(dir: &Path, rel: &str) -> Vec<Item> {
    let mut items: Vec<Item> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| item(&entry, rel))
        .filter(|item| !skipped(item))
        .collect();
    items.sort_by_cached_key(|item| (!item.dir, item.name.to_lowercase()));
    items
}

fn item(entry: &DirEntry, rel: &str) -> Item {
    let name = entry.file_name().to_string_lossy().into_owned();
    let kind = entry.file_type().ok();
    Item {
        rel: child_path(rel, &name),
        path: entry.path(),
        dir: kind.is_some_and(|kind| kind.is_dir()),
        file: kind.is_some_and(|kind| kind.is_file()),
        name,
    }
}

fn skipped(item: &Item) -> bool {
    let private = PRIVATE.contains(&item.name.to_lowercase().as_str());
    private || (item.dir && SKIPPED_DIRS.contains(&item.name.as_str()))
}

/// Cut `text` to at most `max` characters, marking the cut.
fn cut(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((end, _)) => format!("{} [...]", text.get(..end).unwrap_or(text)),
        None => text.to_string(),
    }
}

/// `read_file`: a UTF-8 text file's lines, each prefixed with its number.
pub(crate) fn read_file(
    root: &Path,
    args: &ReadFileArgs,
    limits: &Limits,
) -> Result<String, String> {
    let (path, shown) = confine(root, &args.path)?;
    let size = std::fs::metadata(&path).map_or(0, |meta| meta.len());
    if size > limits.read_file_bytes {
        return Err(format!(
            "{shown} is too large to read ({size} bytes); use search_files to find the part you need"
        ));
    }
    let bytes = std::fs::read(&path).map_err(|error| {
        format!("Could not read {shown} ({error}); use list_dir for a directory")
    })?;
    let text = match String::from_utf8(bytes) {
        Ok(text) if !text.contains('\0') => text,
        _ => return Err(format!("{shown} is not a UTF-8 text file")),
    };
    let lines: Vec<&str> = text.lines().collect();
    let total = lines.len();
    let start = args.start_line.unwrap_or(1).max(1);
    if start > total {
        return Ok(format!(
            "{shown} has {total} lines; start_line {start} is past the end."
        ));
    }
    let count = args
        .max_lines
        .unwrap_or(limits.read_lines)
        .clamp(1, limits.read_max_lines);
    let mut out = String::new();
    let mut last = start - 1;
    for (index, line) in lines.iter().enumerate().skip(start - 1).take(count) {
        let entry = format!("{:>6}\t{}\n", index + 1, cut(line, limits.line_chars));
        if out.len() + entry.len() > limits.read_output_bytes {
            break;
        }
        out.push_str(&entry);
        last = index + 1;
    }
    if last < total {
        out.push_str(&format!(
            "[lines {start}-{last} of {total}; continue with start_line {}]\n",
            last + 1
        ));
    }
    Ok(out)
}

/// `list_dir`: a directory's entries, `/` after directories, directories first.
pub(crate) fn list_dir(root: &Path, args: &ListDirArgs, limits: &Limits) -> Result<String, String> {
    let (path, shown) = confine(root, &args.path)?;
    if !path.is_dir() {
        return Err(format!(
            "{shown} is not a directory; use read_file for a file"
        ));
    }
    let items = children(&path, &shown);
    if items.is_empty() {
        return Ok(format!("{shown} is empty."));
    }
    let mut lines: Vec<String> = items
        .iter()
        .take(limits.list_entries)
        .map(|item| format!("{}{}", item.name, if item.dir { "/" } else { "" }))
        .collect();
    if items.len() > limits.list_entries {
        lines.push(format!(
            "[{} more entries not shown]",
            items.len() - limits.list_entries
        ));
    }
    Ok(lines.join("\n"))
}

/// A search in progress.
struct Search<'a> {
    needle: String,
    max: usize,
    limits: &'a Limits,
    matches: Vec<String>,
    scanned: usize,
}

impl Search<'_> {
    fn done(&self) -> bool {
        self.matches.len() >= self.max || self.scanned >= self.limits.search_files
    }

    fn dir(&mut self, dir: &Path, rel: &str) {
        for item in children(dir, rel) {
            if self.done() {
                return;
            }
            if item.dir {
                self.dir(&item.path, &item.rel);
            } else {
                self.file(&item);
            }
        }
    }

    /// Search `item` if it is a small regular file. A symlink is not one, so
    /// a search never follows it out of the project.
    fn file(&mut self, item: &Item) {
        self.scanned += 1;
        let small = item.file
            && std::fs::metadata(&item.path)
                .is_ok_and(|meta| meta.len() <= self.limits.search_file_bytes);
        if !small {
            return;
        }
        let Ok(text) = std::fs::read_to_string(&item.path) else {
            return;
        };
        if text.contains('\0') {
            return;
        }
        for (index, line) in text.lines().enumerate() {
            if self.matches.len() >= self.max {
                return;
            }
            if line.to_lowercase().contains(&self.needle) {
                let shown = cut(line.trim(), self.limits.match_chars);
                self.matches
                    .push(format!("{}:{}: {shown}", item.rel, index + 1));
            }
        }
    }
}

/// `search_files`: every line containing the query, ignoring case.
pub(crate) fn search_files(
    root: &Path,
    args: &SearchFilesArgs,
    limits: &Limits,
) -> Result<String, String> {
    if args.query.trim().is_empty() {
        return Err("search_files needs a non-empty query".to_string());
    }
    let (path, shown) = confine(root, args.path.as_deref().unwrap_or(""))?;
    if !path.is_dir() {
        return Err(format!(
            "{shown} is not a directory; search_files searches a directory"
        ));
    }
    let mut search = Search {
        needle: args.query.to_lowercase(),
        max: args
            .max_results
            .unwrap_or(limits.search_results)
            .clamp(1, limits.search_max_results),
        limits,
        matches: Vec::new(),
        scanned: 0,
    };
    search.dir(&path, &shown);
    if search.matches.is_empty() {
        return Ok(format!("No matches for \"{}\" in {shown}.", args.query));
    }
    let mut out = search.matches.join("\n");
    if search.matches.len() >= search.max {
        out.push_str(&format!(
            "\n[stopped at {} matches; narrow the search or raise max_results]",
            search.max
        ));
    }
    if search.scanned >= limits.search_files {
        out.push_str(&format!(
            "\n[stopped after reading {} files; search a subdirectory to see more]",
            search.scanned
        ));
    }
    Ok(out)
}

/// The project tree for the context: two levels deep, directories first,
/// at most `limits.tree_entries` entries.
pub(crate) fn tree(root: &Path, limits: &Limits) -> String {
    let mut lines: Vec<String> = Vec::new();
    'top: for item in children(root, ".") {
        let nested = if item.dir {
            children(&item.path, &item.rel)
        } else {
            Vec::new()
        };
        let level = std::iter::once((0, item)).chain(nested.into_iter().map(|child| (1, child)));
        for (depth, entry) in level {
            if lines.len() == limits.tree_entries {
                lines.push("[more entries not shown]".to_string());
                break 'top;
            }
            let indent = "  ".repeat(depth);
            let slash = if entry.dir { "/" } else { "" };
            lines.push(format!("{indent}{}{slash}", entry.name));
        }
    }
    if lines.is_empty() {
        return "(the folder is empty)".to_string();
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests;
