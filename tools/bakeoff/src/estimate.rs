//! `--dry-run`: the task matrix and a cost estimate, with no network.
//!
//! Prompt tokens are the built prompt's characters ÷ 4 (plus a flat amount
//! per image); output tokens are each kind's typical answer. Both are priced
//! at `openrouter_ids.txt`'s rates. Reasoning tokens are not counted, so a
//! real run of thinking models can cost several times the estimate.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use crate::candidates::bare;
use crate::checks;
use crate::openrouter::ModelInfo;
use crate::runner::{JUDGE_MAX_TOKENS, Plan};
use crate::tasks::{Kind, Task};
use crate::{Options, judge, repo_root};

/// Tokens an attached image is assumed to cost.
pub const IMAGE_TOKENS: u64 = 1100;

/// Characters of failing test output assumed for a `cargo_fix` task.
pub const TEST_OUTPUT_CHARS: usize = 1200;

/// Tokens a judge's verdict is assumed to run to.
pub const JUDGE_OUTPUT_TOKENS: u64 = 400;

/// The extra material a task is given, as far as it can be known offline.
pub fn offline_extra(root: &Path, task: &Task) -> String {
    match task.kind {
        Kind::CargoFix => format!(
            "{}{}",
            checks::fixture_listing(&root.join(task.fixture.as_deref().unwrap_or_default())),
            "x".repeat(TEST_OUTPUT_CHARS)
        ),
        Kind::PanelDesign => format!(
            "{}\n\n{}",
            polywright_agents::guide::panel_guide(),
            checks::todo_web_listing()
        ),
        Kind::CodeReport => polywright_core::report::CodeReport::schema().to_string(),
        _ => String::new(),
    }
}

/// A task's estimated prompt and output tokens for one run (every turn of
/// a conversation), and the prompt text a judge would be shown.
pub fn task_tokens(root: &Path, task: &Task) -> (u64, u64, usize) {
    let extra = offline_extra(root, task);
    let messages = task.messages(root, &extra).unwrap_or_default();
    let chars: usize = messages
        .iter()
        .map(|m| match &m["content"] {
            serde_json::Value::String(s) => s.len(),
            other => other
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|p| p["text"].as_str())
                .map(str::len)
                .sum(),
        })
        .sum();
    let tools: usize = task
        .openai_tools()
        .iter()
        .map(|t| t.to_string().len())
        .sum();
    let base = ((chars + tools) / 4) as u64 + IMAGE_TOKENS * task.images.len() as u64;
    let output = u64::from(task.kind.expected_output_tokens());
    if task.kind != Kind::ToolChat {
        return (base, output, chars);
    }
    let turns = task.script.len() as u64 + 1;
    // Each turn resends the conversation so far, which grows by a call and
    // a tool result (about 150 tokens) per turn.
    let prompt = base * turns + 150 * turns * (turns - 1) / 2;
    (prompt, output * turns, chars)
}

/// USD for `prompt` and `output` tokens on `model`, or `None` when its
/// prices are unknown (absent, or a router's negative sentinel).
pub fn price(
    models: &BTreeMap<String, ModelInfo>,
    model: &str,
    prompt: u64,
    output: u64,
) -> Option<f64> {
    let info = models.get(model).filter(|info| info.priced())?;
    Some(prompt as f64 * info.prompt_price + output as f64 * info.completion_price)
}

