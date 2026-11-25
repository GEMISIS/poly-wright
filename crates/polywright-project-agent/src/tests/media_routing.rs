//! Models chosen in code, end to end, on the game project that went wrong:
//! the agent creator's designs repaired and routed, sent back while they
//! have problems, the routing tables, every file landing whatever its type,
//! and spending under each autonomy level.

use polywright_context::testing::Seed;
use std::path::PathBuf;

use polywright_backend::tools::CREATE_SPECIALIST;
use polywright_core::capability::{CapabilityStatus, Direction};
use polywright_core::clock::Timestamp;
use polywright_core::decision::AutonomyLevel;
use polywright_core::settings::{SettingsStore, UserSettings};
use polywright_core::store::StateStore;
use polywright_core::task::{TaskDisposition, TaskRecord, TaskResult, TaskStatus};
use polywright_core::{Command, Event, MARKER_DIR, Subject, TaskId};
use serde_json::{Value, json};

use super::support::*;
use crate::media::tests::{agent, snapshot};
use crate::repair::tests::game_kind_defs;

fn at(level: AutonomyLevel) -> UserSettings {
    UserSettings {
        autonomy: level,
        ..UserSettings::default()
    }
}

/// A rig for the game project whose Project Agent calls create_specialist
/// with `args`, then says "Done.", under `level`, with Muse Spark and Muse
/// Image set up and Google's Veo known.
pub(super) fn game(args: Value, level: AutonomyLevel) -> Rig {
    let rig = Rig::new(vec![
        calls(vec![call("c", CREATE_SPECIALIST, args)]),
        reply("Done."),
    ])
    .settings(at(level));
    for kind in game_kind_defs() {
        rig.store.inner.save_kind(&kind).unwrap();
    }
    let (models, providers, order) = snapshot();
    rig.backend.inner.on_models(Ok(models));
    rig.backend.inner.on_providers(Ok((providers, order)));
    rig
}

/// A finished coder task in `workspace`'s project.
fn coder_task(name: &str) -> TaskRecord {
    TaskRecord {
        id: TaskId(name.to_string()),
        conversation: None,
        specialist: "coder".to_string(),
        title: "Build the level".to_string(),
        instructions: "Build it".to_string(),
        constraints: Vec::new(),
        workdir: PathBuf::from("/w"),
        branch: None,
        base: None,
        created_at: Timestamp::now(),
        status: TaskStatus::Succeeded,
        run_id: None,
        result: Some(TaskResult {
            summary: "Built it.".to_string(),
            ..TaskResult::default()
        }),
        disposition: TaskDisposition::Pending,
        sub_agents: 0,
        auto_approved: Vec::new(),
        landing: None,
        resolves: None,
        ambiguous: false,
        runs_as: None,
        inputs: Default::default(),
        refused: Default::default(),
        never_launched: false,
    }
}

#[test]
fn every_file_a_task_writes_lands_whatever_its_folder_or_type() {
    let rig = Rig::new(Vec::new()).with_lander();
    for kind in game_kind_defs() {
        rig.store.inner.save_kind(&kind).unwrap();
    }
    let artist = agent("sprite-artist", &["sprite"], &["sprite"], "muse-image-1.0");
    rig.store.inner.save_specialist(&artist).unwrap();
    rig.backend.inner.on_models(Ok(snapshot().0));
    let lander = rig.fs_lander.clone().unwrap();
    let unit = rig.unit();
    let workspace =
        polywright_core::landing::Lander::open(lander.as_ref(), &TaskId("t1".into())).unwrap();
    let write = |path: &str, bytes: &[u8]| {
        let file = workspace.dir.join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, bytes).unwrap();
    };
    write("art/sprites/hero.ppm", b"P3\n2 2\n255\n0 0 0 255 255 255\n");
    write("art/sprites/hero.txt", b"..@@..\n.@@@@.\n");
    write("art/sprites/fake-frames-1.png", b"@@@");
    write("art/sprites/README.md", b"How the sprites are drawn.\n");
    write("art/sprites/.keep", b"");
    write("src/main.cpp", b"int main() { return 0; }\n");
    let mut task = coder_task("t1");
    unit.service.settle(&mut task);
    let root = &unit.rig.project.root;
    for path in [
        "art/sprites/hero.ppm",
        "art/sprites/hero.txt",
        "art/sprites/fake-frames-1.png",
        "art/sprites/README.md",
        "art/sprites/.keep",
        "src/main.cpp",
    ] {
        assert!(root.join(path).exists(), "{path} lands");
    }
    let notes = &task.result.as_ref().unwrap().notes;
    assert_eq!(notes, &Vec::<String>::new());
    let warned = unit
        .events()
        .into_iter()
        .any(|event| matches!(event, Event::Notice { text, .. } if text.contains("kept")));
    assert!(!warned, "nothing is said to be held back");
}

/// An old settings file's rule: `audio/*` made by Lyria, as the demo wrote.
fn lyria_rule() -> polywright_core::capability::routing::RetiredRule {
    polywright_core::capability::routing::RetiredRule {
        mime: "audio/*".to_string(),
        models: vec!["google/lyria-002".to_string()],
        purpose: None,
    }
}

