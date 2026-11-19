//! How a project starts and is set up, in the Project Agent's chat: what
//! a blank project is asked, what a look through a folder found, the
//! Project Creator's interview and plan, and how setting up goes.

use polywright_core::conversation::{
    ConversationKind, CreatorMode, MessageContent, Question, QuestionOption, Role,
};
use polywright_core::decision::{DecisionCategory, Door, Impact};
use polywright_core::plan::{PlanAgent, PlanParts};
use polywright_core::suggestion::{Found, Reading, Suggestion};
use polywright_core::worker::{CreationProgress, CreationStep, SetupPause, StepState};
use polywright_core::{Event, QuestionId, TurnId};

use super::common::{self, Startup};
use super::{Launch, Scene};
use crate::fixtures::{self, message, text};
use crate::stage::Stage;

/// The creator's scenes.
pub fn scenes() -> Vec<Scene> {
    vec![
        Scene::app("creator-question", Launch::Creator, question),
        Scene::app("creator-proposal", Launch::Creator, proposal),
        Scene::app("creator-change", Launch::Creator, change),
        Scene::app("creator-generating", Launch::Creator, generating),
        Scene::app("creator-permission", Launch::Creator, permission),
        Scene::app("creator-waiting", Launch::Creator, waiting),
        Scene::app("creator-failed", Launch::Creator, failed),
        Scene::app("creator-finished", Launch::Creator, finished),
        Scene::app("creator-paused", Launch::Project, paused),
        Scene::app("workspace-paused", Launch::Project, workspace_paused),
        Scene::app(
            "creator-paused-starting-setup",
            Launch::Creator,
            paused_for_starting_setup,
        ),
        Scene::app(
            "workspace-paused-starting-setup",
            Launch::Project,
            workspace_paused_for_starting_setup,
        ),
        Scene::app("creation-panels", Launch::Creator, creation_panels),
        Scene::app("setting-up-reading", Launch::Project, reading),
        Scene::app("setting-up-proposal", Launch::Project, setup_proposal),
        Scene::app("setting-up-no-key", Launch::Project, no_key),
        Scene::app("creator-byline", Launch::Project, byline),
        Scene::app("start-plan-parts", Launch::Creator, plan_parts),
        Scene::app("start-welcome", Launch::Creator, welcome),
        Scene::app("start-plan-offer", Launch::Creator, plan_offer),
        Scene::app("start-found", Launch::Project, found),
        Scene::app("start-reading", Launch::Project, found_reading),
    ]
}

/// An existing folder's interview, whose first message is the Project
/// Creator's: its byline under the page's heading.
fn byline(stage: &mut Stage) {
    setting_up(stage, fixtures::fresh_report());
    interview(stage, CreatorMode::ExistingProject);
    stage.emit(Event::MessageAdded {
        conversation: fixtures::conv(),
        message: message(
            Role::Agent,
            MessageContent::Question(fixtures::stack_question()),
            1,
        ),
    });
    stage.settle();
}

/// The Project Agent's conversation, open and empty.
fn agent_chat(stage: &mut Stage, messages: Vec<polywright_core::conversation::Message>) {
    stage.emit(Event::ConversationOpened {
        conversation: fixtures::conv(),
        messages,
        kind: ConversationKind::ProjectAgent,
    });
}

/// A project made a moment ago: the chat asks what it is.
fn welcome(stage: &mut Stage) {
    stage.drain_commands();
    stage.emit(Event::Setup(fixtures::ready_report()));
    stage.emit(Event::Found(Found::default()));
    agent_chat(stage, Vec::new());
    stage.settle();
}

/// A blank project the user has begun to describe: the offer to plan it
/// follows the conversation.
fn plan_offer(stage: &mut Stage) {
    stage.drain_commands();
    stage.emit(Event::Setup(fixtures::ready_report()));
    stage.emit(Event::Found(Found::default()));
    agent_chat(
        stage,
        vec![
            text(Role::User, BRIEF, 4),
            text(
                Role::Agent,
                "A planning app that works offline: a board for the roadmap and a list of \
                 plans would be a good start. Want either?",
                3,
            ),
        ],
    );
    stage.settle();
}

