//! Scores and the selection rule: quality first, then speed.
//!
//! A run of one task scores `objective_weight × objective + (1 −
//! objective_weight) × rubric / 10` (either alone when the other is
//! missing). A model's quality is the mean over its graded runs, × 100.
//!
//! [`choose`] orders a role: sort by quality; the best is the first; any
//! later model less than [`QUALITY_MARGIN`] points behind the best that is
//! at least [`SPEED_FACTOR`] times faster (median latency) replaces it,
//! repeated to a fixed point. The rest follow in tie bands: runs of models
//! whose quality is within [`TIE_BAND`] points of the band's best. Bands
//! keep their quality order; only inside a band is the order loosened, and
//! there it goes by the swap rule first (a model at least
//! [`SPEED_FACTOR`] times faster than the head takes it), then by cost
//! ascending, then by the candidate list's order, alternating family where
//! the band lets it (never lifting a model over one that scored more than
//! [`TIE_BAND`] points higher). Models named `candidate_only` are
//! measured and reported, but are proposed only when they beat every other
//! model that will head the list (Meta included) by more than
//! [`CANDIDATE_ONLY_LEAD`] points. A model that failed
//! [`Rules::max_failure_rate`] of its runs goes after every model that did
//! not (a lone failure is already charged in quality). A band is ordered by
//! mean cost per completed run; a model with no reported cost sorts after
//! priced ones. The list is trimmed to [`Rules::keep`] entries with at
//! least two OpenAI ids present and exactly one Meta id, last; to meet that
//! it never drops the head or a model well above the lowest kept one, and
//! grows instead.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::candidates::{bare, family};

/// A quality lead under this many points is not worth the speed.
pub const QUALITY_MARGIN: f64 = 1.0;

/// How much faster (best's latency ÷ alt's) an alternative must be.
pub const SPEED_FACTOR: f64 = 1.5;

/// Models whose quality is within this many points of a band's best are a
/// tie: speed, cost and family may reorder them.
pub const TIE_BAND: f64 = 1.0;

/// A `candidate_only` model is proposed only when it beats every other
/// model by more than this many points.
pub const CANDIDATE_ONLY_LEAD: f64 = 3.0;

/// How many entries a proposed list keeps by default.
pub const DEFAULT_KEEP: usize = 7;

/// The failure rate in a role from which a model goes after the others.
pub const DEFAULT_MAX_FAILURE_RATE: f64 = 0.25;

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
    /// The model that answered, as the response names it, when it does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answered_by: Option<String>,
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
    /// Each time a faster model replaced the best (took the head), and why.
    pub swaps: Vec<String>,
    /// How each pick inside a tie band was ordered (speed, cost, candidate
    /// order, family); never a head swap.
    #[serde(default)]
    pub band_notes: Vec<String>,
    /// Each model not in the order, or placed after the others, and why.
    #[serde(default)]
    pub held_back: Vec<String>,
    /// What the order could not satisfy.
    pub warnings: Vec<String>,
    /// Other things worth knowing about the order (unknown costs).
    #[serde(default)]
    pub notes: Vec<String>,
}

/// What shapes one role's proposed order besides the scores.
#[derive(Debug, Clone, PartialEq)]
pub struct Rules {
    /// How many entries the list keeps, the Meta id included.
    pub keep: usize,
    /// The failure rate (failed runs over runs) from which a model goes
    /// after every model below it.
    pub max_failure_rate: f64,
    /// Full ids measured but proposed only on a clear lead.
    pub candidate_only: Vec<String>,
    /// The role's candidates in `candidates.toml` order, the last tie-break.
    pub order: Vec<String>,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            keep: DEFAULT_KEEP,
            max_failure_rate: DEFAULT_MAX_FAILURE_RATE,
            candidate_only: Vec::new(),
            order: Vec::new(),
        }
    }
}

