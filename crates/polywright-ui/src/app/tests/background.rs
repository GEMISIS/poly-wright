//! A project being set up keeps going while the window shows something
//! else; it comes back as it is, Recent says how it stands, and the user
//! hears when it is ready, or when a task needs them.

use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use eframe::egui;
use egui_kittest::kittest::Queryable;
use polywright_core::conversation::{ConversationKind, CreatorMode, Role};
use polywright_core::launcher::{CardStatus, LauncherCommand, LauncherEvent, ProjectCard};
use polywright_core::progress::Doing;
use polywright_core::worker::{
    CreationProgress, CreationStep, SetupPause, SetupSpend, StepSpend, StepState,
};
use polywright_core::{ActivityKind, Command, Event, Project, TaskId, TaskStatus};
use polywright_testkit::tracing_guard;

use super::{LaunchConfig, ROOT, Rig, Setup, config, project};
use crate::app::{SETUP_CONTINUES, SETUP_PAUSED, TOAST_SECS};
use crate::detail::AgentView;
use crate::notify::NotificationTarget;
use crate::screens::Screen;
use crate::screens::creator::{LEAVE_BODY, LEAVE_TITLE, generation};
use crate::screens::project::{ProjectMode, drawer, setup_strip};
use crate::tests::fixtures::{conv, ready_report, task, text};
use crate::views::DrawerTab;
use crate::views::setup_text::paused_rest;

/// A window on a new project's Project Creator, with `setup`'s choices,
/// its interview begun.
fn interviewing(setup: Setup) -> Rig {
    let mut rig = Setup {
        config: LaunchConfig {
            creator: true,
            ..config()
        },
        ..setup
    }
    .build();
    rig.commands();
    rig.emit(Event::Setup(polywright_core::setup::SetupReport {
        project_state: false,
        ..ready_report()
    }));
    rig.emit(Event::ConversationOpened {
        conversation: conv(),
        messages: vec![text(Role::User, "A planning app.")],
        kind: ConversationKind::Creator(CreatorMode::NewProject),
    });
    rig.harness.run();
    rig
}

fn progress(step: CreationStep, state: StepState, detail: Option<&str>) -> Event {
    Event::CreationProgress(CreationProgress {
        step,
        state,
        detail: detail.map(str::to_string),
        retries: Vec::new(),
    })
}

/// A window setting a new project up: its configuration saved and its
/// scaffold under way.
fn setting_up(setup: Setup) -> Rig {
    let mut rig = interviewing(setup);
    rig.emit(progress(CreationStep::SaveConfig, StepState::Done, None));
    rig.emit(progress(CreationStep::Scaffold, StepState::Running, None));
    rig.harness.run();
    rig
}

impl Rig {
    fn kept(&self) -> usize {
        self.app().background.len()
    }

    fn reply(&mut self, event: LauncherEvent) {
        assert!(self.launcher.emit(event));
        self.harness.run();
    }

    /// Show the start page's Recent with the project's card.
    fn with_card(&mut self) {
        self.reply(LauncherEvent::Recents(vec![ProjectCard {
            path: PathBuf::from(ROOT),
            name: "todo-web".to_string(),
            last_opened: SystemTime::now() - Duration::from_secs(60),
            description: String::new(),
            kind: None,
            tools: Vec::new(),
            panels: 0,
            status: CardStatus::Ready,
        }]));
    }

    fn back(&mut self) {
        self.click("Back to projects");
        self.harness.run();
    }

    fn on_start_page(&self) -> bool {
        matches!(self.app().screen, Screen::Start(_))
    }
}

#[test]
fn leaving_while_setting_up_keeps_it_going_and_says_so() {
    let _trace = tracing_guard();
    let mut rig = setting_up(Setup::default());
    rig.back();
    assert!(!rig.has_label(LEAVE_TITLE), "nothing to confirm");
    assert!(rig.on_start_page());
    assert_eq!(rig.kept(), 1);
    assert!(rig.has_label(SETUP_CONTINUES));
    // Its service still runs: the link was not dropped.
    rig.emit(progress(CreationStep::Scaffold, StepState::Running, None));
    rig.with_card();
    assert!(rig.has_label("Setting up · Starting setup"));
    assert!(rig.has_label("50% done"));
    rig.emit(progress(CreationStep::Scaffold, StepState::Done, None));
    rig.emit(progress(
        CreationStep::Panels,
        StepState::Running,
        Some("Building 2 panels"),
    ));
    rig.harness.run();
    assert!(rig.has_label("Setting up · Building panels"));

    // Opening it again comes back to its progress, on the same service.
    rig.reply(LauncherEvent::ProjectOpened {
        project: project(),
        new: false,
    });
    assert_eq!(rig.kept(), 0);
    assert_eq!(rig.opened.lock().expect("opened").len(), 1);
    assert!(matches!(
        rig.project_screen().mode,
        ProjectMode::Creating(_)
    ));
    assert!(rig.has_label("Building todo-web’s workspace"));
    rig.click(crate::screens::creator::generation::DETAILS);
    assert!(rig.has_label("Generate the workspace panels: running"));
}

