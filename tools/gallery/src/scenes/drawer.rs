//! The Project Agent drawer: the empty chat with and without a model, a
//! long conversation, panel-scoped messages, a streaming turn, questions,
//! assumptions, task cards in each state, and the Tasks tab.

use eframe::egui::accesskit::Role as A11y;
use egui_kittest::kittest::Queryable;
use polywright_core::conversation::{Answer, Message, MessageContent, Role};
use polywright_core::decision::Door;
use polywright_core::worker::{PanelEvent, RunAsk};
use polywright_core::{DecisionId, Event, TaskId, TaskStatus, TurnId};

use super::common::{self, Startup};
use super::{Launch, Scene};
use crate::fixtures::{self, text};
use crate::stage::Stage;

/// The drawer's scenes.
pub fn scenes() -> Vec<Scene> {
    vec![
        Scene::app("drawer-chat", Launch::Project, chat),
        Scene::app("drawer-long", Launch::Project, long),
        Scene::app("drawer-panel", Launch::Project, panel),
        Scene::app("drawer-empty", Launch::Project, empty),
        Scene::app("drawer-setup", Launch::Project, setup),
        Scene::app("drawer-thinking", Launch::Project, thinking),
        Scene::app("drawer-reasoning", Launch::Project, reasoning),
        Scene::app("drawer-question", Launch::Project, question),
        Scene::app(
            "drawer-question-selected",
            Launch::Project,
            question_selected,
        ),
        Scene::app(
            "drawer-question-answered",
            Launch::Project,
            question_answered,
        ),
        Scene::app("drawer-assumption", Launch::Project, assumption),
        Scene::app("drawer-task-running", Launch::Project, task_running),
        Scene::app("drawer-task-approval", Launch::Project, task_approval),
        Scene::app("drawer-task-done", Launch::Project, task_done),
        Scene::app("drawer-change-approval", Launch::Project, change_approval),
        Scene::app("drawer-change-done", Launch::Project, change_done),
        Scene::app("drawer-tasks", Launch::Project, tasks),
        Scene::app("drawer-task-detail", Launch::Project, task_detail),
        Scene::app("drawer-tasks-empty", Launch::Project, tasks_empty),
        Scene::app("drawer-tasks-running", Launch::Project, tasks_running),
        Scene::app("drawer-tasks-needs-you", Launch::Project, tasks_needs_you),
        Scene::app("chat-task-started", Launch::Project, chat_task_started),
        Scene::app("taskcard-stop-confirm", Launch::Project, stop_confirm),
        Scene::app("taskcard-tell", Launch::Project, tell),
        Scene::app("drawer-job-approval", Launch::Project, job_approval),
    ]
}

/// The quick-add task's start in the conversation.
fn task_started(minutes_ago: u64) -> Message {
    fixtures::message(
        Role::System,
        MessageContent::TaskStarted {
            task: TaskId("t1".to_string()),
            specialist: "coder".to_string(),
            title: "Add the quick-add bar".to_string(),
        },
        minutes_ago,
    )
}

/// The opening of the Northstar conversation.
fn opening() -> Vec<Message> {
    vec![
        text(
            Role::User,
            "Add a keyboard-first quick-add bar to the roadmap.",
            12,
        ),
        text(
            Role::Agent,
            "Good idea. I read `src/roadmap/` and the store. Before I hand this to a \
             specialist, one decision matters.",
            11,
        ),
    ]
}

/// A conversation with messages, a question, an assumption and a running
/// task.
pub fn conversation() -> Startup {
    let mut messages = opening();
    messages.extend([
        fixtures::message(
            Role::Agent,
            MessageContent::Question(fixtures::stack_question()),
            11,
        ),
        fixtures::message(
            Role::Agent,
            MessageContent::Assumption {
                decision: DecisionId("d3".to_string()),
                text: "Quarters are named Q1–Q4.".to_string(),
            },
            10,
        ),
        task_started(9),
    ]);
    let mut running = fixtures::task(
        "t1",
        "Add the quick-add bar",
        "coder",
        TaskStatus::Running {
            stage: Some("Writing QuickAdd.tsx".to_string()),
        },
        9,
    );
    running.sub_agents = 2;
    Startup {
        messages,
        tasks: vec![running],
        decisions: fixtures::decisions(),
        workspace: fixtures::workspace(),
        ..Startup::default()
    }
}