impl Rules {
    /// The rules for `role` under `candidates`, keeping `keep` entries and
    /// demoting from `max_failure_rate`.
    pub fn for_role(
        candidates: &crate::candidates::Candidates,
        role: &str,
        keep: usize,
        max_failure_rate: f64,
    ) -> Self {
        Self {
            keep,
            max_failure_rate,
            candidate_only: candidates.candidate_only.clone(),
            order: candidates.roles.get(role).cloned().unwrap_or_default(),
        }
    }

    /// Whether `id` is proposed only on a clear lead.
    fn is_candidate_only(&self, id: &str) -> bool {
        self.candidate_only.iter().any(|named| named == id)
    }

    /// Where `id` stands in the candidate list; last when absent.
    fn place(&self, id: &str) -> usize {
        self.order
            .iter()
            .position(|named| named == id)
            .unwrap_or(usize::MAX)
    }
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

/// The order for one role's `scores` under the default rules.
pub fn choose(scores: &[ModelScore]) -> Choice {
    choose_with(scores, &Rules::default())
}

/// Whether `s` failed often enough in its role to go after every model
/// that did not: at least `rules.max_failure_rate` of its runs.
fn demoted(s: &ModelScore, rules: &Rules) -> bool {
    s.failures > 0
        && s.runs > 0
        && f64::from(s.failures) >= rules.max_failure_rate * f64::from(s.runs) - 1e-9
}

/// What one completed run of `s` cost on average, or `None` when the
/// provider reported no cost for any of them.
pub fn unit_cost(s: &ModelScore) -> Option<f64> {
    let completed = s.runs.saturating_sub(s.failures);
    (completed > 0 && s.cost > 0.0).then(|| s.cost / f64::from(completed))
}

/// The order for one role's `scores` under `rules`.
pub fn choose_with(scores: &[ModelScore], rules: &Rules) -> Choice {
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
    let best_other = best_other(&scores, rules);
    let proposed = proposable(ranked, rules, best_other, &mut choice.held_back);
    let (failed, clean): (Vec<&ModelScore>, Vec<&ModelScore>) =
        proposed.into_iter().partition(|s| demoted(s, rules));
    for s in &failed {
        choice.held_back.push(format!(
            "{}: failure rate {}/{}, placed after every model that failed less",
            bare(&s.model),
            s.failures,
            s.runs
        ));
    }
    let mut order: Vec<&ModelScore> = Vec::new();
    arrange(clean, rules, &mut order, &mut choice);
    arrange(failed, rules, &mut order, &mut choice);
    let room = rules.keep.saturating_sub(usize::from(!metas.is_empty()));
    let (order, cut, grew) = trim(order, room);
    for s in cut {
        choice
            .held_back
            .push(format!("{}: trimmed (keep {})", bare(&s.model), rules.keep));
    }
    if grew {
        choice.warnings.push(format!(
            "the list is longer than --keep {}: two OpenAI ids could not be carried without \
             dropping the head or a model that out-scores a kept one",
            rules.keep
        ));
    }
    choice.order.extend(order.iter().map(|s| s.model.clone()));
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

/// The best quality among the models that are not `candidate_only` and,
/// when any of them is not demoted, not demoted: the models that will head
/// the list. Meta models count.
fn best_other(scores: &[&ModelScore], rules: &Rules) -> f64 {
    let others: Vec<&&ModelScore> = scores
        .iter()
        .filter(|s| !rules.is_candidate_only(&s.model))
        .collect();
    let steady = others.iter().filter(|s| !demoted(s, rules));
    let best = steady.map(|s| s.quality).fold(f64::NEG_INFINITY, f64::max);
    if best.is_finite() {
        return best;
    }
    others
        .iter()
        .map(|s| s.quality)
        .fold(f64::NEG_INFINITY, f64::max)
}

/// `ranked` without the `candidate_only` models that did not lead
/// `best_other` by more than [`CANDIDATE_ONLY_LEAD`] points, each listed in
/// `held_back` with its lead.
fn proposable<'a>(
    ranked: Vec<&'a ModelScore>,
    rules: &Rules,
    best_other: f64,
    held_back: &mut Vec<String>,
) -> Vec<&'a ModelScore> {
    let mut kept = Vec::new();
    for s in ranked {
        if rules.is_candidate_only(&s.model) && s.quality <= best_other + CANDIDATE_ONLY_LEAD {
            held_back.push(format!(
                "{}: measured, not proposed (cost): candidate-only, lead {:.1} <= \
                 {CANDIDATE_ONLY_LEAD:.1}",
                bare(&s.model),
                s.quality - best_other,
            ));
        } else {
            kept.push(s);
        }
    }
    kept
}

