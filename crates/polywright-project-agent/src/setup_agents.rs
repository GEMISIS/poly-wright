//! The project's agents as a step of setting it up
//! ([`CreationStep::Agents`]): which were made, which could not be and
//! why, and trying a failed one again.
//!
//! Once the model is approved, the agent creator designs each agent the
//! accepted proposal names, all at once, beside the scaffolder and the job
//! deriver ([`Service::start_agents`]). Each is kept in the creation record
//! ([`CreationRecord::agents`]) as it comes out, and the step says so: "2
//! of 6 made" with the names still being designed while they run, "6
//! agents" once every one is made, and when any could not be, the names
//! with a short why each, the whole why behind Details, and a Try again
//! for each ([`StepRetry`]). Try again is only ever the user's own gesture
//! ([`Command::RetrySetupAgent`](polywright_core::Command::RetrySetupAgent)):
//! it has the agent creator design that agent again from the proposal's
//! same brief. Made once the panels were planned, it brings the offer to
//! update the panels, which would otherwise never plan its button.
//!
//! The panels are planned only once every agent is made or could not be,
//! so each agent they start exists ([`crate::setup_flow::panels_wait`]): a
//! design waiting for the user's OK holds them too, and the last agent's
//! end, or the user's OK on the last design, starts the panel designer.
//! Setting up is over only once no agent is still being designed
//! ([`Service::finish_creation`] waits for them), and only then does the
//! Project Agent's conversation say the project is set up
//! ([`set_up_notice`]), naming each agent that could not be made. In the live setup run of 2026-11-10 (magic-demo) the
//! scaffolder's "magic-demo is set up" came while three of six agent
//! creators were still running, the card showed every step done, and the
//! three failures arrived afterwards as chat notices alone.

use std::sync::Arc;

use polywright_backend::tools::ProposedAgent;
use polywright_core::ConversationId;
use polywright_core::conversation::{CreatorMode, MessageContent, NoticeTone, Role};
use polywright_core::creation::{AgentOutcome, CreationRecord, SetupAgent, StepRetry};
use polywright_core::worker::{CreationProgress, CreationStep, NoticeLevel, StepState, Subject};

use crate::service::Service;
use crate::specialists::RETRY;

/// Why an agent the user declined was not made.
pub(crate) const DECLINED: &str = "you declined it";

/// Why an agent still being designed when PolyWright closed was not made:
/// its creator's end has nobody to take it.
pub(crate) const CLOSED: &str = "PolyWright closed while it was being designed";

/// What Try again is refused with when there is no such failed agent.
pub(crate) const NOT_FAILED: &str = "There is no agent from setting this project up that \
    failed by that name, so there is nothing to try again.";

/// What Try again is refused with when the conversation the agent's news
/// goes to is not open.
pub(crate) const NOT_OPEN: &str = "Open the project's conversation with the Project Agent \
    first, then try again.";

/// Why an agent whose design waited for the user's OK when PolyWright
/// closed was not made: its proposal was not kept, or could not be read
/// back ([`crate::waiting`]).
pub(crate) const UNANSWERED: &str = "PolyWright closed before you answered its proposal";

/// What the opening notice says while the agents and panels are still on
/// their way.
pub(crate) const STILL_SETTING_UP: &str = "Its agents and panels are still being set up: this \
    conversation says when it's all done.";

/// What the final notice asks of the user when an agent could not be made.
pub(crate) const TRY_AGAIN: &str = "Press Try again on the setup card, or ask the Project Agent.";

/// The longest short why, in characters.
const SHORT: usize = 140;

/// `n` agents, in words.
fn agents(n: usize) -> String {
    match n {
        1 => "1 agent".to_string(),
        n => format!("{n} agents"),
    }
}

