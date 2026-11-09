//! The outputs: `report.md`, `report.json` and `roles.proposed.toml`.

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::candidates::{Candidates, bare};
use crate::score::{self, Choice, ModelScore, Rules, TaskRun, unit_cost};

/// One role's results.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RoleReport {
    /// The role.
    pub role: String,
    /// Each model's numbers, best quality first.
    pub scores: Vec<ModelScore>,
    /// The proposed order.
    pub choice: Choice,
    /// Model → its judge.
    pub judges: BTreeMap<String, String>,
    /// Every run, by model.
    pub runs: BTreeMap<String, Vec<TaskRun>>,
}

/// The whole bake-off.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Report {
    /// When it started (local time).
    pub started: String,
    /// Repeats per task.
    pub runs_per_task: u32,
    /// The spend cap, in USD.
    pub max_spend: f64,
    /// What was spent, in USD (fresh requests only; cached ones are free).
    pub spent: f64,
    /// Why it stopped early, when it did.
    pub aborted: Option<String>,
    /// Each role.
    pub roles: Vec<RoleReport>,
}

/// Seconds, from milliseconds, to one decimal.
fn secs(ms: f64) -> String {
    format!("{:.1}s", ms / 1000.0)
}

/// What one completed run of `s` cost, or `unknown` when no cost was
/// reported. The tie-bands order by the same number, so models run a
/// different number of times compare.
fn cost_per_run(s: &ModelScore) -> String {
    unit_cost(s).map_or_else(|| "unknown".to_owned(), |cost| format!("{cost:.4}"))
}

/// The models that answered for a requested id when they differ from it (a
/// router answers with the model it chose), one line per requested id, or
/// nothing when every answer came from the model asked for.
fn answered_by(role: &RoleReport) -> String {
    let mut out = String::new();
    for (requested, runs) in &role.runs {
        let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
        for answered in runs.iter().filter_map(|run| run.answered_by.as_deref()) {
            if answered != requested {
                *counts.entry(answered).or_default() += 1;
            }
        }
        if !counts.is_empty() {
            let list: Vec<String> = counts
                .iter()
                .map(|(model, n)| format!("{model} ({n})"))
                .collect();
            out.push_str(&format!(
                "\nAnswered by, for {}: {}\n",
                bare(requested),
                list.join(", ")
            ));
        }
    }
    out
}

/// The Markdown report.
pub fn markdown(report: &Report) -> String {
    let mut md = format!(
        "# Model bake-off, {}\n\n{} run(s) per task. Spent ${:.4} of a ${:.2} cap.\n",
        report.started, report.runs_per_task, report.spent, report.max_spend
    );
    if let Some(why) = &report.aborted {
        md.push_str(&format!(
            "\n**Stopped early: {why}.** The numbers below cover only the runs that finished.\n"
        ));
    }
    md.push_str(
        "\nQuality is 0-100 (objective checks blended with the judge's rubric). The order puts \
         quality first; a model less than 1 point behind the best that is at least 1.5x faster \
         takes its place. Models within 1 point of each other are a tie band, ordered by that \
         speed rule, then cost, then candidate order, alternating family where the band lets \
         it. A model with a failed task goes after every model without one. A candidate-only \
         model is proposed only when it leads the rest by more than 3 points. Lists carry two \
         OpenAI ids and end with one Meta id.\n",
    );
    for role in &report.roles {
        md.push_str(&format!("\n## {}\n\n", role.role));
        md.push_str(
            "| Model | Quality | p50 latency | Tokens/s | Cost per run (USD) | Failures | Judge |\n",
        );
        md.push_str("|---|---:|---:|---:|---:|---:|---|\n");
        for s in &role.scores {
            let judge = role.judges.get(&s.model).map_or("-", |j| bare(j));
            let ungraded = match s.ungraded {
                0 => String::new(),
                n => format!(" ({n} ungraded)"),
            };
            let quality = match s.graded() {
                true => format!("{:.1}", s.quality),
                false => "ungraded".to_owned(),
            };
            md.push_str(&format!(
                "| {} | {quality} | {} | {:.0} | {} | {}/{}{ungraded} | {judge} |\n",
                bare(&s.model),
                secs(s.p50_latency_ms),
                s.tokens_per_sec,
                cost_per_run(s),
                s.failures,
                s.runs,
            ));
        }
        md.push_str(&answered_by(role));
        md.push_str(&format!(
            "\n**Proposed order:** `{}`\n",
            role.choice.bare_order().join("`, `")
        ));
        for swap in &role.choice.swaps {
            md.push_str(&format!("\n- Swap: {swap}"));
        }
        for warning in &role.choice.warnings {
            md.push_str(&format!("\n- Warning: {warning}"));
        }
        for note in &role.choice.notes {
            md.push_str(&format!("\n- Note: {note}"));
        }
        if !role.choice.swaps.is_empty()
            || !role.choice.warnings.is_empty()
            || !role.choice.notes.is_empty()
        {
            md.push('\n');
        }
        for (heading, lines) in [
            (
                "Tie-band ordering (not head swaps)",
                &role.choice.band_notes,
            ),
            (
                "Not in the proposed order, or placed late",
                &role.choice.held_back,
            ),
        ] {
            if !lines.is_empty() {
                md.push_str(&format!("\n**{heading}:**\n\n"));
                for line in lines {
                    md.push_str(&format!("- {line}\n"));
                }
            }
        }
        let failures: Vec<String> =
            role.runs
                .iter()
                .flat_map(|(model, runs)| {
                    runs.iter().filter_map(move |r| {
                        r.failure.as_ref().or(r.judge_error.as_ref()).map(|why| {
                            format!("- {} {} run {}: {why}", bare(model), r.task, r.run + 1)
                        })
                    })
                })
                .collect();
        if !failures.is_empty() {
            md.push_str(&format!("\nFailures:\n{}\n", failures.join("\n")));
        }
    }
    md
}