/// What a look through a game's folder found.
fn looked(reading: Reading) -> Found {
    let panel = |id: &str, title: &str, why: &str| Suggestion {
        id: id.to_string(),
        title: title.to_string(),
        why: why.to_string(),
        request: format!("Add a panel for this project: {title}. {why}"),
    };
    Found {
        headline: "This looks like a game project.".to_string(),
        facts: vec![
            "214 files in 31 folders".to_string(),
            "Uses git, Godot".to_string(),
            "12 Levels".to_string(),
        ],
        suggestions: vec![
            panel(
                "game/level-editor",
                "Level editor",
                "Lay out and edit the game's levels or maps.",
            ),
            panel(
                "game/sprite-and-asset-board",
                "Sprite and asset board",
                "Every sprite and asset, side by side.",
            ),
            panel(
                "game/run-and-build-buttons",
                "Run and build buttons",
                "A button for each of the game's build and run commands.",
            ),
        ],
        reading,
    }
}

/// A folder PolyWright never saw: what it found, and the panels worth
/// adding.
fn found(stage: &mut Stage) {
    stage.drain_commands();
    stage.emit(Event::Setup(fixtures::fresh_report()));
    stage.emit(Event::Found(looked(Reading::NotAsked)));
    agent_chat(stage, Vec::new());
    stage.settle();
}

/// The same folder while the explorer reads it.
fn found_reading(stage: &mut Stage) {
    stage.drain_commands();
    stage.emit(Event::Setup(fixtures::fresh_report()));
    stage.emit(Event::Found(looked(Reading::Reading)));
    agent_chat(stage, Vec::new());
    stage.settle();
}

/// The brief, as the user wrote it on the start page.
const BRIEF: &str = "A local-first planning app for small product teams. Roadmaps everyone can \
    edit offline, shared with a link.";

/// The interview so far: the brief and the Project Creator's first reply.
fn interview(stage: &mut Stage, kind: CreatorMode) {
    stage.drain_commands();
    stage.emit(Event::Setup(fixtures::fresh_report()));
    let messages = match kind {
        CreatorMode::NewProject => vec![
            text(Role::User, BRIEF, 4),
            text(
                Role::Agent,
                "Great — a planning app that works offline is a clear start. A couple of \
                 questions so the workspace fits how your teams plan.",
                3,
            ),
        ],
        CreatorMode::ExistingProject => vec![text(
            Role::Agent,
            "I read through **Northstar**. It’s a Tauri desktop app with a TypeScript front \
             end: plans live in `src/plans`, sync is stubbed out in `src-tauri/src/sync.rs`, \
             and there are a few Vitest suites. It has no CI yet.",
            2,
        )],
    };
    stage.emit(Event::ConversationOpened {
        conversation: fixtures::conv(),
        messages,
        kind: ConversationKind::Creator(kind),
    });
    stage.settle();
}

fn question(stage: &mut Stage) {
    interview(stage, CreatorMode::NewProject);
    stage.emit(Event::MessageAdded {
        conversation: fixtures::conv(),
        message: message(
            Role::Agent,
            MessageContent::Question(fixtures::stack_question()),
            1,
        ),
    });
    stage.settle();
}

/// The proposal the Project Creator ends the interview with.
fn proposal_question(new: bool) -> Question {
    let (title, effect, accept) = if new {
        (
            "Create",
            "This saves the project's configuration with the code, makes this folder a git \
             repository if it isn't one, and starts setting it up.",
            "Create it",
        )
    } else {
        (
            "Set up",
            "This saves PolyWright's configuration with your code, so its panels and \
             preferences travel with it. Nothing else in your project changes.",
            "Set it up",
        )
    };
    Question {
        id: QuestionId("q_proposal".to_string()),
        prompt: format!(
            "{title} \"Northstar\"?\n\nA local-first planning app for small product teams, \
             with roadmaps everyone can edit offline and share with a link.\n\nKind: desktop \
             app\nTools: Tauri, TypeScript, SQLite\nWhy: Offline editing is the heart of it, \
             so plans live in a local database and sync when a connection is there.\n\n{effect}"
        ),
        options: vec![
            QuestionOption {
                label: accept.to_string(),
                description: "Set the project up as proposed.".to_string(),
            },
            QuestionOption {
                label: "Change something".to_string(),
                description: "Tell the Project Creator what to change first.".to_string(),
            },
        ],
        recommended: None,
        allow_free_text: true,
        long_answer: false,
        door: Door::OneWay,
        category: DecisionCategory::Architecture,
        impact: Impact::High,
    }
}

