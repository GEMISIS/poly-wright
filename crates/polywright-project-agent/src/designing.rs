//! From the agent creator's answer to an agent PolyWright can run, and from
//! a saved agent to the graph a dispatch runs.
//!
//! **Design.** The creator's JSON is parsed, then PolyWright repairs graph
//! integration contracts such as region shapes, consumed media regions, and
//! input/output bindings. Model choices remain as declared in the
//! blueprint, in order; a media stage whose models all come from one
//! provider gets another provider's appended as fallbacks
//! ([`crate::fallbacks`]). PolyWright checks model capability and reports
//! gaps; it does not rewrite the graph to fix them.
//!
//! **Graph conventions** it repairs instead of refusing: the live setup run
//! of 2026-11-10 lost three of six agents (Composer, Sound Designer, Sprite
//! Artist) to a review stage with no `reviews` and a text stage that listed
//! models rather than a role, refused round after round although the
//! creator's prompt explains both. A creator's text stage on a list of its
//! own is given a role first ([`crate::roles_first`]); then one expansion
//! fills every role and has a review that names no stage review the one
//! the graph shows ([`roles::expand_noting`]). Both run on the graph the
//! other repairs leave, so every role and every sentence about one, said
//! in the agent's `model_reason`, names a stage as it finally stands.
//!
//! **Problems** the code can't fix go back to the agent creator with the
//! list, up to [`DESIGN_ROUNDS`] times. After that the user gets a notice
//! saying what failed, why and what to do; nothing fails silently.
//!
//! **Dispatch.** [`Service::ready`] checks each saved stage's declared models
//! against the capabilities currently available. The graph runs its ordered
//! model choices as authored.

use std::sync::Arc;

use polywright_backend::SpecialistDefinition;
use polywright_backend::tools::{CreateSpecialistArgs, DispatchArgs, SpecialistDraft};
use polywright_core::ConversationId;
use polywright_core::capability::resolve::{
    Catalog, Scope, StageNeed, StagePick, bare_id, resolve, stand_ins,
};
use polywright_core::capability::roles::{self, StageRole};
use polywright_core::capability::routing::{self, UnfitMarks};
use polywright_core::capability::{CapabilityStatus, Fitness, ModelInfo, ModelRoute, suits_all};
use polywright_core::clock::Timestamp;
use polywright_core::conversation::{MessageContent, NoticeTone, Role};
use polywright_core::specialist::{
    ProjectSpecialist, SPECIALIST_SCHEMA, StageModels, StageStatus, needs_a_model, stage_models,
};
use polywright_core::task::{MADE_REGION, TaskRecord, TaskResult, TaskStatus};
use serde_json::Value;

use crate::capabilities::Snapshot;
use crate::context;
use crate::fallbacks;
use crate::made;
use crate::regions;
use crate::repair;
use crate::service::Service;
use crate::specialists::{
    NOT_READ_ONLY, RETRY, as_definition, changes_things, creator_task, family_artifacts,
    keep_asking, kind_issues, merged, merged_kinds, open_ends,
};
use crate::tasks::{After, Caller};

/// How many times a design with problems goes back to the agent creator.
pub(crate) const DESIGN_ROUNDS: u32 = 2;

/// Who wrote a design.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum By<'a> {
    /// The agent creator, for a request whose user said these words, which
    /// alone count as asking for a model ([`crate::roles_first`]). Its design
    /// declares each stage.
    Creator(&'a str),
    /// The user, on an agent's page, editing an agent whose stages carry
    /// these roles. An agent saved before stages were declared keeps the
    /// purposes its saved needs give, as when it runs.
    User(&'a [StageRole]),
}

/// A design, repaired and checked.
pub(crate) struct Design {
    /// What accepting it saves.
    pub(crate) specialist: ProjectSpecialist,
    /// What is still wrong with it; empty when it can run.
    pub(crate) issues: Vec<String>,
    /// A short note that the blueprint's ordered model choices are authoritative.
    pub(crate) routing: String,
    /// The stages that wait for a provider, and where each stands.
    pub(crate) waiting: Vec<(StageNeed, CapabilityStatus)>,
    /// What was done to its text stages' models for the role lists
    /// ([`crate::roles_first`]).
    pub(crate) roles_first: crate::roles_first::Verdict,
}

impl Design {
    /// The design as the agent creator's is held: a model the user asked
    /// for, or a role a stage was given, said in its `model_reason`. A
    /// design the user edits on an agent's page isn't: a model the user
    /// picks is the user asking for it.
    pub(crate) fn by_creator(mut self) -> Self {
        let verdict = std::mem::take(&mut self.roles_first);
        for said in verdict.reasons {
            append_reason(&mut self.specialist.model_reason, &said);
        }
        self
    }
}

/// Add the sentence `said` to the agent's `reason` for its models.
pub(crate) fn append_reason(reason: &mut String, said: &str) {
    *reason = format!("{} {said}", reason.trim()).trim().to_string();
}

/// Why a design can't be used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Unusable {
    /// The answer itself is wrong: the agent creator can fix it.
    Design(String),
    /// Something else failed (the run, the kinds, the catalog, the check):
    /// sending the design back would not help.
    Elsewhere(String),
}

