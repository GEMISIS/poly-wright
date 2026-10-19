//! Just enough YAML for `version --check` to read the two workflows.
//!
//! There is no YAML crate in the workspace, and none is needed: the checks only
//! read a few lists, and the workflows follow fixed conventions that an
//! indentation-aware line scan reads exactly.
//!
//! - Jobs are keys indented two spaces directly under a column-zero `jobs:`.
//! - A list is either a one-line flow sequence (`needs: [a, b]`) or a block
//!   sequence (`- a` lines indented under the key).
//! - alpha.yml's build matrix is a list of `- target: <triple>` entries,
//!   each with an `installer: <file>` key, and the expected counts are
//!   `EXPECTED_ARCHIVES: "N"` and `EXPECTED_INSTALLERS: "N"` lines.
//!
//! Anything that does not follow them reads as absent, and the checks report
//! an absent list as a problem rather than treating it as empty.

/// One job: its id and the lines of its body, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Job<'a> {
    /// The key under `jobs:` (`test`, `ci-success`).
    pub id: &'a str,
    /// Every line after the key up to the next job, blank lines included.
    pub lines: Vec<&'a str>,
}

/// How many spaces `line` starts with.
fn indent(line: &str) -> usize {
    line.len() - line.trim_start_matches(' ').len()
}

/// Whether a line carries no YAML: blank, or only a comment.
fn is_blank(line: &str) -> bool {
    let trimmed = line.trim();
    trimmed.is_empty() || trimmed.starts_with('#')
}

/// `text` with a trailing ` # comment` removed and surrounding space trimmed.
fn strip_comment(text: &str) -> &str {
    let text = text.trim();
    if text.starts_with('#') {
        return "";
    }
    text.split_once(" #")
        .map_or(text, |(value, _)| value)
        .trim()
}

/// `text` without one layer of matching single or double quotes.
fn unquote(text: &str) -> &str {
    let text = text.trim();
    for quote in ['"', '\''] {
        if let Some(inner) = text
            .strip_prefix(quote)
            .and_then(|rest| rest.strip_suffix(quote))
        {
            return inner;
        }
    }
    text
}

/// The id a line declares if it is a job key: exactly two spaces, then
/// `id:` with nothing but a comment after the colon.
fn job_key(line: &str) -> Option<&str> {
    let body = line.strip_prefix("  ")?;
    if body.starts_with(' ') || body.starts_with('#') {
        return None;
    }
    let (id, rest) = body.split_once(':')?;
    strip_comment(rest).is_empty().then(|| unquote(id))
}

/// Every job in `workflow`, in order.
pub fn jobs(workflow: &str) -> Vec<Job<'_>> {
    let mut out: Vec<Job<'_>> = Vec::new();
    let mut lines = workflow
        .lines()
        .skip_while(|l| indent(l) != 0 || strip_comment(l) != "jobs:");
    lines.next();
    for line in lines {
        if !is_blank(line) && indent(line) == 0 {
            break;
        }
        if let Some(id) = job_key(line) {
            out.push(Job {
                id,
                lines: Vec::new(),
            });
        } else if let Some(job) = out.last_mut() {
            job.lines.push(line);
        }
    }
    out
}

/// The job called `id`, if `workflow` has one.
pub fn job<'a>(workflow: &'a str, id: &str) -> Option<Job<'a>> {
    jobs(workflow).into_iter().find(|j| j.id == id)
}

/// The list under the first `key:` in `lines`: a flow sequence (possibly over
/// several lines), a block sequence, or a single scalar. `None` when the key
/// is absent.
pub fn sequence(lines: &[&str], key: &str) -> Option<Vec<String>> {
    let prefix = format!("{key}:");
    let at = lines
        .iter()
        .position(|l| l.trim_start().starts_with(&prefix))?;
    let key_line = lines[at];
    let key_indent = indent(key_line);
    let value = strip_comment(key_line.trim_start().strip_prefix(&prefix).unwrap_or(""));
    let rest = lines.get(at + 1..).unwrap_or_default();

    if let Some(flow) = value.strip_prefix('[') {
        let mut text = flow.to_owned();
        let mut more = rest.iter();
        while !text.contains(']') {
            let Some(line) = more.next() else {
                break;
            };
            text.push(' ');
            text.push_str(strip_comment(line));
        }
        let inner = text
            .split_once(']')
            .map_or(text.as_str(), |(inner, _)| inner);
        return Some(
            inner
                .split(',')
                .map(unquote)
                .filter(|item| !item.is_empty())
                .map(str::to_owned)
                .collect(),
        );
    }
    if !value.is_empty() {
        return Some(vec![unquote(value).to_owned()]);
    }
    Some(
        rest.iter()
            .filter(|l| !is_blank(l))
            .take_while(|l| indent(l) > key_indent)
            .filter_map(|l| l.trim_start().strip_prefix("- "))
            .map(|item| unquote(strip_comment(item)).to_owned())
            .collect(),
    )
}

