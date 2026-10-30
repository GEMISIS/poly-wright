//! `cargo xtask structure`: the structural rules the workspace enforces
//! mechanically.
//!
//! 1. A source file holds at most [`MAX_PRODUCTION_LINES`] lines of production
//!    code. Clippy has no file-length lint and the answer is a count, not a
//!    syntax match, so it lives here rather than in clippy or ast-grep.
//! 2. Every member inherits the workspace lints (`[lints] workspace = true`),
//!    except [`UNSAFE_EXCEPTIONS`], which restate them minus `unsafe_code`.
//!    Inside those, unsafe code stays in [`fence::UNSAFE_FILES`]: every
//!    other file forbids it, and a parent module of a listed file, which
//!    can't, says no `unsafe` itself ([`fence`]).
//! 3. `polywright-ui` depends on none of [`UI_DENYLIST`]: the UI thread never
//!    blocks, so async runtimes, HTTP clients and audio devices stay out of it.
//! 4. A member with more than one binary names its `default-run`, so
//!    `cargo run -p <member>` still knows which one to start.
//! 5. No [`GENERIC_CRATES`] member depends on a `polywright-*` crate, in
//!    any dependency table: the panel crates, pipeui's graph and live view
//!    crates and media-frames are reusable outside PolyWright. Every
//!    `panel-*` or `pipeui-*` member is listed there. And `panel-spec`
//!    depends on none of [`SPEC_DENYLIST`]: it is UI-agnostic and sans-IO.
//!
//! Outside CI, a passing check also warns, without failing, when the
//! pre-commit hook git runs is missing or differs from
//! `.cargo-husky/hooks/pre-commit`; `cargo xtask hooks` fixes it.
//!
//! # Why production lines rather than total lines
//!
//! The workspace gates a hard 100% and keeps most tests inline, so a
//! total-lines rule would fire on the best-tested files. The count skips every
//! column-zero `#[cfg(test)]` item and keeps counting after it. The item runs
//! from its attribute to the `;` or the closing `}` where its delimiters
//! balance, read past comments and string and char literals, so a one-liner
//! such as `#[cfg(test)] impl Marker for Fake {}` ends on its own line rather
//! than swallowing the code after it. Sibling test files (`tests.rs`,
//! `*_tests.rs`, anything under a `tests/` directory) are skipped outright. An
//! *indented* `#[cfg(test)]` sits on a field or a method and still counts as
//! production, which over-reports slightly: the safe direction for a ratchet.
//!
//! # One number, no exemptions
//!
//! The cap applies to every file with no allowlist, and it only ever goes down.

use anyhow::{Context, Result, bail};
use std::path::Path;

use crate::hooks;
use crate::runner::{RealRunner, Runner};
use crate::workspace::{self, Member};

pub mod fence;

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

/// The reusable crates, which never name a PolyWright crate: the panel
/// spec, its egui renderer and its web surfaces, pipeui's graphs, live
/// views and their GPU profiles, and video frames.
pub const GENERIC_CRATES: &[&str] = &[
    "panel-spec",
    "panel-egui",
    "panel-web",
    "pipeui-graph",
    "pipeui-surface",
    "pipeui-sys",
    "media-frames",
];

/// The prefixes of reusable crates' names: a member named so belongs in
/// [`GENERIC_CRATES`].
pub const GENERIC_PREFIXES: &[&str] = &["panel-", "pipeui-"];

/// The UI-agnostic panel spec crate, held to [`SPEC_DENYLIST`].
pub const PANEL_SPEC: &str = "panel-spec";

/// The prefix of PolyWright's own crates, which a generic crate must never
/// name.
pub const POLYWRIGHT_PREFIX: &str = "polywright-";

/// The audited crates allowed `unsafe` (root `Cargo.toml`: "if a platform
/// call ever needs unsafe, it goes in an audited crate that restates these
/// tables minus that lint"): `pipeui-sys` for the app view's GPU profiles,
/// `media-frames` for AVFoundation's video frames. They cannot say `[lints]
/// workspace = true`, so their restated tables are checked against the
/// workspace's instead.
pub const UNSAFE_EXCEPTIONS: &[&str] = &["pipeui-sys", "media-frames"];