/// What a dispatch of a saved agent comes to.
#[derive(Debug)]
pub(crate) enum Ready {
    /// It runs on this graph.
    Run(Box<SpecialistDefinition>),
    /// A stage waits for a model: the stage, and where that stands.
    Hold(Box<(StageNeed, CapabilityStatus)>),
}

/// What ended an agent creator's run that did not succeed, in words: the
/// backend's error with its text, a stop PolyWright made (`stopped`: the
/// user's, or the Project Agent's; the refusal cap says its own problems
/// before this is asked), or a cancel from Leviath itself. In the live run
/// of 2026-11-10 the Sprite Artist heard only that "the agent creator
/// cancelled".
pub(crate) fn unfinished(status: &TaskStatus, stopped: bool) -> String {
    match (status, stopped) {
        (TaskStatus::Failed { message }, _) => format!(
            "The agent creator's run failed: {}",
            message.trim_end_matches('.')
        ),
        (TaskStatus::Cancelled, true) => "The agent creator's run was stopped before it gave a \
            design (you or the Project Agent stopped it)"
            .to_string(),
        (TaskStatus::Cancelled, false) => {
            "Leviath cancelled the agent creator's run before it gave a design".to_string()
        }
        (status, _) => format!("The agent creator {}", context::status_label(status)),
    }
}

/// `problem`, with what the run's latest refused design still had wrong
/// (`last`, [`Service::last_refusal`]) before the advice to the Project
/// Agent, which goes on a line of its own.
pub(crate) fn with_refusal(problem: String, last: Option<String>) -> String {
    let Some(last) = last else {
        return problem;
    };
    match problem.strip_suffix(RETRY) {
        Some(head) => format!("{} {last}\n{RETRY}", head.trim_end()),
        None => format!("{problem} {last}"),
    }
}

impl Service {
    /// The agent creator's task finished: repair and check its design, then
    /// save it or propose it, send it back with its problems, or say plainly
    /// that it failed. `stopped` says PolyWright stopped its run (the
    /// user's stop, the Project Agent's, or the refusal cap), so a run that
    /// ended cancelled says what cancelled it.
    pub(crate) fn designed(
        self: &Arc<Self>,
        caller: &Caller,
        (args, id): (&CreateSpecialistArgs, Option<&str>),
        (record, stopped): (&TaskRecord, bool),
        result: &TaskResult,
    ) {
        let key = crate::design_check::design_key(&caller.call, id);
        let last = self.last_refusal(&key);
        // A run stopped for its refusals is not sent back: its task fails
        // with what was still wrong, never with a design nothing checked.
        if let Some(why) = self.refused_design(&key) {
            self.state().design_rounds.remove(&key);
            return self.design_failed(caller, why);
        }
        let said = self.said_by_user(&caller.conversation);
        let problems = match self.design((args, id, &said), (record, stopped), result) {
            Ok(design) if design.issues.is_empty() => {
                self.state().design_rounds.remove(&key);
                self.offer_waiting(caller, &design);
                return self.propose(caller, design.specialist, design.routing);
            }
            Ok(design) => design.issues,
            Err(Unusable::Design(problem)) => vec![problem],
            Err(Unusable::Elsewhere(problem)) => {
                self.state().design_rounds.remove(&key);
                return self.answer_design(caller, with_refusal(problem, last), true);
            }
        };
        let round = {
            let mut state = self.state();
            let rounds = state.design_rounds.entry(key.clone()).or_insert(0);
            *rounds += 1;
            *rounds
        };
        if round <= DESIGN_ROUNDS
            && self.redesign(caller, (args, id), &result.summary, &problems, round)
        {
            return;
        }
        self.state().design_rounds.remove(&key);
        let why = format!(
            "its design still had problems after {round} tries ({}). Ask the Project Agent to \
             design it again, saying what it should do differently.",
            problems.join("; ")
        );
        self.design_failed(caller, why);
    }

