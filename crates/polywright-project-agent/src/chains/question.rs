//! The one question before a plan of steps starts ([`chain_question`]).

use polywright_backend::tools::DispatchArgs;
use polywright_core::conversation::Question;

use super::ChainPlan;
use crate::context::clipped;
use crate::tasks::dispatch_question;

/// The most of each step's task the question shows, in bytes.
pub(crate) const TASK_BYTES: usize = 240;

/// How the question says the steps depend on each other.
pub(crate) const IN_ORDER: &str = "Each step starts by itself when the one before it has \
    landed. If a step fails or you stop it, the steps after it don't start.";

/// One step of the question: its number, agent and title, the items it
/// fills when it starts a task for each of several, and what it is asked.
fn step_lines(n: usize, step: &[DispatchArgs]) -> String {
    let first = &step[0];
    let task = clipped(first.task.trim(), TASK_BYTES);
    if step.len() == 1 {
        return format!("{n}. {}: {}\n   {task}", first.specialist, first.title);
    }
    // Different tasks in one step (the makers of several pieces): each
    // by its agent and title.
    if step.iter().any(|one| one.task != first.task) {
        let each = step
            .iter()
            .map(|one| format!("{}: {}", one.specialist, one.title));
        return format!("{n}. {}", each.collect::<Vec<_>>().join("\n   "));
    }
    let title = first
        .title
        .rsplit_once(": ")
        .map_or(&*first.title, |cut| cut.0);
    let filled: Vec<&str> = step
        .iter()
        .filter_map(|one| one.target.as_deref())
        .collect();
    format!(
        "{n}. {}: {title}, one task for each of {} items ({})\n   {task}",
        first.specialist,
        step.len(),
        filled.join(", ")
    )
}

/// The question before `plan` starts: what a single dispatch asks, for
/// every step at once, in the order they run.
pub(crate) fn chain_question(plan: &ChainPlan) -> Question {
    let mut question = dispatch_question(&plan.steps[0][0]);
    let steps: Vec<String> = plan
        .steps
        .iter()
        .enumerate()
        .map(|(n, step)| step_lines(n + 1, step))
        .collect();
    question.prompt = format!(
        "Run these {} steps in order?\n\n{}\n\n{IN_ORDER}",
        plan.steps.len(),
        steps.join("\n")
    );
    question.options[0].label = "Run them".to_owned();
    question.options[0].description = "Start the first step now, and each later one when the \
        step before it has landed. Each task works in its own copy of the project, and you can \
        undo what lands in History."
        .to_owned();
    question.options[1].description =
        "Start none of them; tell the Project Agent what to do instead.".to_owned();
    question
}