/// The dry run's printout.
pub fn render(plan: &Plan, models: &BTreeMap<String, ModelInfo>, options: &Options) -> String {
    let root = repo_root();
    let mut text = format!(
        "Bake-off dry run: {} (role, model) pair(s), {} run(s) per task, cap ${:.2}\n",
        plan.units.len(),
        plan.runs,
        options.max_spend
    );
    for skipped in &plan.skipped {
        text.push_str(&format!("  skipped: {skipped}\n"));
    }
    let mut total = 0.0;
    let mut unknown = Vec::new();
    let mut role = String::new();
    let mut role_cost = 0.0;
    // Each task's tokens once: building a design prompt renders the whole
    // panel guide, and every candidate of a role shares the same tasks.
    let mut tokens: HashMap<String, (u64, u64, usize)> = HashMap::new();
    let mut tokens_of = |task: &Task| {
        *tokens
            .entry(task.id.clone())
            .or_insert_with(|| task_tokens(&root, task))
    };
    for unit in &plan.units {
        if unit.role != role {
            if !role.is_empty() {
                text.push_str(&format!("  role total: ${role_cost:.4}\n"));
            }
            role = unit.role.clone();
            role_cost = 0.0;
            text.push_str(&format!("\n[{role}] tasks:\n"));
            for task in &unit.tasks {
                let (p, o, _) = tokens_of(task);
                text.push_str(&format!(
                    "  {} ({:?}): ~{p} prompt + ~{o} output tokens per run\n",
                    task.id, task.kind
                ));
            }
        }
        let mut cost = 0.0;
        for task in &unit.tasks {
            let (p, o, chars) = tokens_of(task);
            match price(models, &unit.model, p, o) {
                Some(c) => cost += c,
                None => unknown.push(unit.model.clone()),
            }
            if let (true, Some(judge_id)) = (task.judged(), &unit.judge) {
                let shown = chars.min(judge::PROMPT_LIMIT) as u64 / 4 + o + 600;
                let out = JUDGE_OUTPUT_TOKENS.min(u64::from(JUDGE_MAX_TOKENS));
                match price(models, judge_id, shown, out) {
                    Some(c) => cost += c,
                    None => unknown.push(judge_id.clone()),
                }
            }
        }
        cost *= f64::from(plan.runs);
        role_cost += cost;
        total += cost;
        text.push_str(&format!(
            "  {:<24} judge {:<18} ~${cost:.4}\n",
            bare(&unit.model),
            unit.judge.as_deref().map_or("-", bare),
        ));
    }
    if !role.is_empty() {
        text.push_str(&format!("  role total: ${role_cost:.4}\n"));
    }
    unknown.sort();
    unknown.dedup();
    if !unknown.is_empty() {
        text.push_str(&format!(
            "\nNo prices for: {} (run --refresh-ids)\n",
            unknown.join(", ")
        ));
    }
    text.push_str(&format!(
        "\nEstimated total: ${total:.4} (reasoning tokens not counted; a real run can cost \
         2-4x this). Cap: ${:.2}.\n",
        options.max_spend
    ));
    if total > options.max_spend {
        text.push_str(
            "The estimate is over the cap: the run will stop early with a partial report.\n",
        );
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conversations_cost_more_per_turn() {
        let root = repo_root();
        let task = Task::parse(
            "kind = \"tool_chat\"\nprompt = \"hello\"\n\
             [[tools]]\nname = \"t\"\ndescription = \"d\"\nparameters = {type = \"object\"}\n\
             [[script]]\ntool = \"t\"\nresult = \"{}\"\n",
            "chat",
            "chat/t",
        )
        .unwrap();
        let (prompt, output, _) = task_tokens(&root, &task);
        assert_eq!(output, 600);
        assert!(prompt > 150, "{prompt}");
        let mut models = BTreeMap::new();
        models.insert(
            "a/b".to_owned(),
            ModelInfo {
                id: "a/b".into(),
                prompt_price: 1e-6,
                completion_price: 2e-6,
                context: 0,
                input_modalities: vec![],
            },
        );
        assert!((price(&models, "a/b", 1000, 1000).unwrap() - 0.003).abs() < 1e-12);
        assert_eq!(price(&models, "x/y", 1, 1), None);
        // A router's negative sentinel price is unknown, never negative.
        models.insert(
            "r/router".into(),
            ModelInfo {
                id: "r/router".into(),
                prompt_price: -1.0,
                completion_price: -1.0,
                context: 0,
                input_modalities: vec![],
            },
        );
        assert_eq!(price(&models, "r/router", 1000, 1000), None);
    }
}