fn chat(stage: &mut Stage) {
    common::answer(stage, conversation());
}

/// The agent's long, structured reply.
const PLAN: &str = "## How the quick-add bar fits\n\
The roadmap reads goals from `useRoadmap`, so the bar only needs to call \
`addGoal`. Here is the plan:\n\n\
1. Add a `QuickAdd` input above the quarters.\n\
2. Focus it with **N**, and add the goal on Enter.\n\
3. Keep the store's per-tick batching, so typing never lags.\n\n\
### The store change\n\
```ts\nexport const addGoal = (title: string) =>\n  set((s) => ({ goals: [...s.goals, goal(title)] }));\n\
export const addGoalInTheCurrentQuarterWithoutLeavingTheKeyboard = (title: string, quarter: Quarter) => addGoal(title, quarter);\n```\n\
Nothing else in the store changes. See [the store notes](https://northstar.dev/store) \
for why writes are batched.\n\n\
- Two-way door: easy to remove later\n\
- About 40 lines across two files";

fn long(stage: &mut Stage) {
    let mut messages = opening();
    messages.extend([
        text(Role::User, "Walk me through the plan first.", 8),
        text(Role::Agent, PLAN, 7),
        text(Role::User, "Looks right. Go ahead.", 6),
        text(
            Role::Agent,
            "Handing it to the coder now. You’ll review every change before it lands.",
            6,
        ),
    ]);
    common::answer(
        stage,
        Startup {
            messages,
            workspace: fixtures::workspace(),
            ..Startup::default()
        },
    );
}

fn panel(stage: &mut Stage) {
    let mut asked = text(Role::User, "Which goals are at risk this quarter?", 5);
    asked.panel = Some("roadmap".to_string());
    let mut follow = text(
        Role::User,
        "Can the sync model handle two people editing one plan?",
        3,
    );
    follow.panel = Some("architecture".to_string());
    let messages = vec![
        asked,
        text(
            Role::Agent,
            "Two goals are at risk: **Share a plan with a link** has no owner, and \
             **Keyboard-first quick add** is waiting on a decision.",
            5,
        ),
        follow,
        text(
            Role::Agent,
            "Yes. Edits merge per field with CRDTs, so two people can change one plan \
             offline and both edits survive.",
            2,
        ),
    ];
    common::answer(
        stage,
        Startup {
            messages,
            workspace: fixtures::workspace(),
            ..Startup::default()
        },
    );
}

fn empty(stage: &mut Stage) {
    common::answer(
        stage,
        Startup {
            workspace: fixtures::workspace(),
            ..Startup::default()
        },
    );
}

fn setup(stage: &mut Stage) {
    common::answer(
        stage,
        Startup {
            report: fixtures::missing_report(),
            workspace: fixtures::workspace(),
            ..Startup::default()
        },
    );
}

/// Start a turn that has thought a little and begun its reply.
fn turn(stage: &mut Stage) {
    let turn = TurnId("turn_1".to_string());
    stage.emit(Event::TurnStarted {
        conversation: fixtures::conv(),
        turn: turn.clone(),
    });
    stage.emit(Event::ThinkingDelta {
        conversation: fixtures::conv(),
        turn: turn.clone(),
        text: "Reading the roadmap store.\nChecking how the store batches writes before \
               proposing a sync model."
            .to_string(),
    });
    stage.emit(Event::ReplyDelta {
        conversation: fixtures::conv(),
        turn,
        text: "Here’s what I found in `store.ts`: writes are batched per tick, so".to_string(),
    });
    stage.settle();
}

fn thinking(stage: &mut Stage) {
    common::answer(
        stage,
        Startup {
            messages: opening(),
            workspace: fixtures::workspace(),
            ..Startup::default()
        },
    );
    turn(stage);
}

fn reasoning(stage: &mut Stage) {
    thinking(stage);
    stage.click("Conversation actions");
    stage.click("Show reasoning");
}

/// The conversation ending on the sync question.
fn asking() -> Startup {
    let mut messages = opening();
    messages.push(fixtures::message(
        Role::Agent,
        MessageContent::Question(fixtures::stack_question()),
        11,
    ));
    Startup {
        messages,
        workspace: fixtures::workspace(),
        ..Startup::default()
    }
}

fn question(stage: &mut Stage) {
    common::answer(stage, asking());
}

