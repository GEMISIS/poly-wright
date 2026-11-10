//! Live previews: a view opened only for a run the user started, its
//! variables given to the app, its frames handed to the window, and closed
//! when the run ends; and the panel host's other media answers.

use panel_spec::slice::{Actor, Mutation, Origin};
use pipeui_surface::fake::{FakeApp, Script};
use pipeui_surface::{HubConfig, Seams};
use polywright_context::Envelope;
use polywright_core::decision::AutonomyLevel;
use polywright_core::settings::UserSettings;
use polywright_core::worker::{PanelCommand, RunVerdict};
use polywright_testkit::{TempProject, wait_until};
use serde_json::{Value, json};

use super::*;
use crate::panel_host::tests::wait_for;
use crate::panel_host::watch::Seen;
use crate::tests::support::{Rig, Unit};

/// A hub opening views in `dir`.
fn hub_in(dir: &std::path::Path) -> Hub {
    let config = HubConfig {
        base_dir: dir.to_owned(),
        profiles: vec!["file".to_owned()],
    };
    Hub::new(config, Seams::default())
}

#[test]
fn a_views_frames_reach_the_window_until_it_closes_or_its_app_goes() {
    let dir = TempProject::new();
    let hub = hub_in(dir.path());
    let view = Arc::new(
        hub.open(ViewConfig::new(Size::new(4, 2, 1.0)), Vec::new())
            .unwrap(),
    );
    let live = Arc::new(LiveView::new(Arc::clone(&view), Box::new(|_| {})));
    let registry = Arc::new(SurfaceRegistry::new(Arc::new(|| {})));
    registry.insert(Arc::clone(&live));
    let script = Script {
        max_frames: Some(2),
        ..Script::default()
    };
    let closed = Arc::new(AtomicBool::new(false));
    let forwarding = {
        let (view, live, registry, closed) = (
            Arc::clone(&view),
            Arc::clone(&live),
            Arc::clone(&registry),
            Arc::clone(&closed),
        );
        std::thread::spawn(move || forward(&view, &live, &registry, &closed))
    };
    // A wait with nothing to hand on goes on waiting.
    std::thread::sleep(POLL * 3);
    let app = FakeApp::launch(view.env(), script);
    let mut framed = false;
    wait_until("a frame", &mut || {
        framed |= live.take_frame().is_some();
        framed
    });
    view.close();
    drop(app);
    forwarding.join().unwrap();
    // A closed preview stops at once; one whose view's threads stopped
    // stops on the first empty wait.
    forward(&view, &live, &registry, &AtomicBool::new(true));
    forward(&view, &live, &registry, &AtomicBool::new(false));
}

/// A unit at `autonomy` with the `command/game` item running `argv`.
fn game(autonomy: AutonomyLevel, argv: &[&str]) -> (Unit, TempProject) {
    let settings = UserSettings {
        autonomy,
        ..UserSettings::default()
    };
    let unit = Rig::new(Vec::new()).settings(settings).unit();
    let fields = json!({"title": "Game", "argv": argv, "category": "run"});
    let create = Mutation::CreateItem {
        kind: polywright_core::kind::COMMAND.to_owned(),
        id: Some("game".to_owned()),
        fields: fields.as_object().cloned().unwrap(),
    };
    unit.service
        .model()
        .apply(Envelope::new(create, Actor::User, Origin::System))
        .unwrap();
    let dir = TempProject::new();
    unit.service.panels.previews.set_hub(hub_in(dir.path()));
    (unit, dir)
}

/// Press the preview's run button.
fn press(unit: &Unit) {
    unit.service.panel(PanelCommand::Preview {
        panel: "play".to_owned(),
        command: "command/game".to_owned(),
        source: "command/game".to_owned(),
    });
}

/// The preview's surface, once one is said to open or close.
fn preview(unit: &Unit, what: &str) -> Option<String> {
    wait_for(unit, what, |event| match event {
        Event::Panel(PanelEvent::Preview { surface, .. }) => Some(surface.clone()),
        _ => None,
    })
}

/// The run item that ended, once one did: its fields.
fn ended(unit: &Unit) -> serde_json::Map<String, Value> {
    let mut found = None;
    wait_until("the run to end", &mut || {
        let items = unit.service.model().backend().load_all_items().unwrap();
        found = items
            .into_iter()
            .filter(|record| record.kind.as_str() == polywright_core::kind::RUN)
            .find(|record| record.fields.get("ended").is_some())
            .map(|record| record.fields);
        found.is_some()
    });
    found.unwrap()
}

