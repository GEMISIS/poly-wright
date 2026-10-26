//! pipeui panels in the project window: listed in the nav and the View
//! menu, drawn natively, their events, approvals, problems, pictures, web
//! surfaces and UI state going back to the worker as commands.

use std::sync::Arc;

use eframe::egui;
use egui_kittest::kittest::{NodeT, Queryable};
use pipeui_core::diag::Report;
use pipeui_core::driver::DriverEvent;
use pipeui_core::engine::{NodeState, RunId, Update};
use pipeui_core::host::CommandCategory;
use pipeui_core::payload::{Payload, Signal};
use pipeui_core::wellknown::EVENT;
use polywright_core::worker::{DecodedImage, ImageSource, PipeCommand, PipePanel, PipeVerdict};
use polywright_core::workspace::WorkspaceManifest;
use polywright_core::{Command, Event};
use polywright_testkit::tracing_guard;
use serde_json::json;

use super::{Rig, Setup};
use crate::model::pipe::tests::{compiled, panel, problem, request};
use crate::screens::project::pipe::host::{
    ALLOW, ALWAYS_ALLOW, DENY, DONT_ALLOW, RUN_ONCE, placeholder_note, wants,
};
use crate::screens::project::pipe::{BROKEN, CANCEL, NOTHING_RAN, ON_ITS_OWN, PIPELINE};
use crate::tests::fixtures::{TODO_VIEW, view};
use crate::views::Page;

/// The test panel's element tree.
fn tree() -> serde_json::Value {
    json!({"kind": "column", "children": [
        {"kind": "button", "id": "run", "label": "Run tests"},
        {"kind": "text_input", "id": "name", "label": "Name"},
        {"kind": "image", "id": "logo", "src": "logo.png", "alt": "Logo", "height": 40},
        {"kind": "image", "id": "bytes", "alt": "Bytes", "height": 40},
        {"kind": "video", "id": "clip", "src": "clip.mp4", "height": 120},
        {"kind": "sparkle", "id": "odd"}
    ]})
}

/// The test panel, compiled.
fn tests_panel() -> PipePanel {
    panel("tests", Some(compiled(tree())))
}

/// A loaded rig, with or without a web host, showing `panels`, on the
/// first.
fn rig_with(web: bool, panels: Vec<PipePanel>) -> Rig {
    rig_in(
        Setup {
            web,
            ..Setup::default()
        },
        panels,
    )
}

/// A loaded rig as `setup` says, made tall, showing `panels`, on the
/// first.
fn rig_in(setup: Setup, panels: Vec<PipePanel>) -> Rig {
    let mut rig = Setup {
        size: eframe::egui::vec2(1280.0, 1400.0),
        ..setup
    }
    .build()
    .loaded();
    let first = panels[0].title.clone();
    rig.emit(Event::PipePanels(panels));
    rig.harness.run();
    rig.click(crate::screens::project::drawer::CLOSE);
    rig.show(&first);
    rig
}

/// The commands sent since the last call that were pipeui's.
fn pipe_commands(rig: &Rig) -> Vec<PipeCommand> {
    rig.commands()
        .into_iter()
        .filter_map(|command| match command {
            Command::Pipe(command) => Some(command),
            _ => None,
        })
        .collect()
}

/// Let `secs` of frames pass.
fn wait(rig: &mut Rig, secs: f32) {
    let steps = (secs / 0.25).ceil() as usize;
    for _ in 0..steps {
        rig.harness.step();
    }
}