/// The proposed roles table, as TOML (`[roles] defined = [...]`).
pub fn roles_toml(report: &Report) -> String {
    let mut text = format!(
        "# Proposed by the bake-off of {}; approve by hand before copying into the roles table.\n\n[roles]\n",
        report.started
    );
    for role in &report.roles {
        let table = polywright_core::capability::roles::table();
        let ids: Vec<String> = role
            .choice
            .bare_order()
            .iter()
            .map(|id| format!("\"{}\"", table.canonical(id)))
            .collect();
        text.push_str(&format!("{} = [{}]\n", role.role, ids.join(", ")));
    }
    text
}

/// Keep only the roles in `roles` (all when empty) and the models `wants`,
/// in `report`.
pub fn select(report: &mut Report, roles: &[String], wants: impl Fn(&str) -> bool) {
    report
        .roles
        .retain(|role| roles.is_empty() || roles.contains(&role.role));
    for role in &mut report.roles {
        role.scores.retain(|s| wants(&s.model));
        role.runs.retain(|model, _| wants(model));
        role.judges.retain(|model, _| wants(model));
    }
}

/// Recompute every role's proposed order in `report` from its scores under
/// `candidates`, `keep` and `max_failure_rate`, without running anything. A
/// role `candidates` does not list breaks ties by the report's own model
/// order, and says so.
pub fn rescore(report: &mut Report, candidates: &Candidates, keep: usize, max_failure_rate: f64) {
    for role in &mut report.roles {
        let reported: Vec<String> = role.scores.iter().map(|s| s.model.clone()).collect();
        role.scores.sort_by(|a, b| b.quality.total_cmp(&a.quality));
        let mut rules = Rules::for_role(candidates, &role.role, keep, max_failure_rate);
        let unlisted = !candidates.roles.contains_key(&role.role);
        if unlisted {
            rules.order = reported;
        }
        role.choice = score::choose_with(&role.scores, &rules);
        if unlisted {
            role.choice.warnings.push(format!(
                "role `{}` is not in candidates.toml; ties are broken by the report's own \
                 model order",
                role.role
            ));
        }
    }
}

/// Read the `report.json` at `path`.
pub fn read(path: &Path) -> Result<Report> {
    let text =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    serde_json::from_str(&text).with_context(|| format!("parsing {}", path.display()))
}

