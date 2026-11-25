//! The landed project of live run 15 drawn at the sizes the audits look
//! at: what its panels show, and what they must not.

use egui_kittest::Harness;
use panel_egui::{PanelHost, ViewHost};
use panel_spec::binding::{ItemRef, Source};
use panel_spec::slice::{ModelSlice, ViewState};
use panel_spec::{Binding, EditPolicy};
use polywright_testkit::projects::hop_run15;

use super::*;

/// The window sizes the audits draw at.
const SIZES: [egui::Vec2; 2] = [egui::vec2(1200.0, 800.0), egui::vec2(1400.0, 900.0)];

/// What a panel says when a part can't be shown, or there is nothing
/// to show yet.
const NOTICES: [&str; 3] = ["can't be", "invalid", "Start an empty one"];

fn project() -> Project {
    Project::open(&hop_run15()).expect("the fixture opens")
}

fn drawn(project: &Project, panel: &str, size: egui::Vec2) -> Harness<'static, Bench> {
    project
        .harness(panel, size, Harness::builder())
        .expect("the panel draws")
}

#[test]
fn the_fixture_has_the_six_panels_of_the_run() {
    let panels = project().panels().unwrap();
    assert_eq!(
        panels,
        [
            "beetle-enemy",
            "build-and-playtest",
            "frog-hero",
            "level-maps",
            "level-music-and-sound",
            "tileset-look",
        ]
    );
}

#[test]
fn every_panel_shows_its_parts_and_cuts_no_cell_at_either_size() {
    let project = project();
    for panel in project.panels().unwrap() {
        for size in SIZES {
            let mut harness = drawn(&project, &panel, size);
            let mut lines = listing(&harness);
            let tabs = tabs(&harness);
            for (_, rect) in tabs.iter().skip(1) {
                open_tab(&mut harness, rect.center());
                lines.extend(listing(&harness));
            }
            let shown = lines.join("\n");
            // The parts the run never made (music, sound effects: no
            // model could) are the only ones with a notice.
            let noticed: Vec<&String> = lines
                .iter()
                .filter(|line| NOTICES.iter().any(|notice| line.contains(notice)))
                .collect();
            for line in &noticed {
                let known = panel == "level-music-and-sound";
                assert!(known, "{panel} at {size:?} says {line}\n{shown}");
            }
            // A table row with a value has a cell cut short or a column
            // left out.
            let cut: Vec<&String> = lines
                .iter()
                .filter(|line| line.starts_with("Button") && line.contains(" = "))
                .collect();
            assert!(cut.is_empty(), "{panel} at {size:?} cuts {cut:?}\n{shown}");
        }
    }
}

#[test]
fn the_level_maps_table_shows_every_column() {
    let project = project();
    for size in SIZES {
        let harness = drawn(&project, "level-maps", size);
        let lines = listing(&harness);
        for header in ["Title", "Difficulty", "Order", "Map status", "Music status"] {
            let shown = format!("Button {header:?}");
            assert!(
                lines.iter().any(|line| line.starts_with(&shown)),
                "{header} at {size:?}\n{}",
                lines.join("\n")
            );
        }
    }
}

#[test]
fn the_music_and_sound_panel_says_what_the_run_never_made_on_each_tab() {
    let project = project();
    let mut harness = drawn(&project, "level-music-and-sound", SIZES[0]);
    let opened = tabs(&harness);
    assert_eq!(
        opened
            .iter()
            .map(|(title, _)| title.as_str())
            .collect::<Vec<_>>(),
        ["Music", "Sound Effects"]
    );
    // The level's music: never made, its player waiting.
    let music = listing(&harness).join("\n");
    assert!(music.contains("Label \"Composer:\""), "{music}");
    assert!(music.contains("Label \"Not made yet\""), "{music}");
    assert!(music.contains("Button \"Play\" (disabled)"), "{music}");
    // The sound effects: the same, on their tab.
    open_tab(&mut harness, opened[1].1.center());
    let sounds = listing(&harness).join("\n");
    assert!(sounds.contains("Label \"Sound Designer:\""), "{sounds}");
    assert!(sounds.contains("Label \"Not made yet\""), "{sounds}");
    assert!(
        sounds.contains("TextInput \"Title\" = \"Collect Sound\""),
        "{sounds}"
    );
}

#[test]
fn a_scrolled_panel_and_its_frames_are_had() {
    let project = project();
    let mut harness = drawn(&project, "build-and-playtest", SIZES[0]);
    let before = listing(&harness);
    scroll_down(&mut harness, SIZES[0]);
    let after = listing(&harness);
    assert!(!before.is_empty());
    assert!(!after.is_empty());
    assert!(harness.state().frames.iter().all(|frame| !frame.is_quiet()));
}

