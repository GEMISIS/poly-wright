//! The project's own configuration, panel management, and messages asked
//! from a panel.

use polywright_core::conversation::MessageContent;
use polywright_core::decision::{AutonomyLevel, Preferences};
use polywright_core::manifest::{MANIFEST_SCHEMA, ProjectManifest};
use polywright_core::store::{StateStore, TranscriptRecord};
use polywright_core::workspace::{ViewSpec, WorkspaceManifest};
use polywright_core::{Command, Event, Subject};
use serde_json::json;

use super::support::*;
use crate::service::{MAX_TITLE_CHARS, TITLE_BLANK, TITLE_TOO_LONG};
use crate::setup::{NAME_REQUIRED, SET_UP_FIRST};

fn config(h: &mut Harness) -> Option<ProjectManifest> {
    match h.next("the project config", &|e| {
        matches!(e, Event::ProjectConfig(_))
    }) {
        Event::ProjectConfig(config) => config,
        other => unreachable!("{other:?}"),
    }
}

fn workspace(h: &mut Harness) -> WorkspaceManifest {
    match h.next("the workspace", &|e| matches!(e, Event::Workspace(_))) {
        Event::Workspace(workspace) => workspace,
        other => unreachable!("{other:?}"),
    }
}

fn panel(id: &str, data: serde_json::Value) -> ViewSpec {
    ViewSpec {
        id: id.to_string(),
        title: format!("{id} panel"),
        description: format!("About {id}"),
        a2ui: json!({"components": [], "data": data}),
        accepted: true,
        storage: Default::default(),
        error: None,
    }
}

fn ids(workspace: &WorkspaceManifest) -> Vec<&str> {
    workspace
        .views
        .iter()
        .map(|view| view.id.as_str())
        .collect()
}

#[test]
fn the_project_config_is_read_from_the_manifest() {
    let mut h = Rig::new(Vec::new()).start();
    h.send(Command::LoadProjectConfig);
    assert_eq!(config(&mut h), Some(ProjectManifest::named("demo")));
    h.rig.store.fail.set("load_manifest");
    h.send(Command::LoadProjectConfig);
    assert!(
        h.notice()
            .starts_with("Could not read this project's settings: ")
    );
    h.stop();
}

#[test]
fn a_project_without_state_has_no_config_and_cannot_save_one() {
    let mut h = Rig::new(Vec::new()).without_state().start();
    h.send(Command::LoadProjectConfig);
    assert_eq!(config(&mut h), None);
    h.send(Command::SaveProjectConfig(ProjectManifest::named("demo")));
    assert_eq!(h.refused(&Subject::Settings), SET_UP_FIRST);
    h.sync();
    assert_eq!(h.count(&|e| matches!(e, Event::Setup(_))), 0);
    assert_eq!(h.rig.store.inner.load_manifest().unwrap(), None);
    h.stop();
}

#[test]
fn saving_the_config_trims_it_and_reports_the_setup_again() {
    let mut h = Rig::new(Vec::new()).start();
    let messy = ProjectManifest {
        schema: MANIFEST_SCHEMA,
        name: "  Todo App \n".to_string(),
        description: " A list of todos ".to_string(),
        kind: Some("  static web app ".to_string()),
        stack: vec![" html ".to_string(), "   ".to_string(), "css".to_string()],
        preferences: Preferences {
            autonomy: Some(AutonomyLevel::Autonomous),
            ..Preferences::default()
        },
        panel_storage: None,
    };
    h.send(Command::SaveProjectConfig(messy));
    let saved = config(&mut h).unwrap();
    assert_eq!(saved.schema, MANIFEST_SCHEMA);
    assert_eq!(saved.name, "Todo App");
    assert_eq!(saved.description, "A list of todos");
    assert_eq!(saved.kind.as_deref(), Some("static web app"));
    assert_eq!(saved.stack, ["html", "css"]);
    assert_eq!(h.rig.store.inner.load_manifest().unwrap(), Some(saved));
    let report = h.setup();
    assert_eq!(
        (report.autonomy, report.autonomy_from_project),
        (AutonomyLevel::Autonomous, true)
    );

    // A kind of only spaces is no kind.
    let mut blank_kind = ProjectManifest::named("Todo App");
    blank_kind.kind = Some("  ".to_string());
    h.send(Command::SaveProjectConfig(blank_kind));
    assert_eq!(config(&mut h).unwrap().kind, None);
    h.stop();
}