#[test]
fn a_panel_that_acts_on_its_own_says_so_above_itself() {
    let _trace = tracing_guard();
    let mut rig = rig_with(false, vec![tests_panel()]);
    assert!(!rig.has_label(ON_ITS_OWN));
    // A try the engine stopped.
    let mut report = Report::new();
    let stopped = "This panel tried to set off \"Run\" (jest.run) on its own";
    report.error(pipeui_core::Diagnostic::new(
        pipeui_core::Code::NotByUser,
        "/commands/jest",
        stopped,
    ));
    rig.emit(Event::Pipe(DriverEvent::Diagnostics {
        panel: "tests".to_owned(),
        report,
    }));
    rig.harness.run();
    assert!(rig.has_label(ON_ITS_OWN));
    // A saved panel with a pipe the check refuses for it.
    let mut saved = panel("saved", Some(compiled(tree())));
    saved.report.warnings = vec![pipeui_core::Diagnostic::new(
        pipeui_core::Code::NotByUser,
        "/pipes/0",
        "open.item would set off \"Make\" (make.dispatch) on its own",
    )];
    let mut rig = rig_with(false, vec![saved]);
    assert!(rig.has_label(ON_ITS_OWN));
    rig.click(PIPELINE);
    assert!(rig.has_label("open.item would set off \"Make\" (make.dispatch) on its own"));
}

#[test]
fn a_panel_is_listed_drawn_and_its_events_go_to_the_worker() {
    let _trace = tracing_guard();
    let mut rig = rig_with(false, vec![tests_panel()]);
    assert_eq!(
        rig.project_screen().ui_state.page,
        Page::Panel("tests".to_owned())
    );
    let sent = pipe_commands(&rig);
    assert!(
        sent.contains(&PipeCommand::Visible {
            panel: "tests".to_owned(),
            visible: true
        }),
        "{sent:?}"
    );
    assert!(sent.iter().any(|command| matches!(
        command,
        PipeCommand::DecodeImage { key, source: ImageSource::File(file), .. }
            if key == "path:logo.png" && file == "logo.png"
    )));
    assert!(rig.has_label(&placeholder_note("video")));
    assert!(rig.has_label(&pipeui_egui::host::unknown_note("sparkle")));
    assert!(rig.has_label(NOTHING_RAN) || rig.has_label(PIPELINE));
    rig.click("Run tests");
    let sent = pipe_commands(&rig);
    assert!(
        sent.iter().any(|command| matches!(
            command,
            PipeCommand::Element { panel, event } if panel == "tests" && event.node == "run"
                && event.port == "click"
        )),
        "{sent:?}"
    );
    rig.show("History");
    assert!(pipe_commands(&rig).contains(&PipeCommand::Visible {
        panel: "tests".to_owned(),
        visible: false
    }));
}

#[test]
fn pictures_are_decoded_by_the_worker() {
    let _trace = tracing_guard();
    let mut rig = rig_with(false, vec![tests_panel()]);
    pipe_commands(&rig);
    let png = Payload::new(
        pipeui_core::Mime::parse("image/png").expect("a mime"),
        Arc::from(&b"not really a png"[..]),
    );
    rig.emit(Event::Pipe(DriverEvent::Updates {
        panel: "tests".to_owned(),
        updates: vec![Update::Port {
            node: "bytes".to_owned(),
            port: "src".to_owned(),
            signal: Signal::Value(png.clone()),
        }],
    }));
    rig.harness.run();
    let key = format!("hash:{}", png.hash());
    let sent = pipe_commands(&rig);
    assert!(
        sent.contains(&PipeCommand::DecodeImage {
            panel: "tests".to_owned(),
            key: key.clone(),
            source: ImageSource::Bytes(png),
        }),
        "{sent:?}"
    );
    let image = |width, rgba: &[u8]| DecodedImage {
        width,
        height: 1,
        rgba: Arc::from(rgba),
    };
    let arrive = |key: &str, image| Event::PipeImage {
        panel: "tests".to_owned(),
        key: key.to_owned(),
        image,
    };
    rig.emit(arrive("path:logo.png", Ok(image(1, &[1, 2, 3, 4]))));
    rig.emit(arrive(&key, Ok(image(2, &[1, 2, 3, 4]))));
    rig.emit(arrive("path:unasked.png", Err("no".to_owned())));
    rig.emit(Event::PipeImage {
        panel: "elsewhere".to_owned(),
        key: "k".to_owned(),
        image: Err("no".to_owned()),
    });
    rig.harness.run();
    let views = &rig.project_screen().pipes.views;
    assert!(views.contains_key("tests"));
    // A changed file is asked for again.
    rig.emit(Event::PipeFilesChanged {
        paths: vec!["logo.png".to_owned()],
    });
    rig.harness.run();
    assert!(pipe_commands(&rig).iter().any(|command| matches!(
        command,
        PipeCommand::DecodeImage { key, .. } if key == "path:logo.png"
    )));
}