fn question_selected(stage: &mut Stage) {
    common::answer(stage, asking());
    stage.click("Local-first with CRDTs");
}

fn question_answered(stage: &mut Stage) {
    let mut startup = asking();
    startup.messages.extend([
        fixtures::message(
            Role::User,
            MessageContent::Answer {
                question: fixtures::stack_question().id,
                answer: Answer::Option(0),
            },
            10,
        ),
        text(
            Role::Agent,
            "Local-first it is. I’ll keep plans in a CRDT document per team, so edits \
             merge without a server.",
            10,
        ),
    ]);
    common::answer(stage, startup);
}

fn assumption(stage: &mut Stage) {
    let mut messages = opening();
    messages.push(fixtures::message(
        Role::Agent,
        MessageContent::Assumption {
            decision: DecisionId("d3".to_string()),
            text: "Quarters are named Q1–Q4.".to_string(),
        },
        10,
    ));
    common::answer(
        stage,
        Startup {
            messages,
            decisions: fixtures::decisions(),
            workspace: fixtures::workspace(),
            ..Startup::default()
        },
    );
    stage.click("Change");
    type_into(stage, "Correction", "Name them by month: Jan–Mar, Apr–Jun…");
}

/// Type `text` into the field named `name`.
fn type_into(stage: &mut Stage, name: &str, text: &str) {
    let field = stage.harness.get_by_role_and_label(A11y::TextInput, name);
    field.focus();
    field.type_text(text);
    stage.settle();
}

/// The conversation ending on the quick-add task, whose record is `record`.
fn with_task(stage: &mut Stage, record: polywright_core::task::TaskRecord) {
    let mut messages = opening();
    messages.push(text(
        Role::Agent,
        "I’ve handed the quick-add bar to the coder.",
        9,
    ));
    messages.push(task_started(9));
    common::answer(
        stage,
        Startup {
            messages,
            tasks: vec![record],
            workspace: fixtures::workspace(),
            ..Startup::default()
        },
    );
}

fn task_running(stage: &mut Stage) {
    let mut record = fixtures::task(
        "t1",
        "Add the quick-add bar",
        "coder",
        TaskStatus::Running {
            stage: Some("Writing QuickAdd.tsx".to_string()),
        },
        9,
    );
    record.sub_agents = 2;
    with_task(stage, record);
}

fn task_approval(stage: &mut Stage) {
    let record = fixtures::task(
        "t1",
        "Add the quick-add bar",
        "coder",
        TaskStatus::NeedsAttention {
            reason: "Wants to add a dependency".to_string(),
        },
        9,
    );
    with_task(stage, record);
    stage.emit(Event::TaskNeedsInput {
        task: TaskId("t1".to_string()),
        interaction: "i1".to_string(),
        prompt: "Add the `hotkeys-js` package so N focuses the quick-add bar?".to_string(),
        door: Door::OneWay,
        options: Vec::new(),
        call: None,
    });
    stage.settle();
    // The request opens the permission dialog; set aside, it waits here.
    stage.click("Decide later");
}

fn task_done(stage: &mut Stage) {
    let mut messages = opening();
    messages.push(task_started(9));
    let record = fixtures::finished_task("t1", "Add the quick-add bar", 9);
    let summary = record
        .result
        .as_ref()
        .map(|result| result.summary.clone())
        .unwrap_or_default();
    messages.push(fixtures::message(
        Role::System,
        MessageContent::TaskFinished {
            task: TaskId("t1".to_string()),
            status: TaskStatus::Succeeded,
            summary,
            details: None,
        },
        2,
    ));
    common::answer(
        stage,
        Startup {
            messages,
            tasks: vec![record],
            workspace: fixtures::workspace(),
            ..Startup::default()
        },
    );
}

/// The ask for a change to an animated part's sheet.
const OUTLINE: &str = "Add a dark outline to the otter mascot's wave.";