    /// Say that the design `caller` asked for failed, for `why`: an agent
    /// the project starts with is named by its notice.
    pub(crate) fn design_failed(self: &Arc<Self>, caller: &Caller, why: String) {
        let text = match &caller.after {
            After::Starting(_) => why,
            _ => format!("The new agent couldn't be set up: {why}"),
        };
        self.answer_design(caller, text, true);
    }

    /// The user's own words in the conversation `id` since the last task
    /// was started: the request part of [`context::requests`], never the
    /// earlier context, so a model named only before then is not asked
    /// for. None when it is gone.
    pub(crate) fn said_by_user(&self, id: &ConversationId) -> String {
        let state = self.state();
        let records = state.conversations.get(id).map(|found| &found.records);
        records.map_or_else(String::new, |records| context::requests(records).latest)
    }

    /// Send the design back to the agent creator with `problems`, as a new
    /// task for the same call; whether it started. The user sees why.
    fn redesign(
        self: &Arc<Self>,
        caller: &Caller,
        (args, id): (&CreateSpecialistArgs, Option<&str>),
        answer: &str,
        problems: &[String],
        round: u32,
    ) -> bool {
        let brief = match &caller.after {
            After::Starting(agent) => self.starting_brief(agent),
            _ => creator_task(args),
        };
        let listed: Vec<String> = problems
            .iter()
            .map(|problem| format!("- {problem}"))
            .collect();
        let task = format!(
            "{brief}\n\nYour last design could not be used. Fix every one of these problems and \
             submit the whole corrected definition:\n{}\n\nYour last answer was:\n{}",
            listed.join("\n"),
            answer.trim()
        );
        let creator = self.catalog.agent_creator.clone();
        let dispatch = DispatchArgs {
            copy: Vec::new(),
            repairing: None,
            specialist: creator.id.clone(),
            title: format!("Fix the {} design", id.unwrap_or("agent")),
            task,
            constraints: Vec::new(),
            acceptance: Vec::new(),
            live_view: false,
            items: Vec::new(),
            target: None,
            new_panels: Vec::new(),
            focus: None,
            ambiguous: false,
            animation: None,
            slot: None,
            count: None,
            missing: false,
            file: None,
            inputs: Default::default(),
        };
        let started = match self.run_problem() {
            Some(_) => false,
            None => {
                let after = caller.after.clone();
                self.begin_call(&caller.conversation, &caller.call, dispatch, after, creator)
                    .is_ok()
            }
        };
        // Going back is the design working as it should: the user hears it
        // in plain words, and the creator gets what was wrong (its fix
        // task's instructions list it), never the user a checker's raw text.
        if started {
            let text = format!(
                "The agent creator is fixing a few things in its design (try {round} of \
                 {DESIGN_ROUNDS})."
            );
            self.design_notice(caller, text, NoticeTone::Warning);
        }
        started
    }

    /// Post `text` where the design's news goes; nowhere when no
    /// conversation is open yet, as for a proposal kept from before a
    /// close answered before one opens.
    pub(crate) fn design_notice(&self, caller: &Caller, text: String, tone: NoticeTone) {
        let mut state = self.state();
        let id = self.design_home(&state, caller);
        let notice = MessageContent::Notice { text, tone };
        let Some(conversation) = state.conversations.get_mut(&id) else {
            return;
        };
        self.post(&id, conversation, Role::System, notice);
    }

    /// Offer the user what each waiting stage needs: a provider to connect,
    /// or a search for one.
    fn offer_waiting(&self, caller: &Caller, design: &Design) {
        let id = self.design_home(&self.state(), caller);
        for (need, status) in &design.waiting {
            let for_what = format!("{} ({} stage)", design.specialist.name, need.stage);
            self.raise(&id, for_what, need.content(), status.clone(), None);
        }
    }

    /// The agent the creator designed, under the id `id` when one was asked
    /// for, repaired and checked. A run that did not succeed says what
    /// ended it ([`unfinished`]).
    pub(crate) fn design(
        &self,
        (args, id, said): (&CreateSpecialistArgs, Option<&str>, &str),
        (record, stopped): (&TaskRecord, bool),
        result: &TaskResult,
    ) -> Result<Design, Unusable> {
        if record.status != TaskStatus::Succeeded {
            let why = unfinished(&record.status, stopped);
            return Err(Unusable::Elsewhere(format!(
                "{why}, so there is no new specialist. {RETRY}"
            )));
        }
        self.drafted(args, id, &result.summary, By::Creator(said))
            .map(Design::by_creator)
    }