/// Crates `panel-spec` must not depend on: a UI toolkit, an async runtime
/// or a webview belongs in a renderer or the host, never the spec.
pub const SPEC_DENYLIST: &[&str] = &["egui", "eframe", "tokio", "wry"];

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
/// The item ends on the line where [`ItemScan`] sees its delimiters balance on
/// a `;` or a closing `}`. As a backstop against a literal the scan misreads,
/// a column-zero closer ends it too: a column-zero item closes at column zero,
/// with `}` (or the exact `];` / `);` a `static` slice or a tuple struct ends
/// in). Whichever comes first wins, since ending early only over-counts.
fn past_test_item(lines: &[&str], at: usize) -> usize {
    let mut scan = ItemScan::default();
    for (i, line) in lines.iter().enumerate().skip(at) {
        if scan.ends_item(line) || closes_item(line) {
            return i + 1;
        }
    }
    lines.len()
}

/// Whether a column-zero line ends a bracketed item. Only the exact `];` and
/// `);` forms count: a raw string in a test module can put a bare `)` or `]`
/// at column zero.
fn closes_item(line: &str) -> bool {
    line.starts_with('}') || line == "];" || line == ");"
}

/// Finds where an item ends, one line at a time: at the first `;` outside
/// every delimiter, or at the `}` that closes its outermost brace.
///
/// Comments and string, raw-string and char literals are skipped, so a brace
/// or a `;` inside one does not count, and a lifetime (`'a`) is told apart
/// from a char literal (`'{'`). Attributes balance their own brackets, so a
/// stack of them, and doc comments between them, run on into the item.
#[derive(Debug, Default)]
struct ItemScan {
    /// How many `{`, `(` and `[` are open.
    depth: usize,
    /// What the scan is inside of where the last line ended.
    within: Within,
}

/// What a line-by-line scan is inside of.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Within {
    /// Plain code.
    #[default]
    Code,
    /// A block comment, nested this deep.
    BlockComment(usize),
    /// A `"`-quoted string, byte string or C string.
    Str,
    /// A raw string, closed by `"` and this many `#`s.
    RawStr(usize),
}

impl ItemScan {
    /// Read one more line, and say whether the item ends on it.
    fn ends_item(&mut self, line: &str) -> bool {
        let chars: Vec<char> = line.chars().collect();
        let next = |at: usize| chars.get(at).copied();
        let mut i = 0;
        while let Some(ch) = next(i) {
            i += 1;
            match self.within {
                Within::BlockComment(depth) => {
                    if ch == '*' && next(i) == Some('/') {
                        i += 1;
                        self.within = match depth {
                            1 => Within::Code,
                            _ => Within::BlockComment(depth - 1),
                        };
                    } else if ch == '/' && next(i) == Some('*') {
                        i += 1;
                        self.within = Within::BlockComment(depth + 1);
                    }
                }
                Within::Str => match ch {
                    '\\' => i += 1,
                    '"' => self.within = Within::Code,
                    _ => {}
                },
                Within::RawStr(hashes) => {
                    if ch == '"' && (i..i + hashes).all(|at| next(at) == Some('#')) {
                        i += hashes;
                        self.within = Within::Code;
                    }
                }
                Within::Code => match ch {
                    // The rest of the line is a comment.
                    '/' if next(i) == Some('/') => return false,
                    '/' if next(i) == Some('*') => {
                        i += 1;
                        self.within = Within::BlockComment(1);
                    }
                    '"' => self.within = Within::Str,
                    'r' => {
                        if let Some(hashes) = raw_string_hashes(&chars, i) {
                            i += hashes + 1;
                            self.within = Within::RawStr(hashes);
                        }
                    }
                    '\'' => i += char_literal_len(&chars, i),
                    '{' | '(' | '[' => self.depth += 1,
                    '}' | ')' | ']' => {
                        self.depth = self.depth.saturating_sub(1);
                        if ch == '}' && self.depth == 0 {
                            return true;
                        }
                    }
                    ';' if self.depth == 0 => return true,
                    _ => {}
                },
            }
        }
        false
    }
}

/// If the `r` just before `at` opens a raw string (`r"`, `r#"`, `br##"`),
/// how many `#`s close it.
fn raw_string_hashes(chars: &[char], at: usize) -> Option<usize> {
    let hashes = chars
        .get(at..)
        .unwrap_or_default()
        .iter()
        .take_while(|c| **c == '#')
        .count();
    (chars.get(at + hashes) == Some(&'"')).then_some(hashes)
}

