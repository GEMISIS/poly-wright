//! The agents step of setting a project up: what it says, what the final
//! notice says, and Try again.

use polywright_core::conversation::CreatorMode;
use polywright_core::store::StateStore;
use polywright_core::task::TaskStatus;
use polywright_core::worker::Event;
use serde_json::json;

use super::*;
use crate::design_check::GAVE_UP;
use crate::designing::unfinished;
use crate::tests::support::*;

/// A proposed agent, by id and name.
fn proposed(id: &str, name: &str) -> ProposedAgent {
    serde_json::from_value(json!({"id": id, "name": name, "purpose": "p", "why": "w"})).unwrap()
}

/// An agent kept by setting up, by name and outcome.
fn kept(name: &str, outcome: AgentOutcome) -> SetupAgent {
    SetupAgent {
        name: name.to_string(),
        proposal: serde_json::to_value(proposed(&name.to_lowercase(), name)).unwrap(),
        outcome,
    }
}

/// A record of setting up "magic-demo" with `agents`.
fn record_with(agents: &[(&str, SetupAgent)]) -> CreationRecord {
    let interview = ConversationId("conv_i".to_string());
    let mut record =
        CreationRecord::started(CreatorMode::NewProject, "magic-demo", &interview, "call_p");
    for (id, agent) in agents {
        record.agents.insert((*id).to_string(), agent.clone());
    }
    record
}

/// The refusal cap's why, as [`Service::refused_design`] words it.
fn refused() -> String {
    format!(
        "{GAVE_UP} 3 times, so PolyWright stopped it. What was still wrong:\n- its \
         design listed models instead of roles.\n- another"
    )
}

#[test]
fn a_short_why_is_the_first_sentence_and_the_first_problem() {
    assert_eq!(
        short_why(&refused()),
        "its design was refused 3 times: its design listed models instead of roles"
    );
    let failed = format!(
        "{}, so there is no new specialist.",
        unfinished(
            &TaskStatus::Failed {
                message: "the provider timed out.".to_string()
            },
            false
        )
    );
    assert_eq!(
        short_why(&failed),
        "the agent creator's run failed: the provider timed out"
    );
    assert_eq!(
        short_why("its design had problems. Ask again."),
        "its design had problems"
    );
    assert_eq!(short_why(DECLINED), DECLINED);
    let long = "x".repeat(200);
    let short = short_why(&long);
    assert_eq!(short.chars().count(), SHORT + 1);
    assert!(short.ends_with('…'));
    assert_eq!(short_why(""), "");
}

#[test]
fn a_run_that_ends_without_a_design_says_what_its_last_refused_design_had_wrong() {
    use crate::designing::with_refusal;
    let last = Some(format!(
        "{}\n- a stage names models",
        crate::design_check::LAST_REFUSED
    ));
    assert_eq!(with_refusal("It broke.".to_string(), None), "It broke.");
    let cancelled = format!("The run was cancelled, so there is no new specialist. {RETRY}");
    let said = with_refusal(cancelled, last.clone());
    assert_eq!(
        said,
        format!(
            "The run was cancelled, so there is no new specialist. Its last design was refused \
             for:\n- a stage names models\n{RETRY}"
        )
    );
    assert_eq!(
        short_why(&without_retry(&said)),
        "the run was cancelled: a stage names models"
    );
    assert_eq!(
        with_refusal("Kinds unreadable.".to_string(), last),
        "Kinds unreadable. Its last design was refused for:\n- a stage names models"
    );
}

#[test]
fn a_cancelled_or_failed_creator_says_what_ended_it() {
    assert_eq!(
        unfinished(&TaskStatus::Cancelled, true),
        "The agent creator's run was stopped before it gave a design (you or the Project Agent \
         stopped it)"
    );
    assert_eq!(
        unfinished(&TaskStatus::Cancelled, false),
        "Leviath cancelled the agent creator's run before it gave a design"
    );
    let failed = TaskStatus::Failed {
        message: "boom.".to_string(),
    };
    assert_eq!(
        unfinished(&failed, true),
        "The agent creator's run failed: boom"
    );
    assert_eq!(
        unfinished(&TaskStatus::Queued, false),
        "The agent creator queued"
    );
}