fn propose(stage: &mut Stage, new: bool) {
    stage.emit(Event::MessageAdded {
        conversation: fixtures::conv(),
        message: text(
            Role::Agent,
            "Here’s what I’d set up. It keeps everything on the device first, so the app is \
             fast and works on a plane.",
            1,
        ),
    });
    stage.emit(Event::MessageAdded {
        conversation: fixtures::conv(),
        message: message(
            Role::Agent,
            MessageContent::Question(proposal_question(new)),
            1,
        ),
    });
    stage.settle();
}

/// The plan with its parts, while the project is planned beside the
/// Project Agent's conversation: the ticks, and the way to the other side.
fn plan_parts(stage: &mut Stage) {
    interview(stage, CreatorMode::NewProject);
    stage.emit(Event::Planning(true));
    let question = proposal_question(true);
    let agent = |id: &str, name: &str, purpose: &str| PlanAgent {
        id: id.to_string(),
        name: name.to_string(),
        purpose: purpose.to_string(),
    };
    stage.emit(Event::Plan(PlanParts {
        question: question.id.clone(),
        agents: vec![
            agent("roadmap-writer", "Roadmap Writer", "Drafts roadmap items."),
            agent("release-notes", "Release Notes", "Writes release notes."),
        ],
        starting_files: true,
        live_view: true,
    }));
    stage.emit(Event::MessageAdded {
        conversation: fixtures::conv(),
        message: message(Role::Agent, MessageContent::Question(question), 1),
    });
    stage.settle();
}

pub(super) fn proposal(stage: &mut Stage) {
    interview(stage, CreatorMode::NewProject);
    propose(stage, true);
}

fn change(stage: &mut Stage) {
    proposal(stage);
    stage.click("Change something");
}

pub(super) fn progress(stage: &mut Stage, steps: Vec<(CreationStep, StepState, Option<&str>)>) {
    for (step, state, detail) in steps {
        stage.emit(Event::CreationProgress(CreationProgress {
            step,
            state,
            detail: detail.map(str::to_string),
            retries: Vec::new(),
        }));
    }
    stage.settle();
}

fn generating(stage: &mut Stage) {
    proposal(stage);
    progress(
        stage,
        vec![
            (CreationStep::SaveConfig, StepState::Done, None),
            (
                CreationStep::Agents,
                StepState::Running,
                Some("2 of 6 made; still designing Sprite Artist, Composer"),
            ),
            (
                CreationStep::Scaffold,
                StepState::Running,
                Some("Installing packages"),
            ),
            (CreationStep::Panels, StepState::Pending, None),
        ],
    );
}

/// Generating, the scaffolder asking to run a long command: the permission
/// dialog over the progress rows.
fn permission(stage: &mut Stage) {
    generating(stage);
    let record = fixtures::task(
        "t_scaffold",
        "Set up Northstar",
        "scaffolder",
        polywright_core::TaskStatus::NeedsAttention {
            reason: "Waiting for approval to run a tool".to_string(),
        },
        1,
    );
    stage.emit(Event::TaskUpdated(Box::new(record)));
    let prompt = fixtures::shell_prompt(fixtures::SCAFFOLD_COMMAND);
    progress(
        stage,
        vec![(
            CreationStep::Scaffold,
            StepState::Running,
            Some(&format!(
                "Waiting for you: {}",
                prompt.lines().next().unwrap_or_default()
            )),
        )],
    );
    stage.emit(Event::TaskNeedsInput {
        task: polywright_core::TaskId("t_scaffold".to_string()),
        interaction: "i_scaffold".to_string(),
        prompt,
        door: Door::OneWay,
        options: fixtures::approval_options(),
        call: None,
    });
    stage.settle();
}

/// The same, the dialog set aside: the Set up row waits for the user's
/// OK, with Review to bring the request back.
fn waiting(stage: &mut Stage) {
    permission(stage);
    stage.click("Decide later");
}