#[test]
fn setup_that_finishes_in_the_background_is_announced_and_then_stops() {
    let _trace = tracing_guard();
    let mut rig = setting_up(Setup::default());
    rig.back();
    rig.set_focused(false);
    rig.emit(progress(CreationStep::Scaffold, StepState::Done, None));
    rig.emit(progress(
        CreationStep::Panels,
        StepState::Done,
        Some("2 panels"),
    ));
    rig.emit(Event::CreationFinished {
        conversation: conv(),
        made: Vec::new(),
    });
    rig.harness.run();
    let shown = rig.notes.shown();
    assert_eq!(shown.len(), 1, "{shown:?}");
    assert_eq!(shown[0].title, "“todo-web” is ready");
    assert_eq!(shown[0].body, "Setting it up finished: 2 panels.");
    assert_eq!(
        shown[0].target,
        NotificationTarget {
            project: PathBuf::from(ROOT),
            task: None,
        }
    );
    // Done, and idle: its service stops.
    assert_eq!(rig.kept(), 0);
    let screen = match &rig.app().screen {
        Screen::Start(start) => start,
        Screen::Project(_) => unreachable!(),
    };
    assert!(screen.busy.is_empty());
}

#[test]
fn a_project_ready_behind_a_window_in_front_says_so_in_the_window() {
    let _trace = tracing_guard();
    let mut rig = setting_up(Setup::default());
    rig.back();
    // The toast for leaving has gone by.
    rig.harness.run_steps((TOAST_SECS / 0.25) as usize + 4);
    assert!(!rig.has_label(SETUP_CONTINUES));
    rig.emit(Event::CreationFinished {
        conversation: conv(),
        made: Vec::new(),
    });
    rig.harness.run();
    assert!(rig.notes.shown().is_empty(), "the user is here");
    assert!(rig.has_label("“todo-web” is ready"));
}

#[test]
fn a_toast_waits_for_the_user_to_come_back() {
    let _trace = tracing_guard();
    let mut rig = setting_up(Setup::default());
    rig.set_focused(false);
    rig.back();
    let steps = (TOAST_SECS / 0.25) as usize + 4;
    rig.harness.run_steps(steps);
    assert!(rig.has_label(SETUP_CONTINUES), "still there for the user");
    rig.set_focused(true);
    rig.harness.run_steps(steps);
    assert!(!rig.has_label(SETUP_CONTINUES));
}

#[test]
fn notifications_off_or_impossible_become_a_word_in_the_window() {
    let _trace = tracing_guard();
    for (notify, notifier) in [(false, true), (true, false)] {
        let mut rig = setting_up(Setup {
            notifier,
            ..Setup::default()
        });
        rig.harness.state_mut().prefs.notify = notify;
        rig.back();
        rig.set_focused(false);
        rig.emit(Event::CreationFinished {
            conversation: conv(),
            made: Vec::new(),
        });
        rig.harness.run();
        assert!(rig.notes.shown().is_empty());
        assert!(rig.has_label("“todo-web” is ready"));
    }
}

#[test]
fn leaving_an_interview_asks_and_keeps_it_for_later() {
    let _trace = tracing_guard();
    let mut rig = interviewing(Setup::default());
    rig.back();
    assert!(rig.has_label(LEAVE_TITLE));
    assert!(rig.has_label(LEAVE_BODY));
    rig.click("Leave");
    rig.harness.run();
    assert!(rig.on_start_page());
    assert_eq!(rig.kept(), 1);
    assert!(!rig.has_label(SETUP_CONTINUES), "nothing is being set up");
    rig.with_card();
    assert!(rig.has_label("Setting up · Interview"));
    rig.reply(LauncherEvent::ProjectOpened {
        project: project(),
        new: false,
    });
    assert!(rig.has_label("A planning app."), "the interview as it was");
    assert!(matches!(
        rig.project_screen().mode,
        ProjectMode::Creating(_)
    ));
}

