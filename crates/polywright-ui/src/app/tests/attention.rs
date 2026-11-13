//! Bringing the window forward for an agent's request: once per new
//! request, only while the window is in the background or minimized, and
//! never while the user lets agents run commands without asking.

use eframe::egui::{UserAttentionType, ViewportCommand, ViewportId};
use polywright_core::decision::Door;
use polywright_core::setup::SetupReport;
use polywright_core::{Event, TaskId};
use polywright_testkit::tracing_guard;

use super::{Rig, Setup, startup_commands, summary};
use crate::tests::fixtures::ready_report;

/// The workspace, its setup saying `run_without_asking`.
fn workspace(run_without_asking: bool) -> Rig {
    let mut rig = Setup::default().build();
    assert_eq!(rig.commands(), startup_commands(false));
    rig.answer_startup(
        SetupReport {
            run_without_asking,
            ..ready_report()
        },
        Vec::new(),
    );
    rig.emit(Event::SummaryLoaded(Ok(summary(Vec::new(), false))));
    rig.harness.run();
    rig
}

/// Say whether the window is focused and minimized, as the platform does.
fn window(rig: &mut Rig, focused: bool, minimized: bool) {
    let input = rig.harness.input_mut();
    let viewport = input.viewports.entry(ViewportId::ROOT).or_default();
    viewport.focused = Some(focused);
    viewport.minimized = Some(minimized);
}

/// Send request `interaction` from task `t1`, draw one frame, and return
/// the window commands that frame sent about attention.
fn request(rig: &mut Rig, interaction: &str) -> Vec<ViewportCommand> {
    rig.emit(Event::TaskNeedsInput {
        task: TaskId("t1".to_string()),
        interaction: interaction.to_string(),
        prompt: "Allow tool call: `shell`?\nshell: npm test".to_string(),
        door: Door::OneWay,
        options: Vec::new(),
        call: None,
    });
    rig.harness.step();
    let commands = attention(rig);
    rig.harness.run();
    commands
}

/// The commands of the last frame that bring the window forward.
fn attention(rig: &Rig) -> Vec<ViewportCommand> {
    rig.harness.output().viewport_output[&ViewportId::ROOT]
        .commands
        .iter()
        .filter(|command| {
            matches!(
                command,
                ViewportCommand::Minimized(_)
                    | ViewportCommand::Focus
                    | ViewportCommand::RequestUserAttention(_)
            )
        })
        .cloned()
        .collect()
}

fn forward() -> Vec<ViewportCommand> {
    vec![
        ViewportCommand::Minimized(false),
        ViewportCommand::Focus,
        ViewportCommand::RequestUserAttention(UserAttentionType::Critical),
    ]
}

#[test]
fn a_new_request_brings_a_background_window_forward_once() {
    let _trace = tracing_guard();
    let mut rig = workspace(false);
    window(&mut rig, false, false);
    assert_eq!(request(&mut rig, "i1"), forward());
    // Not again for the same request, nor on later frames.
    assert!(request(&mut rig, "i1").is_empty());
    rig.harness.step();
    assert!(attention(&rig).is_empty());
    // A minimized window comes back for a new one.
    window(&mut rig, false, true);
    assert_eq!(request(&mut rig, "i2"), forward());
}

#[test]
fn a_window_the_user_is_looking_at_is_left_alone() {
    let _trace = tracing_guard();
    let mut rig = workspace(false);
    window(&mut rig, true, false);
    assert!(request(&mut rig, "i1").is_empty());
    // A platform that does not say is left alone too.
    let mut rig = workspace(false);
    let viewport = rig
        .harness
        .input_mut()
        .viewports
        .entry(ViewportId::ROOT)
        .or_default();
    viewport.focused = None;
    viewport.minimized = None;
    assert!(request(&mut rig, "i1").is_empty());
}

#[test]
fn nothing_comes_forward_while_agents_run_without_asking() {
    let _trace = tracing_guard();
    let mut rig = workspace(true);
    window(&mut rig, false, true);
    assert!(request(&mut rig, "i1").is_empty());
    // Turned off, requests bring it forward again.
    rig.emit(Event::Setup(ready_report()));
    rig.harness.run();
    assert_eq!(request(&mut rig, "i2"), forward());
}