fn failed(stage: &mut Stage) {
    generating(stage);
    progress(
        stage,
        vec![
            (
                CreationStep::Scaffold,
                StepState::Failed(
                    "Project setup stopped before the starting setup was made.".to_string(),
                ),
                Some("npm ERR! code ERESOLVE: unable to resolve dependency tree"),
            ),
            (
                CreationStep::Panels,
                StepState::Failed(
                    "The Project Agent couldn't make the starting panels. You can ask it for \
                     some any time."
                        .to_string(),
                ),
                Some("model call timed out after 120 s"),
            ),
        ],
    );
    // Two agents the setup could not make, each with its own Try again.
    stage.emit(Event::CreationProgress(CreationProgress {
        step: CreationStep::Agents,
        state: StepState::Failed(
            "2 of 6 agents could not be made: Composer (its design was refused 3 times: a \
             stage names models instead of a role), Sprite Artist (Leviath cancelled the agent \
             creator's run before it gave a design)."
                .to_string(),
        ),
        detail: Some("Composer: its design was refused 3 times".to_string()),
        retries: vec![
            polywright_core::worker::StepRetry {
                id: "composer".to_string(),
                name: "Composer".to_string(),
                awaiting: false,
            },
            polywright_core::worker::StepRetry {
                id: "sprite-artist".to_string(),
                name: "Sprite Artist".to_string(),
                awaiting: false,
            },
        ],
    }));
    stage.emit(Event::CreationFinished {
        made: Vec::new(),
        conversation: fixtures::conv(),
    });
    stage.settle();
}

/// The panel designer fanning out after the scaffold landed: the Panels
/// step building three panels in parallel, and the bar counting the designer
/// and its builders.
fn creation_panels(stage: &mut Stage) {
    proposal(stage);
    let mut designer = fixtures::task(
        "t_panels",
        "Design the starting panels",
        "panel_designer",
        polywright_core::TaskStatus::Running {
            stage: Some("build".to_string()),
        },
        1,
    );
    designer.sub_agents = 3;
    stage.emit(Event::TaskUpdated(Box::new(designer)));
    progress(
        stage,
        vec![
            (CreationStep::SaveConfig, StepState::Done, None),
            (CreationStep::Scaffold, StepState::Done, None),
            (
                CreationStep::Panels,
                StepState::Running,
                Some("Building 3 panels"),
            ),
        ],
    );
}

fn finished(stage: &mut Stage) {
    generating(stage);
    progress(
        stage,
        vec![
            (CreationStep::Scaffold, StepState::Done, None),
            (CreationStep::Panels, StepState::Done, Some("4 panels")),
        ],
    );
    stage.emit(Event::CreationFinished {
        made: Vec::new(),
        conversation: fixtures::conv(),
    });
    stage.settle();
}

/// A project opened again before its setting up was over (issue #250):
/// what was done, what is left, and the one action that carries it on.
fn paused(stage: &mut Stage) {
    common::answer(stage, Startup::default());
    resumed(stage, StepState::Pending);
    // Its panels had not started: they are withheld, and it pauses there.
    stage.emit(Event::CreationPaused(SetupPause::ReadBack));
    stage.settle();
}

/// A project opened again with its panel designer still running, and
/// opened past the card: when the designer ends, the review after it
/// waits, and the workspace says setting up is paused, with the action.
fn workspace_paused(stage: &mut Stage) {
    common::answer(stage, Startup::default());
    resumed(stage, StepState::Running);
    stage.click("Open the project");
    stage.emit(Event::CreationProgress(CreationProgress {
        step: CreationStep::Panels,
        state: StepState::Done,
        detail: Some("4 panels".to_string()),
        retries: Vec::new(),
    }));
    stage.emit(Event::CreationPaused(SetupPause::ReadBack));
    stage.settle();
}

/// What the Jobs step says while a starting setup whose copy was kept is
/// not in the project.
const JOBS_LANDABLE: &str = "Land the starting setup's kept copy from its task if you want it, \
    then continue setting up to work the commands out.";

/// A new project whose scaffolder failed in this session (issue #326):
/// setting up stops before the project's commands, says why, and offers
/// Continue setting up; the Jobs step says how it goes on.
fn paused_for_starting_setup(stage: &mut Stage) {
    generating(stage);
    progress(
        stage,
        vec![
            (CreationStep::Agents, StepState::Done, Some("6 agents")),
            (
                CreationStep::Scaffold,
                StepState::Failed(
                    "The project's starting setup wasn't all created. Ask the Project Agent \
                     what happened."
                        .to_string(),
                ),
                Some("failed"),
            ),
            (CreationStep::Jobs, StepState::Pending, Some(JOBS_LANDABLE)),
            (CreationStep::GapReview, StepState::Pending, None),
        ],
    );
    stage.emit(Event::CreationPaused(SetupPause::StartingSetup));
    stage.settle();
}