/// A short why for the agent that could not be made for `why`: its first
/// sentence, with the first problem it lists after it, at most [`SHORT`]
/// characters, "The" at its start in lower case so it reads inside
/// brackets.
pub(crate) fn short_why(why: &str) -> String {
    let first = why.lines().next().unwrap_or_default().trim();
    let cut = [". ", ", so "]
        .iter()
        .filter_map(|cut| first.find(cut))
        .min();
    let head = cut.and_then(|at| first.get(..at)).unwrap_or(first);
    let head = head.trim().trim_end_matches(['.', ':']);
    let head = head
        .strip_prefix("The ")
        .map_or_else(|| head.to_string(), |rest| format!("the {rest}"));
    let problem = why
        .lines()
        .find_map(|line| line.trim().strip_prefix("- "))
        .map(|problem| problem.trim().trim_end_matches('.'));
    let short = match problem {
        Some(problem) => format!("{head}: {problem}"),
        None => head,
    };
    match short.chars().count() > SHORT {
        true => {
            let kept: String = short.chars().take(SHORT).collect();
            format!("{}…", kept.trim_end())
        }
        false => short,
    }
}

/// The agents of a record by how they came out, each read once.
struct Tally<'a> {
    /// How many are made.
    made: usize,
    /// How many there are.
    all: usize,
    /// The names of those still being designed.
    designing: Vec<&'a str>,
    /// Those whose design waits for the user's OK: id and name.
    awaiting: Vec<(&'a str, &'a str)>,
    /// Those that could not be made: id, name and whole why.
    failed: Vec<(&'a str, &'a str, &'a str)>,
}

/// `record`'s agents, by how they came out.
fn tally(record: &CreationRecord) -> Tally<'_> {
    let mut tally = Tally {
        made: 0,
        all: record.agents.len(),
        designing: Vec::new(),
        awaiting: Vec::new(),
        failed: Vec::new(),
    };
    for (id, agent) in &record.agents {
        let (id, name) = (id.as_str(), agent.name.as_str());
        match &agent.outcome {
            AgentOutcome::Made => tally.made += 1,
            AgentOutcome::Designing => tally.designing.push(name),
            AgentOutcome::AwaitingApproval => tally.awaiting.push((id, name)),
            AgentOutcome::Failed(why) => tally.failed.push((id, name, why.as_str())),
        }
    }
    tally
}

impl Tally<'_> {
    /// "3 of 6 agents could not be made: Sprite Artist (why), Composer
    /// (why)."; none when none failed.
    fn not_made(&self) -> Option<String> {
        if self.failed.is_empty() {
            return None;
        }
        let named: Vec<String> = self
            .failed
            .iter()
            .map(|(_, name, why)| format!("{name} ({})", short_why(why)))
            .collect();
        Some(format!(
            "{} of {} could not be made: {}.",
            self.failed.len(),
            agents(self.all),
            named.join(", ")
        ))
    }

    /// The agents whose design waits for the user's OK, then those that
    /// failed, each to act on by itself.
    fn retries(&self) -> Vec<StepRetry> {
        let awaiting = self.awaiting.iter().map(|(id, name)| (id, name, true));
        let failed = self.failed.iter().map(|(id, name, _)| (id, name, false));
        awaiting
            .chain(failed)
            .map(|(id, name, awaiting)| StepRetry {
                id: (*id).to_string(),
                name: (*name).to_string(),
                awaiting,
            })
            .collect()
    }

    /// "2 of 6 made; still designing A; waiting for your OK: B", with
    /// "could not make C" while any is still designed.
    fn standing(&self) -> String {
        let mut said = vec![format!("{} of {} made", self.made, self.all)];
        if !self.designing.is_empty() {
            said.push(format!("still designing {}", self.designing.join(", ")));
        }
        let awaiting: Vec<&str> = self.awaiting.iter().map(|(_, name)| *name).collect();
        if !awaiting.is_empty() {
            said.push(format!("waiting for your OK: {}", awaiting.join(", ")));
        }
        let failed: Vec<&str> = self.failed.iter().map(|(_, name, _)| *name).collect();
        if !self.designing.is_empty() && !failed.is_empty() {
            said.push(format!("could not make {}", failed.join(", ")));
        }
        said.join("; ")
    }
}