#[test]
fn the_step_counts_the_agents_names_those_still_designed_and_those_not_made() {
    assert_eq!(agents_progress(&record_with(&[])), None);
    let running = record_with(&[
        ("composer", kept("Composer", AgentOutcome::Designing)),
        ("game-coder", kept("Game Coder", AgentOutcome::Made)),
        (
            "sprite-artist",
            kept("Sprite Artist", AgentOutcome::Designing),
        ),
    ]);
    let progress = agents_progress(&running).unwrap();
    assert_eq!(progress.step, CreationStep::Agents);
    assert_eq!(progress.state, StepState::Running);
    assert_eq!(
        progress.detail.as_deref(),
        Some("1 of 3 made; still designing Composer, Sprite Artist")
    );
    assert!(progress.retries.is_empty());
    let with_failed = record_with(&[
        (
            "composer",
            kept("Composer", AgentOutcome::Failed(refused())),
        ),
        (
            "sprite-artist",
            kept("Sprite Artist", AgentOutcome::Designing),
        ),
    ]);
    assert_eq!(
        agents_progress(&with_failed).unwrap().detail.as_deref(),
        Some("0 of 2 made; still designing Sprite Artist; could not make Composer")
    );
    let one = record_with(&[("game-coder", kept("Game Coder", AgentOutcome::Made))]);
    let done = agents_progress(&one).unwrap();
    assert_eq!(
        (done.state, done.detail.as_deref()),
        (StepState::Done, Some("1 agent"))
    );
    let all = record_with(&[
        ("game-coder", kept("Game Coder", AgentOutcome::Made)),
        ("tile-artist", kept("Tile Artist", AgentOutcome::Made)),
    ]);
    assert_eq!(
        agents_progress(&all).unwrap().detail.as_deref(),
        Some("2 agents")
    );
}

#[test]
fn agents_not_made_fail_the_step_with_a_short_why_each_and_a_try_again_each() {
    let record = record_with(&[
        (
            "composer",
            kept("Composer", AgentOutcome::Failed(refused())),
        ),
        ("game-coder", kept("Game Coder", AgentOutcome::Made)),
        (
            "sprite-artist",
            kept("Sprite Artist", AgentOutcome::Failed(CLOSED.to_string())),
        ),
    ]);
    let progress = agents_progress(&record).unwrap();
    assert_eq!(
        progress.state,
        StepState::Failed(
            "2 of 3 agents could not be made: Composer (its design was refused 3 times: its \
             design listed models instead of roles), Sprite Artist (PolyWright closed while it \
             was being designed)."
                .to_string()
        )
    );
    let detail = progress.detail.unwrap();
    assert!(
        detail.starts_with("Composer: its design was refused 3 times"),
        "{detail}"
    );
    assert!(
        detail.ends_with(&format!("\n\nSprite Artist: {CLOSED}")),
        "{detail}"
    );
    let retries: Vec<(&str, &str)> = progress
        .retries
        .iter()
        .map(|retry| (retry.id.as_str(), retry.name.as_str()))
        .collect();
    assert_eq!(
        retries,
        [("composer", "Composer"), ("sprite-artist", "Sprite Artist")]
    );
}

#[test]
fn the_final_notice_says_how_the_scaffold_went_and_which_agents_were_not_made() {
    let mut record = record_with(&[("game-coder", kept("Game Coder", AgentOutcome::Made))]);
    // A new project's invitation follows, in the Project Agent's voice, so
    // this notice doesn't say what to do next; a project that existed is
    // told.
    assert_eq!(
        set_up_notice(&record),
        ("magic-demo is set up.".to_string(), NoticeTone::Success)
    );
    let existing = CreationRecord {
        mode: CreatorMode::ExistingProject,
        ..record.clone()
    };
    assert_eq!(
        set_up_notice(&existing),
        (
            "magic-demo is set up. Tell the Project Agent what to work on next.".to_string(),
            NoticeTone::Success
        )
    );
    record.progressed(CreationProgress::new(
        CreationStep::Scaffold,
        StepState::Done,
        None,
    ));
    assert_eq!(
        set_up_notice(&record),
        (
            "magic-demo is set up. Its starting setup is in your project.".to_string(),
            NoticeTone::Success
        )
    );
    record.progressed(CreationProgress::new(
        CreationStep::Scaffold,
        StepState::Done,
        Some("waiting".to_string()),
    ));
    let (text, tone) = set_up_notice(&record);
    assert!(text.contains("hasn't fully landed yet"), "{text}");
    assert_eq!(tone, NoticeTone::Warning);
    record.progressed(CreationProgress::new(
        CreationStep::Scaffold,
        StepState::Failed("no".to_string()),
        None,
    ));
    let (text, _) = set_up_notice(&record);
    assert!(text.contains("wasn't all created"), "{text}");
    record.progressed(CreationProgress::new(
        CreationStep::Scaffold,
        StepState::Done,
        None,
    ));
    record.agents.insert(
        "sprite-artist".to_string(),
        kept("Sprite Artist", AgentOutcome::Failed(DECLINED.to_string())),
    );
    assert_eq!(
        set_up_notice(&record),
        (
            format!(
                "magic-demo is set up. Its starting setup is in your project. 1 of 2 agents \
                 could not be made: Sprite Artist ({DECLINED}). {TRY_AGAIN}"
            ),
            NoticeTone::Warning
        )
    );
}