/// Append `group` (best quality first) to `order`. The first of `order`
/// is the group's best after the swap rule, recorded in `choice.swaps`; the
/// rest go band by band, each band by [`pick`], recorded in
/// `choice.band_notes`. A group that follows another has no head of its own.
fn arrange<'a>(
    group: Vec<&'a ModelScore>,
    rules: &Rules,
    order: &mut Vec<&'a ModelScore>,
    choice: &mut Choice,
) {
    let mut rest = group;
    if order.is_empty() && !rest.is_empty() {
        let best = fixed_point_best(&rest, rest[0], &mut choice.swaps);
        rest.retain(|s| s.model != best.model);
        order.push(best);
    }
    while !rest.is_empty() {
        let anchor = rest[0];
        let size = rest
            .iter()
            .take_while(|s| anchor.quality - s.quality <= TIE_BAND + 1e-9)
            .count();
        let mut band: Vec<&ModelScore> = rest.drain(..size).collect();
        band.sort_by(|a, b| {
            match (unit_cost(a), unit_cost(b)) {
                (Some(x), Some(y)) => x.total_cmp(&y),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => std::cmp::Ordering::Equal,
            }
            .then_with(|| rules.place(&a.model).cmp(&rules.place(&b.model)))
            .then_with(|| b.quality.total_cmp(&a.quality))
            .then_with(|| a.model.cmp(&b.model))
        });
        if band.iter().any(|s| unit_cost(s).is_some()) {
            for s in band.iter().filter(|s| unit_cost(s).is_none()) {
                choice.notes.push(format!(
                    "{} reported no cost (unknown); it sorts after priced models in its band",
                    bare(&s.model)
                ));
            }
        }
        while !band.is_empty() {
            let previous = order.last().map(|s| family(&s.model));
            let (next, why) = pick(&band, previous.as_deref());
            if band.len() > 1 {
                choice.band_notes.push(format!(
                    "{}: within {TIE_BAND:.1} of {}; ordered by {why}",
                    bare(&next.model),
                    bare(&anchor.model)
                ));
            }
            band.retain(|s| s.model != next.model);
            order.push(next);
        }
    }
}

/// The next of a tie `band` (sorted by cost, then candidate order): the
/// swap rule's winner among the models of a family other than `previous`,
/// or of all when every one is of it; and what decided it.
fn pick<'a>(band: &[&'a ModelScore], previous: Option<&str>) -> (&'a ModelScore, String) {
    let other: Vec<&ModelScore> = band
        .iter()
        .copied()
        .filter(|s| Some(family(&s.model).as_str()) != previous)
        .collect();
    let pool: &[&ModelScore] = if other.is_empty() { band } else { &other };
    let next = fixed_point_best(pool, pool[0], &mut Vec::new());
    let mut why = if next.model != pool[0].model {
        format!("speed ({SPEED_FACTOR}x faster)")
    } else if pool.len() > 1 && unit_cost(pool[0]) != unit_cost(pool[1]) {
        "cost".to_owned()
    } else {
        "list order".to_owned()
    };
    if pool.len() < band.len() {
        why.push_str(" and family alternation");
    }
    (next, why)
}

