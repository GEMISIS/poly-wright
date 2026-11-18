use std::sync::PoisonError;

use polywright_core::Event;
use polywright_core::conversation::CreatorMode;
use polywright_core::creation::CreationRecord;
use polywright_core::task::{TaskDisposition, TaskStatus};
use polywright_core::worker::{CreationStep, SetupPause, StepState};

use super::{NOT_IN, Scaffold, standing};
use crate::creator::SCAFFOLD_NOT_STARTED;
use crate::setup_pause::Pause;
use crate::tests::resume::{agent, record, task};
use crate::tests::support::{Rig, Unit, jobs_catalog};

#[test]
fn a_scaffold_stands_by_how_its_task_ended_and_its_landing_went() {
    let not_in = |landable| Scaffold::NotIn { landable };
    let succeeded = TaskStatus::Succeeded;
    let failed = TaskStatus::Failed {
        message: "no".to_string(),
    };
    let running = TaskStatus::Running { stage: None };
    for (status, disposition, stands) in [
        (&succeeded, TaskDisposition::Landed, Scaffold::Whole),
        (&failed, TaskDisposition::Landed, Scaffold::AsItWas),
        (&succeeded, TaskDisposition::Resolving, Scaffold::Settling),
        (&succeeded, TaskDisposition::NeedsYou, Scaffold::Settling),
        (&succeeded, TaskDisposition::Pending, not_in(true)),
        (&failed, TaskDisposition::Pending, not_in(true)),
        (&running, TaskDisposition::Pending, not_in(false)),
        (&failed, TaskDisposition::Discarded, not_in(false)),
        (&succeeded, TaskDisposition::Undone, not_in(false)),
    ] {
        let mut scaffold = task("s", "scaffolder", status.clone(), None);
        scaffold.disposition = disposition;
        assert_eq!(standing(&scaffold), stands, "{status:?} {disposition:?}");
    }
    assert!(Scaffold::Whole.proposal_counts());
    for other in [Scaffold::AsItWas, Scaffold::Settling, not_in(true)] {
        assert!(!other.proposal_counts(), "{other:?}");
    }
}

/// A setup through its jobs whose scaffolder never started, its
/// interview over, recorded in a fresh unit.
fn never_scaffolded() -> Unit {
    let mut rig = Rig::new(Vec::new());
    rig.catalog = jobs_catalog();
    let unit = rig.unit();
    let failed = StepState::Failed(SCAFFOLD_NOT_STARTED.to_string());
    let steps = [
        (CreationStep::SaveConfig, StepState::Done),
        (CreationStep::Scaffold, failed),
        (CreationStep::Jobs, StepState::Pending),
    ];
    let mut setup: CreationRecord = record(CreatorMode::NewProject, &steps);
    setup.jobs_first = true;
    setup.agent = Some(agent());
    unit.service.begin_record(setup);
    unit
}

/// The pauses said among `events`, with why.
fn pauses(events: &[Event]) -> Vec<SetupPause> {
    let said = events.iter().filter_map(|e| match e {
        Event::CreationPaused(why) => Some(*why),
        _ => None,
    });
    said.collect()
}

#[test]
fn a_scaffold_that_never_started_holds_the_jobs_and_says_so_once() {
    let unit = never_scaffolded();
    let jobs_news = |events: &[Event]| {
        let news = events.iter().filter_map(|e| match e {
            Event::CreationProgress(news) if news.step == CreationStep::Jobs => Some(news.clone()),
            _ => None,
        });
        news.collect::<Vec<_>>()
    };
    unit.service.advance_setup();
    let events = unit.events();
    assert_eq!(pauses(&events), [SetupPause::StartingSetup]);
    let news = jobs_news(&events);
    assert_eq!(news.len(), 1);
    // Nothing to land: it speaks only of continuing.
    assert_eq!(news[0].detail.as_deref(), Some(NOT_IN));
    // Again (an agent of the setup ending, say): nothing new is said.
    unit.service.advance_setup();
    let events = unit.events();
    assert!(pauses(&events).is_empty());
    assert!(jobs_news(&events).is_empty());
    assert!(unit.rig.backend.started().is_empty(), "nothing derived");
}

#[test]
fn an_advance_between_a_continue_and_its_own_does_not_pause_again() {
    let unit = never_scaffolded();
    unit.service.advance_setup();
    assert_eq!(pauses(&unit.events()), [SetupPause::StartingSetup]);
    // The user has continued: the pause reads continuing until what comes
    // next has started. Another thread's advance that comes first finds
    // the jobs held by nothing (it starts them itself), and says no pause.
    *unit
        .service
        .pause
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = Pause::Continuing;
    let setup = unit.service.creation_record().unwrap();
    let not_in = Scaffold::NotIn { landable: false };
    assert!(!unit.service.scaffold_holds(&setup, not_in));
    assert!(!unit.service.withhold(), "nothing else is withheld either");
    assert!(pauses(&unit.events()).is_empty(), "not paused again");
}

#[test]
fn pausing_while_the_user_has_just_continued_changes_nothing_and_says_nothing() {
    let unit = never_scaffolded();
    let pause = || {
        *unit
            .service
            .pause
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    };
    *unit
        .service
        .pause
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = Pause::Continuing;
    // One decision under one lock: not paused, and the continue stands.
    assert!(!unit.service.pause_here());
    assert_eq!(pause(), Pause::Continuing);
    assert!(pauses(&unit.events()).is_empty());
    // Otherwise it pauses, and says so once.
    *unit
        .service
        .pause
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = Pause::Off;
    assert!(unit.service.pause_here());
    assert!(unit.service.pause_here(), "still paused");
    assert_eq!(pause(), Pause::Said);
    assert_eq!(pauses(&unit.events()), [SetupPause::StartingSetup]);
}