#[test]
fn what_the_user_is_told_leaves_out_the_project_agent_s_advice() {
    assert_eq!(without_retry(&format!("It failed. {RETRY}")), "It failed.");
}

/// The Agents step's latest news among `events`.
fn agents_step(events: &[Event]) -> Option<CreationProgress> {
    events.iter().rev().find_map(|event| match event {
        Event::CreationProgress(progress) if progress.step == CreationStep::Agents => {
            Some(progress.clone())
        }
        _ => None,
    })
}

#[test]
fn each_agent_s_outcome_is_kept_and_setting_up_finishes_once_the_last_is_over() {
    let unit = Rig::new(Vec::new()).unit();
    let home = unit.service.open_conversation();
    let mut record = record_with(&[]);
    record.agent = Some(home.clone());
    unit.service.begin_record(record);
    unit.service.agents_starting(&[
        proposed("composer", "Composer"),
        proposed("game-coder", "Game Coder"),
    ]);
    let events = unit.events();
    let step = agents_step(&events).unwrap();
    assert_eq!(step.state, StepState::Running);
    // One the record does not know is left alone.
    unit.service.agent_came_out("nobody", AgentOutcome::Made);
    assert!(agents_step(&unit.events()).is_none());
    unit.service
        .agent_came_out("game-coder", AgentOutcome::Made);
    let step = agents_step(&unit.events()).unwrap();
    assert_eq!(
        step.detail.as_deref(),
        Some("1 of 2 made; still designing Composer")
    );
    // The panels are not over yet: the last agent's end does not finish.
    unit.service
        .agent_came_out("composer", AgentOutcome::Failed(refused()));
    let events = unit.events();
    assert!(matches!(
        agents_step(&events).unwrap().state,
        StepState::Failed(_)
    ));
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, Event::CreationFinished { .. }))
    );
    // Once the panels are, setting up finishes when the agents are over,
    // and says so, naming the one not made.
    unit.service
        .progress(CreationStep::Panels, StepState::Done, None);
    unit.service
        .agent_came_out("composer", AgentOutcome::Failed(refused()));
    let events = unit.events();
    assert!(
        events
            .iter()
            .any(|event| matches!(event, Event::CreationFinished { .. }))
    );
    let said = unit
        .service
        .state()
        .conversations
        .get(&home)
        .unwrap()
        .records
        .iter()
        .any(|record| format!("{record:?}").contains("1 of 2 agents could not be made: Composer"));
    assert!(said);
    // Finishing again says nothing more.
    unit.service.finish_creation(home);
    assert!(
        !unit
            .events()
            .iter()
            .any(|event| matches!(event, Event::CreationFinished { .. }))
    );
}

