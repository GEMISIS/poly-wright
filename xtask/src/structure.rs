//! `cargo xtask structure`: the structural rules the workspace enforces
//! mechanically.
//!
//! 1. A source file holds at most [`MAX_PRODUCTION_LINES`] lines of production
//!    code. Clippy has no file-length lint and the answer is a count, not a
//!    syntax match, so it lives here rather than in clippy or ast-grep.
//! 2. Every member inherits the workspace lints (`[lints] workspace = true`).
//! 3. `polywright-ui` depends on none of [`UI_DENYLIST`]: the UI thread never
//!    blocks, so async runtimes, HTTP clients and audio devices stay out of it.
//!
//! # Why production lines rather than total lines
//!
//! The workspace gates a hard 100% and keeps most tests inline, so a
//! total-lines rule would fire on the best-tested files. The count skips every
//! column-zero `#[cfg(test)]` item (the attribute stack, then either a
//! `;`-terminated one-liner or a braced item closing at column zero) and keeps
//! counting after it. Sibling test files (`tests.rs`, `*_tests.rs`, anything
//! under a `tests/` directory) are skipped outright. An *indented*
//! `#[cfg(test)]` sits on a field or a method and still counts as production,
//! which over-reports slightly: the safe direction for a ratchet.
//!
//! # One number, no exemptions
//!
//! The cap applies to every file with no allowlist, and it only ever goes down.

use anyhow::{Context, Result, bail};
use std::path::Path;

use crate::workspace::{self, Member};

/// The most production lines a file may hold. Lower it as files get split;
/// raising it to admit one long file is how a limit stops being one.
pub const MAX_PRODUCTION_LINES: usize = 1_200;

/// The directories whose `.rs` files the line cap applies to.
pub const SOURCE_DIRS: &[&str] = &["crates", "xtask"];

/// The UI crate's manifest, relative to the workspace root.
pub const UI_MANIFEST: &str = "crates/polywright-ui/Cargo.toml";

/// Crates `polywright-ui` must not depend on. Each one either blocks or owns a
/// thread the UI must not wait on: tokio and the HTTP clients belong to the
/// worker, rodio and cpal to the audio crate.
pub const UI_DENYLIST: &[&str] = &["tokio", "reqwest", "rodio", "cpal", "ureq"];

/// What `cargo xtask structure` was asked to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StructureMode {
    /// Check every rule and fail on any violation.
    Check,
    /// Print every file's production-line count, longest first.
    List,
}

impl StructureMode {
    /// Parse the arguments after `cargo xtask structure`.
    pub fn parse(args: &[String]) -> Result<Self> {
        match args {
            [] => Ok(Self::Check),
            [flag] if flag == "--check" => Ok(Self::Check),
            [flag] if flag == "--list" => Ok(Self::List),
            _ => bail!(
                "unknown `structure` arguments `{}` (expected nothing, `--check` or `--list`)",
                args.join(" ")
            ),
        }
    }
}

// ── The line cap ─────────────────────────────────────────────────────────────

/// Whether this path holds tests rather than production code.
///
/// Mirrors cargo-llvm-cov's default exclusion, so what the coverage gate
/// measures and what this rule counts cannot drift apart.
pub fn is_test_path(path: &str) -> bool {
    let name = Path::new(path)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default();
    name == "tests.rs" || name.ends_with("_tests.rs") || path.contains("/tests/")
}

/// How many production lines `source` holds: every line outside a
/// column-zero `#[cfg(test)]` item.
pub fn production_lines(source: &str) -> usize {
    let lines: Vec<&str> = source.lines().collect();
    let mut count = 0;
    let mut i = 0;
    while i < lines.len() {
        if starts_test_item(lines[i]) {
            i = past_test_item(&lines, i);
            continue;
        }
        count += 1;
        i += 1;
    }
    count
}

/// Whether this column-zero line is the first attribute of a test-only item.
fn starts_test_item(line: &str) -> bool {
    line.starts_with("#[cfg(test)]") || line.starts_with("#[cfg(all(test")
}

/// The index just past the test-only item whose first attribute is at `at`.
///
/// Stacked attributes are skipped first. A `;`-terminated line is a one-liner
/// (`mod tests;`, `use x::Y;`); any other item is bracketed and, being at
/// column zero, closes at column zero with `}` (or the exact `];` / `);` a
/// `static` slice or a tuple struct ends in).
fn past_test_item(lines: &[&str], at: usize) -> usize {
    let mut i = at + 1;
    while i < lines.len() && lines[i].starts_with("#[") {
        i += 1;
    }
    let Some(item) = lines.get(i) else {
        return lines.len();
    };
    if item.trim_end().ends_with(';') {
        return i + 1;
    }
    let mut j = i;
    while j < lines.len() && !closes_item(lines[j]) {
        j += 1;
    }
    j + 1
}

/// Whether a column-zero line ends a bracketed item. Only the exact `];` and
/// `);` forms count: a raw string in a test module can put a bare `)` or `]`
/// at column zero.
fn closes_item(line: &str) -> bool {
    line.starts_with('}') || line == "];" || line == ");"
}

/// One file and how many production lines it holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Measured {
    /// Workspace-relative path, with `/` separators.
    pub path: String,
    /// Production lines it holds.
    pub lines: usize,
}

impl Measured {
    /// Whether this file is over [`MAX_PRODUCTION_LINES`].
    pub fn is_over(&self) -> bool {
        self.lines > MAX_PRODUCTION_LINES
    }
}