#[test]
fn an_old_audio_rule_no_longer_routes_and_its_notice_shows_once() {
    use polywright_core::capability::routing::{self, Retired, UnfitModel};
    let rig = Rig::new(Vec::new());
    rig.settings
        .inner
        .save(&UserSettings {
            routing: Retired {
                rules: vec![lyria_rule()],
                unfit: vec![UnfitModel {
                    model: "lyria-002".to_string(),
                    purpose: "speech".to_string(),
                    reason: "it sings".to_string(),
                    decided_at: Timestamp::now(),
                    until: None,
                }],
            },
            ..UserSettings::default()
        })
        .unwrap();
    let marker = rig.project.root.join(MARKER_DIR);
    std::fs::create_dir_all(&marker).unwrap();
    std::fs::write(
        marker.join(routing::RETIRED_FILE),
        "[[rules]]\nmime = \"image/*\"\nmodels = [\"gpt-image-2\"]\nsource = \"auto\"\n\n\
         [[unfit]]\nmodel = \"tunesmith-1\"\npurpose = \"music\"\nreason = \"400\"\n\
         decided_at = \"2027-01-15T08:00:00Z\"\n",
    )
    .unwrap();
    let mut h = rig.start();
    h.send(Command::LoadSetup);
    let said = match h.next("the notice", &|e| {
        matches!(e, Event::Notice { text, .. } if text.starts_with(crate::model_routing::RETIRED))
    }) {
        Event::Notice { text, .. } => text,
        other => unreachable!("{other:?}"),
    };
    assert!(
        said.contains("audio/* -> google/lyria-002 (yours)"),
        "{said}"
    );
    assert!(
        said.contains("image/* -> gpt-image-2 (this project's)"),
        "{said}"
    );
    assert!(said.ends_with(crate::model_routing::RETIRED_NEXT), "{said}");
    // The rules are gone from both places; the marks moved to their own file.
    assert!(h.rig.settings.inner.load().unwrap().routing.is_empty());
    assert!(!marker.join(routing::RETIRED_FILE).exists());
    let marks = routing::load(&marker).unwrap();
    assert!(marks.is_unfit("tunesmith-1", "music"));
    assert!(marks.is_unfit("lyria-002", "speech"));
    // A second look finds nothing to say.
    let unit = h.stop().unit();
    unit.service.retire_routing();
    let again = unit
        .events()
        .into_iter()
        .any(|e| matches!(e, Event::Notice { text, .. } if text.starts_with(crate::model_routing::RETIRED)));
    assert!(!again);
}

#[test]
fn retiring_tables_that_cannot_be_read_or_moved_is_warned_about() {
    use polywright_core::capability::routing;
    // A project table that doesn't read stays, with a warning.
    let rig = Rig::new(Vec::new());
    let marker = rig.project.root.join(MARKER_DIR);
    std::fs::create_dir_all(&marker).unwrap();
    std::fs::write(marker.join(routing::RETIRED_FILE), "rules = 1").unwrap();
    let unit = rig.unit();
    unit.service.retire_routing();
    assert!(marker.join(routing::RETIRED_FILE).exists());
    let warned = |events: &[Event], words: &str| {
        events
            .iter()
            .any(|e| matches!(e, Event::Notice { text, .. } if text.contains(words)))
    };
    assert!(warned(&unit.events(), "is not a routing table"));
    // Marks that can't be moved keep the old file; settings that can't be
    // saved are warned about.
    std::fs::write(
        marker.join(routing::RETIRED_FILE),
        "[[rules]]\nmime = \"a/b\"\n",
    )
    .unwrap();
    std::fs::write(marker.join(routing::UNFIT_FILE), "unfit = 3").unwrap();
    unit.rig
        .settings
        .inner
        .save(&UserSettings {
            routing: polywright_core::capability::routing::Retired {
                rules: vec![lyria_rule()],
                unfit: vec![polywright_core::capability::routing::UnfitModel {
                    model: "lyria-002".to_string(),
                    purpose: "speech".to_string(),
                    reason: "it sings".to_string(),
                    decided_at: Timestamp::now(),
                    until: None,
                }],
            },
            ..UserSettings::default()
        })
        .unwrap();
    unit.rig.settings.fail.set("save");
    unit.service.retire_routing();
    let events = unit.events();
    assert!(warned(&events, "Could not save your settings"));
    assert!(warned(&events, "is not a list of unfit models"));
    assert!(marker.join(routing::RETIRED_FILE).exists());
    // Marks that don't read are none, with a warning.
    assert!(!unit.service.unfit_marks().is_unfit("lyria-002", "speech"));
    assert!(warned(&unit.events(), "is not a list of unfit models"));
    // Without project state, nothing in the folder is touched.
    let rig = Rig::new(Vec::new()).without_state();
    let marker = rig.project.root.join(MARKER_DIR);
    std::fs::create_dir_all(&marker).unwrap();
    std::fs::write(
        marker.join(routing::RETIRED_FILE),
        "[[rules]]\nmime = \"a/b\"\n",
    )
    .unwrap();
    let unit = rig.unit();
    unit.service.retire_routing();
    assert!(marker.join(routing::RETIRED_FILE).exists());
    assert_eq!(unit.service.unfit_marks(), routing::UnfitMarks::default());
    assert_eq!(
        unit.service.change_unfit(&mut |_| {}),
        Err(crate::calls::NO_STATE.to_string())
    );
}