#[test]
fn setting_up_through_its_jobs_carries_on_once_the_agents_are_over() {
    let unit = Rig::new(Vec::new()).unit();
    let mut record = record_with(&[]);
    record.jobs_first = true;
    unit.service.begin_record(record);
    unit.service
        .agents_starting(&[proposed("composer", "Composer")]);
    unit.service.agent_came_out("composer", AgentOutcome::Made);
    // No Project Agent conversation yet: nothing more happens.
    let events = unit.events();
    assert_eq!(
        agents_step(&events).unwrap().detail.as_deref(),
        Some("1 agent")
    );
    assert!(!unit.service.creation_record().unwrap().finished);
    // With no Project Agent conversation, the panels' end alone waits too.
    let mut plain = record_with(&[]);
    plain.progressed(CreationProgress::new(
        CreationStep::Panels,
        StepState::Done,
        None,
    ));
    unit.service.begin_record(plain);
    unit.service
        .agents_starting(&[proposed("composer", "Composer")]);
    unit.service.agent_came_out("composer", AgentOutcome::Made);
    unit.events();
    assert!(!unit.service.creation_record().unwrap().finished);
}

#[test]
fn the_last_agent_s_end_after_the_record_is_gone_does_nothing() {
    let unit = Rig::new(Vec::new()).unit();
    unit.service.agents_over();
    assert!(unit.events().is_empty());
    assert!(unit.service.failed_setup_agents().is_empty());
    // With no record, finishing says nothing of agents, and is over.
    let home = unit.service.open_conversation();
    unit.events();
    unit.service.finish_creation(home);
    assert!(
        unit.events()
            .iter()
            .any(|event| matches!(event, Event::CreationFinished { .. }))
    );
}

#[test]
fn finishing_waits_for_the_agents_still_designed() {
    let unit = Rig::new(Vec::new()).unit();
    let home = unit.service.open_conversation();
    unit.service.begin_record(record_with(&[(
        "composer",
        kept("Composer", AgentOutcome::Designing),
    )]));
    unit.service.finish_creation(home);
    assert!(!unit.service.creation_record().unwrap().finished);
}

#[test]
fn try_again_reaches_the_service_as_a_command() {
    let unit = Rig::new(Vec::new()).unit();
    unit.service
        .handle(polywright_core::Command::RetrySetupAgent(
            "nobody".to_string(),
        ));
    let events = unit.events();
    assert!(
        events
            .iter()
            .any(|event| matches!(event, Event::Refused { message, .. } if message == NOT_FAILED)),
        "{events:?}"
    );
}

#[test]
fn the_gap_review_names_no_agent_setting_up_could_not_make_but_one_still_designed() {
    // The live run of 2026-11-10: "The agent sprite-artist can be started
    // from no panel" for an agent that did not exist.
    let rig = Rig::new(Vec::new());
    let job = polywright_core::jobs::Job {
        id: "draw".to_string(),
        title: "Draw".to_string(),
        what: "Draw sprites.".to_string(),
        frequency: polywright_core::jobs::Frequency::Daily,
        need: polywright_core::jobs::Need::Panel,
        kinds: Vec::new(),
        files: Vec::new(),
        agents: vec!["sprite-artist".to_string(), "game-coder".to_string()],
        commands: Vec::new(),
        no_command: String::new(),
    };
    let jobs = polywright_core::jobs::Jobs {
        jobs: vec![job],
        ..polywright_core::jobs::Jobs::default()
    };
    rig.store.inner.save_jobs(&jobs).unwrap();
    let unit = rig.unit();
    unit.service.begin_record(record_with(&[
        (
            "sprite-artist",
            kept("Sprite Artist", AgentOutcome::Failed(CLOSED.to_string())),
        ),
        ("game-coder", kept("Game Coder", AgentOutcome::Designing)),
    ]));
    let gaps = unit.service.panel_gaps();
    assert!(
        gaps.iter()
            .any(|gap| gap == "The agent game-coder can be started from no panel."),
        "{gaps:?}"
    );
    assert!(
        !gaps.iter().any(|gap| gap.contains("sprite-artist")),
        "{gaps:?}"
    );
}

