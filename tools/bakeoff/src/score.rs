//! Scores and the selection rule: quality first, then speed.
//!
//! A run of one task scores `objective_weight × objective + (1 −
//! objective_weight) × rubric / 10` (either alone when the other is
//! missing). A model's quality is the mean over its graded runs, × 100.
//!
//! [`choose`] orders a role: sort by quality; the best is the first; any
//! later model less than [`QUALITY_MARGIN`] points behind the best that is
//! at least [`SPEED_FACTOR`] times faster (median latency) replaces it,
//! repeated to a fixed point. The rest follow by quality, alternating
//! family where they can, with at least two OpenAI ids present and exactly
//! one Meta id, last.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::candidates::{bare, family};

/// A quality lead under this many points is not worth the speed.
pub const QUALITY_MARGIN: f64 = 1.0;

/// How much faster (best's latency ÷ alt's) an alternative must be.
pub const SPEED_FACTOR: f64 = 1.5;

/// How many OpenAI ids each order should carry (Codex can reach them).
pub const MIN_OPENAI: usize = 2;

/// One run of one task by one model.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TaskRun {
    /// The task's id.
    pub task: String,
    /// Which repeat (0-based).
    pub run: u32,
    /// The objective score, 0..=1, when the task has one.
    pub objective: Option<f64>,
    /// The rubric mean, 0..=10, when judged.
    pub rubric: Option<f64>,
    /// The objective's share when both are present.
    pub objective_weight: f64,
    /// Wall-clock for the candidate's requests, in milliseconds.
    pub latency_ms: u64,
    /// The candidate's completion tokens.
    pub completion_tokens: u64,
    /// What the candidate's requests cost, in USD.
    pub cost: f64,
    /// What the judge cost, in USD.
    pub judge_cost: f64,
    /// Why it failed (refusal, timeout, schema miss), when it did.
    pub failure: Option<String>,
    /// The judge's problem, when it could not grade.
    pub judge_error: Option<String>,
    /// What the checks and the judge said.
    pub detail: String,
    /// The candidate's answer (the last turn's, for a conversation).
    pub answer: String,
    /// Whether its task needs the judge (a rubric or an answer key).
    #[serde(default)]
    pub judged: bool,
}

impl TaskRun {
    /// Its score, 0..=1, or `None` when nothing graded it. A run whose
    /// task needs the judge and whose judge failed is ungraded, never
    /// scored on its objective alone.
    pub fn score(&self) -> Option<f64> {
        if self.failure.is_some() && self.objective.is_none_or(|o| o == 0.0) {
            return Some(0.0);
        }
        if self.judged && self.judge_error.is_some() {
            return None;
        }
        match (self.objective, self.rubric) {
            (Some(o), Some(r)) => {
                Some(self.objective_weight * o + (1.0 - self.objective_weight) * r / 10.0)
            }
            (Some(o), None) => Some(o),
            (None, Some(r)) => Some(r / 10.0),
            (None, None) => None,
        }
    }
}

/// One model's numbers for one role.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ModelScore {
    /// The full id.
    pub model: String,
    /// Quality, 0-100.
    pub quality: f64,
    /// Median wall-clock per task run, in milliseconds.
    pub p50_latency_ms: f64,
    /// Completion tokens per second over all its runs.
    pub tokens_per_sec: f64,
    /// What its runs cost, in USD (judging excluded).
    pub cost: f64,
    /// Failed runs.
    pub failures: u32,
    /// Runs nothing could grade.
    pub ungraded: u32,
    /// Runs in all.
    pub runs: u32,
}

impl ModelScore {
    /// Whether any of its runs was graded; a model with none has no
    /// quality to rank by.
    pub fn graded(&self) -> bool {
        !(self.runs > 0 && self.ungraded == self.runs)
    }
}