#[test]
fn a_command_asks_inline_and_the_answer_goes_back() {
    let _trace = tracing_guard();
    let mut rig = rig_with(false, vec![tests_panel()]);
    pipe_commands(&rig);
    let ask = |run, category| {
        Event::Pipe(DriverEvent::Approval {
            panel: "tests".to_owned(),
            request: request(run, category),
        })
    };
    rig.emit(ask(1, CommandCategory::Check));
    rig.harness.run();
    assert!(rig.has_label("Run \u{201c}Tests\u{201d}?"));
    assert!(rig.has_label("npm test"));
    let name = |label: &str| format!("{label}: Tests in tests");
    rig.click(&name(ALWAYS_ALLOW));
    assert_eq!(
        pipe_commands(&rig),
        [PipeCommand::Approve {
            panel: "tests".to_owned(),
            run: RunId(1),
            verdict: PipeVerdict::Always,
        }]
    );
    rig.emit(Event::Pipe(DriverEvent::ApprovalClosed {
        panel: "tests".to_owned(),
        run: RunId(1),
    }));
    rig.emit(ask(2, CommandCategory::External));
    rig.harness.run();
    assert_eq!(
        rig.label_count(&name(ALWAYS_ALLOW)),
        0,
        "a one-way command can't be remembered"
    );
    assert!(rig.has_label_containing("asks every time"));
    rig.click(&name(DENY));
    rig.emit(Event::Pipe(DriverEvent::ApprovalClosed {
        panel: "tests".to_owned(),
        run: RunId(2),
    }));
    rig.emit(ask(3, CommandCategory::Make));
    rig.harness.run();
    rig.click(&name(RUN_ONCE));
    let sent = pipe_commands(&rig);
    let verdicts: Vec<PipeVerdict> = sent
        .iter()
        .filter_map(|command| match command {
            PipeCommand::Approve { verdict, .. } => Some(*verdict),
            _ => None,
        })
        .collect();
    assert_eq!(verdicts, [PipeVerdict::Deny, PipeVerdict::Once], "{sent:?}");
}

#[test]
fn a_broken_panel_shows_its_problems_and_asks_the_agent_to_fix_them() {
    let _trace = tracing_guard();
    let mut broken = panel("broken", None);
    broken.report.errors = vec![problem("/commands/jest/argv", "argv is empty")];
    broken.report.warnings = vec![problem("/ui/children/0", "too wide")];
    broken.accepted = false;
    let mut rig = rig_with(false, vec![broken]);
    assert!(rig.has_label(BROKEN));
    assert!(rig.has_label("argv is empty"));
    assert!(rig.has_label("proposed"));
    pipe_commands(&rig);
    rig.click(&format!("{} 1", pipeui_egui::ASK_FIX));
    let sent = pipe_commands(&rig);
    assert!(
        sent.iter().any(|command| matches!(
            command,
            PipeCommand::AskFix { panel, node, .. } if panel == "broken" && node == "jest"
        )),
        "{sent:?}"
    );
    assert!(rig.project_screen().ui_state.drawer_open);
}