#[test]
fn a_starting_agent_ends_made_declined_or_failed() {
    let unit = Rig::new(Vec::new()).unit();
    unit.service.begin_record(record_with(&[]));
    let composer = proposed("composer", "Composer");
    let coder = proposed("game-coder", "Game Coder");
    let artist = proposed("sprite-artist", "Sprite Artist");
    unit.service
        .agents_starting(&[composer.clone(), coder.clone(), artist.clone()]);
    let saved = polywright_core::specialist::ProjectSpecialist {
        id: "game-coder".to_string(),
        name: "Game Coder".to_string(),
        ..crate::tests::kinds::artist()
    };
    unit.rig.store.inner.save_specialist(&saved).unwrap();
    unit.service.starting_agent_ended(&coder, "saved", false);
    unit.service
        .starting_agent_ended(&composer, "declined", false);
    let why = format!("It broke. {RETRY}");
    unit.service.starting_agent_ended(&artist, &why, true);
    unit.events();
    let record = unit.service.creation_record().unwrap();
    let outcome = |id: &str| record.agents[id].outcome.clone();
    assert_eq!(outcome("game-coder"), AgentOutcome::Made);
    assert_eq!(
        outcome("composer"),
        AgentOutcome::Failed(DECLINED.to_string())
    );
    assert_eq!(
        outcome("sprite-artist"),
        AgentOutcome::Failed("It broke.".to_string())
    );
    assert_eq!(
        unit.service.failed_setup_agents(),
        ["composer", "sprite-artist"]
    );
}

#[test]
fn try_again_designs_a_failed_agent_from_the_same_brief_and_refuses_anything_else() {
    let unit = Rig::new(Vec::new()).unit();
    let home = unit.service.open_conversation();
    let mut record = record_with(&[
        (
            "composer",
            kept("Composer", AgentOutcome::Failed(refused())),
        ),
        ("game-coder", kept("Game Coder", AgentOutcome::Made)),
    ]);
    record.agent = Some(home);
    // A brief that is not one any more can't be tried again.
    record.agents.insert(
        "broken".to_string(),
        SetupAgent {
            proposal: json!({"id": 3}),
            ..kept("Broken", AgentOutcome::Failed(CLOSED.to_string()))
        },
    );
    unit.service.begin_record(record);
    unit.service.state().failed_agents.insert(
        "composer".to_string(),
        ("Composer".to_string(), "x".to_string()),
    );
    let refusal = |id: &str| {
        unit.service.retry_setup_agent(id);
        unit.events().into_iter().find_map(|event| match event {
            Event::Refused {
                subject: Subject::SetupAgent(agent),
                message,
            } if agent == id => Some(message),
            _ => None,
        })
    };
    for refused in ["nobody", "game-coder"] {
        assert_eq!(refusal(refused).as_deref(), Some(NOT_FAILED), "{refused}");
    }
    // A brief that can't be read back says so, with why.
    let said = refusal("broken").unwrap();
    assert!(
        said.starts_with("The Broken agent's brief couldn't be read back (invalid type"),
        "{said}"
    );
    unit.service.retry_setup_agent("composer");
    let events = unit.events();
    assert_eq!(
        agents_step(&events).unwrap().detail.as_deref(),
        Some("1 of 3 made; still designing Composer; could not make Broken")
    );
    // That news is the retry's answer: the agent is no longer listed to try
    // again, which is what ends `polywright chat`'s wait for it.
    let first = events.iter().find_map(|event| match event {
        Event::CreationProgress(progress) if progress.step == CreationStep::Agents => {
            Some(progress.clone())
        }
        _ => None,
    });
    let ids: Vec<String> = first.unwrap().retries.into_iter().map(|r| r.id).collect();
    assert!(!ids.contains(&"composer".to_string()), "{ids:?}");
    assert!(unit.service.state().failed_agents.is_empty());
    let started = unit.rig.backend.wait_started(1);
    assert!(
        started[0].title.contains("Composer"),
        "{}",
        started[0].title
    );
}

#[test]
fn agents_still_designed_when_polywright_closed_can_be_tried_again() {
    let unit = Rig::new(Vec::new()).unit();
    unit.service.agents_left_designing();
    let record = record_with(&[
        ("composer", kept("Composer", AgentOutcome::Designing)),
        ("game-coder", kept("Game Coder", AgentOutcome::Made)),
    ]);
    unit.service.begin_record(record);
    unit.service.agents_left_designing();
    let record = unit.service.creation_record().unwrap();
    assert_eq!(
        record.agents["composer"].outcome,
        AgentOutcome::Failed(CLOSED.to_string())
    );
    let step = record.step(CreationStep::Agents).unwrap();
    assert_eq!(step.retries.len(), 1);
    // A record with no agents has no step.
    unit.service.begin_record(record_with(&[]));
    unit.service.agents_left_designing();
    assert!(
        unit.service
            .creation_record()
            .unwrap()
            .step(CreationStep::Agents)
            .is_none()
    );
}