    /// The design the agent creator `answer`ed, under the id `id` when one
    /// was asked for, repaired and checked: the check a finished run's
    /// design gets, and the one each submission gets while the run goes
    /// on ([`crate::design_check`]). The words [`By::Creator`] carries are
    /// the user's own in the conversation that asked for it
    /// ([`Service::said_by_user`]):
    /// only they count as asking for a model, never the request's purpose,
    /// which the Project Agent or a proposal wrote (live run 10's Composer
    /// kept lyria-3-clip-preview "because you asked for it" when only the
    /// proposal's reason named it).
    pub(crate) fn drafted(
        &self,
        args: &CreateSpecialistArgs,
        id: Option<&str>,
        answer: &str,
        by: By<'_>,
    ) -> Result<Design, Unusable> {
        let mut draft: SpecialistDraft = serde_json::from_str(answer.trim()).map_err(|error| {
            Unusable::Design(format!(
                "The agent creator's answer was not a specialist definition ({error}). {RETRY}"
            ))
        })?;
        // The project's panels and workflow name it by the id it was
        // proposed under.
        if let Some(id) = id {
            draft.id = id.to_string();
        }
        if let Some(problem) = self.id_problem(&draft.id) {
            return Err(Unusable::Design(format!(
                "The agent creator's design cannot be used: {problem} {RETRY}"
            )));
        }
        let (kinds, registry) = self.kinds().map_err(Unusable::Elsewhere)?;
        let snapshot = self.snapshot().map_err(Unusable::Elsewhere)?;
        let consumes = merged_kinds(&args.consumes, &draft.consumes);
        let produces = merged_kinds(&args.produces, &draft.produces);
        let mut graph = draft.graph;
        let mut stages = draft.stages;
        repair::region_shapes(&mut graph);
        let bared = crate::bare_names::bare_models(&mut graph);
        let mut repairs = repair::kind_fields(&mut graph);
        let before = repair::stage_names(&graph);
        for note in repair::wiring(&mut graph) {
            tracing::info!(%note, "repaired the agent creator's graph");
        }
        repair::follow_wiring(&before, &graph, &mut stages);
        for note in repair::check_made(&mut graph, &stages) {
            tracing::info!(%note, "gave the agent creator's check stage its measure");
        }
        let data = repair::data_kinds(&produces, &kinds);
        for note in repair::check_part(&mut graph, &stages, &data) {
            tracing::info!(%note, "gave the agent creator's data stage its check");
        }
        keep_asking(&mut graph);
        open_ends(&mut graph);
        repairs.extend(repair::kind_regions(
            &mut graph, &consumes, &kinds, &registry,
        ));
        let wanted = made::wanted(&produces, &kinds, &registry);
        for stage in made::route(&mut graph, &snapshot.0, &wanted) {
            let why = format!(
                "PolyWright routed what the {stage} stage makes here, so the run hands it back."
            );
            repairs.push((MADE_REGION.to_string(), why));
        }
        family_artifacts(&mut graph);
        let facts = regions::Facts {
            read_only: !changes_things(&graph),
            drawing: regions::drawing(&produces, &kinds),
        };
        repairs.extend(regions::enforce(&mut graph, &facts));
        repair::media_stages(&mut graph, &registry);
        for note in repair::route_by_kind(&mut graph, &stages, (&produces, &kinds)) {
            tracing::info!(%note, "routed the agent creator's graph by the task");
        }
        crate::self_check::hold(&mut graph);
        let region_choices = regions::choices(&graph, &draft.regions, &repairs);
        let declared = merged(&args.needs, &draft.needs);
        let mut needs = repair::stage_needs_with(&graph, &registry, &declared);
        let declarations = match (by, stages.is_empty()) {
            (By::User(_), true) => {
                let mut known = declared.clone();
                known.extend(repair::slot_purposes(&produces, &kinds, &registry));
                repair::known_purposes(&mut needs, &known);
                Vec::new()
            }
            _ => {
                repair::declared_purposes(&mut needs, &stages);
                repair::stage_problems(&needs, &stages, &graph, &produces)
            }
        };
        // Roles are settled on the repaired graph, so every role and every
        // review names a stage as it finally stands. Only the creator's text
        // stages are held to the role lists, and given a role first: a model
        // the user picks on an agent's page is the user asking for it.
        let roles_first = match by {
            By::Creator(words) => crate::roles_first::check(&mut graph, &needs, words),
            By::User(_) => crate::roles_first::Verdict::default(),
        };
        let (stage_roles, inferred) = expanded(&mut graph, by)?;
        let unfit = self.unfit_marks();
        let catalog = Catalog {
            models: &snapshot.0,
            providers: &snapshot.1,
            order: &snapshot.2,
        };
        let added = fallbacks::media_fallbacks(&mut graph, &needs, &catalog, &unfit, &registry);
        let mut model_reason = draft.model_reason;
        for (review, reviewed) in inferred {
            append_reason(
                &mut model_reason,
                &format!(
                    "PolyWright set the {review} stage to review the {reviewed} stage: the \
                     design named none."
                ),
            );
        }
        if let Some(said) = crate::bare_names::said(&bared) {
            append_reason(&mut model_reason, &said);
        }
        for (stage, models) in added {
            append_reason(
                &mut model_reason,
                &format!(
                    "PolyWright added {} to the {stage} stage as fallbacks from another provider.",
                    models.join(", ")
                ),
            );
        }
        let routed = self.route_stages(&needs, Scope::Agent, &snapshot);
        let named = stage_models(&graph);
        let mut model_issues = Vec::new();
        for (need, routed) in needs.iter().zip(&routed) {
            if need.text_only() {
                continue;
            }
            let has_declared_models = named
                .iter()
                .find(|stage| stage.stage == need.stage)
                .is_some_and(|stage| !stage.models.is_empty());
            // A declared model that runs it, what it reads that the model
            // doesn't take standing in as text, is the author's choice.
            let runs = matches!(
                stage_status_declared(need, &named, &snapshot, &unfit).status,
                CapabilityStatus::Available { .. }
            );
            if has_declared_models
                && !runs
                && !declared_supports(need, &named, &snapshot, &unfit)
                && let Some(name) = routed.pick.name().as_deref().map(bare_id)
            {
                model_issues.push(format!(
                    "Blueprint stage '{}' declares models that are not configured or capable for its content. A compatible model is available as {name}; update the blueprint's ordered model list to use it.",
                    need.stage
                ));
            }
        }
        let waiting: Vec<(StageNeed, CapabilityStatus)> = needs
            .iter()
            .zip(&routed)
            .filter(|(need, _)| !need.text_only())
            .filter_map(|(need, routed)| waits(&routed.pick).map(|status| (need.clone(), status)))
            .collect();
        let mut issues = self
            .checked(&graph, &waiting)
            .map_err(Unusable::Elsewhere)?;
        issues.splice(0..0, repair::workflow_problems(&graph));
        issues.splice(0..0, repair::region_problems(&graph));
        issues.splice(0..0, model_issues);
        issues.splice(0..0, declarations);
        let read_only = !changes_things(&graph);
        let kinds_say: Vec<String> = consumes
            .iter()
            .flat_map(|kind| repair::media_types(kind, &kinds, &registry))
            .collect();
        if args.read_only && !read_only {
            issues.push(NOT_READ_ONLY.to_string());
        }
        let specialist = ProjectSpecialist {
            schema: SPECIALIST_SCHEMA,
            id: draft.id,
            name: draft.name,
            description: draft.description,
            read_only,
            focus: chosen_focus(draft.focus.as_deref(), args.focus.as_deref()),
            regions: region_choices,
            needs: repair::own_needs(&declared, &needs, &kinds_say)
                .into_iter()
                .filter(|need| needs_a_model(&need.mime, &registry))
                .collect(),
            route: None,
            model_reason,
            graph,
            stages,
            roles: stage_roles,
            created_at: Timestamp::now(),
            consumes,
            produces,
        };
        issues.extend(kind_issues(&specialist, &kinds));
        issues.extend(unfilled::unfilled(&specialist.graph, &kinds));
        issues.extend(self.segment_issues(&specialist, &kinds));
        Ok(Design {
            routing:
                "Stage model choices are declared in the blueprint and run in their listed order."
                    .to_string(),
            specialist,
            issues,
            waiting,
            roles_first,
        })
    }