/// Write the three outputs into `out`.
pub fn write(out: &Path, report: &Report) -> Result<()> {
    std::fs::create_dir_all(out)?;
    std::fs::write(out.join("report.md"), markdown(report))?;
    std::fs::write(
        out.join("report.json"),
        serde_json::to_string_pretty(report)?,
    )?;
    std::fs::write(out.join("roles.proposed.toml"), roles_toml(report))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report() -> Report {
        let scores = vec![
            ModelScore {
                model: "openai/gpt-6.1-sol".into(),
                quality: 91.5,
                p50_latency_ms: 6000.0,
                tokens_per_sec: 80.0,
                cost: 0.01,
                failures: 0,
                ungraded: 1,
                runs: 2,
            },
            ModelScore {
                model: "meta/muse-spark-1.3".into(),
                quality: 70.0,
                p50_latency_ms: 2000.0,
                ..ModelScore::default()
            },
        ];
        let mut runs = BTreeMap::new();
        runs.insert(
            "meta/muse-spark-1.3".to_owned(),
            vec![TaskRun {
                task: "fast/a".into(),
                failure: Some("timed out".into()),
                ..TaskRun::default()
            }],
        );
        Report {
            started: "2026-11-08 14:00".into(),
            runs_per_task: 1,
            max_spend: 5.0,
            spent: 1.25,
            aborted: Some("the spend cap was reached".into()),
            roles: vec![RoleReport {
                role: "fast".into(),
                choice: crate::score::choose(&scores),
                scores,
                judges: BTreeMap::from([(
                    "openai/gpt-6.1-sol".to_owned(),
                    "anthropic/claude-opus-5.5".to_owned(),
                )]),
                runs,
            }],
        }
    }

    #[test]
    fn the_markdown_has_a_table_order_reasons_and_failures() {
        let md = markdown(&report());
        for said in [
            "Spent $1.2500 of a $5.00 cap",
            "Stopped early: the spend cap was reached",
            "## fast",
            "| gpt-6.1-sol | 91.5 | 6.0s | 80 | 0.0050 | 0/2 (1 ungraded) | claude-opus-5.5 |",
            "Cost per run (USD)",
            "| muse-spark-1.3 | 70.0 | 2.0s |",
            "**Proposed order:** `gpt-6.1-sol`, `muse-spark-1.3`",
            "- Warning: only 1 OpenAI id(s)",
            "- muse-spark-1.3 fast/a run 1: timed out",
        ] {
            assert!(md.contains(said), "{said}\n{md}");
        }
    }

    #[test]
    fn a_router_s_answers_are_named_when_they_differ_from_the_request() {
        let mut report = report();
        report.roles[0].runs.insert(
            "openrouter/auto-code".to_owned(),
            vec![
                TaskRun {
                    answered_by: Some("anthropic/claude-opus-5.5".into()),
                    ..TaskRun::default()
                },
                TaskRun {
                    answered_by: Some("openrouter/auto-code".into()),
                    ..TaskRun::default()
                },
                TaskRun::default(),
            ],
        );
        let md = markdown(&report);
        assert!(
            md.contains("Answered by, for auto-code: anthropic/claude-opus-5.5 (1)"),
            "{md}"
        );
        // A model that answered as asked, or gave no name, adds nothing.
        assert_eq!(md.matches("Answered by").count(), 1);
        assert_eq!(
            cost_per_run(&ModelScore::default()),
            "unknown",
            "no cost reported"
        );
    }

    #[test]
    fn the_roles_file_is_bare_ids_and_parses() {
        let text = roles_toml(&report());
        assert!(
            text.contains("fast = [\"gpt-6.1-sol\", \"muse-spark-1.3\"]"),
            "{text}"
        );
        let parsed: toml::Value = toml::from_str(&text).unwrap();
        assert_eq!(parsed["roles"]["fast"][1].as_str(), Some("muse-spark-1.3"));
    }

    #[test]
    fn writing_puts_three_files_and_the_json_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("nested/out");
        write(&out, &report()).unwrap();
        for file in ["report.md", "report.json", "roles.proposed.toml"] {
            assert!(out.join(file).is_file(), "{file}");
        }
        let back: Report =
            serde_json::from_str(&std::fs::read_to_string(out.join("report.json")).unwrap())
                .unwrap();
        assert_eq!(back, report());
    }
}