/// The Agents step as `record` says it stands: running while any agent is
/// still designed, failed once none is and any could not be made, and
/// otherwise done (with the designs waiting for the user's OK to review,
/// which nothing runs for). None when the proposal named no agents.
pub(crate) fn agents_progress(record: &CreationRecord) -> Option<CreationProgress> {
    if record.agents.is_empty() {
        return None;
    }
    let tally = tally(record);
    let (state, detail) = match tally.not_made() {
        _ if !tally.designing.is_empty() => (StepState::Running, tally.standing()),
        Some(said) => {
            let whys: Vec<String> = tally
                .failed
                .iter()
                .map(|(_, name, why)| format!("{name}: {why}"))
                .collect();
            (StepState::Failed(said), whys.join("\n\n"))
        }
        None if !tally.awaiting.is_empty() => (StepState::Done, tally.standing()),
        None => (StepState::Done, agents(tally.all)),
    };
    Some(CreationProgress {
        retries: tally.retries(),
        ..CreationProgress::new(CreationStep::Agents, state, Some(detail))
    })
}

/// What the Project Agent's conversation says once setting up is over:
/// that `record`'s project is set up, how its starting setup went, and
/// each agent that could not be made, with what to do.
pub(crate) fn set_up_notice(record: &CreationRecord) -> (String, NoticeTone) {
    let name = &record.name;
    let scaffold = record.step(CreationStep::Scaffold);
    let (mut text, mut tone) = match scaffold.map(|known| (&known.state, &known.detail)) {
        Some((StepState::Done, None)) => (
            format!("{name} is set up. Its starting setup is in your project."),
            NoticeTone::Success,
        ),
        Some((StepState::Done, Some(_))) => (
            format!(
                "{name} is set up, but its starting setup hasn't fully landed yet. Its card \
                 shows what is left."
            ),
            NoticeTone::Warning,
        ),
        Some((StepState::Failed(_), _)) => (
            format!(
                "{name} is set up, but its starting setup wasn't all created. Ask the Project \
                 Agent what happened."
            ),
            NoticeTone::Warning,
        ),
        // A new project's invitation follows, in the Project Agent's own
        // voice ([`crate::first_step`]): this one doesn't say it too.
        _ if record.mode == CreatorMode::NewProject => {
            (format!("{name} is set up."), NoticeTone::Success)
        }
        _ => (
            format!("{name} is set up. Tell the Project Agent what to work on next."),
            NoticeTone::Success,
        ),
    };
    let tally = tally(record);
    if let Some(said) = tally.not_made() {
        text = format!("{text} {said} {TRY_AGAIN}");
        tone = NoticeTone::Warning;
    }
    let awaiting: Vec<&str> = tally.awaiting.iter().map(|(_, name)| *name).collect();
    match awaiting.as_slice() {
        [] => {}
        [one] => text = format!("{text} {one}'s design waits for your OK in this conversation."),
        many => {
            let names = many.join(", ");
            text = format!("{text} The designs of {names} wait for your OK in this conversation.");
        }
    }
    (text, tone)
}

/// What the interview's last notice says once the project's configuration
/// is saved and its agents and panels are still on their way.
pub(crate) fn saved_notice(name: &str) -> String {
    format!("{name}'s configuration is saved. {STILL_SETTING_UP}")
}

/// `brief` (an agent's, or a workflow step) as the record keeps it; one
/// that can't be written down is kept as nothing, and logged, so Try again
/// and the panel designer's `workflow` input say it can't be read back.
pub(crate) fn kept_brief<T: serde::Serialize>(brief: &T) -> serde_json::Value {
    serde_json::to_value(brief).unwrap_or_else(|error| {
        tracing::warn!(%error, "part of the accepted proposal could not be kept");
        serde_json::Value::Null
    })
}