    /// What Leviath finds wrong with `graph`, less what a waiting stage's
    /// model can't help. A bare model name routes only to a provider that
    /// lists the model, so a pick named bare is never sent elsewhere.
    fn checked(
        &self,
        graph: &Value,
        waiting: &[(StageNeed, CapabilityStatus)],
    ) -> Result<Vec<String>, String> {
        let issues = self.validated(graph)?;
        let waits = |issue: &String| {
            waiting.iter().any(|(need, _)| {
                let stage = &need.stage;
                issue.contains(&format!("stages.{stage}.model"))
                    || issue.contains(&format!("'{stage}'"))
            })
        };
        Ok(issues.into_iter().filter(|issue| !waits(issue)).collect())
    }

    /// What Leviath's dry run of the graph finds, exactly as declared by its author.
    fn validated(&self, graph: &Value) -> Result<Vec<String>, String> {
        self.runtime
            .block_on(self.backend.validate_graph(graph.clone()))
            .map_err(|error| {
                format!(
                    "Could not check the design with the task runner ({error}). Try \
                     create_specialist again once it is reachable."
                )
            })
    }

    /// The graph a dispatch of `specialist` runs as authored, or why a
    /// declared model choice cannot run with the current configuration.
    pub(crate) fn ready(&self, specialist: &ProjectSpecialist) -> Result<Ready, String> {
        let mut definition = as_definition(specialist);
        let (kinds, registry) = self.kinds()?;
        repair::region_shapes(&mut definition.graph);
        let facts = regions::Facts {
            read_only: specialist.read_only,
            drawing: regions::drawing(&specialist.produces, &kinds),
        };
        regions::declare_inputs(&mut definition.graph, &facts);
        repair::kind_regions(
            &mut definition.graph,
            &specialist.consumes,
            &kinds,
            &registry,
        );
        // A saved agent whose media stage routes nothing makes its files
        // where the run hands them back; the models it declares say which
        // stage that is.
        let wanted = made::wanted(&specialist.produces, &kinds, &registry);
        let snapshot = (!wanted.is_empty()).then(|| self.snapshot());
        if let Some(Ok((models, _, _))) = &snapshot
            && !made::route(&mut definition.graph, models, &wanted).is_empty()
        {
            regions::fit_budgets(&mut definition.graph);
        }
        repair::media_stages(&mut definition.graph, &registry);
        // A check stage measures what the run made, whenever the agent was
        // saved.
        repair::check_made(&mut definition.graph, &specialist.stages);
        // And a stage that writes or checks a data part holds the file to
        // its contract, as landing will.
        let data = repair::data_kinds(&specialist.produces, &kinds);
        repair::check_part(&mut definition.graph, &specialist.stages, &data);
        if crate::leviath_agents::save::expects_output(&definition.graph) {
            let problems = repair::workflow_problems(&definition.graph);
            if !problems.is_empty() {
                return Err(format!(
                    "This saved agent has an invalid output workflow: {}. Recreate the agent before running it.",
                    problems.join("; ")
                ));
            }
        }
        let needs = repair::stage_needs_for(specialist, &definition.graph, &kinds, &registry);
        let media: Vec<StageNeed> = needs.into_iter().filter(|need| !need.text_only()).collect();
        if media.is_empty() {
            return Ok(Ready::Run(Box::new(definition)));
        }
        let snapshot = match snapshot {
            Some(read) => read?,
            None => self.snapshot()?,
        };
        let unfit = self.dispatch_unfit(&media);
        // A saved agent whose media stage names one provider's models gets
        // another's as fallbacks, and runs without those a run showed
        // can't do its purpose; the saved agent is left as it is.
        let catalog = Catalog {
            models: &snapshot.0,
            providers: &snapshot.1,
            order: &snapshot.2,
        };
        let graph = &mut definition.graph;
        fallbacks::media_fallbacks(graph, &media, &catalog, &unfit, &registry);
        fallbacks::dropped_unfit(graph, &media, &unfit);
        let named = stage_models(&definition.graph);
        // A stage runs on a model it declares: one that handles its content,
        // or the best of them, what it reads that the model doesn't take
        // reaching it as text standing in.
        let uncovered: Vec<StageNeed> = media
            .into_iter()
            .filter(|need| {
                let declared = stage_status_declared(need, &named, &snapshot, &unfit);
                declared_names(need, &named).is_empty()
                    || !matches!(declared.status, CapabilityStatus::Available { .. })
            })
            .collect();
        let routed = self.route_stages(&uncovered, Scope::Agent, &snapshot);
        if let Some((need, routed)) = uncovered.iter().zip(routed).next() {
            if let Some(status) = waits(&routed.pick) {
                return Ok(Ready::Hold(Box::new((need.clone(), status))));
            }
            return Err(format!(
                "Saved agent stage '{}' declares models that cannot handle its media. Update its blueprint to declare a compatible model (suggested: {}).",
                need.stage, routed.reason
            ));
        }
        Ok(Ready::Run(Box::new(definition)))
    }
}