#[test]
fn the_host_answers_from_the_model_and_the_project_s_files() {
    let project = project();
    let bench = project.bench("frog-hero").unwrap();
    let host = &bench.host;
    assert!(host.kind_schema("hero").is_some());
    assert_eq!(host.kind_schema("nothing"), None);
    assert_eq!(host.kind_extends("hero"), None);
    assert_eq!(host.kind_extends("nothing"), None);
    assert!(
        host.pickable("hero", &serde_json::Map::new())
            .iter()
            .any(|pick| pick.key == "hero/hop-the-frog")
    );
    assert!(host.pickable("nothing", &serde_json::Map::new()).is_empty());
    assert!(
        host.pick_misfit("hero", &serde_json::Map::new(), "hero/hop-the-frog")
            .is_none()
    );
    assert_eq!(host.kind_policy("hero"), EditPolicy::Authored);
    assert_eq!(host.kind_policy("nothing"), EditPolicy::Authored);
    // No sound was ever made; a part that is no sound has no timeline.
    assert_eq!(host.waveform("sound_effect/hop-sound", "audio", 8), None);
    assert_eq!(host.duration_ms("sound_effect/hop-sound", "audio"), None);
    assert_eq!(host.waveform("hero/hop-the-frog", "sprite", 8), None);
    assert_eq!(host.duration_ms("hero/hop-the-frog", "sprite"), None);
    // Pictures wait for a context to upload to.
    assert_eq!(host.image("hero/hop-the-frog", "sprite", 2048), None);
    let ctx = egui::Context::default();
    host.uploading_to(&ctx);
    host.uploading_to(&ctx);
    assert!(host.image("hero/hop-the-frog", "sprite", 2048).is_some());
    assert_eq!(
        host.image_size("hero/hop-the-frog", "sprite"),
        Some([192, 64])
    );
    assert!(host.raster("hero/hop-the-frog", "sprite").is_some());
    assert_eq!(host.image("hero/hop-the-frog", "nothing", 2048), None);
    assert_eq!(host.image_size("hero/hop-the-frog", "nothing"), None);
    // Another context: uploaded again.
    let other = egui::Context::default();
    host.uploading_to(&other);
    assert!(host.image("hero/hop-the-frog", "sprite", 2048).is_some());
    // A binding that can't resolve says why.
    let binding = Binding::new(Source::Item(ItemRef::Key("hero/nobody".to_owned())));
    match host.resolve(&binding, &ViewState::default()) {
        ModelSlice::Empty { hint } => assert!(!hint.is_empty()),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_folder_that_is_no_project_a_missing_panel_and_a_broken_one_are_refused() {
    let temp = polywright_testkit::TempProject::new();
    let error = Project::open(temp.path()).err().unwrap();
    assert!(error.contains("not a PolyWright project"), "{error}");
    let temp = polywright_testkit::TempProject::new()
        .with_marker()
        .with_file(".polywright/panels/broken.yaml", "panel_id: [")
        .with_file(".polywright/panels/notes.txt", "not a panel");
    let project = Project::open(temp.path()).unwrap();
    assert_eq!(project.root(), temp.path());
    assert_eq!(project.panels().unwrap(), ["broken"]);
    assert!(
        project
            .panel("nothing")
            .err()
            .unwrap()
            .contains("can't read")
    );
    assert!(
        project
            .panel("broken")
            .err()
            .unwrap()
            .starts_with("broken: ")
    );
    assert!(project.bench("nothing").is_err());
    let refused = project.harness("broken", SIZES[0], Harness::builder());
    assert!(refused.err().unwrap().starts_with("broken: "));
    let empty = polywright_testkit::TempProject::new().with_marker();
    let project = Project::open(empty.path()).unwrap();
    assert!(project.panels().err().unwrap().contains("can't list"));
}

#[test]
fn an_item_is_picked_wherever_the_panel_picks_one_of_its_kind() {
    let project = project();
    let mut harness = drawn(&project, "level-music-and-sound", SIZES[1]);
    assert!(open_tab_titled(&mut harness, "Sound Effects"));
    let first = listing(&harness).join("\n");
    assert!(
        first.contains("TextInput \"Title\" = \"Collect Sound\""),
        "{first}"
    );
    // A kind the panel picks none of, or what is no item's key.
    assert!(!harness.state_mut().pick("hero/hop-the-frog"));
    assert!(!harness.state_mut().pick("nothing"));
    // The first is picked as the panel opens; another, picked, is what
    // its fields show.
    assert!(harness.state_mut().pick("sound_effect/hop-sound"));
    settle(&mut harness);
    let picked = listing(&harness).join("\n");
    assert!(
        picked.contains("TextInput \"Title\" = \"Hop Sound\""),
        "{picked}"
    );
}

#[test]
fn every_tab_that_is_not_open_is_there_to_open() {
    let project = project();
    let mut harness = drawn(&project, "level-music-and-sound", SIZES[0]);
    assert_eq!(unopened_tabs(&harness), ["Sound Effects"]);
    assert!(!open_tab_titled(&mut harness, "Music"), "it is open");
    assert!(!open_tab_titled(&mut harness, "Nothing"));
    assert!(open_tab_titled(&mut harness, "Sound Effects"));
    assert_eq!(unopened_tabs(&harness), ["Music"]);
}

#[test]
fn a_video_s_frame_is_had_from_its_file_and_nothing_else_has_one() {
    use panel_egui::{FrameRequest, SurfaceKind};
    let project = project();
    let bench = project.bench("frog-hero").unwrap();
    let host = &bench.host;
    let ask = |kind, slot| FrameRequest {
        kind,
        source: "sound_effect/hop-sound",
        slot,
        position_ms: 1_000,
        playing: false,
        max_side: 512,
    };
    // Before there is a context to upload to; a preview; a video with no
    // slot; a slot that holds no video.
    assert_eq!(host.frame(&ask(SurfaceKind::Video, Some("audio"))), None);
    let ctx = egui::Context::default();
    host.uploading_to(&ctx);
    assert_eq!(host.frame(&ask(SurfaceKind::Preview, Some("audio"))), None);
    assert_eq!(host.frame(&ask(SurfaceKind::Video, None)), None);
    assert_eq!(host.frame(&ask(SurfaceKind::Video, Some("audio"))), None);
    // A frame that decodes is uploaded, once, and shown from then on.
    let decoded = std::cell::Cell::new(0);
    let decode = |_: &str, _: &str, _: u64| {
        decoded.set(decoded.get() + 1);
        panel_spec::raster::Raster::from_rgba(1, 1, &[1, 2, 3, 4])
    };
    let clip = ask(SurfaceKind::Video, Some("clip"));
    let shown = host.frame_by(&clip, &decode);
    assert!(shown.is_some());
    assert_eq!(host.frame_by(&clip, &decode), shown);
    assert_eq!(decoded.get(), 1);
    // A picture is pixel art by its part's spec; an item that is gone has
    // none.
    assert!(!host.pixel_art("hero/nobody", "sprite"));
}

#[test]
fn a_panel_kept_as_an_arrangement_is_drawn_as_it_compiles_now() {
    let arrangement = "id: notes\ntitle: Notes\nlayout: columns\nareas:\n  - list: note\n  - \
                       item: note\n";
    let kind = "id: note\nname: Note\ndescription: \"\"\nfields:\n  type: object\n  \
                properties:\n    title:\n      type: string\n";
    let temp = polywright_testkit::TempProject::new()
        .with_marker()
        .with_file(".polywright/kinds/note.yaml", kind)
        .with_file(".polywright/arrangements/notes.yaml", arrangement)
        .with_file(".polywright/arrangements/broken.yaml", "id: [")
        .with_file(".polywright/panels/notes.yaml", "panel_id: [")
        .with_file(".polywright/panels/broken.yaml", "panel_id: [")
        .with_file(
            ".polywright/panels/byhand.yaml",
            "panel_id: byhand\ntitle: By hand\nlayout: main\nselections:\n  any: { default: \
             none }\ncomponents:\n  - slot: main\n    component: view.log\n    bind: { log: {} \
             }\n",
        );
    // As saved, its file is what is read, and it is broken.
    let saved = Project::open(temp.path()).unwrap();
    assert!(saved.panel("notes").err().unwrap().starts_with("notes: "));
    // As arranged, it is compiled from its source; a panel with none is
    // read from its file, and a source that doesn't read says so.
    let project = Project::open(temp.path()).unwrap().arranged(true);
    let notes = project.panel("notes").unwrap();
    assert_eq!(notes.title, "Notes");
    assert!(notes.component_in("note_list").is_some());
    assert_eq!(project.panel("byhand").unwrap().title, "By hand");
    // A selection that picks no kind's item picks none.
    assert!(!project.bench("byhand").unwrap().pick("note/first"));
    let why = project.panel("broken").err().unwrap();
    assert!(why.starts_with("broken: its arrangement: "), "{why}");
    // Looking wrote nothing into the project.
    assert!(!temp.path().join(".polywright/local").exists());
}