/// The median of `values`, or 0 when empty.
pub fn median(values: &[f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let mid = sorted.len() / 2;
    if sorted.len().is_multiple_of(2) {
        (sorted[mid - 1] + sorted[mid]) / 2.0
    } else {
        sorted[mid]
    }
}

/// `model`'s numbers over `runs`.
pub fn summarize(model: &str, runs: &[TaskRun]) -> ModelScore {
    let scores: Vec<f64> = runs.iter().filter_map(TaskRun::score).collect();
    let quality = if scores.is_empty() {
        0.0
    } else {
        100.0 * scores.iter().sum::<f64>() / scores.len() as f64
    };
    let latencies: Vec<f64> = runs
        .iter()
        .filter(|r| r.latency_ms > 0)
        .map(|r| r.latency_ms as f64)
        .collect();
    let tokens: u64 = runs.iter().map(|r| r.completion_tokens).sum();
    let seconds: f64 = runs.iter().map(|r| r.latency_ms as f64 / 1000.0).sum();
    ModelScore {
        model: model.to_owned(),
        quality,
        p50_latency_ms: median(&latencies),
        tokens_per_sec: if seconds > 0.0 {
            tokens as f64 / seconds
        } else {
            0.0
        },
        cost: runs.iter().map(|r| r.cost).sum(),
        failures: runs.iter().filter(|r| r.failure.is_some()).count() as u32,
        ungraded: runs.iter().filter(|r| r.score().is_none()).count() as u32,
        runs: runs.len() as u32,
    }
}

/// A role's proposed order, and why.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Choice {
    /// Full ids, first choice first.
    pub order: Vec<String>,
    /// Each time a faster model replaced the best, and why.
    pub swaps: Vec<String>,
    /// What the order could not satisfy.
    pub warnings: Vec<String>,
}

impl Choice {
    /// The order as bare ids (`claude-opus-5.5`).
    pub fn bare_order(&self) -> Vec<String> {
        self.order.iter().map(|id| bare(id).to_owned()).collect()
    }
}

/// Whether `id` is a Meta model.
fn is_meta(id: &str) -> bool {
    family(id) == "meta"
}

/// The order for one role's `scores`.
pub fn choose(scores: &[ModelScore]) -> Choice {
    let mut choice = Choice::default();
    for s in scores.iter().filter(|s| !s.graded()) {
        choice.warnings.push(format!(
            "{} has no graded run (its judge failed every time); left out",
            bare(&s.model)
        ));
    }
    let scores: Vec<&ModelScore> = scores.iter().filter(|s| s.graded()).collect();
    let mut ranked: Vec<&ModelScore> = scores
        .iter()
        .copied()
        .filter(|s| !is_meta(&s.model))
        .collect();
    ranked.sort_by(|a, b| {
        b.quality
            .total_cmp(&a.quality)
            .then_with(|| a.p50_latency_ms.total_cmp(&b.p50_latency_ms))
            .then_with(|| a.model.cmp(&b.model))
    });
    let metas = {
        let mut metas: Vec<&ModelScore> = scores
            .iter()
            .copied()
            .filter(|s| is_meta(&s.model))
            .collect();
        metas.sort_by(|a, b| b.quality.total_cmp(&a.quality));
        metas
    };
    if let Some(&first) = ranked.first() {
        let best = fixed_point_best(&ranked, first, &mut choice.swaps);
        let rest: Vec<&ModelScore> = ranked
            .iter()
            .copied()
            .filter(|s| s.model != best.model)
            .collect();
        choice.order.push(best.model.clone());
        choice.order.extend(alternate(best, rest));
    }
    ensure_openai(&mut choice);
    match metas.first() {
        Some(meta) => choice.order.push(meta.model.clone()),
        None => choice
            .warnings
            .push("no Meta candidate was scored, so none is last".to_owned()),
    }
    if metas.len() > 1 {
        choice.warnings.push(format!(
            "{} Meta ids scored; only the best ({}) is kept, last",
            metas.len(),
            bare(&metas[0].model)
        ));
    }
    choice
}

/// The best after every swap the rule allows, recording each swap.
fn fixed_point_best<'a>(
    ranked: &[&'a ModelScore],
    first: &'a ModelScore,
    swaps: &mut Vec<String>,
) -> &'a ModelScore {
    let mut best = first;
    loop {
        let mut changed = false;
        for &alt in ranked {
            if alt.model == best.model {
                continue;
            }
            let behind = best.quality - alt.quality;
            if behind < QUALITY_MARGIN
                && alt.p50_latency_ms > 0.0
                && best.p50_latency_ms >= SPEED_FACTOR * alt.p50_latency_ms
            {
                swaps.push(format!(
                    "{} replaced {}: quality {:.1} vs {:.1} ({:+.1}, under {QUALITY_MARGIN} point) \
                     and p50 {:.1}s vs {:.1}s ({:.2}x faster, at least {SPEED_FACTOR}x)",
                    bare(&alt.model),
                    bare(&best.model),
                    alt.quality,
                    best.quality,
                    alt.quality - best.quality,
                    alt.p50_latency_ms / 1000.0,
                    best.p50_latency_ms / 1000.0,
                    best.p50_latency_ms / alt.p50_latency_ms,
                ));
                best = alt;
                changed = true;
            }
        }
        if !changed {
            return best;
        }
    }
}