#[test]
fn a_project_whose_setup_finished_while_away_opens_on_the_project() {
    let _trace = tracing_guard();
    let mut rig = setting_up(Setup::default());
    rig.back();
    // An agent still works, so it stays until the user comes back.
    rig.start(9, "Project Agent: thinking", ActivityKind::Agent, true);
    rig.emit(Event::CreationFinished {
        conversation: conv(),
        made: Vec::new(),
    });
    rig.harness.run();
    assert_eq!(rig.kept(), 1);
    rig.with_card();
    assert!(rig.has_label("Setting up · Finishing"));
    rig.reply(LauncherEvent::ProjectOpened {
        project: project(),
        new: false,
    });
    assert_eq!(rig.project_screen().mode, ProjectMode::Workspace);
}

#[test]
fn opening_another_project_keeps_the_one_being_set_up() {
    let _trace = tracing_guard();
    let mut rig = setting_up(Setup::default());
    rig.emit(progress(CreationStep::Scaffold, StepState::Done, None));
    rig.emit(progress(CreationStep::Panels, StepState::Done, None));
    rig.harness.run();
    let other = Project {
        root: PathBuf::from("/work/other"),
        name: "other".to_string(),
    };
    rig.reply(LauncherEvent::ProjectOpened {
        project: other,
        new: false,
    });
    assert_eq!(rig.kept(), 1);
    assert_eq!(rig.project_screen().project.name, "other");
    assert!(rig.has_label(SETUP_CONTINUES));
    // Everything has run, so it says it is finishing.
    assert_eq!(
        rig.app().background[0].busy().text,
        "Setting up · Finishing"
    );
}

#[test]
fn setup_picked_back_up_after_a_restart_shows_its_progress() {
    let _trace = tracing_guard();
    for mode in [CreatorMode::NewProject, CreatorMode::ExistingProject] {
        let mut rig = Rig::new();
        rig.answer_startup(ready_report(), Vec::new());
        rig.harness.run();
        assert_eq!(rig.project_screen().mode, ProjectMode::Workspace);
        let done = |step| CreationProgress::new(step, StepState::Done, None);
        let spent = |step, micros, running| StepSpend {
            step,
            micros,
            unknown: false,
            running,
            tasks: Vec::new(),
        };
        // The scaffolder cost $1.41, the setup conversation's three calls
        // $0.42, and the live view's coder still runs: the card reads back
        // what setting up has cost so far.
        let turns = polywright_core::spend::CallSpend {
            priced_micros: 420_000,
            calls: 3,
            unpriced: false,
        };
        rig.emit(Event::CreationResumed {
            mode,
            steps: vec![
                done(CreationStep::SaveConfig),
                done(CreationStep::Scaffold),
                CreationProgress::new(CreationStep::LiveView, StepState::Running, None),
            ],
            finished: false,
            spend: SetupSpend {
                steps: vec![
                    spent(CreationStep::Scaffold, 1_410_000, false),
                    spent(CreationStep::LiveView, 0, true),
                ],
                turns,
            },
        });
        rig.harness.run();
        assert!(rig.has_label("Setup so far: $1.83"));
        let screen = rig.project_screen();
        match mode {
            CreatorMode::NewProject => assert!(matches!(screen.mode, ProjectMode::Creating(_))),
            CreatorMode::ExistingProject => {
                assert!(matches!(screen.mode, ProjectMode::SettingUp(_)));
            }
        }
        assert!(rig.has_label("Building todo-web’s workspace"));
        rig.click(crate::screens::creator::generation::DETAILS);
        assert!(rig.has_label("Save project configuration: done"));
        let row = rig.harness.get_by_label("Project Agent: done");
        assert_eq!(row.value().as_deref(), Some("3 calls · $0.42"));
        if mode == CreatorMode::NewProject {
            let row = rig.harness.get_by_label("Set up the project: done");
            assert_eq!(row.value().as_deref(), Some("done · $1.41"));
            // The coder lands: its step says what it cost, and the total
            // takes it in, no longer "so far" once setting up is over.
            rig.emit(Event::CreationProgress(done(CreationStep::LiveView)));
            rig.emit(Event::SetupSpent(SetupSpend {
                steps: vec![
                    spent(CreationStep::Scaffold, 1_410_000, false),
                    spent(CreationStep::LiveView, 4_900_000, false),
                ],
                turns,
            }));
            rig.emit(Event::CreationFinished {
                conversation: crate::tests::fixtures::conv(),
                made: Vec::new(),
            });
            rig.harness.run();
            assert!(rig.has_label("Setup: $6.73"), "the whole of it");
            let row = rig.harness.get_by_label("Add the live view client: done");
            assert_eq!(row.value().as_deref(), Some("done · $4.90"));
        }
    }
}