/// A new project whose starting setup could not land, opened past the
/// card while its agents were still being made: the workspace says
/// setting up is paused for its starting setup, with the action.
fn workspace_paused_for_starting_setup(stage: &mut Stage) {
    common::answer(stage, Startup::default());
    let landing = "The starting setup hasn't fully landed yet: PolyWright couldn't bring this \
                   task's changes into your project.";
    let steps = [
        (CreationStep::SaveConfig, StepState::Done, None),
        (
            CreationStep::Agents,
            StepState::Running,
            Some("4 of 6 made; still designing Composer, Sprite Artist"),
        ),
        (CreationStep::Scaffold, StepState::Done, Some(landing)),
        (CreationStep::Jobs, StepState::Pending, Some(JOBS_LANDABLE)),
        (CreationStep::Panels, StepState::Pending, None),
        (CreationStep::GapReview, StepState::Pending, None),
    ];
    stage.emit(Event::CreationResumed {
        mode: CreatorMode::NewProject,
        steps: steps
            .into_iter()
            .map(|(step, state, detail)| CreationProgress {
                step,
                state,
                detail: detail.map(str::to_string),
                retries: Vec::new(),
            })
            .collect(),
        finished: false,
        spend: Default::default(),
    });
    stage.settle();
    stage.click("Open the project");
    stage.emit(Event::CreationPaused(SetupPause::StartingSetup));
    stage.settle();
}

/// Setting up picked back up after PolyWright closed, its panels at
/// `panels`.
fn resumed(stage: &mut Stage, panels: StepState) {
    let steps = [
        (CreationStep::SaveConfig, StepState::Done, None),
        (CreationStep::Agents, StepState::Done, Some("6 agents")),
        (CreationStep::Scaffold, StepState::Done, None),
        (CreationStep::Jobs, StepState::Done, Some("5 jobs")),
        (CreationStep::Panels, panels, None),
        (CreationStep::GapReview, StepState::Pending, None),
    ];
    stage.emit(Event::CreationResumed {
        mode: CreatorMode::NewProject,
        steps: steps
            .into_iter()
            .map(|(step, state, detail)| CreationProgress {
                step,
                state,
                detail: detail.map(str::to_string),
                retries: Vec::new(),
            })
            .collect(),
        finished: false,
        spend: Default::default(),
    });
    stage.settle();
}

/// A folder without a configuration, the Project Creator reading it.
fn setting_up(stage: &mut Stage, report: polywright_core::setup::SetupReport) {
    common::answer(
        stage,
        Startup {
            report,
            config: None,
            ..Startup::default()
        },
    );
}

fn reading(stage: &mut Stage) {
    setting_up(stage, fixtures::fresh_report());
    stage.emit(Event::ConversationOpened {
        conversation: fixtures::conv(),
        messages: Vec::new(),
        kind: ConversationKind::Creator(CreatorMode::ExistingProject),
    });
    let turn = TurnId("turn_reading".to_string());
    stage.emit(Event::TurnStarted {
        conversation: fixtures::conv(),
        turn: turn.clone(),
    });
    stage.emit(Event::ThinkingDelta {
        conversation: fixtures::conv(),
        turn: turn.clone(),
        text: "Reading package.json and the Tauri configuration".to_string(),
    });
    stage.emit(Event::ReplyDelta {
        conversation: fixtures::conv(),
        turn,
        text: "Northstar is a Tauri desktop app with a TypeScript front end. Plans live in \
               `src/plans`, and sync is stubbed out so far."
            .to_string(),
    });
    stage.settle();
}

fn setup_proposal(stage: &mut Stage) {
    setting_up(stage, fixtures::fresh_report());
    interview(stage, CreatorMode::ExistingProject);
    propose(stage, false);
}

fn no_key(stage: &mut Stage) {
    let report = polywright_core::setup::SetupReport {
        project_state: false,
        ..fixtures::missing_report()
    };
    setting_up(stage, report);
}