impl Service {
    /// Whether a run of the agent `id` spends money on what it makes: a
    /// project agent with a stage that makes media. The media editor always
    /// does, and its dispatch asks so itself ([`Service::dispatch_edit`]).
    /// A hooked-up agent does when its output lands on a file piece: a
    /// block makes that file with a model ([`crate::run`]).
    pub(crate) fn spends(&self, id: &str) -> bool {
        let Some(specialist) = self.project_specialist(id) else {
            return self
                .maker(id)
                .is_some_and(|hooked| !hooked.produces.is_empty());
        };
        let registry = leviath_core::mime::MimeRegistry::builtin();
        repair::stage_needs(&specialist.graph, &registry)
            .iter()
            .any(|need| !need.writes.is_empty())
    }
}

/// Where a stage on `pick` stands when it has no model to run on yet.
pub(crate) fn waits(pick: &StagePick) -> Option<CapabilityStatus> {
    match pick {
        StagePick::Model { .. } => None,
        StagePick::Connect { offer } => Some(CapabilityStatus::NeedsProvider {
            offer: offer.clone(),
        }),
        StagePick::Offload { .. } | StagePick::Unknown { .. } => Some(CapabilityStatus::Unknown),
    }
}

/// Where `need`'s stage stands on the models it declares in `named`, as
/// `snapshot` says, passing over what `unfit` marks:
///
/// - a declared model set up now that handles its content runs it;
/// - one that would, with its provider still to connect, waits ([`waits`]);
/// - otherwise the best of its declared models, what it reads that the
///   model doesn't take reaching it as text standing in, or what it takes
///   to get one.
///
/// Only a stage that declares no models is routed over the whole catalog.
pub(crate) fn stage_status_declared(
    need: &StageNeed,
    named: &[StageModels],
    snapshot: &Snapshot,
    unfit: &UnfitMarks,
) -> StageStatus {
    let (models, providers, order) = snapshot;
    let names = declared_names(need, named);
    let marked = |model: &ModelInfo| {
        need.purpose
            .as_deref()
            .is_some_and(|purpose| unfit.is_unfit(&model.model, purpose))
    };
    let declared: Vec<ModelInfo> = models
        .iter()
        .filter(|model| !marked(model) && names.iter().any(|name| is_named(model, name)))
        .cloned()
        .collect();
    let all = Catalog {
        models,
        providers,
        order,
    };
    let catalog = Catalog {
        models: &declared,
        ..all
    };
    let content = need.content();
    let status = |status: CapabilityStatus, stand_in_reads: Vec<String>| StageStatus {
        stage: need.stage.clone(),
        needs: content.clone(),
        status,
        stand_in_reads,
    };
    if names.is_empty() {
        let pick = routing::resolve_routed(need, &all, Scope::Agent, unfit).pick;
        let missed = stand_ins(need, &pick, &all);
        return status(as_status(&pick), missed);
    }
    if covered(need, named, snapshot, unfit) {
        let route = names.iter().find_map(|name| {
            declared.iter().find(|model| {
                model.configured && is_named(model, name) && need.runs_on(model, &content)
            })
        });
        let route = route.map(|model| ModelRoute {
            provider: model.provider.clone(),
            model: model.model.clone(),
        });
        return status(
            route.map_or(CapabilityStatus::Unknown, available),
            Vec::new(),
        );
    }
    let pick = resolve(need, &catalog, Scope::Agent);
    if declared_supports(need, named, snapshot, unfit)
        && let Some(waiting) = waits(&pick)
    {
        return status(waiting, Vec::new());
    }
    let missed = stand_ins(need, &pick, &catalog);
    status(as_status(&pick), missed)
}