/// A window on a project whose setting up was picked back up as `steps`
/// and paused: it came to a step that had not started.
fn paused(steps: &[(CreationStep, StepState)]) -> Rig {
    let mut rig = resumed(steps);
    rig.emit(Event::CreationPaused(SetupPause::ReadBack));
    rig.harness.run();
    rig
}

/// A window on a project whose setting up was picked back up as `steps`.
fn resumed(steps: &[(CreationStep, StepState)]) -> Rig {
    resume(Rig::new(), steps)
}

/// `rig`'s project, its setting up picked back up as `steps`.
fn resume(mut rig: Rig, steps: &[(CreationStep, StepState)]) -> Rig {
    rig.answer_startup(ready_report(), Vec::new());
    rig.harness.run();
    rig.commands();
    let steps = steps
        .iter()
        .map(|(step, state)| CreationProgress::new(*step, state.clone(), None));
    rig.emit(Event::CreationResumed {
        mode: CreatorMode::NewProject,
        steps: steps.collect(),
        finished: false,
        spend: SetupSpend::default(),
    });
    rig.harness.run();
    rig
}

/// A window on a project whose setting up was picked back up with its
/// panel designer still running, the review after it left to start.
fn designing() -> Rig {
    designing_in(Rig::new())
}

/// [`designing`], in `rig`'s window.
fn designing_in(rig: Rig) -> Rig {
    use CreationStep::{GapReview, Panels, SaveConfig, Scaffold};
    let steps = [
        (SaveConfig, StepState::Done),
        (Scaffold, StepState::Done),
        (Panels, StepState::Running),
        (GapReview, StepState::Pending),
    ];
    resume(rig, &steps)
}

/// Have `rig`'s panel designer end, and the review after it be withheld:
/// setting up pauses there.
fn pause_after_the_panels(rig: &mut Rig) {
    rig.emit(progress(
        CreationStep::Panels,
        StepState::Done,
        Some("2 panels"),
    ));
    rig.emit(Event::CreationPaused(SetupPause::ReadBack));
    rig.harness.run();
}

/// Whether the window asked for setting up to be continued.
fn continued(rig: &Rig) -> bool {
    let sent = rig.commands();
    sent.iter()
        .any(|command| matches!(command, Command::ContinueSetup))
}

#[test]
fn a_setup_picked_back_up_paused_starts_nothing_until_the_user_continues() {
    let _trace = tracing_guard();
    use CreationStep::{GapReview, Jobs, Panels, SaveConfig, Scaffold};
    let mut rig = paused(&[
        (SaveConfig, StepState::Done),
        (Scaffold, StepState::Skipped),
        (Jobs, StepState::Pending),
        (Panels, StepState::Pending),
        (GapReview, StepState::Pending),
    ]);
    assert!(matches!(
        rig.project_screen().mode,
        ProjectMode::Creating(_)
    ));
    // The card says it is paused, how far it came, and has the one action.
    assert!(rig.has_label("Setting up todo-web is paused"));
    assert!(rig.has_label(&generation::paused_note(SetupPause::ReadBack, false)));
    assert!(rig.has_label("2 of 5 steps done"));
    assert!(rig.has_label(generation::PAUSED), "its tag");
    assert!(rig.has_label("Project Creator · paused"), "the bar");
    assert!(!rig.has_label("Building todo-web’s workspace"));
    assert!(!continued(&rig), "showing it asks for nothing");
    rig.click(generation::CONTINUE);
    rig.harness.run();
    assert!(continued(&rig));
    // From there it is a setup like any other.
    assert!(!rig.project_screen().model.creation.paused);
    assert!(!rig.has_label(generation::CONTINUE));
    assert!(rig.has_label("Building todo-web’s workspace"));
    assert!(!continued(&rig), "asked once");
}