#[test]
fn find_a_model_from_settings_opens_a_capability_request() {
    use polywright_core::capability::ContentNeed;
    let rig = game(json!({}), AutonomyLevel::Balanced);
    let mut h = rig.start();
    let need = ContentNeed {
        mime: "audio/*".to_string(),
        direction: Direction::Write,
        why: String::new(),
        purpose: Some("sound_effect".to_string()),
    };
    h.send(Command::FindModel(need.clone()));
    match h.next("the request", &|e| {
        matches!(e, Event::CapabilityNeeded { .. })
    }) {
        Event::CapabilityNeeded {
            for_what,
            needs,
            status,
            ..
        } => {
            assert_eq!(for_what, crate::model_routing::FROM_SETTINGS);
            assert_eq!(needs, vec![need.clone()]);
            assert_eq!(status, CapabilityStatus::Unknown);
        }
        other => unreachable!("{other:?}"),
    }
    // Video, which Google makes, offers Google.
    let video = ContentNeed {
        mime: "video/*".to_string(),
        purpose: None,
        ..need.clone()
    };
    h.send(Command::FindModel(video));
    match h.next("the offer", &|e| {
        matches!(e, Event::CapabilityNeeded { .. })
    }) {
        Event::CapabilityNeeded { status, .. } => assert!(
            matches!(&status, CapabilityStatus::NeedsProvider { offer } if offer.provider.id == "google"),
            "{status:?}"
        ),
        other => unreachable!("{other:?}"),
    }
    // A catalog that can't be read is refused.
    h.rig
        .backend
        .inner
        .on_models(Err(polywright_backend::BackendError::Transport(
            "reset".into(),
        )));
    for _ in 0..2 {
        h.send(Command::FindModel(need.clone()));
    }
    assert!(
        h.refused(&Subject::Settings)
            .starts_with("Could not read which models")
    );
    h.stop();
}

#[test]
fn a_write_fence_still_holds_with_no_result() {
    let rig = Rig::new(Vec::new()).with_lander();
    for kind in game_kind_defs() {
        rig.store.inner.save_kind(&kind).unwrap();
    }
    rig.backend.inner.on_models(Ok(snapshot().0));
    let lander = rig.fs_lander.clone().unwrap();
    let unit = rig.unit();
    let workspace =
        polywright_core::landing::Lander::open(lander.as_ref(), &TaskId("t3".into())).unwrap();
    std::fs::create_dir_all(workspace.dir.join("art/sprites")).unwrap();
    std::fs::create_dir_all(workspace.dir.join("src")).unwrap();
    std::fs::write(workspace.dir.join("art/sprites/hero.txt"), b"@@").unwrap();
    std::fs::write(workspace.dir.join("src/a.cpp"), b"a").unwrap();
    std::fs::write(workspace.dir.join("src/b.cpp"), b"b").unwrap();
    let mut task = coder_task("t3");
    task.result = None;
    task.landing = Some(polywright_core::task::TaskLanding {
        fence: Some(vec![
            "art/sprites/hero.txt".to_string(),
            "src/a.cpp".to_string(),
        ]),
        ..Default::default()
    });
    unit.service.settle(&mut task);
    let root = &unit.rig.project.root;
    assert!(root.join("src/a.cpp").exists());
    assert!(!root.join("src/b.cpp").exists(), "outside the fence");
    assert!(root.join("art/sprites/hero.txt").exists(), "inside it");
}

#[cfg(unix)]
#[test]
fn an_old_project_table_that_cant_be_removed_is_warned_about_and_kept() {
    use polywright_core::capability::routing;
    use std::os::unix::fs::PermissionsExt;
    let rig = Rig::new(Vec::new());
    let marker = rig.project.root.join(MARKER_DIR);
    std::fs::create_dir_all(&marker).unwrap();
    std::fs::write(
        marker.join(routing::RETIRED_FILE),
        "[[rules]]\nmime = \"image/*\"\nmodels = [\"gpt-image-2\"]\nsource = \"auto\"\n",
    )
    .unwrap();
    let unit = rig.unit();
    // No marks to move, and a folder nothing can be removed from.
    std::fs::set_permissions(&marker, std::fs::Permissions::from_mode(0o555)).unwrap();
    unit.service.retire_routing();
    std::fs::set_permissions(&marker, std::fs::Permissions::from_mode(0o755)).unwrap();
    let warned = unit.events().into_iter().any(
        |e| matches!(e, Event::Notice { text, .. } if text.contains("Couldn't remove models.toml")),
    );
    assert!(warned);
    assert!(marker.join(routing::RETIRED_FILE).exists());
}