#[test]
fn the_pipeline_drawer_lists_each_node_and_cancels_a_run() {
    let _trace = tracing_guard();
    let mut rig = rig_with(false, vec![tests_panel()]);
    let states = [
        ("a-idle", NodeState::Idle),
        ("b-waiting", NodeState::Waiting),
        ("c-asking", NodeState::AwaitingApproval(RunId(2))),
        ("jest", NodeState::Running(RunId(3))),
        ("e-ok", NodeState::Ok),
        ("f-failed", NodeState::Failed("exit 1".to_owned())),
        ("g-off", NodeState::Disabled),
        ("h-orphan", NodeState::Orphaned),
    ];
    let updates = states
        .iter()
        .map(|(node, state)| Update::State {
            node: (*node).to_owned(),
            state: state.clone(),
        })
        .collect();
    rig.emit(Event::Pipe(DriverEvent::Updates {
        panel: "tests".to_owned(),
        updates,
    }));
    let mut report = Report::new();
    report.warnings = vec![problem("/sources/src", "watches nothing")];
    rig.emit(Event::Pipe(DriverEvent::Diagnostics {
        panel: "tests".to_owned(),
        report,
    }));
    rig.harness.run();
    rig.click(PIPELINE);
    for text in [
        "running",
        "failed: exit 1",
        "its file is gone",
        "watches nothing",
    ] {
        assert!(rig.has_label(text), "{text}");
    }
    pipe_commands(&rig);
    rig.click(&format!("{CANCEL} jest"));
    rig.click(&format!("{} 1", pipeui_egui::ASK_FIX));
    let sent = pipe_commands(&rig);
    assert!(sent.contains(&PipeCommand::Cancel {
        panel: "tests".to_owned(),
        run: RunId(3)
    }));
    assert!(sent.iter().any(|command| matches!(
        command,
        PipeCommand::AskFix { node, .. } if node == "src"
    )));
}

#[test]
fn ui_state_is_saved_once_it_settles_and_when_the_panel_leaves() {
    let _trace = tracing_guard();
    let mut restored = tests_panel();
    restored.ui_state = Some(json!({"elements": {"name": {"draft": "Ada"}}}));
    let mut rig = rig_with(false, vec![restored]);
    pipe_commands(&rig);
    rig.type_into(egui::accesskit::Role::TextInput, "Name", " L");
    assert!(
        !pipe_commands(&rig)
            .iter()
            .any(|command| matches!(command, PipeCommand::SaveUiState { .. })),
        "not before it settles"
    );
    wait(&mut rig, 0.6);
    let saved: Vec<serde_json::Value> = pipe_commands(&rig)
        .into_iter()
        .filter_map(|command| match command {
            PipeCommand::SaveUiState { state, .. } => Some(state),
            _ => None,
        })
        .collect();
    assert_eq!(
        saved,
        [json!({"elements": {"name": {"draft": "Ada L"}}})],
        "{saved:?}"
    );
    rig.type_into(egui::accesskit::Role::TextInput, "Name", "!");
    rig.show("History");
    let sent = pipe_commands(&rig);
    assert!(
        sent.iter()
            .any(|command| matches!(command, PipeCommand::SaveUiState { .. })),
        "saved as it leaves: {sent:?}"
    );
}

#[test]
fn a_changed_panel_reloads_and_a_gone_one_goes() {
    let _trace = tracing_guard();
    let mut rig = rig_with(false, vec![tests_panel(), panel("other", None)]);
    let changed = panel(
        "tests",
        Some(compiled(
            json!({"kind": "button", "id": "go", "label": "Go"}),
        )),
    );
    rig.emit(Event::PipePanels(vec![
        changed.clone(),
        panel("other", None),
    ]));
    rig.harness.run();
    assert!(rig.has_label("Go"));
    rig.emit(Event::PipePanels(vec![changed]));
    rig.harness.run();
    assert!(rig.has_label("Go"), "the same document stays");
    rig.emit(Event::PipePanels(Vec::new()));
    rig.harness.run();
    assert!(rig.project_screen().pipes.views.is_empty());
}

#[test]
fn a_listed_pipeui_panel_shows_once_in_the_nav_in_workspace_order() {
    let _trace = tracing_guard();
    let mut rig = Setup::default().build().loaded();
    rig.emit(Event::Workspace(WorkspaceManifest {
        views: vec![
            view("todos", "Todos", TODO_VIEW, true),
            view("tests", "Tests", TODO_VIEW, true),
        ],
    }));
    let extra = panel("extra", Some(compiled(tree())));
    rig.emit(Event::PipePanels(vec![tests_panel(), extra]));
    rig.harness.run();
    let tab = |label: &str| {
        rig.harness
            .query_all_by_label(label)
            .any(|node| node.accesskit_node().role() == egui::accesskit::Role::Tab)
    };
    assert!(tab("Tests") && tab("Todos"));
    assert!(!tab("Panel tests"), "the workspace's row is the panel's");
    assert!(tab("Panel extra"), "one the workspace has not listed yet");
    let items: Vec<String> = rig
        .project_screen()
        .panel_items()
        .into_iter()
        .map(|item| item.title)
        .collect();
    assert_eq!(items, ["Todos", "Tests", "Panel extra"]);
}