#[test]
fn a_paused_setup_says_what_carries_on_and_keeps_its_one_action() {
    let _trace = tracing_guard();
    use CreationStep::{GapReview, Jobs, Panels, SaveConfig, Scaffold};
    // Its panel designer was already running: it is followed. The review
    // after it is the step left to start.
    let mut rig = paused(&[
        (SaveConfig, StepState::Done),
        (Scaffold, StepState::Done),
        (Jobs, StepState::Done),
        (Panels, StepState::Running),
        (GapReview, StepState::Pending),
    ]);
    assert!(rig.has_label(&generation::paused_note(SetupPause::ReadBack, true)));
    assert!(rig.has_label("3 of 5 steps done"));
    // The way past the card waits: Continue setting up is only here.
    assert!(!rig.has_label(generation::OPEN_EARLY));
    // An agent that waits for the user comes before the pause, in a word;
    // the action stays.
    let designer = TaskId("t_panels".to_string());
    rig.emit(Event::TaskNeedsInput {
        task: designer,
        interaction: "i_panels".to_string(),
        prompt: "Run npm install?".to_string(),
        door: polywright_core::decision::Door::TwoWay,
        options: Vec::new(),
        call: None,
    });
    rig.harness.run();
    rig.click(crate::screens::project::permission::CLOSE);
    assert!(rig.has_label("waiting for you"));
    assert!(rig.has_label("Project Creator · waiting for you"));
    assert!(!rig.has_label(generation::PAUSED));
    assert!(rig.has_label(generation::CONTINUE));
    rig.click(generation::CONTINUE);
    rig.harness.run();
    assert!(continued(&rig));
    assert!(rig.has_label(generation::OPEN_EARLY));
}

#[test]
fn a_pause_that_comes_once_the_project_is_open_is_continued_from_the_workspace() {
    let _trace = tracing_guard();
    // Nothing was withheld as it opened: its designer is followed, and
    // the user goes on to the project.
    let mut rig = designing();
    rig.click(generation::OPEN_EARLY);
    rig.harness.run();
    assert_eq!(rig.project_screen().mode, ProjectMode::Workspace);
    assert!(!rig.has_label(setup_strip::TITLE));
    assert!(!rig.has_label(generation::CONTINUE));

    // The designer ends, and the review waits: the user is past the card,
    // so the workspace says it, with the same action.
    pause_after_the_panels(&mut rig);
    assert_eq!(rig.project_screen().mode, ProjectMode::Workspace);
    assert!(rig.has_label(setup_strip::TITLE));
    assert!(rig.has_label(&paused_rest(SetupPause::ReadBack, false)));
    assert!(rig.notes.shown().is_empty(), "the user is here");
    assert!(!continued(&rig), "showing it asks for nothing");
    rig.click(generation::CONTINUE);
    rig.harness.run();
    assert!(continued(&rig));
    assert!(!rig.project_screen().model.creation.paused);
    assert!(!rig.has_label(setup_strip::TITLE));
    assert!(!rig.has_label(generation::CONTINUE));
    assert!(!continued(&rig), "asked once");
}

#[test]
fn the_drawer_floating_in_a_narrow_window_leaves_the_pause_its_action() {
    let _trace = tracing_guard();
    let narrow = Setup {
        size: egui::vec2(960.0, 620.0),
        ..Setup::default()
    };
    let mut rig = designing_in(narrow.build());
    rig.click(generation::OPEN_EARLY);
    rig.harness.run();
    pause_after_the_panels(&mut rig);
    // The drawer is open over the content's right side, where the action
    // is: it starts under the strip, as it does under the toolbar.
    let drawer = rig.control(drawer::CLOSE).rect();
    let action = rig.control(generation::CONTINUE).rect();
    assert!(drawer.left() < action.right(), "{drawer:?} {action:?}");
    assert!(drawer.top() >= action.bottom(), "{drawer:?} {action:?}");
    rig.click(generation::CONTINUE);
    rig.harness.run();
    assert!(continued(&rig));
    // The strip gone, the drawer has its height back.
    assert!(rig.control(drawer::CLOSE).rect().top() < drawer.top());
}

#[test]
fn a_setup_that_pauses_behind_another_window_is_announced() {
    let _trace = tracing_guard();
    let mut rig = designing();
    rig.set_focused(false);
    pause_after_the_panels(&mut rig);
    let shown = rig.notes.shown();
    assert_eq!(shown.len(), 1, "{shown:?}");
    assert_eq!(shown[0].title, "Setting up “todo-web” is paused");
    assert_eq!(
        shown[0].body,
        "Nothing new starts until you continue. Open it to continue setting up."
    );
    assert_eq!(
        shown[0].target,
        NotificationTarget {
            project: PathBuf::from(ROOT),
            task: None,
        }
    );
    assert!(!continued(&rig));
}