/// Measure every non-test file in `paths`, longest first.
///
/// Takes a reader so the rule is testable without a filesystem.
pub fn measure(paths: &[String], read: &dyn Fn(&str) -> Result<String>) -> Result<Vec<Measured>> {
    let mut out = Vec::new();
    for path in paths.iter().filter(|p| !is_test_path(p)) {
        out.push(Measured {
            path: path.clone(),
            lines: production_lines(&read(path)?),
        });
    }
    out.sort_by_key(|m| std::cmp::Reverse(m.lines));
    Ok(out)
}

/// Every `.rs` file under `dirs` of `root`, root-relative with `/` separators,
/// sorted. Build output (`target/`) is skipped; a missing directory is an
/// error, so a typo cannot pass as an empty tree.
pub fn walk(root: &Path, dirs: &[&str]) -> Result<Vec<String>> {
    let mut out = Vec::new();
    for dir in dirs {
        collect(root, &root.join(dir), &mut out)?;
    }
    out.sort();
    Ok(out)
}

/// Recursively collect `.rs` paths under `dir`, relative to `root`.
fn collect(root: &Path, dir: &Path, out: &mut Vec<String>) -> Result<()> {
    let entries = std::fs::read_dir(dir).with_context(|| format!("reading {}", dir.display()))?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if path.file_name().is_some_and(|n| n != "target") {
                collect(root, &path, out)?;
            }
        } else if path.extension().is_some_and(|e| e == "rs") {
            let relative = path.strip_prefix(root).unwrap_or(&path);
            out.push(relative.to_string_lossy().replace('\\', "/"));
        }
    }
    Ok(())
}

// ── Lints and the UI dependency ban ──────────────────────────────────────────

/// Members whose manifest does not say `[lints] workspace = true`.
pub fn lint_gaps(members: &[Member]) -> Result<Vec<String>> {
    let mut gaps = Vec::new();
    for member in members {
        let path = member.manifest_path();
        let table = workspace::parse_manifest(&member.manifest, &path)?;
        let inherits = table
            .get("lints")
            .and_then(|l| l.get("workspace"))
            .and_then(toml::Value::as_bool)
            == Some(true);
        if !inherits {
            gaps.push(format!(
                "{path} has no `[lints] workspace = true`, so none of the workspace \
                 lints (unsafe_code, missing_docs, string_slice, allow_attributes) apply"
            ));
        }
    }
    Ok(gaps)
}

/// Every [`UI_DENYLIST`] crate the UI manifest depends on, in `[dependencies]`
/// or a `[target.'cfg(..)'.dependencies]` table, renamed or not.
pub fn ui_dependency_violations(ui_manifest: &str) -> Result<Vec<String>> {
    let table = workspace::parse_manifest(ui_manifest, UI_MANIFEST)?;
    let mut tables = vec![("[dependencies]".to_owned(), table.get("dependencies"))];
    for (target, body) in table
        .get("target")
        .and_then(toml::Value::as_table)
        .into_iter()
        .flatten()
    {
        tables.push((
            format!("[target.'{target}'.dependencies]"),
            body.get("dependencies"),
        ));
    }
    let mut found = Vec::new();
    for (section, deps) in tables {
        for (key, spec) in deps.and_then(toml::Value::as_table).into_iter().flatten() {
            let name = spec
                .get("package")
                .and_then(toml::Value::as_str)
                .unwrap_or(key);
            if UI_DENYLIST.contains(&name) {
                found.push(format!(
                    "{UI_MANIFEST} has `{name}` in {section}: the UI thread never blocks, \
                     so {} stay out of polywright-ui. Do the work in the worker (or the \
                     audio crate) and send the UI an Event.",
                    UI_DENYLIST.join(", ")
                ));
            }
        }
    }
    Ok(found)
}

// ── Running and reporting ────────────────────────────────────────────────────

/// Every structural problem, in a stable order: files over the cap, then
/// members without the workspace lints, then UI dependency violations.
pub fn problems(
    measured: &[Measured],
    members: &[Member],
    ui_manifest: &str,
) -> Result<Vec<String>> {
    let mut out: Vec<String> = measured
        .iter()
        .filter(|m| m.is_over())
        .map(|m| {
            format!(
                "{} holds {} production lines, over the {MAX_PRODUCTION_LINES} limit; \
                 split it by concern",
                m.path, m.lines
            )
        })
        .collect();
    out.extend(lint_gaps(members)?);
    out.extend(ui_dependency_violations(ui_manifest)?);
    Ok(out)
}

/// Print `measured` as `cargo xtask structure --list` does.
pub fn print_list(measured: &[Measured]) {
    for m in measured {
        println!("{:>6}  {}", m.lines, m.path);
    }
}

/// Print every problem and fail if there are any.
pub fn report(problems: &[String], files: usize) -> Result<()> {
    for problem in problems {
        eprintln!("[structure] {problem}");
    }
    if !problems.is_empty() {
        bail!("{} structural problem(s); see above", problems.len());
    }
    println!(
        "structure: {files} files within the {MAX_PRODUCTION_LINES}-line limit, every member \
         inherits the workspace lints, polywright-ui depends on none of {}",
        UI_DENYLIST.join(", ")
    );
    Ok(())
}

/// Run the check against the working directory, which must be the workspace
/// root.
pub fn run(mode: StructureMode) -> Result<()> {
    run_in(Path::new("."), mode)
}

/// Run the check against the workspace at `root`.
pub fn run_in(root: &Path, mode: StructureMode) -> Result<()> {
    let paths = walk(root, SOURCE_DIRS)?;
    let measured = measure(&paths, &|p| workspace::read(root, p))?;
    if mode == StructureMode::List {
        print_list(&measured);
        return Ok(());
    }
    let (_, members) = workspace::read_members(root)?;
    let ui_manifest = workspace::read(root, UI_MANIFEST)?;
    report(
        &problems(&measured, &members, &ui_manifest)?,
        measured.len(),
    )
}

#[cfg(test)]
mod tests;