#[test]
fn try_again_needs_the_conversation_its_news_goes_to() {
    let unit = Rig::new(Vec::new()).unit();
    let mut record = record_with(&[(
        "composer",
        kept("Composer", AgentOutcome::Failed(refused())),
    )]);
    record.agent = Some(ConversationId("conv_gone".to_string()));
    unit.service.begin_record(record);
    unit.service.retry_setup_agent("composer");
    let events = unit.events();
    assert!(
        events
            .iter()
            .any(|event| matches!(event, Event::Refused { message, .. } if message == NOT_OPEN)),
        "{events:?}"
    );
}

/// A brief that can't be written down.
struct Unwritable;

impl serde::Serialize for Unwritable {
    fn serialize<S: serde::Serializer>(&self, _: S) -> Result<S::Ok, S::Error> {
        Err(serde::ser::Error::custom("no"))
    }
}

#[test]
fn a_brief_that_can_t_be_kept_is_kept_as_nothing() {
    assert_eq!(kept_brief(&Unwritable), serde_json::Value::Null);
    assert_eq!(kept_brief(&proposed("a", "A"))["id"], "a");
}

#[test]
fn a_design_waiting_for_the_user_s_ok_runs_nothing_and_holds_nothing_up() {
    let awaiting = record_with(&[
        ("composer", kept("Composer", AgentOutcome::AwaitingApproval)),
        ("game-coder", kept("Game Coder", AgentOutcome::Made)),
    ]);
    let progress = agents_progress(&awaiting).unwrap();
    assert_eq!(progress.state, StepState::Done);
    assert_eq!(
        progress.detail.as_deref(),
        Some("1 of 2 made; waiting for your OK: Composer")
    );
    assert_eq!(
        progress.retries,
        [StepRetry {
            id: "composer".to_string(),
            name: "Composer".to_string(),
            awaiting: true,
        }]
    );
    assert!(awaiting.agents_over());
    let (text, _) = set_up_notice(&awaiting);
    assert!(
        text.ends_with("Composer's design waits for your OK in this conversation."),
        "{text}"
    );
    let mut two = awaiting.clone();
    two.agents.insert(
        "artist".to_string(),
        kept("Sprite Artist", AgentOutcome::AwaitingApproval),
    );
    let (text, _) = set_up_notice(&two);
    assert!(
        text.ends_with(
            "The designs of Sprite Artist, Composer wait for your OK in this conversation."
        ),
        "{text}"
    );
    // While another is designed it runs; with one failed too, it fails, and
    // both are listed to act on.
    let mut running = awaiting.clone();
    running.agents.insert(
        "artist".to_string(),
        kept("Sprite Artist", AgentOutcome::Designing),
    );
    let progress = agents_progress(&running).unwrap();
    assert_eq!(progress.state, StepState::Running);
    assert_eq!(
        progress.detail.as_deref(),
        Some("1 of 3 made; still designing Sprite Artist; waiting for your OK: Composer")
    );
    let mut failed = awaiting;
    failed.agents.insert(
        "artist".to_string(),
        kept("Sprite Artist", AgentOutcome::Failed(DECLINED.to_string())),
    );
    let progress = agents_progress(&failed).unwrap();
    assert!(matches!(progress.state, StepState::Failed(_)));
    let acts: Vec<(&str, bool)> = progress
        .retries
        .iter()
        .map(|retry| (retry.id.as_str(), retry.awaiting))
        .collect();
    assert_eq!(acts, [("composer", true), ("artist", false)]);
}

#[test]
fn a_proposed_design_for_an_agent_the_project_starts_with_waits_for_the_user() {
    let unit = Rig::new(Vec::new()).unit();
    let home = unit.service.open_conversation();
    let mut record = record_with(&[]);
    record.agent = Some(home.clone());
    unit.service.begin_record(record);
    let composer = proposed("composer", "Composer");
    unit.service
        .agents_starting(std::slice::from_ref(&composer));
    let caller = crate::tasks::Caller {
        conversation: home,
        call: "call_p".to_string(),
        after: crate::tasks::After::Starting(Box::new(composer)),
    };
    let specialist = polywright_core::specialist::ProjectSpecialist {
        id: "composer".to_string(),
        read_only: false,
        ..crate::tests::kinds::artist()
    };
    unit.service.propose(&caller, specialist, String::new());
    let events = unit.events();
    assert_eq!(
        unit.service.creation_record().unwrap().agents["composer"].outcome,
        AgentOutcome::AwaitingApproval
    );
    assert!(
        events
            .iter()
            .any(|event| matches!(event, Event::SpecialistProposed { .. }))
    );
}