/// How many chars after an opening `'` at `at - 1` belong to a char literal:
/// through the closing `'` for `'x'` or an escape such as `'\''` or
/// `'\u{7b}'`, and none for a lifetime or a label (`'a`, `'outer:`).
fn char_literal_len(chars: &[char], at: usize) -> usize {
    if chars.get(at) == Some(&'\\') {
        let rest = chars.get(at + 2..).unwrap_or_default();
        return rest
            .iter()
            .position(|c| *c == '\'')
            .map_or(0, |close| close + 3);
    }
    if chars.get(at + 1) == Some(&'\'') {
        return 2;
    }
    0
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

/// Members whose manifest does not say `[lints] workspace = true`, except
/// [`UNSAFE_EXCEPTIONS`], which [`unsafe_exception_gaps`] checks instead.
pub fn lint_gaps(members: &[Member]) -> Result<Vec<String>> {
    let mut gaps = Vec::new();
    for member in members
        .iter()
        .filter(|m| !UNSAFE_EXCEPTIONS.contains(&m.name.as_str()))
    {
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

/// How each of [`UNSAFE_EXCEPTIONS`]' `[lints]` differ from the workspace's minus
/// `rust.unsafe_code`: each workspace lint must be restated at its level,
/// and `unsafe_code` must not be. Extra lints are fine: they only add.
pub fn unsafe_exception_gaps(root_manifest: &str, members: &[Member]) -> Result<Vec<String>> {
    let root = workspace::parse_manifest(root_manifest, workspace::ROOT_MANIFEST)?;
    let empty = toml::Table::new();
    let wanted = root
        .get("workspace")
        .and_then(|w| w.get("lints"))
        .and_then(toml::Value::as_table)
        .unwrap_or(&empty);
    let mut gaps = Vec::new();
    for member in members
        .iter()
        .filter(|m| UNSAFE_EXCEPTIONS.contains(&m.name.as_str()))
    {
        let path = member.manifest_path();
        let table = workspace::parse_manifest(&member.manifest, &path)?;
        let lints = table
            .get("lints")
            .and_then(toml::Value::as_table)
            .unwrap_or(&empty);
        for (group, wanted_group) in wanted.iter().filter_map(|(g, t)| Some((g, t.as_table()?))) {
            for (lint, level) in wanted_group {
                let restated = lints.get(group).and_then(|g| g.get(lint));
                let allowed = (group.as_str(), lint.as_str()) == ("rust", "unsafe_code");
                if allowed && restated.is_some() {
                    gaps.push(format!(
                        "{path} sets rust.unsafe_code: it is a crate allowed unsafe, so \
                         it leaves that lint out"
                    ));
                } else if !allowed && restated != Some(level) {
                    gaps.push(format!(
                        "{path} must restate the workspace lint {group}.{lint} = {level}: it \
                         is allowed unsafe code, so it restates every other lint"
                    ));
                }
            }
        }
    }
    Ok(gaps)
}

/// Members with more than one `[[bin]]` and no `package.default-run`: for
/// them a plain `cargo run -p <member>` refuses to guess which binary to run.
pub fn default_run_gaps(members: &[Member]) -> Result<Vec<String>> {
    let mut gaps = Vec::new();
    for member in members {
        let path = member.manifest_path();
        let table = workspace::parse_manifest(&member.manifest, &path)?;
        let bins = table
            .get("bin")
            .and_then(toml::Value::as_array)
            .map_or(0, Vec::len);
        let named = table
            .get("package")
            .and_then(|p| p.get("default-run"))
            .is_some();
        if bins > 1 && !named {
            gaps.push(format!(
                "{path} declares {bins} binaries but no `default-run`, so `cargo run -p \
                 {}` cannot tell which to start; name one under [package]",
                member.name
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

// ── The generic crates' independence ─────────────────────────────────────────

/// Every dependency `table` declares, as `(section, crate name)`: the
/// `[dependencies]`, `[dev-dependencies]` and `[build-dependencies]`
/// tables, and each of those under `[target.'cfg(..)']`, with renamed
/// dependencies under their real (`package`) name.
fn all_dependencies(table: &toml::Table) -> Vec<(String, String)> {
    const KINDS: [&str; 3] = ["dependencies", "dev-dependencies", "build-dependencies"];
    let mut sections: Vec<(String, Option<&toml::Value>)> = KINDS
        .iter()
        .map(|kind| (format!("[{kind}]"), table.get(*kind)))
        .collect();
    for (target, body) in table
        .get("target")
        .and_then(toml::Value::as_table)
        .into_iter()
        .flatten()
    {
        for kind in KINDS {
            sections.push((format!("[target.'{target}'.{kind}]"), body.get(kind)));
        }
    }
    let mut found = Vec::new();
    for (section, deps) in sections {
        for (key, spec) in deps.and_then(toml::Value::as_table).into_iter().flatten() {
            let name = spec
                .get("package")
                .and_then(toml::Value::as_str)
                .unwrap_or(key);
            found.push((section.clone(), name.to_owned()));
        }
    }
    found
}

/// Every `panel-*` or `pipeui-*` member missing from [`GENERIC_CRATES`],
/// every [`GENERIC_CRATES`] member that names a `polywright-*` crate, and
/// every [`SPEC_DENYLIST`] crate `panel-spec` names, in any dependency
/// table.
pub fn generic_violations(members: &[Member]) -> Result<Vec<String>> {
    let mut found = Vec::new();
    for member in members {
        let prefixed = GENERIC_PREFIXES
            .iter()
            .any(|prefix| member.name.starts_with(prefix));
        let generic = GENERIC_CRATES.contains(&member.name.as_str());
        if prefixed && !generic {
            found.push(format!(
                "{} is named like a reusable crate but is not in GENERIC_CRATES \
                 (xtask/src/structure.rs); list it there so it is held to their rules",
                member.manifest_path()
            ));
        }
        if !generic {
            continue;
        }
        let path = member.manifest_path();
        let table = workspace::parse_manifest(&member.manifest, &path)?;
        for (section, name) in all_dependencies(&table) {
            if name.starts_with(POLYWRIGHT_PREFIX) {
                found.push(format!(
                    "{path} has `{name}` in {section}: the generic crates never depend on a \
                     polywright-* crate, so they stay reusable. Put the PolyWright side behind \
                     a host trait (in panel-spec or panel-egui) and implement it in PolyWright."
                ));
            }
            if member.name == PANEL_SPEC && SPEC_DENYLIST.contains(&name.as_str()) {
                found.push(format!(
                    "{path} has `{name}` in {section}: {PANEL_SPEC} is UI-agnostic and \
                     sans-IO, so {} stay out of it. Rendering goes in the egui or \
                     web crate, async I/O in the host.",
                    SPEC_DENYLIST.join(", ")
                ));
            }
        }
    }
    Ok(found)
}

// ── Running and reporting ────────────────────────────────────────────────────

/// Every structural problem, in a stable order: files over the cap, then
/// members without the workspace lints, then members with several binaries
/// and no `default-run`, then UI dependency violations, then generic
/// crates' dependency violations.
pub fn problems(
    measured: &[Measured],
    root_manifest: &str,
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
    out.extend(unsafe_exception_gaps(root_manifest, members)?);
    out.extend(default_run_gaps(members)?);
    out.extend(ui_dependency_violations(ui_manifest)?);
    out.extend(generic_violations(members)?);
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
         inherits the workspace lints, unsafe code stays in its listed files, \
         polywright-ui depends on none of {}, and no generic crate depends on a \
         polywright crate",
        UI_DENYLIST.join(", ")
    );
    Ok(())
}

/// Run the check against the working directory, which must be the workspace
/// root. A passing check then warns, without failing, when the installed
/// pre-commit hook is missing or stale (see [`hook_warning`]).
pub fn run(mode: StructureMode) -> Result<()> {
    let root = Path::new(".");
    run_in(root, mode)?;
    if mode == StructureMode::Check
        && let Some(warning) = hook_warning(&RealRunner, root, std::env::var_os("CI").is_some())
    {
        eprintln!("{warning}");
    }
    Ok(())
}

/// The warning to print when the pre-commit hook git runs for the checkout at
/// `root` is missing or differs from `.cargo-husky/hooks/pre-commit`, or
/// `None`. CI (`in_ci`) installs no hook and needs none, so it is never
/// warned.
pub fn hook_warning(runner: &dyn Runner, root: &Path, in_ci: bool) -> Option<String> {
    if in_ci {
        return None;
    }
    hooks::stale_warning(runner, root).map(|warning| format!("[structure] warning: {warning}"))
}

/// Run the check against the workspace at `root`.
pub fn run_in(root: &Path, mode: StructureMode) -> Result<()> {
    let paths = walk(root, SOURCE_DIRS)?;
    let measured = measure(&paths, &|p| workspace::read(root, p))?;
    if mode == StructureMode::List {
        print_list(&measured);
        return Ok(());
    }
    let (root_manifest, members) = workspace::read_members(root)?;
    let ui_manifest = workspace::read(root, UI_MANIFEST)?;
    let mut found = problems(&measured, &root_manifest, &members, &ui_manifest)?;
    found.extend(fence::unsafe_fence_gaps(&members, &paths, &|p| {
        workspace::read(root, p)
    })?);
    report(&found, measured.len())
}

#[cfg(test)]
mod tests;