/// How many `- target:` entries the job lists.
pub fn target_count(job: &Job<'_>) -> usize {
    job.lines
        .iter()
        .filter(|l| l.trim_start().starts_with("- target:"))
        .count()
}

/// Every `EXPECTED_ARCHIVES:` value in `workflow`, unquoted, in order.
pub fn expected_archives(workflow: &str) -> Vec<String> {
    expected(workflow, "EXPECTED_ARCHIVES")
}

/// Every `<key>:` value in `workflow`, unquoted, in order.
pub fn expected(workflow: &str, key: &str) -> Vec<String> {
    let prefix = format!("{key}:");
    workflow
        .lines()
        .filter_map(|l| l.trim_start().strip_prefix(prefix.as_str()))
        .map(|value| unquote(strip_comment(value)).to_owned())
        .collect()
}

/// The job's `- target:` entries in order, each with its `installer:`
/// value, if it has one.
pub fn matrix_entries(job: &Job<'_>) -> Vec<(String, Option<String>)> {
    let mut entries: Vec<(String, Option<String>)> = Vec::new();
    for line in &job.lines {
        let line = line.trim_start();
        if let Some(target) = line.strip_prefix("- target:") {
            entries.push((unquote(strip_comment(target)).to_owned(), None));
        } else if let (Some(installer), Some(entry)) =
            (line.strip_prefix("installer:"), entries.last_mut())
        {
            entry.1 = Some(unquote(strip_comment(installer)).to_owned());
        }
    }
    entries
}

// ── The checks ───────────────────────────────────────────────────────────────

/// Path of the CI workflow, relative to the workspace root.
pub const CI_WORKFLOW: &str = ".github/workflows/ci.yml";

/// Path of the alpha release workflow, relative to the workspace root.
pub const ALPHA_WORKFLOW: &str = ".github/workflows/alpha.yml";

/// The job whose matrix gates coverage per package.
pub const COVERAGE_JOB: &str = "coverage";

/// The aggregate job branch protection requires.
pub const CI_SUCCESS_JOB: &str = "ci-success";

/// Every way ci.yml's coverage matrix differs from the gated packages.
///
/// Order does not matter; membership does. A package left out is never gated
/// in CI, and an extra entry gates something that should not be.
pub fn matrix_drift(ci: &str, gated: &[String]) -> Vec<String> {
    let Some(coverage) = job(ci, COVERAGE_JOB) else {
        return vec![format!("{CI_WORKFLOW} has no `{COVERAGE_JOB}` job")];
    };
    let Some(listed) = sequence(&coverage.lines, "package") else {
        return vec![format!(
            "{CI_WORKFLOW}'s `{COVERAGE_JOB}` job has no `package:` matrix"
        )];
    };
    let mut drift: Vec<String> = gated
        .iter()
        .filter(|pkg| !listed.contains(pkg))
        .map(|pkg| format!("{pkg} is gated but missing from {CI_WORKFLOW}'s coverage matrix"))
        .collect();
    for (i, pkg) in listed.iter().enumerate() {
        if !gated.contains(pkg) {
            drift.push(format!(
                "{pkg} is in {CI_WORKFLOW}'s coverage matrix but is not a gated package \
                 (the ungated members are {})",
                crate::coverage::UNGATED.join(", ")
            ));
        } else if listed.get(..i).unwrap_or_default().contains(pkg) {
            drift.push(format!(
                "{pkg} is listed twice in {CI_WORKFLOW}'s coverage matrix"
            ));
        }
    }
    drift
}

