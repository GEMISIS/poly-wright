//! The judge: a model of another family that scores an answer against a
//! task's rubric (0-10 per criterion) and matches it to the answer key, and
//! answers in strict JSON.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

use crate::tasks::Task;

/// How many characters of the candidate's prompt the judge is shown.
pub const PROMPT_LIMIT: usize = 16_000;

/// The judge's verdict on one answer.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Verdict {
    /// Criterion → score, 0-10.
    pub criteria: BTreeMap<String, f64>,
    /// The key entries the answer found, 0-based.
    pub matched: BTreeSet<usize>,
    /// Issues the answer claimed that are neither in the key nor real.
    pub invented: u32,
    /// The judge's one-line reason.
    pub notes: String,
}

impl Verdict {
    /// The rubric's weighted mean, 0-10, or `None` with no rubric.
    pub fn rubric_mean(&self, task: &Task) -> Option<f64> {
        let total = task.rubric_weight();
        if task.rubric.is_empty() || total <= 0.0 {
            return None;
        }
        let sum: f64 = task
            .rubric
            .iter()
            .map(|c| c.weight * self.criteria.get(&c.name).copied().unwrap_or(0.0))
            .sum();
        Some(sum / total)
    }

    /// The key match as a 0..=1 score: 70% recall (found / key), 30%
    /// precision (found / everything claimed).
    pub fn key_score(&self, key_len: usize) -> f64 {
        if key_len == 0 {
            return 0.0;
        }
        let found = self.matched.len() as f64;
        let recall = found / key_len as f64;
        let claimed = found + f64::from(self.invented);
        let precision = if claimed > 0.0 { found / claimed } else { 0.0 };
        0.7 * recall + 0.3 * precision
    }
}

/// The judge's messages for `answer` to `task`, whose candidate was asked
/// `asked`, with the objective check's `detail`.
pub fn messages(task: &Task, asked: &str, answer: &str, detail: &str) -> Vec<Value> {
    let asked: String = asked.chars().take(PROMPT_LIMIT).collect();
    let mut text = format!(
        "You are grading one answer in a model bake-off. Be strict and consistent.\n\n\
         ## What the candidate was asked\n{asked}\n\n## The candidate's answer\n{answer}\n"
    );
    if !detail.is_empty() {
        text.push_str(&format!("\n## What the automatic check found\n{detail}\n"));
    }
    if let Some(notes) = &task.judge_notes {
        text.push_str(&format!("\n## Notes for the grader\n{}\n", notes.trim()));
    }
    if !task.key.is_empty() {
        text.push_str("\n## Answer key\n");
        for (i, entry) in task.key.iter().enumerate() {
            text.push_str(&format!("{}. {entry}\n", i + 1));
        }
        text.push_str(
            "\nList in `matched` the number of every key entry the answer clearly identifies \
             (the same problem or location, in any words). Count in `invented` the issues or \
             locations the answer asserts that match no key entry and are not real problems.\n",
        );
    }
    let mut criteria = String::new();
    if !task.rubric.is_empty() {
        text.push_str("\n## Rubric (score each 0-10; 10 is the guide met fully)\n");
        for c in &task.rubric {
            text.push_str(&format!("- {}: {}\n", c.name, c.guide.trim()));
            criteria.push_str(&format!("\"{}\": <0-10>, ", c.name));
        }
    }
    text.push_str(&format!(
        "\nAnswer with ONLY this JSON object, no prose and no code fence:\n\
         {{\"criteria\": {{{}}}, \"matched\": [<key numbers>], \"invented\": <count>, \"notes\": \"<one sentence>\"}}\n",
        criteria.trim_end_matches(", ")
    ));
    vec![
        json!({"role": "system", "content": "You grade answers and reply with strict JSON only."}),
        json!({"role": "user", "content": text}),
    ]
}

/// The verdict in the judge's reply `text` for `task`.
pub fn parse_verdict(text: &str, task: &Task) -> Result<Verdict> {
    let (Some(start), Some(end)) = (text.find('{'), text.rfind('}')) else {
        bail!("the judge's reply holds no JSON object");
    };
    let json = text.get(start..=end).unwrap_or_default();
    let value: Value = serde_json::from_str(json).context("the judge's JSON does not parse")?;
    let mut verdict = Verdict {
        notes: value["notes"].as_str().unwrap_or_default().to_owned(),
        invented: value["invented"].as_u64().unwrap_or(0) as u32,
        ..Verdict::default()
    };
    for c in &task.rubric {
        let Some(score) = value["criteria"][&c.name].as_f64() else {
            bail!("the judge gave no score for `{}`", c.name);
        };
        verdict
            .criteria
            .insert(c.name.clone(), score.clamp(0.0, 10.0));
    }
    for n in value["matched"].as_array().into_iter().flatten() {
        if let Some(n) = n
            .as_u64()
            .filter(|n| (1..=task.key.len() as u64).contains(n))
        {
            verdict.matched.insert(n as usize - 1);
        }
    }
    Ok(verdict)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task() -> Task {
        Task::parse(
            "kind = \"plan_review\"\nprompt = \"p\"\nkey = [\"one\", \"two\", \"three\"]\n\
             judge_notes = \"be fair\"\n\
             [[rubric]]\nname = \"clarity\"\nguide = \"clear\"\n\
             [[rubric]]\nname = \"depth\"\nguide = \"deep\"\nweight = 3.0\n",
            "review",
            "review/t",
        )
        .unwrap()
    }

    #[test]
    fn the_prompt_carries_key_rubric_and_format() {
        let m = messages(&task(), "asked", "answer", "detail");
        let text = m[1]["content"].as_str().unwrap();
        for said in [
            "asked",
            "answer",
            "detail",
            "be fair",
            "1. one",
            "3. three",
            "- depth: deep",
            "\"clarity\": <0-10>, \"depth\": <0-10>}",
        ] {
            assert!(text.contains(said), "{said}\n{text}");
        }
    }

    #[test]
    fn verdicts_parse_clamp_and_score() {
        let t = task();
        let v = parse_verdict(
            "Sure: {\"criteria\": {\"clarity\": 12, \"depth\": 6}, \"matched\": [1, 3, 3, 9], \"invented\": 1, \"notes\": \"ok\"}",
            &t,
        )
        .unwrap();
        assert_eq!(v.criteria["clarity"], 10.0);
        assert_eq!(v.matched, BTreeSet::from([0, 2]));
        assert_eq!(v.invented, 1);
        // (10*1 + 6*3) / 4
        assert!((v.rubric_mean(&t).unwrap() - 7.0).abs() < 1e-9);
        // recall 2/3, precision 2/3
        assert!((v.key_score(3) - 2.0 / 3.0).abs() < 1e-9);
        assert_eq!(v.key_score(0), 0.0);
        assert_eq!(Verdict::default().key_score(3), 0.0);
    }

    #[test]
    fn bad_verdicts_are_errors() {
        let t = task();
        assert!(parse_verdict("no json", &t).is_err());
        assert!(parse_verdict("{not json}", &t).is_err());
        assert!(parse_verdict("{\"criteria\": {\"clarity\": 5}}", &t).is_err());
        let mut no_rubric = t.clone();
        no_rubric.rubric.clear();
        let v = parse_verdict("{\"matched\": []}", &no_rubric).unwrap();
        assert_eq!(v.rubric_mean(&no_rubric), None);
    }
}