/// `rest` (by quality) after `first`, each next one the best of a family
/// other than the previous one's when there is one.
fn alternate(first: &ModelScore, mut rest: Vec<&ModelScore>) -> Vec<String> {
    let mut order = Vec::new();
    let mut previous = family(&first.model);
    while !rest.is_empty() {
        let at = rest
            .iter()
            .position(|s| family(&s.model) != previous)
            .unwrap_or(0);
        let next = rest.remove(at);
        previous = family(&next.model);
        order.push(next.model.clone());
    }
    order
}

/// Warn when the order holds fewer than [`MIN_OPENAI`] OpenAI ids.
fn ensure_openai(choice: &mut Choice) {
    let openai = choice
        .order
        .iter()
        .filter(|id| family(id) == "openai")
        .count();
    if openai < MIN_OPENAI {
        choice.warnings.push(format!(
            "only {openai} OpenAI id(s) were scored; the order should carry {MIN_OPENAI}"
        ));
    }
}

/// Group runs by model.
pub fn by_model(runs: &[(String, TaskRun)]) -> BTreeMap<String, Vec<TaskRun>> {
    let mut grouped: BTreeMap<String, Vec<TaskRun>> = BTreeMap::new();
    for (model, run) in runs {
        grouped.entry(model.clone()).or_default().push(run.clone());
    }
    grouped
}

#[cfg(test)]
mod tests {
    use super::*;

    fn score(model: &str, quality: f64, latency_s: f64) -> ModelScore {
        ModelScore {
            model: model.into(),
            quality,
            p50_latency_ms: latency_s * 1000.0,
            ..ModelScore::default()
        }
    }

    #[test]
    fn task_runs_blend_objective_and_rubric() {
        let mut run = TaskRun {
            objective: Some(1.0),
            rubric: Some(5.0),
            objective_weight: 0.6,
            ..TaskRun::default()
        };
        assert!((run.score().unwrap() - 0.8).abs() < 1e-9);
        run.rubric = None;
        assert_eq!(run.score(), Some(1.0));
        run.objective = None;
        assert_eq!(run.score(), None);
        run.rubric = Some(7.0);
        assert!((run.score().unwrap() - 0.7).abs() < 1e-9);
        run.failure = Some("timed out".into());
        assert_eq!(run.score(), Some(0.0));
    }

    #[test]
    fn a_failed_judge_leaves_a_run_ungraded_not_objective_only() {
        let run = TaskRun {
            objective: Some(1.0),
            objective_weight: 0.6,
            judged: true,
            judge_error: Some("judge x: no JSON".into()),
            ..TaskRun::default()
        };
        assert_eq!(run.score(), None);
        let s = summarize("openai/a", &[run.clone(), run]);
        assert_eq!((s.ungraded, s.runs), (2, 2));
        assert!(!s.graded());
        let choice = choose(&[
            s,
            score("openai/b", 50.0, 1.0),
            score("openai/c", 40.0, 1.0),
        ]);
        assert_eq!(choice.bare_order(), ["b", "c"]);
        assert!(
            choice
                .warnings
                .iter()
                .any(|w| w.contains("a has no graded run")),
            "{:?}",
            choice.warnings
        );
    }