#[test]
fn the_compact_nav_keeps_every_page_and_panel_as_an_icon() {
    let _trace = tracing_guard();
    let mut rig = Setup::default().build().loaded();
    rig.emit(Event::Workspace(WorkspaceManifest {
        views: vec![
            view("todos", "Todos", TODO_VIEW, true),
            view("tests", "Tests", TODO_VIEW, true),
        ],
    }));
    let extra = panel("extra", Some(compiled(tree())));
    rig.emit(Event::PipePanels(vec![tests_panel(), extra]));
    rig.harness.run();
    rig.click(crate::screens::project::drawer::CLOSE);
    rig.click("Toggle compact navigation");
    rig.harness.run();
    let icons = |rig: &Rig| {
        rig.harness
            .query_all_by_role(egui::accesskit::Role::Tab)
            .count()
    };
    // Four pages, two panels, one more pipeui panel, and the plus.
    assert_eq!(icons(&rig), 8);
    for index in 0..8 {
        rig.harness
            .query_all_by_role(egui::accesskit::Role::Tab)
            .nth(index)
            .expect("an icon")
            .click_accesskit();
        rig.harness.run();
    }
    assert!(rig.project_screen().ui_state.drawer_open, "the plus asks");
}

#[test]
fn a_page_with_the_keyboard_takes_it_from_the_window() {
    let _trace = tracing_guard();
    let mut rig = rig_with(true, vec![tests_panel()]);
    rig.click("Name");
    rig.harness.run();
    assert!(rig.harness.ctx.egui_wants_keyboard_input());
    rig.web.focus(Some("tests:page"));
    rig.harness.run();
    assert!(!rig.harness.ctx.egui_wants_keyboard_input());
}

#[test]
fn a_web_surface_is_placed_by_the_host_fed_and_heard() {
    let _trace = tracing_guard();
    let mut rig = rig_with(true, vec![tests_panel()]);
    let frame = rig.web.last_pipe();
    assert_eq!(frame.surfaces.len(), 1);
    assert_eq!(frame.surfaces[0].page.key, "tests:clip");
    assert!(matches!(
        frame.surfaces[0].placement,
        pipeui_web::Placement::Show(_)
    ));
    rig.web.take_delivered();
    let event = || {
        let mime = pipeui_core::Mime::parse(EVENT).expect("a mime");
        Payload::json_as(mime, &json!({"type": "play"}))
    };
    rig.emit(Event::Pipe(DriverEvent::Updates {
        panel: "tests".to_owned(),
        updates: vec![
            Update::Port {
                node: "clip".to_owned(),
                port: "play".to_owned(),
                signal: Signal::Event(event()),
            },
            Update::Port {
                node: "clip".to_owned(),
                port: "refused".to_owned(),
                signal: Signal::Event(event()),
            },
        ],
    }));
    rig.harness.run();
    let delivered: Vec<String> = rig
        .web
        .take_delivered()
        .into_iter()
        .map(|(key, port, _)| format!("{key}.{port}"))
        .collect();
    assert_eq!(delivered, ["tests:clip.play", "tests:clip.refused"]);
    rig.web
        .emitting
        .try_lock()
        .expect("emitting")
        .push(pipeui_web::Emitted {
            key: "tests:clip".to_owned(),
            port: "time".to_owned(),
            signal: Signal::Value(Payload::json(&json!(3))),
        });
    pipe_commands(&rig);
    rig.harness.step();
    rig.harness.run();
    let sent = pipe_commands(&rig);
    assert!(
        sent.iter().any(|command| matches!(
            command,
            PipeCommand::Element { event, .. } if event.node == "clip" && event.port == "time"
        )),
        "{sent:?}"
    );
    rig.emit(Event::PipeFilesChanged {
        paths: vec!["site/a.css".to_owned()],
    });
    *rig.web.wake.try_lock().expect("wake") = Some(0.05);
    rig.harness.run();
    assert_eq!(
        rig.web.files.try_lock().expect("files").last().cloned(),
        Some(vec!["site/a.css".to_owned()])
    );
    assert!(rig.repaint_delay().as_secs_f64() <= 0.05);
    rig.web.fail(&["tests:clip"], "no webview");
    rig.harness.run();
    rig.harness.run();
    assert!(rig.has_label("no webview"));
}

