//! Landing: a finished task's card once its changes landed, while the
//! conflict resolver settles a file, and once the user stopped it; the
//! conflict sheet, the one time a person decides; and a long plain error
//! banner that wraps under its icon.

use polywright_core::conversation::{Message, MessageContent, Role};
use polywright_core::task::{OpenConflict, TaskDisposition, TaskRecord};
use polywright_core::worker::{NoticeLevel, with_details};
use polywright_core::{Event, TaskId, TaskStatus};

use super::common::{self, Startup};
use super::{Launch, Scene};
use crate::fixtures;
use crate::stage::Stage;

/// The landing scenes.
pub fn scenes() -> Vec<Scene> {
    vec![
        Scene::app("taskcard-landed", Launch::Project, landed),
        Scene::app("taskcard-resolving", Launch::Project, resolving),
        Scene::app("taskcard-stopped", Launch::Project, stopped),
        Scene::app("conflict-sheet", Launch::Project, sheet),
        Scene::app("banner-error-multiline", Launch::Project, banner),
    ]
}

/// The task the scenes follow.
const TITLE: &str = "Fix app preview panel path";

/// What the user asked for, what the agent said, and the result, for the
/// task titled `title`: `TITLE` or the conflict sheet's.
fn script(title: &str) -> [&'static str; 3] {
    match title {
        TITLE => [
            "The app preview panel shows a blank page. Can you fix its path?",
            "It points at the old build folder. I’ve handed the fix to the coder.",
            "Pointed the preview at dist/index.html and kept the old path as a fallback.",
        ],
        _ => [
            "Can the header have a search field, and stay put when I scroll?",
            "I’ve handed that to the coder.",
            "Made the header sticky, with a search field that filters the roadmap.",
        ],
    }
}

/// The conversation that handed the task titled `title` to the coder, and
/// its result when it has one.
fn messages(title: &str, finished: Option<TaskStatus>) -> Vec<Message> {
    let task = TaskId("t1".to_string());
    let [asked, said, summary] = script(title);
    let mut messages = vec![
        fixtures::text(Role::User, asked, 14),
        fixtures::text(Role::Agent, said, 13),
        fixtures::message(
            Role::System,
            MessageContent::TaskStarted {
                task: task.clone(),
                specialist: "coder".to_string(),
                title: title.to_string(),
            },
            13,
        ),
    ];
    if let Some(status) = finished {
        // A stopped task has nothing to say for itself.
        let summary = match status {
            TaskStatus::Cancelled => "",
            _ => summary,
        };
        messages.push(fixtures::message(
            Role::System,
            MessageContent::TaskFinished {
                task,
                status,
                summary: summary.to_string(),
                details: None,
            },
            2,
        ));
    }
    messages
}

/// The project window with the conversation and `record`, the drawer open.
fn card(stage: &mut Stage, record: TaskRecord, finished: Option<TaskStatus>) {
    common::answer(
        stage,
        Startup {
            messages: messages(&record.title, finished),
            tasks: vec![record],
            workspace: fixtures::workspace(),
            ..Startup::default()
        },
    );
}

/// `record` as `TITLE`, with its summary.
fn titled(mut record: TaskRecord) -> TaskRecord {
    record.title = TITLE.to_string();
    if let Some(result) = record.result.as_mut() {
        result.summary =
            "Pointed the preview at dist/index.html and kept the old path as a fallback."
                .to_string();
    }
    record
}

fn landed(stage: &mut Stage) {
    let record = titled(fixtures::landed_task(
        "t1",
        TITLE,
        14,
        &[
            ".polywright/panels/app-preview/preview.html",
            "docs/preview.md",
            "vite.config.ts",
        ],
    ));
    card(stage, record, Some(TaskStatus::Succeeded));
}

/// The file both tasks added, as the owner hit it.
const PREVIEW: &str = ".polywright/panels/app-preview/preview.html";

fn resolving(stage: &mut Stage) {
    let record = titled(fixtures::conflicted_task(
        "t1",
        TITLE,
        14,
        TaskDisposition::Resolving,
        vec![fixtures::open_conflict(PREVIEW, None)],
    ));
    card(stage, record, Some(TaskStatus::Succeeded));
}

fn stopped(stage: &mut Stage) {
    let mut record = fixtures::task("t1", TITLE, "coder", TaskStatus::Cancelled, 14);
    record.disposition = TaskDisposition::Discarded;
    card(stage, record, Some(TaskStatus::Cancelled));
}

/// The conflict sheet on App.tsx, with Compare open.
fn sheet(stage: &mut Stage) {
    let conflict = OpenConflict {
        unresolved: Some(
            "You made the header compact; the task made it sticky with a search field. Each \
             removes what the other needs, so it’s your call."
                .to_string(),
        ),
        ..fixtures::open_conflict("src/App.tsx", None)
    };
    let mut record = titled(fixtures::conflicted_task(
        "t1",
        "Add search to the header",
        14,
        TaskDisposition::NeedsYou,
        vec![conflict],
    ));
    record.title = "Add search to the header".to_string();
    card(stage, record, Some(TaskStatus::Succeeded));
    stage.click("Decide");
    stage.click("Compare");
    stage.settle();
}

/// A long error at the top of the page, with its details open.
fn banner(stage: &mut Stage) {
    common::answer(
        stage,
        Startup {
            workspace: fixtures::workspace(),
            tasks: vec![titled(fixtures::finished_task("t1", TITLE, 14))],
            ..Startup::default()
        },
    );
    stage.click("Close the Project Agent");
    stage.click("Roadmap");
    let text = with_details(
        "“Fix app preview panel path” couldn’t land: PolyWright couldn’t write its files into \
         your project, because the panels folder is read-only. Nothing in your project changed, \
         and the task’s work is kept, so you can try again from History once the folder can be \
         written to.",
        "couldn't write .polywright/panels/app-preview/preview.html: Permission denied (os \
         error 13)",
    );
    stage.emit(Event::Notice {
        level: NoticeLevel::Error,
        text,
    });
    stage.settle();
    stage.click("Details");
}
