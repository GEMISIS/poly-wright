//! A job the user asked for in the conversation (issue #336): its approval
//! waits in the conversation, drawn as its panel draws it, answered with
//! the panel's own command, and gone once the worker closes it, wherever
//! it was answered.

use polywright_core::conversation::Role as Who;
use polywright_core::worker::{HostedPanel, PanelCommand, PanelEvent, RunAsk, RunVerdict};
use polywright_core::{Command, ConversationId, Event};
use polywright_testkit::tracing_guard;

use super::conversation::rig_with;
use crate::screens::project::panels::{ALWAYS_ALLOW, DENY, RUN_ONCE};
use crate::tests::fixtures::text;
use crate::views::job_approval::runs_on;

/// The run `run` of "Run the game" on the Play panel, in `category`,
/// asked for in the conversation `asked_in` (none for a press).
fn game(run: u64, category: &str, asked_in: Option<&str>) -> RunAsk {
    RunAsk {
        run,
        command: "command/game".to_owned(),
        title: "Run the game".to_owned(),
        argv: vec!["godot".to_owned(), "--path".to_owned(), ".".to_owned()],
        before: Vec::new(),
        cwd: Some("game".to_owned()),
        env: Default::default(),
        timeout_s: None,
        scripts: Vec::new(),
        category: category.to_owned(),
        can_remember: category == "run",
        asked_in: asked_in.map(|id| ConversationId(id.to_owned())),
        panel_title: "Play".to_owned(),
    }
}

fn play() -> HostedPanel {
    HostedPanel {
        id: "play".to_owned(),
        title: "Play".to_owned(),
        spec: None,
        errors: Vec::new(),
        saved: None,
        can_update: false,
    }
}

#[test]
fn a_job_asked_for_in_the_chat_is_approved_there_and_closes_with_its_panel() {
    let _trace = tracing_guard();
    let mut rig = rig_with(vec![text(Who::User, "Run the game.")]);
    rig.emit(Event::Panel(PanelEvent::Listed(vec![play()])));
    // A press's approval is the panel's alone.
    rig.emit(Event::Panel(PanelEvent::Approval {
        panel: "play".to_owned(),
        ask: RunAsk {
            title: "Pressed".to_owned(),
            ..game(1, "run", None)
        },
    }));
    // So is one asked for in another conversation.
    rig.emit(Event::Panel(PanelEvent::Approval {
        panel: "play".to_owned(),
        ask: RunAsk {
            title: "Elsewhere".to_owned(),
            ..game(9, "run", Some("conv_2"))
        },
    }));
    rig.emit(Event::Panel(PanelEvent::Approval {
        panel: "play".to_owned(),
        ask: game(2, "run", Some("conv_1")),
    }));
    rig.harness.run();
    rig.commands();
    assert!(!rig.has_label("Run “Pressed”?"));
    assert!(!rig.has_label("Run “Elsewhere”?"));
    assert!(rig.has_label("Run “Run the game”?"));
    assert!(rig.has_label("godot --path ."));
    assert!(rig.has_label("in game"));
    assert!(rig.has_label(&runs_on("Play")));
    assert!(rig.has_label(
        "Always allow lets its button on the Play panel run it without asking. Asked for here, \
         it asks each time."
    ));
    rig.click(&format!("{RUN_ONCE} Run the game"));
    assert_eq!(
        rig.commands(),
        [Command::Panel(PanelCommand::Approve {
            panel: "play".to_owned(),
            run: 2,
            verdict: RunVerdict::Once,
        })]
    );
    // Closed by the worker, it goes from the conversation.
    rig.emit(Event::Panel(PanelEvent::ApprovalClosed {
        panel: "play".to_owned(),
        run: 2,
    }));
    rig.harness.run();
    assert!(!rig.has_label("Run “Run the game”?"));

    // A one-way job can't be always allowed; answered on its panel, its
    // card here goes too.
    rig.emit(Event::Panel(PanelEvent::Approval {
        panel: "play".to_owned(),
        ask: game(3, "external", Some("conv_1")),
    }));
    rig.harness.run();
    assert!(rig.has_label("external"));
    assert_eq!(rig.label_count(&format!("{ALWAYS_ALLOW} Run the game")), 0);
    assert!(!rig.has_label_containing("Always allow lets"));
    rig.click(&format!("{DENY} Run the game"));
    assert_eq!(
        rig.commands(),
        [Command::Panel(PanelCommand::Approve {
            panel: "play".to_owned(),
            run: 3,
            verdict: RunVerdict::Deny,
        })]
    );
    rig.emit(Event::Panel(PanelEvent::ApprovalClosed {
        panel: "play".to_owned(),
        run: 3,
    }));
    rig.harness.run();
    assert!(!rig.has_label("Run “Run the game”?"));
    // A panel gone takes its approvals from the conversation too.
    rig.emit(Event::Panel(PanelEvent::Approval {
        panel: "gone".to_owned(),
        ask: game(4, "run", Some("conv_1")),
    }));
    rig.harness.run();
    assert!(rig.has_label("Run “Run the game”?"));
    rig.emit(Event::Panel(PanelEvent::Listed(vec![play()])));
    rig.harness.run();
    assert!(!rig.has_label("Run “Run the game”?"));
}