#[test]
fn a_panel_s_notification_shows_once_as_a_desktop_notification_or_a_toast() {
    let _trace = tracing_guard();
    let mut rig = rig_with(false, vec![tests_panel()]);
    rig.harness.state_mut().prefs.notify = true;
    rig.set_focused(false);
    let notify = |title: &str| {
        Event::Pipe(DriverEvent::Notify {
            panel: "tests".to_owned(),
            node: "done".to_owned(),
            title: title.to_owned(),
            body: "All 12".to_owned(),
        })
    };
    rig.emit(notify("Tests passed"));
    rig.harness.run();
    let shown = rig.notes.shown();
    assert!(
        shown.iter().any(|note| note.title == "Tests passed"),
        "{shown:?}"
    );
    assert!(!rig.has_label("Tests passed"), "not in the window too");
    rig.set_focused(true);
    rig.emit(notify("Tests ran"));
    rig.harness.run();
    assert!(rig.has_label("Tests ran"), "a toast in the window");
    let shown = rig.notes.shown();
    assert!(
        !shown.iter().any(|note| note.title == "Tests ran"),
        "{shown:?}"
    );
}

#[test]
fn edge_cases_of_drawing_a_panel() {
    let _trace = tracing_guard();
    let odd = compiled(json!({"kind": "column", "children": [
        {"kind": "button", "id": "run", "label": "Run tests"},
        {"kind": "webview", "id": "bad"},
        {"kind": "graph", "id": "piped"}
    ]}));
    let mut local = panel("odd", Some(odd));
    local.storage = polywright_core::panel::PanelStorage::Local;
    local.accepted = false;
    let mut hinted = panel("hinted", None);
    let mut issue = problem("/sinks/save", "writes nowhere");
    issue.hint = Some("Name a file".to_owned());
    hinted.report.errors = vec![issue];
    let mut rig = rig_in(
        Setup {
            theme: egui::Theme::Light,
            ..Setup::default()
        },
        vec![local, hinted],
    );
    let key = super::ROOT.to_owned();
    let mut origins = std::collections::BTreeMap::new();
    origins.insert("https://a.example".to_owned(), true);
    origins.insert("https://b.example".to_owned(), false);
    rig.harness
        .state_mut()
        .prefs
        .project(&key)
        .web_origins
        .insert("odd".to_owned(), origins);
    assert!(
        rig.nav_value("Panel odd").contains("roposed"),
        "{}",
        rig.nav_value("Panel odd")
    );
    assert!(
        rig.has_label_containing("needs src"),
        "the webview's own problem"
    );
    rig.emit(Event::Pipe(DriverEvent::Updates {
        panel: "odd".to_owned(),
        updates: vec![
            Update::Port {
                node: "piped".to_owned(),
                port: "value".to_owned(),
                signal: Signal::Value(Payload::text("flowchart LR\n  x[Xeno] --> y[Yon]")),
            },
            Update::Issue {
                node: "run".to_owned(),
                issue: Some(problem("/ui/children/0", "run is lonely")),
            },
        ],
    }));
    rig.emit(Event::Pipe(DriverEvent::Updates {
        panel: "nowhere".to_owned(),
        updates: Vec::new(),
    }));
    rig.harness.run();
    assert!(rig.has_label_containing("Xeno"));
    pipe_commands(&rig);
    rig.click(pipeui_egui::ASK_FIX);
    assert!(pipe_commands(&rig).iter().any(|command| matches!(
        command,
        PipeCommand::AskFix { node, .. } if node == "run"
    )));
    rig.click(PIPELINE);
    assert!(rig.has_label(NOTHING_RAN));
    rig.show("Panel hinted");
    assert!(rig.has_label("writes nowhere"));
}