#[test]
fn a_setup_that_pauses_behind_the_start_page_says_so_in_the_window() {
    let _trace = tracing_guard();
    let mut rig = designing();
    rig.back();
    assert_eq!(rig.kept(), 1);
    assert!(rig.has_label(SETUP_CONTINUES));
    pause_after_the_panels(&mut rig);
    assert!(rig.notes.shown().is_empty(), "the user is here");
    assert!(rig.has_label("Setting up “todo-web” is paused"));
    assert_eq!(rig.app().background[0].busy().text, "Setting up · Paused");
    // It is kept, paused, for the user to come back to and continue.
    assert_eq!(rig.kept(), 1);
    rig.reply(LauncherEvent::ProjectOpened {
        project: project(),
        new: false,
    });
    assert!(rig.has_label(generation::CONTINUE));
    assert!(!continued(&rig));
}

#[test]
fn leaving_a_paused_setup_says_it_is_paused_and_its_end_lifts_the_pause() {
    let _trace = tracing_guard();
    use CreationStep::{Panels, SaveConfig, Scaffold};
    let mut rig = paused(&[
        (SaveConfig, StepState::Done),
        (Scaffold, StepState::Done),
        (Panels, StepState::Pending),
    ]);
    rig.back();
    assert_eq!(rig.kept(), 1);
    assert!(rig.has_label(SETUP_PAUSED));
    assert!(!rig.has_label(SETUP_CONTINUES));
    assert_eq!(rig.app().background[0].busy().text, "Setting up · Paused");
    // Coming back, it is still paused: nothing was asked meanwhile.
    rig.reply(LauncherEvent::ProjectOpened {
        project: project(),
        new: false,
    });
    assert!(rig.has_label(generation::CONTINUE));
    assert!(!continued(&rig));
    // A setup that ends (a review with nothing to send back) is not paused.
    rig.emit(Event::CreationFinished {
        conversation: conv(),
        made: Vec::new(),
    });
    rig.harness.run();
    assert!(!rig.project_screen().model.creation.paused);
    assert!(!rig.has_label(generation::CONTINUE));
}

#[test]
fn a_set_up_project_whose_live_view_coder_still_runs_reopens_on_its_workspace() {
    let _trace = tracing_guard();
    let mut rig = Rig::new();
    rig.answer_startup(ready_report(), Vec::new());
    rig.harness.run();
    rig.emit(Event::CreationResumed {
        mode: CreatorMode::NewProject,
        steps: vec![CreationProgress::new(
            CreationStep::LiveView,
            StepState::Running,
            None,
        )],
        finished: true,
        spend: SetupSpend::default(),
    });
    rig.harness.run();
    assert_eq!(rig.project_screen().mode, ProjectMode::Workspace);
    let creation = &rig.project_screen().model.creation;
    assert!(creation.finished);
    assert_eq!(creation.steps.len(), 1, "the row is kept for the card");
}

#[test]
fn closing_a_project_that_is_set_up_stops_it() {
    let _trace = tracing_guard();
    let mut rig = Rig::new();
    rig.answer_startup(ready_report(), Vec::new());
    rig.harness.run();
    rig.harness.state_mut().close_project();
    rig.harness.run();
    assert_eq!(rig.kept(), 0);
    assert!(!rig.has_label(SETUP_CONTINUES));
}

/// A project window with a running task "Add a footer".
fn with_task() -> (Rig, TaskId) {
    let mut rig = Rig::new();
    rig.answer_startup(ready_report(), Vec::new());
    let running = task(
        "t1",
        "Add a footer",
        TaskStatus::Running {
            stage: Some("build".to_string()),
        },
    );
    rig.emit(Event::TaskUpdated(Box::new(running)));
    rig.harness.run();
    (rig, TaskId("t1".to_string()))
}