impl Service {
    /// Setting up has `starting` to design: keep each in the record as
    /// being designed, from its brief, and report the step.
    pub(crate) fn agents_starting(&self, starting: &[ProposedAgent]) {
        self.change_record(&mut |record| {
            for agent in starting {
                let proposal = kept_brief(agent);
                let kept = SetupAgent {
                    name: agent.name.clone(),
                    proposal,
                    outcome: AgentOutcome::Designing,
                };
                record.agents.insert(agent.id.clone(), kept);
            }
        });
        self.report_agents();
    }

    /// Report the Agents step as the record has it, when it has agents.
    fn report_agents(&self) {
        let progress = self.creation_record().as_ref().and_then(agents_progress);
        if let Some(progress) = progress {
            self.report_step(progress);
        }
    }

    /// The agent `id` setting up designs came out as `outcome`: keep it,
    /// report the step, and once every agent is over, carry setting up on.
    /// An agent setting up does not know of is left alone.
    pub(crate) fn agent_came_out(self: &Arc<Self>, id: &str, outcome: AgentOutcome) {
        let mut known = false;
        self.change_record(&mut |record| {
            if let Some(agent) = record.agents.get_mut(id) {
                agent.outcome = outcome.clone();
                known = true;
            }
        });
        if !known {
            return;
        }
        self.report_agents();
        let over = self
            .creation_record()
            .is_some_and(|record| record.agents_over() && !record.finished);
        if over {
            self.spawn(Box::new(|service| service.agents_over()));
        }
    }

    /// Every agent setting up designs is over (made, could not be, or its
    /// design waits for the user's OK): set up through its jobs, carry on,
    /// which starts the panel designer once every agent is made or could
    /// not be ([`crate::setup_flow::panels_wait`]); otherwise start the
    /// panel designer the same way, or finish setting up once the panels
    /// are over.
    fn agents_over(self: &Arc<Self>) {
        let Some(record) = self.creation_record() else {
            return;
        };
        if record.jobs_first {
            return self.advance_setup();
        }
        let Some(home) = record.agent.clone() else {
            return;
        };
        match record.settled(CreationStep::Panels) {
            true => self.finish_creation(home),
            false => self.start_designer(&home),
        }
    }

    /// The agent `caller`'s design was for, one the project starts with,
    /// came to `output`: an error, or saved unless the user declined it.
    pub(crate) fn starting_agent_ended(
        self: &Arc<Self>,
        agent: &ProposedAgent,
        output: &str,
        is_error: bool,
    ) {
        let saved = || {
            self.project_specialists()
                .iter()
                .any(|known| known.id == agent.id)
        };
        let outcome = match is_error {
            true => AgentOutcome::Failed(without_retry(output)),
            false if saved() => AgentOutcome::Made,
            false => AgentOutcome::Failed(DECLINED.to_string()),
        };
        self.agent_came_out(&agent.id, outcome);
    }

    /// Try again (the user's own gesture): have the agent creator design
    /// the agent `id`, which setting up could not make, again from the
    /// proposal's same brief. Refused, saying why, when there is no such
    /// failed agent, its brief can't be read back, or its conversation is
    /// not open.
    pub(crate) fn retry_setup_agent(self: &Arc<Self>, id: &str) {
        match self.retry_of(id) {
            Ok((agent, home, call)) => {
                self.state().failed_agents.remove(id);
                self.unseen_by_panels(id);
                self.start_agents(&home, &call, &[agent]);
            }
            Err(message) => {
                let subject = Subject::SetupAgent(id.to_string());
                self.refuse_with(NoticeLevel::Warning, subject, message);
            }
        }
    }

    /// The agent `id`, tried again, is not in the panels' plan when they
    /// were planned while it was failed: take it out of what the jobs were
    /// worked out with, so once it is made the user is offered to update
    /// the panels for it ([`Service::offer_panel_update`]). Nothing else
    /// sends the panel designer back, and the gap review is over by then,
    /// so a made agent would have no button. Panels not begun yet wait for
    /// it instead ([`crate::setup_flow::panels_wait`]).
    fn unseen_by_panels(&self, id: &str) {
        let begun = self
            .creation_record()
            .is_some_and(|record| crate::setup_flow::panels_begun(&record));
        let jobs = self.store.load_jobs().ok().flatten().filter(|_| begun);
        let Some(mut jobs) = jobs else {
            return;
        };
        jobs.offered.agents.retain(|seen| seen != id);
        if let Err(error) = self.store.save_jobs(&jobs) {
            self.store_failed(&error);
        }
    }