/// `route` as a status: a model to run on now.
fn available(route: ModelRoute) -> CapabilityStatus {
    CapabilityStatus::Available { route }
}

/// Where a stage on `pick` stands: its model, or what it waits for.
fn as_status(pick: &StagePick) -> CapabilityStatus {
    match pick.route() {
        Some(route) => available(route.clone()),
        None => waits(pick).unwrap_or(CapabilityStatus::Unknown),
    }
}

/// The models `need`'s stage names in `named`, in order.
fn declared_names<'a>(need: &StageNeed, named: &'a [StageModels]) -> &'a [String] {
    named
        .iter()
        .find(|stage| stage.stage == need.stage)
        .map(|stage| stage.models.as_slice())
        .unwrap_or_default()
}

/// Whether a model `need`'s stage names, set up now, handles its content
/// and is still a choice: it is not marked unfit for the purpose, and
/// when it is not known to be made for it, no model that is is set up.
fn covered(
    need: &StageNeed,
    named: &[StageModels],
    (models, _, _): &Snapshot,
    unfit: &UnfitMarks,
) -> bool {
    let names = declared_names(need, named);
    let content = need.content();
    let usable: Vec<&ModelInfo> = models
        .iter()
        .filter(|model| model.configured && need.runs_on(model, &content))
        .filter(|model| {
            !need.purpose.as_deref().is_some_and(|purpose| {
                unfit.is_unfit(&model.model, purpose)
                    || suits_all(model, &content) == Fitness::Unfit
            })
        })
        .collect();
    let made_for_it = need.purpose.is_some()
        && usable
            .iter()
            .any(|model| suits_all(model, &content) == Fitness::Verified);
    usable
        .into_iter()
        .filter(|model| !made_for_it || suits_all(model, &content) == Fitness::Verified)
        .any(|model| names.iter().any(|name| is_named(model, name)))
}

