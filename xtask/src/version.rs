//! `cargo xtask version`: move the workspace version, or check that everything
//! that has to agree with the workspace does.
//!
//! A release is cut when the workspace version moves, which makes the bump the
//! most consequential edit in the repo. PolyWright keeps it to one line: every
//! member says `version.workspace = true`, and internal dependencies are
//! path-only (nothing is published, so a version pin could only drift).
//!
//! `set` rewrites that line, dates the changelog's `## Unreleased` section and
//! refreshes the lockfile. `--check` is the CI and pre-commit guard for the
//! things that drift by hand-editing:
//!
//! - (a) `[workspace.package] version` is a bare `X.Y.Z`;
//! - (b) every member inherits it;
//! - (c) no internal `polywright-*` workspace dependency carries a version;
//! - (d) ci.yml's coverage matrix lists exactly the gated packages;
//! - (e) ci.yml's `ci-success` needs every other job;
//! - (f) alpha.yml builds as many targets as its `EXPECTED_ARCHIVES` says;
//! - (g) each of those targets names the installer `cargo xtask package`
//!   makes for it, and there are as many as `EXPECTED_INSTALLERS` says.

pub mod workflow;

use anyhow::{Context, Result};
use std::path::Path;

use crate::coverage;
use crate::runner::{RealRunner, Runner};
use crate::workspace::{self, Member, ROOT_MANIFEST, parse_manifest};

/// Path of the changelog whose `## Unreleased` heading a bump dates.
pub const CHANGELOG: &str = "CHANGELOG.md";

/// The heading new changelog entries accumulate under.
pub const UNRELEASED: &str = "## Unreleased";

/// What `cargo xtask version` was asked to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VersionMode {
    /// Move the workspace to this version and date the changelog.
    Set(String),
    /// Verify everything agrees. Changes nothing; CI and pre-commit run this.
    Check,
}

impl VersionMode {
    /// Parse the arguments following `cargo xtask version`.
    pub fn parse(args: &[String]) -> Result<Self> {
        match args {
            [] => anyhow::bail!("usage: cargo xtask version <X.Y.Z> | cargo xtask version --check"),
            [flag] if flag == "--check" => Ok(Self::Check),
            [candidate] => {
                validate_semver(candidate)?;
                Ok(Self::Set(candidate.clone()))
            }
            _ => anyhow::bail!("cargo xtask version takes exactly one argument"),
        }
    }
}

/// Reject anything but a bare `X.Y.Z`.
///
/// Stricter than semver on purpose: the release workflows tag with this value
/// and accept nothing else, so a prerelease suffix would only fail later.
pub fn validate_semver(candidate: &str) -> Result<()> {
    let parts: Vec<&str> = candidate.split('.').collect();
    let well_formed = parts.len() == 3
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()));
    anyhow::ensure!(
        well_formed,
        "`{candidate}` is not a bare X.Y.Z version (the release workflows accept nothing else)"
    );
    Ok(())
}

/// The version `[workspace.package]` declares.
pub fn workspace_version(root_manifest: &str) -> Result<String> {
    let table = parse_manifest(root_manifest, ROOT_MANIFEST)?;
    table
        .get("workspace")
        .and_then(|w| w.get("package"))
        .and_then(|p| p.get("version"))
        .and_then(toml::Value::as_str)
        .map(str::to_owned)
        .with_context(|| format!("{ROOT_MANIFEST} has no `[workspace.package] version`"))
}

// ── Set ──────────────────────────────────────────────────────────────────────

/// Rewrite the `version = "..."` line of `[workspace.package]` to `new`.
///
/// Line by line rather than through a TOML round trip, which would reflow the
/// comments that explain the manifest. Only the quoted value changes; the
/// indentation and any trailing comment stay.
pub fn set_workspace_version(root_manifest: &str, new: &str) -> Result<String> {
    validate_semver(new)?;
    let mut in_package = false;
    let mut rewrote = false;
    let mut out = Vec::new();
    for line in root_manifest.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_package = trimmed.starts_with("[workspace.package]");
        }
        let replaced = (in_package && !rewrote)
            .then(|| replace_version(line, new))
            .flatten();
        rewrote |= replaced.is_some();
        out.push(replaced.unwrap_or_else(|| line.to_owned()));
    }
    anyhow::ensure!(
        rewrote,
        "no `version = \"...\"` line under [workspace.package] in {ROOT_MANIFEST}"
    );
    Ok(rejoin(root_manifest, out))
}