/// Every way `ci-success`'s `needs:` differs from the other jobs in ci.yml.
///
/// `ci-success` is the one check branch protection requires, so a job it does
/// not need can fail without blocking a merge.
pub fn needs_drift(ci: &str) -> Vec<String> {
    let all = jobs(ci);
    let Some(aggregate) = all.iter().find(|j| j.id == CI_SUCCESS_JOB) else {
        return vec![format!("{CI_WORKFLOW} has no `{CI_SUCCESS_JOB}` job")];
    };
    let Some(needs) = sequence(&aggregate.lines, "needs") else {
        return vec![format!(
            "{CI_WORKFLOW}'s `{CI_SUCCESS_JOB}` job has no `needs:` list"
        )];
    };
    let others: Vec<&str> = all
        .iter()
        .map(|j| j.id)
        .filter(|id| *id != CI_SUCCESS_JOB)
        .collect();
    let mut drift: Vec<String> = others
        .iter()
        .filter(|id| !needs.iter().any(|n| n == *id))
        .map(|id| {
            format!(
                "`{id}` is not in `{CI_SUCCESS_JOB}`'s needs, so it can fail without \
                 blocking a merge"
            )
        })
        .collect();
    drift.extend(
        needs
            .iter()
            .filter(|n| !others.contains(&n.as_str()))
            .map(|n| {
                format!("`{CI_SUCCESS_JOB}` needs `{n}`, which is not another job in {CI_WORKFLOW}")
            }),
    );
    drift
}

/// Every way alpha.yml's build matrix disagrees with `EXPECTED_ARCHIVES`.
///
/// The release step counts the archives it collected against that number, so
/// a target added to the matrix alone fails the release, and one removed from
/// it alone ships a release missing a platform.
pub fn archive_drift(alpha: &str) -> Vec<String> {
    let values = expected_archives(alpha);
    let Some(first) = values.first() else {
        return vec![format!(
            "{ALPHA_WORKFLOW} has no `EXPECTED_ARCHIVES: \"N\"` line"
        )];
    };
    if let Some(other) = values.iter().find(|v| *v != first) {
        return vec![format!(
            "{ALPHA_WORKFLOW} sets EXPECTED_ARCHIVES to both {first} and {other}"
        )];
    }
    let Ok(expected) = first.parse::<usize>() else {
        return vec![format!(
            "{ALPHA_WORKFLOW}'s EXPECTED_ARCHIVES is `{first}`, not a number"
        )];
    };
    let matrices: Vec<(&str, usize)> = jobs(alpha)
        .iter()
        .map(|j| (j.id, target_count(j)))
        .filter(|(_, count)| *count > 0)
        .collect();
    if matrices.is_empty() {
        return vec![format!(
            "{ALPHA_WORKFLOW} has no build matrix with `- target:` entries"
        )];
    }
    matrices
        .into_iter()
        .filter(|(_, count)| *count != expected)
        .map(|(id, count)| {
            format!(
                "{ALPHA_WORKFLOW}'s `{id}` matrix lists {count} target(s) but \
                 EXPECTED_ARCHIVES is {expected}"
            )
        })
        .collect()
}

/// Every way alpha.yml's installers disagree with `EXPECTED_INSTALLERS` or
/// with `cargo xtask package`.
///
/// Every target ships an installer beside its archive. Its `installer:` must
/// be the file `cargo xtask package` makes for that target, which is what
/// the build uploads, and the release step counts them against
/// `EXPECTED_INSTALLERS`.
pub fn installer_drift(alpha: &str) -> Vec<String> {
    let values = expected(alpha, "EXPECTED_INSTALLERS");
    let Some(first) = values.first() else {
        return vec![format!(
            "{ALPHA_WORKFLOW} has no `EXPECTED_INSTALLERS: \"N\"` line"
        )];
    };
    let Ok(expected) = first.parse::<usize>() else {
        return vec![format!(
            "{ALPHA_WORKFLOW}'s EXPECTED_INSTALLERS is `{first}`, not a number"
        )];
    };
    let mut drift = Vec::new();
    for job in jobs(alpha) {
        let entries = matrix_entries(&job);
        if entries.is_empty() {
            continue;
        }
        for (target, installer) in &entries {
            let made = crate::package::Target::parse(target).map(|t| t.installer());
            match (installer, made) {
                (None, _) => drift.push(format!(
                    "{ALPHA_WORKFLOW}'s `{target}` entry has no `installer:`"
                )),
                (Some(_), Err(e)) => drift.push(format!("{ALPHA_WORKFLOW}: {e}")),
                (Some(named), Ok(made)) if *named != made => drift.push(format!(
                    "{ALPHA_WORKFLOW}'s `{target}` installer is `{named}`, but \
                     `cargo xtask package` makes `{made}`"
                )),
                (Some(_), Ok(_)) => {}
            }
        }
        let listed = entries.iter().filter(|(_, i)| i.is_some()).count();
        if listed != expected {
            drift.push(format!(
                "{ALPHA_WORKFLOW}'s `{}` matrix lists {listed} installer(s) but \
                 EXPECTED_INSTALLERS is {expected}",
                job.id
            ));
        }
    }
    drift
}

#[cfg(test)]
mod tests;