    /// What trying the agent `id` again starts from: its brief, the
    /// conversation its news goes to, and the proposal's call; or why it
    /// can't be tried again.
    fn retry_of(&self, id: &str) -> Result<(ProposedAgent, ConversationId, String), String> {
        let record = self.creation_record().unwrap_or_default();
        let agent = record
            .agents
            .get(id)
            .filter(|agent| matches!(agent.outcome, AgentOutcome::Failed(_)))
            .ok_or_else(|| NOT_FAILED.to_string())?;
        let brief = serde_json::from_value::<ProposedAgent>(agent.proposal.clone());
        let brief = brief.map_err(|error| {
            format!(
                "The {} agent's brief couldn't be read back ({error}), so it can't be tried \
                 again from here. Ask the Project Agent to design it.",
                agent.name
            )
        })?;
        let home = record.agent.clone().unwrap_or(record.interview.clone());
        if !self.state().conversations.contains_key(&home) {
            return Err(NOT_OPEN.to_string());
        }
        Ok((brief, home, record.call))
    }

    /// After a restart: the agents still being designed when PolyWright
    /// closed have nobody to take their creator's end, so each is kept as
    /// not made ([`CLOSED`]), to be tried again. One whose design waited
    /// for the user's OK is made when the project has it (accepted and
    /// saved before the close was recorded: designing it again would pay
    /// twice), keeps waiting when its proposal was kept and taken back
    /// ([`crate::waiting`]), and otherwise is not made either
    /// ([`UNANSWERED`]): closed before proposals were kept, or their file
    /// unreadable.
    pub(crate) fn agents_left_designing(&self) {
        let waiting = self.kept_setup_agents();
        let saved: Vec<String> = self
            .project_specialists()
            .into_iter()
            .map(|specialist| specialist.id)
            .collect();
        self.change_record(&mut |record| {
            for (id, agent) in &mut record.agents {
                let why = match agent.outcome {
                    AgentOutcome::Designing => CLOSED,
                    AgentOutcome::AwaitingApproval if saved.contains(id) => {
                        agent.outcome = AgentOutcome::Made;
                        continue;
                    }
                    AgentOutcome::AwaitingApproval if waiting.contains(id) => continue,
                    AgentOutcome::AwaitingApproval => UNANSWERED,
                    _ => continue,
                };
                agent.outcome = AgentOutcome::Failed(why.to_string());
            }
        });
        let progress = self.creation_record().as_ref().and_then(agents_progress);
        if let Some(progress) = progress {
            self.change_record(&mut |record| record.progressed(progress.clone()));
        }
    }

    /// The agents setting up could not make, by id: no gap is said for
    /// them, the Agents step carries them. One still being designed has
    /// its gap: the gap review waits for the agents ([`crate::setup_flow`]).
    pub(crate) fn failed_setup_agents(&self) -> Vec<String> {
        let failed = self.with_record(|record| {
            let ids = record.failed_agents().into_iter();
            ids.map(str::to_string).collect()
        });
        failed.unwrap_or_default()
    }

    /// Say in `home` that setting up is over, as [`set_up_notice`] words it.
    pub(crate) fn say_set_up(&self, home: &ConversationId, record: &CreationRecord) {
        let (text, tone) = set_up_notice(record);
        let mut state = self.state();
        let conversation = crate::turn::conversation(&mut state, home);
        let notice = MessageContent::Notice { text, tone };
        self.post(home, conversation, Role::System, notice);
    }
}

/// `output` without the advice meant for the Project Agent ([`RETRY`]):
/// what the user is told.
pub(crate) fn without_retry(output: &str) -> String {
    output.replace(RETRY, "").trim().to_string()
}

#[cfg(test)]
mod tests;