/// `line` with its quoted version swapped for `new`, if it is a `version =`
/// line with a quoted value.
fn replace_version(line: &str, new: &str) -> Option<String> {
    let (key, value) = line.split_once('=')?;
    if key.trim() != "version" {
        return None;
    }
    let (before, quoted) = value.split_once('"')?;
    let (_, after) = quoted.split_once('"')?;
    Some(format!("{key}={before}\"{new}\"{after}"))
}

/// Rename `## Unreleased` to `## <version> - <date>`, with a fresh, empty
/// `## Unreleased` above it for the next round of entries.
///
/// Refuses when there is no `## Unreleased` (a release with no entries is a
/// mistake) and when `version` already has a heading (a second bump to the
/// same version).
pub fn roll_changelog(changelog: &str, version: &str, date: &str) -> Result<String> {
    let heading = format!("## {version}");
    anyhow::ensure!(
        !changelog.lines().any(|l| {
            let l = l.trim_end();
            l == heading || l.starts_with(&format!("{heading} "))
        }),
        "{CHANGELOG} already has a `{heading}` section"
    );
    let mut rolled = false;
    let mut out = Vec::new();
    for line in changelog.lines() {
        if !rolled && line.trim_end() == UNRELEASED {
            rolled = true;
            out.push(UNRELEASED.to_owned());
            out.push(String::new());
            out.push(format!("{heading} - {date}"));
        } else {
            out.push(line.to_owned());
        }
    }
    anyhow::ensure!(
        rolled,
        "no `{UNRELEASED}` heading in {CHANGELOG}: add one, with the entries {version} ships, \
         before bumping"
    );
    Ok(rejoin(changelog, out))
}

/// Join rewritten lines, keeping whether the original ended in a newline.
fn rejoin(original: &str, lines: Vec<String>) -> String {
    let mut text = lines.join("\n");
    if original.ends_with('\n') {
        text.push('\n');
    }
    text
}

/// Today's local date as `YYYY-MM-DD`, for the changelog heading.
pub fn today() -> String {
    let now = local_now();
    format!(
        "{:04}-{:02}-{:02}",
        now.year(),
        u8::from(now.month()),
        now.day()
    )
}

/// The current instant on the host's calendar; UTC when the host cannot say
/// its offset.
pub fn local_now() -> time::OffsetDateTime {
    let now = time::OffsetDateTime::now_utc();
    now.to_offset(time::UtcOffset::local_offset_at(now).unwrap_or(time::UtcOffset::UTC))
}

// ── Check ────────────────────────────────────────────────────────────────────

/// Checks (a) to (c): the version declarations in the manifests.
pub fn manifest_problems(root_manifest: &str, members: &[Member]) -> Result<Vec<String>> {
    let mut out = Vec::new();
    match workspace_version(root_manifest) {
        Ok(version) => {
            if let Err(e) = validate_semver(&version) {
                out.push(format!("[workspace.package] version: {e}"));
            }
        }
        Err(e) => out.push(e.to_string()),
    }
    for member in members {
        let path = member.manifest_path();
        let table = parse_manifest(&member.manifest, &path)?;
        let inherits = table
            .get("package")
            .and_then(|p| p.get("version"))
            .and_then(|v| v.get("workspace"))
            .and_then(toml::Value::as_bool)
            == Some(true);
        if !inherits {
            out.push(format!(
                "{path} must say `version.workspace = true`, so it ships the workspace version"
            ));
        }
    }
    out.extend(internal_pins(root_manifest)?);
    Ok(out)
}

/// Every internal `[workspace.dependencies]` entry that is not path-only.
pub fn internal_pins(root_manifest: &str) -> Result<Vec<String>> {
    let table = parse_manifest(root_manifest, ROOT_MANIFEST)?;
    let deps = table
        .get("workspace")
        .and_then(|w| w.get("dependencies"))
        .and_then(toml::Value::as_table);
    let mut out = Vec::new();
    for (name, spec) in deps.into_iter().flatten() {
        if name != "polywright" && !name.starts_with("polywright-") {
            continue;
        }
        if spec.is_str() || spec.get("version").is_some() {
            out.push(format!(
                "[workspace.dependencies] {name} carries a version; internal crates are \
                 path-only, since nothing is published and a pin can only drift"
            ));
        } else if spec.get("path").is_none() {
            out.push(format!(
                "[workspace.dependencies] {name} is not a path dependency"
            ));
        }
    }
    Ok(out)
}