#[test]
fn a_config_that_cannot_be_saved_is_refused_in_plain_words() {
    let mut h = Rig::new(Vec::new()).start();
    h.send(Command::SaveProjectConfig(ProjectManifest::named(" \t")));
    assert_eq!(h.refused(&Subject::Settings), NAME_REQUIRED);

    h.rig.store.fail.set("save_manifest");
    h.send(Command::SaveProjectConfig(ProjectManifest::named("Todo")));
    let message = "Could not save this project's settings. Check that the project folder can be \
                   written to, then try again.";
    assert_eq!(h.notice(), message);
    assert_eq!(h.refused(&Subject::Settings), message);
    h.sync();
    assert_eq!(h.count(&|e| matches!(e, Event::ProjectConfig(_))), 0);
    assert_eq!(h.count(&|e| matches!(e, Event::Setup(_))), 0);
    assert_eq!(
        h.rig.store.inner.load_manifest().unwrap(),
        Some(ProjectManifest::named("demo"))
    );
    h.stop();
}

#[test]
fn setting_up_a_project_sends_its_config() {
    let mut h = Rig::new(Vec::new()).without_state().start();
    h.send(Command::InitProjectState);
    h.next("the state", &|e| *e == Event::ProjectStateReady);
    assert_eq!(config(&mut h), Some(ProjectManifest::named("demo")));
    assert!(h.setup().project_state);
    h.stop();
}

#[test]
fn a_view_can_be_renamed() {
    let rig = Rig::new(Vec::new());
    rig.store
        .inner
        .save_workspace(&WorkspaceManifest {
            views: vec![panel("a", json!({})), panel("b", json!({}))],
        })
        .unwrap();
    let mut h = rig.start();
    h.send(Command::RenameView {
        view: "b".to_string(),
        title: "  Roadmap \n".to_string(),
    });
    let renamed = workspace(&mut h);
    assert_eq!(renamed.views[1].title, "Roadmap");
    assert_eq!(renamed.views[0].title, "a panel");
    assert_eq!(h.rig.store.inner.load_workspace().unwrap(), renamed);

    // Sixty characters is the most, counted as characters, not bytes.
    let longest = "é".repeat(MAX_TITLE_CHARS);
    h.send(Command::RenameView {
        view: "a".to_string(),
        title: longest.clone(),
    });
    assert_eq!(workspace(&mut h).views[0].title, longest);

    let a = Subject::View("a".to_string());
    for (title, why) in [
        (" \t ".to_string(), TITLE_BLANK),
        (String::new(), TITLE_BLANK),
        ("é".repeat(MAX_TITLE_CHARS + 1), TITLE_TOO_LONG),
    ] {
        h.send(Command::RenameView {
            view: "a".to_string(),
            title,
        });
        assert_eq!(h.notice(), why);
        assert_eq!(h.refused(&a), why);
    }
    let zzz = Subject::View("zzz".to_string());
    h.send(Command::RenameView {
        view: "zzz".to_string(),
        title: "Fine".to_string(),
    });
    assert_eq!(h.refused(&zzz), "There is no view called \"zzz\".");
    assert_eq!(
        h.rig.store.inner.load_workspace().unwrap().views[0].title,
        longest
    );
    h.rig.store.fail.set("save_workspace");
    h.send(Command::RenameView {
        view: "a".to_string(),
        title: "Fine".to_string(),
    });
    assert!(h.refused(&a).starts_with("Could not save the workspace: "));
    h.stop();
}

#[test]
fn a_view_can_be_moved_and_the_index_is_clamped() {
    let rig = Rig::new(Vec::new());
    rig.store
        .inner
        .save_workspace(&WorkspaceManifest {
            views: ["a", "b", "c", "d"]
                .into_iter()
                .map(|id| panel(id, json!({})))
                .collect(),
        })
        .unwrap();
    let mut h = rig.start();
    for (view, index, order) in [
        ("d", 0, ["d", "a", "b", "c"]),
        ("d", 2, ["a", "b", "d", "c"]),
        ("a", 3, ["b", "d", "c", "a"]),
        ("b", 99, ["d", "c", "a", "b"]),
        ("c", usize::MAX, ["d", "a", "b", "c"]),
        ("d", 0, ["d", "a", "b", "c"]),
    ] {
        h.send(Command::MoveView {
            view: view.to_string(),
            index,
        });
        let moved = workspace(&mut h);
        assert_eq!(ids(&moved), order, "{view} to {index}");
        assert_eq!(h.rig.store.inner.load_workspace().unwrap(), moved);
    }
    let zzz = Subject::View("zzz".to_string());
    h.send(Command::MoveView {
        view: "zzz".to_string(),
        index: 0,
    });
    assert_eq!(h.notice(), "There is no view called \"zzz\".");
    assert_eq!(h.refused(&zzz), "There is no view called \"zzz\".");
    h.rig.store.fail.set("save_workspace");
    h.send(Command::MoveView {
        view: "a".to_string(),
        index: 0,
    });
    assert!(
        h.refused(&Subject::View("a".to_string()))
            .starts_with("Could not save the workspace: ")
    );
    h.stop();
}