#[test]
fn a_panel_filling_the_page_is_not_scrolled() {
    let _trace = tracing_guard();
    let site = compiled(json!({"kind": "webview", "id": "site",
        "serve": {"dir": "site", "page": "index.html", "live": true}, "fill": true}));
    let rig = rig_with(true, vec![panel("site", Some(site))]);
    let frame = rig.web.last_pipe();
    assert_eq!(frame.surfaces.len(), 1);
    assert!(matches!(
        frame.surfaces[0].placement,
        pipeui_web::Placement::Show(_)
    ));
}

#[test]
fn a_pipeui_panel_is_removed_from_its_nav_menu() {
    let _trace = tracing_guard();
    let mut rig = rig_with(false, vec![tests_panel()]);
    rig.commands();
    rig.harness
        .query_all_by_label("Panel tests")
        .find(|node| node.accesskit_node().role() == egui::accesskit::Role::Tab)
        .expect("a nav row")
        .click_secondary();
    rig.harness.step();
    rig.harness.step();
    rig.click("Remove panel");
    rig.click("Remove panel");
    assert!(
        rig.commands()
            .contains(&Command::RemoveView("tests".to_owned()))
    );
}

#[test]
fn ui_state_changed_back_before_it_settles_is_not_saved() {
    let _trace = tracing_guard();
    let mut restored = tests_panel();
    restored.ui_state = Some(json!({"elements": {"name": {"draft": "Ada"}}}));
    let mut rig = rig_in(
        Setup {
            step_dt: 0.05,
            ..Setup::default()
        },
        vec![restored],
    );
    pipe_commands(&rig);
    let field = || egui::accesskit::Role::TextInput;
    rig.harness.get_by_role_and_label(field(), "Name").focus();
    rig.harness.key_press(egui::Key::End);
    rig.type_into(field(), "Name", "x");
    rig.harness.key_press(egui::Key::Backspace);
    for _ in 0..20 {
        rig.harness.step();
    }
    assert!(
        !pipe_commands(&rig)
            .iter()
            .any(|command| matches!(command, PipeCommand::SaveUiState { .. })),
        "back as it was"
    );
    rig.type_into(field(), "Name", "y");
    rig.show("History");
    assert!(
        pipe_commands(&rig)
            .iter()
            .any(|command| matches!(command, PipeCommand::SaveUiState { .. })),
        "saved as it leaves"
    );
}

#[test]
fn what_a_panel_opens_is_opened_or_toasted() {
    let _trace = tracing_guard();
    let mut rig = rig_with(false, vec![tests_panel(), panel("todos", None)]);
    rig.set_focused(true);
    let open = |rig: &mut Rig, request: serde_json::Value| {
        rig.emit(Event::Pipe(DriverEvent::Open {
            panel: "tests".to_owned(),
            node: "go".to_owned(),
            request: serde_json::from_value(request).expect("a request"),
        }));
        rig.harness.run();
    };
    open(&mut rig, json!({"target": "panel", "id": "todos"}));
    assert_eq!(
        rig.project_screen().ui_state.page,
        Page::Panel("todos".to_owned())
    );
    open(&mut rig, json!({"target": "task", "id": "t-gone"}));
    assert!(rig.has_label(&crate::screens::project::open::missing("task", "t-gone")));
}