/// The question asked before the otter's wave is changed: what it
/// redraws, each picture paid for.
fn change_approval(stage: &mut Stage) {
    use polywright_core::QuestionId;
    use polywright_core::conversation::{Question, QuestionOption};
    use polywright_core::decision::{DecisionCategory, Impact};
    let option = |label: &str, description: &str| QuestionOption {
        label: label.to_string(),
        description: description.to_string(),
    };
    let question = Question {
        id: QuestionId("q_change".to_string()),
        prompt: format!(
            "Run the mascot-animator specialist on \"Outline the otter's wave\"?\n\n{OUTLINE}\n\n\
             This change redraws 9 pictures, each paid for: its key pose, then each of the 8 \
             frames it changes."
        ),
        options: vec![
            option(
                "Run it",
                "Start it now in its own copy of the project; its changes land when it \
                 finishes, and you can undo them in History.",
            ),
            option(
                "Not now",
                "Don't run it; tell the Project Agent what to do instead.",
            ),
        ],
        recommended: Some(0),
        allow_free_text: false,
        long_answer: false,
        door: Door::TwoWay,
        category: DecisionCategory::Code,
        impact: Impact::High,
    };
    let messages = vec![
        text(Role::User, OUTLINE, 6),
        fixtures::message(Role::Agent, MessageContent::Question(question), 5),
    ];
    common::answer(
        stage,
        Startup {
            messages,
            workspace: fixtures::workspace(),
            ..Startup::default()
        },
    );
}

/// The card of a change to the otter's wave that left one frame as it was.
fn change_done(stage: &mut Stage) {
    let mut record = fixtures::finished_task("t1", "Outline the otter's wave", 5);
    record.specialist = "mascot-animator".to_string();
    let summary = "Redrew the key pose and the wave frames with a dark outline.\n\nChanged \
                   mascot/otter's wave: 7 of the 8 frames redrawn with the change, with the \
                   index. Not redrawn, so as they were: wave frame 6."
        .to_string();
    if let Some(result) = record.result.as_mut() {
        result.summary.clone_from(&summary);
    }
    let finished = MessageContent::TaskFinished {
        task: TaskId("t1".to_string()),
        status: TaskStatus::Succeeded,
        summary,
        details: None,
    };
    let messages = vec![
        text(Role::User, OUTLINE, 6),
        fixtures::message(Role::System, finished, 1),
    ];
    common::answer(
        stage,
        Startup {
            messages,
            tasks: vec![record],
            workspace: fixtures::workspace(),
            ..Startup::default()
        },
    );
}

/// Tasks in every group.
fn many_tasks() -> Startup {
    let mut tests = fixtures::task(
        "t2",
        "Write sync conflict tests",
        "tester",
        TaskStatus::Running {
            stage: Some("Running the merge suite".to_string()),
        },
        5,
    );
    tests.sub_agents = 3;
    let waiting = fixtures::task(
        "t3",
        "Share a plan with a link",
        "coder",
        TaskStatus::NeedsAttention {
            reason: "Wants to add a dependency".to_string(),
        },
        3,
    );
    let mut constrained = fixtures::task(
        "t4",
        "Investigate slow startup",
        "investigator",
        TaskStatus::Running { stage: None },
        2,
    );
    constrained.instructions =
        "Find out why Northstar takes four seconds to open a large plan.".to_string();
    Startup {
        tasks: vec![
            fixtures::finished_task("t1", "Add the quick-add bar", 30),
            tests,
            waiting,
            constrained,
        ],
        ..conversation()
    }
}

fn tasks(stage: &mut Stage) {
    common::answer(stage, many_tasks());
    stage.click("Tasks, 1 needs you");
}

fn task_detail(stage: &mut Stage) {
    let mut startup = many_tasks();
    if let Some(record) = startup.tasks.get_mut(1) {
        record.constraints = vec![
            "Use the existing test runner".to_string(),
            "Don’t change the store’s public API".to_string(),
        ];
    }
    common::answer(stage, startup);
    stage.click("Tasks, 1 needs you");
    stage.click("Write sync conflict tests");
}

/// The conversation with a second task running beside the quick-add bar:
/// the Tasks tab notes "2 running" beside a quiet pulsing dot.
fn tasks_running(stage: &mut Stage) {
    let mut startup = conversation();
    startup.tasks.push(fixtures::task(
        "t2",
        "Write sync conflict tests",
        "tester",
        TaskStatus::Running {
            stage: Some("Running the merge suite".to_string()),
        },
        4,
    ));
    common::answer(stage, startup);
}

/// The quick-add task waits for an approval: the Tasks tab says "1 needs
/// you" in the warning tone.
fn tasks_needs_you(stage: &mut Stage) {
    task_approval(stage);
}