#[test]
fn a_design_waiting_when_polywright_closed_can_be_tried_again() {
    let unit = Rig::new(Vec::new()).unit();
    unit.service.begin_record(record_with(&[(
        "composer",
        kept("Composer", AgentOutcome::AwaitingApproval),
    )]));
    unit.service.agents_left_designing();
    assert_eq!(
        unit.service.creation_record().unwrap().agents["composer"].outcome,
        AgentOutcome::Failed(UNANSWERED.to_string())
    );
}

#[test]
fn the_saved_notice_says_the_rest_is_on_its_way() {
    assert_eq!(
        saved_notice("Todo"),
        format!("Todo's configuration is saved. {STILL_SETTING_UP}")
    );
}

#[test]
fn only_the_caller_that_marks_setting_up_finished_finishes_it() {
    let unit = Rig::new(Vec::new()).unit();
    assert_eq!(unit.service.finish_record(), Some(None), "nothing recorded");
    unit.service.begin_record(record_with(&[]));
    assert!(matches!(unit.service.finish_record(), Some(Some(_))));
    assert_eq!(unit.service.finish_record(), None, "already finished");
}

#[test]
fn an_agent_tried_again_once_the_panels_were_planned_brings_the_offer_to_update_them() {
    use polywright_core::jobs::{Jobs, Seen};
    let unit = Rig::new(Vec::new()).unit();
    let home = unit.service.open_conversation();
    let mut record = record_with(&[(
        "composer",
        kept("Composer", AgentOutcome::Failed(refused())),
    )]);
    record.agent = Some(home);
    unit.service.begin_record(record);
    let offered = |agents: &[&str]| Jobs {
        offered: Seen {
            kinds: Vec::new(),
            agents: agents.iter().map(|id| id.to_string()).collect(),
        },
        ..Jobs::default()
    };
    let seen = || {
        unit.rig
            .store
            .inner
            .load_jobs()
            .unwrap()
            .unwrap()
            .offered
            .agents
    };
    // Panels not begun yet wait for it: what the jobs saw is left alone.
    unit.rig
        .store
        .inner
        .save_jobs(&offered(&["composer", "game-coder"]))
        .unwrap();
    unit.service.retry_setup_agent("composer");
    assert_eq!(seen(), ["composer", "game-coder"]);
    // Planned while it was failed, the panels have no button for it: it
    // is taken out of what the jobs saw.
    unit.service.change_record(&mut |record| {
        let composer = record.agents.get_mut("composer").unwrap();
        composer.outcome = AgentOutcome::Failed(refused());
        record.finished = true;
    });
    unit.service.retry_setup_agent("composer");
    assert_eq!(seen(), ["game-coder"]);
    // Once it is made, the user is offered to update the panels for it.
    let composer = polywright_core::specialist::ProjectSpecialist {
        id: "composer".to_string(),
        name: "Composer".to_string(),
        ..crate::tests::kinds::artist()
    };
    unit.rig.store.inner.save_specialist(&composer).unwrap();
    unit.service.offer_panel_update();
    assert!(unit.service.panel_offer.lock().unwrap().asked.is_some());
    let asked = unit
        .events()
        .into_iter()
        .any(|event| format!("{event:?}").contains("the project gained the agent composer"));
    assert!(asked, "the offer names it");
    // What the jobs saw that can't be saved is said.
    unit.service.change_record(&mut |record| {
        let composer = record.agents.get_mut("composer").unwrap();
        composer.outcome = AgentOutcome::Failed(refused());
    });
    unit.rig.store.fail.set("save_jobs");
    unit.service.retry_setup_agent("composer");
    unit.rig.store.fail.clear("save_jobs");
    assert_eq!(seen(), ["game-coder"]);
}