#[cfg(unix)]
#[test]
fn a_press_runs_the_app_into_a_live_view_that_closes_when_it_ends() {
    let (unit, _dir) = game(
        AutonomyLevel::Autonomous,
        &["sh", "-c", "echo \"$PIPEUI_VIEW\""],
    );
    press(&unit);
    // The app ends at once, so its preview may close in the same batch of
    // events it opened in: both are gathered, not waited for one by one.
    let mut surfaces: Vec<Option<String>> = Vec::new();
    let closed_after_open = |surfaces: &[Option<String>]| {
        let opened = surfaces.iter().position(Option::is_some);
        opened.is_some_and(|at| surfaces[at..].iter().any(Option::is_none))
    };
    wait_until("the preview to open and then close", &mut || {
        let drained = unit.link.drain().into_iter();
        surfaces.extend(drained.filter_map(|event| match event {
            Event::Panel(PanelEvent::Preview { surface, .. }) => Some(surface),
            _ => None,
        }));
        closed_after_open(&surfaces)
    });
    let opened = surfaces.iter().flatten().next().unwrap();
    assert!(!opened.is_empty());
    assert!(
        unit.service.panels.previews.registry.get().is_some(),
        "shared"
    );
    let run = ended(&unit);
    assert!(
        run["stdout"].as_str().unwrap().contains(':'),
        "the app was told where to connect: {run:?}"
    );
    // A second preview shares the same views.
    press(&unit);
    assert!(preview(&unit, "the second preview").is_some());
    unit.service.stop_panels();
}

#[cfg(unix)]
#[test]
fn a_preview_waits_for_its_approval_and_closes_with_the_project() {
    let (unit, _dir) = game(AutonomyLevel::GuideMe, &["sleep", "5"]);
    press(&unit);
    let ask = wait_for(&unit, "the approval", |event| match event {
        Event::Panel(PanelEvent::Approval { ask, .. }) => Some(ask.clone()),
        _ => None,
    });
    unit.service.panel(PanelCommand::Approve {
        panel: "play".to_owned(),
        run: ask.run,
        verdict: RunVerdict::Once,
    });
    // Opened and closed, the preview says which run it is: a run's end
    // closes its own preview, never a later run's.
    let opened = wait_for(&unit, "the preview", |event| match event {
        Event::Panel(PanelEvent::Preview {
            run,
            surface: Some(_),
            ..
        }) => Some(*run),
        _ => None,
    });
    assert_eq!(opened, ask.run);
    assert!(unit.service.panels.previews.surface(ask.run).is_some());
    assert!(format!("{:?}", unit.service.panels.previews).contains(&ask.run.to_string()));
    // Stopped, its run's end closes its preview.
    unit.service.cancel_run("play", ask.run);
    let closed = wait_for(&unit, "the preview closed", |event| match event {
        Event::Panel(PanelEvent::Preview {
            run, surface: None, ..
        }) => Some(*run),
        _ => None,
    });
    assert_eq!(closed, ask.run);
    // The project closing closes every preview still open.
    press(&unit);
    let again = wait_for(&unit, "the next approval", |event| match event {
        Event::Panel(PanelEvent::Approval { ask, .. }) => Some(ask.run),
        _ => None,
    });
    unit.service.approve_run("play", again, RunVerdict::Once);
    assert!(preview(&unit, "the next preview").is_some());
    unit.service.stop_panels();
    assert_eq!(unit.service.panels.previews.surface(again), None);
}

#[cfg(unix)]
#[test]
fn a_preview_that_cant_be_set_up_fails_its_run() {
    let (unit, dir) = game(AutonomyLevel::Autonomous, &["true"]);
    // Views can't be made under a file.
    let file = dir.path().join("not-a-folder");
    std::fs::write(&file, "x").unwrap();
    unit.service.panels.previews.set_hub(hub_in(&file));
    press(&unit);
    let errors = wait_for(&unit, "the refusal", |event| match event {
        Event::Panel(PanelEvent::Refused { errors, .. }) => Some(errors.clone()),
        _ => None,
    });
    assert!(
        errors[0].message.contains("couldn't be set up"),
        "{errors:?}"
    );
    assert_eq!(ended(&unit)["status"], "failed");
    // A preview never opened has nothing to close.
    unit.service.close_preview(999);
    unit.service.stop_panels();
}

#[test]
fn layers_tracks_and_changed_files_are_answered() {
    let unit = Rig::new(Vec::new()).unit();
    let service = &unit.service;
    service.panel(PanelCommand::LoadLayer {
        panel: "art".to_owned(),
        item: "art/none".to_owned(),
        slot: "content".to_owned(),
        layer: "l".to_owned(),
    });
    let picture = wait_for(&unit, "the layer", |event| match event {
        Event::Panel(PanelEvent::Layer { picture, .. }) => Some(picture.clone()),
        _ => None,
    });
    assert!(picture.is_err());
    service.panel(PanelCommand::LoadTrack {
        panel: "art".to_owned(),
        item: "art/none".to_owned(),
        slot: "content".to_owned(),
        sha256: None,
    });
    let track = wait_for(&unit, "the track", |event| match event {
        Event::Panel(PanelEvent::Track { track, .. }) => Some(track.clone()),
        _ => None,
    });
    assert!(track.unwrap_err().contains("There is no item"));
    service.panel_files_seen(Seen {
        files: vec!["site/index.html".to_owned()],
        ..Seen::default()
    });
    let files = wait_for(&unit, "the changed files", |event| match event {
        Event::Panel(PanelEvent::FilesChanged(files)) => Some(files.clone()),
        _ => None,
    });
    assert_eq!(files, ["site/index.html"]);
    service.stop_panels();
}