#[test]
fn a_message_asked_from_a_panel_tells_the_agent_which() {
    let rig = Rig::new(vec![
        reply("One."),
        reply("Two."),
        reply("Three."),
        reply("Four."),
    ]);
    rig.store
        .inner
        .save_workspace(&WorkspaceManifest {
            views: vec![panel("roadmap", json!({"items": ["ship v1"]}))],
        })
        .unwrap();
    let mut h = rig.start();
    let conversation = h.open();

    h.say_from(&conversation, "What is next?", "roadmap");
    let shown = h.message(
        "the question",
        &|c| matches!(c, MessageContent::Text { text } if text == "What is next?"),
    );
    assert_eq!(shown.panel.as_deref(), Some("roadmap"));
    h.turn_finished();

    // A panel that was removed since is named by its id alone.
    h.say_from(&conversation, "And here?", "ghost");
    h.turn_finished();

    // Asked from nowhere in particular, the scope is gone.
    h.say(&conversation, "Thanks");
    h.turn_finished();

    // Removing the panel's data does not matter: a panel without any is fine.
    h.rig
        .store
        .inner
        .save_workspace(&WorkspaceManifest {
            views: vec![ViewSpec {
                a2ui: json!({"components": []}),
                ..panel("roadmap", json!(null))
            }],
        })
        .unwrap();
    h.say_from(&conversation, "Again", "roadmap");
    h.turn_finished();

    let requests = h.requests(4);
    assert_eq!(
        block(&requests[0], "panel"),
        "The user is asking from the panel \"roadmap\".\nTitle: roadmap panel\nDescription: \
         About roadmap\nData: {\"items\":[\"ship v1\"]}"
    );
    assert_eq!(
        block(&requests[1], "panel"),
        "The user is asking from the panel \"ghost\", which is not in the workspace (it may \
         have been removed)."
    );
    assert!(requests[2].context.iter().all(|b| b.label != "panel"));
    assert!(block(&requests[3], "panel").ends_with("Data: none"));
    // The panel is context for the turn, not part of what the user said.
    assert_eq!(
        last_item(&requests[0]),
        polywright_backend::TurnItem::User {
            text: "What is next?".to_string()
        }
    );

    let saved = h.rig.store.transcript(&conversation);
    let panels: Vec<Option<String>> = saved
        .iter()
        .filter_map(|record| match record {
            TranscriptRecord::Message { message }
                if message.role == polywright_core::conversation::Role::User =>
            {
                Some(message.panel.clone())
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        panels,
        [
            Some("roadmap".to_string()),
            Some("ghost".to_string()),
            None,
            Some("roadmap".to_string())
        ]
    );
    h.stop();
}

/// The service's answer to a web panel's request `request`.
fn web_reply(
    h: &mut Harness,
    request: u64,
    folder: &str,
    call: polywright_core::web_panel::WebCall,
) -> Result<serde_json::Value, String> {
    h.send(Command::WebPanel {
        view: "model".to_string(),
        instance: "model:map".to_string(),
        folder: Some(folder.to_string()),
        request,
        call,
    });
    match h.next(
        "a web panel reply",
        &|e| matches!(e, Event::WebPanelReply { request: r, .. } if *r == request),
    ) {
        Event::WebPanelReply {
            instance, result, ..
        } => {
            assert_eq!(instance, "model:map");
            result
        }
        other => unreachable!("{other:?}"),
    }
}

#[test]
fn a_web_panel_reads_and_keeps_its_data_through_the_service() {
    use polywright_core::web_panel::WebCall;
    let mut h = Rig::new(Vec::new()).start();
    let folder = ".polywright/panels/model";
    let read = web_reply(&mut h, 1, folder, WebCall::ReadFile("src/app.js".into()));
    assert_eq!(read, Ok(json!("const accent = 'red';\n")));
    let empty = web_reply(&mut h, 2, folder, WebCall::Data);
    assert_eq!(empty, Ok(serde_json::Value::Null));
    let saved = web_reply(&mut h, 3, folder, WebCall::SetData(json!({"n": 1})));
    assert_eq!(saved, Ok(serde_json::Value::Null));
    assert_eq!(
        web_reply(&mut h, 4, folder, WebCall::Data),
        Ok(json!({"n": 1}))
    );
    assert_eq!(
        web_reply(&mut h, 5, "docs", WebCall::Data),
        Err("docs is not the model panel's folder".to_string())
    );
    h.stop();
}