/// The preview task, as the owner's example started it.
fn preview_started(minutes_ago: u64) -> Message {
    fixtures::message(
        Role::System,
        MessageContent::TaskStarted {
            task: TaskId("t5".to_string()),
            specialist: "panel_designer".to_string(),
            title: "App preview panel".to_string(),
        },
        minutes_ago,
    )
}

/// The deploy task the user asked for while the preview was running.
fn deploy_started(minutes_ago: u64) -> Message {
    fixtures::message(
        Role::System,
        MessageContent::TaskStarted {
            task: TaskId("t6".to_string()),
            specialist: "panel_designer".to_string(),
            title: "AWS deploy panel".to_string(),
        },
        minutes_ago,
    )
}

/// The agent starts a task and says so; the user keeps talking while it
/// runs, and gets an answer, and a second task, at once.
fn chat_task_started(stage: &mut Stage) {
    let messages = vec![
        text(
            Role::User,
            "Make a panel that previews the app while I work.",
            6,
        ),
        text(
            Role::Agent,
            "Started a task for that: the panel designer is building an **App preview** panel \
             that runs `npm run dev` and shows the page. I’ll keep you posted here, and you can \
             keep going meanwhile.",
            6,
        ),
        preview_started(6),
        text(
            Role::User,
            "Make a panel that lets me deploy to an AWS account.",
            2,
        ),
        text(
            Role::Agent,
            "That’s separate from the preview, so it can run alongside it. I started an **AWS \
             deploy** panel too; it won’t touch your AWS credentials without asking you first.",
            1,
        ),
        deploy_started(1),
    ];
    let preview = fixtures::task(
        "t5",
        "App preview panel",
        "panel_designer",
        TaskStatus::Running {
            stage: Some("Building the panel".to_string()),
        },
        6,
    );
    let deploy = fixtures::task(
        "t6",
        "AWS deploy panel",
        "panel_designer",
        TaskStatus::Running {
            stage: Some("Planning".to_string()),
        },
        1,
    );
    common::answer(
        stage,
        Startup {
            messages,
            tasks: vec![preview, deploy],
            workspace: fixtures::workspace(),
            ..Startup::default()
        },
    );
}

/// A running task's Stop, asking first.
fn stop_confirm(stage: &mut Stage) {
    task_running(stage);
    stage.click("Stop Add the quick-add bar");
}

/// A running task told one thing already, and being told another from its
/// card's menu.
fn tell(stage: &mut Stage) {
    task_running(stage);
    stage.emit(Event::TaskMessaged {
        task: TaskId("t1".to_string()),
        text: "Skip the end-to-end tests for now".to_string(),
        delivery: polywright_core::MessageDelivery::Delivered,
    });
    stage.settle();
    stage.click("Actions for Add the quick-add bar");
    stage.click("Tell this task…");
    stage.type_into(
        A11y::TextInput,
        "Tell this task",
        "Put the bar above the quarters",
    );
}

/// A job the user asked for in the conversation, waiting for their
/// approval there: the release checklist's build, which runs as that
/// panel's run.
fn job_approval(stage: &mut Stage) {
    let mut messages = opening();
    messages.extend([
        text(Role::User, "Build the release.", 2),
        text(
            Role::Agent,
            "Starting the release build. It waits for your approval below, and its output \
             shows on the Release checklist panel.",
            2,
        ),
    ]);
    common::answer(
        stage,
        Startup {
            messages,
            workspace: fixtures::workspace(),
            ..Startup::default()
        },
    );
    stage.emit(Event::Panel(PanelEvent::Approval {
        panel: "release".to_string(),
        ask: RunAsk {
            run: 3,
            command: "command/release-build".to_string(),
            title: "Build the release".to_string(),
            argv: ["npm", "run", "build", "--", "--mode", "production"]
                .map(str::to_string)
                .to_vec(),
            before: vec![vec!["npm".to_string(), "ci".to_string()]],
            cwd: Some("app".to_string()),
            env: Default::default(),
            timeout_s: Some(900),
            scripts: Vec::new(),
            category: "make".to_string(),
            can_remember: true,
            asked_in: Some(fixtures::conv()),
            panel_title: "Release checklist".to_string(),
        },
    }));
    stage.settle();
}

fn tasks_empty(stage: &mut Stage) {
    common::answer(
        stage,
        Startup {
            workspace: fixtures::workspace(),
            ..Startup::default()
        },
    );
    stage.click("Tasks");
}