/// Checks (d) to (g): the workflow lists that must track the workspace. A
/// missing workflow is a problem, not a pass.
pub fn workflow_problems(root: &Path, gated: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    match std::fs::read_to_string(root.join(workflow::CI_WORKFLOW)) {
        Ok(ci) => {
            out.extend(workflow::matrix_drift(&ci, gated));
            out.extend(workflow::needs_drift(&ci));
        }
        Err(e) => out.push(format!(
            "{} is missing or unreadable ({e}), so its coverage matrix and \
             `ci-success` needs cannot be checked",
            workflow::CI_WORKFLOW
        )),
    }
    match std::fs::read_to_string(root.join(workflow::ALPHA_WORKFLOW)) {
        Ok(alpha) => {
            out.extend(workflow::archive_drift(&alpha));
            out.extend(workflow::installer_drift(&alpha));
        }
        Err(e) => out.push(format!(
            "{} is missing or unreadable ({e}), so its archive count cannot be checked",
            workflow::ALPHA_WORKFLOW
        )),
    }
    out
}

/// Every problem `--check` finds in the workspace at `root`.
pub fn check(root: &Path) -> Result<Vec<String>> {
    let (root_manifest, members) = workspace::read_members(root)?;
    let names: Vec<String> = members.iter().map(|m| m.name.clone()).collect();
    let mut problems = manifest_problems(&root_manifest, &members)?;
    problems.extend(workflow_problems(root, &coverage::gated(&names)));
    Ok(problems)
}

// ── Running ──────────────────────────────────────────────────────────────────

/// Run against the working directory, which must be the workspace root.
pub fn run(mode: VersionMode) -> Result<()> {
    run_with(&RealRunner, mode, Path::new("."), &today())
}

/// Run against the workspace at `root`, dating a bump `date`.
pub fn run_with(runner: &dyn Runner, mode: VersionMode, root: &Path, date: &str) -> Result<()> {
    match mode {
        VersionMode::Check => {
            let problems = check(root)?;
            for problem in &problems {
                eprintln!("[version] {problem}");
            }
            anyhow::ensure!(
                problems.is_empty(),
                "{} version problem(s); see above. Run `cargo xtask version <X.Y.Z>` to \
                 move the version rather than editing it by hand.",
                problems.len()
            );
            println!(
                "version: one workspace version, inherited by every member; internal \
                 dependencies path-only; ci.yml's coverage matrix and ci-success needs \
                 complete; alpha.yml's archive and installer counts match its build matrix"
            );
            Ok(())
        }
        VersionMode::Set(new) => {
            // Everything is validated before anything is written, so a refusal
            // leaves the tree as it was.
            let manifest = workspace::read(root, ROOT_MANIFEST)?;
            let previous = workspace_version(&manifest)?;
            let changelog = workspace::read(root, CHANGELOG)?;
            let manifest = set_workspace_version(&manifest, &new)?;
            let changelog = roll_changelog(&changelog, &new, date)?;
            write(root, ROOT_MANIFEST, &manifest)?;
            write(root, CHANGELOG, &changelog)?;
            // The lockfile records the members' own versions, and CI rejects a
            // lockfile that disagrees with the manifests.
            anyhow::ensure!(
                runner.cargo(&["update", "--workspace"])?,
                "`cargo update --workspace` failed; {ROOT_MANIFEST} and {CHANGELOG} were \
                 already written"
            );
            println!(
                "version {previous} -> {new}. Review the diff; merging it to main cuts the alpha."
            );
            Ok(())
        }
    }
}

/// Write a workspace-relative file, naming it in the error.
fn write(root: &Path, relative: &str, contents: &str) -> Result<()> {
    std::fs::write(root.join(relative), contents).with_context(|| format!("writing {relative}"))
}

#[cfg(test)]
mod tests;