    #[test]
    fn medians_and_summaries() {
        assert_eq!(median(&[]), 0.0);
        assert_eq!(median(&[3.0, 1.0, 2.0]), 2.0);
        assert_eq!(median(&[4.0, 1.0, 2.0, 3.0]), 2.5);
        let runs = vec![
            TaskRun {
                objective: Some(1.0),
                latency_ms: 2000,
                completion_tokens: 100,
                cost: 0.1,
                ..TaskRun::default()
            },
            TaskRun {
                objective: Some(0.5),
                latency_ms: 4000,
                completion_tokens: 500,
                cost: 0.2,
                failure: None,
                ..TaskRun::default()
            },
            TaskRun {
                failure: Some("timed out".into()),
                latency_ms: 0,
                ..TaskRun::default()
            },
        ];
        let s = summarize("a/b", &runs);
        assert!((s.quality - 50.0).abs() < 1e-9);
        assert_eq!(s.p50_latency_ms, 3000.0);
        assert!((s.tokens_per_sec - 100.0).abs() < 1e-9);
        assert!((s.cost - 0.3).abs() < 1e-9);
        assert_eq!((s.failures, s.ungraded, s.runs), (1, 0, 3));
        assert_eq!(summarize("a/b", &[]).quality, 0.0);
    }

    #[test]
    fn a_much_faster_model_within_a_point_takes_first_place() {
        let scores = vec![
            score("anthropic/claude-opus-5.5", 92.0, 10.0),
            score("openai/gpt-6.1-sol", 91.5, 6.0),
            score("openai/gpt-6.1-terra", 85.0, 2.0),
            score("meta/muse-spark-1.3", 95.0, 1.0),
        ];
        let choice = choose(&scores);
        assert_eq!(
            choice.bare_order(),
            [
                "gpt-6.1-sol",
                "claude-opus-5.5",
                "gpt-6.1-terra",
                "muse-spark-1.3"
            ]
        );
        assert_eq!(choice.swaps.len(), 1);
        assert!(
            choice.swaps[0].contains("gpt-6.1-sol replaced claude-opus-5.5"),
            "{:?}",
            choice.swaps
        );
        assert!(choice.warnings.is_empty(), "{:?}", choice.warnings);
    }

    #[test]
    fn a_slower_or_worse_alternative_never_swaps() {
        // Within a point but only 1.4x faster; 1.5x faster but 1.0 behind.
        let scores = vec![
            score("anthropic/a", 90.0, 14.0),
            score("openai/b", 89.5, 10.0),
            score("openai/c", 89.0, 9.0),
        ];
        let choice = choose(&scores);
        assert_eq!(choice.order[0], "anthropic/a");
        assert!(choice.swaps.is_empty());
    }

    #[test]
    fn swaps_chain_to_a_fixed_point() {
        let scores = vec![
            score("anthropic/a", 90.0, 9.0),
            score("openai/b", 89.4, 6.0),
            score("google/c", 88.6, 3.0),
            score("openai/d", 80.0, 0.5),
        ];
        let choice = choose(&scores);
        assert_eq!(choice.order[0], "google/c");
        assert_eq!(choice.swaps.len(), 2);
    }

    #[test]
    fn the_rest_alternate_family_and_meta_is_last_once() {
        let scores = vec![
            score("anthropic/a1", 95.0, 10.0),
            score("anthropic/a2", 94.0, 10.0),
            score("anthropic/a3", 93.0, 10.0),
            score("openai/o1", 90.0, 10.0),
            score("google/g1", 89.0, 10.0),
            score("meta/m1", 80.0, 10.0),
            score("meta/m2", 85.0, 10.0),
        ];
        let choice = choose(&scores);
        assert_eq!(choice.bare_order(), ["a1", "o1", "a2", "g1", "a3", "m2"]);
        assert_eq!(choice.warnings.len(), 2, "{:?}", choice.warnings);
        assert!(choice.warnings.iter().any(|w| w.contains("only 1 OpenAI")));
        assert!(choice.warnings.iter().any(|w| w.contains("2 Meta ids")));
    }

    #[test]
    fn missing_meta_and_empty_roles_warn() {
        let choice = choose(&[score("openai/a", 1.0, 1.0), score("openai/b", 1.0, 1.0)]);
        assert_eq!(
            choice.warnings,
            ["no Meta candidate was scored, so none is last"]
        );
        let empty = choose(&[]);
        assert!(empty.order.is_empty());
        assert_eq!(empty.warnings.len(), 2);
    }

    #[test]
    fn runs_group_by_model() {
        let runs = vec![
            ("a".to_owned(), TaskRun::default()),
            ("b".to_owned(), TaskRun::default()),
            ("a".to_owned(), TaskRun::default()),
        ];
        let grouped = by_model(&runs);
        assert_eq!(grouped["a"].len(), 2);
        assert_eq!(grouped["b"].len(), 1);
    }
}