#[test]
fn a_task_that_ends_or_asks_while_the_window_is_away_is_announced() {
    let _trace = tracing_guard();
    let (mut rig, id) = with_task();
    // In front: the user sees it happen.
    rig.emit(Event::TaskNeedsInput {
        task: id.clone(),
        interaction: "i1".to_string(),
        prompt: "Run npm test?\nmore".to_string(),
        door: polywright_core::decision::Door::OneWay,
        options: Vec::new(),
        call: None,
    });
    rig.harness.run();
    assert!(rig.notes.shown().is_empty());
    rig.set_focused(false);
    rig.emit(Event::TaskNeedsInput {
        task: id.clone(),
        interaction: "i2".to_string(),
        prompt: "Run npm install?".to_string(),
        door: polywright_core::decision::Door::OneWay,
        options: Vec::new(),
        call: None,
    });
    // The same request again is not news.
    rig.emit(Event::TaskNeedsInput {
        task: id.clone(),
        interaction: "i2".to_string(),
        prompt: "Run npm install?".to_string(),
        door: polywright_core::decision::Door::OneWay,
        options: Vec::new(),
        call: None,
    });
    let mut failed = task(
        "t1",
        "Add a footer",
        TaskStatus::Failed {
            message: "Tests failed".to_string(),
        },
    );
    failed.sub_agents = 0;
    rig.emit(Event::TaskUpdated(Box::new(failed)));
    rig.harness.run();
    let shown: Vec<(String, String, Option<TaskId>)> = rig
        .notes
        .shown()
        .into_iter()
        .map(|note| (note.title, note.body, note.target.task))
        .collect();
    assert_eq!(
        shown,
        [
            (
                "“Add a footer” needs you".to_string(),
                "Run npm install?".to_string(),
                Some(id.clone())
            ),
            (
                "“Add a footer” failed".to_string(),
                "Tests failed".to_string(),
                Some(id)
            ),
        ]
    );
}

#[test]
fn clicking_a_notification_comes_back_to_what_it_is_about() {
    let _trace = tracing_guard();
    // The project on screen: forward, on the task.
    let (mut rig, id) = with_task();
    rig.notes.click(NotificationTarget {
        project: PathBuf::from(ROOT),
        task: Some(id.clone()),
    });
    rig.harness.step();
    assert!(
        rig.viewport_commands()
            .contains(&eframe::egui::ViewportCommand::Focus)
    );
    rig.harness.run();
    let screen = rig.project_screen();
    assert!(screen.ui_state.drawer_open);
    assert_eq!(screen.ui_state.drawer_tab, DrawerTab::Tasks);
    assert_eq!(screen.ui_state.chat.task, Some(id));

    // One being set up behind the start page: back to it.
    let mut rig = setting_up(Setup::default());
    rig.back();
    rig.notes.click(NotificationTarget {
        project: PathBuf::from(ROOT),
        task: None,
    });
    rig.harness.run();
    assert!(!rig.on_start_page());
    assert_eq!(rig.kept(), 0);

    // One the window does not hold: the launcher opens it.
    rig.launched_all();
    rig.notes.click(NotificationTarget {
        project: PathBuf::from("/work/elsewhere"),
        task: None,
    });
    rig.harness.run();
    assert!(
        rig.launched_all()
            .contains(&LauncherCommand::OpenProject(PathBuf::from(
                "/work/elsewhere"
            )))
    );
}

#[test]
fn a_question_shows_its_evidence_under_its_title() {
    use polywright_core::conversation::{Answer, MessageContent, Question, QuestionOption};
    let _trace = tracing_guard();
    let mut rig = interviewing(Setup::default());
    let question = Question {
        id: polywright_core::QuestionId("q_git".to_string()),
        prompt: "Make this folder a git repository?\n\nYour other projects use git.\n\nWhat \
                 PolyWright found:\n- 4 of your 5 other projects use git.\n- git is installed."
            .to_string(),
        options: vec![
            QuestionOption {
                label: "Use git".to_string(),
                description: String::new(),
            },
            QuestionOption {
                label: "Not now".to_string(),
                description: String::new(),
            },
        ],
        ..crate::tests::fixtures::question("q_git")
    };
    rig.emit(Event::MessageAdded {
        conversation: conv(),
        message: crate::tests::fixtures::message(
            Role::Agent,
            MessageContent::Question(question.clone()),
        ),
    });
    rig.harness.run();
    assert!(rig.has_label("Make this folder a git repository?"));
    assert!(rig.has_label("Your other projects use git."));
    assert!(rig.has_label_containing("4 of your 5 other projects use git."));
    // Answered, it folds to its title and the answer.
    rig.emit(Event::MessageAdded {
        conversation: conv(),
        message: crate::tests::fixtures::message(
            Role::User,
            MessageContent::Answer {
                question: question.id,
                answer: Answer::Option(1),
            },
        ),
    });
    rig.harness.run();
    assert!(rig.has_label("Make this folder a git repository?"));
    assert!(!rig.has_label("Your other projects use git."));
}