#[test]
fn a_web_surface_asks_before_it_reaches_the_network() {
    let _trace = tracing_guard();
    let map = compiled(
        json!({"kind": "webview", "id": "map", "src": "web/index.html",
        "note": "a custom map", "height": 300,
        "capabilities": {"network": ["https://tiles.example.com", "https://ads.example.com", 7]}}),
    );
    let mut rig = rig_with(true, vec![panel("map", Some(map))]);
    assert!(rig.has_label(&wants("https://tiles.example.com")));
    assert!(rig.web.last_pipe().surfaces.is_empty(), "nothing loads yet");
    rig.click(ALLOW);
    rig.harness.run();
    assert!(rig.has_label(&wants("https://ads.example.com")));
    rig.click(DONT_ALLOW);
    rig.harness.run();
    let key = rig.project_screen().project.root.display().to_string();
    let decided = rig.harness.state_mut().prefs.project(&key).web_origins["map"].clone();
    assert_eq!(decided.get("https://tiles.example.com"), Some(&true));
    assert_eq!(decided.get("https://ads.example.com"), Some(&false));
    let frame = rig.web.last_pipe();
    assert_eq!(frame.surfaces.len(), 1, "it loads once both are decided");
    assert_eq!(
        frame.surfaces[0].page.network,
        ["https://tiles.example.com"]
    );
}

#[test]
fn a_page_s_problems_show_on_its_element_until_it_reloads() {
    let _trace = tracing_guard();
    let tree = compiled(json!({"kind": "column", "children": [
        {"kind": "button", "id": "run", "label": "Run"},
        {"kind": "webview", "id": "tree", "src": "web/index.html",
         "note": "a file tree", "height": 300}
    ]}));
    let mut rig = rig_with(
        true,
        vec![panel("files", Some(tree)), panel("broken", None)],
    );
    // A view known for a panel that has no view (it doesn't compile).
    crate::web::state(&rig.harness.ctx, |web| {
        let mut page = web.known[0].clone();
        page.panel = "broken".to_owned();
        page.page.key = "broken:tree".to_owned();
        web.known.push(page);
    });
    let report = |rig: &mut Rig, key: &str, texts: &[&str]| {
        let mut problems = pipeui_web::PageProblems {
            key: key.to_owned(),
            ..Default::default()
        };
        for text in texts {
            problems.add(pipeui_web::PageProblem::new(
                pipeui_web::ProblemKind::Error,
                text,
            ));
        }
        rig.web
            .problems
            .try_lock()
            .expect("problems")
            .push(problems);
        rig.harness.run();
    };
    let shown = "The page reported an uncaught error: x is not defined";
    report(&mut rig, "files:tree", &["x is not defined"]);
    report(&mut rig, "files:gone", &["not a known view"]);
    report(&mut rig, "broken:tree", &["a panel with no view"]);
    assert!(rig.has_label(shown));
    pipe_commands(&rig);
    rig.click(pipeui_egui::ASK_FIX);
    let asked = pipe_commands(&rig)
        .into_iter()
        .find_map(|command| match command {
            PipeCommand::AskFix {
                node, diagnostic, ..
            } => Some((node, diagnostic)),
            _ => None,
        });
    let (node, diagnostic) = asked.expect("asked the agent");
    assert_eq!(
        (node.as_str(), diagnostic.pointer.as_str()),
        ("tree", "/ui/children/1")
    );
    // A reload clears it; an issue the driver set on another element stays.
    rig.emit(Event::Pipe(DriverEvent::Updates {
        panel: "files".to_owned(),
        updates: vec![Update::Issue {
            node: "run".to_owned(),
            issue: Some(problem("/ui/children/0", "run is lonely")),
        }],
    }));
    rig.harness.run();
    report(&mut rig, "files:tree", &[]);
    assert!(!rig.has_label(shown));
    report(&mut rig, "files:tree", &[]);
    assert!(rig.has_label("run is lonely"));
}

#[test]
fn a_window_on_the_start_page_forgets_the_project_s_views() {
    let _trace = tracing_guard();
    let mut rig = Setup {
        config: super::LaunchConfig {
            project: None,
            ..super::config()
        },
        web: true,
        ..Setup::default()
    }
    .build();
    crate::web::state(&rig.harness.ctx, |web| {
        web.root = Some(std::path::PathBuf::from("/old"));
    });
    rig.harness.run();
    assert!(crate::web::state(&rig.harness.ctx, |web| web
        .root
        .is_none()));
}