/// `order` cut to `room` entries, keeping its first ones, then the models
/// that were cut, and whether the list had to grow past `room`. When the
/// kept ones hold fewer than [`MIN_OPENAI`] OpenAI ids, the best cut OpenAI
/// ids replace the last kept ones of other makers, but never the head and
/// never a model more than [`TIE_BAND`] points above the OpenAI id that
/// replaces it; when there is no such model to give way, the list grows
/// instead.
fn trim(order: Vec<&ModelScore>, room: usize) -> (Vec<&ModelScore>, Vec<&ModelScore>, bool) {
    if order.len() <= room {
        return (order, Vec::new(), false);
    }
    let openai = |at: usize| family(&order[at].model) == "openai";
    let mut kept: Vec<usize> = (0..room).collect();
    let mut cut = (room..order.len()).filter(|&at| openai(at));
    let mut grew = false;
    while kept.iter().filter(|&&at| openai(at)).count() < MIN_OPENAI {
        let Some(add) = cut.next() else { break };
        let out = kept.iter().rposition(|&at| {
            at > 0 && !openai(at) && order[at].quality <= order[add].quality + TIE_BAND + 1e-9
        });
        match out {
            Some(pos) => {
                kept.remove(pos);
            }
            None => grew = true,
        }
        kept.push(add);
    }
    kept.sort_unstable();
    let chosen: Vec<&ModelScore> = kept.iter().map(|&at| order[at]).collect();
    let dropped = (0..order.len())
        .filter(|at| !kept.contains(at))
        .map(|at| order[at])
        .collect();
    (chosen, dropped, grew)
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
        // Two head replacements; b (9s / 6s = 1.5x) over a is a band note.
        assert_eq!(choice.swaps.len(), 2);
        assert!(
            choice
                .band_notes
                .iter()
                .any(|n| n.starts_with("b: within 1.0 of a") && n.contains("speed")),
            "{:?}",
            choice.band_notes
        );
        assert_eq!(choice.bare_order(), ["c", "b", "a", "d"]);
    }

    #[test]
    fn the_rest_alternate_family_within_a_band_and_meta_is_last_once() {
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
        // a2/a3 are one point apart (a band, all one family), o1/g1 another.
        assert_eq!(choice.bare_order(), ["a1", "a2", "a3", "o1", "g1", "m2"]);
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

    fn full(model: &str, quality: f64, latency_s: f64, cost: f64, failures: u32) -> ModelScore {
        ModelScore {
            cost,
            failures,
            runs: 4,
            ..score(model, quality, latency_s)
        }
    }

    fn real_case() -> Vec<ModelScore> {
        vec![
            full("anthropic/claude-opus-5.5", 79.2, 20.0, 0.9, 0),
            full("anthropic/claude-fable-5.1", 79.2, 20.0, 1.5, 0),
            full("anthropic/claude-sonnet-5.5", 78.3, 20.0, 0.4, 0),
            full("openai/gpt-6.1-terra", 73.3, 20.0, 0.2, 0),
            full("x-ai/grok-4.7", 73.3, 20.0, 0.3, 0),
            full("meta/muse-spark-1.3", 72.5, 20.0, 0.1, 0),
            full("openai/gpt-6.1-sol", 71.7, 20.0, 0.5, 0),
        ]
    }

    #[test]
    fn alternation_never_lifts_a_model_over_one_that_scored_more_than_a_point_higher() {
        let rules = Rules {
            candidate_only: vec!["anthropic/claude-fable-5.1".into()],
            ..Rules::default()
        };
        let choice = choose_with(&real_case(), &rules);
        assert_eq!(
            choice.bare_order(),
            [
                "claude-opus-5.5",
                "claude-sonnet-5.5",
                "gpt-6.1-terra",
                "grok-4.7",
                "gpt-6.1-sol",
                "muse-spark-1.3"
            ]
        );
        assert_eq!(choice.held_back.len(), 1);
        assert!(
            choice.held_back[0].contains(
                "claude-fable-5.1: measured, not proposed (cost): candidate-only, lead 0.0 <= 3.0"
            ),
            "{:?}",
            choice.held_back
        );
        // Without the candidate-only rule, fable sits in the top band; terra
        // is still never second or third.
        let all = choose_with(&real_case(), &Rules::default());
        let order = all.bare_order();
        let terra = order.iter().position(|m| m == "gpt-6.1-terra").unwrap();
        assert!(terra >= 3, "{order:?}");
        assert!(all.held_back.is_empty());
    }

    #[test]
    fn a_tie_band_goes_by_cost_then_candidate_order() {
        let scores = vec![
            full("anthropic/lead", 90.0, 10.0, 1.0, 0),
            full("openai/dear", 80.0, 10.0, 0.9, 0),
            full("google/cheap", 79.6, 10.0, 0.1, 0),
            full("openai/same-a", 79.5, 10.0, 0.5, 0),
            full("openai/same-b", 79.4, 10.0, 0.5, 0),
        ];
        let rules = Rules {
            order: vec!["openai/same-b".into(), "openai/same-a".into()],
            ..Rules::default()
        };
        let choice = choose_with(&scores, &rules);
        // Alternation: after lead (anthropic) the cheapest is google, then
        // the other makers by cost, then candidate order for the equal pair.
        assert_eq!(
            choice.bare_order(),
            ["lead", "cheap", "same-b", "same-a", "dear"]
        );
    }

    #[test]
    fn a_faster_model_leads_its_band_before_cost_does() {
        let scores = vec![
            full("anthropic/lead", 90.0, 10.0, 1.0, 0),
            full("openai/slow-cheap", 80.0, 30.0, 0.1, 0),
            full("google/fast-dear", 79.5, 10.0, 0.9, 0),
        ];
        let choice = choose_with(&scores, &Rules::default());
        assert_eq!(
            choice.bare_order()[..3],
            ["lead", "fast-dear", "slow-cheap"]
        );
        // Inside a band, never a head swap.
        assert!(choice.swaps.is_empty());
        assert!(
            choice
                .band_notes
                .iter()
                .any(|n| n.starts_with("fast-dear: within 1.0 of lead") || n.contains("speed")),
            "{:?}",
            choice.band_notes
        );
    }

    #[test]
    fn a_candidate_only_model_needs_a_clear_lead() {
        let rules = Rules {
            candidate_only: vec!["anthropic/dear".into()],
            ..Rules::default()
        };
        let mut scores = vec![
            full("anthropic/dear", 83.0, 10.0, 5.0, 0),
            full("openai/a", 80.0, 10.0, 0.1, 0),
            full("openai/b", 70.0, 10.0, 0.1, 0),
        ];
        assert_eq!(choose_with(&scores, &rules).bare_order(), ["a", "b"]);
        scores[0].quality = 83.5;
        let choice = choose_with(&scores, &rules);
        assert_eq!(choice.bare_order(), ["dear", "a", "b"]);
        assert!(choice.notes.is_empty());
        // Alone, it is proposed.
        let alone = choose_with(&scores[..1], &rules);
        assert_eq!(alone.bare_order(), ["dear"]);
    }

    #[test]
    fn failures_go_after_every_clean_model() {
        let scores = vec![
            full("anthropic/best-failed", 90.0, 10.0, 1.0, 1),
            full("openai/clean-a", 70.0, 10.0, 1.0, 0),
            full("google/clean-b", 60.0, 10.0, 1.0, 0),
            full("openai/failed", 85.0, 10.0, 1.0, 2),
        ];
        let choice = choose_with(&scores, &Rules::default());
        assert_eq!(
            choice.bare_order(),
            ["clean-a", "clean-b", "best-failed", "failed"]
        );
        // Every model failed: the best still leads.
        let all = [
            full("anthropic/x", 50.0, 1.0, 1.0, 1),
            full("openai/y", 60.0, 1.0, 1.0, 1),
        ];
        assert_eq!(
            choose_with(&all, &Rules::default()).bare_order(),
            ["y", "x"]
        );
    }

    #[test]
    fn keep_trims_but_holds_two_openai_ids_and_the_meta_id_last() {
        let scores = vec![
            full("anthropic/a1", 95.0, 10.0, 1.0, 0),
            full("google/g1", 90.0, 10.0, 1.0, 0),
            full("anthropic/a2", 85.0, 10.0, 1.0, 0),
            full("google/g2", 80.0, 10.0, 1.0, 0),
            full("openai/o1", 75.0, 10.0, 1.0, 0),
            full("openai/o2", 70.0, 10.0, 1.0, 0),
            full("meta/m", 60.0, 10.0, 1.0, 0),
        ];
        let rules = Rules {
            keep: 5,
            ..Rules::default()
        };
        // The head and every model well above an OpenAI id stay: it grows.
        let choice = choose_with(&scores, &rules);
        assert_eq!(
            choice.bare_order(),
            ["a1", "g1", "a2", "g2", "o1", "o2", "m"]
        );
        assert!(
            choice
                .warnings
                .iter()
                .any(|w| w.contains("longer than --keep 5")),
            "{:?}",
            choice.warnings
        );
        // --keep 3: the head and second stay, both OpenAI ids come in.
        let three = Rules {
            keep: 3,
            ..Rules::default()
        };
        let choice = choose_with(&scores, &three);
        assert_eq!(choice.bare_order(), ["a1", "g1", "o1", "o2", "m"]);
        assert!(
            choice
                .held_back
                .iter()
                .any(|h| h.contains("a2: trimmed (keep 3)"))
        );
        // A tied model does give way to the OpenAI id that replaces it.
        let tied = [
            full("anthropic/a1", 95.0, 10.0, 1.0, 0),
            full("google/g1", 80.5, 10.0, 1.0, 0),
            full("openai/o1", 80.0, 10.0, 1.0, 0),
            full("openai/o2", 70.0, 10.0, 1.0, 0),
        ];
        let two = Rules {
            keep: 2,
            ..Rules::default()
        };
        assert_eq!(choose_with(&tied, &two).bare_order()[0], "a1");
        assert_eq!(choose_with(&tied, &two).bare_order()[..2], ["a1", "o1"][..]);
        // Room enough: nothing is cut. Too few OpenAI ids to cut: kept as is.
        let wide = Rules {
            keep: 7,
            ..Rules::default()
        };
        assert_eq!(choose_with(&scores, &wide).order.len(), 7);
        let few = [
            full("anthropic/a1", 95.0, 10.0, 1.0, 0),
            full("google/g1", 90.0, 10.0, 1.0, 0),
            full("anthropic/a2", 85.0, 10.0, 1.0, 0),
        ];
        let narrow = Rules {
            keep: 2,
            ..Rules::default()
        };
        let choice = choose_with(&few, &narrow);
        assert_eq!(choice.bare_order(), ["a1", "g1"]);
        assert!(choice.warnings.iter().any(|w| w.contains("only 0 OpenAI")));
        // A single OpenAI id is added when only one is cut.
        let one = [
            full("anthropic/a1", 95.0, 10.0, 1.0, 0),
            full("google/g1", 90.0, 10.0, 1.0, 0),
            full("openai/o1", 80.0, 10.0, 1.0, 0),
        ];
        assert_eq!(choose_with(&one, &narrow).bare_order(), ["a1", "g1", "o1"]);
        let only_openai = [
            full("openai/o1", 95.0, 10.0, 1.0, 0),
            full("openai/o2", 90.0, 10.0, 1.0, 0),
            full("openai/o3", 80.0, 10.0, 1.0, 0),
        ];
        assert_eq!(
            choose_with(&only_openai, &narrow).bare_order(),
            ["o1", "o2"]
        );
    }

    fn runs_of(model: &str, quality: f64, runs: u32, failures: u32) -> ModelScore {
        ModelScore {
            runs,
            failures,
            cost: 1.0,
            ..score(model, quality, 10.0)
        }
    }

    #[test]
    fn a_lone_failure_does_not_demote_but_a_failure_rate_does() {
        let scores = vec![
            runs_of("anthropic/lone", 90.0, 8, 1),
            runs_of("openai/steady", 80.0, 8, 0),
            runs_of("google/flaky", 85.0, 3, 2),
        ];
        let choice = choose_with(&scores, &Rules::default());
        // 1/8 is under 25%: lone keeps its place; 2/3 goes last.
        assert_eq!(choice.bare_order(), ["lone", "steady", "flaky"]);
        assert!(
            choice
                .held_back
                .iter()
                .any(|h| h.contains("flaky: failure rate 2/3")),
            "{:?}",
            choice.held_back
        );
        assert!(!choice.held_back.iter().any(|h| h.contains("lone")));
        let strict = Rules {
            max_failure_rate: 0.1,
            ..Rules::default()
        };
        assert_eq!(choose_with(&scores, &strict).bare_order()[0], "steady");
    }

    fn only(model: &str, quality: f64, failures: u32) -> ModelScore {
        ModelScore {
            failures,
            runs: 4,
            cost: 1.0,
            ..score(model, quality, 10.0)
        }
    }

    #[test]
    fn candidate_only_leads_the_models_that_will_head_the_list() {
        let rules = Rules {
            candidate_only: vec!["anthropic/dear".into()],
            ..Rules::default()
        };
        // 85 clean vs an ordinary 83 that is demoted vs a clean 75: the
        // candidate leads the heading model by 10, so it is proposed.
        let scores = vec![
            only("anthropic/dear", 85.0, 0),
            only("openai/flaky", 83.0, 2),
            only("google/clean", 75.0, 0),
        ];
        let choice = choose_with(&scores, &rules);
        assert_eq!(choice.bare_order()[0], "dear");
        assert!(choice.held_back.iter().all(|h| !h.contains("dear")));
        // A Meta model counts among the rest: 84 vs 80 is no lead.
        let scores = vec![
            only("anthropic/dear", 80.0, 0),
            only("openai/ordinary", 70.0, 0),
            only("meta/muse-spark-1.3", 84.0, 0),
        ];
        let choice = choose_with(&scores, &rules);
        assert_eq!(choice.bare_order(), ["ordinary", "muse-spark-1.3"]);
        assert!(
            choice
                .held_back
                .iter()
                .any(|h| h.contains("dear: measured, not proposed (cost)")
                    && h.contains("lead -4.0 <= 3.0")),
            "{:?}",
            choice.held_back
        );
        // When every other model is demoted the best of them still counts.
        let scores = vec![
            only("anthropic/dear", 80.0, 0),
            only("openai/flaky", 79.0, 3),
        ];
        assert_eq!(choose_with(&scores, &rules).bare_order(), ["flaky"]);
    }

    #[test]
    fn a_band_orders_by_mean_cost_per_completed_run_and_unknown_cost_last() {
        let priced = |model: &str, cost: f64, failures: u32| ModelScore {
            cost,
            failures,
            runs: 8,
            ..score(model, 80.0, 10.0)
        };
        let scores = vec![
            full("anthropic/lead", 95.0, 10.0, 1.0, 0),
            // 0.9 over 8 runs is 0.1125 each; 0.8 over 7 completed is 0.1143,
            // though its sum is lower.
            priced("openai/many-runs", 0.9, 0),
            priced("google/few-done", 0.8, 1),
            priced("x-ai/free", 0.0, 0),
        ];
        let choice = choose_with(&scores, &Rules::default());
        assert_eq!(
            choice.bare_order(),
            ["lead", "many-runs", "few-done", "free"]
        );
        assert!(
            choice
                .notes
                .iter()
                .any(|n| n.contains("free reported no cost (unknown)")),
            "{:?}",
            choice.notes
        );
        assert!(choice.band_notes.iter().any(|n| n.contains("cost")));
        assert_eq!(unit_cost(&ModelScore::default()), None);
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