#[test]
fn progress_rows_say_as_much_as_the_user_watches() {
    let _trace = tracing_guard();
    let cases = [
        (AgentView::Results, "Working"),
        (AgentView::Progress, "Building"),
        (AgentView::Everything, "Building · writing files"),
    ];
    for (view, words) in cases {
        let mut rig = setting_up(Setup::default());
        rig.harness.state_mut().prefs.agents = view;
        rig.emit(Event::CreationDoing {
            step: CreationStep::Scaffold,
            doing: Doing {
                stage: Some("build".to_string()),
                tool: Some("write_file".to_string()),
            },
        });
        rig.harness.run();
        rig.click(crate::screens::creator::generation::DETAILS);
        let row = rig.harness.get_by_label("Set up the project: running");
        assert_eq!(row.value().as_deref(), Some(words), "{view:?}");
    }
}

#[test]
fn leaving_an_existing_folder_s_interview_keeps_it_for_later_too() {
    let _trace = tracing_guard();
    let mut rig = Rig::new();
    rig.commands();
    rig.emit(Event::Setup(polywright_core::setup::SetupReport {
        project_state: false,
        ..ready_report()
    }));
    rig.emit(Event::ConversationOpened {
        conversation: conv(),
        messages: vec![text(Role::User, "Set it up.")],
        kind: ConversationKind::Creator(CreatorMode::ExistingProject),
    });
    rig.harness.run();
    assert!(matches!(
        rig.project_screen().mode,
        ProjectMode::SettingUp(_)
    ));
    rig.back();
    assert!(rig.has_label(LEAVE_TITLE));
    rig.click("Leave");
    rig.harness.run();
    assert!(rig.on_start_page());
    assert_eq!(rig.kept(), 1, "the interview waits in the background");
}

// ── Paused for its starting setup (issue #326) ──────────────────────────

/// What the Jobs step says while setting up waits for the user, as the
/// project agent words it.
const JOBS_WAIT: &str = "Continue setting up to work the commands out from the project as it is.";

/// A window on a new project whose scaffold failed in this session:
/// setting up paused before its commands.
fn stopped_for_its_starting_setup() -> Rig {
    use CreationStep::{GapReview, Jobs, SaveConfig, Scaffold};
    let failed = StepState::Failed("The project's starting setup wasn't all created.".into());
    let mut rig = resumed(&[
        (SaveConfig, StepState::Done),
        (GapReview, StepState::Pending),
    ]);
    rig.emit(progress(Scaffold, failed, Some("failed")));
    rig.emit(progress(Jobs, StepState::Pending, Some(JOBS_WAIT)));
    rig.emit(Event::CreationPaused(SetupPause::StartingSetup));
    rig.harness.run();
    rig
}

#[test]
fn a_setup_paused_for_its_starting_setup_says_what_happened_not_that_polywright_closed() {
    let _trace = tracing_guard();
    let mut rig = stopped_for_its_starting_setup();
    let why = SetupPause::StartingSetup;
    assert_eq!(rig.project_screen().model.creation.pause, why);
    assert!(rig.has_label("Setting up todo-web is paused"));
    assert!(rig.has_label(&generation::paused_note(why, false)));
    assert!(!rig.has_label(&generation::paused_note(SetupPause::ReadBack, false)));
    assert!(rig.has_label(generation::CONTINUE));
    // The Jobs step shows at once, by the action, its words whole
    // beneath it.
    assert!(rig.has_label(JOBS_WAIT));
    rig.click(generation::CONTINUE);
    rig.harness.run();
    assert!(continued(&rig));
    // Leaving a project paused this way says it is paused, as any does.
    let mut rig = stopped_for_its_starting_setup();
    rig.back();
    assert!(rig.has_label(SETUP_PAUSED));
}

#[test]
fn a_pause_for_the_starting_setup_in_the_workspace_and_out_of_sight_keeps_why() {
    let _trace = tracing_guard();
    let why = SetupPause::StartingSetup;
    let mut rig = designing();
    rig.click(generation::OPEN_EARLY);
    rig.harness.run();
    rig.set_focused(false);
    rig.emit(Event::CreationPaused(why));
    rig.harness.run();
    assert!(rig.has_label(setup_strip::TITLE));
    // Its designer still runs, so the strip says what carries on.
    assert!(rig.has_label(&paused_rest(why, true)));
    let shown = rig.notes.shown();
    assert_eq!(shown.len(), 1, "{shown:?}");
    assert_eq!(
        shown[0].body,
        "Its starting setup didn't make it into the project. Open it to continue setting up."
    );
}