/// Whether one of the blueprint's named models has the declared capability,
/// even when its provider still needs connecting. Configuration is handled
/// separately by `waits`, so a valid blueprint is not rewritten or returned
/// for redesign just because its chosen provider is not set up yet.
fn declared_supports(
    need: &StageNeed,
    named: &[StageModels],
    (models, _, _): &Snapshot,
    unfit: &UnfitMarks,
) -> bool {
    let names = declared_names(need, named);
    let content = need.content();
    models
        .iter()
        .filter(|model| need.runs_on(model, &content))
        .filter(|model| {
            !need.purpose.as_deref().is_some_and(|purpose| {
                unfit.is_unfit(&model.model, purpose)
                    || suits_all(model, &content) == Fitness::Unfit
            })
        })
        .any(|model| names.iter().any(|name| is_named(model, name)))
}

/// Whether `name`, as a stage's model list writes it, names `model`: a
/// model by any of its spellings ([`bare_id`]).
pub(crate) fn is_named(model: &ModelInfo, name: &str) -> bool {
    match name.split_once('/') {
        Some((provider, id)) if provider == model.provider => bare_id(&model.model) == bare_id(id),
        Some(_) => model.model == name,
        None => bare_id(&model.model) == bare_id(name),
    }
}

/// The focus a design keeps: the creator's words when it wrote any,
/// otherwise the ones it was asked with, on one line and capped
/// ([`crate::focus::one_line`]); `None` when neither says one.
pub(crate) fn chosen_focus(drafted: Option<&str>, asked: Option<&str>) -> Option<String> {
    [drafted, asked]
        .into_iter()
        .flatten()
        .find_map(crate::focus::one_line)
}

/// The roles of `graph`'s stages, which `by` wrote, once each stage that
/// names a `model_role` is filled with its models
/// ([`roles::expand_noting`]), and each review PolyWright gave a stage to
/// judge. A role the user's edit kept is kept while its stage, and any
/// stage it reviews, is still there.
fn expanded(
    graph: &mut Value,
    by: By<'_>,
) -> Result<(Vec<StageRole>, Vec<roles::Inferred>), Unusable> {
    let (expanded, inferred) = roles::expand_noting(graph).map_err(|error| {
        Unusable::Design(match by {
            By::Creator(_) => {
                format!("The agent creator's design cannot be used: {error}. {RETRY}")
            }
            By::User(_) => format!(
                "This agent's stage {} cannot be saved: {error}.",
                error.stage()
            ),
        })
    })?;
    let names = repair::stage_names(graph);
    let mut stage_roles = match by {
        By::User(kept) => kept.to_vec(),
        By::Creator(_) => Vec::new(),
    };
    stage_roles.retain(|role| {
        names.contains(&role.stage)
            && role
                .reviews
                .as_ref()
                .is_none_or(|reviewed| names.contains(reviewed))
    });
    for role in expanded {
        stage_roles.retain(|kept| kept.stage != role.stage);
        stage_roles.push(role);
    }
    Ok((stage_roles, inferred))
}

mod unfilled;

#[cfg(test)]
mod roles_tests;
#[cfg(test)]
mod tests;
